// /llm_harness/rust/crates/harness-core/src/engine/r4/when.rs
//! RUST-ONLY: the condition of a layered rule's exit. The plain forms are harness.py's: {"any": [signals]}, {"none": [signals]}, {"words": "<a situation the AI reports>"}. all, any, none, xor (exactly one holds) and not may also combine signals, words and one more list, so an AI report can wait for what the code checks.

use super::layered::layer_signal_known;
use super::signals::LAYER_SIGNALS;
use serde_json::Value;

pub use layered_content::when::{
    when_compound, when_eval, when_open, when_signals, when_text, when_words, WHEN_KEYS,
};

/// What is wrong with a combined condition, each worded to follow "an exit of <layer>".
pub fn when_problems(w: &Value) -> Vec<String> {
    let mut known: Vec<&str> = LAYER_SIGNALS.iter().map(|(n, _)| *n).collect();
    known.sort();
    let hint = format!("signals: {}, or tag:<official tag>", known.join(", "));
    layered_content::when::when_problems_with(w, &layer_signal_known, &hint)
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
