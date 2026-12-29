// /llm_harness/rust/crates/harness-mcp/src/reads.rs
//! Reading inside one run: `probe`, `grep` and `view` (docs/specs/mcp-worker.md, 3.1).
//!
//! Exposes the module contract (`tools()` and `call()`) with zero static state.
//! Every workspace path passes through `Run::resolve`, and text results longer than
//! 40,000 characters are paginated via `journal::paginate_text` with a cursor.

use crate::journal::{paginate_text, read_cursor, sha256_hex};
use crate::run::Run;
use globset::{Glob, GlobSetBuilder};
use regex::RegexBuilder;
use scoped_edit::hunk::write_atomic;
use scoped_edit::scope::resolve_scope;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::{DirEntry, WalkDir};

const MAX_PROBE_BYTES: usize = 10 * 1024 * 1024;
const MAX_GREP_FILE_BYTES: usize = 2 * 1024 * 1024;
const MAX_GREP_MATCHES: usize = 5_000;
const MAX_GREP_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
const MAX_BINARY_NAMES: usize = 50;
const MAX_VIEW_BYTES: usize = 10 * 1024 * 1024;
const BINARY_SNIFF_LEN: usize = 8192;

enum ReadMaxError {
    NotFound,
    TooLarge { size: u64, limit: usize },
    Other(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ProbeCursorMeta {
    path: String,
    hash: String,
    size: u64,
    mtime_secs: Option<u64>,
    mtime_nanos: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileFingerprint {
    size: u64,
    mtime_secs: Option<u64>,
    mtime_nanos: Option<u32>,
}

fn fingerprint_from_meta(meta: &fs::Metadata) -> FileFingerprint {
    let (mtime_secs, mtime_nanos) = match meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
    {
        Some(d) => (Some(d.as_secs()), Some(d.subsec_nanos())),
        None => (None, None),
    };
    FileFingerprint {
        size: meta.len(),
        mtime_secs,
        mtime_nanos,
    }
}

fn probe_meta_path(run: &Run, token: &str) -> PathBuf {
    run.state.join("cursors").join(format!("{token}.meta.json"))
}

fn load_probe_meta(run: &Run, token: &str) -> Option<ProbeCursorMeta> {
    let raw = fs::read(probe_meta_path(run, token)).ok()?;
    serde_json::from_slice(&raw).ok()
}

fn save_probe_meta(run: &Run, token: &str, meta: &ProbeCursorMeta) {
    if let Ok(encoded) = serde_json::to_vec(meta) {
        let _ = write_atomic(&probe_meta_path(run, token), &encoded);
    }
}

fn stat_fingerprint(run: &Run, rel: &str) -> Result<FileFingerprint, String> {
    let target = run.resolve(rel)?;
    let meta =
        fs::symlink_metadata(&target).map_err(|e| format!("cannot stat '{rel}': {e}"))?;
    if meta.file_type().is_symlink() {
        return Err(format!("refusing to follow symlink at '{rel}'"));
    }
    if !meta.is_file() {
        return Err(format!("'{rel}' is not a regular file"));
    }
    Ok(fingerprint_from_meta(&meta))
}

/// Read a workspace file up to `max` bytes, checking size on the opened file before reading
/// and refusing symlink swaps.
// Comment (workaround): replace this body with `run.read_file_max(rel, max)` (returning
// Result<Option<Vec<u8>>, String> like Run::read_file) once mcpserver-developer adds it.
fn read_file_max(run: &Run, rel: &str, max: usize) -> Result<Vec<u8>, ReadMaxError> {
    let canon_root = fs::canonicalize(&run.root).map_err(|e| {
        ReadMaxError::Other(format!(
            "cannot canonicalize run root '{}': {e}",
            run.root.display()
        ))
    })?;
    let target = run.resolve(rel).map_err(ReadMaxError::Other)?;
    let lmeta = fs::symlink_metadata(&target).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            ReadMaxError::NotFound
        } else {
            ReadMaxError::Other(format!("cannot inspect '{rel}': {e}"))
        }
    })?;
    if lmeta.file_type().is_symlink() {
        return Err(ReadMaxError::Other(format!(
            "refusing to follow symlink at '{rel}'"
        )));
    }
    if !lmeta.is_file() {
        return Err(ReadMaxError::Other(format!(
            "'{rel}' is not a regular file"
        )));
    }
    if lmeta.len() > max as u64 {
        return Err(ReadMaxError::TooLarge {
            size: lmeta.len(),
            limit: max,
        });
    }

    let file = fs::File::open(&target).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            ReadMaxError::NotFound
        } else {
            ReadMaxError::Other(format!("failed to open '{rel}': {e}"))
        }
    })?;
    let fmeta = file
        .metadata()
        .map_err(|e| ReadMaxError::Other(format!("failed to stat opened '{rel}': {e}")))?;
    if !fmeta.is_file() {
        return Err(ReadMaxError::Other(format!(
            "'{rel}' is not a regular file"
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if lmeta.dev() != fmeta.dev() || lmeta.ino() != fmeta.ino() {
            return Err(ReadMaxError::Other(format!(
                "file changed while opening '{rel}' (possible symlink swap)"
            )));
        }
    }
    let canon_after = fs::canonicalize(&target)
        .map_err(|e| ReadMaxError::Other(format!("cannot verify '{rel}': {e}")))?;
    if !canon_after.starts_with(&canon_root) {
        return Err(ReadMaxError::Other(format!(
            "path escapes run root: {rel}"
        )));
    }

    let open_len = fmeta.len();
    if open_len > max as u64 {
        return Err(ReadMaxError::TooLarge {
            size: open_len,
            limit: max,
        });
    }

    let mut buf = Vec::with_capacity(open_len as usize);
    let mut limited = file.take((max as u64).saturating_add(1));
    limited
        .read_to_end(&mut buf)
        .map_err(|e| ReadMaxError::Other(format!("failed to read '{rel}': {e}")))?;
    if buf.len() > max {
        return Err(ReadMaxError::TooLarge {
            size: buf.len() as u64,
            limit: max,
        });
    }
    Ok(buf)
}

/// Tool definitions exposed by the reading module (`probe`, `grep`, `view`).
pub fn tools() -> Vec<Value> {
    vec![
        json!({
            "name": "probe",
            "description": "Read a workspace file by line range, symbol/scope, or whole file with line numbers and SHA-256 hash. Results past 40,000 characters return in parts with a cursor; binary files are named without dumping raw bytes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Workspace-relative file path (required unless continuing with cursor)."
                    },
                    "symbol": {
                        "type": "string",
                        "description": "Symbol or scope name to extract (e.g. Type.method, fn_name, # Stage)."
                    },
                    "start_line": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "1-based inclusive start line for a line-range read."
                    },
                    "end_line": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "1-based inclusive end line for a line-range read."
                    },
                    "all": {
                        "type": "boolean",
                        "description": "Read the entire file (default when no symbol or line range is given)."
                    },
                    "cursor": {
                        "type": "string",
                        "description": "Continuation cursor returned by a previous paged probe call."
                    }
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "grep",
            "description": "Search UTF-8 files inside the run workspace with a regex pattern and optional relative globs. Never follows symlinks outside the run root; results past 40,000 characters return in parts with a cursor.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "pattern": {
                        "type": "string",
                        "description": "Regular expression pattern to match against each line (required unless continuing with cursor)."
                    },
                    "globs": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional workspace-relative glob filters (e.g. [\"*.rs\", \"src/**/*.ts\"])."
                    },
                    "case_insensitive": {
                        "type": "boolean",
                        "description": "Case-insensitive regex matching (default false)."
                    },
                    "cursor": {
                        "type": "string",
                        "description": "Continuation cursor returned by a previous paged grep call."
                    }
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "view",
            "description": "Read an image or screenshot from the run workspace and return it as base64 with its MIME type.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Workspace-relative path to an image file (png, jpeg, gif, webp, bmp, svg)."
                    }
                },
                "required": ["path"],
                "additionalProperties": false
            }
        }),
    ]
}

/// Dispatch a reading tool call inside `run`. Returns `None` for tools owned by other modules.
pub fn call(run: &Run, tool: &str, args: &Value) -> Option<Result<Value, String>> {
    match tool {
        "probe" => Some(call_probe(run, args)),
        "grep" => Some(call_grep(run, args)),
        "view" => Some(call_view(run, args)),
        _ => None,
    }
}

fn args_object(args: &Value) -> Result<&Map<String, Value>, String> {
    args.as_object()
        .ok_or_else(|| "tool arguments must be a JSON object".to_string())
}

fn opt_str<'a>(map: &'a Map<String, Value>, key: &str) -> Result<Option<&'a str>, String> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(format!("argument '{key}' must be a string")),
    }
}

fn opt_usize(map: &Map<String, Value>, key: &str) -> Result<Option<usize>, String> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let n = v
                .as_u64()
                .ok_or_else(|| format!("argument '{key}' must be a non-negative integer"))?;
            let u = usize::try_from(n)
                .map_err(|_| format!("argument '{key}' is out of range"))?;
            Ok(Some(u))
        }
    }
}

fn opt_bool(map: &Map<String, Value>, key: &str) -> Result<bool, String> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("argument '{key}' must be a boolean")),
    }
}

fn opt_string_vec(map: &Map<String, Value>, key: &str) -> Result<Vec<String>, String> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let s = item
                    .as_str()
                    .ok_or_else(|| format!("argument '{key}' must be an array of strings"))?;
                out.push(s.to_string());
            }
            Ok(out)
        }
        Some(_) => Err(format!("argument '{key}' must be an array of strings")),
    }
}

fn is_binary_bytes(bytes: &[u8]) -> bool {
    let sniff = &bytes[..bytes.len().min(BINARY_SNIFF_LEN)];
    sniff.contains(&0) || std::str::from_utf8(bytes).is_err()
}

fn format_numbered_lines(lines: &[String], lo: usize, hi: usize) -> String {
    if lo >= hi || lines.is_empty() {
        return String::new();
    }
    let hi = hi.min(lines.len());
    let width = hi.to_string().len().max(4);
    let mut out = String::new();
    for (idx, line) in lines[lo..hi].iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let line_no = lo + idx + 1;
        let _ = write!(out, "{line_no:>width$} | {line}");
    }
    out
}

fn call_probe(run: &Run, args: &Value) -> Result<Value, String> {
    let map = args_object(args)?;
    let path = opt_str(map, "path")?;
    let symbol = opt_str(map, "symbol")?;
    let start_line = opt_usize(map, "start_line")?;
    let end_line = opt_usize(map, "end_line")?;
    let all = opt_bool(map, "all")?;
    let cursor = opt_str(map, "cursor")?;

    if let Some(cur) = cursor.filter(|c| !c.is_empty()) {
        let page = read_cursor(run, cur)?;
        let token = cur.split_once(':').map(|(t, _)| t).unwrap_or("");
        let cached = if !token.is_empty() {
            load_probe_meta(run, token)
        } else {
            None
        };
        let mut resp = Map::new();
        let eff_path = path
            .filter(|s| !s.is_empty())
            .or_else(|| cached.as_ref().map(|m| m.path.as_str()));
        if let Some(p) = eff_path {
            let _ = run.resolve(p)?;
            resp.insert("path".to_string(), json!(p));
            if let Ok(fp) = stat_fingerprint(run, p) {
                let unchanged = cached.as_ref().is_some_and(|m| {
                    m.path == p
                        && m.size == fp.size
                        && m.mtime_secs.is_some()
                        && m.mtime_secs == fp.mtime_secs
                        && m.mtime_nanos == fp.mtime_nanos
                });
                if unchanged {
                    if let Some(m) = &cached {
                        resp.insert("hash".to_string(), json!(m.hash));
                        resp.insert("hash_cached".to_string(), json!(true));
                    }
                } else {
                    match read_file_max(run, p, MAX_PROBE_BYTES) {
                        Ok(bytes) => {
                            let fresh_hash = sha256_hex(&bytes);
                            resp.insert("hash".to_string(), json!(fresh_hash));
                            resp.insert("hash_cached".to_string(), json!(false));
                            if !token.is_empty() {
                                save_probe_meta(
                                    run,
                                    token,
                                    &ProbeCursorMeta {
                                        path: p.to_string(),
                                        hash: fresh_hash,
                                        size: fp.size,
                                        mtime_secs: fp.mtime_secs,
                                        mtime_nanos: fp.mtime_nanos,
                                    },
                                );
                            }
                        }
                        Err(ReadMaxError::TooLarge { size, limit }) => {
                            return Err(format!(
                                "'{p}' is {size} bytes, exceeding the probe limit of {limit} bytes (10 MB)"
                            ));
                        }
                        Err(ReadMaxError::NotFound | ReadMaxError::Other(_)) => {}
                    }
                }
            }
        }
        resp.insert("text".to_string(), json!(page.text));
        resp.insert("total_chars".to_string(), json!(page.total_chars));
        resp.insert("part".to_string(), json!(page.part));
        resp.insert("total_parts".to_string(), json!(page.total_parts));
        resp.insert("cursor".to_string(), json!(page.next_cursor));
        return Ok(Value::Object(resp));
    }

    let path = path
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "probe requires a non-empty 'path' (or 'cursor')".to_string())?;

    let has_lines = start_line.is_some() || end_line.is_some();
    if symbol.is_some() && has_lines {
        return Err("probe accepts either 'symbol' or 'start_line'/'end_line', not both".to_string());
    }
    if all && (symbol.is_some() || has_lines) {
        return Err("probe 'all' cannot be combined with 'symbol' or a line range".to_string());
    }

    let bytes = read_file_max(run, path, MAX_PROBE_BYTES).map_err(|e| match e {
        ReadMaxError::NotFound => format!("file not found: '{path}'"),
        ReadMaxError::TooLarge { size, limit } => {
            format!("'{path}' is {size} bytes, exceeding the probe limit of {limit} bytes (10 MB)")
        }
        ReadMaxError::Other(msg) => msg,
    })?;
    let hash = sha256_hex(&bytes);

    if is_binary_bytes(&bytes) {
        return Ok(json!({
            "path": path,
            "binary": true,
            "byte_len": bytes.len(),
            "hash": hash,
            "note": format!("binary file '{path}' ({} bytes) is not dumped; use view if it is an image", bytes.len())
        }));
    }

    let text = String::from_utf8(bytes)
        .map_err(|_| format!("'{path}' is not valid UTF-8"))?;
    let lines: Vec<String> = text.lines().map(String::from).collect();
    let total_lines = lines.len();

    let (lo, hi) = if let Some(sym) = symbol {
        if sym.trim().is_empty() {
            return Err("probe 'symbol' must not be empty".to_string());
        }
        if total_lines == 0 {
            return Err(format!("symbol '{sym}' not found: '{path}' is empty"));
        }
        let (lo, hi, note) = resolve_scope(path, &lines, Some(sym));
        if let Some(msg) = note {
            return Err(msg);
        }
        if lo >= hi {
            return Err(format!("symbol '{sym}' resolved to an empty range in '{path}'"));
        }
        (lo, hi)
    } else if has_lines {
        let s = start_line.unwrap_or(1);
        if s == 0 {
            return Err("probe 'start_line' must be >= 1".to_string());
        }
        if total_lines == 0 {
            return Err(format!("'{path}' is empty; requested line range is out of range"));
        }
        let e = end_line.unwrap_or(total_lines);
        if e < s {
            return Err(format!(
                "invalid line range {s}-{e}: end_line must be >= start_line"
            ));
        }
        if s > total_lines {
            return Err(format!(
                "start_line {s} exceeds '{path}' length ({total_lines} lines)"
            ));
        }
        (s - 1, e.min(total_lines))
    } else {
        (0, total_lines)
    };

    let (actual_start, actual_end) = if lo >= hi { (0, 0) } else { (lo + 1, hi) };
    let formatted = format_numbered_lines(&lines, lo, hi);
    let page = paginate_text(run, &formatted)?;

    if let Some(token) = page
        .next_cursor
        .as_deref()
        .and_then(|c| c.split_once(':'))
        .map(|(t, _)| t)
    {
        if let Ok(fp) = stat_fingerprint(run, path) {
            save_probe_meta(
                run,
                token,
                &ProbeCursorMeta {
                    path: path.to_string(),
                    hash: hash.clone(),
                    size: fp.size,
                    mtime_secs: fp.mtime_secs,
                    mtime_nanos: fp.mtime_nanos,
                },
            );
        }
    }

    Ok(json!({
        "path": path,
        "hash": hash,
        "total_lines": total_lines,
        "start_line": actual_start,
        "end_line": actual_end,
        "text": page.text,
        "total_chars": page.total_chars,
        "part": page.part,
        "total_parts": page.total_parts,
        "cursor": page.next_cursor
    }))
}

fn validate_glob(pattern: &str) -> Result<(), String> {
    let trimmed = pattern.trim();
    if trimmed.is_empty() {
        return Err("glob pattern must not be empty".to_string());
    }
    if trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || (trimmed.len() >= 2 && trimmed.as_bytes()[1] == b':')
    {
        return Err(format!("glob must be relative to run root: '{pattern}'"));
    }
    if trimmed.split(['/', '\\']).any(|seg| seg == "..") {
        return Err(format!(
            "glob must not contain parent traversal '..': '{pattern}'"
        ));
    }
    Ok(())
}

fn rel_path_string(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let mut parts = Vec::new();
    for comp in rel.components() {
        parts.push(comp.as_os_str().to_str()?);
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

fn is_git_dir(entry: &DirEntry) -> bool {
    entry.depth() > 0 && entry.file_type().is_dir() && entry.file_name() == ".git"
}

fn call_grep(run: &Run, args: &Value) -> Result<Value, String> {
    let map = args_object(args)?;
    let pattern = opt_str(map, "pattern")?;
    let globs = opt_string_vec(map, "globs")?;
    let case_insensitive = opt_bool(map, "case_insensitive")?;
    let cursor = opt_str(map, "cursor")?;

    if let Some(cur) = cursor.filter(|c| !c.is_empty()) {
        let page = read_cursor(run, cur)?;
        return Ok(json!({
            "text": page.text,
            "total_chars": page.total_chars,
            "part": page.part,
            "total_parts": page.total_parts,
            "cursor": page.next_cursor
        }));
    }

    let pattern = pattern
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "grep requires a non-empty 'pattern' (or 'cursor')".to_string())?;

    let re = RegexBuilder::new(pattern)
        .case_insensitive(case_insensitive)
        .build()
        .map_err(|e| format!("invalid regex '{pattern}': {e}"))?;

    let glob_set = if globs.is_empty() {
        None
    } else {
        let mut builder = GlobSetBuilder::new();
        for g in &globs {
            validate_glob(g)?;
            let glob = Glob::new(g).map_err(|e| format!("invalid glob '{g}': {e}"))?;
            builder.add(glob);
        }
        Some(
            builder
                .build()
                .map_err(|e| format!("failed to build glob set: {e}"))?,
        )
    };

    let canon_root = run.resolve(".")?;
    let mut match_lines = Vec::new();
    let mut binary_files = Vec::new();
    let mut binary_files_total = 0usize;
    let mut skipped_large_files = 0usize;
    let mut files_searched = 0usize;
    let mut collected_bytes = 0usize;
    let mut truncated = false;
    let mut truncation_reason: Option<String> = None;

    // Comment (invariant): follow_links(false) and filter_entry skip symlinked dirs and .git
    // folders; every file is bounded and opened via read_file_max without following links.
    'walk: for entry in WalkDir::new(&canon_root)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| !is_git_dir(e))
        .flatten()
    {
        if entry.file_type().is_dir() {
            continue;
        }
        let Some(rel) = rel_path_string(&canon_root, entry.path()) else {
            continue;
        };
        if let Some(gs) = &glob_set {
            if !gs.is_match(&rel) {
                continue;
            }
        }
        let bytes = match read_file_max(run, &rel, MAX_GREP_FILE_BYTES) {
            Ok(b) => b,
            Err(ReadMaxError::TooLarge { .. }) => {
                skipped_large_files += 1;
                continue;
            }
            Err(ReadMaxError::NotFound | ReadMaxError::Other(_)) => continue,
        };
        if is_binary_bytes(&bytes) {
            binary_files_total += 1;
            if binary_files.len() < MAX_BINARY_NAMES {
                binary_files.push(rel);
            }
            continue;
        }
        let Ok(text) = String::from_utf8(bytes) else {
            binary_files_total += 1;
            if binary_files.len() < MAX_BINARY_NAMES {
                binary_files.push(rel);
            }
            continue;
        };
        files_searched += 1;
        for (idx, line) in text.lines().enumerate() {
            if re.is_match(line) {
                if match_lines.len() >= MAX_GREP_MATCHES {
                    truncated = true;
                    truncation_reason = Some(format!(
                        "grep output truncated: stopped at {MAX_GREP_MATCHES} matches"
                    ));
                    break 'walk;
                }
                let formatted_line = format!("{rel}:{}: {line}", idx + 1);
                let added = formatted_line.len() + usize::from(!match_lines.is_empty());
                if collected_bytes + added > MAX_GREP_OUTPUT_BYTES {
                    truncated = true;
                    truncation_reason = Some(format!(
                        "grep output truncated: stopped at {MAX_GREP_OUTPUT_BYTES} bytes (2 MB) limit"
                    ));
                    break 'walk;
                }
                collected_bytes += added;
                match_lines.push(formatted_line);
            }
        }
    }

    let mut notices = Vec::new();
    if skipped_large_files > 0 {
        notices.push(format!(
            "skipped {skipped_large_files} file(s) larger than 2 MB ({MAX_GREP_FILE_BYTES} bytes)"
        ));
    }
    if let Some(reason) = &truncation_reason {
        notices.push(reason.clone());
    }
    if binary_files_total > MAX_BINARY_NAMES {
        notices.push(format!(
            "binary_files list capped at {MAX_BINARY_NAMES} of {binary_files_total} binary files"
        ));
    }

    let total_matches = match_lines.len();
    let mut formatted = match_lines.join("\n");
    if let Some(reason) = &truncation_reason {
        if !formatted.is_empty() {
            formatted.push('\n');
        }
        let _ = write!(formatted, "[{reason}]");
    }
    let page = paginate_text(run, &formatted)?;

    Ok(json!({
        "total_matches": total_matches,
        "files_searched": files_searched,
        "skipped_large_files": skipped_large_files,
        "truncated": truncated,
        "truncation_reason": truncation_reason,
        "binary_files": binary_files,
        "binary_files_total": binary_files_total,
        "binary_files_truncated": binary_files_total > MAX_BINARY_NAMES,
        "notices": notices,
        "text": page.text,
        "total_chars": page.total_chars,
        "part": page.part,
        "total_parts": page.total_parts,
        "cursor": page.next_cursor
    }))
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((input.len() + 2) / 3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn detect_image_mime(bytes: &[u8], path: &Path) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some("image/png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if bytes.starts_with(b"BM") {
        return Some("image/bmp");
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        let trimmed = text.trim_start();
        if trimmed.starts_with("<svg")
            || (trimmed.starts_with("<?xml") && trimmed.contains("<svg"))
        {
            return Some("image/svg+xml");
        }
    }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "bmp" => Some("image/bmp"),
        "svg" => Some("image/svg+xml"),
        _ => None,
    }
}

fn call_view(run: &Run, args: &Value) -> Result<Value, String> {
    let map = args_object(args)?;
    let path = opt_str(map, "path")?
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "view requires a non-empty 'path'".to_string())?;

    let bytes = read_file_max(run, path, MAX_VIEW_BYTES).map_err(|e| match e {
        ReadMaxError::NotFound => format!("file not found: '{path}'"),
        ReadMaxError::TooLarge { size, limit } => {
            format!("'{path}' is {size} bytes, exceeding maximum image size ({limit} bytes)")
        }
        ReadMaxError::Other(msg) => msg,
    })?;
    if bytes.is_empty() {
        return Err(format!("image file '{path}' is empty"));
    }

    let mime = detect_image_mime(&bytes, Path::new(path)).ok_or_else(|| {
        format!(
            "'{path}' is not a recognized image format (supported: png, jpeg, gif, webp, bmp, svg)"
        )
    })?;

    Ok(json!({
        "path": path,
        "byte_len": bytes.len(),
        "sha256": sha256_hex(&bytes),
        "image": {
            "data": base64_encode(&bytes),
            "mimeType": mime
        }
    }))
}
