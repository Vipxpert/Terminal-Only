// /llm_harness/rust/crates/harness-mcp/src/reads.rs
//! Reading inside one run: `probe`, `grep` and `view` (docs/specs/mcp-worker.md, 3.1).
//!
//! Exposes the module contract (`tools()` and `call()`) with zero static state.
//! Every workspace path passes through `Run::resolve`, and text results longer than
//! 40,000 characters are paginated via `journal::paginate_text` with a cursor.

use crate::journal::{paginate_text, read_cursor, sha256_hex};
use crate::run::Run;
use globset::{Glob, GlobMatcher, GlobSetBuilder};
use regex::RegexBuilder;
use scoped_edit::hunk::write_atomic;
use scoped_edit::scope::resolve_scope;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::{DirEntry, WalkDir};

const MAX_PROBE_BYTES: usize = 10 * 1024 * 1024;
const MAX_GREP_FILE_BYTES: usize = 2 * 1024 * 1024;
const MAX_GREP_MATCHES: usize = 5_000;
const MAX_GREP_OUTPUT_BYTES: usize = 256 * 1024;
const GREP_LONG_LINE_BYTES: usize = 500;
const GREP_WINDOW_BYTES: usize = 80;
const GREP_MAX_WINDOW_BYTES: usize = 400;
const GREP_WINDOWS_PER_LINE: usize = 3;
const PROBE_LINE_CHARS: usize = 2_000;
const MAX_BINARY_NAMES: usize = 50;
const MAX_VIEW_BYTES: usize = 10 * 1024 * 1024;
const BINARY_SNIFF_LEN: usize = 8192;
const DEFAULT_FIND_LIST_DEPTH: usize = 1;
const DEFAULT_FIND_SEARCH_DEPTH: usize = 8;
const MAX_FIND_DEPTH: usize = 20;
const DEFAULT_FIND_ENTRIES: usize = 200;
const MAX_FIND_ENTRIES: usize = 1_000;

struct ReadTarget {
    target_run: Run,
    inner_rel: String,
    is_repo: bool,
}

fn normalize_rel_segments(rel: &str) -> Result<Vec<&str>, String> {
    if rel.contains('\0') {
        return Err("path contains NUL byte".to_string());
    }
    if rel.starts_with('/')
        || rel.starts_with('\\')
        || (rel.len() >= 2 && rel.as_bytes()[1] == b':')
        || Path::new(rel).is_absolute()
    {
        return Err(format!("absolute path is not allowed: {rel}"));
    }
    let mut segments = Vec::new();
    for seg in rel.split(['/', '\\']) {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(format!("parent traversal '..' is not allowed: {rel}"));
        }
        segments.push(seg);
    }
    Ok(segments)
}

/// Build a read-only `Run` view rooted at `RunConfig.repo_dir`, enforcing non-overlap with `run.state`.
fn open_repo_run(run: &Run) -> Result<Run, String> {
    let cfg = run.load_config()?;
    let repo_dir = cfg.repo_dir.ok_or_else(|| NO_REPO.to_string())?;
    let canon_repo = fs::canonicalize(&repo_dir).map_err(|_| format!("{NO_REPO} (its project folder can not be opened)"))?;
    if !canon_repo.is_dir() {
        return Err(format!("{NO_REPO} (its project folder is not a folder)"));
    }
    // Comment (invariant): repo_dir must never overlap run.state so state/run.json stays unreachable through repo/.
    if let Ok(canon_state) = fs::canonicalize(&run.state) {
        if canon_repo.starts_with(&canon_state) || canon_state.starts_with(&canon_repo) {
            return Err("run repo_dir must not overlap run state".to_string());
        }
    }
    Ok(Run {
        id: run.id.clone(),
        root: canon_repo,
        state: run.state.clone(),
    })
}

fn optional_repo_run(run: &Run) -> Result<Option<Run>, String> {
    let cfg = run.load_config()?;
    if cfg.repo_dir.is_none() {
        return Ok(None);
    }
    open_repo_run(run).map(Some)
}

/// Route `repo` / `repo/...` paths to the read-only repo_dir and all other paths to `run.root`.
fn resolve_read_target(run: &Run, rel: &str) -> Result<ReadTarget, String> {
    let segments = normalize_rel_segments(rel)?;
    let secret = || format!("'{rel}' is a secret file (keys, tokens or .git), or a link to one: it is never read, listed or searched");
    if is_secret_path(rel) {
        return Err(secret());
    }
    let target = if segments.first().copied() == Some("repo") {
        let target_run = open_repo_run(run)?;
        let inner_rel = if segments.len() == 1 {
            ".".to_string()
        } else {
            segments[1..].join("/")
        };
        ReadTarget {
            target_run,
            inner_rel,
            is_repo: true,
        }
    } else {
        ReadTarget {
            target_run: run.clone(),
            inner_rel: rel.to_string(),
            is_repo: false,
        }
    };
    if leads_to_secret(&target.target_run, &target.inner_rel) {
        return Err(secret());
    }
    Ok(target)
}

// Comment (invariant): reads follow a link that stays inside the root, so a link named notes.txt that ends at .env is as secret as .env itself; the name the caller gave is not enough
fn leads_to_secret(target: &Run, inner_rel: &str) -> bool {
    if is_secret_path(inner_rel) {
        return true;
    }
    let (Ok(root), Ok(abs)) = (target.resolve("."), target.resolve(inner_rel)) else {
        return false;
    };
    let real = fs::canonicalize(&abs).unwrap_or(abs);
    real.strip_prefix(&root)
        .ok()
        .map(|r| r.to_string_lossy().replace('\\', "/"))
        .is_some_and(|r| is_secret_path(&r))
}

fn path_mentions(raw: &str, name: &str) -> bool {
    raw.split(['/', '\\']).any(|seg| seg == name)
}

fn glob_targets_repo(pattern: &str) -> bool {
    pattern
        .trim()
        .split(['/', '\\'])
        .find(|seg| !seg.is_empty() && *seg != ".")
        == Some("repo")
}

const NO_REPO: &str = "this run has no repo: it was made without a project folder (--repo-dir), so there is no repo/ to read";

// Comment (decision): files that commonly hold keys or tokens are never read, listed or searched, in the workspace and in repo/ alike; .git goes as a whole, since its config can hold a token; example env files stay readable
fn is_secret_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    if matches!(n.as_str(), ".env.example" | ".env.sample" | ".env.template") {
        return false;
    }
    n == ".env"
        || n.starts_with(".env.")
        || matches!(n.as_str(), ".git-credentials" | ".netrc" | "_netrc" | ".npmrc" | ".pypirc" | ".pgpass" | "credentials.json")
        || ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"].iter().any(|k| n.starts_with(k))
        || [".pem", ".key", ".p12", ".pfx", ".keystore", ".jks"].iter().any(|e| n.ends_with(e))
}

fn is_secret_path(rel: &str) -> bool {
    rel.split(['/', '\\']).any(|s| s.eq_ignore_ascii_case(".git"))
        || rel.rsplit(['/', '\\']).next().is_some_and(is_secret_name)
}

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

/// Read a workspace file up to `max` bytes through [`Run::read_file_max`], which refuses links on the opened file itself.
fn read_file_max(run: &Run, rel: &str, max: usize) -> Result<Vec<u8>, ReadMaxError> {
    let target = run.resolve(rel).map_err(ReadMaxError::Other)?;
    if let Ok(meta) = fs::symlink_metadata(&target) {
        if meta.is_file() && meta.len() > max as u64 {
            return Err(ReadMaxError::TooLarge { size: meta.len(), limit: max });
        }
    }
    match run.read_file_max(rel, max) {
        Ok(Some(bytes)) => Ok(bytes),
        Ok(None) => Err(ReadMaxError::NotFound),
        Err(why) => Err(ReadMaxError::Other(why)),
    }
}

/// Tool definitions exposed by the reading module (`probe`, `grep`, `view`, `find`).
pub fn tools() -> Vec<Value> {
    vec![
        json!({
            "name": "probe",
            "description": "Read a workspace or read-only repo/ file by line range, symbol/scope, or whole file with line numbers and SHA-256 hash. Results past 40,000 characters return in parts with a cursor; binary files are named without dumping raw bytes; directories point to the find tool.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Workspace-relative or repo/-prefixed file path (required unless continuing with cursor)."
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
                    "column": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "1-based character column each line starts from (default 1). A line longer than 2,000 characters is cut and names the column to read on from."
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
            "description": "Search UTF-8 files inside the run workspace and read-only repo/ folder with a regex pattern and optional path or relative globs. Never follows symlinks outside the run or repo root; results past 40,000 characters return in parts with a cursor.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "pattern": {
                        "type": "string",
                        "description": "Regular expression pattern to match against each line (required unless continuing with cursor)."
                    },
                    "path": {
                        "type": "string",
                        "description": "Optional workspace-relative or repo/-prefixed folder/file to restrict the search."
                    },
                    "globs": {
                        "anyOf": [
                            { "type": "array", "items": { "type": "string" } },
                            { "type": "string" }
                        ],
                        "description": "Optional relative glob filters: one as a string (e.g. \"*.json\") or several as a list (e.g. [\"*.rs\", \"repo/src/**/*.ts\"])."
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
            "description": "Read an image or screenshot from the run workspace or read-only repo/ folder and return it as base64 with its MIME type.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Workspace-relative or repo/-prefixed path to an image file (png, jpeg, gif, webp, bmp, svg)."
                    }
                },
                "required": ["path"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "find",
            "description": "List entries in a folder or find files by name/glob pattern under the run workspace or read-only repo/ folder. Skips .git and node_modules unless asked by name, caps depth and entries with an explicit truncation notice, and paginates past 40,000 characters.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Workspace-relative or repo/-prefixed folder to inspect (default \".\")."
                    },
                    "pattern": {
                        "type": "string",
                        "description": "Optional glob pattern matched against file name or relative path (e.g. \"*.ts\", \"src/**/*.json\")."
                    },
                    "max_depth": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Maximum folder depth to descend (default 1 when listing, 8 when searching with pattern; capped at 20)."
                    },
                    "max_entries": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Maximum number of entries to return (default 200; capped at 1000)."
                    },
                    "cursor": {
                        "type": "string",
                        "description": "Continuation cursor returned by a previous paged find call."
                    }
                },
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
        "find" => Some(call_find(run, args)),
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
    let wrong = || {
        format!(
            "argument '{key}' must be a string or a list of strings, e.g. \"*.json\" or [\"*.rs\", \"repo/src/**/*.ts\"]"
        )
    };
    match map.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::String(s)) if s.is_empty() => Ok(Vec::new()),
        Some(Value::String(s)) => Ok(vec![s.clone()]),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let s = item.as_str().ok_or_else(wrong)?;
                out.push(s.to_string());
            }
            Ok(out)
        }
        Some(_) => Err(wrong()),
    }
}

fn is_binary_bytes(bytes: &[u8]) -> bool {
    let sniff = &bytes[..bytes.len().min(BINARY_SNIFF_LEN)];
    sniff.contains(&0) || std::str::from_utf8(bytes).is_err()
}

fn format_numbered_lines(lines: &[String], lo: usize, hi: usize, column: usize, path: &str) -> String {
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
        let shown = clip_line(line, column, path, line_no);
        let _ = write!(out, "{line_no:>width$} | {shown}");
    }
    out
}

// Comment (decision): one very long line (a minified bundle, a one-line JSON) is shown from `column` for 2,000 characters and says where to read on, so a probe never floods the chat with it (pla: 30 KB from one pack line)
fn clip_line(line: &str, column: usize, path: &str, line_no: usize) -> String {
    if column <= 1 && line.len() <= PROBE_LINE_CHARS {
        return line.to_string();
    }
    let skip = column.saturating_sub(1);
    let start = if skip == 0 {
        Some(0)
    } else {
        line.char_indices().nth(skip).map(|(b, _)| b)
    };
    let Some(start) = start else {
        return format!("[the line has {} chars, fewer than column {column}]", line.chars().count());
    };
    let rest = &line[start..];
    let mut out = String::new();
    if skip > 0 {
        let _ = write!(out, "[from column {column}] ");
    }
    match rest.char_indices().nth(PROBE_LINE_CHARS).map(|(b, _)| b) {
        None => out.push_str(rest),
        Some(end) => {
            out.push_str(&rest[..end]);
            let left = rest[end..].chars().count();
            let next = column.max(1) + PROBE_LINE_CHARS;
            let _ = write!(
                out,
                " [line cut: {left} more chars; read on with probe path=\"{path}\" start_line={line_no} end_line={line_no} column={next}]"
            );
        }
    }
    out
}

// Comment (decision): a match in a very long line is shown as a window around it with its column and what was left out, at most 3 windows a line with every match counted, so one line can not flood the answer (pla: 600 KB over 19 pages from one library.json line)
fn grep_line_entries(file: &str, line_no: usize, line: &str, re: &regex::Regex) -> (usize, Vec<String>) {
    let spans: Vec<(usize, usize)> = re.find_iter(line).map(|m| (m.start(), m.end())).collect();
    let count = spans.len().max(1);
    if line.len() <= GREP_LONG_LINE_BYTES {
        return (count, vec![format!("{file}:{line_no}: {line}")]);
    }
    let line_chars = line.chars().count();
    let mut out = Vec::new();
    let mut shown = 0usize;
    let mut covered_to = 0usize;
    let mut next_unshown: Option<usize> = None;
    for &(s, e) in &spans {
        if s < covered_to {
            shown += 1;
            continue;
        }
        if out.len() >= GREP_WINDOWS_PER_LINE {
            next_unshown = Some(s);
            break;
        }
        let mut ws = s.saturating_sub(GREP_WINDOW_BYTES);
        while !line.is_char_boundary(ws) {
            ws -= 1;
        }
        let mut we = (e + GREP_WINDOW_BYTES).min(line.len()).min(ws + GREP_MAX_WINDOW_BYTES);
        while we < line.len() && !line.is_char_boundary(we) {
            we += 1;
        }
        let col = line[..s].chars().count() + 1;
        let before = line[..ws].chars().count();
        let after = line_chars - before - line[ws..we].chars().count();
        out.push(format!(
            "{file}:{line_no}:{col}: [{before} chars before] {} [{after} chars after]",
            &line[ws..we]
        ));
        shown += 1;
        covered_to = we;
    }
    if let Some(s) = next_unshown {
        let col = line[..s].chars().count() + 1;
        out.push(format!(
            "{file}:{line_no}: [{} matches in this line of {line_chars} chars, {shown} shown; read on with probe path=\"{file}\" start_line={line_no} end_line={line_no} column={}]",
            spans.len(),
            col.saturating_sub(GREP_WINDOW_BYTES).max(1)
        ));
    }
    (count, out)
}

fn call_probe(run: &Run, args: &Value) -> Result<Value, String> {
    let map = args_object(args)?;
    let path = opt_str(map, "path")?;
    let symbol = opt_str(map, "symbol")?;
    let start_line = opt_usize(map, "start_line")?;
    let end_line = opt_usize(map, "end_line")?;
    let all = opt_bool(map, "all")?;
    let cursor = opt_str(map, "cursor")?;
    let column = opt_usize(map, "column")?.unwrap_or(1);
    if column == 0 {
        return Err("probe 'column' must be >= 1".to_string());
    }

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
            let target = resolve_read_target(run, p)?;
            let _ = target.target_run.resolve(&target.inner_rel)?;
            resp.insert("path".to_string(), json!(p));
            if let Ok(fp) = stat_fingerprint(&target.target_run, &target.inner_rel) {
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
                    match read_file_max(&target.target_run, &target.inner_rel, MAX_PROBE_BYTES) {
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

    let target = resolve_read_target(run, path)?;
    let resolved = target.target_run.resolve(&target.inner_rel)?;
    if let Ok(meta) = fs::symlink_metadata(&resolved) {
        if meta.file_type().is_dir() {
            return Ok(json!({
                "path": path,
                "is_dir": true,
                "suggested_tool": "find",
                "note": format!(
                    "'{path}' is a directory; use the 'find' tool (for example find with path '{path}') to list entries or search by pattern."
                )
            }));
        }
    }

    let bytes = read_file_max(&target.target_run, &target.inner_rel, MAX_PROBE_BYTES).map_err(|e| match e {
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
    let formatted = format_numbered_lines(&lines, lo, hi, column, path);
    let page = paginate_text(run, &formatted)?;

    if let Some(token) = page
        .next_cursor
        .as_deref()
        .and_then(|c| c.split_once(':'))
        .map(|(t, _)| t)
    {
        if let Ok(fp) = stat_fingerprint(&target.target_run, &target.inner_rel) {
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

fn should_skip_dir(
    entry: &DirEntry,
    include_git: bool,
    include_nm: bool,
    skip_top_repo: bool,
) -> bool {
    if entry.depth() == 0 || !entry.file_type().is_dir() {
        return false;
    }
    let name = entry.file_name();
    if skip_top_repo && entry.depth() == 1 && name == "repo" {
        return true;
    }
    (name == ".git" && !include_git) || (name == "node_modules" && !include_nm)
}

fn call_grep(run: &Run, args: &Value) -> Result<Value, String> {
    let map = args_object(args)?;
    let pattern = opt_str(map, "pattern")?;
    let path = opt_str(map, "path")?;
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

    let globs_want_nm = globs.iter().any(|g| path_mentions(g, "node_modules"));
    let globs_want_repo = globs.iter().any(|g| glob_targets_repo(g));

    let mut scan_roots: Vec<(Run, PathBuf, PathBuf, String, bool, bool)> = Vec::new();
    if let Some(p) = path.filter(|s| !s.trim().is_empty() && s.trim() != ".") {
        let target = resolve_read_target(run, p)?;
        let canon_target = target.target_run.resolve(".")?;
        let start_abs = target.target_run.resolve(&target.inner_rel)?;
        if fs::symlink_metadata(&start_abs).is_err() {
            return Err(format!("path not found: '{p}'"));
        }
        let prefix = if target.is_repo {
            "repo".to_string()
        } else {
            String::new()
        };
        let include_nm = path_mentions(p, "node_modules") || globs_want_nm;
        scan_roots.push((target.target_run, canon_target, start_abs, prefix, include_nm, false));
    } else {
        let maybe_repo = optional_repo_run(run)?;
        if globs_want_repo && maybe_repo.is_none() {
            return Err("this run has no repo".to_string());
        }
        let canon_root = run.resolve(".")?;
        scan_roots.push((
            run.clone(),
            canon_root.clone(),
            canon_root,
            String::new(),
            globs_want_nm,
            maybe_repo.is_some(),
        ));
        if let Some(rr) = maybe_repo {
            let canon_repo = rr.resolve(".")?;
            scan_roots.push((
                rr,
                canon_repo.clone(),
                canon_repo,
                "repo".to_string(),
                globs_want_nm,
                false,
            ));
        }
    }

    let mut match_lines = Vec::new();
    let mut match_count = 0usize;
    let mut binary_files = Vec::new();
    let mut binary_files_total = 0usize;
    let mut skipped_large_files = 0usize;
    let mut skipped_secret_files = 0usize;
    let mut files_searched = 0usize;
    let mut collected_bytes = 0usize;
    let mut truncated = false;
    let mut truncation_reason: Option<String> = None;

    // Comment (invariant): follow_links(false) and filter_entry skip symlinked dirs, .git, and
    // unrequested node_modules; every file is bounded and opened via read_file_max without following links.
    'walk: for (target_run, canon_target, start_abs, prefix, include_nm, skip_top_repo) in
        &scan_roots
    {
        for entry in WalkDir::new(start_abs)
            .follow_links(false)
            .sort_by_file_name()
            .into_iter()
            .filter_entry(|e| !should_skip_dir(e, false, *include_nm, *skip_top_repo))
            .flatten()
        {
            if entry.file_type().is_dir() {
                continue;
            }
            let Some(inner_rel) = rel_path_string(canon_target, entry.path()) else {
                continue;
            };
            let display_rel = if prefix.is_empty() {
                inner_rel.clone()
            } else {
                format!("{prefix}/{inner_rel}")
            };
            if let Some(gs) = &glob_set {
                if !gs.is_match(&display_rel) {
                    continue;
                }
            }
            if leads_to_secret(target_run, &inner_rel) {
                skipped_secret_files += 1;
                continue;
            }
            let bytes = match read_file_max(target_run, &inner_rel, MAX_GREP_FILE_BYTES) {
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
                    binary_files.push(display_rel);
                }
                continue;
            }
            let Ok(text) = String::from_utf8(bytes) else {
                binary_files_total += 1;
                if binary_files.len() < MAX_BINARY_NAMES {
                    binary_files.push(display_rel);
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
                    let (count, entries) = grep_line_entries(&display_rel, idx + 1, line, &re);
                    match_count += count;
                    let formatted_line = entries.join("\n");
                    let added = formatted_line.len() + usize::from(!match_lines.is_empty());
                    if collected_bytes + added > MAX_GREP_OUTPUT_BYTES {
                        truncated = true;
                        truncation_reason = Some(format!(
                            "grep output truncated: stopped at {} KB, the limit for one answer; narrow the pattern, path or globs",
                            MAX_GREP_OUTPUT_BYTES / 1024
                        ));
                        break 'walk;
                    }
                    collected_bytes += added;
                    match_lines.push(formatted_line);
                }
            }
        }
    }

    let mut notices = Vec::new();
    if skipped_large_files > 0 {
        notices.push(format!(
            "skipped {skipped_large_files} file(s) larger than 2 MB ({MAX_GREP_FILE_BYTES} bytes)"
        ));
    }
    if skipped_secret_files > 0 {
        notices.push(format!("skipped {skipped_secret_files} secret file(s) (keys, tokens), which are never searched"));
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
        "match_count": match_count,
        "files_searched": files_searched,
        "skipped_large_files": skipped_large_files,
        "skipped_secret_files": skipped_secret_files,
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

/// List a folder, or find entries by name or relative-path glob, in the workspace or the read-only repo/; links are named, never followed.
fn call_find(run: &Run, args: &Value) -> Result<Value, String> {
    let map = args_object(args)?;
    let path = opt_str(map, "path")?;
    let pattern = opt_str(map, "pattern")?.map(str::trim).filter(|s| !s.is_empty());
    let depth_arg = opt_usize(map, "max_depth")?;
    let entries_arg = opt_usize(map, "max_entries")?;
    if let Some(cur) = opt_str(map, "cursor")?.filter(|c| !c.is_empty()) {
        let page = read_cursor(run, cur)?;
        return Ok(json!({
            "text": page.text,
            "total_chars": page.total_chars,
            "part": page.part,
            "total_parts": page.total_parts,
            "cursor": page.next_cursor
        }));
    }
    if depth_arg == Some(0) || entries_arg == Some(0) {
        return Err("find 'max_depth' and 'max_entries' must be at least 1".to_string());
    }
    let max_depth = depth_arg
        .unwrap_or(if pattern.is_some() { DEFAULT_FIND_SEARCH_DEPTH } else { DEFAULT_FIND_LIST_DEPTH })
        .min(MAX_FIND_DEPTH);
    let max_entries = entries_arg.unwrap_or(DEFAULT_FIND_ENTRIES).min(MAX_FIND_ENTRIES);
    let matcher: Option<(GlobMatcher, bool)> = match pattern {
        Some(p) => {
            validate_glob(p)?;
            let m = Glob::new(p).map_err(|e| format!("invalid glob '{p}': {e}"))?.compile_matcher();
            Some((m, p.contains('/') || p.contains('\\')))
        }
        None => None,
    };
    let include_nm = path.is_some_and(|p| path_mentions(p, "node_modules")) || pattern.is_some_and(|p| p.contains("node_modules"));

    // (run, canonical root, start folder, display prefix, depth below the start, hide a workspace folder named repo)
    let mut roots: Vec<(Run, PathBuf, PathBuf, String, usize, bool)> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    let shown = path.map(str::trim).filter(|s| !s.is_empty() && *s != "." && *s != "./");
    match shown {
        Some(p) => {
            let target = resolve_read_target(run, p)?;
            let canon = target.target_run.resolve(".")?;
            let start = target.target_run.resolve(&target.inner_rel)?;
            let meta = fs::symlink_metadata(&start).map_err(|_| format!("path not found: '{p}'"))?;
            if meta.file_type().is_symlink() {
                return Err(format!("'{p}' is a link; find never follows links"));
            }
            if !meta.is_dir() {
                return Err(format!("'{p}' is a file, not a folder; read it with probe"));
            }
            let prefix = if target.is_repo { "repo".to_string() } else { String::new() };
            roots.push((target.target_run, canon, start, prefix, max_depth, false));
        }
        None => {
            let canon = run.resolve(".")?;
            let repo = optional_repo_run(run)?;
            roots.push((run.clone(), canon.clone(), canon, String::new(), max_depth, repo.is_some()));
            if let Some(rr) = repo {
                // Comment (decision): the read-only project folder shows as repo/ at the top of the workspace, so a worker can find what to read there
                if matcher.as_ref().map_or(true, |(m, _)| m.is_match("repo")) {
                    lines.push("dir   repo/  (the project, read only)".to_string());
                }
                if max_depth > 1 {
                    let canon_repo = rr.resolve(".")?;
                    roots.push((rr, canon_repo.clone(), canon_repo, "repo".to_string(), max_depth - 1, false));
                }
            }
        }
    }

    let (mut truncated, mut secret, mut deeper) = (false, 0usize, 0usize);
    'walk: for (target, canon, start, prefix, depth, hide_repo) in &roots {
        for entry in WalkDir::new(start)
            .min_depth(1)
            .max_depth(*depth)
            .follow_links(false)
            .sort_by_file_name()
            .into_iter()
            .filter_entry(|e| !should_skip_dir(e, false, include_nm, *hide_repo))
            .flatten()
        {
            let Some(inner) = rel_path_string(canon, entry.path()) else { continue };
            if leads_to_secret(target, &inner) {
                secret += 1;
                continue;
            }
            let shown_rel = if prefix.is_empty() { inner } else { format!("{prefix}/{inner}") };
            let kind = entry.file_type();
            if kind.is_dir() && entry.depth() == *depth {
                deeper += 1;
            }
            if let Some((m, by_path)) = &matcher {
                let name = entry.file_name().to_string_lossy();
                if !(if *by_path { m.is_match(&shown_rel) } else { m.is_match(name.as_ref()) }) {
                    continue;
                }
            }
            if lines.len() >= max_entries {
                truncated = true;
                break 'walk;
            }
            lines.push(if kind.is_symlink() {
                format!("link  {shown_rel}  (not followed)")
            } else if kind.is_dir() {
                format!("dir   {shown_rel}/")
            } else {
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                format!("file  {shown_rel}  ({size} bytes)")
            });
        }
    }

    let mut notices = Vec::new();
    if truncated {
        notices.push(format!("stopped at {max_entries} entries (max_entries); narrow the path or the pattern, or raise max_entries up to {MAX_FIND_ENTRIES}"));
    }
    if deeper > 0 {
        notices.push(format!("{deeper} folder(s) at depth {max_depth} were not opened; raise max_depth (up to {MAX_FIND_DEPTH}) or find inside one of them"));
    }
    if secret > 0 {
        notices.push(format!("{secret} secret file(s) or .git folder(s) left out; they are never read"));
    }
    let entries = lines.len();
    let mut text = lines.join("\n");
    for n in &notices {
        let _ = write!(text, "\n[{n}]");
    }
    let page = paginate_text(run, &text)?;
    Ok(json!({
        "path": shown.unwrap_or("."),
        "entries": entries,
        "truncated": truncated,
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

    let target = resolve_read_target(run, path)?;
    let bytes = read_file_max(&target.target_run, &target.inner_rel, MAX_VIEW_BYTES).map_err(|e| match e {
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
