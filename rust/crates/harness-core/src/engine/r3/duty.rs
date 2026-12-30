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

/// The definition of a session's whole role, several joined with '+' included ('leader+developer'): each one's text in turn, accepted by the user when any of them is. None when a part is no defined role, or when the parts are privileges only.
pub fn whole_duty(job: &str, defs: &[DutyDef]) -> Option<DutyDef> {
    if !job.contains('+') {
        return duty_def(job, defs).cloned();
    }
    let parts: Vec<&DutyDef> = job.split('+').map(|j| defs.iter().find(|d| d.name == j.trim().to_lowercase())).collect::<Option<_>>()?;
    // Comment (invariant): 'leader+advisor' and the like are privilege sets that @ROLE narrows a session to, so a joined role needs one part that is a role and nothing else
    if parts.iter().all(|d| matches!(d.name.as_str(), "leader" | "worker" | "advisor")) {
        return None;
    }
    let mut names: Vec<&str> = vec![];
    for d in &parts {
        if !names.contains(&d.name.as_str()) {
            names.push(&d.name);
        }
    }
    let text = names.iter().filter_map(|n| parts.iter().find(|d| d.name == *n)).map(|d| format!("as {}: {}", d.name, d.text)).collect::<Vec<_>>().join(" | ");
    Some(DutyDef { name: names.join("+"), accepted: parts.iter().any(|d| d.accepted), text })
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
    if r.accepted.is_empty() && had.is_empty() && whole_duty(&job, defs).map_or(true, |d| d.accepted) {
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
    if gate_job(rec).is_empty() {
        return no_role_rule(rec, defs);
    }
    if job.is_empty() {
        return String::new();
    }
    if duty_closed(rec) {
        return format!(" || YOUR ROLE [{job}] HAS ENDED: take nothing further on, whatever [L1-Pace] or an open list says; the next work is another role's, and only the user gives this session a new one");
    }
    let owes = vtext(vget(vget(rec, "duty"), "owes"));
    let own = vtext(vget(rec, "job_text"));
    let what = whole_duty(&job, defs).map(|d| d.text).or_else(|| Some(own).filter(|t| !t.is_empty())).unwrap_or_else(|| "delivers what the user asked of it; ends when the user accepted that".into());
    format!(" || YOUR ROLE is [{job}], and the privileges above only say what you may do on the way: {what}{} | write whatever serves that, a prototype included, and nothing that is the next role's work | going on ([L1-Pace]) covers this role only: once it is finished, '@DUTY handed <session> | <result>' (with '| accepted: <the user's words>' when the user accepts it) gives it to whoever does the next part, and you stop; nobody has that part -> ask the user who should | waiting for the user -> '@DUTY waiting | <what for>'; blocked, no longer needed or really another job -> '@DUTY ended | <why>'", if owes.is_empty() { "; say what that is here with '@DUTY owes <line>'".to_string() } else { format!("; here that is: {owes}") })
}

/// The role the role gate sees: the record's job, or LLM_HARNESS_ROLE when none is recorded (tools/rust_suite.sh and the Rust test helpers set it, so suites whose sessions pick no role still run; a script cannot set the engine's own environment). The stand-in is never written to the record.
/// The role a session picked or was given, never the tests' LLM_HARNESS_ROLE stand-in: what makes a later @ROLE a change (PM-363).
pub fn recorded_job(rec: &Value) -> String {
    let job = vtext(vget(rec, "job"));
    if job.trim().is_empty() || job.split('+').all(|w| matches!(w.trim().to_lowercase().as_str(), "worker" | "advisor")) {
        return String::new();
    }
    job
}

pub fn gate_job(rec: &Value) -> String {
    // Comment (invariant): a team member's role word becomes its job as it is, and 'worker' or 'advisor' there is a privilege, never a role, so it counts as none
    let privilege = |j: &str| !j.trim().is_empty() && j.split('+').all(|w| matches!(w.trim().to_lowercase().as_str(), "worker" | "advisor"));
    let job = vtext(vget(rec, "job"));
    if !job.trim().is_empty() && !privilege(&job) {
        return job;
    }
    let env = std::env::var("LLM_HARNESS_ROLE").unwrap_or_default().trim().to_string();
    if privilege(&env) { String::new() } else { env }
}

// Comment (decision): PM-285 (owner, 2026-12-24): no session had a role, the leader included, so duty_rule printed nothing, no responsibility was taken and the chats stayed passive; a session with no role is held back like a project with no work mode: what changes files, git or the team waits until '@ROLE <name>', while reads, @RUN, messages, @PING, @ROLE and @DUTY still work
/// Hold back what a session with no role may not do yet (@SCOPE, edits, git changes, @SPLIT, @DELEGATE, @TEAM propose) and say why once; a @DELEGATE to a session with no role is held too. -> True when something was held.
pub fn role_gate(p: &mut Value, me: &str, reg: &Value, defs: &[DutyDef]) -> bool {
    if me.is_empty() || truthy(vget(p, "side")) {
        return false;
    }
    let mine = gate_job(vget(reg, me)).is_empty();
    let mut held: Vec<&str> = vec![];
    if let Some(o) = p.as_object_mut() {
        if mine {
            if o.get("scope").is_some_and(|s| !s.is_null()) {
                o.insert("scope".into(), Value::Null);
                held.push("@SCOPE");
            }
            for (k, what) in [("ops", "edits"), ("git", "git changes")] {
                if o.get(k).and_then(Value::as_array).is_some_and(|a| !a.is_empty()) {
                    o.insert(k.into(), json!([]));
                    held.push(what);
                }
            }
            if let Some(team) = o.get_mut("team").and_then(Value::as_array_mut) {
                let n = team.len();
                team.retain(|e| !e.as_str().unwrap_or("").trim_start().to_lowercase().starts_with("propose"));
                if team.len() != n {
                    held.push("@TEAM propose");
                }
            }
        }
        if let Some(msgs) = o.get_mut("msgs").and_then(Value::as_array_mut) {
            let mut kept = vec![];
            for m in msgs.drain(..) {
                let kind = vtext(&m[0]);
                if mine && matches!(kind.as_str(), "split" | "new session" | "delegate") {
                    if !held.contains(&"@SPLIT and @DELEGATE") {
                        held.push("@SPLIT and @DELEGATE");
                    }
                    continue;
                }
                let to = vtext(&m[1]).split('|').next().unwrap_or("").trim().to_string();
                if kind == "delegate" && has(reg, &to) && gate_job(vget(reg, &to)).is_empty() {
                    println!("  [DELEGATE REFUSED] {to} has no role yet, so nothing was handed to it: a session takes work once it has one ('@ROLE <name>' in its own script, or the approved team names it). Nothing changed.");
                    continue;
                }
                kept.push(m);
            }
            *msgs = kept;
        }
    }
    if held.is_empty() {
        return false;
    }
    println!("{}", role_not_picked(me, &vtext(vget(vget(reg, me), "aim")), &held, defs));
    true
}

/// Auto-shell: whether nothing of this script may reach the desk tab, since its session has no role and the script picks none (PM-335).
pub fn desk_role_hold(p: &Value) -> bool {
    let me = vtext(vget(p, "session"));
    let picks = vget(p, "role").as_str().is_some_and(|r| !r.trim().is_empty() && r != "list");
    if me.is_empty() || picks || truthy(vget(p, "side")) {
        return false;
    }
    let reg = crate::engine::common::load_json(std::path::Path::new(&crate::engine::r2::sessions_path()), json!({}));
    gate_job(vget(&reg, &me)).is_empty()
}

/// The ROLE NOT PICKED refusal: what was held, the suggestion from the session's name and aim, every defined role on a line, and the exact line to send.
pub fn role_not_picked(me: &str, aim: &str, held: &[&str], defs: &[DutyDef]) -> String {
    let hint = job_hint(me, aim).map(|h| format!("your name and aim suggest '@ROLE {h}'; ")).unwrap_or_else(|| "nothing in your name or aim points to one, so pick by what you will deliver; ".into());
    let mut out = format!("  [REFUSED] ROLE NOT PICKED: session {me} has no role yet, so these parts of this script were not applied: {} (reads, @RUN, messages, @PING, @ROLE and @DUTY still work) -> pick the role your aim calls for and say which in your reply: send '@ROLE <name>' (in this same script it counts too, before the rest); {hint}a privilege is no role ('worker' is the role developer); changing a role once picked is the user's. The roles:", held.join(", "));
    for d in defs {
        out.push_str(&format!("\n    {}: {}", d.name, d.text));
    }
    out
}

/// The role part of [L1-Role] while a session has no role (PM-314): picking one comes first, with every defined role.
fn no_role_rule(rec: &Value, defs: &[DutyDef]) -> String {
    let hint = job_hint("", &vtext(vget(rec, "aim"))).map(|h| format!(" (your aim suggests '@ROLE {h}')")).unwrap_or_default();
    let list = defs.iter().map(|d| format!("{}: {}", d.name, d.text)).collect::<Vec<_>>().join(" ; ");
    format!(" || NO ROLE PICKED YET: the privileges above say what you may do, a role says what you owe; until you pick one, @SCOPE, edits, commits, @SPLIT and @DELEGATE are refused -> pick the role your aim calls for{hint} with '@ROLE <name>' (it counts in the same script) or in your own words '@ROLE <name> | delivers <what> | ends when <when>', and say which in your reply | the roles: {list}")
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
        } else if any(w, &["lead", "leading", "leader", "coordinate", "coordinating", "coordinator", "orchestrate", "orchestrating"]) {
            Some("leader")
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

/// The signal that holds while work this session handed out is still held by another session.
pub const DUTY_SIGNAL: &str = "duty:handed-out";

/// One handed-out part as the origin's don't-do names it: who holds it, its role and that role's own L1 Duty text, the files and the tasks.
#[derive(Clone, Debug, PartialEq)]
pub struct Holder {
    pub name: String,
    pub role: String,
    pub duty: String,
    pub paths: Vec<String>,
    pub tasks: Vec<String>,
}

// Comment (decision): owner 2026-12-30 (docs/specs/duty-split.md): only files or duties really handed out count, and when they come back the "please do" returns by itself, so a hand-out whose files the holder no longer holds (@RETURN), or whose holder's role was handed on or ended, is no longer held
/// What session record `rec` handed out that another session still holds, one Holder per session.
pub fn duty_holders(rec: &Value, reg: &Value, roster: &Value, defs: &[DutyDef]) -> Vec<Holder> {
    let mut live = crate::engine::r2::footlines::live_handouts(vget(rec, "delegated"), reg);
    // Comment (decision): harness-leader, PM-800 (2026-12-30): a duty split out without files counts too, since the point is who has the duty, not who has the files; it ends when the holder's duty is handed or ended, its session is gone, or @RETURN takes the entry off the list
    for d in vget(rec, "delegated").as_array().into_iter().flatten() {
        let to = vtext(vget(d, "to"));
        if to.is_empty() || !strs(vget(d, "paths")).is_empty() || !(reg.get(&to).is_some() || roster.get(&to).is_some()) {
            continue;
        }
        let task = vtext(vget(d, "task"));
        match live.iter_mut().find(|h| h.to == to) {
            Some(h) => {
                if !task.is_empty() && !h.tasks.contains(&task) {
                    h.tasks.push(task);
                }
            }
            None => live.push(crate::engine::r2::footlines::Handout { to, paths: vec![], tasks: if task.is_empty() { vec![] } else { vec![task] } }),
        }
    }
    live.into_iter()
        .filter(|h| !duty_closed(vget(reg, &h.to)))
        .map(|h| {
            let job = [vtext(vget(vget(reg, &h.to), "job")), vtext(vget(vget(roster, &h.to), "job")), vtext(vget(vget(roster, &h.to), "role"))].into_iter().find(|j| !j.trim().is_empty()).unwrap_or_default();
            let duty = whole_duty(&job, defs).map(|d| d.text).unwrap_or_default();
            Holder { name: h.to, role: job, duty, paths: h.paths, tasks: h.tasks }
        })
        .collect()
}

/// The holders as {{holders}} reads in the don't-do: each one's name, what it has, and its role's own duty text unchanged.
pub fn holders_text(hs: &[Holder]) -> String {
    hs.iter()
        .map(|h| {
            let ps: Vec<String> = h.paths.iter().map(|p| format!("/{p}")).collect();
            let tasks = if h.tasks.is_empty() { String::new() } else { format!(" ({})", h.tasks.join("; ")) };
            let role = if h.role.is_empty() { String::new() } else if h.duty.is_empty() { format!(", as {}", h.role) } else { format!(", as {}: {}", h.role, h.duty) };
            format!("{} has {}{}{}", h.name, if ps.is_empty() { "its part".to_string() } else { ps.join(", ") }, tasks, role)
        })
        .collect::<Vec<_>>()
        .join(" ; ")
}

fn holders_of(me: &str) -> Vec<Holder> {
    let reg = load_json(Path::new(&sessions_path()), json!({}));
    let roster = load_json(Path::new(&swarm_path()), json!({}));
    duty_holders(vget(&reg, me), &reg, &roster, &l1_duties(None))
}

/// The holders of what session `me` handed out, now ('' while nothing is held).
pub fn holders_now(me: &str) -> String {
    holders_text(&holders_of(me))
}

/// Why DUTY_SIGNAL holds for `me` ('' while nothing it handed out is held).
pub fn handed_out_reason(me: &str) -> String {
    let hs = holders_of(me);
    if hs.is_empty() {
        return String::new();
    }
    format!("this session handed work to {}", hs.iter().map(|h| h.name.as_str()).collect::<Vec<_>>().join(", "))
}

// Comment (decision): owner 2026-12-30 (docs/specs/duty-split.md, decision 3): a code read in a handed-out area is held with a ready @MESSAGE to its holder and goes on when the chat gives a reason in the same line; reads while briefing another chat, merging or resolving a conflict are never held
/// Set by the script runner for a script that briefs another chat or works a merge (script_frees_reads), so its reads are never held.
pub static READS_FREE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether a script's own lines make its reads briefing or merge work: @SPLIT, @DELEGATE or @MESSAGE, or a merge, pull or conflict step.
pub fn script_frees_reads(p: &Value) -> bool {
    let briefs = vget(p, "msgs").as_array().into_iter().flatten().any(|m| matches!(vtext(&m[0]).as_str(), "split" | "new session" | "delegate" | "message"));
    let merges = vget(p, "git").as_array().into_iter().flatten().any(|g| { let s = g.to_string().to_lowercase(); s.contains("merge") || s.contains("pull") || s.contains("conflict") });
    briefs || merges
}

/// A read line's '| why: <reason>' part split off: (the line without it, the reason, '' when none).
pub fn split_why(spec: &str) -> (String, String) {
    static WHY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s*\|\s*why:\s*(.*)$").unwrap());
    match WHY.captures(spec) {
        Some(c) => (spec[..c.get(0).unwrap().start()].to_string(), c[1].trim().to_string()),
        None => (spec.to_string(), String::new()),
    }
}

/// The notice for a read of `rel` that one of `hs` holds, with the ready line to its holder (None: nobody holds it).
pub fn read_hold_text(hs: &[Holder], rel: &str) -> Option<String> {
    let rel = rel.trim().trim_start_matches('/');
    // Comment (decision): only a read that lies inside a handed-out area waits; a search of a wider folder that merely contains one handed-out file goes on, or a chat with many hand-outs could hardly search at all
    let h = hs.iter().find(|h| h.paths.iter().any(|p| scope_path_covers(rel, p.trim_start_matches('/'))))?;
    let role = if h.role.is_empty() { String::new() } else { format!(" ({})", h.role) };
    let task = if h.tasks.is_empty() { String::new() } else { format!(", {}", h.tasks.join("; ")) };
    Some(format!("\n=== FILE: /{rel} (HELD: you handed it to {}) ===\n  [READ HELD] {}{role} holds /{rel} now{task}: what you need from it, ask {} instead, with this line (fill in your question):\n  -> @MESSAGE {} | about /{rel}: <what you need to know>\n  -> to read it anyway, end this read line with '| why: <reason>' (a read for a brief, a merge or a conflict is never held)", h.name, h.name, h.name, h.name))
}

/// What a read of `rel` meets: None when it goes on with nothing to say, Some((true, notice)) when it is held, Some((false, note)) when a reason let it through.
pub fn read_hold(rel: &str, why: &str) -> Option<(bool, String)> {
    let me = CURRENT_SESSION.lock().unwrap().clone().unwrap_or_default();
    if me.is_empty() || READS_FREE.load(std::sync::atomic::Ordering::Relaxed) || crate::engine::r1::git_blockers().iter().any(|b| b != "index.lock") {
        return None;
    }
    let text = read_hold_text(&holders_of(&me), rel)?;
    if why.trim().is_empty() {
        return Some((true, text));
    }
    Some((false, format!("  [READ LET THROUGH] /{} is handed out, read anyway: why: {}", rel.trim().trim_start_matches('/'), why.trim())))
}

// Comment (decision): owner 2026-12-30: ONE duty text and its inverted view, never a second text: the holder's own L1 Duty line is its "please do" ([L1-Role]), and the origin's "don't do" wraps that same line through {{holders}}, filled in when it prints, so a holder's name never changes the rule's hash or resets where a session stands in it
pub const DONT_DO: &str = "DON'T DO what you handed out, since another chat has it: {{holders}}. That part is theirs now, so do not do it yourself: what you need from it, ask its holder with @MESSAGE <holder> | <what you need>, and work from their result. It comes back to you by itself when they give it back (@RETURN) or their role ends.";

/// The built-in layered rule 'duty/handed-out': empty while this session holds all its own work, the don't-do while DUTY_SIGNAL holds, and back by itself once it no longer does.
pub fn duty_skill() -> Value {
    json!({"id": "duty", "builtin": true, "rules": [{"id": "handed-out", "layers": [
        {"id": "own", "text": "", "exits": [{"when": {"any": [DUTY_SIGNAL]}, "go": "next"}]},
        {"id": "dont-do", "text": DONT_DO, "exits": [{"when": {"none": [DUTY_SIGNAL]}, "go": "first"}]}
    ]}]})
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: &str = "- **L1 Duty - `[ui-advisor]` (accepted):** `delivers a design; ends when accepted`\n- **L1 Duty - `[developer]`:** `delivers code; ends when merged`\n";

    fn check(rec: &Value, arg: &str, pending: &[String], known: bool) -> Option<String> {
        report_problem("me", rec, &parse_report(arg).unwrap(), &l1_duties(Some(RULES)), pending, known, &Value::Null)
    }

    fn no_stand_in<T>(f: impl FnOnce() -> T) -> T {
        let _s = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let was = std::env::var("LLM_HARNESS_ROLE").ok();
        std::env::remove_var("LLM_HARNESS_ROLE");
        let out = f();
        if let Some(w) = was {
            std::env::set_var("LLM_HARNESS_ROLE", w);
        }
        out
    }

    fn script() -> Value {
        json!({"session": "page-dev", "scope": {"aim": "x", "paths": ["a.rs"]}, "ops": [{"op": "hunk"}], "git": [{"kind": "commit"}], "probes": [["/a.rs"]], "team": ["propose", "list"],
               "msgs": [["message", "lead | hi"], ["split", "w2 | aim | | brief"], ["delegate", "w3 | a.rs | x"]]})
    }

    #[test]
    fn a_session_with_no_role_keeps_its_reads_and_messages_and_nothing_else() {
        no_stand_in(|| {
            let reg = json!({"page-dev": {"aim": "build the page"}});
            let mut p = script();
            assert!(role_gate(&mut p, "page-dev", &reg, &l1_duties(Some(RULES))));
            assert!(p["scope"].is_null() && p["ops"] == json!([]) && p["git"] == json!([]) && p["team"] == json!(["list"]));
            assert_eq!(p["msgs"], json!([["message", "lead | hi"]]));
            assert_eq!(p["probes"], json!([["/a.rs"]]), "reads stay");
            let line = role_not_picked("page-dev", "build the page", &["edits"], &l1_duties(Some(RULES)));
            assert!(line.contains("ROLE NOT PICKED") && line.contains("'@ROLE <name>'") && line.contains("suggest '@ROLE developer'") && line.contains("\n    ui-advisor: delivers a design"), "{line}");
        });
    }

    #[test]
    fn a_role_recorded_or_the_suites_stand_in_lets_the_script_through() {
        no_stand_in(|| {
            let mut p = script();
            assert!(!role_gate(&mut p, "page-dev", &json!({"page-dev": {"job": "developer"}, "w3": {"job": "qa"}}), &[]));
            assert_eq!(p, script());
            std::env::set_var("LLM_HARNESS_ROLE", "developer");
            let mut p = script();
            let reg = json!({"page-dev": {}});
            assert!(!role_gate(&mut p, "page-dev", &reg, &[]));
            assert_eq!(p, script());
            assert!(reg["page-dev"].get("job").is_none(), "the stand-in is never written");
            std::env::remove_var("LLM_HARNESS_ROLE");
            let mut p = script();
            assert!(role_gate(&mut p, "page-dev", &json!({"page-dev": {}}), &[]), "an existing record without a job is held at its next script");
        });
    }

    #[test]
    fn work_is_not_handed_to_a_session_with_no_role() {
        no_stand_in(|| {
            let mut p = script();
            assert!(!role_gate(&mut p, "page-dev", &json!({"page-dev": {"job": "developer"}, "w3": {"aim": "x"}}), &[]));
            assert_eq!(p["msgs"], json!([["message", "lead | hi"], ["split", "w2 | aim | | brief"]]));
            let mut rec = json!({});
            crate::engine::r2::team::member_facts(&json!({"role": "page developer"}), &mut rec);
            assert_eq!(gate_job(&rec), "page developer", "a worker the approved team names gets its role word as it is");
            let mut rec = json!({});
            crate::engine::r2::team::member_facts(&json!({"role": "worker"}), &mut rec);
            assert_eq!(gate_job(&rec), "", "a privilege word is no role");
            assert_eq!(gate_job(&json!({"job": "worker+advisor"})), "");
        });
    }

    #[test]
    fn a_job_finds_its_definition_by_name_or_last_words() {
        let d = l1_duties(Some(RULES));
        assert_eq!(d.len(), 2);
        assert!(duty_def("UI advisor", &d).unwrap().accepted);
        assert_eq!(duty_def("UI developer", &d).unwrap().name, "developer");
        assert!(duty_def("gardener", &d).is_none());
        let def = |n: &str, accepted: bool| DutyDef { name: n.into(), accepted, text: format!("delivers {n} work") };
        let d = [def("leader", false), def("developer", false), def("ba", true)];
        let both = whole_duty("Leader+Developer", &d).unwrap();
        assert_eq!((both.name.as_str(), both.accepted, both.text.as_str()), ("leader+developer", false, "as leader: delivers leader work | as developer: delivers developer work"));
        assert!(whole_duty("ba+developer", &d).unwrap().accepted, "one part the user accepts is enough");
        assert_eq!(whole_duty("developer", &d).unwrap().text, "delivers developer work");
        assert!(whole_duty("leader+gardener", &d).is_none() && whole_duty("leader+leader", &d).is_none() && whole_duty("leader+", &d).is_none());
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
        let none = no_stand_in(|| duty_rule(&json!({"aim": "lead the port"}), &d));
        assert!(none.contains("NO ROLE PICKED YET") && none.contains("your aim suggests '@ROLE leader'") && none.contains("ui-advisor: delivers a design") && none.contains("'@ROLE <name> | delivers <what> | ends when <when>'"), "{none}");
        assert!(no_stand_in(|| duty_rule(&json!({"job": "worker"}), &d)).contains("NO ROLE PICKED YET"), "a privilege as job is no role");
        assert_eq!(job_hint("x", "coordinate the workers"), Some("leader"));
        // Comment (invariant): the variable is the whole process's, so it is set only under no_stand_in's lock; set outside it, another test cleared it in between and this one failed now and then
        let (g, r) = no_stand_in(|| {
            std::env::set_var("LLM_HARNESS_ROLE", "developer");
            let seen = (gate_job(&json!({})), recorded_job(&json!({})));
            std::env::remove_var("LLM_HARNESS_ROLE");
            seen
        });
        assert!(g == "developer" && r.is_empty(), "the stand-in lets the gate through and is never a pick");
        assert!(no_stand_in(|| desk_role_hold(&json!({"session": "nobody-here-zz"}))), "no role, no @ROLE: nothing reaches the desk");
        assert!(no_stand_in(|| desk_role_hold(&json!({"session": "nobody-here-zz", "role": "list"}))), "@ROLE list picks nothing");
        assert!(!no_stand_in(|| desk_role_hold(&json!({"session": "nobody-here-zz", "role": "developer"}))), "a script that picks a role may reach the desk");
        assert!(role_not_picked("x", "tidy things", &["edits"], &d).contains("nothing in your name or aim points to one"));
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

#[cfg(test)]
mod duty_split_tests {
    use super::*;

    const RULES: &str = "- **L1 Duty - `[developer]`:** `delivers code; ends when merged`\n";

    #[test]
    fn a_handed_out_part_names_its_holder_with_its_own_duty_text_until_it_comes_back() {
        let d = l1_duties(Some(RULES));
        let reg = json!({"lead": {"job": "developer", "delegated": [{"to": "dev", "paths": ["a.rs"], "task": "build a"}, {"to": "gone", "paths": ["g.rs"], "task": "g"}]},
                         "dev": {"job": "UI developer", "scope": {"paths": ["a.rs"]}}, "gone": {"job": "developer", "scope": null}});
        let hs = duty_holders(&reg["lead"], &reg, &json!({}), &d);
        assert_eq!(hs.len(), 1, "a hand-out whose files came back is no longer held");
        assert_eq!(holders_text(&hs), "dev has /a.rs (build a), as UI developer: delivers code; ends when merged");
        let mut ended = reg.clone();
        ended["dev"]["duty"] = json!({"state": "handed", "to": "qa"});
        assert!(duty_holders(&ended["lead"], &ended, &json!({}), &d).is_empty(), "a holder whose role ended holds nothing");
        let mut back = reg.clone();
        back["dev"]["scope"] = Value::Null;
        assert!(duty_holders(&back["lead"], &back, &json!({}), &d).is_empty(), "@RETURN gives the please-do back");
        let worker = json!({"lead": {"delegated": [{"to": "w1", "paths": ["b.rs"], "task": "b"}]}});
        assert_eq!(holders_text(&duty_holders(&worker["lead"], &worker, &json!({"w1": {"role": "developer"}}), &d)), "w1 has /b.rs (b), as developer: delivers code; ends when merged", "a swarm worker's role comes from the roster");
    }

    #[test]
    fn a_duty_split_out_without_files_counts_until_it_comes_back() {
        let d = l1_duties(Some(RULES));
        let reg = json!({"lead": {"delegated": [{"to": "qa1", "paths": [], "task": "review a"}, {"to": "gone", "paths": [], "task": "x"}]}, "qa1": {"job": "developer"}});
        assert_eq!(holders_text(&duty_holders(&reg["lead"], &reg, &json!({}), &d)), "qa1 has its part (review a), as developer: delivers code; ends when merged", "a session no longer here holds nothing");
        let mut ended = reg.clone();
        ended["qa1"]["duty"] = json!({"state": "ended"});
        assert!(duty_holders(&ended["lead"], &ended, &json!({}), &d).is_empty());
    }

    #[test]
    fn a_read_of_a_handed_out_file_is_held_with_a_ready_line_and_a_reason_lets_it_through() {
        let hs = vec![Holder { name: "dev".into(), role: "developer".into(), duty: String::new(), paths: vec!["src/a.rs".into(), "web".into()], tasks: vec!["build a".into()] }];
        let t = read_hold_text(&hs, "/src/a.rs").unwrap();
        assert!(t.contains("[READ HELD] dev (developer) holds /src/a.rs now, build a") && t.contains("-> @MESSAGE dev | about /src/a.rs: <what you need to know>") && t.contains("'| why: <reason>'"), "{t}");
        assert!(read_hold_text(&hs, "web/page.vue").is_some(), "a file inside a handed-out folder is held too");
        assert!(read_hold_text(&hs, "src/b.rs").is_none() && read_hold_text(&[], "src/a.rs").is_none());
        assert!(read_hold_text(&hs, "src").is_none(), "a search of a folder that only contains a handed-out file goes on");
        assert_eq!(split_why("/a.rs | Lines | all | why: the merge result"), ("/a.rs | Lines | all".to_string(), "the merge result".to_string()));
        assert_eq!(split_why("/a.rs | Lines | all"), ("/a.rs | Lines | all".to_string(), String::new()));
        assert!(script_frees_reads(&json!({"msgs": [["split", "w | a | | b"]]})) && script_frees_reads(&json!({"git": [{"kind": "merge", "ref": "x"}]})));
        assert!(!script_frees_reads(&json!({"msgs": [["ping", ""]], "git": [{"kind": "commit"}]})));
    }

    #[test]
    fn the_dont_do_moves_on_the_signal_and_its_hash_holds_no_name() {
        use crate::engine::r4::layered::{layer_step, layer_view};
        use crate::engine::r4::rule_ops::layer_rule_hash;
        let r = duty_skill()["rules"][0].clone();
        let h = layer_rule_hash(&r);
        let (pos, _) = layer_step(&r, None, &[DUTY_SIGNAL.to_string()], None);
        assert_eq!(pos["at"], json!("dont-do"));
        let (texts, _) = layer_view(&r, Some(&pos));
        let text = texts[0].as_str().unwrap().to_string();
        let fill = |who: &str| layered_content::engine::fill_vars(&text, &|n: &str| (n == "holders").then(|| format!("{who} has /a.rs")));
        assert!(fill("dev").contains("another chat has it: dev has /a.rs.") && fill("qa1").contains("qa1 has /a.rs"));
        assert!(!text.contains("dev") && layer_rule_hash(&r) == h, "the rule keeps {{{{holders}}}}, so its hash never holds a name");
        let (back, _) = layer_step(&r, Some(&pos), &[], None);
        assert_eq!(back["at"], json!("own"), "nothing held any more: the don't-do goes by itself");
    }
}
