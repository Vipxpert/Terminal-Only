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
            let duty = if is_release(reg, me) { me.to_string() } else { duty_session(me, worker_env) };
            // Comment (decision): a project that ran before the git holder existed already has several sessions; a session with the leader role holds it for the others, else the session that runs first, and it is told so; a project with one session hears nothing
            let leader = if duty == me { leader_in(reg, me) } else { None };
            let who = leader.unwrap_or(duty.clone());
            let say = if !live_others(reg, me, now_ts).is_empty() && who == me { Some(format!("=== GIT HOLDER: this session now holds the shared git duty (merging into the base branch, pushing it, tagging, the changelog), as the first session to run since the project has a git holder; the owner moves it with one y ===")) } else { None };
            Some((make(&who, "first", now_ts), say))
        }
        Some(r) => {
            let s = vtext(vget(&r, "session"));
            // Comment (decision): docs/specs/team-and-roles.md 1d: a session opened with the role release takes the duty along by the same y of the owner that opened it; only a duty given before that session opened moves, so an owner who later moves it elsewhere is not overruled
            let opened = py_float(vget(vget(reg, me), "created")).max(py_float(vget(vget(reg, me), "claimed_at")));
            if s != me && is_release(reg, me) && py_float(vget(&r, "since")) < opened {
                let say = format!("=== GIT HOLDER: this release session took the shared git duty along from {} (merging into the base branch, pushing it, tagging, the changelog): follow @PLAYBOOK release ===", if s.is_empty() { "nobody".to_string() } else { s });
                return Some((make(me, "owner", now_ts), Some(say)));
            }
            if !s.is_empty() || duty_session(me, worker_env) != me {
                return None;
            }
            let from = vtext(vget(&r, "from"));
            // Comment (decision): an ended or unclaimed session that comes back under its own name, or a project where no other session is live, takes the duty back silently, so a project run one chat at a time notices nothing
            if from == me || live_others(reg, me, now_ts).is_empty() {
                return Some((make(me, "handed", now_ts), None));
            }
            let say = format!("=== GIT HOLDER: {} ended without naming who takes the shared git duty, so this session, the next to open, now holds it (merging into the base branch, pushing it, tagging, the changelog); the owner moves it with one y ===", if from.is_empty() { "the last holder".to_string() } else { from });
            Some((make(me, "handed", now_ts), Some(say)))
        }
    }
}

/// True when session `me` holds the role release (its job).
pub fn is_release(reg: &Value, me: &str) -> bool {
    let r = vget(reg, me);
    ["job", "lens"].iter().any(|k| vtext(vget(r, k)).trim().eq_ignore_ascii_case("release"))
}

/// Seconds after which a session counts as gone for the holder's notices: the session list's IDLE line (3 days).
pub const LIVE_SECS: f64 = 3.0 * 86400.0;

/// The sessions of `reg` other than `me` that are claimed and ran within LIVE_SECS: the "other sessions" every notice and the short footer count.
pub fn live_others(reg: &Value, me: &str, now_ts: f64) -> Vec<String> {
    let Some(o) = reg.as_object() else { return vec![] };
    o.iter().filter(|(n, r)| n.as_str() != me && !truthy(vget(r, "unclaimed")) && now_ts - py_float(vget(r, "last_active")) < LIVE_SECS).map(|(n, _)| n.clone()).collect()
}

/// The first session of `reg` other than `me` whose roles include leader, by name.
fn leader_in(reg: &Value, me: &str) -> Option<String> {
    let o = reg.as_object()?;
    let mut names: Vec<&String> = o.keys().filter(|k| k.as_str() != me).collect();
    names.sort();
    names.into_iter().find(|n| crate::engine::r3::roles::session_roles(&o[n.as_str()], Some(reg), Some(n.as_str())).iter().any(|x| x == "leader")).cloned()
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
            _ if truthy(vget(vget(reg, &h), "gone")) => ", a session this project no longer has".to_string(),
            Some(m) => format!(", quiet for {m}m"),
            None => String::new(),
        };
        return Take::Ask(format!("{me} asks for the git duty held by {h}{quiet}. Move it to {me}? [y/N]: "));
    }
    // Comment (decision): PM-824 (2026-12-30): a manual chat was told to send '@DESK --git-holder', which does nothing there
    let way = if crate::engine::r1::stubs::agent_mode() { format!("@DESK --git-holder {me}") } else { "@GIT_HOLDER take".to_string() };
    Take::Refuse(format!("only the git holder runs this, and {h} holds the duty and is active; ask for it with '{way}' (the owner answers one y), or let {h} do it"))
}

/// `reg` with the holder's record in it: this checkout's own, else the newest one of the project's other checkouts, else {"gone": true}.
// Comment (decision): PM-824 (2026-12-30): a holder no checkout knows (its chat was renamed or removed) counted as active, so nobody could push the base branch any more and no question was asked; a holder that only another worktree knows is judged by its record there
pub fn with_holder(state: &Value, reg: &Value, others: &dyn Fn() -> Vec<Value>) -> Value {
    let mut out = if reg.is_object() { reg.clone() } else { json!({}) };
    let Some(h) = holder(state).filter(|h| !vget(reg, h).is_object()) else { return out };
    let found = others().iter().map(|r| vget(r, &h).clone()).filter(Value::is_object).max_by(|a, b| py_float(vget(a, "last_active")).total_cmp(&py_float(vget(b, "last_active"))));
    out[h.as_str()] = found.unwrap_or_else(|| json!({"gone": true}));
    out
}

/// The session lists of the project's checkouts.
fn checkout_registries() -> Vec<Value> {
    crate::engine::r3::messages::sibling_checkouts().into_iter().map(|(_, state)| load_json(&Path::new(&state).join("sessions.json"), json!({}))).collect()
}

/// Minutes the holder has been quiet when that is past IDLE_SECS (or unclaimed), else None; a holder this checkout's registry does not know counts as active.
pub fn holder_idle(reg: &Value, h: &str, now_ts: f64) -> Option<i64> {
    let r = vget(reg, h);
    if !r.is_object() {
        return None;
    }
    if truthy(vget(r, "gone")) {
        return Some(0);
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

/// state_lock, or a no-op guard when this process already holds it.
pub(super) fn lock_unless_held(by: &str) -> Option<Option<super::state::FileLock>> {
    // Comment (constraint): state_lock is an OS file lock, and taking it again from the same process through another handle waits for itself until the timeout; the session-end and unclaim paths may already hold it
    if super::LOCK_DEPTH.load(std::sync::atomic::Ordering::SeqCst) > 0 {
        return Some(None);
    }
    super::state::state_lock(by).ok().map(Some)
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
    let Some(_lock) = lock_unless_held("git_holder_end") else { return };
    if let Some(rec) = hand_on(&load(), ending, named, now()) {
        let to = vtext(vget(&rec, "session"));
        store_unlocked(&rec);
        let reg = load_json(Path::new(&super::sessions::sessions_path()), json!({}));
        if to.is_empty() && live_others(&reg, ending, now()).is_empty() {
            return;
        }
        println!("  [GIT HOLDER] {} handed the shared git duty to {}", ending, if to.is_empty() { "the next session that opens".to_string() } else { to });
    }
}

/// Moves the shared git duty in `state` from `old` to `new`, only when `old` currently holds it; keeps its `since` and `by`. -> whether it moved.
pub fn rename_holder(state: &mut Value, old: &str, new: &str) -> bool {
    if old.is_empty() || new.is_empty() || old == new || holder(state).as_deref() != Some(old) {
        return false;
    }
    if let Some(o) = state.get_mut(KEY).and_then(Value::as_object_mut) {
        o.insert("session".into(), json!(new));
        return true;
    }
    false
}

/// Hook for a session rename (`old` -> `new`): moves the shared git duty on disk only when `old` held it. -> whether it moved.
pub fn on_rename(old: &str, new: &str) -> bool {
    if g(&MODE) != "git" || old.is_empty() || new.is_empty() || old == new {
        return false;
    }
    let Some(_lock) = lock_unless_held("git_holder_rename") else { return false };
    let mut st = load();
    if !rename_holder(&mut st, old, new) {
        return false;
    }
    if let Some(rec) = record(&st) {
        store_unlocked(&rec);
        return true;
    }
    false
}

/// The owner's y moved the duty to `to` (takes state_lock itself). -> whether the state lock was acquired and the move saved.
pub fn apply_move(to: &str) -> bool {
    let Some(_lock) = lock_unless_held("git_holder_move") else {
        println!("  [GIT HOLDER NOT MOVED] could not take the state lock to move the shared git duty to {to}");
        return false;
    };
    store_unlocked(&make(to, "owner", now()));
    println!("  [GIT HOLDER] {} now holds the shared git duty (moved by the owner)", to);
    true
}

/// `me` asks for the duty: manual chat asks [y/N] at the terminal, auto-shell names the desk option; -> Ok(true) when it moved or is held.
pub fn take(reg: &Value, me: &str, explicit: bool) -> Result<bool, String> {
    let st = load();
    match may_take(&st, &with_holder(&st, reg, &checkout_registries), me, explicit, now()) {
        Take::Held => Ok(true),
        Take::Refuse(why) => Err(why),
        Take::Ask(q) => {
            if crate::engine::r1::stubs::agent_mode() {
                return Err(format!("the owner moves the git duty: send '@DESK --git-holder {me}' (the user answers y in the desk tab)"));
            }
            // Comment (constraint): a pasted script arrives on stdin, which has ended by now, so the answer must come from the keyboard itself (ask_console), never from ask_line
            let Some(ans) = crate::engine::r1::journal::ask_console(&q, true) else {
                return Err("nobody could be asked here, since this run has no terminal window of its own: run the script again in a terminal window and answer y there".into());
            };
            if ans.trim().eq_ignore_ascii_case("y") || ans.trim().eq_ignore_ascii_case("yes") {
                if apply_move(me) {
                    Ok(true)
                } else {
                    Err("could not take the state lock to move the shared git duty".into())
                }
            } else {
                Err("the owner did not move the git duty".into())
            }
        }
    }
}

/// The unfinished-work rows a chat that is not the holder sees: its own row, rows of sessions it waits on, and the holder line; None leaves the full list (the holder, a single session, no holder yet).
pub fn shorten_rows(rows: &[String], reg: &Value, current: &str, h: Option<&str>) -> Option<Vec<String>> {
    let h = h.filter(|h| *h != current)?;
    if live_others(reg, current, now()).is_empty() {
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

/// The trailer keys a @GIT_COMMIT block may carry beside its paths; Serves names the todo note or spec file#heading the commit serves (serves.rs).
pub const TRAILERS: [&str; 3] = ["Release-Note", "Docs-Impact", "Serves"];

/// A @GIT_COMMIT block's lines: (paths, trailers); 'Release-Note: <text>' and 'Docs-Impact: readme' are trailers, every other line a path.
pub fn split_commit_lines(lines: &[String]) -> (Vec<String>, Vec<(String, String)>) {
    let mut paths = vec![];
    let mut trailers = vec![];
    for l in lines {
        match l.split_once(':').filter(|(k, _)| TRAILERS.iter().any(|t| t.eq_ignore_ascii_case(k.trim()))) {
            Some((k, v)) => {
                let key = TRAILERS.iter().find(|t| t.eq_ignore_ascii_case(k.trim())).unwrap();
                trailers.push((key.to_string(), v.trim().to_string()));
            }
            None => paths.push(l.clone()),
        }
    }
    (paths, trailers)
}

/// True for a commit subject whose type a release note must cover: feat, fix or perf.
pub fn needs_note(subject: &str) -> bool {
    let t = subject.split([':', '(', '!']).next().unwrap_or("").trim();
    ["feat", "fix", "perf"].contains(&t)
}

/// Why a commit by `me` is refused under the release line, or None; only a session that is not the holder is limited, so the holder and a project with no holder commit as before.
pub fn release_problem(subject: &str, trailers: &[(String, String)], paths: &[String], me: &str, h: Option<&str>) -> Option<String> {
    let h = h.filter(|h| *h != me)?;
    let changelog: Vec<&String> = paths.iter().filter(|p| p.trim_start_matches('/').eq_ignore_ascii_case("CHANGELOG.md")).collect();
    if !changelog.is_empty() {
        return Some(format!("only the git holder ({h}) writes CHANGELOG.md: leave it out of this commit and say what changed for the user in a 'Release-Note: <what changed, and why>' line in the @GIT_COMMIT block; {h} writes the changelog from those lines"));
    }
    let note = trailers.iter().any(|(k, v)| k == "Release-Note" && !v.is_empty());
    if needs_note(subject) && !note {
        let said = subject.split_once(':').map_or(subject, |(_, s)| s).trim();
        return Some(format!("a {} commit by a session that is not the git holder ({h}) carries a release line, so {h} can write the changelog without reading the code: add this line to the @GIT_COMMIT block, worded for the user, and send it again:\n      Release-Note: {said}\n    (and 'Docs-Impact: readme' when the readme is affected; test, chore, docs and refactor commits need none)", subject.split([':', '(']).next().unwrap_or("").trim()));
    }
    None
}

/// The commit message with its trailers and the session that made it: git trailers travel with merges and pushes, so no file of their own is needed.
pub fn commit_message(subject: &str, trailers: &[(String, String)], me: &str) -> String {
    if trailers.is_empty() {
        return subject.to_string();
    }
    let mut lines: Vec<String> = trailers.iter().map(|(k, v)| format!("{k}: {v}")).collect();
    if !me.is_empty() {
        lines.push(format!("Session: {me}"));
    }
    format!("{}\n\n{}", subject, lines.join("\n"))
}

/// git log's format for release_lines: hash, subject and the three trailers, fields split by US, records by RS.
pub const LOG_FORMAT: &str = "%h%x1f%s%x1f%(trailers:key=Release-Note,valueonly,separator=%x20)%x1f%(trailers:key=Docs-Impact,valueonly,separator=%x20)%x1f%(trailers:key=Session,valueonly,separator=%x20)%x1e";

/// One commit since the last tag that the changelog has to account for.
#[derive(Debug, Clone, PartialEq)]
pub struct ReleaseLine {
    pub sha: String,
    pub subject: String,
    /// None when the commit carries no note (made before the release line, or by the holder): the holder reads the change and asks its session, and never guesses.
    pub note: Option<String>,
    pub readme: bool,
    pub session: String,
}

/// git log output in LOG_FORMAT -> the feat, fix and perf commits and every commit with a note, oldest first.
pub fn parse_release_log(out: &str) -> Vec<ReleaseLine> {
    let mut v: Vec<ReleaseLine> = out
        .split('\u{1e}')
        .filter_map(|rec| {
            let f: Vec<&str> = rec.trim_matches(['\n', '\r']).split('\u{1f}').collect();
            if f.len() < 5 || f[0].trim().is_empty() {
                return None;
            }
            let note = Some(f[2].trim().to_string()).filter(|s| !s.is_empty());
            if note.is_none() && !needs_note(f[1]) {
                return None;
            }
            Some(ReleaseLine { sha: f[0].trim().into(), subject: f[1].trim().into(), note, readme: f[3].to_ascii_lowercase().contains("readme"), session: f[4].trim().into() })
        })
        .collect();
    v.reverse();
    v
}

/// The release lines since the last tag (or the whole history when there is none).
pub fn release_lines() -> Vec<ReleaseLine> {
    let (rc, tag, _) = run_git(&["describe", "--tags", "--abbrev=0"]);
    let range = if rc == 0 && !tag.trim().is_empty() { format!("{}..HEAD", tag.trim()) } else { "HEAD".to_string() };
    let (rc, out, _) = run_git(&["log", "--no-merges", &format!("--format={LOG_FORMAT}"), &range]);
    if rc != 0 {
        return vec![];
    }
    let mut lines = parse_release_log(&out);
    let (rc, shas, _) = run_git(&["log", "--no-merges", "--format=%h", &range, "--", "CHANGELOG.md"]);
    if rc == 0 {
        mark_changelog(&mut lines, &splitlines(&shas).into_iter().map(|s| s.trim().to_string()).collect::<Vec<_>>());
    }
    lines
}

/// A commit with no note that changed CHANGELOG.md itself (the holder's own line) counts as noted.
pub fn mark_changelog(lines: &mut [ReleaseLine], shas: &[String]) {
    for l in lines.iter_mut().filter(|l| l.note.is_none() && shas.contains(&l.sha)) {
        l.note = Some("written into CHANGELOG.md by this commit".into());
    }
}

/// The lines printed on request, grouped by session; a commit with no note is marked unknown, never filled in.
pub fn release_lines_text(lines: &[ReleaseLine]) -> Vec<String> {
    let mut sessions: Vec<String> = vec![];
    for l in lines {
        let s = if l.session.is_empty() { "(no session recorded)".to_string() } else { l.session.clone() };
        if !sessions.contains(&s) {
            sessions.push(s);
        }
    }
    let mut out = vec![];
    for s in sessions {
        out.push(format!("  {s}:"));
        for l in lines.iter().filter(|l| (if l.session.is_empty() { "(no session recorded)" } else { l.session.as_str() }) == s) {
            let note = match &l.note {
                Some(n) => n.clone(),
                None => "UNKNOWN: no Release-Note; read the change and ask the session that made it".to_string(),
            };
            out.push(format!("    {} {} | {}{}", l.sha, l.subject, note, if l.readme { " | readme" } else { "" }));
        }
    }
    out
}

/// The holder's footer count: how many release lines wait since the last tag, and how many carry no note.
pub fn release_count_line(lines: &[ReleaseLine]) -> Option<String> {
    if lines.is_empty() {
        return None;
    }
    let unknown = lines.iter().filter(|l| l.note.is_none()).count();
    Some(format!("  release lines since the last tag: {}{}", lines.len(), if unknown > 0 { format!(", {unknown} with no note") } else { String::new() }))
}

/// The card lines of the git holder's directives, printed after the git card in git mode (GIT_CARD itself matches harness.py, which is frozen).
pub const HOLDER_CARD: &str = concat!(
    "  @GIT_RELEASE_LINES                              the commits since the last tag that the changelog must cover, by session, each with its Release-Note (or UNKNOWN: read the change and ask its session); the git holder writes CHANGELOG.md from them\n",
    "  @GIT_HOLDER [take]                              names the session that holds the shared git duty (merges into the base branch, CHANGELOG.md, tags); 'take' asks the owner to move it to this session: y at the terminal in a manual chat, one y in the desk tab in auto-shell\n",
);

/// @GIT_HOLDER [take]: who holds the shared git duty, or `me` asks the owner for it.
pub fn holder_directive(arg: &str, me: &str) -> String {
    if g(&MODE) != "git" {
        return "  [GIT HOLDER] this project is not a git repository, so it has no git holder\n".into();
    }
    match arg.trim() {
        "" => holder_line(holder(&load()).as_deref(), me),
        "take" if me.is_empty() => "  [GIT HOLDER NOT MOVED] '@GIT_HOLDER take' needs an @SESSION line naming the session that takes it\n".into(),
        "take" => {
            let before = holder(&load());
            take_line(take(&super::sessions::load_sessions_synced(), me, true), before.as_deref() == Some(me), me)
        }
        other => format!("  [GIT HOLDER REFUSED] expected '@GIT_HOLDER' or '@GIT_HOLDER take', not '@GIT_HOLDER {other}'\n"),
    }
}

/// Who holds the duty, as bare @GIT_HOLDER says it.
pub fn holder_line(h: Option<&str>, me: &str) -> String {
    match h {
        Some(h) => format!("  [GIT HOLDER] {h} holds the shared git duty{}\n", if h == me { " (this session)" } else { "" }),
        None => "  [GIT HOLDER] no session holds the shared git duty; '@GIT_HOLDER take' asks the owner for it\n".into(),
    }
}

/// What '@GIT_HOLDER take' says: nothing more when the duty just moved (apply_move said so), else that it was held already or why it did not move.
pub fn take_line(r: Result<bool, String>, held_before: bool, me: &str) -> String {
    match r {
        Ok(_) if held_before => format!("  [GIT HOLDER] {me} holds the shared git duty already\n"),
        Ok(_) => String::new(),
        Err(why) => format!("  [GIT HOLDER NOT MOVED] {why}\n"),
    }
}

/// @GIT_RELEASE_LINES: the release lines since the last tag, by session.
pub fn release_lines_directive() -> String {
    if g(&MODE) != "git" {
        return "  [RELEASE LINES] this project is not a git repository, so it has no release lines\n".into();
    }
    release_lines_report(&release_lines())
}

/// The release lines as @GIT_RELEASE_LINES prints them.
pub fn release_lines_report(lines: &[ReleaseLine]) -> String {
    if lines.is_empty() {
        return "=== RELEASE LINES: none since the last tag ===\n".into();
    }
    let unknown = lines.iter().filter(|l| l.note.is_none()).count();
    format!("=== RELEASE LINES SINCE THE LAST TAG: {}{} (by session; the git holder writes CHANGELOG.md from them) ===\n{}\n", lines.len(), if unknown > 0 { format!(", {unknown} with no note") } else { String::new() }, release_lines_text(lines).join("\n"))
}

/// A shared git action that is the holder's alone in a project with a holder.
#[derive(Debug, Clone, PartialEq)]
pub enum Shared {
    /// A merge into the checked-out branch, named here.
    Merge(String),
    /// A push of the named branch.
    Push(String),
    /// A tag, or a tag push.
    Tag,
    /// Restoring or discarding this many files that belong to no session.
    RestoreUnowned(usize),
}

/// The base branch: origin's HEAD, else main, else master (None when none is known).
pub fn pick_base(origin_head: &str, has_main: bool, has_master: bool) -> Option<String> {
    let o = origin_head.trim().trim_start_matches("refs/remotes/").trim_start_matches("origin/");
    if !o.is_empty() {
        return Some(o.to_string());
    }
    if has_main {
        Some("main".into())
    } else if has_master {
        Some("master".into())
    } else {
        None
    }
}

/// The repository's base branch, as pick_base reads it from git.
pub fn base_branch() -> Option<String> {
    let (rc, oh, _) = run_git(&["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]);
    let has = |b: &str| run_git(&["rev-parse", "--verify", "--quiet", &format!("refs/heads/{b}")]).0 == 0;
    pick_base(if rc == 0 { &oh } else { "" }, has("main"), has("master"))
}

/// What the action is, when only the holder may run it; None for what every session may do (its own branch, its own files).
pub fn holder_only(action: &Shared, base: Option<&str>) -> Option<String> {
    match action {
        Shared::Merge(into) if Some(into.as_str()) == base => Some(format!("merging into the base branch {into}")),
        Shared::Push(b) if Some(b.as_str()) == base => Some(format!("pushing the base branch {b}")),
        Shared::Tag => Some("tagging a release".into()),
        Shared::RestoreUnowned(n) if *n > 0 => Some(format!("restoring or discarding {n} file(s) that belong to no session")),
        _ => None,
    }
}

/// Why `me` may not run `action` now, or None: anything is allowed with no holder recorded, to the holder, and outside the holder-only actions; otherwise a quiet holder lets the owner be asked and an active one refuses, naming it. The owner's own approvals for push, tag and merge still follow.
pub fn guard_problem(action: &Shared, base: Option<&str>, state: &Value, reg: &Value, me: &str, now_ts: f64) -> Option<(String, Take)> {
    let what = holder_only(action, base)?;
    holder(state)?;
    match may_take(state, reg, me, false, now_ts) {
        Take::Held => None,
        t => Some((what, t)),
    }
}

/// Before a holder-only action of `me`: Ok to go on (held, not holder-only, or the owner moved the duty with a y), Err(refusal) otherwise.
pub fn guard(action: &Shared, me: &str, reg: &Value) -> Result<(), String> {
    let base = base_branch();
    let st = load();
    let Some((what, t)) = guard_problem(action, base.as_deref(), &st, &with_holder(&st, reg, &checkout_registries), me, now()) else { return Ok(()) };
    match t {
        Take::Refuse(why) => Err(format!("{what}: {why}")),
        _ => take(reg, me, false).map(|_| ()).map_err(|e| format!("{what} is the git holder's: {e}")),
    }
}

/// Why the owner's --git-holder cannot move the duty to `name`, or None: it must be a session of this checkout or a worker on the swarm roster.
pub fn move_problem(reg: &Value, roster: &Value, name: &str) -> Option<String> {
    if name.trim().is_empty() {
        return Some("name the session: --git-holder <session>".into());
    }
    if reg.get(name).is_some() || roster.get(name).is_some() {
        return None;
    }
    let mut names: Vec<String> = reg.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
    names.sort();
    Some(format!("no session named {name} here; sessions: {}", if names.is_empty() { "none".to_string() } else { names.join(", ") }))
}

/// The owner's own command: harness --workspace <folder> --git-holder <session> moves the shared git duty to that session (the desk tab's option runs the same).
pub fn git_holder_cli() -> Result<(), String> {
    let args: Vec<String> = sys_argv().into_iter().skip(1).collect();
    let i = args.iter().position(|a| a == "--git-holder").unwrap_or(0);
    let name = args.get(i + 1).filter(|a| !a.starts_with("--")).cloned().unwrap_or_default();
    let err = crate::engine::r4::workspace::enter_workspace(crate::engine::r4b::menus::arg_value("--workspace").as_deref());
    if !err.is_empty() {
        println!("usage: --workspace <project folder> --git-holder <session> | {err}");
        return Ok(());
    }
    if g(&MODE) != "git" {
        println!("GIT HOLDER NOT MOVED: this project is not a git repository, so it has no git holder");
        return Ok(());
    }
    let reg = load_json(Path::new(&super::sessions::sessions_path()), json!({}));
    let roster = load_json(Path::new(&super::swarm::swarm_path()), json!({}));
    match move_problem(&reg, &roster, &name) {
        Some(why) => println!("GIT HOLDER NOT MOVED: {why}"),
        None => { let _ = apply_move(&name); }
    }
    Ok(())
}

/// The guard for the running script's session: '' to go on, else the refusal; a run with no session is the owner's own and is never limited.
pub fn guard_here(action: &Shared) -> String {
    let me = super::CURRENT_SESSION.lock().unwrap().clone().unwrap_or_default();
    if me.is_empty() || g(&MODE) != "git" {
        return String::new();
    }
    guard(action, &me, &super::sessions::load_sessions_synced()).err().unwrap_or_default()
}

/// The reminder after a `kind` (feat, fix, perf) commit that left CHANGELOG.md out: the holder (and a project with no holder, or before trailers parse) is told to add the line, any other session that its note is what the holder writes from.
pub fn changelog_reminder(op: &Value, kind: &str) -> Option<String> {
    let old = format!("  -> CHANGELOG.md was not in this {kind} commit: add a line under '## Unreleased' and commit it with the next change");
    let Some(tr) = op.get("trailers").and_then(Value::as_array) else { return Some(old) };
    let me = super::CURRENT_SESSION.lock().unwrap().clone().unwrap_or_default();
    match holder(&load()).filter(|h| *h != me) {
        None => Some(old),
        Some(_) if !tr.is_empty() => None,
        Some(h) => Some(format!("  -> only the git holder ({h}) writes CHANGELOG.md: say what changed for the user in a 'Release-Note:' line of the next @GIT_COMMIT block")),
    }
}

/// The commit message for a @GIT_COMMIT op: Err(refusal) under the release line, else the message with its trailers.
pub fn commit_op_message(op: &Value, msg: &str, paths: &[String]) -> Result<String, String> {
    // Comment (constraint): only a payload that parses trailers sets "trailers" on the op (even empty); before that a session could not write a note at all, so nothing is refused and the message stays as it was
    let Some(arr) = op.get("trailers").and_then(Value::as_array) else { return Ok(msg.to_string()) };
    let tr: Vec<(String, String)> = arr.iter().filter_map(|t| Some((t.get(0)?.as_str()?.to_string(), t.get(1)?.as_str()?.to_string()))).collect();
    let me = super::CURRENT_SESSION.lock().unwrap().clone().unwrap_or_default();
    // Comment (constraint): the notes are what the holder writes CHANGELOG.md from, so a project that keeps no changelog needs none, and a second session's plain feat or fix commit lands there as before
    let h = if std::path::Path::new("CHANGELOG.md").is_file() { holder(&load()) } else { None };
    if let Some(why) = release_problem(msg, &tr, paths, &me, h.as_deref()) {
        return Err(why);
    }
    Ok(commit_message(msg, &tr, &me))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_session_takes_the_duty_along_once() {
        let st = json!({KEY: make("lead", "first", 10.0)});
        let reg = json!({"lead": {}, "rel": {"job": "release", "created": 20.0}});
        let (rec, say) = settle(&st, &reg, "rel", Some("lead/rel"), 21.0).unwrap();
        assert_eq!(rec, make("rel", "owner", 21.0));
        assert!(say.unwrap().contains("@PLAYBOOK release"));
        let moved_later = json!({KEY: make("lead", "owner", 30.0)});
        assert!(settle(&moved_later, &reg, "rel", None, 31.0).is_none());
        assert!(settle(&st, &json!({"dev": {"job": "developer", "created": 20.0}}), "dev", None, 21.0).is_none());
        let split = json!({"lead": {}, "rel": {"lens": "release", "claimed_at": 20.0}});
        assert_eq!(settle(&st, &split, "rel", None, 21.0).unwrap().0, make("rel", "owner", 21.0));
    }

    #[test]
    fn the_owner_moves_the_duty_only_to_a_known_session() {
        let reg = json!({"a": {}, "b": {}});
        let roster = json!({"w1": {"leader": "a"}});
        assert!(move_problem(&reg, &roster, "b").is_none());
        assert!(move_problem(&reg, &roster, "w1").is_none());
        assert!(move_problem(&reg, &roster, "zz").unwrap().contains("sessions: a, b"));
        assert!(move_problem(&reg, &roster, " ").is_some());
    }

    #[test]
    fn the_refusal_names_the_line_and_only_user_facing_commits_need_one() {
        let why = release_problem("feat(git): pick lists what it serves", &[], &["/a.rs".into()], "w", Some("lead")).unwrap();
        assert!(why.contains("\n      Release-Note: pick lists what it serves\n"), "{why}");
        for s in ["test(git): x", "chore: y", "docs(rules): z", "refactor(git): w"] {
            assert!(release_problem(s, &[], &["/a.rs".into()], "w", Some("lead")).is_none(), "{s} is never asked for a note");
        }
        assert!(release_problem("fix: x", &[("Release-Note".into(), "x".into())], &["/a.rs".into()], "w", Some("lead")).is_none());
    }

    #[test]
    fn a_commit_op_without_parsed_trailers_is_unchanged() {
        assert_eq!(commit_op_message(&json!({"msg": "feat: x"}), "feat: x", &["/CHANGELOG.md".into()]).unwrap(), "feat: x");
    }

    #[test]
    fn only_the_holder_merges_pushes_the_base_and_tags() {
        assert_eq!(pick_base("origin/trunk", true, false).as_deref(), Some("trunk"));
        assert_eq!(pick_base("", false, true).as_deref(), Some("master"));
        assert!(pick_base("", false, false).is_none());
        let base = Some("main");
        assert!(holder_only(&Shared::Merge("feature".into()), base).is_none());
        assert!(holder_only(&Shared::Push("swarm/x".into()), base).is_none());
        assert!(holder_only(&Shared::RestoreUnowned(0), base).is_none());
        assert!(holder_only(&Shared::Merge("main".into()), base).is_some());
        let st = json!({KEY: make("h", "first", 0.0)});
        let busy = json!({"h": {"last_active": 100.0}, "w": {}});
        assert!(guard_problem(&Shared::Tag, base, &st, &busy, "h", 110.0).is_none());
        assert!(guard_problem(&Shared::Push("w-branch".into()), base, &st, &busy, "w", 110.0).is_none());
        assert!(guard_problem(&Shared::Tag, base, &json!({}), &busy, "w", 110.0).is_none());
        let (what, t) = guard_problem(&Shared::Push("main".into()), base, &st, &busy, "w", 110.0).unwrap();
        assert!(what.contains("pushing the base branch main"));
        assert!(matches!(t, Take::Refuse(r) if r.contains("h holds")));
        let (_, t) = guard_problem(&Shared::RestoreUnowned(2), base, &st, &busy, "w", 100.0 + IDLE_SECS + 1.0).unwrap();
        assert!(matches!(t, Take::Ask(_)));
    }

    #[test]
    fn a_holder_no_checkout_knows_is_asked_about_and_one_in_another_worktree_is_not() {
        let base = Some("main");
        let st = json!({KEY: make("ghost", "first", 0.0)});
        let mine = json!({"w": {"last_active": 100.0}});
        let push = Shared::Push("main".into());
        let gone = with_holder(&st, &mine, &|| vec![json!({"x": {}}), json!({})]);
        let (_, t) = guard_problem(&push, base, &st, &gone, "w", 110.0).unwrap();
        assert!(matches!(&t, Take::Ask(q) if q.contains("a session this project no longer has")));
        let elsewhere = with_holder(&st, &mine, &|| vec![json!({"ghost": {"last_active": 1.0}}), json!({"ghost": {"last_active": 105.0}})]);
        let (_, t) = guard_problem(&push, base, &st, &elsewhere, "w", 110.0).unwrap();
        assert!(matches!(&t, Take::Refuse(r) if r.contains("ghost holds")));
        let known = json!({"ghost": {"last_active": 105.0}});
        assert_eq!(with_holder(&st, &known, &|| panic!("a holder of this checkout needs no look elsewhere")), known);
        assert_eq!(with_holder(&json!({}), &mine, &|| vec![]), mine);
    }

    #[test]
    fn a_non_holder_commit_needs_a_note_and_leaves_the_changelog() {
        let lines: Vec<String> = ["/src/a.rs", "Release-Note: the page loads faster", "docs-impact: readme"].iter().map(|s| s.to_string()).collect();
        let (paths, tr) = split_commit_lines(&lines);
        assert_eq!(paths, vec!["/src/a.rs".to_string()]);
        assert_eq!(tr, vec![("Release-Note".into(), "the page loads faster".into()), ("Docs-Impact".into(), "readme".into())]);
        assert!(release_problem("feat(x): y", &tr, &paths, "w", Some("h")).is_none());
        assert!(release_problem("feat(x): y", &[], &paths, "w", Some("h")).unwrap().contains("Release-Note"));
        assert!(release_problem("docs: y", &[], &paths, "w", Some("h")).is_none());
        assert!(release_problem("feat: y", &tr, &["/CHANGELOG.md".into()], "w", Some("h")).unwrap().contains("only the git holder"));
        assert!(release_problem("feat: y", &[], &["/CHANGELOG.md".into()], "h", Some("h")).is_none());
        assert!(release_problem("feat: y", &[], &paths, "solo", None).is_none());
        assert_eq!(commit_message("feat: y", &[], "w"), "feat: y");
        assert_eq!(commit_message("feat: y", &tr[..1], "w"), "feat: y\n\nRelease-Note: the page loads faster\nSession: w");
    }

    #[test]
    fn git_holder_names_the_holder_and_take_says_what_happened() {
        assert_eq!(holder_line(Some("lead"), "w1"), "  [GIT HOLDER] lead holds the shared git duty\n");
        assert!(holder_line(Some("w1"), "w1").contains("(this session)"));
        assert!(holder_line(None, "w1").contains("'@GIT_HOLDER take' asks the owner"));
        assert!(take_line(Ok(true), true, "w1").contains("already"));
        assert_eq!(take_line(Ok(true), false, "w1"), "", "apply_move already printed the move");
        assert_eq!(take_line(Err("the owner did not move the git duty".into()), false, "w1"), "  [GIT HOLDER NOT MOVED] the owner did not move the git duty\n");
        let p = crate::engine::r1::payload::parse_payload("@SESSION s | t\n@GIT_HOLDER take\n@GIT_HOLDER\n");
        assert_eq!(p.get("git_holder"), Some(&json!(["take", ""])));
        assert!(p["warnings"].as_array().map_or(true, |w| w.is_empty()), "{:?}", p["warnings"]);
        assert!(crate::engine::r4b::card::card_text(true).contains("\n  @GIT_HOLDER [take] "), "the card names it in git mode");
        let st = json!({KEY: make("lead", "first", 10.0)});
        assert!(matches!(may_take(&st, &json!({"lead": {"last_active": now()}}), "w1", true, now()), Take::Ask(_)), "an explicit take asks the owner even while the holder is active");
    }

    #[test]
    fn release_lines_report_names_each_session_and_the_unknown_ones() {
        let l = |sha: &str, note: Option<&str>, session: &str| ReleaseLine { sha: sha.into(), subject: format!("fix: {sha}"), note: note.map(String::from), readme: false, session: session.into() };
        let r = release_lines_report(&[l("a1", Some("x works"), "w1"), l("b2", None, ""), l("c3", Some("y works"), "w1")]);
        assert!(r.starts_with("=== RELEASE LINES SINCE THE LAST TAG: 3, 1 with no note"), "{r}");
        assert!(r.contains("  w1:\n    a1 fix: a1 | x works\n    c3 fix: c3 | y works") && r.contains("(no session recorded):\n    b2 fix: b2 | UNKNOWN"), "{r}");
        assert_eq!(release_lines_report(&[]), "=== RELEASE LINES: none since the last tag ===\n");
        let p = crate::engine::r1::payload::parse_payload("@SESSION s | t\n@GIT_RELEASE_LINES\n");
        assert_eq!(p.get("git_release_lines"), Some(&json!(true)));
        assert!(p["warnings"].as_array().map_or(true, |w| w.is_empty()), "{:?}", p["warnings"]);
        assert!(crate::engine::r4b::card::card_text(true).contains("\n  @GIT_RELEASE_LINES "), "the card names it in git mode");
    }

    #[test]
    fn release_lines_come_from_real_git_trailers() {
        let dir = std::env::temp_dir().join(format!("githolder-rl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            let o = std::process::Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).current_dir(&dir).output().unwrap();
            String::from_utf8_lossy(&o.stdout).to_string()
        };
        git(&["init", "-q"]);
        git(&["commit", "-q", "--allow-empty", "-m", "feat: old work"]);
        git(&["commit", "-q", "--allow-empty", "-m", &commit_message("fix(a): b", &[("Release-Note".into(), "saves no longer fail".into()), ("Docs-Impact".into(), "readme".into())], "w1")]);
        git(&["commit", "-q", "--allow-empty", "-m", "chore: tidy"]);
        let out = git(&["log", "--no-merges", &format!("--format={LOG_FORMAT}"), "HEAD"]);
        let _ = std::fs::remove_dir_all(&dir);
        let v = parse_release_log(&out);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].subject, "feat: old work");
        assert!(v[0].note.is_none());
        assert_eq!(v[1].note.as_deref(), Some("saves no longer fail"));
        assert!(v[1].readme);
        assert_eq!(v[1].session, "w1");
        let text = release_lines_text(&v);
        assert!(text.iter().any(|l| l.contains("UNKNOWN")));
        assert!(text.contains(&"  w1:".to_string()));
        assert!(release_count_line(&v).unwrap().contains("2, 1 with no note"));
        let mut v2 = v.clone();
        mark_changelog(&mut v2, &[v[0].sha.clone()]);
        assert!(v2[0].note.as_deref().unwrap().contains("CHANGELOG.md"));
        assert_eq!(release_count_line(&v2).as_deref(), Some("  release lines since the last tag: 2"));
    }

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
        let (rec, say) = settle(&json!({}), &json!({"a": {}, "b": {"last_active": 1.0}}), "a", None, 1.0).unwrap();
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
        let (rec, say) = settle(&st2, &json!({"next": {}, "b": {"last_active": 3.0}}), "next", None, 3.0).unwrap();
        assert_eq!(rec, make("next", "handed", 3.0));
        assert!(say.unwrap().contains("a ended"));
        let (rec, say) = settle(&st2, &json!({"next": {}}), "next", None, 3.0).unwrap();
        assert_eq!(rec, make("next", "handed", 3.0));
        assert!(say.is_none(), "a project run one chat at a time hears nothing when the next chat opens");
        let (rec, say) = settle(&st2, &json!({"a": {}, "b": {"last_active": 3.0}}), "a", None, 3.0).unwrap();
        assert_eq!(rec, make("a", "handed", 3.0));
        assert!(say.is_none(), "an unclaimed session reclaimed under its own name takes its duty back quietly");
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
        let t = now();
        let reg = json!({"me": {"last_active": t}, "b": {"last_active": t}, "h": {"last_active": t}});
        let short = shorten_rows(&rows, &reg, "me", Some("h")).unwrap();
        assert_eq!(short.len(), 2);
        assert!(short[0].starts_with("  me (this chat)"));
        assert!(short[1].contains("h holds") && short[1].contains("1 other session(s)") && short[1].contains("3 file(s)"));
        assert!(shorten_rows(&rows, &reg, "h", Some("h")).is_none());
        assert!(shorten_rows(&rows, &json!({"me": {}}), "me", Some("h")).is_none());
    }

    #[test]
    fn rename_moves_the_shared_git_duty_only_when_the_renamed_session_held_it() {
        let mut st = json!({KEY: make("old-lead", "first", 42.0)});
        assert!(rename_holder(&mut st, "old-lead", "new-lead"));
        assert_eq!(holder(&st).as_deref(), Some("new-lead"));
        assert_eq!(st[KEY]["since"], json!(42.0));
        assert_eq!(st[KEY]["by"], json!("first"));

        assert!(!rename_holder(&mut st, "other", "other-2"), "another session's rename never steals the duty");
        assert_eq!(holder(&st).as_deref(), Some("new-lead"));

        let mut empty = json!({});
        assert!(!rename_holder(&mut empty, "old", "new"));
        assert!(holder(&empty).is_none());

        let mut handed = json!({KEY: {"session": "", "since": 10.0, "by": "handed", "from": "old"}});
        assert!(!rename_holder(&mut handed, "old", "new"));
        assert!(holder(&handed).is_none());
    }

    #[test]
    fn git_holder_directive_always_reports_what_happened_or_why_not() {
        assert!(!holder_line(Some("lead"), "w1").trim().is_empty());
        assert!(!holder_line(Some("w1"), "w1").trim().is_empty());
        assert!(!holder_line(None, "w1").trim().is_empty());
        assert!(take_line(Ok(true), true, "w1").contains("[GIT HOLDER] w1 holds"));
        assert!(take_line(Err("the owner moves the git duty: send '@DESK --git-holder w1'".into()), false, "w1").contains("@DESK --git-holder w1"));
        assert!(holder_directive("bogus", "w1").contains("[GIT HOLDER"));
        assert!(holder_directive("take", "").contains("[GIT HOLDER"));
    }
}
