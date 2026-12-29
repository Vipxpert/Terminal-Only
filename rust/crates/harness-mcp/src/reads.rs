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
use scoped_edit::scope::resolve_scope;
use serde_json::{json, Map, Value};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use walkdir::WalkDir;

const MAX_VIEW_BYTES: usize = 10 * 1024 * 1024;
const BINARY_SNIFF_LEN: usize = 8192;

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
        let mut resp = Map::new();
        if let Some(p) = path.filter(|s| !s.is_empty()) {
            let resolved = run.resolve(p)?;
            resp.insert("path".to_string(), json!(p));
            if let Ok(bytes) = fs::read(&resolved) {
                resp.insert("hash".to_string(), json!(sha256_hex(&bytes)));
            }
        }
        let page = read_cursor(run, cur)?;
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

    let resolved = run.resolve(path)?;
    let meta = fs::metadata(&resolved)
        .map_err(|e| format!("cannot access '{path}': {e}"))?;
    if !meta.is_file() {
        return Err(format!("'{path}' is not a regular file"));
    }

    let bytes = fs::read(&resolved).map_err(|e| format!("failed to read '{path}': {e}"))?;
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
    let mut files_searched = 0usize;

    // Comment (invariant): follow_links(false) stops WalkDir from entering symlinked directories
    // outside run.root, and every file still passes through run.resolve(&rel) before any read.
    for entry in WalkDir::new(&canon_root)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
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
        let Ok(resolved) = run.resolve(&rel) else {
            continue;
        };
        if !resolved.is_file() {
            continue;
        }
        let Ok(bytes) = fs::read(&resolved) else {
            continue;
        };
        if is_binary_bytes(&bytes) {
            binary_files.push(rel);
            continue;
        }
        let Ok(text) = String::from_utf8(bytes) else {
            binary_files.push(rel);
            continue;
        };
        files_searched += 1;
        for (idx, line) in text.lines().enumerate() {
            if re.is_match(line) {
                match_lines.push(format!("{rel}:{}: {line}", idx + 1));
            }
        }
    }

    let total_matches = match_lines.len();
    let formatted = match_lines.join("\n");
    let page = paginate_text(run, &formatted)?;

    Ok(json!({
        "total_matches": total_matches,
        "files_searched": files_searched,
        "binary_files": binary_files,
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

    let resolved = run.resolve(path)?;
    let meta = fs::metadata(&resolved)
        .map_err(|e| format!("cannot access '{path}': {e}"))?;
    if !meta.is_file() {
        return Err(format!("'{path}' is not a regular file"));
    }
    if meta.len() == 0 {
        return Err(format!("image file '{path}' is empty"));
    }
    if meta.len() > MAX_VIEW_BYTES as u64 {
        return Err(format!(
            "'{path}' is {} bytes, exceeding maximum image size ({MAX_VIEW_BYTES} bytes)",
            meta.len()
        ));
    }

    let bytes = fs::read(&resolved).map_err(|e| format!("failed to read '{path}': {e}"))?;
    let mime = detect_image_mime(&bytes, &resolved).ok_or_else(|| {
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
