// /llm_harness/rust/crates/harness-core/src/engine/r4/rule_ops.rs
//! harness.py L21294-21533: the INSTALL STALE check, the advisory rules a session keeps expanded and @RULE_EXPAND/@RULE_DISCARD/@RULES, why a signal holds, the layered engine's brief decision, the built-in 'case' skill, the active layered skills, and where a session left each layered rule.

use super::context::add_case_layer;
use super::layered::{layer_brief_rule, layer_pos_new, layer_skill_check, layer_step, layer_view, py_str};
use super::signals::{brief_reason, rule_catalog, LAYER_SIGNALS, SIGNAL_CHECKS};
use super::ctx_import::rule_states;
use super::stubs::*;
use crate::engine::common::{dumps, normcase, now, sha1_hex, sha256_hex};
use crate::engine::r1::{gv, load_json, save_json, truthy, CODE_PATH, MODE, SELF_PATH};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;

fn cur() -> Option<String> {
    CURRENT_SESSION.lock().unwrap().clone().filter(|s| !s.is_empty())
}

/// Whether this workspace holds its own harness.py and it differs from the installed one (what the footer's INSTALL STALE line reports).
pub fn install_stale() -> bool {
    if gv(&MODE) != "git" || !crate::engine::r1::consts::gv(&INSPECT_DIR).is_empty() {
        return false;
    }
    let ws = std::path::absolute("harness.py").map_or("harness.py".into(), |p| p.to_string_lossy().to_string());
    if !Path::new(&ws).is_file() || normcase(&ws) == normcase(&SELF_PATH) || normcase(&ws) == normcase(&CODE_PATH) {
        return false;
    }
    match (std::fs::read(&ws), std::fs::read(&*CODE_PATH)) {
        (Ok(a), Ok(b)) => sha256_hex(&a) != sha256_hex(&b),
        _ => false,
    }
}

/// The catalog rules this session keeps expanded, as (tag, body) for the rules print, each with the reason it was expanded, led by one index line naming the triggers of the rules a chat may still expand.
pub fn expanded_rules(rules_text: Option<&str>) -> Vec<(String, String)> {
    // Comment (decision): owner 2026-12-07: an expanded rule has no collapse condition; it stays in the rules print (printed like a standing rule: in full on each rules print, restored after a compaction) until a chat or the user discards it with a reason; the harness may expand one on a signal it detects, but only a discard removes it
    let mut cat = rule_catalog(rules_text);
    cat.sort_by(|a, b| a.0.cmp(&b.0));
    let states = rule_states();
    let (mut out, mut waiting): (Vec<(String, String)>, Vec<String>) = (Vec::new(), Vec::new());
    for (rid, (signals, text)) in cat {
        let st = states.get(&rid).filter(|s| truthy(s)).cloned().unwrap_or(json!({}));
        if st.get("state") == Some(&json!("discarded")) {
            continue;
        }
        if st.get("state") == Some(&json!("expanded")) {
            out.push((format!("[{}]", rid), format!("(expanded: {}) {}", py_str(st.get("why").unwrap_or(&Value::Null)), text)));
            continue;
        }
        let why = brief_reason(&signals.iter().map(String::as_str).collect::<Vec<_>>());
        if !why.is_empty() {
            out.push((format!("[{}]", rid), format!("(expanded by the harness: {}) {}", why, text)));
        } else if signals.iter().any(|s| s == "chat") {
            waiting.push(format!("{}: {}", rid, text.split_once(": ").map_or(text.as_str(), |x| x.0)));
        }
    }
    if !waiting.is_empty() {
        out.insert(0, ("[L1-Expandable]".into(), format!("when one of these holds, send @RULE_EXPAND <id> | <why> and the rule stays in your rules print with that reason; once it no longer helps, @RULE_DISCARD <id> | <why> drops it (@RULES lists them): {}", waiting.join(" | "))));
    }
    out
}

/// @RULE_EXPAND, @RULE_DISCARD, @RULE_GO and @RULES: this session's expandable rules, each change with its reason, and the rules of its layered skills.
pub fn execute_rule_op(op: &Value, snap: Option<&super::layer_print::WaitingSnapshot>) {
    let action = op["action"].as_str().unwrap_or("");
    if action == "rule_go" {
        return super::layer_print::execute_rule_go(op, snap);
    }
    let cat = rule_catalog(None);
    if action == "rules" {
        let states = rule_states();
        print("=== EXPANDABLE RULES (advisory; @RULE_EXPAND <id> | <why> keeps one in the rules print, @RULE_DISCARD <id> | <why> drops it) ===");
        let mut sorted = cat.clone();
        sorted.sort_by(|a, b| a.0.cmp(&b.0));
        for (rid, (signals, text)) in &sorted {
            let st = states.get(rid).filter(|s| truthy(s)).cloned().unwrap_or(json!({}));
            // Comment (decision): @RULES showed R-output-limit as "not expanded" even while expanded_rules() printed "(expanded by the harness: ...)" (backlog 2026-12-13); check brief_reason(signals) so both views agree
            let status = if st.get("state").map_or(false, truthy) {
                let by = py_str(st.get("by").unwrap_or(&json!("")));
                format!("{}{}: {}", py_str(&st["state"]), if by.starts_with("the user") { format!(" by {}", by) } else { String::new() }, py_str(st.get("why").unwrap_or(&Value::Null)))
            } else {
                let why = brief_reason(&signals.iter().map(String::as_str).collect::<Vec<_>>());
                if !why.is_empty() { format!("expanded by the harness: {}", why) } else { format!("not expanded (expands on: {})", if signals.is_empty() { "chat".to_string() } else { signals.join(", ") }) }
            };
            let short: String = text.chars().take(120).collect();
            print(&format!("  [{}] {} | {}{}", rid, status, short, if text.chars().count() > 120 { "..." } else { "" }));
        }
        if cat.is_empty() {
            print("  none: workflow_commands.txt has no L1 Expandable lines");
        }
        let stored = layer_positions(None);
        for sk in layer_skills_active() {
            for r in sk["rules"].as_array().cloned().unwrap_or_default() {
                let key = layer_rule_key(&sk, &r);
                let pos = layer_pos_for(&r, stored.get(&key));
                let words = layer_words_list(&layer_view(&r, Some(&pos)).1);
                print(&format!("  [{}] layered: {} | exits a chat reports: {}", key, if pos.get("off").map_or(false, truthy) { "discarded for this session".to_string() } else { format!("at layer {}", py_str(&pos["at"])) }, if words.is_empty() { "none (it moves on signals)".to_string() } else { words }));
            }
        }
        return;
    }
    let want = py_str(&op["id"]);
    let Some(rid) = cat.iter().map(|c| c.0.clone()).find(|r| r.to_lowercase() == want.to_lowercase()) else {
        // Comment (invariant): owner 2026-12-07: only the advisory catalog can be expanded or discarded; a standing rule (scope, push limits, trust, the command guard) never, so a chat cannot talk itself out of its limits
        if want.to_uppercase().starts_with("L1-") || ["advisor", "knowledge", "handover", "done"].contains(&want.to_lowercase().as_str()) {
            print(&format!("  [REFUSED] {} is a standing rule, and standing rules can never be discarded or expanded by a chat; only the advisory rules @RULES lists can. Nothing changed.", want));
        } else {
            print(&format!("  [RULE ERROR] there is no expandable rule named {}: @RULES lists them. Nothing changed.", want));
        }
        return;
    };
    let Some(me) = cur() else {
        print("  [RULE ERROR] @RULE_EXPAND and @RULE_DISCARD need the script's @SESSION line: the rule state belongs to that chat's session. Nothing changed.");
        return;
    };
    let by = rule_states().get(&rid).filter(|s| truthy(s)).map_or(String::new(), |s| py_str(s.get("by").unwrap_or(&json!(""))));
    if action == "rule_expand" && by.starts_with("the user") {
        print(&format!("  [REFUSED] {} was discarded by {}; only the user brings it back (--rules restore {} at their terminal). Nothing changed.", rid, by, rid));
        return;
    }
    let mut reg = load_json(&sessions_path(), json!({}));
    if reg.get(&me).is_none() {
        reg[me.as_str()] = json!({});
    }
    let state = if action == "rule_expand" { "expanded" } else { "discarded" };
    let rec = &mut reg[me.as_str()];
    if rec.get("rule_states").is_none() {
        rec["rule_states"] = json!({});
    }
    rec["rule_states"][rid.as_str()] = json!({"state": state, "why": op["why"], "at": now(), "by": "chat"});
    save_json(&sessions_path(), &reg);
    print(&format!("  [RULE {}] {}: {} ({})", state.to_uppercase(), rid, py_str(&op["why"]), if state == "expanded" { "the rules print carries it from now on, until it is discarded" } else { "the rules print leaves it out from now on; @RULE_EXPAND brings it back" }));
}

/// The layered rules moved this turn (a fan-out marks its targets so nothing cascades).
pub static _LAYER_MOVED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// This session's tags as one set (session_tags_now keeps them by kind).
pub fn layer_tags_now() -> BTreeSet<String> {
    let st = session_tags_now();
    let vals: Vec<Value> = match &st {
        Value::Object(o) => o.values().cloned().collect(),
        other => vec![other.clone()],
    };
    vals.into_iter().flat_map(|v| match v {
        Value::Array(a) => a,
        other => vec![other],
    }).filter_map(|t| t.as_str().map(String::from)).collect()
}

/// Why a registered signal holds now ('' while it does not): its check in SIGNAL_CHECKS, tag:<tag> for this session's tags, and path:<glob> for this session's scope.
pub fn layer_signal_reason(name: &str) -> String {
    if let Some(tag) = name.strip_prefix("tag:") {
        return if layer_tags_now().contains(tag) { format!("this session is tagged {}", tag) } else { String::new() };
    }
    if let Some(rest) = name.strip_prefix("path:") {
        let pat = rest.trim().replace('\\', "/").trim_start_matches('/').to_string();
        let Some(me) = cur().filter(|_| !pat.is_empty()) else { return String::new() };
        let reg = load_json(&sessions_path(), json!({}));
        let paths = reg.get(&me).and_then(|r| r.get("scope")).and_then(|s| s.get("paths")).and_then(Value::as_array).cloned().unwrap_or_default();
        for sp in paths {
            let sb = scope_item(&py_str(&sp)).0.trim_start_matches('/').to_string();
            if scope_path_covers(&sb, &pat) || scope_path_covers(&pat, &sb) {
                return format!("session scope matches {}", pat);
            }
        }
        return String::new();
    }
    if name == crate::engine::r3::duty::DUTY_SIGNAL {
        return cur().map(|me| crate::engine::r3::duty::handed_out_reason(&me)).unwrap_or_default();
    }
    SIGNAL_CHECKS.get(name).map_or(String::new(), |f| f())
}

/// The value of a {{name}} in a layer's text, filled in when it prints (None: the name stays as written).
pub fn layer_var(name: &str) -> Option<String> {
    match name {
        "holders" => cur().map(|me| crate::engine::r3::duty::holders_now(&me)).filter(|t| !t.is_empty()),
        _ => None,
    }
}

/// Why a rule with a brief is printed in full now ('' while the brief is enough), decided by the layered engine: its two layers (layer_brief_rule) stepped from the brief on the signals that hold now. A fresh step each run is exact for these, since the full rule's exit goes back as soon as none of its signals holds; the reason is the first that holds, in LAYER_SIGNALS order, as brief_reason gave it.
pub fn layer_brief_reason(conds: &[&str]) -> String {
    let mut why: Vec<(&str, String)> = Vec::new();
    for c in conds.iter().filter(|c| LAYER_SIGNALS.iter().any(|(n, _)| n == *c)) {
        if !why.iter().any(|w| w.0 == *c) {
            why.push((c, layer_signal_reason(c)));
        }
    }
    let owned: Vec<String> = conds.iter().map(|c| c.to_string()).collect();
    let holding: Vec<String> = why.iter().filter(|w| !w.1.is_empty()).map(|w| w.0.to_string()).collect();
    let (pos, _) = layer_step(&json!({"layers": layer_brief_rule(&owned, "", "")}), None, &holding, None);
    if pos["at"] != json!("full") {
        return String::new();
    }
    LAYER_SIGNALS.iter().find_map(|(n, _)| why.iter().find(|w| w.0 == *n && !w.1.is_empty()).map(|w| w.1.clone())).unwrap_or_default()
}

/// The exits of a whole case, both back to its brief (its condition alone): the words the chat reports, and the signals its line names after 'closes on:', on which the harness moves it by itself.
pub(crate) fn case_exits(closes: &[(String, Vec<String>)], name: &str) -> Value {
    let mut out = vec![json!({"when": {"words": "the situation is handled"}, "go": "first"})];
    if let Some((_, sigs)) = closes.iter().find(|c| c.0 == name).filter(|c| !c.1.is_empty()) {
        out.push(json!({"when": {"any": sigs}, "go": "first"}));
    }
    json!(out)
}

pub const CASE_ASPECTS: &[(&str, &str)] = &[("advisor", "ui-design"), ("knowledge", "task-stage"), ("handover", "task-stage"), ("plan", "task-stage"), ("done", "task-stage")];

/// Built-in layered skill 'case' from workflow_commands.txt's ## Cases so situational cases live in [L1-Layered] and open/fold via @RULE_GO instead of the legacy [L1-Cases] / @HELP CASE path.
pub fn layer_core_case_skill(rules_text: Option<&str>) -> Option<Value> {
    let cases = l1_cases(rules_text);
    if cases.is_empty() {
        return None;
    }
    let closes = crate::engine::r4b::cases::case_closes(rules_text);
    let sigs = crate::engine::r4b::cases::case_signals(None);
    let mut kids: BTreeMap<String, Vec<(String, String, String, Vec<String>)>> = BTreeMap::new();
    for (n, p, t, b) in &cases {
        if p != "top" {
            let ks = sigs.iter().find(|s| &s.0 == n).map(|s| s.1.clone()).unwrap_or_default();
            kids.entry(p.clone()).or_default().push((n.clone(), t.clone(), b.clone(), ks));
        }
    }
    let mut rules: Vec<Value> = Vec::new();
    for (n, p, t, b) in &cases {
        if p != "top" {
            continue;
        }
        let mut ex = json!({"when": {"words": t}, "go": "open"});
        if let Some((_, a)) = CASE_ASPECTS.iter().find(|(c, _)| c == n) {
            ex["aspect"] = json!(a);
        }
        let mut layers = vec![json!({"id": "trigger", "text": "", "exits": if t.is_empty() { json!([]) } else { json!([ex]) }})];
        let mut done = HashSet::new();
        add_case_layer(&mut layers, &mut done, &kids, "open", b, n, 0);
        rules.push(json!({"id": n, "kind": "case", "layers": layers, "exits": case_exits(&closes, n)}));
    }
    if rules.is_empty() { None } else { Some(json!({"id": "case", "builtin": true, "rules": rules})) }
}

/// The layered skills whose rules join this session's rules print: the built-in 'case' skill from workflow_commands.txt plus every skill folder with a valid, owner-approved layers.json matching this session's tags. -> [layered skill, its id the folder's name].
pub fn layer_skills_active() -> Vec<Value> {
    let (tags, mut out) = (layer_tags_now(), Vec::new());
    if let Some(core) = layer_core_case_skill(None) {
        out.push(core);
    }
    out.push(crate::engine::r3::duty::duty_skill());
    for r in skills_all().0 {
        let (lj, _) = layer_skill_read(&py_str(&r["dir"]));
        let Some(mut sk) = lj else { continue };
        sk["id"] = r["name"].clone();
        if !layer_skill_check(&sk, None, None).is_empty() || skill_state(&r).0 != json!("approved") {
            continue;
        }
        if sk.get("tags").map_or(false, truthy) && !sk["tags"].as_array().map_or(false, |a| a.iter().any(|t| t.as_str().map_or(false, |t| tags.contains(t)))) {
            continue;
        }
        out.push(sk);
    }
    out
}

pub fn layer_rule_key(sk: &Value, r: &Value) -> String {
    format!("{}/{}", py_str(&sk["id"]), py_str(&r["id"]))
}

pub fn layer_rule_hash(r: &Value) -> String {
    sha1_hex(dumps(r, None, true).as_bytes())[..12].to_string()
}

/// Where this session left a rule, or its first layer when it never met it or the rule changed since (README: a rule changed while in use resets).
pub fn layer_pos_for(r: &Value, stored: Option<&Value>) -> Value {
    let h = layer_rule_hash(r);
    if let Some(s) = stored.filter(|s| truthy(s)) {
        let ids: Vec<&Value> = r["layers"].as_array().map_or(Vec::new(), |l| l.iter().map(|x| &x["id"]).collect());
        if s.get("hash") == Some(&json!(h)) && ids.contains(&s.get("at").unwrap_or(&Value::Null)) {
            return s.clone();
        }
    }
    let mut p = layer_pos_new(r);
    p["hash"] = json!(h);
    p
}

/// This session's layered rule positions {skill/rule: position}, kept in its session record; with update, those are stored first.
pub fn layer_positions(update: Option<&Map<String, Value>>) -> Map<String, Value> {
    let Some(me) = cur() else { return Map::new() };
    let _lock = state_lock("layer_positions");
    let mut reg = load_json(&sessions_path(), json!({}));
    let Some(rec) = reg.get_mut(&me).filter(|r| !r.is_null()) else { return Map::new() };
    if let Some(up) = update.filter(|u| !u.is_empty()) {
        if rec.get("layer_pos").is_none() {
            rec["layer_pos"] = json!({});
        }
        for (k, v) in up {
            rec["layer_pos"][k.as_str()] = v.clone();
        }
        let out = rec.get("layer_pos").and_then(Value::as_object).cloned().unwrap_or_default();
        save_json(&sessions_path(), &reg);
        return out;
    }
    rec.get("layer_pos").and_then(Value::as_object).cloned().unwrap_or_default()
}

/// The rules print's rules this session holds in full in the rules window of this anchor: their layer positions ('core/<tag>') whose 'shown' is that anchor.
pub fn core_positions_shown(anchor: Option<&str>) -> BTreeSet<String> {
    let Some(a) = anchor.filter(|a| !a.is_empty()) else { return BTreeSet::new() };
    layer_positions(None).into_iter().filter(|(k, p)| k.starts_with("core/") && p.is_object() && p.get("shown") == Some(&json!(a))).map(|(k, _)| k[5..].to_string()).collect()
}

/// Store where each rule of the rules print stands as a layer position, 'core/<tag>': its layer (brief or full, as the layered engine decides it now), its text's hash, and for one printed in full in this rules window that window's anchor; rules that left the print drop off. briefs maps a tag to its brief's conditions (Python's briefs[tag][0]).
pub fn core_positions_save(rules: &[(String, String)], briefs: &HashMap<String, Vec<String>>, shown: &HashSet<String>, anchor: Option<&str>) {
    // Comment (decision): owner 2026-12-12 (architectural debt): the standing rules' compact tracking was its own list (l1_shown_full) beside the layered engine; it is now each rule's layer position like a skill's or a note's, and a position kept under an earlier anchor simply no longer counts, so a new rules window needs no reset
    let Some(me) = cur() else { return };
    let mut upd = Map::new();
    for (tag, body) in rules {
        let brief = briefs.get(tag).map_or(false, |c| layer_brief_reason(&c.iter().map(String::as_str).collect::<Vec<_>>()).is_empty());
        let mut p = json!({"at": if brief { "brief" } else { "full" }, "hash": rule_hash(body)});
        if shown.contains(tag) {
            p["shown"] = json!(anchor);
        }
        upd.insert(format!("core/{}", tag), p);
    }
    let _lock = state_lock("core_positions_save");
    let mut reg = load_json(&sessions_path(), json!({}));
    let Some(rec) = reg.get_mut(&me).filter(|r| !r.is_null()) else { return };
    let mut lp: Map<String, Value> = rec.get("layer_pos").and_then(Value::as_object).map(|o| o.iter().filter(|(k, _)| !k.starts_with("core/")).map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
    lp.extend(upd);
    rec["layer_pos"] = Value::Object(lp);
    if let Some(o) = rec.as_object_mut() {
        o.remove("l1_shown_full");
    }
    save_json(&sessions_path(), &reg);
}

pub fn layer_words_list(words: &[Value]) -> String {
    words.iter().enumerate().map(|(i, e)| format!("{}) {}", i + 1, super::layered::layer_word_label(e))).collect::<Vec<_>>().join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn case_skill_and_positions_match_python() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let rules = std::fs::read_to_string(format!("{}/workflow_commands.txt", root)).unwrap_or_default().replace("\r\n", "\n");
        // Comment (constraint): the frozen harness.py does not know 'closes on:', so the two are compared without it
        let rules = regex::Regex::new(r"; closes on:[^;)]*").unwrap().replace_all(&rules, "").to_string();
        let path = std::env::temp_dir().join("r4_case_skill.txt");
        std::fs::write(&path, &rules).unwrap();
        let r = json!({"id": "r", "layers": [{"id": "a", "text": "caf\u{e9} \u{2014} x", "exits": [{"when": {"words": "go on"}, "go": "next"}]}, {"id": "b", "exits": [{"when": {"words": "back"}, "go": "first"}]}], "exits": [{"when": {"words": "stop"}, "go": "discard"}]});
        let h = layer_rule_hash(&r);
        let stored = json!([null, {}, {"at": "b", "hash": h, "path": ["a", "b"]}, {"at": "zz", "hash": h}, {"at": "b", "hash": "old"}]);
        let py = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\nt = open({:?}, encoding='utf-8').read()\nr = json.loads({:?}); st = json.loads({:?})\nprint(json.dumps([h.layer_core_case_skill(t), h.layer_rule_hash(r), [h.layer_pos_for(r, s) for s in st], h.layer_words_list(h.layer_view(r, None)[1]), h.layer_rule_key({{'id': 'k'}}, r)]))", root, path.to_string_lossy(), r.to_string(), stored.to_string());
        let Ok(out) = Command::new("python3").arg("-c").arg(&py).output() else { return };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(json!(layer_core_case_skill(Some(&rules))), want[0], "case skill");
        assert_eq!(json!(h), want[1], "layer_rule_hash");
        let pos: Vec<Value> = stored.as_array().unwrap().iter().map(|s| layer_pos_for(&r, Some(s))).collect();
        assert_eq!(json!(pos), want[2], "layer_pos_for");
        assert_eq!(json!(layer_words_list(&layer_view(&r, None).1)), want[3], "layer_words_list");
        assert_eq!(json!(layer_rule_key(&json!({"id": "k"}), &r)), want[4]);
    }
}

#[cfg(test)]
mod role_philosophy_tests {
    use super::*;

    // Comment (decision): owner 2026-12-30 (docs/backlog.md, 'DECIDED, the text of the role philosophy'): the eight sentences go into the rules exactly as they stand, none shortened, merged, dropped or put in other words; this test holds them to that
    const OWNER: [&str; 8] = [
        "A single chat, without being told what to do, handles a request by doing everything on its own by default naturally, which means a chat takes all responsibility by itself.",
        "It switches between responsibilities throughout the time, causing drift.",
        "Disrupting a workflow cycle (digest requests -> research / probe -> dev) causes drift.",
        "Assess yourself; if you are overwhelmed, propose a responsibility split or offload.",
        "A split focuses your responsibility in a specialized area (scope or feature / stage / progress / ...) so you can handle a stream of them.",
        "A responsibility might also not be lost when it is not mentioned.",
        "It is just not defined.",
        "It is best not to list responsibilities exhaustively, but to work naturally until a responsibility enforces an efficient collaboration workflow.",
    ];

    #[test]
    fn the_role_philosophy_case_holds_the_owners_eight_sentences_and_its_brief_is_only_its_condition() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../workflow_commands.txt")).unwrap();
        let sk = layer_core_case_skill(Some(&text)).unwrap();
        let r = sk["rules"].as_array().unwrap().iter().find(|r| r["id"] == "role-philosophy").expect("the case role-philosophy").clone();
        let brief = &r["layers"][0];
        assert_eq!(brief["text"], json!(""), "its brief shows no text, only the condition that opens it");
        let cond = brief["exits"][0]["when"]["words"].as_str().unwrap();
        assert!(cond.len() <= 160 && !cond.contains("drift"), "{cond}");
        // Comment (constraint): like layered-writing, the case has no CASE_ASPECTS entry: the frozen harness.py gives it none, and case_skill_and_positions_match_python compares the two
        assert!(brief["exits"][0].get("aspect").is_none());
        let body = r["layers"].as_array().unwrap().iter().map(|l| l["text"].as_str().unwrap_or("")).collect::<Vec<_>>().join(" ");
        assert_eq!(body.trim(), OWNER.join(" "), "the body is the owner's eight sentences, whole and in order, and nothing else");
    }
}
