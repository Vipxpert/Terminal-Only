// /llm_harness/rust/crates/harness-core/src/engine/r4/layer_print.rs
//! harness.py L21534-21755: which word exits wait across the active layered skills, single-hop fan-out, the layered rules of the rules print, @RULE_GO, and the footer's NUMBERS SKIPPED line.

use super::layered::{layer_move, layer_rule_applies, layer_step, layer_view, layer_word_label, py_str, said_of, LAYER_ASPECTS, LAYER_TARGET_RE};
use super::when::{when_compound, when_open, when_signals, when_text};
use super::rule_ops::{layer_pos_for, layer_positions, layer_rule_key, layer_signal_reason, layer_skills_active, layer_words_list, _LAYER_MOVED};
use super::signals::rule_catalog;
use super::stubs::*;
use crate::engine::r1::truthy;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Mutex;

/// One waiting word exit of an aspect group: (rule key, skill, rule, its number on the rule, the exit).
pub type AspectItem = (String, Value, Value, usize, Value);

/// What layer_waiting_snapshot returns (a dict in Python).
#[derive(Clone, Default)]
pub struct WaitingSnapshot {
    pub aspect_groups: Vec<(String, Vec<AspectItem>)>,
    pub grouped_exits: HashSet<(String, usize)>,
    pub by_rule_waiting: Vec<(String, Value, Value, Vec<Value>)>,
    pub rule_words: BTreeMap<String, (Value, Value, Vec<Value>)>,
}

fn rules_of(sk: &Value) -> Vec<Value> {
    sk["rules"].as_array().cloned().unwrap_or_default()
}

/// Snapshot of waiting word exits across active approved skills: aspect_groups (only aspects with >=2 waiting exits), waiting_entries, and per-rule word exits. Captured once at start-of-script so firing option 1 never shifts option 2.
pub fn layer_waiting_snapshot(sks: Option<Vec<Value>>, positions: Option<Map<String, Value>>) -> WaitingSnapshot {
    let sks = sks.unwrap_or_else(layer_skills_active);
    let stored = positions.unwrap_or_else(|| layer_positions(None));
    let mut by_aspect: Vec<(String, Vec<AspectItem>)> = Vec::new();
    let mut snap = WaitingSnapshot::default();
    for sk in &sks {
        for r in rules_of(sk) {
            if !layer_rule_applies(&r) {
                continue;
            }
            let key = layer_rule_key(sk, &r);
            let pos = layer_pos_for(&r, stored.get(&key));
            if pos.get("off").map_or(false, truthy) {
                continue;
            }
            let (texts, words) = layer_view(&r, Some(&pos));
            snap.rule_words.insert(key.clone(), (sk.clone(), r.clone(), words.clone()));
            if texts.is_empty() && !words.is_empty() {
                for (idx, e) in words.iter().enumerate() {
                    if let Some(asp) = e.get("aspect").and_then(Value::as_str).filter(|a| LAYER_ASPECTS.contains(a)) {
                        let item = (key.clone(), sk.clone(), r.clone(), idx + 1, e.clone());
                        match by_aspect.iter_mut().find(|b| b.0 == asp) {
                            Some(b) => b.1.push(item),
                            None => by_aspect.push((asp.to_string(), vec![item])),
                        }
                    }
                }
                snap.by_rule_waiting.push((key, sk.clone(), r.clone(), words));
            }
        }
    }
    snap.aspect_groups = by_aspect.into_iter().filter(|(_, items)| items.len() >= 2).collect();
    snap.grouped_exits = snap.aspect_groups.iter().flat_map(|(_, items)| items.iter().map(|i| (i.0.clone(), i.3))).collect();
    snap
}

/// Single-hop cross-skill & core fan-out for an exit's 'also' targets: respects approval boundary, role/state preconditions, never resets a rule already open past layer 0, and marks targets moved for this turn (no cascades).
pub fn layer_fan_out(fired: Option<&Value>, src_skill_id: &str, why: &str) {
    let targets: Vec<Value> = fired.and_then(|f| f.get("also")).and_then(Value::as_array).cloned().unwrap_or_default();
    if targets.is_empty() {
        return;
    }
    let sks = layer_skills_active();
    let mut sk_map: BTreeMap<String, Value> = BTreeMap::new();
    for sk in &sks {
        sk_map.insert(py_str(&sk["id"]).to_lowercase(), sk.clone());
    }
    let stored = layer_positions(None);
    let mut upd = Map::new();
    for tgt in targets {
        let t = py_str(&tgt);
        let Some(m) = LAYER_TARGET_RE.captures(&t) else { continue };
        let tskill = m.get(1).map(|x| x.as_str()).filter(|s| !s.is_empty()).unwrap_or(src_skill_id).to_string();
        let (trule, tlayer) = (m[2].to_string(), m[3].to_string());
        if tskill.to_lowercase() == "core" {
            if l1_cases(None).iter().any(|c| c.0 == trule) {
                print_case(&trule, None);
            }
            continue;
        }
        let Some(sk) = sk_map.get(&tskill.to_lowercase()) else {
            print(&format!("  [RULE FAN-OUT SKIPPED] {}: skill '{}' is not approved or active for this session", t, tskill));
            continue;
        };
        let Some(r) = rules_of(sk).into_iter().find(|x| x.get("id") == Some(&json!(trule))) else {
            print(&format!("  [RULE FAN-OUT SKIPPED] {}: rule '{}' not found in skill '{}'", t, trule, tskill));
            continue;
        };
        if !layer_rule_applies(&r) {
            continue;
        }
        let key = layer_rule_key(sk, &r);
        let pos = layer_pos_for(&r, upd.get(&key).filter(|p| truthy(p)).or(stored.get(&key)));
        let first_id = r["layers"][0]["id"].clone();
        // Comment (invariant): never clobber a fan-out target already open past layer 0
        if !pos.get("off").map_or(false, truthy) && pos.get("at") != Some(&first_id) {
            continue;
        }
        let mut new = layer_move(&r, &pos, &json!(tlayer));
        new["why"] = json!(format!("opened by fan-out ({})", why));
        print(&format!("  [RULE FAN-OUT] {} -> layer {} ({})", key, py_str(&new["at"]), why));
        upd.insert(key.clone(), new);
        _LAYER_MOVED.lock().unwrap().insert(key);
    }
    if !upd.is_empty() {
        layer_positions(Some(&upd));
    }
}

fn signal_names(r: &Value) -> Vec<String> {
    let mut names = BTreeSet::new();
    for o in r["layers"].as_array().cloned().unwrap_or_default().iter().chain(std::iter::once(r)) {
        for e in o.get("exits").and_then(Value::as_array).cloned().unwrap_or_default() {
            names.extend(when_signals(&e["when"]));
        }
    }
    names.into_iter().collect()
}

/// The rules of this session's layered skills as (tag, body) for the rules print, as expanded_rules gives the advisory ones: each rule stepped once on the signals that hold now from where this session left it, showing its visible layers and the word exits a chat reports with @RULE_GO; a moved rule's body changes, so the rules print shows it again; rules waiting unseen for words are gathered into one index line (grouped by official aspect when >=2 share it), and discarded ones are left out.
pub fn layered_skill_rules() -> Vec<(String, String)> {
    let sks = layer_skills_active();
    if sks.is_empty() {
        return Vec::new();
    }
    let stored = layer_positions(None);
    let (mut upd, mut out, mut cache): (Map<String, Value>, Vec<(String, String)>, BTreeMap<String, String>) = (Map::new(), Vec::new(), BTreeMap::new());
    for sk in &sks {
        for r in rules_of(sk) {
            if !layer_rule_applies(&r) {
                continue;
            }
            let key = layer_rule_key(sk, &r);
            let pos = layer_pos_for(&r, stored.get(&key));
            let names = signal_names(&r);
            for n in &names {
                if !cache.contains_key(n) {
                    cache.insert(n.clone(), layer_signal_reason(n));
                }
            }
            let now: Vec<String> = names.iter().filter(|n| !cache[*n].is_empty()).cloned().collect();
            // Comment (invariant): a rule moves at most once per turn, so one a chat moved in this run with @RULE_GO only records the signals as they are now
            let new = if _LAYER_MOVED.lock().unwrap().contains(&key) {
                let mut n = pos.clone();
                n["sig"] = Value::Object(names.iter().map(|x| (x.clone(), json!(now.contains(x)))).collect());
                n
            } else {
                let (mut n, fired) = layer_step(&r, Some(&pos), &now, None);
                if let Some(f) = fired {
                    let (k, v) = f["when"].as_object().and_then(|m| m.iter().next()).map(|(k, v)| (k.clone(), v.clone())).unwrap();
                    let v: Vec<String> = v.as_array().cloned().unwrap_or_default().iter().map(py_str).collect();
                    n["why"] = json!(if when_compound(&f["when"]) { format!("now true: {}", when_text(&f["when"])) } else if k == "any" { v.iter().filter(|x| !cache[*x].is_empty()).map(|x| cache[x].clone()).collect::<Vec<_>>().join("; ") } else { format!("none of {} holds now", v.join(", ")) });
                    if f.get("also").map_or(false, truthy) {
                        layer_fan_out(Some(&f), &py_str(&sk["id"]), &py_str(&n["why"]));
                    }
                    if r.get("kind") == Some(&json!("case")) && n["at"] == r["layers"][0]["id"] && n["at"] != pos["at"] {
                        print(&format!("  [RULE MOVED] {}: back to its brief: its procedure is done ({}), so only its condition stays, until it holds again", key, py_str(&n["why"])));
                    }
                }
                n
            };
            if Some(&new) != stored.get(&key) {
                upd.insert(key, new);
            }
        }
    }
    if !upd.is_empty() {
        layer_positions(Some(&upd));
    }
    let latest = layer_positions(None);
    let snap = layer_waiting_snapshot(Some(sks.clone()), Some(latest.clone()));
    let mut waiting: Vec<String> = Vec::new();
    for asp in LAYER_ASPECTS {
        if let Some((_, items)) = snap.aspect_groups.iter().find(|g| g.0 == *asp).filter(|g| !g.1.is_empty()) {
            waiting.push(format!("{}: {}", asp, items.iter().enumerate().map(|(i, it)| format!("{}) {}", i + 1, layer_word_label(&it.4))).collect::<Vec<_>>().join("; ")));
        }
    }
    for sk in &sks {
        for r in rules_of(sk) {
            if !layer_rule_applies(&r) {
                continue;
            }
            let key = layer_rule_key(sk, &r);
            let new = layer_pos_for(&r, latest.get(&key));
            if new.get("off").map_or(false, truthy) {
                continue;
            }
            let (texts, words) = layer_view(&r, Some(&new));
            if texts.is_empty() {
                let rem: Vec<String> = words.iter().enumerate().filter(|(i, _)| !snap.grouped_exits.contains(&(key.clone(), i + 1))).map(|(i, e)| format!("{}) {}", i + 1, layer_word_label(e))).collect();
                if !rem.is_empty() {
                    waiting.push(format!("{}: {}", key, rem.join("; ")));
                }
                continue;
            }
            let ids: Vec<Value> = r["layers"].as_array().map_or(Vec::new(), |l| l.iter().map(|x| x["id"].clone()).collect());
            let at = ids.iter().position(|i| *i == new["at"]).unwrap_or_else(|| panic!("ValueError: {} is not in list", py_str(&new["at"])));
            let why = new.get("why").filter(|w| truthy(w)).map_or(String::new(), |w| format!("; {}", py_str(w)));
            let exits = if words.is_empty() { String::new() } else { format!(" | when one of these holds, send @RULE_GO {} <n> | <why>: {}", key, layer_words_list(&words)) };
            out.push((format!("[{}]", key), format!("(layer {}, {} of {}{}) {}{}", py_str(&new["at"]), at + 1, ids.len(), why, texts.iter().map(layer_text_filled).collect::<Vec<_>>().join(" || "), exits)));
        }
    }
    if !waiting.is_empty() {
        out.insert(0, ("[L1-Layered]".into(), format!("layered content (layered rules, cases, skills, notes): when one of these holds, send @RULE_GO <item or aspect> <n[, ...]> | <why> and the harness moves it: {}", waiting.join(" | "))));
    }
    out
}

fn with_n(op: &Value, n: i64) -> Value {
    let mut o = op.clone();
    o["n"] = json!(n);
    o
}

/// @RULE_GO <skill/rule or aspect> <n[, ...]> | <why>: report one or more word exits (resolved against the start-of-script snapshot so firing option 1 never shifts option 2), move the matching rule(s), and run any single-hop fan-out.
pub fn execute_rule_go(op: &Value, snap: Option<&WaitingSnapshot>) {
    if CURRENT_SESSION.lock().unwrap().as_deref().map_or(true, str::is_empty) {
        print("  [RULE ERROR] @RULE_GO needs the script's @SESSION line: where a rule stands belongs to that chat's session. Nothing changed.");
        return;
    }
    let id = py_str(&op["id"]);
    let want = id.to_lowercase();
    let nums: Vec<i64> = match op.get("nums").filter(|n| truthy(n)) {
        Some(n) => n.as_array().cloned().unwrap_or_default().iter().map(|x| x.as_i64().unwrap_or(0)).collect(),
        None => vec![op["n"].as_i64().unwrap_or(0)],
    };
    let owned;
    let snap = match snap {
        Some(s) => s,
        None => {
            owned = layer_waiting_snapshot(None, None);
            &owned
        }
    };
    if let Some((_, items)) = snap.aspect_groups.iter().find(|g| g.0 == want) {
        for n in nums {
            if !(1 <= n && n as usize <= items.len()) {
                print(&format!("  [RULE ERROR] aspect {} shows {} now. Nothing changed.", want, items.iter().enumerate().map(|(i, it)| format!("{}) {}", i + 1, py_str(&it.4["when"]["words"]))).collect::<Vec<_>>().join("; ")));
                continue;
            }
            let (key, sk, r, r_idx, _) = &items[n as usize - 1];
            layer_rule_go(&with_n(op, *r_idx as i64), key, r, &py_str(&sk["id"]));
        }
        return;
    }
    if let Some(nr) = note_rule_find(&want).filter(|n| truthy(n)) {
        for n in nums {
            layer_rule_go(&with_n(op, n), &format!("note/{}", py_str(&nr["id"])), &nr, "");
        }
        return;
    }
    let hits: Vec<(Value, Value)> = layer_skills_active().into_iter().flat_map(|sk| rules_of(&sk).into_iter().map(move |r| (sk.clone(), r))).filter(|(sk, r)| want == layer_rule_key(sk, r).to_lowercase() || want == py_str(&r["id"]).to_lowercase()).collect();
    if hits.is_empty() {
        if rule_catalog(None).iter().any(|c| c.0.to_lowercase() == want) {
            print(&format!("  [RULE ERROR] {} is an advisory rule: @RULE_EXPAND or @RULE_DISCARD moves it. Nothing changed.", id));
        } else if want.starts_with("l1-") {
            print(&format!("  [REFUSED] {} is a standing rule, and a chat never moves a standing rule; @RULE_GO moves only the rules of approved layered skills in this session's rules print. Nothing changed.", id));
        } else {
            print(&format!("  [RULE ERROR] no rule named {} is in this session's rules print (the rules of approved layered skills that fit its tags; @RULES lists them). Nothing changed.", id));
        }
        return;
    }
    if hits.len() > 1 {
        print(&format!("  [RULE ERROR] {} names several rules: {}; send it as <skill>/<rule>. Nothing changed.", id, hits.iter().map(|(s, r)| layer_rule_key(s, r)).collect::<Vec<_>>().join(", ")));
        return;
    }
    let (sk, r) = &hits[0];
    for n in nums {
        layer_rule_go(&with_n(op, n), &layer_rule_key(sk, r), r, &py_str(&sk["id"]));
    }
}

/// Move one layered rule (a layered skill's, or a note's) on the word exit the chat reported, store where it stands for this session, run any single-hop fan-out, and say so; a note shows its new text at once, since the notes print waits for the next prompt.
pub fn layer_rule_go(op: &Value, key: &str, r: &Value, src_skill_id: &str) {
    let pos = layer_pos_for(r, layer_positions(None).get(key));
    let words = if pos.get("off").map_or(false, truthy) { Vec::new() } else { layer_view(r, Some(&pos)).1 };
    let n = op["n"].as_i64().unwrap_or(0);
    if !(1 <= n && n as usize <= words.len()) {
        print(&format!("  [RULE ERROR] {} shows {} now. Nothing changed.", key, if words.is_empty() { "no exit a chat reports".to_string() } else { format!("these exits: {}", layer_words_list(&words)) }));
        return;
    }
    let entry = &words[n as usize - 1];
    let now: Vec<String> = if entry.get("exit").is_some() { signal_names(r).into_iter().filter(|s| !layer_signal_reason(s).is_empty()).collect() } else { Vec::new() };
    let (mut new, fired) = layer_step(r, Some(&pos), &now, Some(&json!(n)));
    let why = py_str(&op["why"]);
    if fired.is_none() {
        // Comment (invariant): the rule is not marked moved, so the rules print of this same run still moves it when a later line of the script (a commit) makes the rest true
        let mut upd = Map::new();
        upd.insert(key.to_string(), new.clone());
        layer_positions(Some(&upd));
        print(&format!("  [RULE STAY] {}: '{}' is noted ({}) and stays noted on this layer; waiting on {}; the harness moves the rule by itself once that holds", key, py_str(&entry["when"]["words"]), why, when_open(&entry["exit"]["when"], true, &|s| Some(now.iter().any(|x| x == s)), &said_of(&new))));
        return;
    }
    new["why"] = json!(format!("moved by the chat: {}", why));
    let mut upd = Map::new();
    upd.insert(key.to_string(), new.clone());
    layer_positions(Some(&upd));
    _LAYER_MOVED.lock().unwrap().insert(key.to_string());
    let fired = fired.unwrap();
    let off = new.get("off").map_or(false, truthy);
    print(&format!("  [RULE MOVED] {}: from layer {} to {}, on '{}' ({})", key, py_str(&pos["at"]), if off { "nothing: discarded for this session".to_string() } else { format!("layer {}", py_str(&new["at"])) }, py_str(&entry["when"]["words"]), why));
    if fired.get("also").map_or(false, truthy) {
        layer_fan_out(Some(&fired), src_skill_id, &why);
    }
    if r.get("kind") == Some(&json!("note")) && !off && !layer_view(r, Some(&new)).0.is_empty() {
        print(&format!("  === NOTE {}, now: {} ===", py_str(&r["id"]), layer_view(r, Some(&new)).0.iter().map(layer_text_filled).collect::<Vec<_>>().join(" || ")));
    }
    if r.get("kind") == Some(&json!("case")) && !off && new.get("at") != Some(&r["layers"][0]["id"]) {
        let texts = layer_view(r, Some(&new)).0;
        if let Some(last) = texts.last() {
            let _ = working_set_add("cases", &[if new["at"] == json!("open") { py_str(&r["id"]) } else { py_str(&new["at"]) }]);
            print_named_syntax(&py_str(last), "");
        }
    }
}

// Comment (invariant): every place that prints a layer's text fills its {{name}}s here (the rules print, a refresh, a moved note), so no print shows a placeholder and the rule itself keeps it
/// A layer's text as printed: its {{name}}s filled in now.
pub fn layer_text_filled(t: &Value) -> String {
    layered_content::engine::fill_vars(&py_str(t), &super::rule_ops::layer_var)
}

/// PM-356: for a refresh, each layered rule this session moved past its first layer (a skill's rule, a case, a note) with the reached layer's text and its exits; read only, since a refresh moves no layer.
pub fn reached_layers_text() -> Vec<String> {
    let pos = layer_positions(None);
    let mut known: Vec<(String, Value)> = Vec::new();
    for sk in layer_skills_active() {
        for r in rules_of(&sk) {
            known.push((layer_rule_key(&sk, &r), r));
        }
    }
    let mut out = Vec::new();
    for (key, stored) in pos.iter() {
        if key.starts_with("core/") {
            continue;
        }
        let r = match key.strip_prefix("note/") {
            Some(id) => note_rule_find(&id.to_lowercase()),
            None => known.iter().find(|(k, _)| k == key).map(|(_, r)| r.clone()),
        };
        let Some(r) = r.filter(truthy) else {
            // Comment (decision): PM-443: a rule this session moved, whose text cannot be found now, is named with where it was looked for instead of being left out
            if stored.get("why").is_some() && !stored.get("off").map_or(false, truthy) {
                let where_ = match key.strip_prefix("note/") {
                    Some(id) => format!("no note {id} in this project's notes"),
                    None => "no approved skill that fits this session's tags holds this rule (looked in this project's skills and the library)".to_string(),
                };
                out.push(format!("  === RULE {key}, at layer {}: its text is missing: {where_} ===", py_str(&stored["at"])));
            }
            continue;
        };
        let p = layer_pos_for(&r, Some(stored));
        if p.get("off").map_or(false, truthy) || p.get("at") == r["layers"].get(0).map(|l| &l["id"]) {
            continue;
        }
        let (texts, exits) = layer_view(&r, Some(&p));
        if texts.is_empty() {
            continue;
        }
        let kind = if r.get("kind").map_or(false, truthy) { py_str(&r["kind"]).to_uppercase() } else { "RULE".to_string() };
        out.push(format!("  === {kind} {key}, at layer {}: {} | its exits: {} ===", py_str(&p["at"]), texts.iter().map(layer_text_filled).collect::<Vec<_>>().join(" || "), if exits.is_empty() { "none a chat reports".to_string() } else { layer_words_list(&exits) }));
    }
    out
}

/// SESSION_GAP: this session's previous script number and this one's ("prev", "now"), for the footer's NUMBERS SKIPPED line.
pub static SESSION_GAP: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

/// A footer line when numbers between this session's previous script and this one went to other sessions: numbers are shared by the whole project, so the chat does not read the jump as lost history.
pub fn script_gap_note(prev: Option<&str>, now: Option<&str>) -> String {
    // Comment (decision): the compaction rule counts jumping script numbers as a sign of lost history, and a live worker saw 1311 -> 1314 only because other sessions ran in between (2026-12-13)
    let tail = Regex::new(r"(\d+)$").unwrap();
    let num = |s: Option<&str>| tail.captures(s.unwrap_or("None")).and_then(|m| m[1].parse::<i64>().ok());
    let (Some(prev), Some(now)) = (num(prev), num(now)) else { return String::new() };
    if now - prev < 2 {
        return String::new();
    }
    let skipped = if now - prev == 2 { (prev + 1).to_string() } else { format!("{}-{}", prev + 1, now - 1) };
    format!("=== NUMBERS SKIPPED: {} went to other sessions of this project (script numbers are shared); this session's previous script was {}, so the jump is no lost history ===", skipped, prev)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn snapshot_and_gap_match_python() {
        let mk = |id: &str, asp: Option<&str>| {
            let mut e = json!({"when": {"words": format!("{} words", id)}, "go": "next"});
            if let Some(a) = asp {
                e["aspect"] = json!(a);
            }
            json!({"id": id, "layers": [{"id": "w", "text": "", "exits": [e, {"when": {"words": "other"}, "go": "discard"}]}, {"id": "x", "text": "shown", "exits": [{"when": {"words": "back"}, "go": "first"}]}]})
        };
        let sks = json!([{"id": "s1", "rules": [mk("a", Some("ui-design")), mk("b", Some("task-stage")), mk("c", None)]}, {"id": "s2", "rules": [mk("d", Some("ui-design")), mk("e", Some("bogus"))]}]);
        let positions = json!({"s1/c": {"at": "x", "path": ["w", "x"], "hash": layer_rule_hash_for(&mk("c", None))}});
        let gaps = json!([["S-10", "C-12"], ["P-10", "P-11"], ["1", "5"], [null, "3"], ["x", "y"], ["P-9", "P-11"]]);
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let py = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\nsks = json.loads({:?}); pos = json.loads({:?}); gaps = json.loads({:?})\ns = h.layer_waiting_snapshot(sks, pos)\nprint(json.dumps([{{a: [[k, i] for k, _, _, i, _ in it] for a, it in s['aspect_groups'].items()}}, sorted([list(g) for g in s['grouped_exits']]), [[k, w] for k, _, _, w in s['by_rule_waiting']], {{k: v[2] for k, v in s['rule_words'].items()}}, [h.script_gap_note(p, n) for p, n in gaps]]))", root, sks.to_string(), positions.to_string(), gaps.to_string());
        let Ok(out) = Command::new("python3").arg("-c").arg(&py).output() else { return };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let s = layer_waiting_snapshot(Some(sks.as_array().unwrap().clone()), Some(positions.as_object().unwrap().clone()));
        let groups: Map<String, Value> = s.aspect_groups.iter().map(|(a, it)| (a.clone(), json!(it.iter().map(|x| json!([x.0, x.3])).collect::<Vec<_>>()))).collect();
        assert_eq!(Value::Object(groups), want[0], "aspect_groups");
        let mut ge: Vec<Value> = s.grouped_exits.iter().map(|(k, i)| json!([k, i])).collect();
        ge.sort_by_key(|v| v.to_string());
        assert_eq!(json!(ge), want[1], "grouped_exits");
        assert_eq!(json!(s.by_rule_waiting.iter().map(|w| json!([w.0, w.3])).collect::<Vec<_>>()), want[2], "by_rule_waiting");
        let rw: Map<String, Value> = s.rule_words.iter().map(|(k, v)| (k.clone(), json!(v.2))).collect();
        assert_eq!(Value::Object(rw), want[3], "rule_words");
        let g: Vec<String> = gaps.as_array().unwrap().iter().map(|p| script_gap_note(p[0].as_str(), p[1].as_str())).collect();
        assert_eq!(json!(g), want[4], "script_gap_note");
    }

    fn layer_rule_hash_for(r: &Value) -> String {
        super::super::rule_ops::layer_rule_hash(r)
    }
}
