// /llm_harness/rust/crates/harness-core/src/engine/r1/execute.rs
//! harness.py L1713-1956 execute_ops: apply the parsed ops on an in-memory view, flush once, syntax-check and print the
//! scorecard; the RUN_FAILED and FAIL_KINDS globals (harness.py L5895-5897) live here, next to their first writer.

use super::checks::{check_files, PreImage};
use super::consts::*;
use super::fileops::{report_removed_comments, report_removed_definitions, resent_hint, suggest_line_edits, tree_sync_reminder, NEXT_STEPS};
use super::header::{ensure_line1_header, sanitize_tree};
use super::io::{decode_bytes, default_meta, encode_text, pack, read_bytes, safe_rel, sha_bytes, sha_of, write_bytes, Meta};
use super::matching::{apply_elided, apply_match, copy_range, print_diagnostics};
use super::odict::ODict;
use super::payload::truthy;
use super::pyos::{os_path_abspath, os_path_basename, os_path_isfile, os_path_join, os_path_relpath};
use super::scope::resolve_scope;
use super::git::run_git;
use super::stubs::{kb_touch, print, prune_emptied_parents, report_kb_format, report_pruned, tree_fix_file, tree_sync_branch, warn_stale_reads, CURRENT_SCRIPT};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, MAIN_SEPARATOR_STR};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

pub static RUN_FAILED: AtomicBool = AtomicBool::new(false);
pub static FAIL_KINDS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

static TRAIL_NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+)$").unwrap());

fn sv<'a>(op: &'a Value, key: &str) -> &'a str {
    op.get(key).and_then(Value::as_str).unwrap_or("")
}

/// str() of a JSON value standing in for a Python object.
fn pystr(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        Value::Bool(b) => (if *b { "True" } else { "False" }).into(),
        other => other.to_string(),
    }
}

fn set(op: &mut Value, status: &str, detail: Option<String>) {
    op["status"] = json!(status);
    op["detail"] = detail.map_or(Value::Null, Value::String);
}

fn head(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Where an exact text starts in lines lo..hi, with how often on that line; a text of several lines may start and end inside a line.
pub fn text_hits(lines: &[String], lo: usize, hi: usize, find: &str) -> Vec<(usize, usize)> {
    let hi = hi.min(lines.len());
    if find.is_empty() || lo >= hi {
        return Vec::new();
    }
    if !find.contains('\n') {
        return (lo..hi).filter(|&i| lines[i].contains(find)).map(|i| (i, lines[i].matches(find).count())).collect();
    }
    let text = lines[lo..hi].join("\n");
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (at, _) in text.match_indices(find) {
        let line = lo + text[..at].matches('\n').count();
        match out.last_mut() {
            Some(l) if l.0 == line => l.1 += 1,
            _ => out.push((line, 1)),
        }
    }
    out
}

/// The lines with every match in lo..hi replaced; removing whole lines takes their line break along, so no blank line is left.
pub fn text_replaced(lines: &[String], lo: usize, hi: usize, find: &str, repl: &str) -> Vec<String> {
    let hi = hi.min(lines.len());
    if find.is_empty() || lo >= hi {
        return lines.to_vec();
    }
    let text = lines[lo..hi].join("\n");
    let (mut new, mut done) = (String::new(), 0);
    for (at, _) in text.match_indices(find) {
        new += &text[done..at];
        new += repl;
        done = at + find.len();
        let whole = (at == 0 || text[..at].ends_with('\n')) && text[done..].starts_with('\n');
        if repl.is_empty() && find.contains('\n') && whole {
            done += 1;
        }
    }
    new += &text[done..];
    lines[..lo].iter().cloned().chain(new.split('\n').map(String::from)).chain(lines[hi..].iter().cloned()).collect()
}

fn lines_of(text: &str) -> Vec<String> {
    text.split('\n').map(String::from).collect()
}

fn touch(dirty: &mut Vec<String>, rel: &str) {
    if !dirty.iter().any(|d| d == rel) {
        dirty.push(rel.to_string());
    }
}

/// os.stat(rel).st_mode & 0o777
#[cfg(unix)]
fn file_mode(rel: &str) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(rel).map_or(0, |m| m.permissions().mode() & 0o777)
}

/// os.stat(rel).st_mode & 0o777 as CPython builds it on Windows: read-only or not, plus the execute bits for .exe/.bat/.cmd/.com.
#[cfg(not(unix))]
fn file_mode(rel: &str) -> u32 {
    let Ok(md) = std::fs::metadata(rel) else { return 0 };
    let mut m = if md.permissions().readonly() { 0o444 } else { 0o666 };
    if [".exe", ".bat", ".cmd", ".com"].contains(&super::pyos::os_path_splitext(rel).1.to_lowercase().as_str()) {
        m |= 0o111;
    }
    m
}

#[cfg(unix)]
fn chmod(rel: &str, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(rel, std::fs::Permissions::from_mode(mode));
}

#[cfg(not(unix))]
fn chmod(_rel: &str, _mode: u32) {}

/// os.walk(d, topdown=False) folder names: every folder under d, then d.
fn walk_dirs(d: &str, out: &mut Vec<String>) {
    if let Ok(rd) = std::fs::read_dir(d) {
        for e in rd.flatten() {
            if e.file_type().map_or(false, |t| t.is_dir()) {
                walk_dirs(&format!("{}{}{}", d, MAIN_SEPARATOR_STR, e.file_name().to_string_lossy()), out);
            }
        }
    }
    out.push(d.to_string());
}

/// The in-memory view: text per file (None = absent or deleted), its encoding and its pre-image.
struct View {
    cur: HashMap<String, Option<String>>,
    meta: HashMap<String, Option<Meta>>,
    pre: HashMap<String, PreImage>,
}

impl View {
    fn load(&mut self, rel: &str, scopes: &[(Option<String>, String)]) -> Option<String> {
        if !self.cur.contains_key(rel) {
            if os_path_isfile(rel) {
                let raw = read_bytes(rel).unwrap_or_else(|e| panic!("OSError: {}", e));
                let (text, m) = decode_bytes(&raw);
                self.cur.insert(rel.to_string(), Some(text.clone()));
                self.meta.insert(rel.to_string(), Some(m));
                self.pre.insert(rel.to_string(), PreImage { raw: Some(raw.clone()), mode: Some(file_mode(rel)) });
                let edited: Vec<String> = scopes.iter().filter(|(f, _)| f.as_deref() == Some(rel)).map(|(_, s)| s.clone()).collect();
                warn_stale_reads(rel, &text, &raw, &edited);
            } else {
                self.cur.insert(rel.to_string(), None);
                self.meta.insert(rel.to_string(), None);
                self.pre.insert(rel.to_string(), PreImage { raw: None, mode: None });
            }
        }
        self.cur[rel].clone()
    }
}

const HELD_BACK: &str = "not applied: held back because another change in this script did not apply (its reason is on its own line); a script's changes apply together";

/// Apply ops on an in-memory view, flush once, syntax-check, print the scorecard. -> (hunk_log, files_log)
pub fn execute_ops(ops: &mut [Value]) -> (Vec<Value>, Map<String, Value>) {
    let mut v = View { cur: HashMap::new(), meta: HashMap::new(), pre: HashMap::new() };
    let mut dirty: Vec<String> = Vec::new();
    let mut new_mode: HashMap<String, Option<u32>> = HashMap::new();
    let mut fails: Vec<(usize, String)> = Vec::new();
    let mut moved: HashMap<String, (String, Vec<u8>)> = HashMap::new();
    let scopes: Vec<(Option<String>, String)> = ops.iter().map(|o| (safe_rel(sv(o, "file"), false), sv(o, "scope").to_string())).collect();

    for k in 0..ops.len() {
        let op = &mut ops[k];
        let _place = super::footer_more::hang_place(format!("the change to /{} ({})", sv(op, "file").trim_start_matches('/'), sv(op, "scope")));
        op["detail"] = Value::Null;
        if op.get("malformed").map_or(false, truthy) {
            let m = op["malformed"].clone();
            op["status"] = json!("MALFORMED");
            op["detail"] = m;
            continue;
        }
        if op.get("blocked").map_or(false, truthy) {
            let b = op["blocked"].clone();
            op["status"] = json!("REFUSED");
            op["detail"] = b;
            continue;
        }
        let Some(rel) = safe_rel(sv(op, "file"), false) else {
            set(op, "REFUSED", Some("path is outside the workspace or inside git or harness internals".into()));
            continue;
        };
        op["file"] = json!(rel);
        let text = v.load(&rel, &scopes);
        let kind = sv(op, "type").to_string();
        let scope = sv(op, "scope").to_string();
        match kind.as_str() {
            "hunk" => {
                let Some(text) = text else {
                    set(op, "MISMATCH", Some("file does not exist (use @NEW_FILE)".into()));
                    continue;
                };
                let (find, repl) = (sanitize_tree(&rel, sv(op, "find")), sanitize_tree(&rel, sv(op, "replace")));
                op["find"] = json!(find);
                op["replace"] = json!(repl);
                let (new, st, detail) = if find.split('\n').any(|x| x.trim() == ELIDE_M) { apply_elided(&text, &find, &repl) } else { apply_match(&rel, &text, Some(&scope), &find, &repl) };
                set(op, st, detail);
                if st == "OK" {
                    v.cur.insert(rel.clone(), Some(new));
                    touch(&mut dirty, &rel);
                } else if st == "MISMATCH" || st == "AMBIGUOUS" {
                    fails.push((k, text));
                }
            }
            "text_file" => {
                let Some(text) = text else {
                    set(op, "MISMATCH", Some("file does not exist".into()));
                    continue;
                };
                let mut lines = lines_of(&text);
                let (find, repl) = (sv(op, "find").to_string(), sv(op, "replace").to_string());
                let num = |key: &str| op.get(key).and_then(Value::as_u64).unwrap_or(0) as usize;
                let (lo, hi, count) = (num("lo"), num("hi"), num("count"));
                let total = |at: &[(usize, usize)]| -> usize { at.iter().map(|h| h.1).sum() };
                let (mut lo, mut hi) = (lo, hi);
                let mut at = text_hits(&lines, lo, hi, &find);
                if total(&at) != count && scope.starts_with("TEXT ") {
                    // Comment (order): the scope's range was measured before the script ran; an earlier hunk of the same script may have moved it, so it is measured again on the file as it is now
                    let (lo2, hi2, note2) = resolve_scope(&rel, &lines, Some(scope[5..].trim()));
                    if note2.is_none() {
                        (lo, hi) = (lo2, hi2);
                        at = text_hits(&lines, lo, hi, &find);
                    }
                }
                if total(&at) != count {
                    set(op, "MISMATCH", Some("an earlier change in this script moved or altered the matches; send the text replacement in its own script".into()));
                    continue;
                }
                if find.contains('\n') {
                    lines = text_replaced(&lines, lo, hi, &find, &repl);
                    v.cur.insert(rel.clone(), Some(lines.join("\n")));
                    touch(&mut dirty, &rel);
                    let now = lines.get(at[0].0).map(|l| l.trim().to_string()).unwrap_or_default();
                    set(op, "OK", Some(format!("{} lines of text {}, line {} now: {}", find.split('\n').count(), if repl.is_empty() { "removed" } else { "replaced" }, at[0].0 + 1, head(&now, 110))));
                    continue;
                }
                let at: Vec<usize> = at.into_iter().map(|h| h.0).collect();
                for &i in &at {
                    lines[i] = lines[i].replace(find.as_str(), &repl);
                }
                let shown = lines[at[0]].trim().to_string();
                // Comment (decision): an empty replacement that leaves a whole line empty removes that line (it used to leave a blank line behind); a later text replacement of the same script that was limited to a scope (lo, hi) was measured before the removal and may miss by a line, so it is refused with its own message and can be sent in a script of its own
                let gone: Vec<usize> = at.iter().copied().filter(|&i| repl.is_empty() && lines[i].trim().is_empty()).collect();
                for &i in gone.iter().rev() {
                    lines.remove(i);
                }
                v.cur.insert(rel.clone(), Some(lines.join("\n")));
                touch(&mut dirty, &rel);
                if !gone.is_empty() && gone.len() == at.len() {
                    set(op, "OK", Some(format!("{} line(s) removed, from line {}", gone.len(), gone[0] + 1)));
                } else {
                    let s = if shown.chars().count() <= 110 { shown } else { format!("{}...", head(&shown, 110)) };
                    set(op, "OK", Some(format!("line {} now: {}", at[0] + 1, s)));
                }
            }
            "tree_fix" => match text {
                None => set(op, "MISMATCH", Some(format!("tree file does not exist: /{}", rel))),
                Some(text) => {
                    let (fixed, summary, ferr) = tree_fix_file(&lines_of(&text));
                    match ferr {
                        Some(e) => set(op, "MISMATCH", Some(e)),
                        None => {
                            v.cur.insert(rel.clone(), Some(fixed.join("\n")));
                            touch(&mut dirty, &rel);
                            set(op, "OK", Some(summary));
                        }
                    }
                }
            },
            "tree_sync" => {
                let src = safe_rel(sv(op, "src"), false).filter(|s| !s.is_empty());
                let stext = match &src {
                    Some(s) => v.load(s, &scopes),
                    None => None,
                };
                match (text, stext, src) {
                    (None, _, _) => set(op, "MISMATCH", Some(format!("tree file does not exist: /{}", rel))),
                    (_, None, _) | (_, _, None) => {
                        let s0 = sv(op, "src");
                        let s0 = if s0.is_empty() { "?".to_string() } else { s0.to_string() };
                        set(op, "MISMATCH", Some(format!("code file does not exist: /{}", s0)));
                    }
                    (Some(text), Some(stext), Some(src)) => {
                        let do_prune = op.get("prune").map_or(false, truthy);
                        let descs = op.get("descs").cloned();
                        let (merged, added, preserved, unmatched, err) = tree_sync_branch(&lines_of(&text), &src, &lines_of(&stext), do_prune, descs.as_ref());
                        match err {
                            Some(e) => set(op, "MISMATCH", Some(e)),
                            None => {
                                v.cur.insert(rel.clone(), Some(merged.join("\n")));
                                touch(&mut dirty, &rel);
                                let mut d = if do_prune {
                                    format!("+{} added, {} preserved, {} pruned", added.len(), preserved, unmatched.len())
                                } else {
                                    format!("+{} added, {} preserved, {} unmatched kept", added.len(), preserved, unmatched.len())
                                };
                                if !unmatched.is_empty() {
                                    d += &format!("\n{}", unmatched.iter().map(|u| format!("    {}", u)).collect::<Vec<_>>().join("\n"));
                                    if !do_prune {
                                        d += &format!("\n    -> to delete confirmed-gone nodes (asks the user to confirm): @TREE sync /{} | prune", src);
                                    }
                                }
                                set(op, "OK", Some(d));
                            }
                        }
                    }
                }
            }
            "new_file" if op.get("copy_from").map_or(false, truthy) => {
                let cf = sv(op, "copy_from").to_string();
                let src = safe_rel(&cf, false).filter(|s| !s.is_empty());
                let stext = match &src {
                    Some(s) => v.load(s, &scopes),
                    None => None,
                };
                if text.is_some() {
                    set(op, "MISMATCH", Some("file exists: use @FILE hunks".into()));
                } else if stext.is_none() || src.is_none() {
                    set(op, "MISMATCH", Some(format!("copy source /{} does not exist", src.unwrap_or(cf))));
                } else if op.get("copy_first").map_or(false, truthy) {
                    let (src, stext) = (src.unwrap(), stext.unwrap());
                    let first = sv(op, "copy_first").to_string();
                    let stop = op.get("copy_stop").and_then(Value::as_str).map(String::from);
                    let (part, span, err) = copy_range(&stext, &first, stop.as_deref());
                    match err {
                        Some(e) => set(op, "MISMATCH", Some(format!("copy source /{}: {}", src, e))),
                        None => {
                            v.cur.insert(rel.clone(), Some(part.unwrap_or_default()));
                            v.meta.insert(rel.clone(), Some(default_meta(&rel)));
                            set(op, "OK", Some(format!("copied {} of /{}", span.unwrap_or_default(), src)));
                            touch(&mut dirty, &rel);
                        }
                    }
                } else {
                    let src = src.unwrap();
                    v.cur.insert(rel.clone(), stext);
                    let m = v.meta.get(&src).cloned().flatten();
                    v.meta.insert(rel.clone(), m);
                    set(op, "OK", Some(format!("copied from /{}", src)));
                    touch(&mut dirty, &rel);
                }
            }
            "new_file" => {
                let overwrite = op.get("overwrite").map_or(false, truthy);
                if text.is_some() && op.get("init").map_or(false, truthy) {
                    set(op, "ALREADY APPLIED", Some("ledger exists: update it with @FILE hunks scoped by its # Stage anchors".into()));
                } else if text.is_some() && !overwrite {
                    set(op, "MISMATCH", Some("file exists: use @FILE hunks (or '@NEW_FILE /<dst> from <src> | replace')".into()));
                } else {
                    let body = sv(op, "replace").to_string();
                    let note = if text.is_some() && overwrite {
                        Some("replaced verbatim".into())
                    } else if op.get("from_copy").map_or(false, truthy) {
                        Some("copied verbatim".into())
                    } else {
                        resent_hint(&rel, &body)
                    };
                    v.cur.insert(rel.clone(), Some(sanitize_tree(&rel, &body)));
                    if v.meta.get(&rel).and_then(|m| m.as_ref()).is_none() {
                        v.meta.insert(rel.clone(), Some(default_meta(&rel)));
                    }
                    set(op, "OK", note);
                    touch(&mut dirty, &rel);
                }
            }
            "delete" => {
                if text.is_none() {
                    op["status"] = json!("ALREADY APPLIED");
                } else {
                    v.cur.insert(rel.clone(), None);
                    let cs = CURRENT_SCRIPT.lock().unwrap().clone().unwrap_or_default();
                    set(op, "OK", TRAIL_NUM.captures(&cs).map(|c| format!("recoverable: @UNDO {} | /{}", &c[1], rel)));
                    touch(&mut dirty, &rel);
                }
            }
            "rename" => {
                let Some(dst) = safe_rel(sv(op, "to"), false) else {
                    set(op, "REFUSED", Some("target path is outside the repository".into()));
                    continue;
                };
                op["to"] = json!(dst);
                let dtext = v.load(&dst, &scopes);
                match (text, dtext) {
                    (None, Some(_)) => op["status"] = json!("ALREADY APPLIED"),
                    (None, _) => set(op, "MISMATCH", Some("source missing".into())),
                    (_, Some(_)) => set(op, "MISMATCH", Some("target already exists".into())),
                    (Some(text), None) => {
                        // Comment (order): the header is normally fixed when files are written; doing it here lets later hunks in the same script match the file as it will end up
                        v.cur.insert(dst.clone(), Some(ensure_line1_header(&dst, &text).0));
                        let m = v.meta.get(&rel).cloned().flatten();
                        v.meta.insert(dst.clone(), m);
                        v.cur.insert(rel.clone(), None);
                        // Comment (invariant): a rename moves a file's exact bytes (binary files, line endings, missing final newline); only a header rewrite or a later edit in the same script re-encodes it, as any edit does
                        // Comment (workaround): an edit made earlier in the same script was dropped: the original bytes were written whenever the header needed no rewrite (a Markdown catalog's hunk vanished on rename, 2026-12-18), and a file created in this script had no bytes at all
                        if let Some(raw0) = v.pre[&rel].raw.clone() {
                            if decode_bytes(&raw0).0 == text {
                                moved.insert(dst.clone(), (text.clone(), raw0));
                            }
                        }
                        new_mode.insert(dst.clone(), v.pre[&rel].mode);
                        op["status"] = json!("OK");
                        touch(&mut dirty, &rel);
                        touch(&mut dirty, &dst);
                    }
                }
            }
            _ => {}
        }
    }

    // Comment (invariant): a script's file changes apply together or not at all, also when a change fails only here, while being applied (a MISMATCH found after the guard passed): nothing is written, so a later @RUN never runs against a half-patched set of files
    if ops.iter().any(|o| ["MISMATCH", "AMBIGUOUS", "MALFORMED"].contains(&sv(o, "status"))) {
        for o in ops.iter_mut() {
            if sv(o, "status") == "OK" {
                set(o, "REFUSED", Some(HELD_BACK.into()));
            }
        }
        dirty.clear();
    }

    let mut changed: Vec<String> = Vec::new();
    for rel in &dirty {
        let Some(cur) = v.cur.get(rel).cloned().flatten() else {
            if os_path_isfile(rel) {
                std::fs::remove_file(rel).unwrap_or_else(|e| panic!("OSError: {}", e));
                super::io::log_harness_delete(rel);
                changed.push(rel.clone());
            }
            continue;
        };
        let text = ensure_line1_header(rel, &sanitize_tree(rel, &cur)).0;
        let data = match moved.get(rel) {
            Some((t, raw)) if *t == text => raw.clone(),
            _ => encode_text(&text, &v.meta.get(rel).cloned().flatten().unwrap_or_else(|| default_meta(rel))),
        };
        let pre_raw = v.pre.get(rel).and_then(|p| p.raw.clone());
        if Some(&data) != pre_raw.as_ref() {
            write_bytes(rel, &data).unwrap_or_else(|e| panic!("OSError: {}", e));
            changed.push(rel.clone());
            if pre_raw.is_none() && cfg!(unix) {
                let mode = new_mode.get(rel).copied().flatten().filter(|m| *m != 0).or(if text.starts_with("#!") { Some(0o755) } else { None });
                if let Some(m) = mode {
                    chmod(rel, m);
                }
            }
        }
    }

    let deleting = |o: &Value| ["delete", "rename"].contains(&sv(o, "type")) && sv(o, "status") == "OK";
    let mut folders: Vec<String> = ops.iter().filter(|o| deleting(o) && o.get("folder").map_or(false, truthy)).map(|o| sv(o, "folder").to_string()).collect::<BTreeSet<_>>().into_iter().collect();
    folders.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()));
    for d in &folders {
        let mut dirs = Vec::new();
        if Path::new(d).is_dir() {
            walk_dirs(d, &mut dirs);
        }
        dirs.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()));
        for root in dirs {
            if std::fs::read_dir(&root).map_or(false, |mut r| r.next().is_none()) {
                let _ = std::fs::remove_dir(&root);
            }
        }
    }
    let pruned = prune_emptied_parents(&ops.iter().filter(|o| deleting(o)).map(|o| sv(o, "file").to_string()).collect::<Vec<_>>());
    let (checks, rolled) = if changed.is_empty() { (ODict::new(), HashSet::new()) } else { check_files(&changed, &v.pre) };
    print("\n=== EXECUTION SCORECARD ===");
    for (k, op) in ops.iter_mut().enumerate() {
        let mut files = vec![sv(op, "file").to_string()];
        if op.get("to").map_or(false, truthy) && sv(op, "status") == "OK" {
            files.push(sv(op, "to").to_string());
        }
        if sv(op, "status") == "OK" && files.iter().any(|f| rolled.contains(f)) {
            op["status"] = json!("ROLLED BACK");
        }
        let diag = fails.iter().any(|f| f.0 == k);
        let status = sv(op, "status").to_string();
        let detail = op.get("detail").cloned().unwrap_or(Value::Null);
        let st = if truthy(&detail) && !diag { format!("{} ({})", status, pystr(&detail)) } else { status.clone() };
        let chk = if status == "OK" || status == "ROLLED BACK" { checks.get(files.last().unwrap()).filter(|c| !c.is_empty()).cloned().unwrap_or_else(|| "UNCHANGED".into()) } else { "-".into() };
        print(&format!("  [{}] /{} | Scope: {} | {} | Check: {}", st, sv(op, "file").trim_start_matches('/'), pystr(&op["scope"]), pystr(&op["label"]), chk));
    }
    report_removed_comments(&changed, &v.pre, &rolled);
    report_removed_definitions(&changed, &v.pre, &rolled);
    report_kb_format(&changed, &v.pre, &rolled);
    let live: Vec<String> = changed.iter().filter(|r| !rolled.contains(*r)).cloned().collect();
    kb_touch(&live);
    report_pruned(&pruned);
    suggest_line_edits(ops);
    let seen: BTreeSet<String> = ops.iter().map(|o| sv(o, "status").to_string()).collect();
    const BAD: [&str; 5] = ["MISMATCH", "AMBIGUOUS", "MALFORMED", "ROLLED BACK", "REFUSED"];
    if BAD.iter().any(|s| seen.contains(*s)) {
        RUN_FAILED.store(true, Ordering::SeqCst);
    }
    {
        let mut fk = FAIL_KINDS.lock().unwrap();
        for o in ops.iter() {
            let s = sv(o, "status");
            if s == "ROLLED BACK" {
                fk.insert("code".into());
            } else if s == "REFUSED" && !sv(o, "detail").contains("held back") {
                fk.insert("scope".into());
            } else if ["MISMATCH", "AMBIGUOUS", "MALFORMED"].contains(&s) {
                fk.insert("edit".into());
            }
        }
    }
    for st in BAD {
        if !seen.contains(st) {
            continue;
        }
        if st == "MALFORMED" && !ops.iter().any(|o| sv(o, "status") == "MALFORMED" && (sv(o, "detail").contains("missing") || sv(o, "detail").contains("expected '"))) {
            print("  -> [MALFORMED]: fix what the parentheses above say, then resend that directive.");
            continue;
        }
        let ns = NEXT_STEPS.iter().find(|(key, _)| *key == st).map_or("", |(_, t)| t.as_str());
        print(&format!("  -> [{}]: {}", st, ns));
    }
    if checks.iter().any(|(_, c)| c.contains("BUILD_PENDING")) {
        print("  -> [BUILD_PENDING]: fix the errors listed under COMPILER DIAGNOSTICS in the next script.");
    }
    if seen.len() == 1 && seen.contains("ALREADY APPLIED") {
        print("  -> Every hunk was already on disk, so nothing changed: an earlier script made these edits. Do not resend them; go on with the next step (if the user pasted the same script twice, tell them in one sentence which script comes next).");
    }
    for (k, text) in &fails {
        let op = &ops[*k];
        print_diagnostics(sv(op, "file"), text, sv(op, "scope"), sv(op, "find"), sv(op, "status"), op.get("detail").and_then(Value::as_str));
    }
    // Comment (decision): a new file that .gitignore hides cannot be committed, and the failure used to show only at @GIT_COMMIT; warn as soon as it is created (a warning, never a refusal)
    if gv(&MODE) == "git" {
        for rel in &live {
            if v.pre.get(rel).map_or(true, |p| p.raw.is_none()) && os_path_isfile(rel) && run_git(&["check-ignore", "-q", "--", rel.as_str()]).0 == 0 {
                print(&format!("  [WARN] /{} is ignored by .gitignore: a commit naming it will fail unless the ignore rule is changed", rel));
            }
        }
    }
    tree_sync_reminder(&live, &v.pre);
    let code_rel = os_path_relpath(&CODE_PATH, ".").replace('\\', "/");
    if live.iter().any(|r| os_path_abspath(r) == *CODE_PATH) {
        if let Some(raw) = v.pre.get(&code_rel).and_then(|p| p.raw.clone()).filter(|r| !r.is_empty()) {
            write_bytes(&os_path_join(&[&SELF_DIR, "harness.prev.py"]), &raw).unwrap_or_else(|e| panic!("OSError: {}", e));
            let b = os_path_basename(&CODE_PATH);
            print(&format!("\n  NOTE: {} patched itself; the previous version is saved as harness.prev.py. If the harness misbehaves, copy that file over {}.", b, b));
        }
    }

    let mut files_log = Map::new();
    for rel in &changed {
        let post = sha_of(rel);
        let p = &v.pre[rel];
        if post != sha_bytes(p.raw.as_deref()) {
            files_log.insert(rel.clone(), json!({"pre": pack(p.raw.as_deref()), "mode": p.mode, "post_sha": post, "undone": false}));
        }
    }
    let hunk_log: Vec<Value> = ops
        .iter()
        .map(|o| {
            let mut m = Map::new();
            for key in ["type", "file", "to", "scope", "label", "status", "find", "replace"] {
                m.insert(key.into(), o.get(key).cloned().unwrap_or(Value::Null));
            }
            Value::Object(m)
        })
        .collect();
    (hunk_log, files_log)
}
