// /llm_harness/rust/crates/harness-core/src/engine/r4/ctx_import.rs
//! harness.py L21111-21290: reading a skill folder's layers.json, writing its SKILL.md, the --context-import command, and the advisory rules a chat or the user expanded or discarded.

use super::context::{cli_workspace_dir, context_export, layer_skill_core, LAYERED_SKILL_FILE};
use super::layered::{layer_skill_check, py_str};
use super::signals::CONTEXT_FORMAT;
use super::stubs::*;
use crate::engine::common::{dumps, normcase};
use crate::engine::r1::{load_json, truthy};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

fn join(a: &str, b: &str) -> String {
    Path::new(a).join(b).to_string_lossy().to_string()
}

fn py_text(s: &str) -> String {
    if cfg!(windows) { s.replace('\n', "\r\n") } else { s.to_string() }
}

/// open(path, encoding="utf-8-sig") and json.load: Err holds the reason.
fn read_json_sig(p: &str) -> Result<Value, String> {
    let raw = std::fs::read(p).map_err(|e| e.to_string())?;
    let raw = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw);
    let text = std::str::from_utf8(raw).map_err(|e| e.to_string())?;
    // Comment (workaround): serde_json's error text differs from Python's json module ("Expecting value: line 1 column 1 (char 0)"), so the reason a file cannot be read is worded differently
    serde_json::from_str(text).map_err(|e| e.to_string())
}

/// A skill folder's layers.json -> (the layered skill, []), (None, []) when it has none, or (None, [why it cannot be read]).
pub fn layer_skill_read(folder: &str) -> (Option<Value>, Vec<String>) {
    let p = join(folder, LAYERED_SKILL_FILE);
    if !Path::new(&p).is_file() {
        return (None, Vec::new());
    }
    match read_json_sig(&p) {
        Err(e) => (None, vec![format!("{} cannot be read: {}", LAYERED_SKILL_FILE, e)]),
        Ok(d) if !d.is_object() => (None, vec![format!("{} is not one layered skill", LAYERED_SKILL_FILE)]),
        Ok(d) => (Some(d), Vec::new()),
    }
}

/// One exit in words, for a person or a host that reads only SKILL.md.
pub fn layer_exit_words(e: &Value) -> String {
    let (k, v) = e["when"].as_object().and_then(|m| m.iter().next()).map(|(k, v)| (k.clone(), v.clone())).unwrap();
    let names = |sep: &str| v.as_array().map_or(String::new(), |a| a.iter().map(py_str).collect::<Vec<_>>().join(sep));
    let cond = match k.as_str() {
        _ if super::when::when_compound(&e["when"]) => format!("when {}", super::when::when_text(&e["when"])),
        "words" => format!("when \"{}\"", py_str(&v)),
        "any" => format!("when {} holds", names(" or ")),
        _ => format!("when none of {} holds", names(", ")),
    };
    let go = match e["go"].as_str() {
        Some("next") => "go to the next layer".to_string(),
        Some("back") => "go back to the layer before".to_string(),
        Some("first") => "start again from the first layer".to_string(),
        Some("discard") => "drop this rule for the session".to_string(),
        _ => format!("go to the layer {}", py_str(&e["go"])),
    };
    format!("{}: {}", cond, go)
}

/// The SKILL.md written beside a layered skill's layers.json: the name and description every host lists, and the layers written out for a host that reads only this file.
pub fn layer_skill_md(s: &Value) -> String {
    // Comment (decision): owner 2026-12-09: SKILL.md stays the format every host reads, so a layered skill keeps one beside its layers.json; Terminal-Only reads the layers.json and moves the rules itself
    let raw = s.get("description").filter(|d| truthy(d)).map_or(String::new(), py_str);
    let desc = raw.split_whitespace().collect::<Vec<_>>().join(" ").replace('\\', "/").replace('"', "'");
    let id = py_str(&s["id"]);
    let mut out: Vec<String> = vec!["---".into(), format!("name: {}", id), format!("description: \"{}\"", desc), "---".into(), String::new(), format!("# {}", id), String::new(), format!("A layered skill: {} beside this file holds its rules, and Terminal-Only shows each rule one layer at a time, moving it when an exit's condition holds. Written out for hosts that read only this file:", LAYERED_SKILL_FILE), String::new()];
    for r in s["rules"].as_array().cloned().unwrap_or_default() {
        out.extend([format!("## {}", py_str(&r["id"])), String::new()]);
        for ly in r["layers"].as_array().cloned().unwrap_or_default() {
            out.push(format!("### {}{}", py_str(&ly["id"]), if ly.get("retain").map_or(false, truthy) { " (stays visible below the layers it leads to)" } else { "" }));
            if ly.get("text").map_or(false, truthy) {
                out.extend([String::new(), py_str(&ly["text"])]);
            }
            out.extend(ly.get("exits").and_then(Value::as_array).cloned().unwrap_or_default().iter().map(|e| format!("- {}", layer_exit_words(e))));
            out.push(String::new());
        }
        out.extend(r.get("exits").and_then(Value::as_array).cloned().unwrap_or_default().iter().map(|e| format!("- from any layer, {}", layer_exit_words(e))));
        out.push(String::new());
    }
    format!("{}\n", out.join("\n").trim_end())
}

enum ImportWrite {
    Kb(String, String),
    Skill(String, Value),
}

/// --context-import: a terminal-only-context/2 document, one layered skill or a list of them; everything is checked first and nothing is written unless all of it holds. Terminal-Only's own core must equal workflow_commands.txt's, since its rules are edited there; a knowledge package's new entries go to the knowledge inbox, where the harness repository's chat files them (an id the library has with other content is refused: a changed entry takes a new id with replaces); any other layered skill becomes a project skill folder (layers.json and a SKILL.md for other hosts) that no chat uses until the owner approves it at their own terminal. -> ([what happens], [problems]).
pub fn context_import(doc: &Value, check_only: bool) -> (Vec<String>, Vec<String>) {
    let (skills, mut probs): (Vec<Value>, Vec<String>) = if let Some(sk) = doc.get("skills").and_then(Value::as_array).filter(|_| doc.is_object()) {
        let fmt = doc.get("format").cloned().unwrap_or(Value::Null);
        (sk.clone(), if fmt.is_null() || fmt == json!(CONTEXT_FORMAT) { Vec::new() } else { vec![format!("the file is in the format {}; this harness reads {}", py_str(&fmt), CONTEXT_FORMAT)] })
    } else if doc.is_object() && doc.get("rules").is_some() {
        (vec![doc.clone()], Vec::new())
    } else if let Some(list) = doc.as_array() {
        (list.clone(), Vec::new())
    } else {
        return (Vec::new(), vec!["not a layered context: expected a document with 'skills', one layered skill (with 'rules') or a list of them".into()]);
    };
    let mut cur = Map::new();
    for x in context_export(None)["skills"].as_array().cloned().unwrap_or_default() {
        cur.insert(x["id"].as_str().unwrap_or("").to_lowercase(), x);
    }
    let mut known = cur.clone();
    for s in &skills {
        if let Some(id) = s.get("id").and_then(Value::as_str).filter(|i| !i.trim().is_empty() && s.is_object()) {
            known.insert(id.to_lowercase(), s.clone());
        }
    }
    let known = Value::Object(known);
    let (mut seen, mut import_warnings): (BTreeSet<String>, Vec<String>) = (BTreeSet::new(), Vec::new());
    for s in &skills {
        let p = layer_skill_check(s, Some(&known), Some(&mut import_warnings));
        let ok = p.is_empty();
        probs.extend(p);
        if ok {
            let low = s["id"].as_str().unwrap_or("").to_lowercase();
            if seen.contains(&low) {
                probs.push(format!("{}: the file has two layered skills of this id", py_str(&s["id"])));
            }
            seen.insert(low);
        }
    }
    if !probs.is_empty() {
        return (Vec::new(), probs);
    }
    let found: BTreeMap<String, Value> = skills_all().0.into_iter().map(|r| (py_str(&r["name"]).to_lowercase(), r)).collect();
    let lib: BTreeMap<String, Value> = kb_entries(None).into_iter().map(|e| (py_str(&e["id"]), e)).collect();
    let kinds = tag_registry().0;
    let norm = |d: &Value| -> Vec<(&'static str, String)> {
        KB_FIELDS.iter().filter_map(|k| {
            let s = d.get(*k).filter(|v| truthy(v)).map_or(String::new(), py_str);
            if s.trim().is_empty() { None } else { Some((*k, py_str(&d[*k]).split_whitespace().collect::<Vec<_>>().join(" "))) }
        }).collect()
    };
    let skill_id = Regex::new(r"^[a-z0-9]+(-[a-z0-9]+)*\n?$").unwrap();
    let (mut acts, mut writes): (Vec<String>, Vec<ImportWrite>) = (import_warnings.clone(), Vec::new());
    for s in &skills {
        let sid = py_str(&s["id"]);
        let kind = s.get("kind").filter(|k| truthy(k)).map_or("skill".to_string(), py_str);
        let bad: Vec<String> = s.get("tags").and_then(Value::as_array).cloned().unwrap_or_default().iter().filter(|t| !t.as_str().map_or(false, |t| kinds.contains_key(t))).map(py_str).collect();
        if !bad.is_empty() {
            probs.push(format!("{}: {} {} not on the official tag list (@KB tags lists it)", sid, bad.join(", "), if bad.len() == 1 { "is" } else { "are" }));
            continue;
        }
        if kind == "core" {
            let by_id = |rules: &Value| -> BTreeMap<String, Value> { rules.as_array().cloned().unwrap_or_default().into_iter().map(|r| (py_str(&r["id"]), r)).collect() };
            let mine = by_id(cur.get("core").map_or(&Value::Null, |c| c.get("rules").unwrap_or(&Value::Null)));
            let theirs = by_id(&s["rules"]);
            let ids: BTreeSet<&String> = mine.keys().chain(theirs.keys()).collect();
            let diff: Vec<&String> = ids.into_iter().filter(|i| mine.get(*i) != theirs.get(*i)).collect();
            if !diff.is_empty() {
                probs.push(format!("core: Terminal-Only's own rules are edited in workflow_commands.txt, never imported; these differ from it: {}", diff.iter().take(10).map(|s| s.as_str()).collect::<Vec<_>>().join(", ")));
            } else {
                acts.push(format!("unchanged: core ({} rules)", mine.len()));
            }
        } else if kind == "knowledge" {
            let tech = sid.strip_prefix("knowledge-").unwrap_or(&sid).to_string();
            for r in s["rules"].as_array().cloned().unwrap_or_default() {
                let rid = py_str(&r["id"]);
                let data = norm(r.get("data").filter(|d| d.is_object()).unwrap_or(&json!({})));
                if let Some(have) = lib.get(&rid) {
                    if norm(have) == data {
                        acts.push(format!("unchanged: knowledge {}", rid));
                    } else {
                        probs.push(format!("knowledge {}: the library has this id with other content; a changed entry takes a new id with 'replaces: {}'", rid, rid));
                    }
                    continue;
                }
                let text = format!("## {}\n{}\n", rid, data.iter().map(|(k, v)| format!("{}: {}", k, v)).collect::<Vec<_>>().join("\n"));
                let p = kb_format_problems(&text, None, true);
                if !p.is_empty() {
                    probs.extend(p.iter().map(|x| format!("knowledge {}: {}", rid, x)));
                    continue;
                }
                writes.push(ImportWrite::Kb(tech.clone(), text));
                acts.push(format!("{} knowledge {}: to the knowledge inbox ({}.txt), searchable with @KB; the harness repository's chat files it", if check_only { "would add" } else { "added" }, rid, tech));
            }
        } else if kind != "skill" {
            probs.push(format!("{}: kind {} is none of core, knowledge or skill", sid, kind));
        } else if !skill_id.is_match(&sid) || sid.chars().count() > 64 {
            probs.push(format!("{}: a skill's id is its folder's name: lower-case words joined by hyphens, 64 characters at most", sid));
        } else {
            let mut with_kind = s.clone();
            with_kind["kind"] = json!("skill");
            let pkg = layer_skill_core(&with_kind);
            let (old, have) = (cur.get(&sid.to_lowercase()).filter(|o| truthy(o)), found.get(&sid.to_lowercase()).filter(|h| truthy(h)));
            if old.map_or(false, |o| layer_skill_core(o) == pkg) {
                acts.push(format!("unchanged: skill {}", sid));
                continue;
            }
            let in_project = have.map_or(false, |h| h["layer"] == json!("project"));
            if in_project && !old.unwrap_or_else(|| panic!("AttributeError: 'NoneType' object has no attribute 'get'")).get("layered").map_or(false, truthy) {
                probs.push(format!("skill {}: this project already has a SKILL.md skill of that name ({}); rename the layered one or remove that skill first", sid, py_str(&have.unwrap()["dir"])));
                continue;
            }
            let folder = if in_project { py_str(&have.unwrap()["dir"]) } else { join(&join(".agents", "skills"), &sid) };
            let hides = match have {
                Some(h) if !in_project => format!(" (it hides the {} skill of that name here)", py_str(&h["layer"])),
                _ => String::new(),
            };
            acts.push(format!("{} skill {}: {}, with {} and a SKILL.md; no chat uses it until you approve it at your own terminal: --skills approve {}{}", if check_only { "would write" } else { "wrote" }, sid, folder, LAYERED_SKILL_FILE, sid, hides));
            writes.push(ImportWrite::Skill(folder, pkg));
        }
    }
    if !probs.is_empty() || check_only {
        return (acts, probs);
    }
    let name_re = Regex::new(r"[^a-z0-9_.+-]+").unwrap();
    for w in writes {
        match w {
            ImportWrite::Kb(tech, text) => {
                let n = name_re.replace_all(&tech.to_lowercase(), "-").trim_matches(|c| c == '-' || c == '.').to_string();
                let name = if n.is_empty() { "unknown".to_string() } else { n };
                let _ = crate::storage::make_dirs(kb_inbox_dir());
                let path = join(&kb_inbox_dir(), &format!("{}.txt", name));
                use std::io::Write as _;
                let mut f = std::fs::OpenOptions::new().append(true).create(true).open(&path).unwrap_or_else(|e| panic!("OSError: {}", e));
                let empty = f.metadata().map_or(true, |m| m.len() == 0);
                let body = format!("{}\n{}", if empty { format!("# tech: {}\n", tech) } else { String::new() }, text);
                f.write_all(py_text(&body).as_bytes()).unwrap_or_else(|e| panic!("OSError: {}", e));
            }
            ImportWrite::Skill(folder, pkg) => {
                crate::storage::make_dirs(&folder).unwrap_or_else(|e| panic!("OSError: {}", e));
                // Comment (workaround): Python writes this with ensure_ascii=False; engine::common::dumps is used as it stands, so non-ASCII text may come out escaped
                std::fs::write(join(&folder, LAYERED_SKILL_FILE), py_text(&format!("{}\n", dumps(&pkg, Some(1), false)))).unwrap_or_else(|e| panic!("OSError: {}", e));
                std::fs::write(join(&folder, "SKILL.md"), py_text(&layer_skill_md(&pkg))).unwrap_or_else(|e| panic!("OSError: {}", e));
            }
        }
    }
    _KB_LIBRARY.lock().unwrap().clear();
    (acts, Vec::new())
}

/// --context-import <file> [--dry-run]: context_import() on a JSON file, saying what each layered skill becomes; --dry-run only says it (--check is the check-command switch). Exit 1 when anything is refused, and then nothing is written.
pub fn context_import_cli() -> i32 {
    let a: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let i = a.iter().position(|x| x == "--context-import").unwrap_or_else(|| panic!("ValueError: '--context-import' is not in list"));
    let path = a.get(i + 1).filter(|p| !p.starts_with("--")).cloned().unwrap_or_default();
    let check = a.iter().any(|x| x == "--dry-run");
    let path = if path.is_empty() { path } else { std::path::absolute(&path).map_or(path.clone(), |p| p.to_string_lossy().to_string()) };
    cli_workspace_dir();
    print(&format!("=== CONTEXT IMPORT: {}{} ===", if path.is_empty() { "?" } else { &path }, if check { " (check only: nothing is written)" } else { "" }));
    if path.is_empty() {
        print("  usage: --context-import <file.json> [--dry-run] [--workspace <project folder>]");
        return 1;
    }
    let doc = match read_json_sig(&path) {
        Ok(d) => d,
        Err(e) => {
            print(&format!("  [IMPORT REFUSED] {} cannot be read as JSON: {}", path, e));
            return 1;
        }
    };
    let (acts, probs) = context_import(&doc, check);
    for x in &acts {
        print(&format!("  {}", x));
    }
    if !probs.is_empty() {
        print("  [IMPORT REFUSED] nothing was written; fix these and import again:");
        for p in probs.iter().take(40) {
            print(&format!("    - {}", p));
        }
        return 1;
    }
    0
}

/// The advisory rules the user discarded beyond one session, kept in the harness home: (for this machine, for this project).
pub fn rule_wide() -> (Value, Value) {
    let data = load_json(&join(&home_dir(), "rules_discarded.json"), json!({}));
    let here = normcase(&std::path::absolute(".").map_or(".".into(), |p| p.to_string_lossy().to_string()));
    let mach = data.get("machine").filter(|m| truthy(m)).cloned().unwrap_or(json!({}));
    let proj = data.get("projects").and_then(|p| p.get(&here)).filter(|p| truthy(p)).cloned().unwrap_or(json!({}));
    (mach, proj)
}

/// This session's expanded and discarded catalog rules: {id: {state, why, at, by}}, with the user's project and machine discards over them.
pub fn rule_states() -> Map<String, Value> {
    let me = CURRENT_SESSION.lock().unwrap().clone().filter(|s| !s.is_empty());
    let mut states: Map<String, Value> = me.and_then(|m| load_json(&sessions_path(), json!({})).get(&m).cloned()).and_then(|r| r.get("rule_states").and_then(Value::as_object).cloned()).unwrap_or_default();
    // Comment (decision): owner 2026-12-07: a chat's discard lasts its session; only the user widens one to the project or the machine (--rules), and a chat cannot expand what the user discarded that way
    let (mach, proj) = rule_wide();
    for (place, bx) in [("this project", proj), ("this machine", mach)] {
        for (rid, st) in bx.as_object().cloned().unwrap_or_default() {
            states.insert(rid, json!({"state": "discarded", "why": st.get("why"), "at": st.get("at"), "by": format!("the user, for {}", place)}));
        }
    }
    states
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn skill_md_and_read_match_python() {
        let dir = std::env::temp_dir().join("r4_skill_read");
        let _ = crate::storage::make_dirs(dir.join("ok"));
        let _ = crate::storage::make_dirs(dir.join("list"));
        let _ = crate::storage::make_dirs(dir.join("none"));
        std::fs::write(dir.join("ok").join(LAYERED_SKILL_FILE), b"\xef\xbb\xbf{\"id\": \"x\", \"rules\": []}").unwrap();
        std::fs::write(dir.join("list").join(LAYERED_SKILL_FILE), "[1]").unwrap();
        let skill = json!({"id": "demo", "description": "  A \"quoted\"\n desc \\ here ", "rules": [{"id": "r", "layers": [{"id": "a", "text": "first", "exits": [{"when": {"any": ["dirty", "ledger"]}, "go": "next"}]}, {"id": "b", "retain": true, "exits": [{"when": {"none": ["dirty"]}, "go": "first"}, {"when": {"words": "done"}, "go": "a"}]}], "exits": [{"when": {"words": "stop"}, "go": "discard"}, {"when": {"words": "up"}, "go": "back"}]}]});
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let py = format!("import sys, json, os; sys.path.insert(0, {:?} + '/archive'); import harness as h\ns = json.loads({:?}); d = {:?}\nprint(json.dumps([h.layer_skill_md(s), [list(h.layer_skill_read(os.path.join(d, n))) for n in ('ok', 'list', 'none')]]))", root, skill.to_string(), dir.to_string_lossy());
        let Ok(out) = Command::new("python3").arg("-c").arg(&py).output() else { return };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(json!(layer_skill_md(&skill)), want[0], "SKILL.md");
        let reads: Vec<Value> = ["ok", "list", "none"].iter().map(|n| json!(layer_skill_read(&dir.join(n).to_string_lossy()))).collect();
        assert_eq!(json!(reads), want[1], "layer_skill_read");
    }
}
