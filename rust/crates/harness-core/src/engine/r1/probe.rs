// /llm_harness/rust/crates/harness-core/src/engine/r1/probe.rs
//! harness.py L6405-6503: @PROBE /file | <mode> | <target> (run_probe).

use super::consts::PROBE_CAP;
use super::header::{ensure_line1_header, is_tree_file};
use super::io::{read_text, safe_rel};
use super::pyos::os_path_isfile;
use super::refs::{note_inspection, refs_in_scope, FRAGMENT_LINES, WHOLE_CAP};
use super::scope::resolve_scope;
use super::search::split_verdict_filter;
use super::stubs::print;
use super::tree::{print_toc, probe_tree, tree_branch_skeleton, tree_find_file};
use super::tree_check::{check_tree, check_unused};
use super::tree_sync::tree_sync_branch;
use regex::Regex;
use std::sync::LazyLock;

static RANGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([0-9]+)\s*-\s*([0-9]+)$").unwrap());
static PLUS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\+([0-9]+)$").unwrap());
static MINUS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^-([0-9]+)$").unwrap());
static ONE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([0-9]+)$").unwrap());

fn num(s: &str) -> i64 {
    s.parse::<i64>().unwrap_or(i64::MAX / 4)
}

static DATA_B64_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"data:([a-zA-Z0-9/+._-]+);base64,([A-Za-z0-9+/=]{128,})").unwrap());

/// Fold huge inline `data:*;base64,...` blobs (any file) and >2KB minified lines in HTML/SVG files
/// so `@PROBE` never dumps a 400KB font/style line and truncates the document body (preserving exact line count).
pub(crate) fn fold_probe_line(rel: &str, line: &str) -> String {
    let folded = if line.contains(";base64,") {
        DATA_B64_RE
            .replace_all(line, |caps: &regex::Captures| {
                let mime = &caps[1];
                let kb = (caps[2].len() as f64 / 1024.0).max(0.1);
                format!("data:{mime};base64,<...{kb:.1}KB folded>")
            })
            .into_owned()
    } else {
        line.to_string()
    };
    let lower = rel.to_lowercase();
    let is_markup = lower.ends_with(".html") || lower.ends_with(".htm") || lower.ends_with(".svg");
    if is_markup && folded.len() > 2000 {
        let kb = folded.len() as f64 / 1024.0;
        let head: String = folded.chars().take(160).collect();
        return format!("{head} ... [folded {kb:.1}KB minified line; use @GREP to search inside]");
    }
    folded
}

/// "\n".join(lines[a:b]) with Python's slice clamping.
pub fn line_slice(lines: &[String], a: i64, b: i64) -> String {
    let n = lines.len() as i64;
    let (a, b) = (a.clamp(0, n), b.clamp(0, n));
    if a >= b { String::new() } else { lines[a as usize..b as usize].join("\n") }
}

fn read_or_raise(rel: &str) -> String {
    read_text(rel).unwrap_or_else(|e| panic!("OSError: {}: {}", rel, e))
}

/// Print lines a..b and record them as read, unless another chat passed this read on and this chat still has them.
fn show_lines(rel: &str, lines: &[String], a: i64, b: i64) {
    let (from, to) = (a.max(0) as usize, b.max(0) as usize);
    if crate::engine::r3::passreads::had(rel, lines, from, to) {
        return;
    }
    let n = lines.len() as i64;
    let (lo, hi) = (a.clamp(0, n) as usize, b.clamp(0, n) as usize);
    let rendered = if lo >= hi {
        String::new()
    } else {
        lines[lo..hi].iter().map(|l| fold_probe_line(rel, l)).collect::<Vec<_>>().join("\n")
    };
    print(&rendered);
    note_inspection(rel, lines, from, to);
}

// Comment (decision): PM-379 (owner N059): on a network drive whose computer has gone away every read fails, and NOT FOUND sent chats looking for a file that is there; only the system's own no-such-file keeps that text
/// Why a path could not be read, for a probe or listing header: NOT FOUND when the system says no such file (or the path is not readable here for another reason it named none), else that the folder or drive does not answer, with the system's words.
pub fn not_found_label(path: &str) -> String {
    let root = std::fs::read_dir(".").err();
    let err = std::fs::metadata(if path.is_empty() { "." } else { path }).err();
    unreadable_label(root.as_ref(), err.as_ref())
}

/// not_found_label's decision from the errors: listing the project root (`root`) and reading the path (`err`).
pub fn unreadable_label(root: Option<&std::io::Error>, err: Option<&std::io::Error>) -> String {
    use std::io::ErrorKind;
    if let Some(e) = root {
        return format!("THE PROJECT FOLDER DOES NOT ANSWER: {e}; on a network drive its computer may be off or unreachable, so nothing here can be read until it answers");
    }
    match err {
        Some(e) if !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => format!("DOES NOT ANSWER: {e}; on a network drive its computer may be off or unreachable"),
        _ => "NOT FOUND".to_string(),
    }
}

// Comment (decision): PM-408 (N052): a leader that gave its worker's folder as a full path was told NOT FOUND and concluded it could not read the worker's code; <worker>::/path does that read-only, so the refusal names it
/// For a path this session cannot read: when it lies inside the worktree of one of its own open workers, ' -> ...' naming the <worker>::/<path> form that reads it; else empty.
pub fn worker_path_hint(roster: &serde_json::Value, me: &str, arg: &str) -> String {
    let norm = |s: &str| s.trim().replace('\\', "/").trim_start_matches('/').trim_end_matches('/').to_lowercase();
    let raw = arg.trim().replace('\\', "/");
    let a = norm(arg);
    let Some(o) = roster.as_object() else { return String::new() };
    for (name, w) in o {
        let t = norm(w.get("worktree").and_then(|v| v.as_str()).unwrap_or(""));
        if me.is_empty() || t.is_empty() || w["leader"] != me || w["state"] == "closed" {
            continue;
        }
        if a == t || a.starts_with(&format!("{t}/")) {
            let rest = raw.trim_start_matches('/').get(t.len()..).unwrap_or("").trim_start_matches('/').to_string();
            return format!(" -> that is your worker {name}'s worktree: read it as {name}::/{rest} (read-only)");
        }
    }
    String::new()
}

/// worker_path_hint for this session and this project's swarm roster.
pub fn worker_hint_here(arg: &str) -> String {
    let me = crate::engine::CURRENT_SESSION.lock().unwrap().clone().unwrap_or_default();
    let roster = crate::engine::r1::io::load_json(&crate::engine::r2::swarm::swarm_path(), serde_json::json!({}));
    worker_path_hint(&roster, &me, arg)
}

pub fn run_probe(spec: &str) {
    let (spec, why) = crate::engine::r3::duty::split_why(spec);
    let parts: Vec<String> = spec.split('|').map(|p| p.trim().to_string()).collect();
    let mode = parts.get(1).map_or(String::new(), |m| m.to_lowercase());
    let target = parts.get(2).cloned().unwrap_or_default();
    let Some(rel) = safe_rel(&parts[0], false).filter(|r| os_path_isfile(r)) else {
        print(&format!("\n=== FILE: /{} ({}){} ===", parts[0].trim_start_matches('/'), not_found_label(parts[0].trim().trim_start_matches('/')), worker_hint_here(&parts[0])));
        return;
    };
    if let Some((held, note)) = crate::engine::r3::duty::read_hold(&rel, &why) {
        print(&note);
        if held {
            return;
        }
    }
    if rel.to_ascii_lowercase().ends_with(".zip") {
        probe_zip(&rel, &mode, &target);
        return;
    }
    let text = read_or_raise(&rel);
    let mut lines: Vec<String> = text.split('\n').map(String::from).collect();
    if lines.last().map_or(false, |l| l.is_empty()) {
        lines.pop();
    }
    let tot = lines.len() as i64;
    print(&format!("\n=== FILE: /{} (Total: {}L | Line-1 Header: {}) ===", rel, tot, ensure_line1_header(&rel, &text).1));
    if let Some(tip) = out_of_scope_probe_tip(&rel) {
        print(&tip);
    }
    let ahead_warn = crate::engine::r3::passreads::direct_read_holder_note(&rel);
    if !ahead_warn.is_empty() {
        print(&ahead_warn);
    }
    let range_src = if target.is_empty() { parts.get(1).cloned().unwrap_or_default() } else { target.clone() };
    let m = RANGE.captures(&range_src);
    let rel_spec = parts.get(3).map_or(String::new(), |s| s.trim().to_string());
    if mode == "toc" {
        print(&format!("--- [On-Disk Lines 1-{} of {} | Signature TOC] ---", tot, tot));
        print_toc(&lines, &rel);
    } else if mode == "tree" {
        if !is_tree_file(&rel) {
            let tf = if target.is_empty() { tree_find_file(&rel) } else { None };
            if let Some(tf) = tf {
                let tree_lines: Vec<String> = read_or_raise(&tf).split('\n').map(String::from).collect();
                let (_merged, added, preserved, unmatched, err) = tree_sync_branch(&tree_lines, &rel, &lines, false, None);
                if err.map_or(true, |e| e.is_empty()) {
                    print(&format!("--- [Tree merge preview for /{} against /{} (+{} added, {} preserved, {} unmatched kept)] ---", rel, tf, added.len(), preserved, unmatched.len()));
                    print(&tree_branch_skeleton(&rel, &lines, &target).join("\n"));
                    for u in &unmatched {
                        print(&format!("  {}", u));
                    }
                    print(&format!("  -> apply programmatically with: @TREE sync /{}", rel));
                } else {
                    print(&format!("--- [Tree skeleton from /{}] ---", rel));
                    print(&tree_branch_skeleton(&rel, &lines, &target).join("\n"));
                }
            } else {
                print(&format!("--- [Tree skeleton from /{}{}] ---", rel, if target.is_empty() { String::new() } else { format!(" | Scope: {}", target) }));
                print(&tree_branch_skeleton(&rel, &lines, &target).join("\n"));
            }
        } else {
            let extra = &parts[parts.len().min(3)..];
            let depth = extra.iter().find(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit())).map_or(2, |x| x.parse().unwrap_or(2));
            let vf = extra.iter().find_map(|x| split_verdict_filter(&format!("| {}", x)).1);
            probe_tree(&lines, &target, depth, vf.as_ref());
        }
    } else if mode == "check" {
        check_tree(&rel, &lines, &target);
    } else if mode == "unused" {
        check_unused(&rel, &lines);
    } else if mode == "refs" {
        refs_in_scope(&rel, &lines, Some(&target));
    } else if mode == "lines" && matches!(target.to_lowercase().as_str(), "all" | "whole") {
        if tot > WHOLE_CAP as i64 {
            print(&format!("--- [WHOLE READ REFUSED: {} lines is over {}; read what you work against with Scope or Lines | a-b] ---", tot, WHOLE_CAP));
            return;
        }
        print(&format!("--- [On-Disk Lines 1-{} of {} | whole file] ---", tot, tot));
        show_lines(&rel, &lines, 0, tot);
    } else if let Some(m) = m {
        let (a, b) = (num(&m[1]).max(1), num(&m[2]).min(tot));
        print(&format!("--- [On-Disk Lines {}-{} of {}] ---", a, b, tot));
        show_lines(&rel, &lines, a - 1, b);
    } else if (mode == "scope" || mode == "lines") && ONE.is_match(&target) {
        // Comment (decision): a chat that knows a line number (from @GREP or an error) wrote Scope | 160 | +20 and got the signature list instead; a bare number is read as a line here, while @HUNK scopes still treat a number as anchor text
        let a0 = tot.min(num(&target)).max(1);
        let (a, b) = match MINUS.captures(&rel_spec) {
            Some(mb) => ((a0 - num(&mb[1]) + 1).max(1), a0),
            None => {
                let n = PLUS.captures(&rel_spec).map_or(40, |mt| num(&mt[1]).max(1));
                (a0, tot.min(a0 + n - 1))
            }
        };
        let b = b.min(a + PROBE_CAP as i64 - 1);
        print(&format!("--- [On-Disk Lines {}-{} of {} | from line {}{}] ---", a, b, tot, a0, if rel_spec.is_empty() { String::new() } else { format!(" ({})", rel_spec) }));
        show_lines(&rel, &lines, a - 1, b);
    } else {
        let (lo, hi, note) = resolve_scope(&rel, &lines, Some(&target));
        if let Some(note) = note.filter(|n| !n.is_empty()) {
            print(&format!("--- [SCOPE NOT RESOLVED: {} | Signature TOC shown instead] ---", note));
            print_toc(&lines, &rel);
            return;
        }
        let (lo, hi) = (lo as i64, (hi as i64).min(tot));
        let (mut s_lo, mut s_hi, mut applied) = (lo, hi, String::new());
        if !rel_spec.is_empty() {
            if let Some(t) = PLUS.captures(&rel_spec) {
                s_hi = hi.min(lo + num(&t[1]).max(1));
                applied = rel_spec.clone();
            } else if let Some(t) = MINUS.captures(&rel_spec) {
                s_lo = lo.max(hi - num(&t[1]));
                applied = rel_spec.clone();
            } else if let Some(t) = RANGE.captures(&rel_spec) {
                let (a, b) = (num(&t[1]).max(1), num(&t[2]));
                s_lo = hi.min(lo + a - 1);
                s_hi = hi.min(lo + a.max(b));
                applied = format!("{}-{}", a, a.max(b));
            } else if let Some(t) = ONE.captures(&rel_spec) {
                let a = num(&t[1]).max(1);
                s_lo = hi.min(lo + a - 1);
                s_hi = hi.min(lo + a);
                applied = a.to_string();
            }
        }
        let cut = s_hi.min(s_lo + PROBE_CAP as i64);
        // Comment (decision): "continue with Lines" led chats to read a small file in slices across prompts; a file small enough to hold whole is pointed to the whole read instead
        let more = if cut >= s_hi {
            String::new()
        } else if tot <= FRAGMENT_LINES as i64 {
            format!(" | TRUNCATED at {}L: the file is {}L, read it whole with Lines | all", PROBE_CAP, tot)
        } else {
            format!(" | TRUNCATED at {}L: continue with Lines {}-{}", PROBE_CAP, cut + 1, s_hi)
        };
        let tl = if target.is_empty() { "TOP" } else { target.as_str() };
        let scope_label = if applied.is_empty() { tl.to_string() } else { format!("{} ({})", tl, applied) };
        print(&format!("--- [On-Disk Lines {}-{} of {} | Scope: {}{}] ---", s_lo + 1, cut, tot, scope_label, more));
        show_lines(&rel, &lines, s_lo, cut);
    }
}

/// Pure helper: return a non-blocking `[TIP]` when a session holding an active `@SCOPE`
/// probes a non-tree file outside its claimed scope (referencing is allowed; editing needs `@SCOPE`).
pub(crate) fn out_of_scope_probe_tip_for(rel: &str, scope_paths: &[String]) -> Option<String> {
    if scope_paths.is_empty() || is_tree_file(rel) {
        return None;
    }
    if scope_paths.iter().any(|pat| crate::engine::scope_path_covers(rel, pat)) {
        return None;
    }
    Some(format!(
        "  [TIP] /{rel} is outside your claimed scope (read-only reference is fine; expand @SCOPE before editing it)."
    ))
}

fn out_of_scope_probe_tip(rel: &str) -> Option<String> {
    let sess = crate::engine::foot_session()?;
    let reg = crate::engine::r1::io::load_json(&crate::engine::sessions_path(), serde_json::json!({}));
    let paths: Vec<String> = reg
        .get("sessions")
        .and_then(|s| s.get(&sess))
        .and_then(|r| r.get("scope"))
        .and_then(|sc| sc.get("paths"))
        .and_then(serde_json::Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default();
    out_of_scope_probe_tip_for(rel, &paths)
}

#[cfg(test)]
mod probe_scope_tests {
    use super::*;

    #[test]
    fn out_of_scope_probe_tip_flags_outside_files_and_skips_trees_and_unscoped() {
        let scope = vec!["src/billing/**".to_string(), "src/main.rs".to_string()];
        assert!(out_of_scope_probe_tip_for("src/billing/webhook.rs", &scope).is_none());
        assert!(out_of_scope_probe_tip_for("docs/trees/tree_master.txt", &scope).is_none());
        assert!(out_of_scope_probe_tip_for("src/auth/login.rs", &[]).is_none());
        let tip = out_of_scope_probe_tip_for("src/auth/login.rs", &scope).expect("should warn on out-of-scope probe");
        assert!(tip.contains("[TIP]") && tip.contains("outside your claimed scope"), "{tip}");
    }

    #[test]
    fn fold_probe_line_folds_base64_and_minified_html_while_preserving_code() {
        let blob = "A".repeat(4096);
        let font_line = format!("@font-face {{ src: url(data:font/woff2;base64,{blob}); }}");
        let folded = fold_probe_line("docs/export.html", &font_line);
        assert!(folded.contains("data:font/woff2;base64,<...4.0KB folded>") && folded.len() < 120, "{folded}");

        let style_line = format!("<style>{}</style>", ".a{color:red}".repeat(300));
        let folded_style = fold_probe_line("docs/export.html", &style_line);
        assert!(folded_style.starts_with("<style>") && folded_style.contains("folded") && folded_style.len() < 260, "{folded_style}");

        let long_rs = format!("const X: &str = \"{}\";", "x".repeat(2500));
        assert_eq!(fold_probe_line("src/lib.rs", &long_rs), long_rs, "non-HTML code lines are never folded");
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ZipEntry {
    pub name: String,
    pub method: u16,
    pub compressed_size: u32,
    pub uncompressed_size: u32,
    pub local_header_offset: u32,
}

fn le_u16(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn le_u32(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// Parse ZIP End-of-Central-Directory and Central Directory headers without external dependencies.
pub(crate) fn parse_zip_entries(bytes: &[u8]) -> Result<Vec<ZipEntry>, String> {
    if bytes.len() < 22 {
        return Err("file is too small to be a zip archive".into());
    }
    let min_eocd = bytes.len().saturating_sub(22 + 65535);
    let eocd = (min_eocd..=bytes.len() - 22)
        .rev()
        .find(|&i| &bytes[i..i + 4] == b"PK\x05\x06")
        .ok_or_else(|| "zip End-of-Central-Directory record not found".to_string())?;
    let total_entries = le_u16(bytes, eocd + 10) as usize;
    let cd_size = le_u32(bytes, eocd + 12) as usize;
    let cd_offset = le_u32(bytes, eocd + 16) as usize;
    let cd_end = cd_offset.checked_add(cd_size).filter(|&e| e <= bytes.len()).ok_or_else(|| "zip central directory out of bounds".to_string())?;
    let mut out = Vec::with_capacity(total_entries);
    let mut pos = cd_offset;
    while pos + 46 <= cd_end && out.len() < total_entries {
        if &bytes[pos..pos + 4] != b"PK\x01\x02" {
            break;
        }
        let method = le_u16(bytes, pos + 10);
        let compressed_size = le_u32(bytes, pos + 20);
        let uncompressed_size = le_u32(bytes, pos + 24);
        let name_len = le_u16(bytes, pos + 28) as usize;
        let extra_len = le_u16(bytes, pos + 30) as usize;
        let comment_len = le_u16(bytes, pos + 32) as usize;
        let local_header_offset = le_u32(bytes, pos + 42);
        let name_end = pos + 46 + name_len;
        if name_end > cd_end {
            break;
        }
        let name = String::from_utf8_lossy(&bytes[pos + 46..name_end]).into_owned();
        out.push(ZipEntry { name, method, compressed_size, uncompressed_size, local_header_offset });
        pos = name_end + extra_len + comment_len;
    }
    Ok(out)
}

/// Extract raw bytes of a stored (method 0) ZIP entry from its local file header.
pub(crate) fn read_zip_stored_entry<'a>(bytes: &'a [u8], entry: &ZipEntry) -> Result<&'a [u8], String> {
    if entry.method != 0 {
        return Err(format!("entry '{}' uses compression method {} (only uncompressed/stored method 0 can be read directly without external unzip tools)", entry.name, entry.method));
    }
    let off = entry.local_header_offset as usize;
    if off + 30 > bytes.len() || &bytes[off..off + 4] != b"PK\x03\x04" {
        return Err(format!("invalid local file header for '{}'", entry.name));
    }
    let name_len = le_u16(bytes, off + 26) as usize;
    let extra_len = le_u16(bytes, off + 28) as usize;
    let data_start = off + 30 + name_len + extra_len;
    let data_end = data_start.checked_add(entry.uncompressed_size as usize).filter(|&e| e <= bytes.len()).ok_or_else(|| format!("entry '{}' payload out of bounds", entry.name))?;
    Ok(&bytes[data_start..data_end])
}

/// Read-only @PROBE handler for `.zip` archives: lists entries by default, or prints a stored entry via `@PROBE /file.zip | Entry | <inner-path>`.
fn probe_zip(rel: &str, mode: &str, target: &str) {
    let Ok(bytes) = std::fs::read(rel) else {
        print(&format!("\n=== ARCHIVE: /{} (UNREADABLE) ===", rel));
        return;
    };
    let entries = match parse_zip_entries(&bytes) {
        Ok(e) => e,
        Err(e) => {
            print(&format!("\n=== ARCHIVE: /{} (INVALID ZIP: {}) ===", rel, e));
            return;
        }
    };
    if (mode == "entry" || mode == "file") && !target.is_empty() {
        let want = target.trim().trim_start_matches('/');
        let Some(ent) = entries.iter().find(|e| e.name.trim_start_matches('/') == want) else {
            print(&format!("\n=== ARCHIVE: /{} | Entry: {} (NOT FOUND; {} entry/entries in archive) ===", rel, want, entries.len()));
            return;
        };
        print(&format!("\n=== ARCHIVE: /{} | Entry: {} ({} bytes) ===", rel, ent.name, ent.uncompressed_size));
        match read_zip_stored_entry(&bytes, ent) {
            Ok(data) => {
                let text = String::from_utf8_lossy(data);
                let mut lines: Vec<&str> = text.split('\n').collect();
                if lines.last() == Some(&"") {
                    lines.pop();
                }
                let cap = 200usize;
                for (idx, l) in lines.iter().take(cap).enumerate() {
                    print(&format!("{:>5} | {}", idx + 1, l.trim_end_matches('\r')));
                }
                if lines.len() > cap {
                    print(&format!("  (... {} more line(s) truncated)", lines.len() - cap));
                }
            }
            Err(e) => print(&format!("  [ZIP] {}", e)),
        }
        return;
    }
    print(&format!("\n=== ARCHIVE: /{} ({} entry/entries; use '@PROBE /{} | Entry | <name>' for stored text files) ===", rel, entries.len(), rel));
    let cap = 100usize;
    for e in entries.iter().take(cap) {
        let m = match e.method {
            0 => "stored",
            8 => "deflate",
            _ => "compressed",
        };
        print(&format!("  {} ({} bytes, {} compressed, {})", e.name, e.uncompressed_size, e.compressed_size, m));
    }
    if entries.len() > cap {
        print(&format!("  (... and {} more entry/entries)", entries.len() - cap));
    }
}

#[cfg(test)]
mod unreadable_tests {
    use super::*;
    use std::io::{Error, ErrorKind};

    #[test]
    fn only_no_such_file_says_not_found() {
        assert_eq!(unreadable_label(None, Some(&Error::from(ErrorKind::NotFound))), "NOT FOUND");
        assert_eq!(unreadable_label(None, None), "NOT FOUND");
        let gone = Error::new(ErrorKind::TimedOut, "The network path was not found");
        let l = unreadable_label(None, Some(&gone));
        assert!(l.starts_with("DOES NOT ANSWER: The network path was not found") && l.contains("network drive"), "{l}");
        let root = Error::new(ErrorKind::Other, "The specified network name is no longer available");
        let l = unreadable_label(Some(&root), Some(&Error::from(ErrorKind::NotFound)));
        assert!(l.starts_with("THE PROJECT FOLDER DOES NOT ANSWER: The specified network name is no longer available"), "{l}");
        assert_eq!(not_found_label("surely/not/here.txt"), "NOT FOUND");
    }

    #[test]
    fn a_workers_full_path_names_the_worker_form() {
        let r = serde_json::json!({"W1": {"leader": "lead", "state": "running", "worktree": "D:\\p\\x.swarm\\w1"}, "old": {"leader": "lead", "state": "closed", "worktree": "D:/p/old"}});
        assert_eq!(worker_path_hint(&r, "lead", "d:/P/x.swarm/w1/src/a.rs"), " -> that is your worker W1's worktree: read it as W1::/src/a.rs (read-only)");
        assert_eq!(worker_path_hint(&r, "lead", "D:\\p\\x.swarm\\w1"), " -> that is your worker W1's worktree: read it as W1::/ (read-only)");
        assert_eq!(worker_path_hint(&r, "other", "D:/p/x.swarm/w1/a.rs"), "", "not this chat's worker");
        assert_eq!(worker_path_hint(&r, "lead", "D:/p/old/a.rs"), "", "a closed worker");
        assert_eq!(worker_path_hint(&r, "lead", "D:/p/x.swarm/w10/a.rs"), "", "a longer name is another folder");
    }

    #[test]
    fn parse_zip_lists_entries_and_reads_stored_payload() {
        let name = b"hello.json";
        let body = b"{\"ok\":true}\n";
        let mut z = Vec::new();
        // Local file header (PK\x03\x04)
        z.extend_from_slice(b"PK\x03\x04");
        z.extend_from_slice(&20u16.to_le_bytes()); // version
        z.extend_from_slice(&0u16.to_le_bytes());  // flags
        z.extend_from_slice(&0u16.to_le_bytes());  // method: stored
        z.extend_from_slice(&0u16.to_le_bytes());  // mod time
        z.extend_from_slice(&0u16.to_le_bytes());  // mod date
        z.extend_from_slice(&0u32.to_le_bytes());  // crc32 (unused by reader)
        z.extend_from_slice(&(body.len() as u32).to_le_bytes());
        z.extend_from_slice(&(body.len() as u32).to_le_bytes());
        z.extend_from_slice(&(name.len() as u16).to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());  // extra len
        z.extend_from_slice(name);
        z.extend_from_slice(body);
        let cd_off = z.len() as u32;
        // Central directory header (PK\x01\x02)
        z.extend_from_slice(b"PK\x01\x02");
        z.extend_from_slice(&20u16.to_le_bytes()); // ver made
        z.extend_from_slice(&20u16.to_le_bytes()); // ver needed
        z.extend_from_slice(&0u16.to_le_bytes());  // flags
        z.extend_from_slice(&0u16.to_le_bytes());  // method: stored
        z.extend_from_slice(&0u16.to_le_bytes());  // time
        z.extend_from_slice(&0u16.to_le_bytes());  // date
        z.extend_from_slice(&0u32.to_le_bytes());  // crc32
        z.extend_from_slice(&(body.len() as u32).to_le_bytes());
        z.extend_from_slice(&(body.len() as u32).to_le_bytes());
        z.extend_from_slice(&(name.len() as u16).to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());  // extra len
        z.extend_from_slice(&0u16.to_le_bytes());  // comment len
        z.extend_from_slice(&0u16.to_le_bytes());  // disk start
        z.extend_from_slice(&0u16.to_le_bytes());  // int attr
        z.extend_from_slice(&0u32.to_le_bytes());  // ext attr
        z.extend_from_slice(&0u32.to_le_bytes());  // local header offset
        z.extend_from_slice(name);
        let cd_size = (z.len() as u32) - cd_off;
        // End of central directory (PK\x05\x06)
        z.extend_from_slice(b"PK\x05\x06");
        z.extend_from_slice(&0u16.to_le_bytes());  // disk
        z.extend_from_slice(&0u16.to_le_bytes());  // cd disk
        z.extend_from_slice(&1u16.to_le_bytes());  // entries on disk
        z.extend_from_slice(&1u16.to_le_bytes());  // total entries
        z.extend_from_slice(&cd_size.to_le_bytes());
        z.extend_from_slice(&cd_off.to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());  // comment len
        let entries = parse_zip_entries(&z).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "hello.json");
        assert_eq!(entries[0].uncompressed_size, body.len() as u32);
        assert_eq!(read_zip_stored_entry(&z, &entries[0]).unwrap(), body);
    }
}
