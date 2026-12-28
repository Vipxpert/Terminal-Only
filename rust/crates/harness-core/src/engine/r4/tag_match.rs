// /llm_harness/rust/crates/harness-core/src/engine/r4/tag_match.rs
//! harness.py L23122-23270: tag file patterns, a word to its official tag, a session's tags, an entry's tags, the library matcher and the tags proposed for a session.

use super::kb_facts::kb_library;
use super::kb_ops::kb_active;
use super::knowledge::KB_FIELDS;
use super::layered::py_str;
use super::stubs::CURRENT_SESSION;
use super::tags::{tag_norm, tag_registry, TAG_KINDS, _TAG_REGISTRY};
use crate::engine::common::{dumps, fnmatchcase, sha1_hex};
use crate::engine::r1::difflib::get_matching_blocks;
use crate::engine::r1::pyos::{os_path_basename, os_path_join};
use crate::engine::r1::{gv, load_json, truthy, HISTORY_DIR};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// An entry's or skill's official tags by kind.
pub type ItemTags = BTreeMap<String, BTreeSet<String>>;

/// {official tag: its file patterns} from knowledge/tags.list: a name or glob matches a file's name, one with a '/' its path from the project root.
pub fn tag_files() -> Map<String, Value> {
    tag_registry();
    _TAG_REGISTRY.lock().unwrap()[0].2.clone()
}

/// The official stack tags whose file patterns match this project-relative path.
pub fn file_stacks(rel: &str) -> BTreeSet<String> {
    let rel = rel.replace('\\', "/").trim_start_matches('/').to_lowercase();
    let base = rel.rsplit('/').next().unwrap_or("").to_string();
    let kinds = tag_registry().0;
    tag_files()
        .iter()
        .filter(|(t, pats)| kinds.get(*t).and_then(Value::as_str) == Some("stack") && pats.as_array().map_or(false, |ps| ps.iter().any(|p| {
            let p = py_str(p);
            fnmatchcase(if p.contains('/') { &rel } else { &base }, &p)
        })))
        .map(|(t, _)| t.clone())
        .collect()
}

fn seq_ratio(a: &str, b: &str) -> f64 {
    let (ac, bc): (Vec<String>, Vec<String>) = (a.chars().map(String::from).collect(), b.chars().map(String::from).collect());
    let (ar, br): (Vec<&str>, Vec<&str>) = (ac.iter().map(String::as_str).collect(), bc.iter().map(String::as_str).collect());
    let m: usize = get_matching_blocks(&ar, &br).iter().map(|b| b.2).sum();
    let t = ar.len() + br.len();
    if t == 0 { 1.0 } else { 2.0 * m as f64 / t as f64 }
}

/// difflib.get_close_matches(word, possibilities, n, cutoff) for short strings (no autojunk below 200 characters).
fn close_matches(word: &str, possibilities: &[String], n: usize, cutoff: f64) -> Vec<String> {
    let lw = word.chars().count();
    let mut wc: BTreeMap<char, i64> = BTreeMap::new();
    for c in word.chars() {
        *wc.entry(c).or_default() += 1;
    }
    let mut result: Vec<(f64, String)> = Vec::new();
    for x in possibilities {
        let lx = x.chars().count();
        let t = (lx + lw) as f64;
        let rq = if t == 0.0 { 1.0 } else { 2.0 * lx.min(lw) as f64 / t };
        if rq < cutoff {
            continue;
        }
        let mut avail = wc.clone();
        let mut m = 0;
        for c in x.chars() {
            if let Some(k) = avail.get_mut(&c).filter(|k| **k > 0) {
                *k -= 1;
                m += 1;
            }
        }
        let q = if t == 0.0 { 1.0 } else { 2.0 * m as f64 / t };
        if q < cutoff {
            continue;
        }
        let r = seq_ratio(x, word);
        if r >= cutoff {
            result.push((r, x.clone()));
        }
    }
    result.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap().then_with(|| b.1.cmp(&a.1)));
    result.into_iter().take(n).map(|r| r.1).collect()
}

/// One word to its official tag: (official name, kind, how), how being '' for the official name itself, 'other name' or 'plural'; a leading 'stack:', 'area:' or 'workflow:' picks the kind of an ambiguous word. Unknown: (None, None, the nearest official names), which are only suggestions.
pub fn tag_resolve(word: &str, suggest: bool) -> (Option<String>, Option<String>, Value) {
    let (kinds, other) = tag_registry();
    let q = Regex::new(r"(?i)^\s*(stack|area|workflow)\s*:\s*(.+)\n?$").unwrap().captures(word).map(|q| (q[1].to_lowercase(), tag_norm(&q[2])));
    let (want, w) = match q {
        Some((k, w)) => (Some(k), w),
        None => (None, tag_norm(word)),
    };
    let kind_of = |n: &str| kinds.get(n).map(py_str);
    let (mut hit, mut how): (Option<String>, &str) = (None, "");
    if kinds.contains_key(&w) {
        hit = Some(w.clone());
    } else if let Some(o) = other.get(&w) {
        (hit, how) = (Some(py_str(o)), "other name");
    } else if w.chars().count() > 3 && w.ends_with('s') {
        let s = &w[..w.len() - 1];
        if kinds.contains_key(s) {
            (hit, how) = (Some(s.to_string()), "plural");
        } else if let Some(o) = other.get(s) {
            (hit, how) = (Some(py_str(o)), "plural");
        }
    }
    if let Some(h) = hit.as_ref() {
        if want.is_none() || kind_of(h) == want {
            return (Some(h.clone()), kind_of(h), json!(how));
        }
    }
    let mut near: Vec<String> = Vec::new();
    if suggest && !w.is_empty() {
        // Comment (decision): a misspelt tag is never assigned by a guess (docs/plan-library.md decision 3): the nearest names are only offered
        let pool: Vec<String> = kinds.keys().chain(other.keys()).cloned().collect();
        for n in close_matches(&w, &pool, 6, 0.7) {
            let n = other.get(&n).map_or(n.clone(), py_str);
            if !near.contains(&n) && (want.is_none() || kind_of(&n) == want) {
                near.push(n);
            }
        }
    }
    near.truncate(3);
    (None, None, json!(near))
}

fn kind_list(tags: &Value, k: &str) -> Vec<String> {
    tags.get(k).and_then(Value::as_array).map_or(Vec::new(), |a| a.iter().map(py_str).collect())
}

/// 'stack: a, b | area: c | workflow: d' for the kinds that have tags, 'none' when none has.
pub fn tags_text(tags: &Value) -> String {
    let parts: Vec<String> = TAG_KINDS.iter().filter(|k| !kind_list(tags, k).is_empty()).map(|k| format!("{}: {}", k, kind_list(tags, k).join(", "))).collect();
    if parts.is_empty() { "none".into() } else { parts.join(" | ") }
}

/// '| tags: ...' on a session's @SESSION line: each word to its official tag, kept in rec['tags'] by kind (an empty list clears them). -> the lines the footer prints: the tags when they changed, which words were other names, which were unknown.
pub fn session_tags_set(rec: &mut Value, words: &str) -> Vec<String> {
    let mut got: Map<String, Value> = TAG_KINDS.iter().map(|k| (k.to_string(), json!([]))).collect();
    let (mut notes, mut unknown) = (Vec::new(), Vec::new());
    for raw in words.split(',').map(str::trim).filter(|x| !x.is_empty()) {
        let (hit, kind, how) = tag_resolve(raw, true);
        if let (Some(hit), Some(kind)) = (hit, kind) {
            let list = got[&kind].as_array_mut().unwrap();
            if !list.contains(&json!(hit)) {
                list.push(json!(hit));
            }
            if how.as_str().map_or(false, |h| !h.is_empty()) {
                notes.push(format!("{} -> {}", raw, hit));
            }
        } else {
            let near: Vec<String> = how.as_array().map_or(Vec::new(), |a| a.iter().map(py_str).collect());
            unknown.push(format!("{} (nearest: {})", raw, if near.is_empty() { "none".into() } else { near.join(", ") }));
        }
    }
    let got = Value::Object(got);
    let mut out = Vec::new();
    // Comment (decision): the owner wants one official name per tag (2026-12-09): the harness keeps and shows only that name, and says so whenever another name was written
    if rec.get("tags") != Some(&got) || !notes.is_empty() || !unknown.is_empty() {
        out.push(format!("[TAGS] this session's tags: {}", tags_text(&got)));
    }
    if !notes.is_empty() {
        out.push(format!("  [TAGS] {}: other names, understood this time; write the official name", notes.join("; ")));
    }
    if !unknown.is_empty() {
        out.push(format!("  [TAG UNKNOWN] {}: not set; use official names (@KB tags lists them), or propose a new tag to the user in one line", unknown.join("; ")));
    }
    rec["tags"] = got;
    out
}

/// A knowledge entry's official tags by kind (docs/plan-library.md decision 6): its file's '# stack:', '# area:' and '# workflow:' lines, else its technology when that is an official tag, plus the words of its tags field that are official names or other names; nothing is guessed.
pub fn item_tags(e: &Value) -> ItemTags {
    let cls = e.get("cls").filter(|c| truthy(c)).cloned().unwrap_or(json!({}));
    let has = |k: &str| cls.get(k).map_or(false, truthy);
    // Comment (decision): a file that names areas or workflows and no stack holds general practice (hosting, sign-in, starter defaults): a stack word in one entry's tags or the file's technology would hide it from every session on another stack, so neither gates it (review 2026-12-09)
    let general = !has("stack") && (has("area") || has("workflow"));
    let mut words: Vec<String> = TAG_KINDS.iter().flat_map(|k| kind_list(&cls, k)).collect();
    if !has("stack") && !general {
        words.push(e.get("tech").filter(|t| truthy(t)).map_or(String::new(), py_str));
    }
    words.extend(e.get("tags").filter(|t| truthy(t)).map_or(String::new(), py_str).split(',').map(String::from));
    let mut got: ItemTags = TAG_KINDS.iter().map(|k| (k.to_string(), BTreeSet::new())).collect();
    for w in &words {
        if let (Some(hit), Some(kind), _) = tag_resolve(w, false) {
            if !(general && kind == "stack") {
                got.get_mut(&kind).unwrap().insert(hit);
            }
        }
    }
    got
}

/// None when an item is out for a session's tags, else its rank (docs/plan-library.md decision 5): an item that names stacks needs one the session names, or, when the session names no stack, a shared area or workflow; an item without a stack needs a shared area or workflow, unless either side names none; shared areas and workflows count double, shared stacks once.
pub fn library_match(stags: &Value, itags: &ItemTags) -> Option<i64> {
    let ss: BTreeSet<String> = kind_list(stags, "stack").into_iter().collect();
    let sa: BTreeSet<String> = kind_list(stags, "area").into_iter().chain(kind_list(stags, "workflow")).collect();
    let ia: BTreeSet<String> = itags["area"].union(&itags["workflow"]).cloned().collect();
    let shared = ia.intersection(&sa).count() as i64;
    let sst = ss.intersection(&itags["stack"]).count() as i64;
    if !itags["stack"].is_empty() {
        // Comment (decision): a session tagged only 'devops, review' was offered 55 entries, every ag-grid trap among them (2026-12-09): naming no stack is not a wish for every stack's knowledge
        if (if ss.is_empty() { shared } else { sst }) == 0 {
            return None;
        }
    } else if !ia.is_empty() && !sa.is_empty() && shared == 0 {
        return None;
    }
    Some(2 * shared + sst)
}

/// A knowledge entry's content hash for the library ledger: its technology and fields, never its file or inbox state, so an entry folded from the inbox into the library is not announced again.
pub fn kb_item_hash(e: &Value) -> String {
    let mut v = vec![e.get("tech").cloned().unwrap_or(Value::Null)];
    v.extend(KB_FIELDS.iter().map(|k| e.get(*k).cloned().unwrap_or(Value::Null)));
    sha1_hex(dumps(&Value::Array(v), None, false).as_bytes())[..12].to_string()
}

/// Tags proposed for a session without any: stacks from the technologies the project uses (the knowledge library's detection, by each file's official tags), and any kind from the words of the session's aim that are official names or other names. -> {kind: [names]}.
pub fn tag_proposal(rec: &Value) -> Value {
    let mut got: Map<String, Value> = TAG_KINDS.iter().map(|k| (k.to_string(), json!([]))).collect();
    let push = |got: &mut Map<String, Value>, k: &str, t: String| {
        let l = got[k].as_array_mut().unwrap();
        if !l.contains(&json!(t)) {
            l.push(json!(t));
        }
    };
    let entries = kb_library();
    let active = if entries.is_empty() { Vec::new() } else { kb_active(&entries, None) };
    let mut done: BTreeSet<String> = BTreeSet::new();
    for e in &entries {
        let tech = py_str(&e["tech"]);
        if active.iter().any(|a| a.0 == tech) && done.insert(tech) {
            let mut e2 = e.clone();
            e2["tags"] = json!("");
            for t in item_tags(&e2)["stack"].clone() {
                push(&mut got, "stack", t);
            }
        }
    }
    for r in session_changed_files(0) {
        for t in file_stacks(&r) {
            push(&mut got, "stack", t);
        }
    }
    // Comment (constraint): words under three letters are skipped, since aims are English and 'go' or 'c' would propose a language
    let aim = rec.get("aim").filter(|a| truthy(a)).map_or(String::new(), py_str);
    for w in Regex::new(r"[A-Za-z0-9#+.\-]{3,}").unwrap().find_iter(&aim) {
        if let (Some(hit), Some(kind), _) = tag_resolve(w.as_str(), false) {
            push(&mut got, &kind, hit);
        }
    }
    Value::Object(got)
}

pub const TAGS_STALE_AFTER: usize = 5;
pub const LIBRARY_BATCH: usize = 8;

/// Project-relative paths this session changed through the harness in scripts numbered above `since` (the history keeps the last MAX_HISTORY scripts), undone changes left out.
pub fn session_changed_files(since: i64) -> Vec<String> {
    let me = CURRENT_SESSION.lock().unwrap().clone();
    let num = Regex::new(r"^(\d+)_").unwrap();
    let mut out: Vec<String> = Vec::new();
    let dir = gv(&HISTORY_DIR);
    let mut names: Vec<String> = std::fs::read_dir(if dir.is_empty() { "." } else { &dir }).map_or(Vec::new(), |rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".json")).collect());
    names.sort();
    for name in names {
        let hp = os_path_join(&[&dir, &name]);
        let Some(m) = num.captures(&os_path_basename(&hp)).and_then(|m| m[1].parse::<i64>().ok()) else { continue };
        if m <= since {
            continue;
        }
        let e = load_json(&hp, Value::Null);
        if e.get("session").and_then(Value::as_str).map(String::from) != me {
            continue;
        }
        if let Some(files) = e.get("files").and_then(Value::as_object) {
            for (r, f) in files {
                let r = r.replace('\\', "/").trim_start_matches('/').to_string();
                if !f.get("undone").map_or(false, truthy) && !out.contains(&r) {
                    out.push(r);
                }
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::r4::knowledge::kb_entries;
    use std::process::Command;

    #[test]
    fn tag_matching_matches_python() {
        // Comment (constraint): LLM_HARNESS_KNOWLEDGE and the cached tag list are process-wide; suite_ports::library_tags points them at other folders, so every test that reads them holds the shared lock and rereads the list
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        crate::engine::r4::tags::_TAG_REGISTRY.lock().unwrap().clear();
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let kdir = format!("{}/knowledge", root);
        #[allow(unused_unsafe)]
        unsafe {
            std::env::set_var("LLM_HARNESS_KNOWLEDGE", &kdir)
        };
        let words = json!(["python", "Python3", "stack:rust", "area: rust", "tests", "pyhton", "rusty", "", "workflow:review", "c#", "dockerfiles", "zzzz"]);
        let paths = json!(["src/main.rs", "/App/Program.CS", "x/Dockerfile", "a\\b\\setup.py", "readme.md"]);
        let stags = json!([{"stack": ["python"]}, {"area": ["devops"], "workflow": ["review"]}, {}, {"stack": ["rust"], "area": ["testing"]}]);
        let py = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\nW = json.loads({:?}); P = json.loads({:?}); S = json.loads({:?})\nes = h.kb_entries({:?})\nrec = {{'tags': {{'stack': ['python'], 'area': [], 'workflow': []}}}}\nl1 = h.session_tags_set(rec, 'python, py, nonsense-tag, Rust')\nr2 = {{'tags': rec['tags']}}\nl2 = h.session_tags_set(r2, 'python, rust')\nit = [{{k: sorted(v) for k, v in h.item_tags(e).items()}} for e in es]\nprint(json.dumps([[list(h.tag_resolve(w)) for w in W], [sorted(h.file_stacks(p)) for p in P], [h.tags_text(s) for s in S], [l1, rec['tags'], l2], it, [[h.library_match(s, h.item_tags(e)) for e in es] for s in S], [h.kb_item_hash(e) for e in es], h.get_close_matches if False else None]))", root, words.to_string(), paths.to_string(), stags.to_string(), kdir);
        let Ok(out) = Command::new("python3").arg("-c").arg(&py).env("LLM_HARNESS_KNOWLEDGE", &kdir).output() else { return };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        _TAG_REGISTRY.lock().unwrap().clear();
        let w: Vec<Value> = words.as_array().unwrap().iter().map(|w| { let (a, b, c) = tag_resolve(w.as_str().unwrap(), true); json!([a, b, c]) }).collect();
        assert_eq!(json!(w), want[0], "tag_resolve");
        let p: Vec<_> = paths.as_array().unwrap().iter().map(|p| file_stacks(p.as_str().unwrap())).collect();
        assert_eq!(json!(p), want[1], "file_stacks");
        let s = stags.as_array().unwrap();
        assert_eq!(json!(s.iter().map(tags_text).collect::<Vec<_>>()), want[2], "tags_text");
        let mut rec = json!({"tags": {"stack": ["python"], "area": [], "workflow": []}});
        let l1 = session_tags_set(&mut rec, "python, py, nonsense-tag, Rust");
        let mut r2 = json!({"tags": rec["tags"].clone()});
        let l2 = session_tags_set(&mut r2, "python, rust");
        assert_eq!(json!([l1, rec["tags"], l2]), want[3], "session_tags_set");
        let es = kb_entries(Some(&kdir));
        assert_eq!(json!(es.iter().map(item_tags).collect::<Vec<_>>()), want[4], "item_tags");
        let lm: Vec<Vec<Option<i64>>> = s.iter().map(|st| es.iter().map(|e| library_match(st, &item_tags(e))).collect()).collect();
        assert_eq!(json!(lm), want[5], "library_match");
        assert_eq!(json!(es.iter().map(kb_item_hash).collect::<Vec<_>>()), want[6], "kb_item_hash");
    }
}
