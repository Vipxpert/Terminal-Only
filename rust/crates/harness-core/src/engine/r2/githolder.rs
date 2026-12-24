// /llm_harness/rust/crates/harness-core/src/engine/r2/githolder.rs
// docs/specs/team-and-roles.md 1d: the one session of a git project that holds the shared git duty (merge into the base branch, push it, tag, changelog).

use super::pyutil::*;
use super::stubs::*;
use crate::engine::common::*;
use serde_json::{json, Value};
use std::path::Path;

/// The key in the project's shared state.json; the page reads {session, since, by} from it.
pub const KEY: &str = "git_holder";

// Comment (decision): the team module's idle line (30 minutes with no script), so a quiet holder is never declared dead: idle only lets the owner be asked, and the owner can move the duty at any time
pub const IDLE_SECS: f64 = super::team::TEAM_IDLE_SECS;

/// The git_holder record in the shared state, or None when no session holds it yet.
pub fn record(state: &Value) -> Option<Value> {
    let r = vget(state, KEY);
    if r.is_object() { Some(r.clone()) } else { None }
}

/// The holding session's name, or None (also while a handed duty waits for the next session).
pub fn holder(state: &Value) -> Option<String> {
    record(state).map(|r| vtext(vget(&r, "session"))).filter(|s| !s.is_empty())
}

/// A new record: by is first, owner or handed.
pub fn make(session: &str, by: &str, now_ts: f64) -> Value {
    json!({"session": session, "since": now_ts, "by": by})
}

/// Who holds the duty for this chat: a swarm worker's leader ('<leader>/<worker>' in LLM_HARNESS_SWARM_WORKER), else the chat itself.
pub fn duty_session(me: &str, worker_env: Option<&str>) -> String {
    match worker_env.and_then(|w| w.split_once('/')).map(|(l, _)| l.trim()) {
        Some(l) if !l.is_empty() => l.to_string(),
        _ => me.to_string(),
    }
}

/// A run of session `me`: the record to save when it changes, and the line to print (None prints nothing).
pub fn settle(state: &Value, reg: &Value, me: &str, worker_env: Option<&str>, now_ts: f64) -> Option<(Value, Option<String>)> {
    let cur = record(state);
    match cur {
        None => {
            let duty = duty_session(me, worker_env);
            // Comment (decision): a project that ran before the git holder existed already has several sessions; a session with the leader role holds it for the others, else the session that runs first, and it is told so; a project with one session hears nothing
            let leader = if duty == me { leader_in(reg, me) } else { None };
            let who = leader.unwrap_or(duty.clone());
            let others = reg.as_object().map_or(0, |o| o.keys().filter(|k| k.as_str() != me).count());
            let say = if others > 0 && who == me { Some(format!("=== GIT HOLDER: this session now holds the shared git duty (merging into the base branch, pushing it, tagging, the changelog), as the first session to run since the project has a git holder; the owner moves it with one y ===")) } else { None };
            Some((make(&who, "first", now_ts), say))
        }
        Some(r) => {
            let s = vtext(vget(&r, "session"));
            if !s.is_empty() || duty_session(me, worker_env) != me {
                return None;
            }
            let from = vtext(vget(&r, "from"));
            let say = format!("=== GIT HOLDER: {} ended without naming who takes the shared git duty, so this session, the next to open, now holds it (merging into the base branch, pushing it, tagging, the changelog); the owner moves it with one y ===", if from.is_empty() { "the last holder".to_string() } else { from });
            Some((make(me, "handed", now_ts), Some(say)))
        }
    }
}

/// The first session of `reg` other than `me` whose roles include leader, by name.
fn leader_in(reg: &Value, me: &str) -> Option<String> {
    let o = reg.as_object()?;
    let mut names: Vec<&String> = o.keys().filter(|k| k.as_str() != me).collect();
    names.sort();
    names.into_iter().find(|n| vget(&o[n.as_str()], "roles").as_array().map_or(false, |a| a.iter().any(|x| x.as_str() == Some("leader")))).cloned()
}

/// The holder `ending` ends or is unclaimed: the record that hands the duty to `named`, or waits for the next session; None when `ending` does not hold it.
pub fn hand_on(state: &Value, ending: &str, named: Option<&str>, now_ts: f64) -> Option<Value> {
    if holder(state).as_deref() != Some(ending) {
        return None;
    }
    Some(match named.map(str::trim).filter(|n| !n.is_empty() && *n != ending) {
        Some(n) => make(n, "handed", now_ts),
        None => json!({"session": "", "since": now_ts, "by": "handed", "from": ending}),
    })
}

/// What a session that is not the holder may do about the duty.
#[derive(Debug, PartialEq)]
pub enum Take {
    /// It holds the duty already.
    Held,
    /// Ask the owner this one question; a y moves the duty.
    Ask(String),
    /// Refused: the holder is active; the reason names it.
    Refuse(String),
}

/// `me` asks for the duty (explicit) or runs an action only the holder may run (not explicit): held, the owner's question, or refused while the holder is active.
pub fn may_take(state: &Value, reg: &Value, me: &str, explicit: bool, now_ts: f64) -> Take {
    let Some(h) = holder(state) else {
        return Take::Ask(format!("No session holds the git duty. Give it to {me}? [y/N]: "));
    };
    if h == me {
        return Take::Held;
    }
    let idle = holder_idle(reg, &h, now_ts);
    if explicit || idle.is_some() {
        let quiet = match idle {
            Some(m) => format!(", quiet for {m}m"),
            None => String::new(),
        };
        return Take::Ask(format!("{me} asks for the git duty held by {h}{quiet}. Move it to {me}? [y/N]: "));
    }
    Take::Refuse(format!("only the git holder runs this, and {h} holds the duty and is active; ask for it with @GIT_HOLDER take (the owner answers one y), or let {h} do it"))
}

/// Minutes the holder has been quiet when that is past IDLE_SECS (or unclaimed), else None; a holder this checkout's registry does not know counts as active.
pub fn holder_idle(reg: &Value, h: &str, now_ts: f64) -> Option<i64> {
    let r = vget(reg, h);
    if !r.is_object() {
        return None;
    }
    let last = py_float(vget(r, "last_active"));
    let quiet = now_ts - last;
    if truthy(vget(r, "unclaimed")) || last <= 0.0 || quiet >= IDLE_SECS {
        Some((quiet.max(0.0) / 60.0).floor() as i64)
    } else {
        None
    }
}

/// The footer line other chats see in place of the full list: the holder and the counts.
pub fn short_line(h: &str, others: usize, free_files: usize) -> String {
    format!("  git holder: {} holds the shared git duty | {} other session(s) with unfinished work, {} file(s) changed by no session (the holder sees them all; @SESSIONS lists them)", h, others, free_files)
}

/// The shared state.json path (SHARED_DIR, read by every worktree of the repository).
fn state_file() -> String {
    g(&STATE_PATH)
}

/// Write only the git_holder key of the shared state; the caller holds state_lock.
pub fn store_unlocked(rec: &Value) {
    let sp = state_file();
    let mut cur = load_json(Path::new(&sp), json!({}));
    if !cur.is_object() {
        cur = json!({});
    }
    cur[KEY] = rec.clone();
    let _ = save_json(Path::new(&sp), &cur);
}

/// The shared state as on disk now.
pub fn load() -> Value {
    load_json(Path::new(&state_file()), json!({}))
}

/// Hook for touch_session, which already holds state_lock: settles the holder for this run and prints its line, if any. Git mode only.
pub fn on_touch(reg: &Value, me: &str) {
    if g(&MODE) != "git" || me.is_empty() {
        return;
    }
    let env = std::env::var("LLM_HARNESS_SWARM_WORKER").ok();
    if let Some((rec, say)) = settle(&load(), reg, me, env.as_deref(), now()) {
        store_unlocked(&rec);
        if let Some(s) = say {
            println!("{s}");
        }
    }
}

/// Hook for @SESSION_END and @UNCLAIM of `ending` (takes state_lock itself): hands the duty to `named`, or leaves it for the next session.
pub fn on_end(ending: &str, named: Option<&str>) {
    if g(&MODE) != "git" {
        return;
    }
    let Ok(_lock) = super::state::state_lock("git_holder_end") else { return };
    if let Some(rec) = hand_on(&load(), ending, named, now()) {
        let to = vtext(vget(&rec, "session"));
        store_unlocked(&rec);
        println!("  [GIT HOLDER] {} handed the shared git duty to {}", ending, if to.is_empty() { "the next session that opens".to_string() } else { to });
    }
}

/// The owner's y moved the duty to `to` (takes state_lock itself).
pub fn apply_move(to: &str) {
    let Ok(_lock) = super::state::state_lock("git_holder_move") else { return };
    store_unlocked(&make(to, "owner", now()));
    println!("  [GIT HOLDER] {} now holds the shared git duty (moved by the owner)", to);
}

/// `me` asks for the duty: manual chat asks [y/N] at the terminal, auto-shell names the desk option; -> Ok(true) when it moved or is held.
pub fn take(reg: &Value, me: &str, explicit: bool) -> Result<bool, String> {
    match may_take(&load(), reg, me, explicit, now()) {
        Take::Held => Ok(true),
        Take::Refuse(why) => Err(why),
        Take::Ask(q) => {
            if crate::engine::r1::stubs::agent_mode() {
                return Err(format!("the owner moves the git duty: send '@DESK --git-holder {me}' (the user answers y in the desk tab)"));
            }
            let ans = ask_line(&q).unwrap_or_default();
            if ans.trim().eq_ignore_ascii_case("y") || ans.trim().eq_ignore_ascii_case("yes") {
                apply_move(me);
                Ok(true)
            } else {
                Err("the owner did not move the git duty".into())
            }
        }
    }
}

/// The unfinished-work rows a chat that is not the holder sees: its own row, rows of sessions it waits on, and the holder line; None leaves the full list (the holder, a single session, no holder yet).
pub fn shorten_rows(rows: &[String], reg: &Value, current: &str, h: Option<&str>) -> Option<Vec<String>> {
    let h = h.filter(|h| *h != current)?;
    if reg.as_object().map_or(0, |o| o.len()) <= 1 {
        return None;
    }
    let me = vget(reg, current);
    let mut near: Vec<String> = vec![current.to_string()];
    if let Some(a) = vget(me, "waiting").as_array() {
        near.extend(a.iter().map(|w| vtext(vget(w, "owner"))).filter(|s| !s.is_empty()));
    }
    let mut keep = vec![];
    let (mut others, mut free) = (0usize, 0usize);
    for r in rows {
        let name = r.trim_start().split([' ', '|']).next().unwrap_or("");
        if r.trim_start().starts_with("changed by no session:") {
            free = r.split(": ").nth(1).and_then(|t| t.split(' ').next()).and_then(|n| n.parse().ok()).unwrap_or(0);
        } else if near.iter().any(|n| n == name) {
            keep.push(r.clone());
        } else {
            others += 1;
        }
    }
    if others == 0 && free == 0 {
        return Some(keep);
    }
    keep.push(short_line(h, others, free));
    Some(keep)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_session_holds_it_silently() {
        let (rec, say) = settle(&json!({}), &json!({"solo": {}}), "solo", None, 5.0).unwrap();
        assert_eq!(rec, json!({"session": "solo", "since": 5.0, "by": "first"}));
        assert!(say.is_none());
        assert!(settle(&json!({KEY: rec}), &json!({"solo": {}}), "solo", None, 6.0).is_none());
    }

    #[test]
    fn a_worker_records_its_leader_and_a_leader_wins_the_upgrade() {
        let (rec, _) = settle(&json!({}), &json!({}), "w1", Some("lead/w1"), 1.0).unwrap();
        assert_eq!(vtext(&rec["session"]), "lead");
        let reg = json!({"a": {}, "boss": {"roles": ["leader"]}});
        let (rec, say) = settle(&json!({}), &reg, "a", None, 1.0).unwrap();
        assert_eq!(vtext(&rec["session"]), "boss");
        assert!(say.is_none());
        let (rec, say) = settle(&json!({}), &json!({"a": {}, "b": {}}), "a", None, 1.0).unwrap();
        assert_eq!(vtext(&rec["session"]), "a");
        assert!(say.unwrap().contains("first session"));
    }

    #[test]
    fn an_ending_holder_hands_it_on() {
        let st = json!({KEY: make("a", "first", 1.0)});
        assert!(hand_on(&st, "b", None, 2.0).is_none());
        assert_eq!(hand_on(&st, "a", Some("c"), 2.0).unwrap(), make("c", "handed", 2.0));
        let waiting = hand_on(&st, "a", None, 2.0).unwrap();
        let st2 = json!({KEY: waiting});
        assert!(holder(&st2).is_none());
        assert!(settle(&st2, &json!({}), "w", Some("x/w"), 3.0).is_none());
        let (rec, say) = settle(&st2, &json!({}), "next", None, 3.0).unwrap();
        assert_eq!(rec, make("next", "handed", 3.0));
        assert!(say.unwrap().contains("a ended"));
    }

    #[test]
    fn idle_only_allows_the_question() {
        let st = json!({KEY: make("h", "first", 0.0)});
        let busy = json!({"h": {"last_active": 1000.0}});
        assert_eq!(may_take(&st, &busy, "h", false, 1010.0), Take::Held);
        assert!(matches!(may_take(&st, &busy, "x", false, 1010.0), Take::Refuse(r) if r.contains("h holds")));
        assert!(matches!(may_take(&st, &busy, "x", true, 1010.0), Take::Ask(_)));
        let quiet = json!({"h": {"last_active": 1000.0}});
        assert!(matches!(may_take(&st, &quiet, "x", false, 1000.0 + IDLE_SECS + 60.0), Take::Ask(q) if q.contains("quiet for")));
        assert!(matches!(may_take(&st, &json!({}), "x", false, 5.0), Take::Refuse(_)));
    }

    #[test]
    fn others_see_a_short_list_naming_the_holder() {
        let rows = vec!["  me (this chat) | aim: x | chat: c | holds files".to_string(), "  b | aim: y | chat: c | 2 changed".to_string(), "  changed by no session: 3 file(s) not committed: /a".to_string()];
        let reg = json!({"me": {}, "b": {}, "h": {}});
        let short = shorten_rows(&rows, &reg, "me", Some("h")).unwrap();
        assert_eq!(short.len(), 2);
        assert!(short[0].starts_with("  me (this chat)"));
        assert!(short[1].contains("h holds") && short[1].contains("1 other session(s)") && short[1].contains("3 file(s)"));
        assert!(shorten_rows(&rows, &reg, "h", Some("h")).is_none());
        assert!(shorten_rows(&rows, &json!({"me": {}}), "me", Some("h")).is_none());
    }
}
