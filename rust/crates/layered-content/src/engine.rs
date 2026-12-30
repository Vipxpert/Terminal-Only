// /llm_harness/rust/crates/layered-content/src/engine.rs
//! Pure, stateless layered-rule state machine: position, view, move, step, applicability, and validation.

use crate::when::{when_compound, when_eval, when_problems_with, when_signals, when_words, WHEN_KEYS};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::sync::LazyLock;

pub const LAYER_GO: &[&str] = &["next", "back", "first", "discard"];
pub const LAYER_REST_MAX: usize = 160;
pub static LAYER_TARGET_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:([\w.-]+)/)?([\w.-]+)#([\w.-]+)\n?$").unwrap());

/// Host-supplied schema rules for validating layered rules without hardcoding any host app's vocabulary.
#[derive(Clone, Debug)]
pub struct RuleSchema {
    /// Allowed signal names. When `None`, any non-empty signal string is accepted.
    pub known_signals: Option<Vec<String>>,
    /// Allowed audience names in `for` / `requires`. When `None`, any audience string is accepted.
    pub allowed_audiences: Option<Vec<String>>,
    /// Allowed aspect names on word exits. When `None`, any aspect string is accepted.
    pub allowed_aspects: Option<Vec<String>>,
    /// Max length of the resting (first-layer) text before recommending hiding details behind an exit.
    pub rest_max: usize,
}

impl Default for RuleSchema {
    fn default() -> Self {
        Self::unrestricted()
    }
}

impl RuleSchema {
    /// Accept any signal, audience, and aspect names (ideal when snapping into a new project quickly).
    pub fn unrestricted() -> Self {
        Self {
            known_signals: None,
            allowed_audiences: None,
            allowed_aspects: None,
            rest_max: LAYER_REST_MAX,
        }
    }

    pub fn is_signal_known(&self, name: &Value) -> bool {
        let Some(s) = name.as_str().filter(|s| !s.trim().is_empty()) else {
            return false;
        };
        match &self.known_signals {
            None => true,
            Some(list) => list.iter().any(|k| k == s),
        }
    }
}

/// Python-style truthiness for JSON values (matches harness.py semantics).
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// `repr()` of a JSON value.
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
                    c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                        out.push_str(&format!("\\x{:02x}", c as u32))
                    }
                    c => out.push(c),
                }
            }
            out.push(q);
            out
        }
        Value::Array(a) => format!("[{}]", a.iter().map(py_repr).collect::<Vec<_>>().join(", ")),
        Value::Object(o) => format!(
            "{{{}}}",
            o.iter()
                .map(|(k, v)| format!("{}: {}", py_repr(&json!(k)), py_repr(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// `str()` of a JSON value.
pub fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => py_repr(other),
    }
}

/// Iterate a JSON array, object keys, or string characters (`for x in (v or [])`).
pub fn py_iter(v: Option<&Value>) -> Vec<Value> {
    match v.filter(|x| truthy(x)) {
        None => Vec::new(),
        Some(Value::Array(a)) => a.clone(),
        Some(Value::String(s)) => s.chars().map(|c| json!(c.to_string())).collect(),
        Some(Value::Object(o)) => o.keys().map(|k| json!(k)).collect(),
        Some(_) => Vec::new(),
    }
}

/// Stateless precondition check for `for` (active audiences/roles) and `requires` (audience or signal / `!signal`).
pub fn applies(
    rule: &Value,
    active_audiences: &[String],
    eval_signal: &dyn Fn(&str) -> bool,
) -> bool {
    for a in py_iter(rule.get("for")) {
        let Some(a) = a.as_str().filter(|s| !s.trim().is_empty()) else { continue };
        if !active_audiences.iter().any(|x| x == a) {
            return false;
        }
    }
    for req in py_iter(rule.get("requires")) {
        let Some(req) = req.as_str().filter(|s| !s.trim().is_empty()) else { continue };
        let neg = req.starts_with('!');
        let key = if neg { &req[1..] } else { req };
        let ok = active_audiences.iter().any(|x| x == key) || eval_signal(key);
        if if !neg { !ok } else { ok } {
            return false;
        }
    }
    true
}

/// First layer's text (what a rule shows at rest before any exit fires).
pub fn rest_text(rule: &Value) -> String {
    let layers = py_iter(rule.get("layers"));
    match layers.first() {
        Some(l) if l.is_object() => l.get("text").filter(|t| truthy(t)).map_or(String::new(), py_str),
        _ => String::new(),
    }
}

/// Initial position of a layered rule: on its first layer.
pub fn pos_new(rule: &Value) -> Value {
    let first = rule["layers"][0]["id"].clone();
    json!({"at": first, "path": [first], "off": false, "sig": {}})
}

fn layer_by<'a>(layers: &'a [Value], id: &Value) -> Option<&'a Value> {
    layers.iter().find(|l| l.get("id") == Some(id))
}

/// The exits that count on layer `cur`: its own, then the rule's. On the first layer an exit of the rule back to the first layer is left out: a rule at rest shows its condition and nothing else.
fn open_exits(rule: &Value, layers: &[Value], cur: &Value) -> Vec<Value> {
    // Comment (decision): owner 2026-12-28 ("After the rule is done, it gets briefed into just conditional gate"): an unopened case still offered "the situation is handled", an exit that led nowhere
    let resting = layers.first().map_or(false, |l| l.get("id") == cur.get("id"));
    py_iter(cur.get("exits"))
        .into_iter()
        .chain(py_iter(rule.get("exits")).into_iter().filter(|e| !(resting && e["go"] == json!("first") && e.get("also").is_none())))
        .collect()
}

/// Active texts and waiting word exits for `rule` at `pos` (`None` = initial position).
pub fn view(rule: &Value, pos: Option<&Value>) -> (Vec<Value>, Vec<Value>) {
    let pos = pos.filter(|p| truthy(p)).cloned().unwrap_or_else(|| pos_new(rule));
    if pos.get("off").map_or(false, truthy) {
        return (Vec::new(), Vec::new());
    }
    let layers = rule["layers"].as_array().cloned().unwrap_or_default();
    let Some(cur) = layer_by(&layers, pos.get("at").unwrap_or(&Value::Null)) else {
        return (Vec::new(), Vec::new());
    };
    let path = match pos.get("path").filter(|p| truthy(p)) {
        Some(p) => py_iter(Some(p)),
        None => vec![pos["at"].clone()],
    };
    let earlier: Vec<&Value> = path[..path.len().saturating_sub(1)]
        .iter()
        .filter_map(|i| layer_by(&layers, i))
        .collect();
    let mut texts: Vec<Value> = earlier
        .iter()
        .filter(|l| l.get("retain").map_or(false, truthy) && l.get("text").map_or(false, truthy))
        .map(|l| l["text"].clone())
        .collect();
    if cur.get("text").map_or(false, truthy) {
        texts.push(cur["text"].clone());
    }
    let said = said_of(&pos);
    let mut words: Vec<Value> = Vec::new();
    for e in open_exits(rule, &layers, cur) {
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

/// Situations already reported by the AI on the current layer while waiting on a compound exit.
pub fn said_of(pos: &Value) -> Vec<String> {
    py_iter(pos.get("said")).iter().map(py_str).collect()
}

/// Human-readable label for a waiting word exit.
pub fn word_label(e: &Value) -> String {
    format!(
        "{}{}",
        py_str(&e["when"]["words"]),
        if e.get("said").map_or(false, truthy) { " (reported; waiting on the rest)" } else { "" }
    )
}

fn with(pos: &Value, pairs: Vec<(&str, Value)>) -> Value {
    let mut p = pos.clone();
    for (k, v) in pairs {
        p[k] = v;
    }
    p
}

/// Transition `pos` along `go`: `next`, `back`, `first`, `discard`, or a layer id.
pub fn move_to(rule: &Value, pos: &Value, go: &Value) -> Value {
    let mut pos = pos.clone();
    if let Some(o) = pos.as_object_mut() {
        o.remove("said");
    }
    let pos = &pos;
    let ids: Vec<Value> = rule["layers"]
        .as_array()
        .map_or(Vec::new(), |l| l.iter().map(|x| x["id"].clone()).collect());
    if ids.is_empty() {
        return pos.clone();
    }
    let path: Vec<Value> = match pos.get("path").filter(|p| truthy(p)) {
        Some(p) => py_iter(Some(p)),
        None => vec![pos["at"].clone()],
    };
    match go.as_str() {
        Some("discard") => return with(pos, vec![("off", json!(true))]),
        Some("first") => {
            return with(pos, vec![("at", ids[0].clone()), ("path", json!([ids[0]])), ("off", json!(false))])
        }
        Some("back") => {
            return if path.len() > 1 {
                with(
                    pos,
                    vec![
                        ("at", path[path.len() - 2].clone()),
                        ("path", json!(path[..path.len() - 1])),
                    ],
                )
            } else {
                pos.clone()
            };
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

/// Advance `rule` by one turn given active signal names `now` and optional 1-based AI `report`.
/// Returns `(new_position, fired_exit_or_none)`.
pub fn step(
    rule: &Value,
    pos: Option<&Value>,
    now: &[String],
    report: Option<&Value>,
) -> (Value, Option<Value>) {
    let report = report.filter(|r| !r.is_null());
    let mut pos = pos.filter(|p| truthy(p)).cloned().unwrap_or_else(|| pos_new(rule));
    if pos.get("off").map_or(false, truthy) {
        return (pos, None);
    }
    let layers = rule["layers"].as_array().cloned().unwrap_or_default();
    if layer_by(&layers, pos.get("at").unwrap_or(&Value::Null)).is_none() {
        pos = pos_new(rule);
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
    let holds = |e: &Value, sig: &Value, said: &[String]| {
        when_eval(&e["when"], &|s| sig.get(s).map(truthy), said) == Some(true)
    };
    let mut said = said_of(&pos);
    let mut fired: Option<Value> = None;
    if let Some(r) = report {
        let words = view(rule, Some(&pos)).1;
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
                fired = open_exits(rule, &layers, &cur)
                    .into_iter()
                    .find(|e| {
                        when_compound(&e["when"])
                            && when_words(&e["when"]).contains(&text)
                            && holds(e, &sig_now, &said)
                    });
            }
        }
    } else {
        let cur = layer_by(&layers, &pos["at"]).cloned().unwrap_or(json!({}));
        for e in open_exits(rule, &layers, &cur) {
            if e["when"].get("words").is_none()
                && holds(&e, &sig_now, &said)
                && (!holds(&e, &sig_now, &[]) || !holds(&e, &before, &[]))
            {
                fired = Some(e);
                break;
            }
        }
    }
    let mut new = match &fired {
        Some(f) => move_to(rule, &pos, &f["go"]),
        None => pos.clone(),
    };
    if report.is_none() {
        new["sig"] = sig_now;
    }
    (new, fired)
}

/// Build a standard two-layer brief/full rule driven by `conds`.
pub fn brief_rule(conds: &[String], brief: &str, full: &str) -> Value {
    json!([
        {"id": "brief", "text": brief, "exits": [{"when": {"any": conds}, "go": "next"}]},
        {"id": "full", "text": full, "exits": [{"when": {"none": conds}, "go": "first"}]}
    ])
}

/// Validate a layered rule against `schema`. Returns a list of human-readable problem strings (empty = valid).
pub fn check_rule(rule: &Value, where_label: &str, schema: &RuleSchema) -> Vec<String> {
    let mut out = Vec::new();
    let Some(obj) = rule.as_object() else {
        return vec![format!("{where_label}: rule must be a JSON object")];
    };
    let layers = obj.get("layers").and_then(Value::as_array);
    let Some(layers) = layers.filter(|l| !l.is_empty()) else {
        return vec![format!("{where_label}: rule needs a non-empty 'layers' array")];
    };
    let mut ids: Vec<String> = Vec::new();
    for (idx, l) in layers.iter().enumerate() {
        let Some(id) = l.get("id").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) else {
            out.push(format!("{where_label}: layer {} is missing a non-empty string 'id'", idx + 1));
            continue;
        };
        if ids.iter().any(|x| x == id) {
            out.push(format!("{where_label}: duplicate layer id '{id}'"));
        } else {
            ids.push(id.to_string());
        }
    }
    if let Some(allowed) = &schema.allowed_audiences {
        for a in py_iter(obj.get("for")) {
            let s = a.as_str().unwrap_or("");
            if !allowed.iter().any(|x| x == s) {
                out.push(format!("{where_label}: unknown audience '{s}' in 'for'"));
            }
        }
    }
    let known_hint = schema
        .known_signals
        .as_ref()
        .map(|s| format!("signals: {}", s.join(", ")))
        .unwrap_or_default();
    let mut check_exits = |owner_label: &str, exits: Option<&Value>| {
        for e in py_iter(exits) {
            let Some(go) = e.get("go").and_then(Value::as_str) else {
                out.push(format!("{where_label}: an exit of {owner_label} is missing 'go'"));
                continue;
            };
            if !LAYER_GO.contains(&go) && !ids.iter().any(|id| id == go) {
                out.push(format!("{where_label}: an exit of {owner_label} goes to unknown target '{go}'"));
            }
            let Some(w) = e.get("when") else {
                out.push(format!("{where_label}: an exit of {owner_label} is missing 'when'"));
                continue;
            };
            if let Some(m) = w.as_object() {
                if m.len() != 1 || !WHEN_KEYS.contains(&m.keys().next().unwrap().as_str()) {
                    out.push(format!("{where_label}: an exit of {owner_label} has invalid 'when' key"));
                    continue;
                }
            }
            for p in when_problems_with(w, &|v| schema.is_signal_known(v), &known_hint) {
                out.push(format!("{where_label}: an exit of {owner_label} {p}"));
            }
            if let Some(allowed_aspects) = &schema.allowed_aspects {
                if let Some(asp) = e.get("aspect").and_then(Value::as_str) {
                    if !allowed_aspects.iter().any(|a| a == asp) {
                        out.push(format!("{where_label}: an exit of {owner_label} has unknown aspect '{asp}'"));
                    }
                }
            }
        }
    };
    for l in layers {
        let lid = l.get("id").and_then(Value::as_str).unwrap_or("?");
        check_exits(lid, l.get("exits"));
    }
    check_exits("the rule", obj.get("exits"));
    out
}

// Comment (decision): owner 2026-12-29 ("layered content needs a variable injection", docs/specs/duty-split.md): a layer's text may name {{name}}, filled in only when it prints, so the rule itself, its hash and the layer a session stands at never change with the value
/// A layer's text with each {{name}} the host knows filled in; a name the host does not know stays as written.
pub fn fill_vars(text: &str, var: &dyn Fn(&str) -> Option<String>) -> String {
    static VAR_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\{([\w-]+)\}\}").unwrap());
    VAR_RE.replace_all(text, |c: &regex::Captures| var(&c[1]).unwrap_or_else(|| c[0].to_string())).into_owned()
}

#[cfg(test)]
mod fill_vars_tests {
    use super::fill_vars;

    #[test]
    fn known_names_are_filled_and_unknown_ones_stay() {
        let var = |n: &str| (n == "holders").then(|| "dev has /a.rs".to_string());
        assert_eq!(fill_vars("ask {{holders}}; {{other}} stays", &var), "ask dev has /a.rs; {{other}} stays");
        assert_eq!(fill_vars("no names", &var), "no names");
    }
}
