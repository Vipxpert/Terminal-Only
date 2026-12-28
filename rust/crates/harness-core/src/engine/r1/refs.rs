// /llm_harness/rust/crates/harness-core/src/engine/r1/refs.rs
//! harness.py L5787-6057: definitions and call sites across the workspace (@PROBE ... | Refs), the inspection log behind [REVISIT], [FRAGMENTED] and [STALE READ], and the @CONTEXT ledger.

use super::consts::{gv, HARNESS_DIR};
use super::graph::CODE_EXTS;
use super::io::{encode_surrogateescape, load_json, norm_nl, read_bytes, recent_harness_writes, save_json, sha_bytes};
use super::pyos::os_path_join;
use super::readonly::repo_files;
use super::scope::{block_bounds, code_only, def_info, indent_of, resolve_scope, DEF_KW, SFC_BLOCK, SKIPPABLE};
use super::search::{verdict_items, verdicts_path};
use super::stubs::{gloss_due, kb_touch, print, show_verdicts_for, state_lock, CURRENT_SESSION};
use crate::engine::common::sha1_hex;
use regex::Regex;
use serde_json::{json, Value};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, LazyLock, Mutex};

pub static IDENT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z_$][\w$]*").unwrap());
static CONST_HEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:(?:export\s+)?(?:const|let|var)\s+)?([A-Z][A-Z0-9_]{2,})\s*(?::[^=]+)?=").unwrap());

/// CONST_RE.match(ln).group(1): the name of a top-level constant the line assigns.
// Comment (workaround): regex crate has no lookahead; CONST_RE ends in =(?!=), so the character after the match is checked instead (no other way through the pattern ends before a second '=')
pub fn const_name(ln: &str) -> Option<String> {
    let m = CONST_HEAD.captures(ln)?;
    if ln[m.get(0).unwrap().end()..].starts_with('=') {
        return None;
    }
    Some(m[1].to_string())
}

static NOT_CALLS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    "and or not if elif else for while return in is lambda with as assert await yield def class func function switch case catch typeof new delete void go defer select except raise from import print".split(' ').filter(|w| *w != "print").collect()
});

pub type RepoLines = Arc<Vec<(String, Vec<String>)>>;
static _REPO_LINES: Mutex<Option<RepoLines>> = Mutex::new(None);

/// [(rel, lines)] for every source file in the workspace, read once per run.
pub fn repo_code_lines() -> RepoLines {
    let mut g = _REPO_LINES.lock().unwrap();
    if let Some(r) = g.as_ref().filter(|r| !r.is_empty()) {
        return r.clone();
    }
    let mut out = Vec::new();
    for f in repo_files(".") {
        if !CODE_EXTS.iter().any(|e| f.ends_with(e)) {
            continue;
        }
        let Ok(meta) = std::fs::metadata(&f) else { continue };
        if meta.len() > 1000000 {
            continue;
        }
        let Ok(raw) = read_bytes(&f) else { continue };
        if !raw[..raw.len().min(4096)].contains(&0) {
            let lines = norm_nl(&String::from_utf8_lossy(&raw)).split('\n').map(String::from).collect();
            out.push((f.clone(), lines));
        }
    }
    let r = Arc::new(out);
    *g = Some(r.clone());
    r
}

/// (file, line, kind) of one definition.
pub type DefSite = (String, usize, String);

/// name -> [(file, line, kind)] for every definition and top-level constant in the workspace's source files.
pub fn definition_index() -> HashMap<String, Vec<DefSite>> {
    let mut index: HashMap<String, Vec<DefSite>> = HashMap::new();
    for (f, lines) in repo_code_lines().iter() {
        for (i, ln) in lines.iter().enumerate() {
            if let Some((name, _)) = def_info(ln) {
                if !SFC_BLOCK.is_match(ln) {
                    let kind = DEF_KW.captures(ln).map_or("def".to_string(), |m| m.get(1).map_or("None".to_string(), |g| g.as_str().to_string()));
                    index.entry(name).or_default().push((f.clone(), i + 1, kind));
                    continue;
                }
            }
            if let Some(c) = const_name(ln) {
                index.entry(c).or_default().push((f.clone(), i + 1, "const".into()));
            }
        }
    }
    index
}

/// Name of the innermost definition whose body contains line index i, or None at top level.
pub fn enclosing_definition(lines: &[String], i: usize) -> Option<String> {
    let mut ind = indent_of(&lines[i]);
    for j in (0..=i).rev() {
        if let Some((name, _)) = def_info(&lines[j]) {
            if j == i || indent_of(&lines[j]) < ind || lines[i].trim().is_empty() {
                return Some(name);
            }
        }
        let s = lines[j].trim();
        if !s.is_empty() && !SKIPPABLE.iter().any(|p| s.starts_with(p)) && j != i {
            ind = ind.min(indent_of(&lines[j]));
        }
    }
    None
}

fn ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// re.search(r"(?<![\w$])" + re.escape(name) + r"\s*\(", ln) is not None.
// Comment (workaround): regex crate has no lookbehind; every start of name is tried, overlapping ones too, as the regex search would
pub fn call_hit(ln: &str, name: &str) -> bool {
    (0..=ln.len()).filter(|&p| ln.is_char_boundary(p) && ln[p..].starts_with(name)).any(|p| !ln[..p].chars().next_back().map_or(false, ident) && ln[p + name.len()..].trim_start().starts_with('('))
}

/// Call-shaped uses of name across the source files, each with the function it sits in.
pub fn call_sites(name: &str) -> Vec<(String, usize, Option<String>)> {
    let mut out = Vec::new();
    for (f, lines) in repo_code_lines().iter() {
        for (i, ln) in lines.iter().enumerate() {
            if !call_hit(ln, name) || def_info(ln).map_or(false, |x| x.0 == name) {
                continue;
            }
            let anon = if [".go", ".js", ".mjs", ".ts", ".jsx", ".tsx", ".vue"].iter().any(|e| f.ends_with(e)) && indent_of(ln) > 0 { Some("(anonymous function)".to_string()) } else { None };
            out.push((f.clone(), i + 1, enclosing_definition(lines, i).or(anon)));
        }
    }
    out
}

pub fn print_call_sites(name: &str) {
    let sites = call_sites(name);
    let shared = definition_index().get(name).map_or(0, Vec::len);
    if shared > 1 {
        print(&format!("  call sites (text, by name): {}; {} definitions are named {}, so some of these call another one", sites.len(), shared, name));
    } else {
        print(&format!("  call sites (text): {}", sites.len()));
    }
    for (f, n, func) in sites.iter().take(20) {
        print(&format!("    /{}:{} in {}", f, n, func.as_deref().unwrap_or("(top level)")));
    }
    if sites.len() > 20 {
        print(&format!("    ... +{} more", sites.len() - 20));
    }
}

/// The dotted call text that ends at the identifier code[start..end] (refs_in_scope's walk back over '.' and identifier starts).
pub fn call_prefix(code: &str, start: usize, end: usize) -> String {
    let mut s = start;
    while let Some(c) = code[..s].chars().next_back() {
        if c == '.' || c.is_ascii_alphabetic() || c == '_' || c == '$' {
            s -= c.len_utf8();
        } else {
            break;
        }
    }
    code[s..end].trim_start_matches('.').to_string()
}

/// What a scope uses: each project name with its use lines and definition sites, plus the calls that resolve outside the project.
pub fn refs_in_scope(rel: &str, lines: &[String], target: Option<&str>) {
    let (lo, hi, note) = resolve_scope(rel, lines, target);
    if let Some(note) = note.filter(|n| !n.is_empty()) {
        print(&format!("--- [SCOPE NOT RESOLVED: {}] ---", note));
        return;
    }
    let index = definition_index();
    let own = lines.get(lo).and_then(|l| def_info(l));
    let mut uses: Vec<(String, Vec<usize>)> = Vec::new();
    let mut external: BTreeMap<String, usize> = BTreeMap::new();
    let end = hi.min(lines.len());
    let outside_def = |d: &&DefSite| !(d.0 == rel && lo < d.1 && d.1 <= hi);
    for i in lo..end {
        let code = code_only(&lines[i], true);
        for m in IDENT_RE.find_iter(&code) {
            let name = m.as_str();
            if own.as_ref().map_or(false, |o| o.0 == name) && i == lo {
                continue;
            }
            if index.get(name).map_or(false, |ds| ds.iter().any(|d| outside_def(&d))) {
                match uses.iter_mut().find(|u| u.0 == name) {
                    Some(u) => u.1.push(i + 1),
                    None => uses.push((name.to_string(), vec![i + 1])),
                }
            } else if !index.contains_key(name) && !NOT_CALLS.contains(name) && code[m.end()..].trim_start().starts_with('(') {
                external.entry(call_prefix(&code, m.start(), m.end())).or_insert(i + 1);
            }
        }
    }
    print(&format!("--- [Refs: /{} | {} (L{}-{}) | {} project name(s), {} external call(s)] ---", rel, target.filter(|t| !t.is_empty()).unwrap_or("TOP"), lo + 1, end, uses.len(), external.len()));
    uses.sort_by_key(|u| u.1[0]);
    for (name, at_lines) in &uses {
        let defs: Vec<&DefSite> = index[name].iter().filter(|d| outside_def(d)).collect();
        let mut at = at_lines.iter().take(6).map(|n| format!("L{}", n)).collect::<Vec<_>>().join(", ");
        if at_lines.len() > 6 {
            at += &format!(" +{}", at_lines.len() - 6);
        }
        let where_ = if defs.len() == 1 {
            format!("/{}:{} ({})", defs[0].0, defs[0].1, defs[0].2)
        } else {
            format!("{} definitions: {}", defs.len(), defs.iter().take(3).map(|d| format!("/{}:{}", d.0, d.1)).collect::<Vec<_>>().join(", "))
        };
        print(&format!("  {:<28} used {:<18} -> {}", name, at, where_));
    }
    if !external.is_empty() {
        print(&format!("  external calls: {}", external.keys().take(40).cloned().collect::<Vec<_>>().join(", ")));
    }
}

// Comment: module globals set while a script runs (harness.py L5893, assigned at L26231); CURRENT_PART's type is not settled by r1 code (see PROGRESS Uncertain)
pub static CURRENT_SCRIPT: Mutex<Option<String>> = Mutex::new(None);
pub static CURRENT_RUN: Mutex<Option<String>> = Mutex::new(None);
pub static CURRENT_PART: Mutex<Option<String>> = Mutex::new(None);

/// CURRENT_PART's text ("1/2") from the payload's part, which the parser keeps as [part, total] as Python's tuple; None when the script is not split.
// Comment (invariant): the setters read P["part"] as a string, which it never is, so every part ran as a whole script and part 1 of 2 printed the full standing rules
pub fn part_text(v: &Value) -> Option<String> {
    match v {
        Value::Array(a) if a.len() == 2 => Some(format!("{}/{}", a[0], a[1])),
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

pub fn inspections_path() -> String {
    os_path_join(&[&gv(&HARNESS_DIR), "inspections.json"])
}

/// name -> (start, end) of each definition a read covered, in first-seen order.
pub type Units = Vec<(String, (usize, usize))>;

/// The definitions a line range covers (innermost, qualified by their parent), plus whether it touched code outside any definition.
pub fn read_units(lines: &[String], a: usize, b: usize) -> (Units, bool) {
    let mut defs: Vec<(String, usize, usize)> = Vec::new();
    for (j, ln) in lines.iter().enumerate() {
        if let Some((name, _)) = def_info(ln) {
            if !SFC_BLOCK.is_match(ln) {
                let (s, e) = block_bounds(lines, j, false);
                defs.push((name, s, e));
            }
        }
    }
    let (mut units, mut outside): (Units, bool) = (Vec::new(), false);
    for i in a..b {
        let cont: Vec<usize> = (0..defs.len()).filter(|&k| defs[k].1 <= i && i < defs[k].2).collect();
        if cont.is_empty() {
            outside = outside || !lines[i].trim().is_empty();
            continue;
        }
        let d = *cont.iter().min_by_key(|&&k| defs[k].2 - defs[k].1).unwrap();
        let parent = (0..defs.len()).filter(|&p| p != d && defs[p].1 <= defs[d].1 && defs[d].2 <= defs[p].2).min_by_key(|&p| defs[p].2 - defs[p].1);
        let name = match parent {
            Some(p) => format!("{}.{}", defs[p].0, defs[d].0),
            None => defs[d].0.clone(),
        };
        let span = (defs[d].1, defs[d].2);
        match units.iter_mut().find(|u| u.0 == name) {
            Some(u) => u.1 = span,
            None => units.push((name, span)),
        }
    }
    (units, outside)
}

static _REVISIT_HINTED: Mutex<Vec<String>> = Mutex::new(Vec::new());
static _FRAGMENT_HINTED: Mutex<Vec<String>> = Mutex::new(Vec::new());
// Comment (decision): 1500 lines (three probe caps) is about what a chat can hold whole without crowding out its work, so a file up to that size is pointed to the whole read; harness.py-sized files are meant to be read by scope and get neither hint; 3000 caps Lines | all so a stray whole read of a generated file cannot flood the output
pub const FRAGMENT_LINES: usize = 1500;
pub const WHOLE_CAP: usize = 3000;

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

fn tm(v: &Value) -> f64 {
    v.get("time").and_then(Value::as_f64).unwrap_or(0.0)
}

fn session() -> Option<String> {
    CURRENT_SESSION.lock().unwrap().clone().filter(|s| !s.is_empty())
}

fn slice(lines: &[String], s: usize, e: usize) -> &[String] {
    let e = e.min(lines.len());
    &lines[s.min(e)..e]
}

/// sha1 of the lines joined by newlines, encoded as Python's surrogateescape does.
fn lines_fp(lines: &[String]) -> String {
    sha1_hex(&encode_surrogateescape(&lines.join("\n")))
}

/// Track which scripts of this session read parts of a small file; on the third, say once to read it whole.
pub fn note_fragments(rel: &str, lines: &[String], a: usize, b: usize) {
    // Comment (decision): the user watched a chat build against an HTML prototype it had read in parts over several prompts and miss what was in the parts it no longer held; parts read in different prompts drop out of context one at a time and a gap goes unnoticed, while a file read whole stays coherent and its absence shows, so a small file read in parts across scripts gets one hint per session; the hint is for a reference the work needs whole and that stays put over a long session, and a file that changes resets the count, so code being edited never gets it
    let Some(sess) = session() else { return };
    if lines.len() > FRAGMENT_LINES || _FRAGMENT_HINTED.lock().unwrap().iter().any(|r| r == rel) {
        return;
    }
    let fp = lines_fp(lines);
    let key = format!("#reads:{}:{}", sess, rel);
    let run = json!(*CURRENT_RUN.lock().unwrap());
    let (fire, nruns) = {
        let _lock = state_lock("note_fragments");
        let mut log = load_json(&inspections_path(), json!({}));
        let old = log.get(&key).filter(|v| truthy(Some(v))).cloned().unwrap_or(json!({}));
        let mut rec = old.clone();
        if rec.get("fp") != Some(&json!(fp)) {
            rec = json!({"fp": fp, "runs": [], "whole": false, "hinted": old.get("hinted").cloned().unwrap_or(json!(false))});
        }
        if a == 0 && b >= lines.len() {
            rec["whole"] = json!(true);
        } else {
            let mut runs = rec["runs"].as_array().cloned().unwrap_or_default();
            if !runs.contains(&run) {
                runs.push(run.clone());
                let n = runs.len();
                rec["runs"] = json!(runs[n.saturating_sub(10)..].to_vec());
            }
        }
        rec["time"] = json!(now());
        let nruns = rec["runs"].as_array().map_or(0, Vec::len);
        let fire = !truthy(rec.get("whole")) && !truthy(rec.get("hinted")) && nruns >= 3;
        if fire {
            rec["hinted"] = json!(true);
        }
        log[key.as_str()] = rec;
        save_json(&inspections_path(), &log);
        (fire, nruns)
    };
    if fire {
        _FRAGMENT_HINTED.lock().unwrap().push(rel.to_string());
        print(&format!("  -> [FRAGMENTED] /{} ({}L) unchanged, read in parts across {} scripts of this session: if your work needs its full picture (a reference such as a prototype, a spec or a sample that stays the same over the session), read it whole in one probe (@PROBE /{} | Lines | all) and work from that copy; parts read in different prompts drop out of context one at a time and a missing part goes unnoticed, while a file read whole stays coherent and its absence shows", rel, lines.len(), nruns, rel));
    }
}

/// Record the exact lines this chat was shown of a file as it is now.
// Comment (decision): the log behind [REVISIT] marks a definition as read when any part of it was, which is enough for a hint but not for leaving text out, so passed reads look here
fn note_shown(log: &mut Value, rel: &str, lines: &[String], a: usize, b: usize, now: f64) {
    let Some(sess) = session().filter(|_| crate::engine::r3::passreads::shown_whole()) else { return };
    let (key, fp, host) = (format!("#shown:{sess}:{rel}"), lines_fp(lines), crate::engine::r3::passreads::reader());
    let mut spans = log.get(&key).filter(|r| r["fp"] == json!(fp) && r["host"] == json!(host)).and_then(|r| r["spans"].as_array().cloned()).unwrap_or_default();
    spans.push(json!([a, b.min(lines.len()), now]));
    let n = spans.len();
    log[key.as_str()] = json!({"fp": fp, "host": host, "spans": spans[n.saturating_sub(60)..].to_vec(), "time": now});
}

/// When this chat last saw lines a..b of a file, all of them after `since` and with the file unchanged; None when any line is missing.
pub fn shown_since(rel: &str, lines: &[String], a: usize, b: usize, since: f64) -> Option<f64> {
    let log = load_json(&inspections_path(), json!({}));
    let rec = log.get(format!("#shown:{}:{}", session()?, rel))?;
    if rec["fp"] != json!(lines_fp(lines)) || rec["host"] != json!(crate::engine::r3::passreads::reader()) {
        return None;
    }
    covered_since(&rec["spans"], a, b.min(lines.len()), since)
}

fn covered_since(spans: &Value, a: usize, b: usize, since: f64) -> Option<f64> {
    let mut have: Vec<(usize, usize, f64)> = spans.as_array()?.iter().filter_map(|s| Some((s[0].as_u64()? as usize, s[1].as_u64()? as usize, s[2].as_f64()?))).filter(|s| s.2 > since).collect();
    have.sort_by_key(|s| (s.0, s.1));
    let (mut at, mut oldest) = (a, f64::INFINITY);
    for (s, e, t) in have {
        if at >= b || s > at {
            break;
        }
        if e > at {
            at = e;
            oldest = oldest.min(t);
        }
    }
    (a < b && at >= b).then_some(oldest)
}

#[cfg(test)]
mod shown_tests {
    use super::*;

    #[test]
    fn lines_count_as_had_only_when_every_one_was_shown_after_the_compaction() {
        let spans = json!([[0, 10, 5.0], [10, 20, 7.0], [30, 40, 9.0]]);
        assert_eq!(covered_since(&spans, 2, 18, 0.0), Some(5.0));
        assert_eq!(covered_since(&spans, 2, 18, 6.0), None, "a read from before the compaction is gone");
        assert_eq!(covered_since(&spans, 12, 18, 6.0), Some(7.0));
        assert_eq!(covered_since(&spans, 15, 35, 0.0), None, "a gap was never shown");
        assert_eq!(covered_since(&spans, 5, 5, 0.0), None);
    }
}

/// Record what a read covered; say when the same definition was read before and has not changed since (context was lost, or it is still in context).
pub fn note_inspection(rel: &str, lines: &[String], a: usize, b: usize) {
    let (units, outside) = read_units(lines, a, b);
    note_fragments(rel, lines, a, b);
    kb_touch(&[rel.to_string()]);
    let mut seen: Vec<(String, String)> = units.iter().map(|(n, (s, e))| (format!("{}()", n), lines_fp(slice(lines, *s, *e)))).collect();
    if outside {
        seen.push(("(code outside definitions)".into(), lines_fp(lines)));
    }
    let now = now();
    let sess = CURRENT_SESSION.lock().unwrap().clone();
    let run = json!(*CURRENT_RUN.lock().unwrap());
    let script = CURRENT_SCRIPT.lock().unwrap().clone();
    let mut again: Vec<(String, Value)> = Vec::new();
    {
        let _lock = state_lock("note_inspection");
        let mut log = load_json(&inspections_path(), json!({}));
        for (name, fp) in &seen {
            let key = format!("{}#{}", rel, name);
            if let Some(prev) = log.get(&key).filter(|p| truthy(Some(p))) {
                if prev.get("fp") == Some(&json!(fp)) && prev.get("run").unwrap_or(&Value::Null) != &run {
                    again.push((name.clone(), prev.clone()));
                }
            }
            log[key.as_str()] = json!({"fp": fp, "session": sess, "script": script, "run": run, "time": now});
        }
        note_shown(&mut log, rel, lines, a, b, now);
        if log.as_object().map_or(0, |o| o.len()) > 5000 {
            let mut items: Vec<(String, Value)> = log.as_object().unwrap().clone().into_iter().collect();
            items.sort_by(|x, y| tm(&x.1).partial_cmp(&tm(&y.1)).unwrap_or(Ordering::Equal));
            let n = items.len();
            log = Value::Object(items.into_iter().skip(n - 4000).collect());
        }
        save_json(&inspections_path(), &log);
    }
    // Comment (decision): one line per definition filled the output when a chat reread a file it was about to edit; the names are joined into one line per file, with the most recent earlier read
    if !again.is_empty() {
        let mut best = 0;
        for (k, x) in again.iter().enumerate() {
            if tm(&x.1) > tm(&again[best].1) {
                best = k;
            }
        }
        let prev = &again[best].1;
        let age = now - prev.get("time").and_then(Value::as_f64).unwrap_or(now);
        let when = if age < 7200.0 {
            format!("{}m", (age / 60.0).floor() as i64)
        } else if age < 172800.0 {
            format!("{}h", (age / 3600.0).floor() as i64)
        } else {
            format!("{}d", (age / 86400.0).floor() as i64)
        };
        let names: Vec<&str> = again.iter().map(|x| x.0.as_str()).collect();
        let reread = if lines.len() <= FRAGMENT_LINES && gloss_due("[REVISIT]") { format!("; a reference you need whole and no longer hold verbatim -> reread it whole in one probe: @PROBE /{} | Lines | all", rel) } else { String::new() };
        let more = if names.len() > 6 { format!(" and {} more", names.len() - 6) } else { String::new() };
        let by = match prev.get("session").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            Some(s) => format!("session {}", s),
            None => "a script without a session".into(),
        };
        let from = prev.get("script").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("?");
        print(&format!("  [REVISIT] /{}: {}{} unchanged since read {} ago by {} ({}){}", rel, names[..names.len().min(6)].join(", "), more, when, by, from, reread));
    }
    let scoped: Vec<String> = units.iter().map(|u| format!("{}#{}", rel, u.0)).collect();
    let covered = show_verdicts_for(rel, &scoped);
    // Comment (decision): re-reading unchanged code with no verdict on it is the sign of a sweep without notes (find more to optimize, audit everything); the hint points to @VERDICT, and to @CAMPAIGN only as something to offer the user, who starts sweeps; it prints once per session, since rereading before an edit is normal and the same hint every run was noise
    let hint_key = format!("#revisit-hint:{}", sess.clone().unwrap_or_default());
    let has_sess = sess.as_deref().map_or(false, |s| !s.is_empty());
    if !again.is_empty() && covered == 0 && _REVISIT_HINTED.lock().unwrap().is_empty() && !(has_sess && truthy(load_json(&inspections_path(), json!({})).get(&hint_key))) {
        _REVISIT_HINTED.lock().unwrap().push(rel.to_string());
        if has_sess {
            let _lock = state_lock("note_inspection");
            let mut log = load_json(&inspections_path(), json!({}));
            log[hint_key.as_str()] = json!({"fp": "", "time": now});
            save_json(&inspections_path(), &log);
        }
        let first = &again[0].0;
        let target = format!("/{}{}", rel, if first.starts_with('(') { String::new() } else { format!("#{}", &first[..first.len() - 2]) });
        print(&format!("  -> [REVISIT] read before and unchanged, with no verdict on it: once you have judged code, stamp it once with @VERDICT {} | <verdict> | <note> (or the whole file or folder), so the next pass and other chats see your conclusion here instead of reading it again; for a broad sweep the user asked for (find more to optimize, audit everything), offer the user @CAMPAIGN so each area gets one verdict", target));
    }
}

/// Before a script edits a file, name the definitions this session read earlier that changed since outside the harness (the user's editor, another tool), so the AI rereads them before trusting what it remembers; a warning only, the edit still applies.
pub fn warn_stale_reads(rel: &str, text: &str, raw: &[u8], edited: &[String]) {
    let Some(sess) = session() else { return };
    let run = json!(*CURRENT_RUN.lock().unwrap());
    let log = load_json(&inspections_path(), json!({}));
    let pre = format!("{}#", rel);
    let mut mine: Vec<(String, Value)> = log.as_object().map_or(Vec::new(), |o| {
        o.iter()
            .filter(|(k, v)| k.starts_with(&pre) && k.ends_with("()") && v.get("session").and_then(Value::as_str) == Some(sess.as_str()) && v.get("run").unwrap_or(&Value::Null) != &run)
            .map(|(k, v)| (k[pre.len()..].to_string(), v.clone()))
            .collect()
    });
    if mine.is_empty() {
        return;
    }
    // Comment (decision): when the file's current bytes are the harness's own last write, the change came through a script (this AI's edits, or another session's scoped ones), so it is not a stale read
    let since = mine.iter().map(|m| tm(&m.1)).fold(f64::INFINITY, f64::min);
    if let Some(h) = sha_bytes(Some(raw)) {
        if recent_harness_writes(since).get(rel).map_or(false, |s| s.contains(&h)) {
            return;
        }
    }
    let lines: Vec<String> = text.split('\n').map(String::from).collect();
    let (units, _) = read_units(&lines, 0, lines.len());
    mine.sort_by(|x, y| x.0.cmp(&y.0));
    let mut stale: Vec<(String, Value)> = Vec::new();
    for (name, v) in &mine {
        let base = &name[..name.len() - 2];
        if let Some((_, (s, e))) = units.iter().find(|u| u.0 == base) {
            if v.get("fp") != Some(&json!(lines_fp(slice(&lines, *s, *e)))) {
                stale.push((name.clone(), v.clone()));
            }
        }
    }
    let scopes: Vec<String> = edited.iter().filter(|s| !s.is_empty() && s.as_str() != "TOP" && s.as_str() != "TEXT").map(|s| s.replacen("TEXT", "", 1).trim().to_string()).collect();
    let (mut hit, mut other): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    for (name, v) in &stale {
        let base = &name[..name.len() - 2];
        let here = scopes.iter().any(|s| base == s || base.ends_with(&format!(".{}", s)) || s.ends_with(&format!(".{}", base)));
        let item = format!("{} ({})", name, v.get("script").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("?"));
        if here {
            hit.push(item);
        } else {
            other.push(item);
        }
    }
    // Comment (decision): one line per definition repeated the same sentence for every stale function of a file (four lines for one Go file, 2026-12-07); the names join into one line per file, the edited ones on their own line since they need a reread, and the long reason for the others prints once per rules window like other footer tags
    let listed = |xs: &[String]| format!("{}{}", xs[..xs.len().min(8)].join(", "), if xs.len() > 8 { format!(" and {} more", xs.len() - 8) } else { String::new() });
    if !hit.is_empty() {
        print(&format!("  [STALE READ] /{} {}, which this script edits, changed outside the harness since this session read it: reread before trusting what you remember; the edit still applies", rel, listed(&hit)));
    }
    if !other.is_empty() {
        let tail = if gloss_due("[STALE READ]") { " changed outside the harness since this session read it, but this script edits other code in the file; the edit still applies" } else { " changed outside the harness; this script edits other code" };
        print(&format!("  [STALE READ] /{} {}{}", rel, listed(&other), tail));
    }
}

pub static _VERDICT_SHOWN: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
// Comment (decision): filled by the same code that picks or skips each note, rule and verdict, so @CONTEXT can never disagree with what the chat was actually sent
pub static CONTEXT_LEDGER: Mutex<Vec<(String, String, String, String)>> = Mutex::new(Vec::new());
pub static CONTEXT_WANTED: AtomicBool = AtomicBool::new(false);

/// Record one thing this run sent the chat or held back, for @CONTEXT.
pub fn ctx(kind: &str, item: &str, status: &str, reason: &str) {
    CONTEXT_LEDGER.lock().unwrap().push((kind.into(), item.into(), status.into(), reason.into()));
}

/// @CONTEXT: after the footer, list what this run sent this chat (notes, standing rules, verdicts) and what it held back, each with its reason.
pub fn print_context_ledger() {
    if !CONTEXT_WANTED.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    print("\n=== CONTEXT (what this run sent this chat, and what it held back) ===");
    let ledger = CONTEXT_LEDGER.lock().unwrap().clone();
    for kind in ["goal", "note", "rule", "verdict", "session", "milestone", "message"] {
        for (_, item, status, reason) in ledger.iter().filter(|r| r.0 == kind) {
            print(&format!("  {:<9} {} {}{}", status, kind, item, if reason.is_empty() { String::new() } else { format!(": {}", reason) }));
        }
    }
    let data = load_json(&verdicts_path(), json!({"verdicts": {}}));
    let total = verdict_items(data.get("verdicts").unwrap_or(&json!({}))).len();
    let rest = total as i64 - _VERDICT_SHOWN.lock().unwrap().len() as i64;
    if rest > 0 {
        print(&format!("  held back {} other verdict(s): they cover nothing this run read (@VERDICTS all lists them)", rest));
    }
    if ledger.is_empty() {
        print("  (this run printed no goal, notes or rules: a @PING alone or an early @PART)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    const PY: &str = r#"
import re
d = json.load(sys.stdin)
lines = d["lines"]
def pre(code, s, e):
    start = s
    while start > 0 and (code[start - 1] == "." or h.IDENT_RE.match(code[start - 1])):
        start -= 1
    return code[start:e].lstrip(".")
print(json.dumps({
    "encl": [h.enclosing_definition(lines, i) for i in range(len(lines))],
    "units": [[[[k, list(v)] for k, v in h.read_units(lines, a, b)[0].items()], h.read_units(lines, a, b)[1]] for a, b in d["ranges"]],
    "const": [(lambda m: m.group(1) if m else None)(h.CONST_RE.match(l)) for l in d["consts"]],
    "calls": [[bool(re.search(r"(?<![\w$])" + re.escape(n) + r"\s*\(", l)) for n in d["names"]] for l in d["calls"]],
    "pre": [[pre(c, m.start(), m.end()) for m in h.IDENT_RE.finditer(c)] for c in d["calls"]]}))
"#;

    #[test]
    fn refs_parts_match_python() {
        let d = json!({
            "lines": ["import os", "", "def outer(a):", "    x = 1", "    def inner(b):", "        return b", "", "    return inner(x)", "", "class K:", "    def m(self):", "        # note", "        pass", "", "Y = 2"],
            "ranges": [[0, 15], [3, 6], [11, 13], [14, 15], [0, 2]],
            "consts": ["MAX_LEN = 3", "export const API_URL: string = 'x'", "ABC == 2", "Ab = 1", "let FOO=1", "XY = 1", "ABC: int == 2", "ABC: x=y == 2"],
            "names": ["foo", "a.a", "print"],
            "calls": ["foo(1) + xfoo(2)", "a.a.a(3)", "obj.print (x)", "x1.foo(y)", "$foo(1)", "b.c_d.e$f(1)"]
        });
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let pycode = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\n{}", root, PY);
        let Ok(mut child) = Command::new("python3").arg("-c").arg(&pycode).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else { return };
        child.stdin.take().unwrap().write_all(d.to_string().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let strs = |k: &str| d[k].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect::<Vec<String>>();
        let lines = strs("lines");
        let names = strs("names");
        let got = json!({
            "encl": (0..lines.len()).map(|i| enclosing_definition(&lines, i)).collect::<Vec<_>>(),
            "units": d["ranges"].as_array().unwrap().iter().map(|r| {
                let (u, o) = read_units(&lines, r[0].as_u64().unwrap() as usize, r[1].as_u64().unwrap() as usize);
                json!([u.iter().map(|(k, (s, e))| json!([k, [s, e]])).collect::<Vec<_>>(), o])
            }).collect::<Vec<_>>(),
            "const": strs("consts").iter().map(|l| const_name(l)).collect::<Vec<_>>(),
            "calls": strs("calls").iter().map(|l| names.iter().map(|n| call_hit(l, n)).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "pre": strs("calls").iter().map(|c| IDENT_RE.find_iter(c).map(|m| call_prefix(c, m.start(), m.end())).collect::<Vec<_>>()).collect::<Vec<_>>()
        });
        for k in want.as_object().unwrap().keys() {
            assert_eq!(got[k], want[k], "field {}", k);
        }
    }
}
