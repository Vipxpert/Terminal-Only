// /llm_harness/rust/crates/layered-content/src/when.rs
//! Hybrid boolean exit evaluator: combines host code signals and AI-reported `words`
//! using `all`, `any`, `none`, `xor`, and `not` (up to 2 list levels deep).

use crate::engine::py_str;
use serde_json::Value;

pub const WHEN_KEYS: &[&str] = &["any", "none", "words", "all", "xor", "not"];
const WHEN_LISTS: usize = 2;

fn node(w: &Value) -> Option<(&str, &Value)> {
    w.as_object()
        .filter(|m| m.len() == 1)
        .and_then(|m| m.iter().next())
        .map(|(k, v)| (k.as_str(), v))
}

fn items(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// False for the plain single-level forms: `{"words": "..."}`, `{"any": ["sig"]}`, `{"none": ["sig"]}`.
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

/// All signal names referenced anywhere in `w`.
pub fn when_signals(w: &Value) -> Vec<String> {
    let (mut s, mut t) = (Vec::new(), Vec::new());
    leaves(w, &mut s, &mut t);
    s
}

/// All AI-reported `words` texts referenced anywhere in `w`.
pub fn when_words(w: &Value) -> Vec<String> {
    let (mut s, mut t) = (Vec::new(), Vec::new());
    leaves(w, &mut s, &mut t);
    t
}

/// Evaluate `w` against a host signal callback (`None` = unknown/not yet observed) and reported `said` words.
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
    let any = if yes > 0 {
        Some(true)
    } else if unknown {
        None
    } else {
        Some(false)
    };
    match k {
        "any" => any,
        "none" => any.map(|b| !b),
        "all" => {
            if vals.contains(&Some(false)) {
                Some(false)
            } else if unknown {
                None
            } else {
                Some(true)
            }
        }
        "xor" => {
            if yes > 1 {
                Some(false)
            } else if unknown {
                None
            } else {
                Some(yes == 1)
            }
        }
        _ => None,
    }
}

/// Human-readable rendering of `w`.
pub fn when_text(w: &Value) -> String {
    let Some((k, v)) = node(w) else { return py_str(w) };
    let part = |x: &Value| {
        if node(x).map_or(false, |(k, v)| ["all", "any"].contains(&k) && items(v).len() > 1) {
            format!("({})", when_text(x))
        } else {
            when_text(x)
        }
    };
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

/// Diagnostic string of what still needs to change for `w` to become `want` (`""` when already `want`).
pub fn when_open(w: &Value, want: bool, sig: &dyn Fn(&str) -> Option<bool>, said: &[String]) -> String {
    if when_eval(w, sig, said) == Some(want) {
        return String::new();
    }
    if let Some(s) = w.as_str() {
        return format!("signal({})={}", s, !want);
    }
    let Some((k, v)) = node(w) else { return String::new() };
    let join = |to: bool, sep: &str| {
        let parts: Vec<String> = items(v)
            .iter()
            .map(|x| when_open(x, to, sig, said))
            .filter(|t| !t.is_empty())
            .collect();
        let many = parts.len() > 1;
        parts
            .into_iter()
            .map(|t| if many && sep == " and " && t.contains(" or ") { format!("({t})") } else { t })
            .collect::<Vec<_>>()
            .join(sep)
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

/// Validate a condition using a host-supplied signal predicate and optional known-signal hint text.
pub fn when_problems_with(
    w: &Value,
    is_signal_known: &dyn Fn(&Value) -> bool,
    known_hint: &str,
) -> Vec<String> {
    let mut out = Vec::new();
    part_problems(w, WHEN_LISTS, is_signal_known, known_hint, &mut out);
    if out.is_empty() && when_signals(w).is_empty() && when_eval(w, &|_| None, &[]) == Some(true) {
        out.push("holds before anything was reported, so it could never fire".into());
    }
    out
}

fn part_problems(
    w: &Value,
    lists: usize,
    is_signal_known: &dyn Fn(&Value) -> bool,
    known_hint: &str,
    out: &mut Vec<String>,
) {
    if w.is_string() {
        if !is_signal_known(w) {
            if known_hint.is_empty() {
                out.push(format!("waits for unknown signal {}", py_str(w)));
            } else {
                out.push(format!("waits for the signal {}, which the code never sends ({})", py_str(w), known_hint));
            }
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
                part_problems(v, lists, is_signal_known, known_hint, out);
            }
        }
        Some((k, v)) if WHEN_KEYS.contains(&k) => {
            if items(v).len() < if k == "xor" { 2 } else { 1 } {
                out.push(format!(
                    "needs a list of {} in {}",
                    if k == "xor" { "two or more conditions" } else { "conditions" },
                    k
                ));
            } else if lists == 0 {
                out.push(format!("nests its lists more than {} deep: split the rule instead", WHEN_LISTS));
            } else {
                items(v)
                    .iter()
                    .for_each(|x| part_problems(x, lists - 1, is_signal_known, known_hint, out));
            }
        }
        _ => out.push(format!(
            "holds a part that is neither a signal nor exactly one of {}",
            WHEN_KEYS.join(", ")
        )),
    }
}
