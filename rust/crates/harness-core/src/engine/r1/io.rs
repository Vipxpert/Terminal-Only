// /llm_harness/rust/crates/harness-core/src/engine/r1/io.rs
//! harness.py L79-205 (Stage: IO helpers): json files, byte-exact text round trips, the harness's own write log, safe paths
//! and the payload decoder.

use super::consts::*;
use super::pyos::*;
use super::stubs::{sessions_path, CURRENT_SESSION};
use crate::engine::common;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Write as _;
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::thread::sleep;
use std::time::Duration;

pub fn norm_nl(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

/// harness.py load_json (engine::common holds the same retry loop).
// Comment (constraint): on Windows a reader's open() is refused for a moment while another chat replaces the file, and returning the default then read a live sessions.json as "no scope"; try again a few times before giving up
pub fn load_json(path: &str, default: Value) -> Value {
    common::load_json(Path::new(path), default)
}

/// harness.py save_json: indent=1, ensure_ascii, replaced in one step, then the session tree hook.
// Comment (invariant): other chats read these files without the state lock, so a file must never be seen half-written (an empty sessions.json read as "no scope" refused a chat its own change); write a temp file and replace the target in one step
// Comment (decision): Python raises the OSError a failed write gives, which ends the run; the port panics the same way
pub fn save_json(path: &str, obj: &Value) {
    if let Err(e) = common::save_json(Path::new(path), obj) {
        let said = e.to_string();
        let denied = ["(os error 5)", "(os error 13)"].iter().any(|c| said.contains(c));
        panic!("OSError: {}{}", said, if denied { ". The harness may not write there: in an AI app's terminal sandbox (Antigravity), its folder needs an Allow rule, and a chat opened before the rule was added has to be started again" } else { "" });
    }
}

/// What decode_bytes keeps about a file so untouched lines round-trip byte-exact.
#[derive(Clone, Debug, PartialEq)]
pub struct Meta {
    pub eol: String,
    pub bom: bool,
}

// Comment (workaround): Rust strings cannot hold the lone surrogates Python's surrogateescape makes, so each byte it keeps (0x80-0xFF) becomes U+10FF00 + byte (private use) and encode_text turns it back into that byte
const ESC_BASE: u32 = 0x10FF00;

fn decode_surrogateescape(raw: &[u8]) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    loop {
        match std::str::from_utf8(rest) {
            Ok(s) => {
                out.push_str(s);
                return out;
            }
            Err(e) => {
                let good = e.valid_up_to();
                out.push_str(std::str::from_utf8(&rest[..good]).unwrap());
                let bad = e.error_len().unwrap_or(rest.len() - good);
                for &b in &rest[good..good + bad] {
                    out.push(char::from_u32(ESC_BASE + b as u32).unwrap());
                }
                rest = &rest[good + bad..];
            }
        }
    }
}

pub fn encode_surrogateescape(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut buf = [0u8; 4];
    for c in s.chars() {
        let u = c as u32;
        if (ESC_BASE + 0x80..=ESC_BASE + 0xFF).contains(&u) {
            out.push((u - ESC_BASE) as u8);
        } else {
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
        }
    }
    out
}

/// Bytes -> (LF text, meta). Meta keeps EOL style and BOM so untouched lines round-trip byte-exact.
pub fn decode_bytes(raw: &[u8]) -> (String, Meta) {
    let mut text = decode_surrogateescape(raw);
    let bom = text.starts_with('\u{feff}');
    if bom {
        text.remove(0);
    }
    let crlf = text.matches("\r\n").count();
    let eol = if crlf > 0 && crlf * 2 >= text.matches('\n').count() { "\r\n" } else { "\n" };
    (norm_nl(&text), Meta { eol: eol.into(), bom })
}

pub fn encode_text(text: &str, meta: &Meta) -> Vec<u8> {
    let mut body = format!("{}\n", text.trim_end_matches('\n'));
    if meta.eol != "\n" {
        body = body.replace('\n', &meta.eol);
    }
    if meta.bom {
        body.insert(0, '\u{feff}');
    }
    encode_surrogateescape(&body)
}

pub fn default_meta(rel: &str) -> Meta {
    let l = rel.to_lowercase();
    Meta { eol: if l.ends_with(".bat") || l.ends_with(".cmd") { "\r\n" } else { "\n" }.into(), bom: false }
}

pub fn read_bytes(rel: &str) -> std::io::Result<Vec<u8>> {
    std::fs::read(rel)
}

pub fn writes_log_path() -> String {
    os_path_join(&[&os_path_dirname(&sessions_path()), "writes.log"])
}

/// Record that the harness itself wrote a file (path, content hash, time, session), so a @RUN scope alert can tell another session's own edit from a change the command made.
pub fn log_harness_write(rel: &str, data: &[u8]) {
    let path = rel.replace('\\', "/").trim_start_matches('/').to_string();
    if crate::storage::in_memory_dir(&path) || path.starts_with(".git/") {
        return;
    }
    let _ = (|| -> std::io::Result<()> {
        let log = writes_log_path();
        let d = os_path_dirname(&log);
        makedirs(if d.is_empty() { "." } else { &d })?;
        let s = CURRENT_SESSION.lock().unwrap().clone().unwrap_or_default();
        // Comment (constraint): json.dumps keeps the dict's insertion order (path, sha, t, s), which a sorted serde map would not
        let line = format!(
            "{{\"path\": {}, \"sha\": {}, \"t\": {}, \"s\": {}}}\n",
            common::dumps(&json!(path), None, false),
            common::dumps(&json!(sha_bytes(Some(data))), None, false),
            common::dumps(&json!(common::now()), None, false),
            common::dumps(&json!(s), None, false)
        );
        let mut f = std::fs::OpenOptions::new().append(true).create(true).open(&log)?;
        f.write_all(py_text_nl(&line).as_bytes())?;
        drop(f);
        if os_path_getsize(&log)? > 262144 {
            let text = norm_nl(&std::fs::read_to_string(&log)?);
            let all = py_splitlines(&text);
            let keep = &all[all.len().saturating_sub(400)..];
            std::fs::write(&log, py_text_nl(&(keep.join("\n") + "\n")))?;
        }
        Ok(())
    })();
}

/// Record a deletion tombstone in writes.log so concurrent @RUN scope checks do not blame a sibling's @DELETE_FILE/@RENAME.
pub fn log_harness_delete(rel: &str) {
    let path = rel.replace('\\', "/").trim_start_matches('/').to_string();
    if crate::storage::in_memory_dir(&path) || path.starts_with(".git/") {
        return;
    }
    let _ = (|| -> std::io::Result<()> {
        let log = writes_log_path();
        let d = os_path_dirname(&log);
        makedirs(if d.is_empty() { "." } else { &d })?;
        let s = CURRENT_SESSION.lock().unwrap().clone().unwrap_or_default();
        let line = format!(
            "{{\"path\": {}, \"sha\": \"__deleted__\", \"t\": {}, \"s\": {}}}\n",
            common::dumps(&json!(path), None, false),
            common::dumps(&json!(common::now()), None, false),
            common::dumps(&json!(s), None, false)
        );
        let mut f = std::fs::OpenOptions::new().append(true).create(true).open(&log)?;
        f.write_all(py_text_nl(&line).as_bytes())?;
        Ok(())
    })();
}

/// Sessions that wrote or deleted files through the harness since `since`.
pub fn recent_harness_sessions(since: f64) -> HashSet<String> {
    let mut out = HashSet::new();
    let text = match std::fs::read_to_string(writes_log_path()) {
        Ok(t) => norm_nl(&t),
        Err(_) => return out,
    };
    let all = py_splitlines(&text);
    for line in &all[all.len().saturating_sub(400)..] {
        let Ok(e) = serde_json::from_str::<Value>(line) else { continue };
        let t = match e.get("t") {
            Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
            Some(Value::String(s)) if !s.is_empty() => s.trim().parse().unwrap_or(0.0),
            _ => 0.0,
        };
        if t >= since {
            if let Some(s) = e.get("s").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                out.insert(s.to_string());
            }
        }
    }
    out
}

/// {path: {content hashes}} of the files the harness wrote since this time, for any session.
pub fn recent_harness_writes(since: f64) -> HashMap<String, HashSet<String>> {
    let mut out: HashMap<String, HashSet<String>> = HashMap::new();
    let text = match std::fs::read_to_string(writes_log_path()) {
        Ok(t) => norm_nl(&t),
        Err(_) => return out,
    };
    let all = py_splitlines(&text);
    for line in &all[all.len().saturating_sub(400)..] {
        let e: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let t = match e.get("t") {
            Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
            Some(Value::String(s)) if !s.is_empty() => s.trim().parse().unwrap_or(0.0),
            _ => 0.0,
        };
        if t >= since {
            let p = e.get("path").and_then(Value::as_str).unwrap_or("None").to_string();
            let sha = e.get("sha").and_then(Value::as_str).unwrap_or("None").to_string();
            out.entry(p).or_default().insert(sha);
        }
    }
    out
}

// Comment (constraint): Python's errno 13 (EACCES) and 22 (EINVAL); on Windows they come from these winerror codes (access denied, sharing and lock violations, invalid parameter)
pub(crate) fn transient_write_error(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(13) | Some(22)) || (cfg!(windows) && matches!(e.raw_os_error(), Some(5) | Some(32) | Some(33) | Some(87)))
}

pub fn write_bytes(rel: &str, data: &[u8]) -> std::io::Result<()> {
    let d = os_path_dirname(rel);
    makedirs(if d.is_empty() { "." } else { &d })?;
    // Comment (workaround): on Windows a scanner, indexer or Docker's file sharing can hold a file for a moment, and open() then fails with EINVAL or EACCES; the harness crashed mid-script on that, while the same write a few seconds later worked
    for attempt in 0..10 {
        match std::fs::write(rel, data) {
            Ok(()) => break,
            Err(e) => {
                if attempt == 9 || !transient_write_error(&e) {
                    return Err(e);
                }
                sleep(Duration::from_millis(500));
            }
        }
    }
    log_harness_write(rel, data);
    Ok(())
}

pub fn read_text(rel: &str) -> std::io::Result<String> {
    Ok(decode_bytes(&read_bytes(rel)?).0)
}

pub fn sha_bytes(data: Option<&[u8]>) -> Option<String> {
    data.map(common::sha1_hex)
}

pub fn sha_of(rel: &str) -> Option<String> {
    if os_path_isfile(rel) { read_bytes(rel).ok().and_then(|d| sha_bytes(Some(&d))) } else { None }
}

pub fn pack(data: Option<&[u8]>) -> Option<String> {
    data.map(common::pack)
}

// Comment (decision): Python raises on a corrupt journal entry; the port returns None for it
pub fn unpack(s: Option<&str>) -> Option<Vec<u8>> {
    s.and_then(|s| common::unpack(s).ok())
}

/// Normalize a payload path to a workspace-relative path; None when it escapes the workspace or targets git or harness internals.
pub fn safe_rel(p: &str, allow_root: bool) -> Option<String> {
    let p = p.trim().replace('\\', "/");
    let p = p.trim_start_matches('/');
    let root = os_path_realpath(&os_path_abspath("."));
    let full = os_path_realpath(&os_path_join(&[&root, if p.is_empty() { "." } else { p }]));
    if !commonpath_is_root(&root, &full)? {
        return None;
    }
    if full == root {
        return if allow_root { Some(".".into()) } else { None };
    }
    let rel = os_path_relpath(&full, &root).replace('\\', "/");
    let wnd = gv(&WORKSPACE_NOTES_DIR);
    // Comment (invariant): the memory folder is refused under either name, since a project can hold both (an older install made the old one again) and either may be the one in use
    if rel == ".git" || rel == wnd || rel.starts_with(".git/") || rel.starts_with(&format!("{}/", wnd)) || crate::storage::in_memory_dir(&rel) {
        return None;
    }
    Some(rel)
}

pub static PAYLOAD_WARNINGS: Mutex<Vec<String>> = Mutex::new(Vec::new());

static SCHEME_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([A-Za-z][A-Za-z0-9+.\-]*)@@://").unwrap());
static UCODE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<<U\+([0-9A-Fa-f]{4,5})>>").unwrap());
static UCODE_LEFT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<<U\+[^>\n]{0,8}>{0,2}").unwrap());

/// Stdin bytes -> payload text: UTF-8 (BOM tolerated), LF, NBSP -> space, UI-safe sentinels decoded.
pub fn decode_payload(raw: &[u8]) -> String {
    let raw = raw.strip_prefix(b"\xef\xbb\xbf".as_slice()).unwrap_or(raw);
    let txt = norm_nl(&String::from_utf8_lossy(raw)).replace('\u{a0}', " ");
    let txt = SCHEME_RE.replace_all(&txt, "${1}://").into_owned();
    // Comment (decision): a PowerShell pipe turns non-ASCII text into '?', so a script spells such a character as a code between double angle brackets (U+ and 4 or 5 hex digits) and the harness decodes it here, before any text is matched
    // Comment (constraint): a surrogate code (D800-DFFF) has no Rust char; it stays as written
    let txt = UCODE_RE
        .replace_all(&txt, |c: &regex::Captures| match char::from_u32(u32::from_str_radix(&c[1], 16).unwrap()) {
            Some(ch) => ch.to_string(),
            None => c[0].to_string(),
        })
        .into_owned();
    // Comment (decision): a chat writing a Vietnamese document as <<U+hex>> codes had to check by hand, with its own @RUN, for codes left undecoded (2026-12-18); a malformed code or bytes a pipe broke are named at the top of the run instead
    let left: BTreeSet<&str> = UCODE_LEFT_RE.find_iter(&txt).map(|m| m.as_str()).collect();
    if !left.is_empty() {
        let first: Vec<&str> = left.iter().take(6).cloned().collect();
        PAYLOAD_WARNINGS.lock().unwrap().push(format!(
            "{} <<U+...>> code(s) were not decoded, since a code takes 4 or 5 hex digits between double angle brackets, so they stay in the text as written: {}",
            left.len(),
            first.join(", ")
        ));
    }
    if txt.contains('\u{fffd}') {
        PAYLOAD_WARNINGS.lock().unwrap().push(format!(
            "the script held {} byte sequence(s) that are not UTF-8, now the replacement character in its text: the pipe changed non-ASCII characters on the way, so spell them as <<U+hex>> codes",
            txt.matches('\u{fffd}').count()
        ));
    }
    txt.replace(SENT_BT3, BT3).replace(SENT_HSEND, "'@")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_round_trip() {
        let raw = b"\xef\xbb\xbfa\r\nb\xff\xfe\r\nc\r\n";
        let (t, m) = decode_bytes(raw);
        assert_eq!(m, Meta { eol: "\r\n".into(), bom: true });
        assert!(t.starts_with("a\nb"));
        assert_eq!(encode_text(&t, &m), raw.to_vec());
        assert_eq!(decode_bytes(b"x\r\ny\nz\nw\n").1.eol, "\n");
        assert_eq!(default_meta("A.CMD").eol, "\r\n");
        assert_eq!(norm_nl("a\r\nb\rc"), "a\nb\nc");
    }

    #[test]
    fn payload_decoding() {
        let input = concat!("\u{feff}see https", "@@", "://x.y <<", "U+2014>> ", "@@", "BT3", "@@ ", "@@", "HSEND", "@@\r\nz\u{a0}");
        let t = decode_payload(input.as_bytes());
        assert_eq!(t, "see https://x.y \u{2014} ``` '@\nz ");
        PAYLOAD_WARNINGS.lock().unwrap().clear();
        decode_payload(b"<<U+12>> \xff");
        let w = PAYLOAD_WARNINGS.lock().unwrap().clone();
        assert_eq!(w.len(), 2);
        assert!(w[0].starts_with("1 <<U+...>> code(s) were not decoded") && w[0].ends_with(": <<U+12>>"));
        assert!(w[1].starts_with("the script held 1 byte sequence(s)"));
    }

    #[test]
    fn safe_rel_paths() {
        assert_eq!(safe_rel("/src\\a.rs", false).as_deref(), Some("src/a.rs"));
        assert_eq!(safe_rel("../x", false), None);
        assert_eq!(safe_rel(".git/config", false), None);
        assert_eq!(safe_rel(".llm_harness", false), None);
        assert_eq!(safe_rel(".terminal-only/notes.md", false), None);
        assert_eq!(safe_rel("", true).as_deref(), Some("."));
        assert_eq!(safe_rel("", false), None);
        assert_eq!(sha_bytes(Some(b"abc")).unwrap(), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(unpack(pack(Some(b"hello")).as_deref()).unwrap(), b"hello");
    }
}
