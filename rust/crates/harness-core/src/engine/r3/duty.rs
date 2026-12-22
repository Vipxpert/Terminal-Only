// /llm_harness/rust/crates/harness-core/src/engine/r3/duty.rs
// @DUTY: what a session's role (its record's job) delivers, how far it is, and how it ends; the role's text in the rules print, and the suggestion for a session with no role.

use super::stubs::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::LazyLock;

/// What a role delivers and when it ends, from workflow_commands.txt.
#[derive(Clone, Debug, PartialEq)]
pub struct DutyDef {
    pub name: String,
    /// The owner accepts the result, so its end needs the owner's words.
    pub accepted: bool,
    pub text: String,
}

/// The '- **L1 Duty ... `[name]` (accepted):** `<what it delivers and when it ends>`' lines of workflow_commands.txt.
pub fn l1_duties(rules_text: Option<&str>) -> Vec<DutyDef> {
    static RX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^- \*\*L1 Duty\W*\[([\w-]+)\]`?\s*(?:\(([^)]*)\))?:\*\*\s*`(.*)`\s*$").unwrap());
    let text = match rules_text {
        Some(t) => t.to_string(),
        None => std::fs::read_to_string(g(&RULES_PATH)).unwrap_or_default(),
    };
    RX.captures_iter(&text)
        .map(|c| DutyDef { name: c[1].to_lowercase(), accepted: c.get(2).is_some_and(|m| m.as_str().trim().eq_ignore_ascii_case("accepted")), text: c[3].trim().to_string() })
        .collect()
}

/// The definition a job's words stand for: its own name, or the one its last words name ('UI developer' is a developer).
pub fn duty_def<'a>(job: &str, defs: &'a [DutyDef]) -> Option<&'a DutyDef> {
    let slug = job.trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join("-");
    defs.iter().find(|d| d.name == slug).or_else(|| defs.iter().find(|d| slug.ends_with(&format!("-{}", d.name))))
}

pub fn duty_state(rec: &Value) -> String {
    let s = vtext(vget(vget(rec, "duty"), "state"));
    if s.is_empty() { "working".into() } else { s }
}

/// True once the session handed its role's result over or ended it early: only the owner opens work for it again.
pub fn duty_closed(rec: &Value) -> bool {
    matches!(duty_state(rec).as_str(), "handed" | "ended")
}

/// Why a session whose role has ended takes no new files (None while its role is open).
pub fn duty_claim_problem(name: &str, rec: &Value) -> Option<String> {
    if !duty_closed(rec) {
        return None;
    }
    let (job, to) = (vtext(vget(rec, "job")), vtext(vget(vget(rec, "duty"), "to")));
    let how = if to.is_empty() { "has ended".to_string() } else { format!("was handed over to {to}") };
    Some(format!("the role of {name} ({job}) {how}, so it takes no new files: the next work is another role's, and the user gives it, '@DESK --session-role {name} <role>' sent in a script (it opens in their desk tab), or it goes to a session that holds that role"))
}

#[derive(Debug, PartialEq)]
struct Report {
    state: String,
    to: String,
    text: String,
    accepted: String,
}

const FORMS: &str = "@DUTY owes <what this role delivers> ; @DUTY waiting | <what for> ; @DUTY delivered | <result> | accepted: <the user's words> ; @DUTY handed <session> | <result> | accepted: <the user's words> ; @DUTY ended | <why> ; @DUTY working";

fn parse_report(arg: &str) -> Result<Report, String> {
    let (head, tail) = arg.split_once('|').unwrap_or((arg, ""));
    let (state, rest) = head.trim().split_once(char::is_whitespace).unwrap_or((head.trim(), ""));
    let state = state.to_lowercase();
    if !["owes", "waiting", "delivered", "handed", "ended", "working"].contains(&state.as_str()) {
        return Err(format!("the forms are: {FORMS}"));
    }
    static ACCEPTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)(?:^|\|)\s*accepted:\s*(.*)$").unwrap());
    let accepted = ACCEPTED.captures(tail).map(|c| c[1].trim().trim_matches('"').trim().to_string()).unwrap_or_default();
    let mut text = ACCEPTED.replace(tail, "").trim().to_string();
    let mut to = String::new();
    if state == "handed" {
        to = rest.trim().to_string();
        if to.is_empty() || to.contains(char::is_whitespace) {
            return Err(format!("name the one session that takes the result: {FORMS}"));
        }
    } else if !rest.trim().is_empty() {
        text = if text.is_empty() { rest.trim().to_string() } else { format!("{} | {text}", rest.trim()) };
    }
    if text.is_empty() && state != "working" {
        return Err(format!("say it in a few words after the state: {FORMS}"));
    }
    Ok(Report { state, to, text, accepted })
}

/// Why the role of `me` cannot be reported this way (None when it can). known: whether the receiving session exists.
fn report_problem(me: &str, rec: &Value, r: &Report, defs: &[DutyDef], pending: &[String], known: bool, taker: &Value) -> Option<String> {
    let job = vtext(vget(rec, "job"));
    if job.is_empty() {
        return Some("this session has no role yet, so there is nothing to report on: @ROLE <name> picks one (@ROLE list describes them)".into());
    }
    if duty_closed(rec) {
        return duty_claim_problem(me, rec);
    }
    if !matches!(r.state.as_str(), "delivered" | "handed") {
        return None;
    }
    if r.state == "handed" {
        if r.to == me {
            return Some("a role is handed to another session, never to itself; doing the next work here is a change of role, which the user gives".into());
        }
        if !known {
            return Some(format!("no session named {} here; when nobody does the next part, ask the user who should", r.to));
        }
        if duty_closed(taker) {
            return Some(format!("the role of {} has ended too, so it would take nothing on: ask the user who should", r.to));
        }
    }
    if !pending.is_empty() {
        return Some(format!("this session's changes are not committed yet: {}; commit them first", pending.iter().take(6).map(|p| format!("/{p}")).collect::<Vec<_>>().join(", ")));
    }
    // Comment (invariant): the chat only reports the acceptance; the user's own words stay on the record, so the page and the next role see what it rests on
    let had = vtext(vget(vget(rec, "duty"), "accepted"));
    if r.accepted.is_empty() && had.is_empty() && duty_def(&job, defs).map_or(true, |d| d.accepted) {
        return Some(format!("a {job}'s result counts once the user accepted it: end the line with '| accepted: <the user's words>', or report '@DUTY waiting | <what they should look at>' until they did"));
    }
    None
}

/// @DUTY <state> ...: the chat reports how far its role is; delivering and handing over are checked against what the harness can see.
pub fn duty_directive(p: &Value) -> Result<(), String> {
    let me = vtext(vget(p, "session"));
    if me.is_empty() || truthy(vget(p, "side")) || truthy(vget(p, "repeatable")) {
        println!("  [DUTY REFUSED] it needs a numbered script with an @SESSION line (not @SIDE or @REPEATABLE). Nothing changed.");
        return Ok(());
    }
    let r = match parse_report(&vtext(vget(p, "duty"))) {
        Ok(r) => r,
        Err(e) => {
            println!("  [DUTY REFUSED] {e}. Nothing changed.");
            return Ok(());
        }
    };
    let _lock = state_lock("duty_directive")?;
    let mut reg = load_json(Path::new(&sessions_path()), json!({}));
    let rec = vget(&reg, &me).clone();
    let roster = load_json(Path::new(&swarm_path()), json!({}));
    let here = has(&reg, &r.to);
    let pending = own_uncommitted(&me);
    if let Some(pb) = report_problem(&me, &rec, &r, &l1_duties(None), &pending, here || has(&roster, &r.to), vget(&reg, &r.to)) {
        println!("  [DUTY REFUSED] {pb}. Nothing changed.");
        return Ok(());
    }
    let mut duty = if rec["duty"].is_object() { rec["duty"].clone() } else { json!({}) };
    duty["at"] = json!(now());
    if r.state == "owes" {
        duty["owes"] = json!(r.text);
        duty["state"] = json!(duty_state(&rec));
    } else {
        duty["state"] = json!(r.state);
        duty["why"] = json!(if matches!(r.state.as_str(), "waiting" | "ended") { r.text.as_str() } else { "" });
        duty["to"] = json!(r.to);
        if matches!(r.state.as_str(), "delivered" | "handed") {
            duty["result"] = json!(r.text);
        }
        if !r.accepted.is_empty() {
            duty["accepted"] = json!(r.accepted);
        }
    }
    reg[&me]["duty"] = duty;
    let job = vtext(vget(&rec, "job"));
    println!("  [DUTY] {me} ({job}): {}{}", if r.state == "owes" { "owes" } else { &r.state }, if r.text.is_empty() { String::new() } else { format!(": {}", r.text) });
    if r.state == "handed" {
        log_event(json!({"session": me, "kind": "duty", "to": r.to, "text": format!("handed its result as {job} over to you: {}", r.text)}));
        println!("  -> {} reads it in its next run{}", r.to, if here { "" } else { ", and it works in another folder: send it '@MESSAGE' too, which wakes it" });
    }
    if duty_closed(&reg[&me]) {
        let freed = strs(vget(vget(&rec, "scope"), "paths"));
        if pending.is_empty() {
            // Comment (decision): a finished role holds no files, or it could go on building in the ones it already had and would keep the next role out of them
            reg[&me]["scope"] = Value::Null;
            wake_waiters(&reg, &me, &freed);
        } else {
            println!("  [KEPT] its files stay claimed, since changes in them are not committed: commit them, then @SCOPE_END");
        }
        println!("  -> this role is finished here: tell the user the result and who has it, and stop");
    }
    let _ = save_json(Path::new(&sessions_path()), &reg);
    Ok(())
}

/// The role part of [L1-Role]: what this session delivers, how it ends, and that going on stays inside it ('' with no role).
pub fn duty_rule(rec: &Value, defs: &[DutyDef]) -> String {
    let job = vtext(vget(rec, "job"));
    if job.is_empty() {
        return String::new();
    }
    if duty_closed(rec) {
        return format!(" || YOUR ROLE [{job}] HAS ENDED: take nothing further on, whatever [L1-Pace] or an open list says; the next work is another role's, and only the user gives this session a new one");
    }
    let owes = vtext(vget(vget(rec, "duty"), "owes"));
    let what = duty_def(&job, defs).map(|d| d.text.clone()).unwrap_or_else(|| "delivers what the user asked of it; ends when the user accepted that".into());
    format!(" || YOUR ROLE is [{job}], and the privileges above only say what you may do on the way: {what}{} | write whatever serves that, a prototype included, and nothing that is the next role's work | going on ([L1-Pace]) covers this role only: once it is finished, '@DUTY handed <session> | <result>' (with '| accepted: <the user's words>' when the user accepts it) gives it to whoever does the next part, and you stop; nobody has that part -> ask the user who should | waiting for the user -> '@DUTY waiting | <what for>'; blocked, no longer needed or really another job -> '@DUTY ended | <why>'", if owes.is_empty() { "; say what that is here with '@DUTY owes <line>'".to_string() } else { format!("; here that is: {owes}") })
}

/// The role a session's name or aim suggests while it has none; a suggestion only, never its role.
pub fn job_hint(name: &str, aim: &str) -> Option<&'static str> {
    let words = |s: &str| s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect::<Vec<_>>();
    let (n, a) = (words(name), words(aim));
    let any = |list: &[String], want: &[&str]| want.iter().any(|w| list.iter().any(|x| x == w));
    let from = |w: &[String]| -> Option<&'static str> {
        if any(w, &["qa", "tester"]) {
            Some("qa")
        } else if any(w, &["ba"]) {
            Some("ba")
        } else if any(w, &["po"]) {
            Some("po")
        } else if any(w, &["pm"]) {
            Some("pm")
        } else if any(w, &["architect"]) {
            Some("architect")
        } else if any(w, &["advisor", "designer"]) && (any(&n, &["ui", "design", "page"]) || any(&a, &["ui", "design", "page", "layout", "prototype", "screen"])) {
            Some("ui-advisor")
        } else if any(w, &["dev", "developer"]) {
            Some("developer")
        } else {
            None
        }
    };
    from(&n).or_else(|| from(&a))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: &str = "- **L1 Duty - `[ui-advisor]` (accepted):** `delivers a design; ends when accepted`\n- **L1 Duty - `[developer]`:** `delivers code; ends when merged`\n";

    fn check(rec: &Value, arg: &str, pending: &[String], known: bool) -> Option<String> {
        report_problem("me", rec, &parse_report(arg).unwrap(), &l1_duties(Some(RULES)), pending, known, &Value::Null)
    }

    #[test]
    fn a_job_finds_its_definition_by_name_or_last_words() {
        let d = l1_duties(Some(RULES));
        assert_eq!(d.len(), 2);
        assert!(duty_def("UI advisor", &d).unwrap().accepted);
        assert_eq!(duty_def("UI developer", &d).unwrap().name, "developer");
        assert!(duty_def("gardener", &d).is_none());
    }

    #[test]
    fn reports_are_read_whole() {
        let r = parse_report("handed page-dev | the layout | accepted: \"yes | go\"").unwrap();
        assert_eq!((r.to.as_str(), r.text.as_str(), r.accepted.as_str()), ("page-dev", "the layout", "yes | go"));
        assert_eq!(parse_report("owes a design | and a contract").unwrap().text, "a design | and a contract");
        assert!(parse_report("handed | x").is_err() && parse_report("done").is_err() && parse_report("ended").is_err());
        assert!(parse_report("working").is_ok());
    }

    #[test]
    fn a_role_ends_only_on_what_was_accepted_and_committed() {
        let ui = json!({"job": "ui-advisor"});
        assert!(check(&ui, "delivered | the design", &[], true).unwrap().contains("accepted:"));
        assert_eq!(check(&ui, "delivered | the design | accepted: looks good", &[], true), None);
        assert!(check(&ui, "handed dev | the design | accepted: ok", &["a.md".into()], true).unwrap().contains("not committed"));
        assert!(check(&ui, "handed dev | the design | accepted: ok", &[], false).unwrap().contains("no session named dev"));
        assert!(check(&ui, "handed me | the design | accepted: ok", &[], true).unwrap().contains("never to itself"));
        assert_eq!(check(&json!({"job": "UI developer"}), "handed qa | merged", &[], true), None);
        assert_eq!(check(&json!({"job": "ui-advisor", "duty": {"state": "delivered", "accepted": "ok"}}), "handed dev | it", &[], true), None);
        assert!(check(&json!({}), "waiting | an answer", &[], true).unwrap().contains("no role yet"));
        assert!(check(&json!({"job": "ui-advisor", "duty": {"state": "handed", "to": "dev"}}), "working", &[], true).unwrap().contains("--session-role me"));
    }

    #[test]
    fn only_an_ended_role_is_kept_from_files() {
        for s in ["working", "waiting", "delivered"] {
            assert_eq!(duty_claim_problem("me", &json!({"job": "ui-advisor", "duty": {"state": s}})), None);
        }
        assert_eq!(duty_claim_problem("me", &json!({})), None);
        assert!(duty_claim_problem("me", &json!({"job": "ui-advisor", "duty": {"state": "handed", "to": "dev"}})).unwrap().contains("handed over to dev"));
        assert!(duty_claim_problem("me", &json!({"job": "ba", "duty": {"state": "ended"}})).is_some());
    }

    #[test]
    fn the_rule_keeps_going_on_inside_the_role() {
        let d = l1_duties(Some(RULES));
        assert_eq!(duty_rule(&json!({}), &d), "");
        let open = duty_rule(&json!({"job": "ui-advisor"}), &d);
        assert!(open.contains("delivers a design") && open.contains("this role only"));
        assert!(duty_rule(&json!({"job": "ui-advisor", "duty": {"state": "ended"}}), &d).contains("HAS ENDED"));
    }

    #[test]
    fn hints_come_from_the_name_first() {
        assert_eq!(job_hint("rename-qa", "advisor of the page"), Some("qa"));
        assert_eq!(job_hint("layered-guide-advisor", "design the rule editor page"), Some("ui-advisor"));
        assert_eq!(job_hint("page-ui-dev", ""), Some("developer"));
        assert_eq!(job_hint("rust-infra", "clean up"), None);
    }
}
