// /llm_harness/rust/crates/harness-core/src/engine/r4b/steps.rs
//! RUST-ONLY: '| if <state>' at the end of @SCOPE_END, @SESSION_END and @MESSAGE: the step waits for the script's edits, runs, commits and pushes, and is skipped when they did not reach that state.
// Comment (decision): owner 2026-12-22: ending a scope only after a push had gone through cost a turn just to read the push's result. A fixed list of states, never an expression, a loop or a match on output: a script stays readable before it runs

use crate::engine::common::*;
use crate::engine::r2::pyutil::truthy;
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;

pub const STEP_STATES: [&str; 4] = ["ok", "failed", "committed", "pushed"];
static STEP_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:(.*?)\s*\|\s*|\s*)if(?:\s+|_)([^|]+?)\s*$").unwrap());

/// What this script reached once its edits, runs and git steps are done.
#[derive(Default, Clone, Copy)]
pub struct Reached {
    pub ok: bool,
    pub committed: bool,
    pub pushed: bool,
}

/// A directive's argument without its '| if <state>', and that state in lower case. A message keeps an ending of several words ('| if you agree') as its text.
pub fn split_condition(directive: &str, arg: &str) -> (String, Option<String>) {
    if !["SCOPE_END", "SESSION_END", "MESSAGE"].contains(&directive) {
        return (arg.to_string(), None);
    }
    match STEP_RE.captures(arg) {
        Some(c) if directive != "MESSAGE" || (c.get(1).is_some() && !c[2].contains(char::is_whitespace)) => (c.get(1).map_or(String::new(), |x| x.as_str().trim().to_string()), Some(c[2].to_lowercase())),
        _ => (arg.to_string(), None),
    }
}

/// Why a step with this condition is skipped, or None when it runs. An unknown state never holds.
pub fn step_skipped(state: &str, r: &Reached) -> Option<String> {
    let holds = match state {
        "ok" => r.ok,
        "failed" => !r.ok,
        "committed" => r.committed,
        "pushed" => r.pushed,
        _ => return Some(format!("'if {state}' is no condition (use one of: {})", STEP_STATES.join(", "))),
    };
    (!holds).then(|| match state {
        "ok" => "requires ok, but an edit, a run or a git step of this script failed or was refused".to_string(),
        "failed" => "requires failed, and nothing in this script failed".to_string(),
        _ => format!("requires {state}, and this script {} nothing", state),
    })
}

/// Take the messages that wait for a state out of the script's messages: [kind, text, state] each.
pub fn take_waiting_messages(p: &mut Value) -> Vec<Value> {
    let all = p["msgs"].as_array().cloned().unwrap_or_default();
    let (late, now): (Vec<Value>, Vec<Value>) = all.into_iter().partition(|m| m.get(2).is_some());
    p["msgs"] = json!(now);
    late
}

/// Drop the ends whose condition does not hold, saying why, and return the waiting messages that go out now.
pub fn settle_steps(p: &mut Value, late: Vec<Value>, r: &Reached) -> Vec<Value> {
    for (key, name) in [("scope_end", "@SCOPE_END"), ("session_end", "@SESSION_END")] {
        for state in p[format!("{key}_if")].as_array().cloned().unwrap_or_default() {
            if let Some(why) = step_skipped(state.as_str().unwrap_or(""), r) {
                print(&format!("\n  [SKIPPED] {name}: {why}"));
                p[key] = json!(false);
                if key == "session_end" {
                    p["session_end_more"] = Value::Null;
                } else if truthy(&p["role"]) {
                    print("  [SKIPPED] @ROLE: it waits for the @SCOPE_END of this script");
                }
                break;
            }
        }
    }
    late.into_iter()
        .filter(|m| match step_skipped(m[2].as_str().unwrap_or(""), r) {
            Some(why) => {
                print(&format!("\n  [SKIPPED] @MESSAGE {}: {why}; it was not sent", m[1].as_str().unwrap_or("").split('|').next().unwrap_or("").trim()));
                false
            }
            None => true,
        })
        .map(|m| json!([m[0], m[1]]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::r1::payload::parse_payload;

    #[test]
    fn conditions_are_split_from_the_argument() {
        let s = |d: &str, a: &str| split_condition(d, a);
        assert_eq!(s("SCOPE_END", "| if pushed"), ("".into(), Some("pushed".into())));
        assert_eq!(s("SCOPE_END", "if_ok"), ("".into(), Some("ok".into())));
        assert_eq!(s("SCOPE_END", "handover | IF Committed"), ("handover".into(), Some("committed".into())));
        assert_eq!(s("SCOPE_END", "| if the tests pass"), ("".into(), Some("the tests pass".into())));
        assert_eq!(s("SCOPE_END", "handover"), ("handover".into(), None));
        assert_eq!(s("MESSAGE", "peer | done | wait none | if committed"), ("peer | done | wait none".into(), Some("committed".into())));
        assert_eq!(s("MESSAGE", "peer | take it | if you agree").1, None);
        assert_eq!(s("GREP", "x | if ok").1, None);
    }

    #[test]
    fn only_the_named_state_lets_a_step_run() {
        let r = Reached { ok: true, committed: true, pushed: false };
        assert!(step_skipped("ok", &r).is_none() && step_skipped("committed", &r).is_none());
        assert!(step_skipped("pushed", &r).unwrap().contains("requires pushed"));
        assert!(step_skipped("failed", &r).is_some());
        assert!(step_skipped("ok", &Reached::default()).is_some() && step_skipped("failed", &Reached::default()).is_none());
        assert!(step_skipped("the tests pass", &r).unwrap().contains("is no condition"));
    }

    #[test]
    fn ends_and_messages_wait() {
        let mut p = Value::Object(parse_payload("@SESSION a | x\n@MESSAGE b | now | wait none\n@MESSAGE b | later | wait none | if committed\n@SCOPE_END | if pushed\n@SESSION_END w1 | if ok\n@SESSION_END w2"));
        let late = take_waiting_messages(&mut p);
        assert_eq!((p["msgs"].as_array().unwrap().len(), late.len()), (1, 1));
        let send = settle_steps(&mut p, late, &Reached { ok: true, committed: true, pushed: false });
        assert_eq!(send, vec![json!(["message", "b | later | wait none"])]);
        assert_eq!((&p["scope_end"], &p["session_end"]), (&json!(false), &json!("w2")));
        let mut p = Value::Object(parse_payload("@SESSION_END w1 | if ok\n@SESSION_END w2"));
        assert!(settle_steps(&mut p, vec![], &Reached::default()).is_empty());
        assert!(!truthy(&p["session_end"]) && !truthy(&p["session_end_more"]), "one condition holds back every end of the script");
    }
}
