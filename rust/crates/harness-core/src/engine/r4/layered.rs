// /llm_harness/rust/crates/harness-core/src/engine/r4/layered.rs
//! harness.py L20685-20960: the layered-rule engine (README "Layered rules"): which signals a rule may wait on, whether a rule applies now, the authoring checks for rules and skills, and a rule's position, view, move and step.

use super::signals::LAYER_SIGNALS;
use super::when::{when_compound, when_eval, when_problems, when_signals, when_words, WHEN_KEYS};
use super::stubs::*;
use crate::engine::r1::truthy;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::sync::LazyLock;

pub const LAYER_AUDIENCES: &[&str] = &["chat", "agent", "git", "nogit", "campaign", "steward", "step", "nostep", "worker", "advisor", "leader"];
pub const LAYER_GO: &[&str] = &["next", "back", "first", "discard"];
pub const LAYER_ASPECTS: &[&str] = &["user-intent", "ui-design", "code-shape", "failure-pattern", "task-stage"];
// Comment (workaround): Python's $ also matches before one final newline; the regex crate's does not, so \n? comes first
pub static LAYER_TARGET_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:([\w.-]+)/)?([\w.-]+)#([\w.-]+)\n?$").unwrap());

/// repr() of a JSON value as Python prints it.
pub fn py_repr(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(b) => (if *b { "True" } else { "False" }).into(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => {
            let q = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
            let mut out = String::from(q);
            for c in s.chars() {
                match c {
                    '\\' => out.push_str("\\\\"),
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    c if c == q => {
                        out.push('\\');
                        out.push(c);
                    }
                    c if (c as u32) < 0x20 || c as u32 == 0x7f => out.push_str(&format!("\\x{:02x}", c as u32)),
                    c => out.push(c),
                }
            }
            out.push(q);
            out
        }
        Value::Array(a) => format!("[{}]", a.iter().map(py_repr).collect::<Vec<_>>().join(", ")),
        Value::Object(o) => format!("{{{}}}", o.iter().map(|(k, v)| format!("{}: {}", py_repr(&json!(k)), py_repr(v))).collect::<Vec<_>>().join(", ")),
    }
}

/// str() of a JSON value as Python prints it (%s).
pub fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => py_repr(other),
    }
}

fn get_s(v: &Value, k: &str) -> String {
    py_str(v.get(k).unwrap_or(&Value::Null))
}

/// `for x in (v or [])`: a list's items, a string's characters, a dict's keys.
fn py_iter(v: Option<&Value>) -> Vec<Value> {
    match v.filter(|x| truthy(x)) {
        None => Vec::new(),
        Some(Value::Array(a)) => a.clone(),
        Some(Value::String(s)) => s.chars().map(|c| json!(c.to_string())).collect(),
        Some(Value::Object(o)) => o.keys().map(|k| json!(k)).collect(),
        Some(other) => panic!("TypeError: '{}' object is not iterable", if other.is_number() { "int" } else { "bool" }),
    }
}

/// True for a registered signal, tag:<official tag>, or path:<glob>.
pub fn layer_signal_known(name: &Value) -> bool {
    let Some(name) = name.as_str() else { return false };
    if let Some(rest) = name.strip_prefix("path:") {
        if !rest.trim().is_empty() {
            return true;
        }
    }
    LAYER_SIGNALS.iter().any(|(n, _)| *n == name) || name.strip_prefix("tag:").map_or(false, |t| tag_registry().0.contains_key(t))
}

/// True when a layered rule's optional 'for' (mode/role) and 'requires' (role/signal/!signal) preconditions hold right now.
pub fn layer_rule_applies(rule: &Value) -> bool {
    let me = CURRENT_SESSION.lock().unwrap().clone().filter(|s| !s.is_empty());
    let reg = if me.is_some() { crate::engine::r1::load_json(&sessions_path(), json!({})) } else { json!({}) };
    let rec = me.as_ref().and_then(|m| reg.get(m)).filter(|r| r.is_object()).cloned().unwrap_or(json!({}));
    let roles: BTreeSet<String> = match &me {
        Some(m) => session_roles(&rec, Some(&reg), Some(m)).into_iter().collect(),
        None => ["worker", "advisor"].iter().map(|s| s.to_string()).collect(),
    };
    // Comment (decision): harness.py raises NameError here (GIT_MODE never defined); the port answers from the workspace git mode
    let git_mode = || -> bool { crate::engine::r1::gv(&crate::engine::r1::MODE) == "git" };
    for a in py_iter(rule.get("for")) {
        let a = a.as_str().unwrap_or("");
        if ["worker", "advisor", "leader"].contains(&a) && !roles.contains(a) {
            return false;
        }
        if a == "git" && !git_mode() {
            return false;
        }
        if a == "nogit" && git_mode() {
            return false;
        }
        if a == "agent" && !agent_mode() {
            return false;
        }
        if a == "chat" && agent_mode() {
            return false;
        }
    }
    for req in py_iter(rule.get("requires")) {
        let Some(req) = req.as_str().filter(|r| !r.trim().is_empty()) else { continue };
        let neg = req.starts_with('!');
        let key = if neg { &req[1..] } else { req };
        let ok = match key {
            "worker" | "advisor" | "leader" => roles.contains(key),
            "git" => git_mode(),
            "nogit" => !git_mode(),
            _ => !layer_signal_reason(key).is_empty(),
        };
        if if !neg { !ok } else { ok } {
            return false;
        }
    }
    true
}

pub const LAYER_REST_MAX: usize = 160;
pub const LAYER_REST_HOW: &[(&str, &str)] = &[("note", "; a note does it with ' || ': '<short brief> || <the rest>' (or a condition first: '(when: <signal>) <text>', which shows nothing until the signal holds)")];

/// What a layered rule shows while none of its exits has fired, which a chat pays for on every turn it is shown: its first layer's text (an empty waiting layer shows nothing).
pub fn layer_rest_text(rule: &Value) -> String {
    let layers = py_iter(rule.get("layers"));
    match layers.first() {
        Some(l) if l.is_object() => l.get("text").filter(|t| truthy(t)).map_or(String::new(), py_str),
        _ => String::new(),
    }
}

/// The one authoring check every layered kind shares (a note, a skill's rule, any rule a package brings): the text shown before anything opens it stays short, and the rest goes behind an exit. -> [problem] or [].
pub fn layer_rest_problem(rule: &Value, r#where: &str) -> Vec<String> {
    // Comment (decision): owner 2026-12-14, after a Gemini chat wrote long flat notes past the layered standard: the rule is enforced where any layered thing is written, not taught in the always-on rules, and the template is printed only when a write fails it; standing rules (sized by briefs and compaction) and knowledge (its footers print only the id) are left out
    let kind = rule.get("kind").and_then(Value::as_str).unwrap_or("");
    if rule.get("kind").map_or(false, |k| *k == json!("rule") || *k == json!("knowledge")) {
        return Vec::new();
    }
    let n = layer_rest_text(rule).chars().count();
    if n <= LAYER_REST_MAX {
        return Vec::new();
    }
    let how = LAYER_REST_HOW.iter().find(|(k, _)| *k == kind && rule.get("kind").map_or(false, Value::is_string)).map_or("", |(_, h)| h);
    vec![format!("{}{}: the text shown before anything opens it is {} characters (at most {}): put a short first layer (what it is for, or when it matters) and the rest behind its exit{}", r#where, get_s(rule, "id"), n, LAYER_REST_MAX, how)]
}

fn exit_gos(exits: Option<&Value>) -> Vec<Value> {
    py_iter(exits).iter().map(|e| e["go"].clone()).collect()
}

/// What is wrong with one layered rule before anything uses it: an id, layers with unique ids, each exit with exactly one condition (any or none of registered signals, or words) and a destination that exists, no next from the last layer, every layer reachable from the first, and a way back out (back, first or discard) from every deeper layer. -> [problems].
pub fn layer_rule_check(rule: &Value, r#where: &str) -> Vec<String> {
    let Some(id) = rule.get("id").and_then(Value::as_str).filter(|i| !i.trim().is_empty() && rule.is_object()) else {
        return vec![format!("{}a rule has no id", r#where)];
    };
    let at = format!("{}{}", r#where, id);
    let layers = match rule.get("layers") {
        Some(Value::Array(l)) if !l.is_empty() && l.iter().all(Value::is_object) => l.clone(),
        _ => return vec![format!("{}: a rule needs a list of layers", at)],
    };
    let mut probs: Vec<String> = Vec::new();
    let mut ids: Vec<Value> = Vec::new();
    for (n, ly) in layers.iter().enumerate() {
        let lid = ly.get("id").cloned().unwrap_or(Value::Null);
        if !lid.as_str().map_or(false, |s| !s.trim().is_empty()) {
            probs.push(format!("{}: layer {} has no id", at, n + 1));
        } else if ids.contains(&lid) || LAYER_GO.contains(&lid.as_str().unwrap()) {
            probs.push(format!("{}: layer id {} is used twice or is one of {}", at, py_str(&lid), LAYER_GO.join(", ")));
        }
        ids.push(lid.clone());
        if !ly.get("text").map_or(true, Value::is_string) {
            probs.push(format!("{}: the text of layer {} is not a string", at, py_str(&lid)));
        }
        if !ly.get("retain").map_or(true, Value::is_boolean) {
            probs.push(format!("{}: retain of layer {} is not true or false", at, py_str(&lid)));
        }
    }
    for a in py_iter(rule.get("for")) {
        if !a.as_str().map_or(false, |s| LAYER_AUDIENCES.contains(&s)) {
            probs.push(format!("{}: for {} is not one of {}", at, py_str(&a), LAYER_AUDIENCES.join(", ")));
        }
    }
    if let Some(reqs) = rule.get("requires").filter(|r| !r.is_null()) {
        match reqs.as_array() {
            None => probs.push(format!("{}: requires must be a list of signals or roles", at)),
            Some(reqs) => {
                for req in reqs {
                    let rk = match req.as_str() {
                        Some(s) if s.starts_with('!') => json!(&s[1..]),
                        _ => req.clone(),
                    };
                    if !rk.as_str().map_or(false, |k| ["worker", "advisor", "leader", "git", "nogit"].contains(&k) || layer_signal_known(&rk)) {
                        probs.push(format!("{}: requires {} is neither a role/mode nor a registered signal", at, py_repr(req)));
                    }
                }
            }
        }
    }
    let mut owners: Vec<(String, Option<Value>)> = layers.iter().map(|ly| (format!("layer {}", get_s(ly, "id")), ly.get("exits").cloned())).collect();
    owners.push(("the whole rule".into(), rule.get("exits").cloned()));
    let mut sorted_sigs: Vec<&str> = LAYER_SIGNALS.iter().map(|(n, _)| *n).collect();
    sorted_sigs.sort();
    for (owner, exits) in owners {
        let Some(exits) = exits.filter(|e| !e.is_null()) else { continue };
        let Some(exits) = exits.as_array().cloned() else {
            probs.push(format!("{}: the exits of {} are not a list", at, owner));
            continue;
        };
        for e in &exits {
            let w = e.get("when").filter(|_| e.is_object());
            let one = w.and_then(Value::as_object).filter(|m| m.len() == 1 && WHEN_KEYS.contains(&m.keys().next().unwrap().as_str()));
            let Some(w) = one else {
                probs.push(format!("{}: an exit of {} needs exactly one of when.any or when.none (a list of signals) or when.words, or a combination of them with when.all, when.xor or when.not", at, owner));
                continue;
            };
            let (k, v) = w.iter().next().unwrap();
            if when_compound(&e["when"]) {
                probs.extend(when_problems(&e["when"]).into_iter().map(|p| format!("{}: an exit of {} {}", at, owner, p)));
            } else if k == "words" {
                if !v.as_str().map_or(false, |s| !s.trim().is_empty()) {
                    probs.push(format!("{}: an exit of {} has empty words", at, owner));
                }
            } else if !v.as_array().map_or(false, |a| !a.is_empty()) {
                probs.push(format!("{}: an exit of {} lists no signals", at, owner));
            } else {
                for s in v.as_array().unwrap() {
                    if !layer_signal_known(s) {
                        probs.push(format!("{}: an exit of {} waits for the signal {}, which the code never sends (signals: {}, or tag:<official tag>)", at, owner, py_str(s), sorted_sigs.join(", ")));
                    }
                }
            }
            if let Some(aspect) = e.get("aspect").filter(|a| !a.is_null()) {
                if when_words(&e["when"]).is_empty() {
                    probs.push(format!("{}: an exit of {} sets aspect on a non-word exit", at, owner));
                } else if !aspect.as_str().map_or(false, |a| LAYER_ASPECTS.contains(&a)) {
                    probs.push(format!("{}: aspect {} is not one of the official aspects ({})", at, py_repr(aspect), LAYER_ASPECTS.join(", ")));
                }
            }
            if let Some(also) = e.get("also").filter(|a| !a.is_null()) {
                if !also.as_array().map_or(false, |a| a.iter().all(|t| t.as_str().map_or(false, |s| LAYER_TARGET_RE.is_match(s)))) {
                    probs.push(format!("{}: also on {} must be a list of '<rule>#<layer>' or '<skill>/<rule>#<layer>' targets", at, owner));
                }
            }
            let go = e.get("go").cloned().unwrap_or(Value::Null);
            if !go.as_str().map_or(false, |g| LAYER_GO.contains(&g)) && !ids.contains(&go) {
                probs.push(format!("{}: an exit of {} goes to {}, which is neither {} nor a layer of this rule", at, owner, py_str(&go), LAYER_GO.join(", ")));
            } else if go == json!("next") && owner == format!("layer {}", py_str(ids.last().unwrap())) {
                probs.push(format!("{}: the last layer {} has an exit to next, which goes nowhere", at, py_str(ids.last().unwrap())));
            }
        }
    }
    if !probs.is_empty() {
        return probs;
    }
    let rule_gos = exit_gos(rule.get("exits"));
    let targets = |i: usize| -> Vec<usize> {
        let mut out = Vec::new();
        for g in exit_gos(layers[i].get("exits")).iter().chain(rule_gos.iter()) {
            if *g == json!("next") && i + 1 < ids.len() {
                out.push(i + 1);
            } else if let Some(j) = ids.iter().position(|x| x == g) {
                out.push(j);
            }
        }
        out
    };
    let (mut reach, mut todo) = (BTreeSet::new(), vec![0usize]);
    while let Some(i) = todo.pop() {
        if reach.insert(i) {
            todo.extend(targets(i));
        }
    }
    for i in 0..ids.len() {
        if !reach.contains(&i) {
            probs.push(format!("{}: layer {} cannot be reached from the first layer", at, py_str(&ids[i])));
        }
    }
    let outs = |g: &Value| ["back", "first", "discard"].iter().any(|o| *g == json!(o));
    let mut out: BTreeSet<usize> = (0..ids.len()).filter(|&i| i == 0 || exit_gos(layers[i].get("exits")).iter().chain(rule_gos.iter()).any(outs)).collect();
    let mut grew = true;
    while grew {
        grew = false;
        for i in 0..ids.len() {
            if !out.contains(&i) && targets(i).iter().any(|t| out.contains(t)) {
                out.insert(i);
                grew = true;
            }
        }
    }
    for i in &reach {
        if !out.contains(i) {
            probs.push(format!("{}: layer {} has no way back out (no exit to back, first or discard, on it, on a layer it leads to, or on the whole rule)", at, py_str(&ids[*i])));
        }
    }
    probs
}

/// What is wrong with a layered skill: an id, a list of rules with unique ids, each rule as layer_rule_check sees it, plus two-tier validation of fan-out 'also' targets (hard-fail on same-skill, core, and installed external targets; warn on not-yet-installed external skills). -> [problems].
pub fn layer_skill_check(skill: &Value, known_skills: Option<&Value>, mut warnings_out: Option<&mut Vec<String>>) -> Vec<String> {
    let Some(sid) = skill.get("id").and_then(Value::as_str).filter(|s| !s.trim().is_empty() && skill.is_object()) else {
        return vec!["a layered skill has no id".into()];
    };
    let Some(rules) = skill.get("rules").and_then(Value::as_array) else {
        return vec![format!("{}: a layered skill needs a list of rules", sid)];
    };
    let (mut probs, mut seen): (Vec<String>, Vec<Value>) = (Vec::new(), Vec::new());
    let mut by_rule: Vec<(String, Vec<Value>)> = Vec::new();
    let layer_ids = |r: &Value| -> Vec<Value> { py_iter(r.get("layers")).iter().filter(|l| l.is_object()).map(|l| l.get("id").cloned().unwrap_or(Value::Null)).collect() };
    for r in rules {
        let rid = if r.is_object() { r.get("id").cloned().unwrap_or(Value::Null) } else { Value::Null };
        if seen.contains(&rid) {
            probs.push(format!("{}/{}: two rules have this id", sid, py_str(&rid)));
        } else {
            seen.push(rid.clone());
        }
        if let (true, Some(rs)) = (r.is_object(), rid.as_str()) {
            let lids = layer_ids(r);
            match by_rule.iter_mut().find(|b| b.0 == rs) {
                Some(b) => b.1 = lids,
                None => by_rule.push((rs.to_string(), lids)),
            }
        }
        probs.extend(layer_rule_check(r, &format!("{}/", sid)));
        if r.is_object() {
            probs.extend(layer_rest_problem(r, &format!("{}/", sid)));
        }
    }
    if !probs.is_empty() {
        return probs;
    }
    let case_names = || -> BTreeSet<String> { l1_cases(None).into_iter().map(|c| c.0).collect() };
    let core_cases = if known_skills.is_some() || warnings_out.is_some() { Some(case_names()) } else { None };
    for r in rules.iter().filter(|r| r.is_object()) {
        let mut all_exits: Vec<Value> = py_iter(r.get("layers")).iter().filter(|l| l.is_object()).flat_map(|l| py_iter(l.get("exits"))).collect();
        all_exits.extend(py_iter(r.get("exits")));
        let rid = get_s(r, "id");
        for e in &all_exits {
            for tgt in if e.is_object() { py_iter(e.get("also")) } else { Vec::new() } {
                let Some(t) = tgt.as_str() else { continue };
                let Some(m) = LAYER_TARGET_RE.captures(t) else { continue };
                let tskill = m.get(1).map(|x| x.as_str()).filter(|s| !s.is_empty());
                let (trule, tlayer) = (&m[2], json!(&m[3]));
                if tskill.map_or(true, |s| s == sid) {
                    if !by_rule.iter().any(|b| b.0 == trule && b.1.contains(&tlayer)) {
                        probs.push(format!("{}/{}: fan-out target {} does not exist in skill {}", sid, rid, t, sid));
                    }
                } else if tskill == Some("core") {
                    let cases = core_cases.clone().unwrap_or_else(case_names);
                    if !cases.contains(trule) || tlayer != json!("open") {
                        probs.push(format!("{}/{}: core fan-out target {} is not a known core case (<name>#open)", sid, rid, t));
                    }
                } else if let Some(ks) = known_skills {
                    let tsk = tskill.unwrap();
                    match ks.get(tsk.to_lowercase()).filter(|x| !x.is_null()) {
                        None => {
                            if let Some(w) = warnings_out.as_deref_mut() {
                                w.push(format!("warning: {}/{} fan-out target {} references skill '{}', which is not installed locally yet", sid, rid, t, tsk));
                            }
                        }
                        Some(ext) => {
                            let ext_rules: Vec<(Value, Vec<Value>)> = py_iter(ext.get("rules")).iter().filter(|er| er.is_object()).map(|er| (er.get("id").cloned().unwrap_or(Value::Null), layer_ids(er))).collect();
                            let found = ext_rules.iter().rev().find(|(k, _)| *k == json!(trule));
                            if !found.map_or(false, |(_, l)| l.contains(&tlayer)) {
                                probs.push(format!("{}/{}: fan-out target {} does not exist in installed skill {}", sid, rid, t, tsk));
                            }
                        }
                    }
                }
            }
        }
    }
    probs
}

/// Where a rule stands when a session first meets it: its first layer.
pub fn layer_pos_new(rule: &Value) -> Value {
    let first = rule["layers"][0]["id"].clone();
    json!({"at": first, "path": [first], "off": false, "sig": {}})
}

fn layer_by<'a>(layers: &'a [Value], id: &Value) -> Option<&'a Value> {
    layers.iter().rev().find(|l| l["id"] == *id)
}

/// What the AI sees of a rule at pos: ([the texts of the retained layers on its path, then the current layer's text], [the word exits it may report: the current layer's, then the whole rule's]). A discarded rule shows nothing.
pub fn layer_view(rule: &Value, pos: Option<&Value>) -> (Vec<Value>, Vec<Value>) {
    let pos = pos.filter(|p| truthy(p)).cloned().unwrap_or_else(|| layer_pos_new(rule));
    if pos.get("off").map_or(false, truthy) {
        return (Vec::new(), Vec::new());
    }
    let layers = rule["layers"].as_array().cloned().unwrap_or_default();
    let cur = layer_by(&layers, pos.get("at").unwrap_or(&Value::Null)).filter(|c| truthy(c)).unwrap_or(&layers[0]);
    let path: Vec<Value> = py_iter(pos.get("path")).into_iter().filter(|p| layer_by(&layers, p).is_some()).collect();
    let mut texts: Vec<Value> = path[..path.len().saturating_sub(1)].iter().map(|p| layer_by(&layers, p).unwrap()).filter(|l| l.get("retain").map_or(false, truthy) && l.get("text").map_or(false, truthy)).map(|l| l["text"].clone()).collect();
    if cur.get("text").map_or(false, truthy) {
        texts.push(cur["text"].clone());
    }
    let said = said_of(&pos);
    let mut words: Vec<Value> = Vec::new();
    for e in py_iter(cur.get("exits")).into_iter().chain(py_iter(rule.get("exits"))) {
        if e["when"].get("words").is_some() {
            words.push(e);
            continue;
        }
        if !when_compound(&e["when"]) {
            continue;
        }
        for t in when_words(&e["when"]) {
            if words.iter().any(|x| x.get("exit").is_some() && x["when"]["words"] == json!(t)) {
                continue;
            }
            let mut entry = e.clone();
            entry["said"] = json!(said.contains(&t));
            entry["when"] = json!({"words": t});
            entry["exit"] = e.clone();
            words.push(entry);
        }
    }
    (texts, words)
}

/// The situations the chat reported on this layer for exits that also wait for something else.
pub fn said_of(pos: &Value) -> Vec<String> {
    py_iter(pos.get("said")).iter().map(py_str).collect()
}

/// A word exit as the chat reads it: a report already taken keeps its number, so the numbers never shift while the exit waits.
pub fn layer_word_label(e: &Value) -> String {
    format!("{}{}", py_str(&e["when"]["words"]), if e.get("said").map_or(false, truthy) { " (reported; waiting on the rest)" } else { "" })
}

fn with(pos: &Value, pairs: Vec<(&str, Value)>) -> Value {
    let mut p = pos.clone();
    for (k, v) in pairs {
        p[k] = v;
    }
    p
}

/// pos after an exit to go: next (the following layer), back (the layer visited before this one), first (a full reset, retained layers included), discard (off for the session) or a layer's id (a layer already on the path cuts the path back to it).
pub fn layer_move(rule: &Value, pos: &Value, go: &Value) -> Value {
    // Comment (invariant): what the chat reported belongs to the layer it was read on, so every move, even one that ends where it began, forgets it; a kept report would fire the same exit again each turn
    let mut pos = pos.clone();
    if let Some(o) = pos.as_object_mut() {
        o.remove("said");
    }
    let pos = &pos;
    let ids: Vec<Value> = rule["layers"].as_array().map_or(Vec::new(), |l| l.iter().map(|x| x["id"].clone()).collect());
    let path: Vec<Value> = match pos.get("path").filter(|p| truthy(p)) {
        Some(p) => py_iter(Some(p)),
        None => vec![pos["at"].clone()],
    };
    match go.as_str() {
        Some("discard") => return with(pos, vec![("off", json!(true))]),
        Some("first") => return with(pos, vec![("at", ids[0].clone()), ("path", json!([ids[0]])), ("off", json!(false))]),
        Some("back") => {
            return if path.len() > 1 { with(pos, vec![("at", path[path.len() - 2].clone()), ("path", json!(path[..path.len() - 1]))]) } else { pos.clone() };
        }
        _ => {}
    }
    let mut go = go.clone();
    if go == json!("next") {
        let i = ids.iter().position(|x| *x == pos["at"]).unwrap_or(0);
        if i + 1 >= ids.len() {
            return pos.clone();
        }
        go = ids[i + 1].clone();
    }
    if !ids.contains(&go) {
        return pos.clone();
    }
    let new_path = match path.iter().position(|p| *p == go) {
        Some(j) => path[..=j].to_vec(),
        None => [path.clone(), vec![go.clone()]].concat(),
    };
    with(pos, vec![("at", go), ("path", json!(new_path))])
}

/// One turn of a layered rule: with report (the number, from 1, of a word exit layer_view lists) that exit moves it; otherwise the first signal exit, of the current layer and then of the whole rule, whose condition holds now and did not at the rule's last turn (so an exit fires once each time its condition becomes true, and two exits on one signal never loop). At most one move; a discarded rule stays discarded for the session. -> (new position, the exit that fired or None).
pub fn layer_step(rule: &Value, pos: Option<&Value>, now: &[String], report: Option<&Value>) -> (Value, Option<Value>) {
    let report = report.filter(|r| !r.is_null());
    let mut pos = pos.filter(|p| truthy(p)).cloned().unwrap_or_else(|| layer_pos_new(rule));
    if pos.get("off").map_or(false, truthy) {
        return (pos, None);
    }
    let layers = rule["layers"].as_array().cloned().unwrap_or_default();
    if layer_by(&layers, pos.get("at").unwrap_or(&Value::Null)).is_none() {
        pos = layer_pos_new(rule);
    }
    let mut names: BTreeSet<String> = BTreeSet::new();
    for owner in layers.iter().chain(std::iter::once(rule)) {
        for e in py_iter(owner.get("exits")) {
            names.extend(when_signals(&e["when"]));
        }
    }
    let sig_now: Map<String, Value> = names.iter().map(|s| (s.clone(), json!(now.contains(s)))).collect();
    let sig_now = Value::Object(sig_now);
    let before = pos.get("sig").filter(|s| truthy(s)).cloned().unwrap_or(json!({}));
    let holds = |e: &Value, sig: &Value, said: &[String]| when_eval(&e["when"], &|s| sig.get(s).map(truthy), said) == Some(true);
    let mut said = said_of(&pos);
    let mut fired: Option<Value> = None;
    if let Some(r) = report {
        let words = layer_view(rule, Some(&pos)).1;
        let n = match r {
            Value::Bool(b) => Some(*b as i64),
            Value::Number(n) => n.as_i64(),
            _ => None,
        };
        if let Some(n) = n.filter(|&n| n >= 1 && n as usize <= words.len()) {
            let w = &words[n as usize - 1];
            if w.get("exit").is_none() {
                fired = Some(w.clone());
            } else {
                let text = py_str(&w["when"]["words"]);
                if !said.contains(&text) {
                    said.push(text.clone());
                    pos["said"] = json!(said);
                }
                let cur = layer_by(&layers, &pos["at"]).cloned().unwrap_or(json!({}));
                fired = py_iter(cur.get("exits")).into_iter().chain(py_iter(rule.get("exits"))).find(|e| when_compound(&e["when"]) && when_words(&e["when"]).contains(&text) && holds(e, &sig_now, &said));
            }
        }
    } else {
        let cur = layer_by(&layers, &pos["at"]).cloned().unwrap_or(json!({}));
        for e in py_iter(cur.get("exits")).into_iter().chain(py_iter(rule.get("exits"))) {
            // Comment (decision): an exit that holds only thanks to a report fires whenever its signals agree, not only when they change: a commit in the reporting script itself can make them true again between two looks, and the move forgets the report, so it still fires once
            if e["when"].get("words").is_none() && holds(&e, &sig_now, &said) && (!holds(&e, &sig_now, &[]) || !holds(&e, &before, &[])) {
                fired = Some(e);
                break;
            }
        }
    }
    let mut new = match &fired {
        Some(f) => layer_move(rule, &pos, &f["go"]),
        None => pos.clone(),
    };
    if report.is_none() {
        new["sig"] = sig_now;
    }
    (new, fired)
}

/// A standing rule with a brief as two layers, shared by the export and the rules print: the brief, whose exit on any of its signals opens the full rule, and the full rule, whose exit once none of them holds goes back to the brief.
pub fn layer_brief_rule(conds: &[String], brief: &str, full: &str) -> Value {
    json!([{"id": "brief", "text": brief, "exits": [{"when": {"any": conds}, "go": "next"}]}, {"id": "full", "text": full, "exits": [{"when": {"none": conds}, "go": "first"}]}])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    #[test]
    fn layered_engine_matches_python() {
        let r1 = json!({"id": "r", "layers": [{"id": "a", "text": "x", "exits": [{"when": {"any": ["dirty"]}, "go": "next"}]}, {"id": "b", "text": "y", "retain": true, "exits": [{"when": {"none": ["dirty"]}, "go": "first"}, {"when": {"words": "done"}, "go": "discard", "aspect": "task-stage"}]}, {"id": "c", "text": "z", "exits": [{"when": {"words": "up"}, "go": "back"}]}], "exits": [{"when": {"words": "deeper"}, "go": "c"}]});
        let rules = json!([r1,
            {"id": "r2", "for": ["chat", "bogus"], "requires": ["!dirty", "nope", 5], "layers": [{"id": "a", "exits": [{"when": {"any": []}, "go": "zz"}, {"when": {"words": " "}, "go": "next", "aspect": "x"}, {"when": {"any": ["x"], "none": ["y"]}, "go": "next"}]}, {"id": "a", "text": 5, "retain": "no"}], "exits": "bad"},
            {"id": "r3", "layers": [{"id": "a"}, {"id": "b", "exits": [{"when": {"words": "w"}, "go": "c"}]}, {"id": "c", "exits": [{"when": {"words": "v"}, "go": "b"}]}]},
            {"id": "r4", "layers": [{"id": "a", "exits": [{"when": {"words": "go"}, "go": "next"}]}, {"id": "b", "exits": [{"when": {"words": "c"}, "go": "c"}]}, {"id": "c", "exits": [{"when": {"words": "also"}, "go": "b", "also": ["x#y", "bad target"]}, {"when": {"any": ["dirty"]}, "go": "next"}]}]},
            {"id": "r5", "layers": [{"id": "a", "exits": [{"when": {"words": "go"}, "go": "next"}]}, {"id": "b", "exits": [{"when": {"words": "c"}, "go": "c"}]}, {"id": "c", "exits": [{"when": {"words": "also"}, "go": "b", "also": ["s/r#l"]}]}]},
            "str", {"id": " "}, {"id": "x", "layers": []}, {"id": "x", "layers": [{"id": "next"}, null]},
            {"id": "n", "kind": "note", "layers": [{"id": "a", "text": "x".repeat(200)}]}, {"id": "k", "kind": "rule", "layers": [{"id": "a", "text": "x".repeat(200)}]}]);
        let skills = json!([{"id": "s", "rules": [r1, r1, "x"]}, {"rules": []}, {"id": "s", "rules": {}},
            {"id": "s2", "rules": [{"id": "q", "layers": [{"id": "a", "exits": [{"when": {"words": "w"}, "go": "next", "also": ["q#b", "s2/q#zz", "other/q#a"]}]}, {"id": "b", "exits": [{"when": {"words": "x"}, "go": "first"}]}]}]}]);
        let d = json!({"rules": rules, "skills": skills, "mrule": r1, "mpos": {"at": "b", "path": ["a", "b"], "off": false, "sig": {}},
            "gos": ["next", "back", "first", "discard", "a", "c", "zz", null], "srule": r1,
            "vpos": [null, {"at": "c", "path": ["a", "b", "c"]}, {"at": "q", "path": ["q"]}, {"at": "b", "off": true}],
            "steps": [[[], null], [["dirty"], null], [["dirty"], null], [["dirty"], 2], [["dirty"], 9], [[], null], [["dirty"], null], [[], 1], [[], 1], [["dirty"], null]]});
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let py = format!("import sys, json; sys.path.insert(0, {:?}); import harness as h\nd = json.load(sys.stdin)\nout = {{'check': [h.layer_rule_check(r, 'w/') for r in d['rules']], 'rest': [h.layer_rest_problem(r) for r in d['rules'] if isinstance(r, dict)], 'skill': [h.layer_skill_check(s) for s in d['skills']], 'move': [h.layer_move(d['mrule'], d['mpos'], g) for g in d['gos']], 'view': [list(h.layer_view(d['srule'], p)) for p in d['vpos']], 'brief': h.layer_brief_rule(['a', 'b'], 'B', 'F')}}\nsteps, pos = [], None\nfor now, rep in d['steps']:\n    pos, fired = h.layer_step(d['srule'], pos, now, rep); steps.append([pos, fired])\nout['steps'] = steps\nprint(json.dumps(out))", root);
        let Ok(mut child) = Command::new("python3").arg("-c").arg(&py).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else { return };
        child.stdin.take().unwrap().write_all(d.to_string().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let arr = |k: &str| d[k].as_array().unwrap().clone();
        // Comment (constraint): harness.py is frozen (N035) and knows no combined conditions, so the words that name them are taken out before the comparison
        let more = ", or a combination of them with when.all, when.xor or when.not";
        assert_eq!(json!(arr("rules").iter().map(|r| layer_rule_check(r, "w/").iter().map(|p| p.replace(more, "")).collect::<Vec<_>>()).collect::<Vec<_>>()), want["check"], "check");
        assert_eq!(json!(arr("rules").iter().filter(|r| r.is_object()).map(|r| layer_rest_problem(r, "")).collect::<Vec<_>>()), want["rest"], "rest");
        assert_eq!(json!(arr("skills").iter().map(|s| layer_skill_check(s, None, None)).collect::<Vec<_>>()), want["skill"], "skill");
        assert_eq!(json!(arr("gos").iter().map(|g| layer_move(&d["mrule"], &d["mpos"], g)).collect::<Vec<_>>()), want["move"], "move");
        assert_eq!(json!(arr("vpos").iter().map(|p| { let (t, w) = layer_view(&d["srule"], Some(p)); json!([t, w]) }).collect::<Vec<_>>()), want["view"], "view");
        assert_eq!(layer_brief_rule(&["a".into(), "b".into()], "B", "F"), want["brief"], "brief");
        let (mut steps, mut pos): (Vec<Value>, Option<Value>) = (Vec::new(), None);
        for st in arr("steps") {
            let now: Vec<String> = st[0].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
            let (p, f) = layer_step(&d["srule"], pos.as_ref(), &now, Some(&st[1]));
            steps.push(json!([p, f]));
            pos = Some(p);
        }
        assert_eq!(json!(steps), want["steps"], "steps");
    }
}
