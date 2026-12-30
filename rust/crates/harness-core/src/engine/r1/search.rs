// /llm_harness/rust/crates/harness-core/src/engine/r1/search.rs
//! harness.py L4367-4547: '| depth N' and '| skip/only <words>' modifiers, verdict filters, @FIND and @GREP.

use super::consts::*;
use super::io::{load_json, norm_nl, read_bytes, read_text};
use super::payload::truthy;
use super::pyos::os_path_join;
use super::readonly::repo_files;
use super::scope::resolve_scope;
use super::stubs::{literal_base, path_in, print, verdict_changes, CURRENT_SESSION};
use crate::engine::common::fnmatch;
use regex::Regex;
use serde_json::{json, Value};
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;

/// A '| skip <words>' or '| only <words>' filter: (mode, words).
pub type Vf = (String, BTreeSet<String>);
/// The verdict covering a spot: (area, word, stale).
pub type Gov = Option<(String, String, bool)>;

static DEPTH_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\|\s*depth\s+(\d+)\s*$").unwrap());

/// '<anything> | depth N' -> (<anything>, N); (arg, None) without it.
pub fn split_depth(arg: &str) -> (String, Option<usize>) {
    match DEPTH_RE.captures(arg) {
        Some(c) => (arg[..c.get(0).unwrap().start()].to_string(), c[1].parse().ok()),
        None => (arg.to_string(), None),
    }
}

/// " | depth %d" % depth if depth else ""
pub fn depth_label(depth: Option<usize>) -> String {
    depth.filter(|d| *d != 0).map_or(String::new(), |d| format!(" | depth {}", d))
}

static VERDICT_FILTER_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s*\|\s*(skip|only)\s+([^|]+?)\s*$").unwrap());

/// '<anything> | skip <words>' or '| only <words>' -> (<anything>, (mode, {words})); (arg, None) without it. Words are verdict words separated by commas, 'all' (any verdict) or 'none' (no verdict).
pub fn split_verdict_filter(arg: &str) -> (String, Option<Vf>) {
    let Some(c) = VERDICT_FILTER_RE.captures(arg) else { return (arg.to_string(), None) };
    let words = c[2].split(',').filter(|w| !w.trim().is_empty()).map(|w| w.trim().to_lowercase()).collect();
    (arg[..c.get(0).unwrap().start()].to_string(), Some((c[1].to_lowercase(), words)))
}

/// A last '| depth N' and '| skip/only <words>' in either order: (<anything>, depth, verdict filter).
pub fn split_search_modifiers(arg: &str) -> (String, Option<usize>, Option<Vf>) {
    let (arg, mut vf) = split_verdict_filter(arg);
    let (mut arg, depth) = split_depth(&arg);
    if vf.is_none() {
        (arg, vf) = split_verdict_filter(&arg);
    }
    (arg, depth, vf)
}

pub fn vf_label(vf: Option<&Vf>) -> String {
    vf.map_or(String::new(), |(mode, words)| format!(" | {} {}", mode, words.iter().cloned().collect::<Vec<_>>().join(",")))
}

pub fn verdicts_path() -> String {
    os_path_join(&[&gv(&WORKSPACE_NOTES_DIR), "verdicts.json"])
}

/// (key, path, record) for every verdict; each chat keeps its own verdict on a path (older files keyed by path alone still read).
pub fn verdict_items(verdicts: &Value) -> Vec<(String, String, Value)> {
    verdicts.as_object().map_or(Vec::new(), |m| m.iter().map(|(k, v)| {
        let p = v.get("path").filter(|p| truthy(p)).and_then(Value::as_str).map(String::from).unwrap_or_else(|| k.split('\t').next().unwrap_or("").to_string());
        (k.clone(), p, v.clone())
    }).collect())
}

/// What verdict_governor() returns: govern(path, line index or None) -> (area, word, stale) of the most specific verdict covering that spot, or None.
pub struct Governor {
    counted: Vec<(String, String, Option<(usize, usize)>, String, bool)>,
}

impl Governor {
    pub fn govern(&self, rel: &str, line: Option<usize>) -> Gov {
        let (mut best, mut rank): (Gov, Option<(i32, i64)>) = (None, None);
        for (p, f, rng, word, stale) in &self.counted {
            let key = if let Some((lo, hi)) = rng {
                if f != rel || line.map_or(true, |l| !(*lo <= l && l < *hi)) {
                    continue;
                }
                (2, *lo as i64 - *hi as i64)
            } else if f == rel {
                (1, 0)
            } else if f.is_empty() || rel.starts_with(&format!("{}/", f)) {
                (0, f.chars().count() as i64)
            } else {
                continue;
            };
            if rank.map_or(true, |r| key > r) {
                best = Some((p.clone(), word.clone(), *stale));
                rank = Some(key);
            }
        }
        best
    }
}

/// A function (path, line index or None) -> (area, word, stale) of the most specific verdict covering that spot (file#scope, then file, then the deepest folder), or None. It goes by the running campaigns' verdicts and this session's own (this session's wins on the same path), never an attached folder's.
pub fn verdict_governor() -> Governor {
    let data = load_json(&verdicts_path(), json!({"verdicts": {}}));
    let camps: HashSet<String> = data.get("campaigns").and_then(Value::as_object).map_or(HashSet::new(), |m| m.keys().cloned().collect());
    let cs = CURRENT_SESSION.lock().unwrap().clone().filter(|c| !c.is_empty());
    let mine = |v: &Value| cs.is_some() && v.get("session").and_then(Value::as_str) == cs.as_deref();
    let time = |v: &Value| v.get("time").and_then(Value::as_f64).unwrap_or(0.0);
    let mut items = verdict_items(data.get("verdicts").unwrap_or(&Value::Null));
    items.sort_by(|a, b| mine(&a.2).cmp(&mine(&b.2)).then(time(&a.2).partial_cmp(&time(&b.2)).unwrap_or(Ordering::Equal)));
    // Comment: an insertion-ordered dict, as Python's picked = {}
    let mut picked: Vec<(String, Value)> = Vec::new();
    for (_, p, v) in items {
        let in_camp = v.get("campaign").and_then(Value::as_str).map_or(false, |c| camps.contains(c));
        if !p.contains("::") && (mine(&v) || in_camp) {
            let key = p.trim_matches('/').to_string();
            match picked.iter_mut().find(|(k, _)| *k == key) {
                Some(slot) => slot.1 = v,
                None => picked.push((key, v)),
            }
        }
    }
    let mut counted = Vec::new();
    for (p, v) in picked {
        let (f, sc) = p.split_once('#').unwrap_or((p.as_str(), ""));
        let mut rng = None;
        if !sc.is_empty() {
            if let Ok(t) = read_text(f) {
                let lines: Vec<String> = t.split('\n').map(String::from).collect();
                let (lo, hi, note) = resolve_scope(f, &lines, Some(sc));
                if note.map_or(true, |n| n.is_empty()) {
                    rng = Some((lo, hi));
                }
            }
            if rng.is_none() {
                continue;
            }
        }
        let (new, changed, gone) = verdict_changes(&v, &p);
        let word = v.get("verdict").map(|w| w.as_str().map_or_else(|| w.to_string(), String::from)).unwrap_or_else(|| panic!("KeyError: 'verdict'"));
        counted.push((p.clone(), if f == "." { String::new() } else { f.to_string() }, rng, word, !(new.is_empty() && changed.is_empty() && gone.is_empty())));
    }
    Governor { counted }
}

/// Whether a spot whose covering verdict is g stays in the output of '| skip <words>' or '| only <words>'.
pub fn verdict_passes(vf: &Vf, g: &Gov) -> bool {
    // Comment (decision): a STALE verdict never hides anything: the code changed after the conclusion, so the area needs a fresh look whatever the filter says
    if let Some((_, _, true)) = g {
        return true;
    }
    let (mode, words) = vf;
    let named = match g {
        None => words.contains("none"),
        Some((_, w, _)) => words.contains("all") || words.contains(&w.to_lowercase()),
    };
    named != (mode == "skip")
}

/// Splits items by '| skip' / '| only': ([(item, verdict mark)], {(area, word): hidden count}); where(item) gives (path, line index or None).
pub fn apply_verdict_filter<T>(vf: &Vf, items: Vec<T>, where_: impl Fn(&T) -> (String, Option<usize>)) -> (Vec<(T, String)>, HashMap<(String, String), usize>) {
    let govern = verdict_governor();
    let (mut kept, mut hidden) = (Vec::new(), HashMap::new());
    for it in items {
        let (rel, line) = where_(&it);
        let g = govern.govern(&rel, line);
        if verdict_passes(vf, &g) {
            let mark = g.as_ref().map_or(String::new(), |(_, w, s)| format!("  <<verdict: {}{}>>", w, if *s { ", STALE" } else { "" }));
            kept.push((it, mark));
        } else {
            let k = g.map_or((String::new(), String::new()), |(a, w, _)| (a, w));
            *hidden.entry(k).or_insert(0) += 1;
        }
    }
    (kept, hidden)
}

/// What '| skip' or '| only' left out, counted by area.
pub fn print_verdict_hidden(vf: &Vf, hidden: &HashMap<(String, String), usize>, unit: &str) {
    // Comment (decision): a filter never drops hits silently: on a scattered bug a wrong 'fixed' verdict would otherwise hide the very case still left
    if hidden.is_empty() {
        return;
    }
    let mut rows: Vec<(&(String, String), &usize)> = hidden.iter().collect();
    rows.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    let shown = rows.iter().take(8).map(|((a, w), n)| if a.is_empty() { format!("no verdict: {}", n) } else { format!("/{} ({}): {}", a, w, n) }).collect::<Vec<_>>().join(", ");
    let more = if rows.len() > 8 { format!(" and {} more area(s)", rows.len() - 8) } else { String::new() };
    print(&format!("  (+{} {} hidden by '|{}': {}{}; a STALE verdict never hides anything; drop the filter to see them)", hidden.values().sum::<usize>(), unit, &vf_label(Some(vf))[2..], shown, more));
}

/// True when rel sits at most depth folder levels below base ('' = the workspace root; 1 = directly inside).
pub fn within_depth(rel: &str, base: &str, depth: Option<usize>) -> bool {
    let Some(depth) = depth else { return true };
    if !base.is_empty() && !rel.starts_with(&format!("{}/", base)) {
        return false;
    }
    let rest = if base.is_empty() { rel } else { &rel[base.len() + 1..] };
    rest.matches('/').count() + 1 <= depth
}

fn file_name(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

fn has_wild(s: &str) -> bool {
    s.chars().any(|c| matches!(c, '*' | '?' | '['))
}

/// Workspace files a glob names: with a '/' it starts at the root and * stays in one folder (** crosses folders); without one it matches file names at any depth.
pub fn glob_files(pattern: &str) -> Vec<String> {
    let p = pattern.trim().replace('\\', "/");
    let p = p.trim_start_matches('/');
    if p.contains('/') {
        return repo_files(".").into_iter().filter(|f| path_in(f, p)).collect();
    }
    repo_files(".").into_iter().filter(|f| fnmatch(file_name(f), p)).collect()
}

/// Predicate for a path pattern: a glob (with a '/' it starts at the root and * stays in one folder; without one it matches file names at any depth), else a case-insensitive substring.
pub fn path_filter(pattern: &str) -> Box<dyn Fn(&str) -> bool> {
    let t = pattern.trim();
    if t.to_lowercase().starts_with("re:") {
        return match Regex::new(&t[3..]) {
            Ok(rx) => Box::new(move |rel: &str| rx.is_match(rel)),
            Err(e) => {
                print(&format!("  [WARNING] invalid path regex: {}", e));
                Box::new(|_: &str| false)
            }
        };
    }
    // Comment (decision): '| in *.py,*.sh' matched nothing and said nothing, so a symbol that exists looked missing (Gemini, 2026-12-12); a comma list is any of its patterns
    if pattern.contains(',') {
        let preds: Vec<Box<dyn Fn(&str) -> bool>> = pattern.split(',').filter(|part| !part.trim().is_empty()).map(path_filter).collect();
        return Box::new(move |rel: &str| preds.iter().any(|f| f(rel)));
    }
    let p = t.replace('\\', "/").trim_start_matches('/').to_lowercase();
    if has_wild(&p) {
        if p.contains('/') {
            return Box::new(move |rel: &str| path_in(&rel.to_lowercase(), &p));
        }
        return Box::new(move |rel: &str| fnmatch(&file_name(rel).to_lowercase(), &p));
    }
    Box::new(move |rel: &str| rel.to_lowercase().contains(p.as_str()))
}

/// Files whose path or name matches a glob or substring.
pub fn run_find(pattern: &str) {
    let (pattern, depth, vf) = split_search_modifiers(pattern);
    print(&format!("\n=== FIND: {}{}{} ===", pattern.trim(), depth_label(depth), vf_label(vf.as_ref())));
    if pattern.trim().is_empty() {
        print("  [WARNING] @FIND needs a name, path fragment or glob, e.g. '@FIND lease' or '@FIND *.vue'");
        return;
    }
    let keep = path_filter(&pattern);
    let base = if pattern.trim().to_lowercase().starts_with("re:") { String::new() } else if has_wild(&pattern) { literal_base(&pattern) } else { String::new() };
    let rows: Vec<String> = repo_files(".").into_iter().filter(|rel| keep(rel) && within_depth(rel, &base, depth)).collect();
    let (kept, hidden) = match &vf {
        Some(v) => apply_verdict_filter(v, rows, |rel: &String| (rel.clone(), None)),
        None => (rows.into_iter().map(|r| (r, String::new())).collect(), HashMap::new()),
    };
    for (rel, mark) in kept.iter().take(LIST_CAP) {
        print(&format!("  /{}{}", rel, mark));
    }
    if kept.len() > LIST_CAP {
        print(&format!("  ... +{} more (narrow the pattern)", kept.len() - LIST_CAP));
    }
    print(&format!("  ({} file(s))", kept.len()));
    if let Some(v) = &vf {
        print_verdict_hidden(v, &hidden, "file(s)");
    }
}

pub const GREP_WIDTH: usize = 160;

/// The part of a matching line to print: the whole line when it fits, otherwise GREP_WIDTH characters starting a little before the first match, with ... where the line was cut.
pub fn grep_window(line: &str, rx: &Regex) -> String {
    let n = line.chars().count();
    if n <= GREP_WIDTH {
        return line.to_string();
    }
    let at = rx.find(line).map_or(0, |m| line[..m.start()].chars().count());
    let start = at.saturating_sub(40);
    let end = start + GREP_WIDTH;
    format!("{}{}{}", if start > 0 { "..." } else { "" }, line.chars().skip(start).take(GREP_WIDTH).collect::<String>(), if end < n { "..." } else { "" })
}

static SLASHED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^/(.+)/(i?)$").unwrap());
static LOOKS_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\^|\$$|\.\*|\||\\[sdwbS]").unwrap());

/// Lines containing a text (case-insensitive) or matching a /regex/, optionally limited to paths after '| in'.
pub fn run_grep(arg: &str) {
    let (arg, why) = crate::engine::r3::duty::split_why(arg);
    let (arg, depth, vf) = split_search_modifiers(&arg);
    // Comment (decision): '@GREP text | /file', written like @PROBE, searched the whole project for the text 'text | /file'; a last part that is a file of this project is where to search
    let named = || arg.rsplit_once(" | ").filter(|(_, f)| { let f = f.trim().trim_start_matches('/'); !f.is_empty() && std::path::Path::new(f).is_file() });
    let (text, flt) = arg.rsplit_once(" | in ").or_else(named).unwrap_or((arg.as_str(), ""));
    let text = text.trim();
    print(&format!("\n=== GREP: {}{}{}{} ===", text, if flt.trim().is_empty() { String::new() } else { format!(" | in {}", flt.trim()) }, depth_label(depth), vf_label(vf.as_ref())));
    if text.is_empty() {
        print("  [WARNING] @GREP needs a text or /regex/");
        return;
    }
    // Comment (decision): only a search limited to named files or folders is held; a search of the whole project or of a glob reads no one area
    let fl = flt.trim();
    if !fl.is_empty() && !fl.contains('*') && !fl.to_lowercase().starts_with("re:") {
        for one in fl.split(',').map(str::trim).filter(|o| !o.is_empty()) {
            if let Some((held, note)) = crate::engine::r3::duty::read_hold(one, &why) {
                print(&note);
                if held {
                    return;
                }
            }
        }
    }
    let mr = SLASHED.captures(text);
    let built = match &mr {
        Some(c) => Regex::new(&format!("{}{}", if &c[2] == "i" { "(?i)" } else { "" }, &c[1])),
        None => Regex::new(&format!("(?i){}", regex::escape(text))),
    };
    let mut rx = match built {
        Ok(r) => r,
        Err(e) => {
            print(&format!("  [WARNING] invalid regex: {}", e));
            return;
        }
    };
    let in_flt: Box<dyn Fn(&str) -> bool> = if flt.trim().is_empty() { Box::new(|_: &str| true) } else { path_filter(flt) };
    let base = if flt.trim().to_lowercase().starts_with("re:") { String::new() } else if has_wild(flt) { literal_base(flt) } else { String::new() };
    let keep = |rel: &str| in_flt(rel) && within_depth(rel, &base, depth);
    let scan = |rx: &Regex| -> Vec<(String, usize, String)> {
        let mut hits = Vec::new();
        for rel in repo_files(".") {
            if !keep(&rel) {
                continue;
            }
            // Comment (constraint): harness.py itself passed 1 MB, and a 1 MB cap made @GREP report 0 matches in it with no word that it was skipped
            if std::fs::metadata(&rel).map_or(true, |m| m.len() > 8000000) {
                continue;
            }
            let Ok(raw) = read_bytes(&rel) else { continue };
            if raw[..raw.len().min(4096)].contains(&0) {
                continue;
            }
            for (i, l) in norm_nl(&String::from_utf8_lossy(&raw)).split('\n').enumerate() {
                if rx.is_match(l) {
                    hits.push((rel.clone(), i, grep_window(l.trim(), rx)));
                }
            }
        }
        hits
    };
    let mut hits = scan(&rx);
    // Comment (decision): chats wrote ^def or a|b without the /.../ that marks a regex and got 0 matches, then probed again; a text that finds nothing as written but looks like a regex is tried as one, and the output says so
    if hits.is_empty() && mr.is_none() && LOOKS_RE.is_match(text) {
        if let Ok(r) = Regex::new(&format!("(?i){}", text)) {
            rx = r;
            hits = scan(&rx);
            print("  (no line holds that text as written, so it was read as a regular expression; write /<regex>/ to say so)");
        }
    }
    let (kept, hidden) = match &vf {
        Some(v) => apply_verdict_filter(v, hits, |h: &(String, usize, String)| (h.0.clone(), Some(h.1))),
        None => (hits.into_iter().map(|h| (h, String::new())).collect(), HashMap::new()),
    };
    for ((rel, i, s), mark) in kept.iter().take(GREP_CAP) {
        print(&format!("  /{}:{}: {}{}", rel, i + 1, s, mark));
    }
    if kept.len() > GREP_CAP {
        print(&format!("  ... +{} more (narrow the text or add '| in <path>')", kept.len() - GREP_CAP));
    }
    let files: HashSet<&String> = kept.iter().map(|(h, _)| &h.0).collect();
    print(&format!("  ({} match(es) in {} file(s))", kept.len(), files.len()));
    if let Some(v) = &vf {
        print_verdict_hidden(v, &hidden, "match(es)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    const PY: &str = r#"
d = json.load(sys.stdin)
vfj = lambda vf: [vf[0], sorted(vf[1])] if vf else None
out = {"mods": [], "win": [], "depth": [], "passes": []}
for a in d["mods"]:
    x, dp, vf = h.split_search_modifiers(a)
    out["mods"].append([x, dp, vfj(vf), h.vf_label(vf)])
for l, t in d["win"]:
    out["win"].append(h.grep_window(l, re.compile(re.escape(t), re.I)))
for r, b, dp in d["depth"]:
    out["depth"].append(h.within_depth(r, b, dp))
for mode, words, g in d["passes"]:
    out["passes"].append(h.verdict_passes((mode, set(words)), tuple(g) if g else None))
print(json.dumps(out))
"#;

    #[test]
    fn modifiers_match_python() {
        let long1 = format!("{}needle{}", "a".repeat(200), "b".repeat(100));
        let long2 = format!("needle{}", "c".repeat(300));
        let d = json!({
            "mods": ["foo | depth 2", "foo | skip done, ported", "foo | depth 3 | only partial", "foo | ONLY none | depth 1", "plain", "a | skip  x ,y  ", "x|depth 0", "q | only a | skip b"],
            "win": [["short", "s"], [long1, "needle"], [long2, "needle"], ["x".repeat(170), "zz"]],
            "depth": [["src/a/b.rs", "src", 1], ["src/a.rs", "src", 1], ["srcx/a.rs", "src", 5], ["a/b", "", 2], ["a/b", "", null], ["a/b/c", "", 2], ["a/b", "", 0]],
            "passes": [["skip", ["done"], null], ["skip", ["none"], null], ["only", ["all"], ["p", "done", false]], ["skip", ["done"], ["p", "Done", false]], ["skip", ["done"], ["p", "done", true]], ["only", ["x"], ["p", "y", false]]]
        });
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let code = format!("import sys, json, re; sys.path.insert(0, {:?} + '/archive'); import harness as h\n{}", root, PY);
        let Ok(mut child) = Command::new("python3").arg("-c").arg(&code).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else { return };
        child.stdin.take().unwrap().write_all(d.to_string().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let mods: Vec<Value> = d["mods"].as_array().unwrap().iter().map(|a| {
            let (x, dp, vf) = split_search_modifiers(a.as_str().unwrap());
            json!([x, dp, vf.as_ref().map(|(m, w)| json!([m, w.iter().collect::<Vec<_>>()])), vf_label(vf.as_ref())])
        }).collect();
        let win: Vec<Value> = d["win"].as_array().unwrap().iter().map(|p| {
            let rx = Regex::new(&format!("(?i){}", regex::escape(p[1].as_str().unwrap()))).unwrap();
            json!(grep_window(p[0].as_str().unwrap(), &rx))
        }).collect();
        let depth: Vec<Value> = d["depth"].as_array().unwrap().iter().map(|p| json!(within_depth(p[0].as_str().unwrap(), p[1].as_str().unwrap(), p[2].as_u64().map(|x| x as usize)))).collect();
        let passes: Vec<Value> = d["passes"].as_array().unwrap().iter().map(|p| {
            let vf: Vf = (p[0].as_str().unwrap().to_string(), p[1].as_array().unwrap().iter().map(|w| w.as_str().unwrap().to_string()).collect());
            let g: Gov = p[2].as_array().map(|g| (g[0].as_str().unwrap().to_string(), g[1].as_str().unwrap().to_string(), g[2].as_bool().unwrap()));
            json!(verdict_passes(&vf, &g))
        }).collect();
        assert_eq!(json!({"mods": mods, "win": win, "depth": depth, "passes": passes}), want);
    }
}
