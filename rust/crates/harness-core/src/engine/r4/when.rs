// /llm_harness/rust/crates/harness-core/src/engine/r4/when.rs
//! RUST-ONLY: the condition of a layered rule's exit. The plain forms are harness.py's: {"any": [signals]}, {"none": [signals]}, {"words": "<a situation the AI reports>"}. all, any, none, xor (exactly one holds) and not may also combine signals, words and one more list, so an AI report can wait for what the code checks.

use super::layered::{layer_signal_known, py_str};
use super::signals::LAYER_SIGNALS;
use serde_json::Value;

pub const WHEN_KEYS: &[&str] = &["any", "none", "words", "all", "xor", "not"];
const WHEN_LISTS: usize = 2;

fn node(w: &Value) -> Option<(&str, &Value)> {
    w.as_object().filter(|m| m.len() == 1).and_then(|m| m.iter().next()).map(|(k, v)| (k.as_str(), v))
}

fn items(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// False for the plain forms harness.py knows.
pub fn when_compound(w: &Value) -> bool {
    match node(w) {
        Some(("words", _)) => false,
        Some(("any" | "none", v)) => items(v).iter().any(Value::is_object),
        _ => true,
    }
}

fn leaves(w: &Value, signals: &mut Vec<String>, words: &mut Vec<String>) {
    match (w.as_str(), node(w)) {
        (Some(s), _) => signals.push(s.to_string()),
        (_, Some(("words", v))) => words.push(py_str(v)),
        (_, Some(("not", v))) => leaves(v, signals, words),
        (_, Some((_, v))) => items(v).iter().for_each(|x| leaves(x, signals, words)),
        _ => {}
    }
}

pub fn when_signals(w: &Value) -> Vec<String> {
    let (mut s, mut t) = (Vec::new(), Vec::new());
    leaves(w, &mut s, &mut t);
    s
}

pub fn when_words(w: &Value) -> Vec<String> {
    let (mut s, mut t) = (Vec::new(), Vec::new());
    leaves(w, &mut s, &mut t);
    t
}

/// Whether the condition holds; None while a signal it depends on was never looked at (sig answers None), so nothing counts as "held before" on a rule's first turn.
pub fn when_eval(w: &Value, sig: &dyn Fn(&str) -> Option<bool>, said: &[String]) -> Option<bool> {
    if let Some(s) = w.as_str() {
        return sig(s);
    }
    let (k, v) = node(w)?;
    if k == "words" {
        return Some(said.contains(&py_str(v)));
    }
    if k == "not" {
        return when_eval(v, sig, said).map(|b| !b);
    }
    let vals: Vec<Option<bool>> = items(v).iter().map(|x| when_eval(x, sig, said)).collect();
    let yes = vals.iter().filter(|x| **x == Some(true)).count();
    let unknown = vals.contains(&None);
    let any = if yes > 0 { Some(true) } else if unknown { None } else { Some(false) };
    match k {
        "any" => any,
        "none" => any.map(|b| !b),
        "all" => if vals.contains(&Some(false)) { Some(false) } else if unknown { None } else { Some(true) },
        "xor" => if yes > 1 { Some(false) } else if unknown { None } else { Some(yes == 1) },
        _ => None,
    }
}

/// The condition for a person to read.
pub fn when_text(w: &Value) -> String {
    let Some((k, v)) = node(w) else { return py_str(w) };
    let part = |x: &Value| if node(x).map_or(false, |(k, v)| ["all", "any"].contains(&k) && items(v).len() > 1) { format!("({})", when_text(x)) } else { when_text(x) };
    let join = |sep: &str| items(v).iter().map(part).collect::<Vec<_>>().join(sep);
    match k {
        "words" => format!("\"{}\"", py_str(v)),
        "not" => format!("not {}", part(v)),
        "all" => join(" and "),
        "any" => join(" or "),
        "xor" => format!("exactly one of ({})", join(", ")),
        _ => format!("none of ({})", join(", ")),
    }
}

/// What still has to change for the condition to become want ('' when it already is): each open part with its value now.
pub fn when_open(w: &Value, want: bool, sig: &dyn Fn(&str) -> Option<bool>, said: &[String]) -> String {
    if when_eval(w, sig, said) == Some(want) {
        return String::new();
    }
    if let Some(s) = w.as_str() {
        return format!("signal({})={}", s, !want);
    }
    let Some((k, v)) = node(w) else { return String::new() };
    let join = |to: bool, sep: &str| {
        let parts: Vec<String> = items(v).iter().map(|x| when_open(x, to, sig, said)).filter(|t| !t.is_empty()).collect();
        let many = parts.len() > 1;
        parts.into_iter().map(|t| if many && sep == " and " && t.contains(" or ") { format!("({t})") } else { t }).collect::<Vec<_>>().join(sep)
    };
    match (k, want) {
        ("words", _) => format!("\"{}\"{}", py_str(v), if want { " not reported" } else { " reported" }),
        ("not", _) => when_open(v, !want, sig, said),
        ("all", true) => join(true, " and "),
        ("any", false) | ("none", true) => join(false, " and "),
        ("any", true) | ("none", false) => join(true, " or "),
        ("all", false) => join(false, " or "),
        _ => format!("{}={}", when_text(w), !want),
    }
}

/// What is wrong with a combined condition, each worded to follow "an exit of <layer>".
pub fn when_problems(w: &Value) -> Vec<String> {
    let mut out = Vec::new();
    part_problems(w, WHEN_LISTS, &mut out);
    if out.is_empty() && when_signals(w).is_empty() && when_eval(w, &|_| None, &[]) == Some(true) {
        out.push("holds before anything was reported, so it could never fire".into());
    }
    out
}

fn part_problems(w: &Value, lists: usize, out: &mut Vec<String>) {
    if w.is_string() {
        if !layer_signal_known(w) {
            let mut known: Vec<&str> = LAYER_SIGNALS.iter().map(|(n, _)| *n).collect();
            known.sort();
            out.push(format!("waits for the signal {}, which the code never sends (signals: {}, or tag:<official tag>)", py_str(w), known.join(", ")));
        }
        return;
    }
    match node(w) {
        Some(("words", v)) => {
            if !v.as_str().map_or(false, |s| !s.trim().is_empty()) {
                out.push("has empty words".into());
            }
        }
        Some(("not", v)) => {
            if matches!(node(v), Some(("not", _))) {
                out.push("puts not inside not".into());
            } else {
                part_problems(v, lists, out);
            }
        }
        Some((k, v)) if WHEN_KEYS.contains(&k) => {
            if items(v).len() < if k == "xor" { 2 } else { 1 } {
                out.push(format!("needs a list of {} in {}", if k == "xor" { "two or more conditions" } else { "conditions" }, k));
            } else if lists == 0 {
                out.push(format!("nests its lists more than {} deep: split the rule instead", WHEN_LISTS));
            } else {
                items(v).iter().for_each(|x| part_problems(x, lists - 1, out));
            }
        }
        _ => out.push(format!("holds a part that is neither a signal nor exactly one of {}", WHEN_KEYS.join(", "))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn eval(w: &Value, on: &[&str], said: &[&str]) -> Option<bool> {
        let said: Vec<String> = said.iter().map(|s| s.to_string()).collect();
        when_eval(w, &|s| Some(on.contains(&s)), &said)
    }

    #[test]
    fn truth_tables() {
        let rows = [("all", [false, false, true]), ("any", [false, true, true]), ("none", [true, false, false]), ("xor", [false, true, false])];
        for (k, want) in rows {
            let w = json!({k: ["dirty", "failed"]});
            for (on, want) in [vec![], vec!["dirty"], vec!["dirty", "failed"]].iter().zip(want) {
                assert_eq!(eval(&w, on, &[]), Some(want), "{k} {on:?}");
            }
        }
        assert_eq!(when_eval(&json!({"none": ["dirty"]}), &|_| None, &[]), None, "a signal never looked at decides nothing");
        assert_eq!(when_eval(&json!({"any": [{"words": "x"}, "dirty"]}), &|_| None, &["x".into()]), Some(true));
    }

    #[test]
    fn mixed_condition_and_its_open_parts() {
        let w = json!({"all": [{"words": "ready to close"}, {"not": "dirty"}, {"any": ["ledger", {"words": "no bug"}]}]});
        assert!(when_problems(&w).is_empty(), "{:?}", when_problems(&w));
        assert_eq!(when_text(&w), "\"ready to close\" and not dirty and (ledger or \"no bug\")");
        assert_eq!((when_signals(&w), when_words(&w)), (vec!["dirty".to_string(), "ledger".into()], vec!["ready to close".to_string(), "no bug".into()]));
        assert_eq!(eval(&w, &["ledger"], &["ready to close"]), Some(true));
        assert_eq!(eval(&w, &["ledger", "dirty"], &["ready to close"]), Some(false));
        let open = when_open(&w, true, &|s| Some(s == "dirty"), &["ready to close".into()]);
        assert_eq!(open, "signal(dirty)=true and (signal(ledger)=false or \"no bug\" not reported)");
    }

    #[test]
    fn a_group_inside_a_list() {
        let w = json!({"all": [{"any": ["dirty", {"words": "b"}]}, "failed"]});
        assert!(when_problems(&w).is_empty());
        assert_eq!(when_text(&w), "(dirty or \"b\") and failed");
        for a in [false, true] {
            for b in [false, true] {
                for c in [false, true] {
                    let on: Vec<&str> = [("dirty", a), ("failed", c)].iter().filter(|x| x.1).map(|x| x.0).collect();
                    let said: &[&str] = if b { &["b"] } else { &[] };
                    assert_eq!(eval(&w, &on, said), Some((a || b) && c), "{a} {b} {c}");
                    assert_eq!(eval(&json!({"not": w}), &on, said), Some(!((a || b) && c)));
                }
            }
        }
        let deeper = json!({"any": [w, "ledger"]});
        assert!(when_problems(&deeper).iter().any(|p| p.contains("more than 2 deep")));
    }

    #[test]
    fn bad_conditions_are_named() {
        let deep = json!({"all": ["dirty", {"any": ["failed", {"all": ["dirty", "failed"]}]}]});
        for (w, part) in [
            (deep, "more than 2 deep"),
            (json!({"all": ["no-such-signal", {"words": "x"}]}), "never sends"),
            (json!({"xor": ["dirty"]}), "two or more"),
            (json!({"all": []}), "a list of conditions"),
            (json!({"not": {"not": "dirty"}}), "not inside not"),
            (json!({"not": {"words": "x"}}), "could never fire"),
            (json!({"all": [{"maybe": "x"}]}), "neither a signal"),
            (json!({"all": [{"words": " "}]}), "empty words"),
        ] {
            assert!(when_problems(&w).iter().any(|p| p.contains(part)), "{w}: {:?}", when_problems(&w));
        }
    }
}
