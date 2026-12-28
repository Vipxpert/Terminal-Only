// /llm_harness/rust/crates/harness-core/src/engine/r4/context.rs
//! harness.py L20978-21110: Terminal-Only's adaptive context as layered skills (workflow_commands.txt as the core skill, the knowledge library and the project's skills) and the --context-export command.

use super::layered::{layer_brief_rule, layer_skill_check, py_str, LAYER_AUDIENCES};
use super::signals::{rule_catalog, CONTEXT_FORMAT, LAYER_SIGNALS};
use super::stubs::*;
use crate::engine::common::dumps;
use crate::engine::r1::{truthy, RULES_PATH, VERSION};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::LazyLock;

fn clean(s: &str) -> String {
    s.trim().trim_matches('`').trim().to_string()
}

static BRIEF_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^- \*\*L1 Brief\W*(\[[^\]]+\])`?\s*\(([^)]*)\)[`:*\s]*(.*)$").unwrap());
static RULE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^- \*\*L1 Rule\W*(\[[^\]]+\])`?\s*(?:\(([\w-]+)\))?[`:*\s]*(.*)$").unwrap());

pub(crate) fn add_case_layer(layers: &mut Vec<Value>, done: &mut HashSet<String>, kids: &BTreeMap<String, Vec<(String, String, String, Vec<String>)>>, lid: &str, body: &str, parent: &str, depth: usize) {
    done.insert(lid.to_string());
    let idx = layers.len();
    layers.push(json!({"id": lid, "text": body, "retain": true, "exits": []}));
    for (kn, kt, kb, ks) in kids.get(parent).cloned().unwrap_or_default() {
        if !done.contains(&kn) && depth < 8 {
            if !kt.is_empty() {
                layers[idx]["exits"].as_array_mut().unwrap().push(json!({"when": {"words": kt}, "go": kn}));
            }
            // Comment: a sub-case written '(parent; opens on: <signals>)' with no 'when' words (case coordination-advisor) opens on those signals, so the export left it unreachable and reported the shipped rules as broken
            if !ks.is_empty() {
                layers[idx]["exits"].as_array_mut().unwrap().push(json!({"when": {"any": ks}, "go": kn}));
            }
            add_case_layer(layers, done, kids, &kn, &kb, &kn, depth + 1);
        }
    }
    if depth > 0 {
        layers[idx]["exits"].as_array_mut().unwrap().push(json!({"when": {"words": "this part is handled"}, "go": "back"}));
    }
}

/// workflow_commands.txt as layered rules: a standing rule with an L1 Brief is two layers (the brief, whose signals open the full rule, and the full rule, which goes back to the brief once none of them holds), one without is one layer, and its audience is 'for'; a case is a trigger the AI reports, opening the case (retained) and its sub-cases (each going back); an advisory rule waits, empty, for words or its signals. -> (rules, problems).
pub fn layers_core(rules_text: &str) -> (Vec<Value>, Vec<String>) {
    let (mut problems, mut rules, mut keys): (Vec<String>, Vec<Value>, HashSet<String>) = (Vec::new(), Vec::new(), HashSet::new());
    let mut briefs: Vec<(String, (Vec<String>, String))> = Vec::new();
    for m in BRIEF_RE.captures_iter(rules_text) {
        let tag = m[1].trim_matches(|c| c == '[' || c == ']').to_string();
        if !briefs.iter().any(|b| b.0 == tag) {
            briefs.push((tag, (m[2].split(',').map(str::trim).filter(|c| !c.is_empty()).map(str::to_lowercase).collect(), clean(&m[3]))));
        }
    }
    let mut used: HashSet<String> = HashSet::new();
    for m in RULE_RE.captures_iter(rules_text) {
        let rid = m[1].trim_matches(|c| c == '[' || c == ']').to_string();
        let aud = m.get(2).map_or("", |c| c.as_str()).to_lowercase().replace("no-git", "nogit");
        let key = if aud.is_empty() { rid.clone() } else { format!("{}@{}", rid, aud) };
        if keys.contains(&key) {
            problems.push(format!("rule {} is written twice for {}", rid, if aud.is_empty() { "everyone" } else { &aud }));
            continue;
        }
        keys.insert(key.clone());
        let mut rule = json!({"id": key, "kind": "rule"});
        if !aud.is_empty() {
            rule["for"] = json!([aud]);
        }
        rule["layers"] = match briefs.iter().find(|b| b.0 == rid) {
            Some((_, (conds, btext))) => {
                used.insert(rid.clone());
                layer_brief_rule(conds, btext, &clean(&m[3]))
            }
            None => json!([{"id": "full", "text": clean(&m[3])}]),
        };
        rules.push(rule);
    }
    problems.extend(briefs.iter().filter(|b| !used.contains(&b.0)).map(|b| format!("brief {} has no rule of that id", b.0)));
    let cases = l1_cases(Some(rules_text));
    let names: Vec<&String> = cases.iter().map(|c| &c.0).collect();
    let uniq: BTreeSet<&String> = names.iter().copied().collect();
    problems.extend(uniq.into_iter().filter(|n| names.iter().filter(|x| **x == *n).count() > 1).map(|n| format!("case {} is written twice", n)));
    let sigs = crate::engine::r4b::cases::case_signals(Some(rules_text));
    let closes = crate::engine::r4b::cases::case_closes(Some(rules_text));
    let sig_of = |n: &str| sigs.iter().find(|s| s.0 == n).map(|s| s.1.clone()).unwrap_or_default();
    let mut kids: BTreeMap<String, Vec<(String, String, String, Vec<String>)>> = BTreeMap::new();
    for (n, p, t, b) in &cases {
        if p != "top" {
            if !names.contains(&p) {
                problems.push(format!("case {} names a parent case {} that does not exist", n, p));
            } else {
                kids.entry(p.clone()).or_default().push((n.clone(), t.clone(), b.clone(), sig_of(n)));
            }
        }
    }
    for (n, p, t, b) in &cases {
        if p != "top" {
            continue;
        }
        let mut layers = vec![json!({"id": "trigger", "text": "", "exits": if t.is_empty() { json!([]) } else { json!([{"when": {"words": t}, "go": "open"}]) }})];
        let mut done = HashSet::new();
        add_case_layer(&mut layers, &mut done, &kids, "open", b, n, 0);
        rules.push(json!({"id": format!("case:{}", n), "kind": "case", "layers": layers, "exits": super::rule_ops::case_exits(&closes, n)}));
    }
    let mut catalog = rule_catalog(Some(rules_text));
    catalog.sort_by(|a, b| a.0.cmp(&b.0));
    for (rid, (signals, text)) in catalog {
        let own: Vec<&String> = signals.iter().filter(|s| *s != "chat").collect();
        let chat = signals.iter().any(|s| s == "chat");
        let mut wait: Vec<Value> = Vec::new();
        if chat || signals.is_empty() {
            wait.push(json!({"when": {"words": text.split_once(": ").map_or(text.as_str(), |x| x.0)}, "go": "next"}));
        }
        if !own.is_empty() {
            wait.push(json!({"when": {"any": own}, "go": "next"}));
        }
        let back = if !own.is_empty() && !chat { json!([{"when": {"none": own}, "go": "first"}]) } else { json!([]) };
        rules.push(json!({"id": rid, "kind": "advisory", "layers": [{"id": "waiting", "text": "", "exits": wait}, {"id": "expanded", "text": text, "exits": back}], "exits": [{"when": {"words": "it no longer helps"}, "go": "first"}]}));
    }
    (rules, problems)
}

/// The knowledge library and this project's SKILL.md skills as layered skills: a knowledge entry is its title (id and symptom) that opens into the whole entry, its fields kept as data; a skill is its description that opens into its body.
pub fn layers_library() -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut by: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let kinds = tag_registry().0;
    for e in kb_entries(None) {
        let tech = e.get("tech").filter(|t| truthy(t)).map_or("unknown".to_string(), py_str);
        by.entry(tech).or_default().push(e);
    }
    for (tech, es) in by {
        let mut rules: Vec<Value> = Vec::new();
        for e in es {
            let fields: Vec<(&str, Value)> = KB_FIELDS.iter().filter(|k| e.get(**k).map_or(false, truthy)).map(|k| (*k, e[*k].clone())).collect();
            let data: Map<String, Value> = fields.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
            let id = e.get("id").cloned().unwrap_or(Value::Null);
            let symptom = e.get("symptom").filter(|s| truthy(s)).map_or(String::new(), py_str);
            let entry = fields.iter().map(|(k, v)| format!("{}: {}", k, py_str(v))).collect::<Vec<_>>().join("\n");
            let source = if e.get("inbox").map_or(false, truthy) { json!("inbox") } else { e.get("file").cloned().unwrap_or(Value::Null) };
            rules.push(json!({"id": id, "kind": "knowledge", "source": source, "data": data,
                "layers": [{"id": "title", "text": format!("{}: {}", py_str(&id), symptom), "exits": [{"when": {"words": "the work needs this entry's trap and fix"}, "go": "next"}]}, {"id": "entry", "text": entry}],
                "exits": [{"when": {"words": "the work no longer touches this"}, "go": "first"}]}));
        }
        out.push(json!({"id": format!("knowledge-{}", tech), "kind": "knowledge", "description": format!("pitfalls of {}", tech), "tags": if kinds.contains_key(&tech) { json!([tech]) } else { json!([]) }, "rules": rules}));
    }
    let found = std::panic::catch_unwind(skills_all).map(|f| f.0).unwrap_or_default();
    for r in found {
        let (lj, lerr) = layer_skill_read(&py_str(&r["dir"]));
        let mut warn: Vec<Value> = r["warn"].as_array().cloned().unwrap_or_default();
        if let Some(lj) = lj {
            let mut with_kind = lj.clone();
            with_kind["kind"] = json!("skill");
            let mut pkg = layer_skill_core(&with_kind);
            if lj.get("id") != Some(&r["name"]) {
                warn.push(json!(format!("{} names the skill {}, not its folder's name", LAYERED_SKILL_FILE, py_str(lj.get("id").unwrap_or(&Value::Null)))));
            }
            for (k, v) in [("id", r["name"].clone()), ("layer", r["layer"].clone()), ("layered", json!(true)), ("approval", skill_state(&r).0), ("hash", r["hash"].clone()), ("warnings", json!(warn))] {
                pkg[k] = v;
            }
            out.push(pkg);
            continue;
        }
        warn.extend(lerr.into_iter().map(Value::String));
        let tags: BTreeSet<String> = skill_tags(&r).into_values().flatten().collect();
        out.push(json!({"id": r["name"], "kind": "skill", "layer": r["layer"], "description": r["desc"], "tags": tags, "approval": skill_state(&r).0, "hash": r["hash"], "warnings": warn,
            "rules": [{"id": r["name"], "kind": "skill", "layers": [{"id": "description", "text": r["desc"], "exits": [{"when": {"words": "the task needs this skill"}, "go": "next"}]}, {"id": "body", "text": r["body"]}], "exits": [{"when": {"words": "the task no longer needs it"}, "go": "first"}]}]}));
    }
    out
}

/// Terminal-Only's adaptive context as layered skills, the shape docs/spec-context-format.md describes: the registered signals and audiences, the core skill (workflow_commands.txt: standing rules, cases, advisory rules), the knowledge library, this project's skills and the official tags; 'problems' lists what does not hold together.
pub fn context_export(rules_text: Option<&str>) -> Value {
    let text = match rules_text {
        Some(t) => t.to_string(),
        None => std::fs::read_to_string(&*RULES_PATH).map(|t| t.replace("\r\n", "\n").replace('\r', "\n")).unwrap_or_default(),
    };
    let (core, mut problems) = layers_core(&text);
    let mut skills = vec![json!({"id": "core", "kind": "core", "description": "Terminal-Only's standing rules, cases and advisory rules (workflow_commands.txt)", "rules": core})];
    skills.extend(layers_library());
    for s in &skills {
        problems.extend(layer_skill_check(s, None, None));
    }
    let (kinds, other) = tag_registry();
    let mut kind_list: Vec<(&String, &Value)> = kinds.iter().collect();
    kind_list.sort_by(|a, b| a.0.cmp(b.0));
    let tags: Vec<Value> = kind_list.into_iter().map(|(n, k)| {
        let mut others: Vec<&String> = other.iter().filter(|(_, t)| **t == json!(n)).map(|(o, _)| o).collect();
        others.sort();
        json!({"name": n, "kind": k, "other_names": others})
    }).collect();
    let mut sigs: Vec<(&str, &str)> = LAYER_SIGNALS.clone();
    sigs.sort();
    let mut signals: Vec<Value> = sigs.into_iter().map(|(n, m)| json!({"name": n, "meaning": m})).collect();
    signals.push(json!({"name": "tag:<official tag>", "meaning": "the session is tagged with that official tag"}));
    json!({"format": CONTEXT_FORMAT, "harness_version": VERSION, "signals": signals, "audiences": LAYER_AUDIENCES, "skills": skills, "tags": tags, "problems": problems})
}

/// --context-export: prints context_export() as JSON (ASCII, so any console and any reader takes it); exit 1 when it lists problems.
pub fn context_export_cli() -> i32 {
    cli_workspace_dir();
    let data = context_export(None);
    use std::io::Write as _;
    let _ = std::io::stdout().write_all(format!("{}\n", dumps(&data, Some(1), false)).as_bytes());
    if data["problems"].as_array().map_or(false, |p| !p.is_empty()) { 1 } else { 0 }
}

pub const LAYERED_SKILL_FILE: &str = "layers.json";

/// A terminal command that works on a project's own files (its skills) runs in the folder '--workspace <folder>' names, when given.
pub fn cli_workspace_dir() {
    let a: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    if let Some(i) = a.iter().position(|x| x == "--workspace") {
        if let Some(dir) = a.get(i + 1).filter(|d| std::path::Path::new(d).is_dir()) {
            let _ = std::env::set_current_dir(std::path::absolute(dir).unwrap_or_else(|_| dir.into()));
        }
    }
}

/// The part of a layered skill that an import compares and keeps: id, kind, description, tags and rules (what the code derives from it, such as its approval or hash, is left out).
pub fn layer_skill_core(s: &Value) -> Value {
    Value::Object(["id", "kind", "description", "tags", "rules"].iter().filter_map(|k| s.get(*k).map(|v| (k.to_string(), v.clone()))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::r4b::cases::{case_index, case_signals};
    use std::process::Command;

    #[test]
    fn layers_core_and_cases_match_python() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let rules = std::fs::read_to_string(format!("{}/workflow_commands.txt", root)).unwrap_or_default().replace("\r\n", "\n");
        let extra = "\n- **L1 Brief [X-1]` (dirty)`: brief\n- **L1 Brief [X-9] (dirty) orphan\n- **L1 Rule [X-1] (no-git)`: one\n- **L1 Rule [X-1] (no-git) again\n- **L1 Case [zz] (top) when it rains:** `open`\n- **L1 Case [zz-a] (zz) when wet:** `kid`\n- **L1 Case [zz-b] (gone) when x:** `orphan`\n- **L1 Case [zz] (top; opens on: dirty, Ledger) when twice:** `b`\n";
        // Comment (constraint): the frozen harness.py does not know 'closes on:', so the two are compared without it
        let sample = regex::Regex::new(r"; closes on:[^;)]*").unwrap().replace_all(&format!("{}{}", rules, extra), "").to_string();
        let path = std::env::temp_dir().join("r4_layers_core.txt");
        std::fs::write(&path, &sample).unwrap();
        let py = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\nt = open({:?}, encoding='utf-8').read()\nr, p = h.layers_core(t)\nc = h.l1_cases(t)\nprint(json.dumps([r, p, c, h.case_signals(t), h.case_index(c), h.layer_skill_core({{'id': 1, 'x': 2, 'rules': []}})]))", root, path.to_string_lossy());
        let Ok(out) = Command::new("python3").arg("-c").arg(&py).output() else { return };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let (mut r, p) = layers_core(&sample);
        assert_eq!(json!(p), want[1], "problems");
        // Comment (decision): harness.py is frozen without the signal exit that opens a '(parent; opens on: ...)' sub-case, so those exits of case rules are taken out before the comparison
        for rule in r.iter_mut().filter(|x| x["kind"] == "case") {
            for layer in rule["layers"].as_array_mut().into_iter().flatten() {
                if let Some(ex) = layer["exits"].as_array_mut() {
                    ex.retain(|e| e["when"].get("any").is_none());
                }
            }
        }
        assert_eq!(json!(r), want[0], "rules");
        let c = l1_cases(Some(&sample));
        assert_eq!(json!(c), want[2], "l1_cases");
        let cs: Map<String, Value> = case_signals(Some(&sample)).into_iter().map(|(k, v)| (k, json!(v))).collect();
        assert_eq!(Value::Object(cs), want[3], "case_signals");
        assert_eq!(json!(case_index(&c)), want[4], "case_index");
        assert_eq!(layer_skill_core(&json!({"id": 1, "x": 2, "rules": []})), want[5]);
    }
}
