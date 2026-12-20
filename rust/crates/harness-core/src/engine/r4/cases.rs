// /port-r1/rust/crates/harness-core/src/engine/r4/cases.rs
//! harness.py L24107-24131: the L1 Case lines of workflow_commands.txt (cases, the signals that open them, and the footer's case index).

use crate::engine::r1::RULES_PATH;
use regex::Regex;
use std::sync::LazyLock;

fn rules_file() -> Option<String> {
    std::fs::read_to_string(&*RULES_PATH).ok().map(|t| t.replace("\r\n", "\n").replace('\r', "\n"))
}

static CASE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^- \*\*L1 Case\W*\[([\w-]+)\]`?\s*\(([\w-]+)(?:;\s*opens on:[^)]*)?\)(?:\s+when (.+?))?:\*\*\s*`(.*)`\s*$").unwrap());
static CASE_SIG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^- \*\*L1 Case\W*\[([\w-]+)\]`?\s*\([\w-]+;\s*opens on:\s*([^)]*)\)").unwrap());

/// [(name, parent, trigger, body)] from the '- **L1 Case — `[name]` (parent) when <trigger>:** `<body>`' lines of workflow_commands.txt; parent 'top' marks a case listed in the footer's [L1-Cases] index, any other parent a sub-case that only its parent's @HELP CASE lists.
pub fn l1_cases(rules_text: Option<&str>) -> Vec<(String, String, String, String)> {
    let owned;
    let text = match rules_text {
        Some(t) => t,
        None => match rules_file() {
            Some(t) => {
                owned = t;
                &owned
            }
            None => return Vec::new(),
        },
    };
    // Comment (decision): owner 2026-12-19: a condition the harness decides by itself (a footer state it computed) is never shown to the AI as words to report; a case that only signals open has no 'when' part, so its trigger is '' and it is offered nowhere
    CASE_RE.captures_iter(text).map(|m| (m[1].to_lowercase(), m[2].to_lowercase(), m.get(3).map_or("", |t| t.as_str()).trim().to_string(), m[4].trim().to_string())).collect()
}

/// {case: [signals]} from the '; opens on: <signal>, ...' part of a case line's parenthesis: the signals of the signal table on which the harness opens that case by itself.
pub fn case_signals(rules_text: Option<&str>) -> Vec<(String, Vec<String>)> {
    let owned;
    let text = match rules_text {
        Some(t) => t,
        None => match rules_file() {
            Some(t) => {
                owned = t;
                &owned
            }
            None => return Vec::new(),
        },
    };
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for m in CASE_SIG_RE.captures_iter(text) {
        let (n, sigs) = (m[1].to_lowercase(), m[2].split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_lowercase).collect());
        match out.iter_mut().find(|e| e.0 == n) {
            Some(e) => e.1 = sigs,
            None => out.push((n, sigs)),
        }
    }
    out
}

/// The one footer line that names every top-level case by its trigger, so a rule's detail costs nothing until its case comes up.
pub fn case_index(cases: &[(String, String, String, String)]) -> String {
    // Comment (decision): the owner's design (2026-12-06): rules that matter only in some situations are listed as 'when <trigger>' with a name, and the body (with its own sub-cases, so expansion can go in stages) prints only on @HELP CASE <name>; a long rule whose clauses are hidden by a brief or by compact L1 was the reason features like @UNCLAIM and the review playbook went unused
    let top: Vec<String> = cases.iter().filter(|(_, p, t, _)| p == "top" && !t.is_empty()).map(|(n, _, t, _)| format!("{}: {}", n, t)).collect();
    if top.is_empty() { String::new() } else { format!("when one of these holds, first send @HELP CASE <name> and follow what it prints (a case may list sub-cases the same way): {}", top.join(" | ")) }
}
