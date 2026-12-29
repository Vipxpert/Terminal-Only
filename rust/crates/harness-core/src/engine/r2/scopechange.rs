// /llm_harness/rust/crates/harness-core/src/engine/r2/scopechange.rs
// harness.py 8759-8955: waking waiters, @SCOPE / @SCOPE_END / @SESSION_END (apply_scope_change) and note_waiting.

use super::pyutil::*;
use super::events::*;
use super::swarm::swarm_path;
use super::scopes::*;
use super::sessions::*;
use super::state::*;
use super::stubs::*;
use super::ENDED_HOST;
use crate::engine::common::*;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashSet};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::LazyLock;
use regex::Regex;


/// Python's `a or b`.
fn por<'a>(a: &'a Value, b: &'a Value) -> &'a Value {
    if truthy(a) { a } else { b }
}

/// Format a prominent wrap-up warning when the current git branch has unpushed commits (so switching machines never misses a push).
pub fn unpushed_commits_warning(mode: &str, branch: &str, rc_up: i32, ahead_lines: &[String], local_only_lines: &[String], has_remote: bool) -> Option<String> {
    if mode != "git" || branch.is_empty() || branch == "HEAD" {
        return None;
    }
    let fmt_sample = |xs: &[String]| -> (String, String) {
        let sample = xs.iter().take(3).map(|l| l.split_whitespace().next().unwrap_or(l.as_str())).collect::<Vec<_>>().join(", ");
        let more = if xs.len() > 3 { format!(" +{} more", xs.len() - 3) } else { String::new() };
        (sample, more)
    };
    if rc_up == 0 && !ahead_lines.is_empty() {
        let (sample, more) = fmt_sample(ahead_lines);
        return Some(format!("  [UNPUSHED COMMITS] branch '{branch}' is ahead of its remote by {} commit(s) ({sample}{more}) -> push with @GIT_PUSH before switching machines", ahead_lines.len()));
    }
    if rc_up != 0 && has_remote && !local_only_lines.is_empty() {
        let (sample, more) = fmt_sample(local_only_lines);
        return Some(format!("  [UNPUSHED BRANCH] branch '{branch}' has no remote upstream and {} unpushed commit(s) ({sample}{more}) -> push with @GIT_PUSH before switching machines", local_only_lines.len()));
    }
    None
}

/// Build an actionable one-line recovery hint when @SCOPE is refused by role restrictions.
pub fn role_refusal_recovery_hint(me: &str, ws: &str, allowed: &[String], rejected: &[String], is_agent: bool) -> String {
    let all_docs = !rejected.is_empty() && rejected.iter().all(|p| {
        let q = p.replace('\\', "/");
        let q = q.trim_start_matches('/');
        q == "docs" || q.starts_with("docs/")
    });
    let suggest = if allowed.is_empty() && all_docs { "ba" } else { "worker" };
    if is_agent {
        format!("  -> to change role: send '@DESK --session-role {me} {suggest}' in a script (opens in your desk tab for one y)")
    } else {
        format!("  -> to change role: put '@ROLE {suggest}' above @SCOPE in this script (confirms [y/N] at the terminal), or run: {} --workspace \"{ws}\" --session-role {me} {suggest}", super::delegate::harness_runner(&super::delegate::installed_harness()))
    }
}

/// Python's str.partition(sep) without the separator.
fn partition<'a>(s: &'a str, sep: &str) -> (&'a str, &'a str) {
    match s.find(sep) {
        Some(i) => (&s[..i], &s[i + sep.len()..]),
        None => (s, ""),
    }
}


fn push_event(log: &mut Value, mut e: Value) {
    let seq = py_int(vget(log, "seq")) + 1;
    log["seq"] = json!(seq);
    e["seq"] = json!(seq);
    e["time"] = json!(now());
    if !log.get("events").map(|x| x.is_array()).unwrap_or(false) {
        log["events"] = json!([]);
    }
    let ev = log["events"].as_array_mut().unwrap();
    ev.push(e);
    if ev.len() > 200 {
        let cut = ev.len() - 200;
        ev.drain(..cut);
    }
}

/// When a scope is released, name the chats that were waiting on it so the user can open them; their next run says [UNBLOCKED].
pub fn wake_waiters(reg: &Value, holder: &str, freed: &[String]) {
    let Some(o) = reg.as_object() else { return };
    let mut names: Vec<&String> = o.keys().collect();
    names.sort();
    for name in names {
        let r = &o[name];
        let hits: Vec<String> = vget(r, "waiting")
            .as_array()
            .map(|a| a.iter().filter(|w| vget(w, "owner").as_str() == Some(holder) && !freed.is_empty() && !scope_overlap(&[vstr(vget(w, "path"))], freed).is_empty()).map(|w| vstr(vget(w, "path"))).collect())
            .unwrap_or_default();
        if name != holder && !hits.is_empty() {
            println!("  [WAKE] session {} was waiting on {}{}: open that chat so it resumes (its next run says [UNBLOCKED])", name, hits.iter().take(4).map(|h| format!("/{h}")).collect::<Vec<_>>().join(", "), chat_link(name));
        }
    }
}

fn same_aim(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    norm(a) == norm(b)
}

/// The user's own messages in this chat's transcript newer than a time, as @SAID reads them (wrappers cut, the host's notices dropped); empty in a chat with no noted transcript.
// Comment (constraint): leader PM-561: the prompt hook also fires for the host's notices (a background command ended, a task notification), several an hour in a leader's chat, so its noted times are not the user's messages; only the transcript tells them apart. It is read only at a change of aim
fn user_messages_after(after: f64) -> Vec<crate::engine::r3::said::Said> {
    let host = crate::engine::r3::agentrun::host_session_id();
    let Some(text) = crate::engine::r3::said::noted_transcript(&host).and_then(|t| std::fs::read_to_string(t).ok()) else { return vec![] };
    crate::engine::r3::said::user_messages(&text).0.into_iter().filter(|s| s.epoch as f64 > after && !s.text.trim().is_empty()).collect()
}

/// The 'Todo:' notes this session wrote or edited at or after a time: in this script, and in its saved runs since then.
fn todo_notes_since(p: &Value, me: &str, after: f64) -> Vec<String> {
    static TODO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*todo\b").unwrap());
    static LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?im)^@NOTE_(?:ADD|EDIT)\b[^\n]*?\btodo\b[^\n]*").unwrap());
    let mut out: Vec<String> = vget(p, "notes").as_array().into_iter().flatten().filter(|n| matches!(n["action"].as_str(), Some("add" | "edit"))).map(|n| vtext(&n["text"])).filter(|t| TODO.is_match(t)).collect();
    let dir = crate::engine::r2::state::runs_dir();
    for ent in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let name = ent.file_name().to_string_lossy().into_owned();
        let fresh = ent.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).is_some_and(|d| d.as_secs_f64() + 1.0 >= after);
        // Comment (constraint): a run's record holds its whole output, and up to 200 are kept, so only those saved since the message are opened
        if !name.ends_with(".json") || name.starts_with('.') || !fresh {
            continue;
        }
        let r = load_json(&ent.path(), Value::Null);
        if vtext(vget(&r, "session")) == me && py_float(vget(&r, "at")) + 1.0 >= after {
            out.extend(LINE.find_iter(&vtext(vget(&r, "payload"))).map(|m| m.as_str().to_string()));
        }
    }
    out
}

/// The time and words of the user's newest message since the aim in hand was claimed, when this @SCOPE moves to another aim; None for the same aim, a first @SCOPE, or a chat with no such message on record.
fn switch_moment(rec: &Value, aim: &str) -> Option<(f64, String)> {
    let scope = vget(rec, "scope");
    let old = vtext(vget(scope, "aim"));
    if old.trim().is_empty() || same_aim(&old, aim) {
        return None;
    }
    user_messages_after(py_float(vget(scope, "at"))).into_iter().max_by_key(|s| s.epoch).map(|s| (s.epoch as f64, s.text))
}

/// At a switch to another aim after a new message of the user: the team check's answer for the new work, and one ask for what will need the user.
// Comment (decision): owner 2026-12-29: "you didn't even consider a swarm" and "The pace rule said to need me first so you don't have to need me later": both run by themselves at the moment the work changes, once per message, so neither rests on the chat's memory
fn switch_team_check(reg: &Value, me: &str, aim: &str, said: &str, paths: &[String]) -> Vec<String> {
    let request = if said.trim().is_empty() { aim.to_string() } else { said.to_string() };
    let reusable = super::team::find_reusable_chats(reg, me, &BTreeSet::new(), now());
    let (mode, reason) = super::team::evaluate_requirement(&request, paths, &reusable);
    vec![
        format!("=== TEAM CHECK (the work moved to '{}') ===", cprefix(aim, 80)),
        format!("  Request: {}", cprefix(&request.split_whitespace().collect::<Vec<_>>().join(" "), 300)),
        format!("  Answer: {mode}: {reason}"),
        if mode == "team" { "  -> its parts can run side by side: a leader proposes them with '@TEAM propose <id> | <request>'; any other session names the parts to the user in one line".to_string() } else { "  -> one track: go on in this session".to_string() },
        "  [NEEDS THE USER] before the first slice, name in one batch what this work will need from the user (a trust, a pull or merge, an account, a preference with your default), as [L1-Pace] says, or say that nothing will".to_string(),
    ]
}

/// The line that holds an @SCOPE whose aim moves away from the one in hand after a new message of the user, until a Todo note of this session written since says where the old work stands; None when it may go on.
// Comment (decision): owner 2026-12-29: "the message distracted you from the previous task": the chat took up a new request and dropped the work in hand with no word of where it stood. The same aim, a first @SCOPE and a chat with no record of the user's messages (a manual chat) are never held
fn switch_hold(p: &Value, rec: &Value, me: &str, aim: &str, moment: Option<f64>) -> Option<String> {
    let msg = moment?;
    let old = vtext(vget(vget(rec, "scope"), "aim"));
    let notes = todo_notes_since(p, me, msg);
    let stands = |t: &String| {
        let l = t.to_lowercase();
        l.contains("last result") && l.contains("next step")
    };
    if notes.iter().any(stands) {
        return None;
    }
    let missing = if notes.is_empty() { "no Todo note of this session was written or edited since then" } else { "the Todo note written since does not name both the last result and the next step of that work" };
    Some(format!("  [SCOPE HELD] the aim moves from '{}' to '{}' after the user's message of {}, and {missing}: say where the old work stands first ('@NOTE_EDIT <its Todo note> <text>' or '@NOTE_ADD own | Todo: <what> || last result: <...>; next step: <...>', in this script or an earlier one), then send this @SCOPE again. Scopes are unchanged, and no file change in this script was applied.", cprefix(&old, 80), cprefix(aim, 80), ago_text(msg)))
}

pub fn session_end_other_refusal(name: &str, me: &str) -> String {
    format!("  [SESSION END REFUSED] '{name}' is another session, not this one ({me}) and not a worker this session opened: @SESSION_END ends only the sender's own session or its own swarm workers, so nothing was ended; that chat ends its own session, or the user does")
}

fn is_my_worker(w: &Value, me: &str) -> bool {
    truthy(w) && vget(w, "leader").as_str() == Some(me) && matches!(vget(w, "state").as_str(), Some("running" | "paused" | "closed"))
}

/// @SCOPE / @SCOPE_END / @SESSION_END: update this session's write scope, refusing overlaps, and log the change for the other sessions.
pub fn apply_scope_change(p: &mut Value) -> Result<(), String> {
    let me = vtext(vget(p, "session"));
    if me.is_empty() {
        println!("  [REFUSED] @SCOPE, @SCOPE_END and @SESSION_END need an @SESSION line. Scopes are unchanged.");
        return Ok(());
    }
    let mut event: Value;
    {
        let _lock = state_lock("apply_scope_change")?;
        let sp = sessions_path();
        let mut reg = load_json(Path::new(&sp), json!({}));
        if !reg.is_object() {
            reg = json!({});
        }
        // Comment (decision): closing a worker reuses @SESSION_END (decision 8 of docs/plan.md, no new command); it is decided here against the roster, never at parse time, so '@SESSION_END done' and the like still end the sender's own session as before
        let roster = { let r = load_json(Path::new(&swarm_path()), json!({})); if truthy(&r) { r } else { json!({}) } };
        for extra in vpop(p, "session_end_more").as_array().cloned().unwrap_or_default() {
            let es = extra.as_str().unwrap_or("").to_string();
            let (ew, eopt) = partition(&es, "|");
            let ew = ew.trim();
            let ewk = if ew.is_empty() { Value::Null } else { vget(&roster, ew).clone() };
            if is_my_worker(&ewk, &me) {
                swarm_close(&mut reg, &me, ew, eopt.trim().to_lowercase() == "discard");
            } else if !ew.is_empty() && ew != me && (has(&reg, ew) || has(&roster, ew)) {
                println!("{}", session_end_other_refusal(ew, &me));
            } else {
                println!("  [SESSION END NOT APPLIED] '@SESSION_END {}': only one @SESSION_END that ends this session counts, and the last one in the script decides", py_str(&extra));
            }
        }
        let word0 = vget(p, "session_end").as_str().map(|s| s.trim().to_string()).unwrap_or_default();
        let (w, opt) = partition(&word0, "|");
        let word = w.trim().to_string();
        let worker = if word.is_empty() { Value::Null } else { vget(&roster, &word).clone() };
        // Comment (decision): a worker closed before is still this leader's worker: '@SESSION_END <it>' tidies its worktree and branch (swarm_close) and would otherwise fall through and end the leader's own session
        if is_my_worker(&worker, &me) {
            swarm_close(&mut reg, &me, &word, opt.trim().to_lowercase() == "discard");
            p["session_end"] = Value::Null;
            // Comment (invariant): with no @SCOPE or @SCOPE_END in the script there is nothing more to do here; going on reached the @SCOPE branch with no scope and crashed (the owner's first real close, 2026-12-08)
            if !truthy(vget(p, "scope_end")) && !truthy(vget(p, "scope")) {
                return Ok(());
            }
        } else if !word.is_empty() && word != me && (has(&reg, &word) || has(&roster, &word)) {
            println!("{}", session_end_other_refusal(&word, &me));
            p["session_end"] = Value::Null;
            if !truthy(vget(p, "scope_end")) && !truthy(vget(p, "scope")) {
                return Ok(());
            }
        }
        reg.as_object_mut().unwrap().entry(me.clone()).or_insert(json!({}));
        let rec = reg[me.as_str()].clone();
        let se = vget(p, "session_end").clone();
        let sce = vget(p, "scope_end").clone();
        let either = py_str(por(&se, &sce)).to_lowercase();
        let dh = regex::Regex::new(r"\b(drop|handover)\b").unwrap();
        if (truthy(&se) || truthy(&sce)) && truthy(vget(&rec, "inherited")) && !dh.is_match(&either) {
            let items: Vec<String> = vget(&rec, "inherited").as_array().map(|a| a.iter().take(4).map(|i| format!("{} (from {})", py_str(vget(i, "task")), py_str(vget(i, "from")))).collect()).unwrap_or_default();
            println!("  [RELEASE REFUSED] this session still holds work other chats delegated to it: {}", items.join("; "));
            println!("  -> finish it and @RETURN it, or end with 'drop' (@SESSION_END drop) to give it back unfinished and tell the user.");
            return Ok(());
        }
        let se_low = py_str(&se).to_lowercase();
        if truthy(&se) && truthy(vget(&rec, "waiting")) && !dh.is_match(&se_low) {
            let items: Vec<String> = vget(&rec, "waiting").as_array().map(|a| a.iter().take(6).map(|w| format!("/{} (held by {})", py_str(vget(w, "path")), py_str(vget(w, "owner")))).collect()).unwrap_or_default();
            println!("  [SESSION END REFUSED] this session still waits on blocked work: {}", items.join("; "));
            println!("  -> finish it once it is free, or end with '@SESSION_END drop' to give it up and tell the user what is left undone.");
            return Ok(());
        }
        // Comment (decision): an unanswered message is an open obligation, so the session cannot end while its wait is open, the same as while blocked work waits
        if truthy(&se) && truthy(vget(&rec, "waiting_msg")) && !dh.is_match(&se_low) {
            println!("  [SESSION END REFUSED] this session still waits for an answer to: {}", strs(vget(vget(&rec, "waiting_msg"), "mids")).join(", "));
            println!("  -> wait for the ack or reply (or ask the user to type BREAK), or end with '@SESSION_END drop' and tell the user what is left unanswered.");
            return Ok(());
        }
        if truthy(&se) || truthy(&sce) {
            let pending = own_uncommitted(&me);
            if !pending.is_empty() && !either.contains("handover") {
                println!("  [RELEASE REFUSED] this session's changes are not committed yet: {}", pending.iter().take(8).map(|p| format!("/{p}")).collect::<Vec<_>>().join(", "));
                println!("  -> commit them first, or write '@SCOPE_END handover' (or '@SESSION_END handover') to leave them to another session; the hand-over is announced.");
                return Ok(());
            }
            let freed = strs(vget(vget(&rec, "scope"), "paths"));
            reg[me.as_str()]["scope"] = Value::Null;
            wake_waiters(&reg, &me, &freed);
            let mut ho: BTreeSet<String> = strs(vget(&rec, "handed_over")).into_iter().collect();
            ho.extend(pending.iter().cloned());
            reg[me.as_str()]["handed_over"] = json!(ho.into_iter().collect::<Vec<_>>());
            if truthy(&se) {
                super::githolder::on_end(&me, None);
            }
            let mut kind = if truthy(&se) { "session ended".to_string() } else { "scope released".to_string() };
            if !pending.is_empty() {
                kind += &format!("; uncommitted work handed over: {}", pending.iter().take(8).cloned().collect::<Vec<_>>().join(", "));
            }
            // Comment (invariant): the event names the freed files, since a session that holds a scope is shown only events whose paths touch its own; without them it never heard of a release (scopes_test, 2026-12-22)
            event = json!({"session": me, "kind": kind, "aim": "", "paths": freed});
            release_unfinished(&mut reg, &me);
            if truthy(&se) {
                // Comment (decision): this run's footer still speaks to the chat that sent the script, so a session a host registered keeps the auto-shell audience after its record is removed
                ENDED_HOST.store(truthy(vget(vget(&reg, &me), "host")), Ordering::SeqCst);
                // Comment (invariant): a message reaches a session only through its own footers, which stop once it leaves the registry, so one still queued here was lost without a word (backlog, 2026-11-22); the last run shows it and marks it delivered, so the sender's receipt moves on
                let mp = messages_path();
                let mut store = load_json(Path::new(&mp), json!({"seq": 0, "msgs": []}));
                if !truthy(&store) {
                    store = json!({"seq": 0, "msgs": []});
                }
                let mut unread = 0;
                if let Some(msgs) = store.get_mut("msgs").and_then(|m| m.as_array_mut()) {
                    for m in msgs.iter_mut() {
                        if vget(vget(vget(m, "receipts"), &me), "state").as_str() != Some("queued") {
                            continue;
                        }
                        let t = vget(m, "text");
                        let text = if truthy(t) { py_str(t) } else { String::new() };
                        println!("  [UNREAD AT END] {} from {}: {}", py_str(vget(m, "id")), py_str(vget(m, "from")), cprefix(&text.split_whitespace().collect::<Vec<_>>().join(" "), 600));
                        let r = &mut m["receipts"][me.as_str()];
                        r["state"] = json!("delivered");
                        r["time"] = json!(now());
                        r["note"] = json!("shown as the session ended");
                        unread += 1;
                    }
                }
                if unread > 0 {
                    let _ = save_json(Path::new(&mp), &store);
                    println!("  -> this session ended with {unread} message(s) it had not seen yet: tell the user what they ask, since nobody answers them as this session any more");
                }
                reg.as_object_mut().unwrap().remove(&me);
                remove_portable_session(&me);
                // Comment (decision): warn loudly when ending a session with local-only commits so cross-machine wrap-ups never leave work unpushed
                if g(&MODE) == "git" {
                    let br = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1.trim().to_string();
                    let (rc_up, _, _) = run_git(&["rev-parse", "--abbrev-ref", "@{u}"]);
                    let ahead: Vec<String> = if rc_up == 0 {
                        run_git(&["log", "--oneline", "@{u}..HEAD"]).1.lines().filter(|l| !l.trim().is_empty()).map(String::from).collect()
                    } else {
                        vec![]
                    };
                    let has_remote = !run_git(&["remote"]).1.trim().is_empty();
                    let local_only: Vec<String> = if rc_up != 0 && has_remote {
                        run_git(&["log", "--oneline", "HEAD", "--not", "--remotes"]).1.lines().filter(|l| !l.trim().is_empty()).map(String::from).collect()
                    } else {
                        vec![]
                    };
                    if let Some(warn) = unpushed_commits_warning(&g(&MODE), &br, rc_up, &ahead, &local_only, has_remote) {
                        println!("{warn}");
                    }
                }
            }
        } else {
            let scope_s = vtext(vget(p, "scope"));
            let (aim, raw) = partition(&scope_s, "|");
            let aim = aim.trim().to_string();
            let mut paths: Vec<String> = raw.split(',').filter(|x| !x.trim().is_empty()).map(|x| x.trim().replace('\\', "/").trim_start_matches('/').to_string()).collect();
            // Comment (decision): N054: a worker that named only a new file in its @SCOPE lost the files its leader had handed it; they stay until it gives them back with @RETURN, and a session handed nothing claims exactly what it names
            let kept = given_kept(&rec, &paths);
            if !paths.is_empty() && !kept.is_empty() {
                paths.extend(kept.iter().map(|(p, _)| p.clone()));
                println!("{}", kept_line(&kept));
            }
            if paths.is_empty() {
                p["scope_refused"] = json!(true);
                println!("  [REFUSED] @SCOPE needs '<aim> | <path or glob>, ...'. Scopes are unchanged, and no file change in this script was applied.");
                return Ok(());
            }
            if let Some(why) = crate::engine::r3::duty_claim_problem(&me, &rec) {
                p["scope_refused"] = json!(true);
                println!("  [REFUSED] {why}. Scopes are unchanged, and no file change in this script was applied.");
                return Ok(());
            }
            let moment = switch_moment(&rec, &aim);
            if let Some(line) = switch_hold(p, &rec, &me, &aim, moment.as_ref().map(|m| m.0)) {
                p["scope_refused"] = json!(true);
                FAIL_KINDS.lock().unwrap().insert("scope".to_string());
                println!("{line}");
                return Ok(());
            }
            // Comment (decision): pure advisor and pure leader hold no write scope (allowed == []); narrowed worker presets (ba/architect docs/, qa tests/ & docs/) limit worker_scope to those folders
            let allowed = session_write_limit(&rec, Some(&reg), Some(&me));
            let code = outside_paths(&paths, allowed.as_deref());
            if !code.is_empty() {
                let rlabel = session_roles(&rec, Some(&reg), Some(&me)).join("+");
                let a = allowed.clone().unwrap_or_default();
                let what = if a.is_empty() {
                    "claims no files (no worker write scope)".to_string()
                } else if a == ["docs/"] {
                    "may claim only docs/ (plans, the tree, the backlog)".to_string()
                } else {
                    format!("may claim only {}", a.join(", "))
                };
                // Comment (decision): set scope_refused so downstream @FILE ops do not emit a contradictory "claim it with @SCOPE" hint underneath a role refusal
                p["scope_refused"] = json!(true);
                println!("  [REFUSED] this session holds [{}]: it {}, not {}. Scopes are unchanged, and no file change in this script was applied.", rlabel, what, code.iter().take(4).cloned().collect::<Vec<_>>().join(", "));
                let ws = std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_else(|_| ".".to_string());
                println!("{}", role_refusal_recovery_hint(&me, &ws, &a, &code, agent_mode()));
                return Ok(());
            }
            if let Some(s0) = paths.iter().find(|x| spaced_entry_problem(&scope_item(x).0)) {
                p["scope_refused"] = json!(true);
                let fixed = paths.iter().map(|x| x.split_whitespace().collect::<Vec<_>>().join(", ")).collect::<Vec<_>>().join(", ");
                println!("  [REFUSED] scope entry '{s0}' holds a space and names no existing path: separate scope paths with commas. Did you mean: @SCOPE {aim} | {fixed} ? Scopes are unchanged, and no file change in this script was applied.");
                return Ok(());
            }
            for x in &paths {
                let (pat, sym, _) = scope_item(x);
                if !sym.is_empty() && isfile(&pat) {
                    let lines: Vec<String> = decode_bytes(&read_bytes(&pat).unwrap_or_default()).0.split('\n').map(String::from).collect();
                    if let Some(note) = resolve_scope(&pat, &lines, Some(&sym)).2.filter(|n| !n.is_empty()) {
                        println!("  [REFUSED] scope entry '{x}': {note}. Scopes are unchanged.");
                        return Ok(());
                    }
                }
            }
            let mut clashes: Vec<(String, String, String)> = vec![];
            for (name, other) in reg.as_object().unwrap() {
                if *name != me && truthy(vget(other, "scope")) {
                    for (x, y) in scope_overlap(&paths, &strs(vget(vget(other, "scope"), "paths"))) {
                        if !granted(Some(&me), &literal_base(&scope_item(&x).0)) {
                            clashes.push((name.clone(), x, y));
                        }
                    }
                }
            }
            // Comment (decision): a session that committed everything and then went quiet kept its claim until someone released it by hand, so other chats were refused for hours over files nobody was changing (Gemini, 2026-12-12); such a claim lapses when another session asks for it
            let mut lapsed: Vec<Value> = vec![];
            let names: BTreeSet<String> = clashes.iter().map(|c| c.0.clone()).collect();
            for name in &names {
                let rn = reg[name.as_str()].clone();
                if let Some(why) = scope_lapsed(name, &rn) {
                    let held = strs(vget(vget(&rn, "scope"), "paths"));
                    reg[name.as_str()]["scope"] = Value::Null;
                    reg[name.as_str()]["scope_lapsed"] = json!({"to": me, "time": now(), "paths": held});
                    wake_waiters(&reg, name, &held);
                    lapsed.push(json!({"session": name, "kind": format!("scope lapsed ({why}), taken by {me}"), "aim": "", "paths": held}));
                    println!("  [SCOPE LAPSED] {} held {} but was {}, so its claim was released for this session; it claims again with @SCOPE when it resumes", name, held.iter().take(6).cloned().collect::<Vec<_>>().join(", "), why);
                }
            }
            let gone: HashSet<String> = lapsed.iter().map(|e| vstr(vget(e, "session"))).collect();
            clashes.retain(|c| !gone.contains(&c.0));
            if !lapsed.is_empty() {
                let ep = events_path();
                let mut elog = load_json(Path::new(&ep), json!({"seq": 0, "events": []}));
                for e in lapsed {
                    push_event(&mut elog, e);
                }
                let _ = save_json(Path::new(&ep), &elog);
            }
            if !clashes.is_empty() {
                println!("  [SCOPE REFUSED] this scope overlaps another session's; scopes are unchanged:");
                FAIL_KINDS.lock().unwrap().insert("scope".to_string());
                for (name, x, y) in clashes.iter().take(6) {
                    println!("    {x}  overlaps  {name}'s  {y}{}", chat_link(name));
                }
                let names: BTreeSet<&String> = clashes.iter().map(|c| &c.0).collect();
                for name in names {
                    let rn = vget(&reg, name);
                    let a = vget(vget(rn, "scope"), "aim");
                    let aim_t = if truthy(a) { py_str(a) } else { rn.get("aim").map(py_str).unwrap_or_else(|| "?".to_string()) };
                    println!("    {} is working on: {} (last active {})", name, aim_t, ago_text(py_float(vget(rn, "last_active"))));
                }
                // Comment (decision): the holder's aim alone does not say whether the file is being changed right now; its last commit and any uncommitted change tell the user whether asking for a release is reasonable
                if g(&MODE) == "git" {
                    let fs: BTreeSet<String> = clashes.iter().take(6).map(|c| literal_base(&scope_item(&c.2).0).trim_start_matches('/').to_string()).collect();
                    for f in fs {
                        if isfile(&f) {
                            let log = run_git(&["log", "-1", "--format=%h %ar: %s", "--", &f]).1;
                            let dirty = run_git(&["status", "--porcelain", "--", &f]).1.trim().to_string();
                            println!("    {}: last commit {}{}", f, if log.is_empty() { "none" } else { &log }, if dirty.is_empty() { "; nothing uncommitted in it" } else { "; uncommitted changes in it now" });
                        }
                    }
                }
                println!("  -> narrow the scope, or tell the user: they can have that session release its scope, or grant this session the overlap with their own --grant command.");
                // Comment (decision): the claim stays all-or-nothing, so half of a cross-file change cannot land while its other half waits; the count and the free list only make the next step obvious
                let busy: HashSet<&String> = clashes.iter().map(|c| &c.1).collect();
                let free: Vec<String> = paths.iter().filter(|x| !busy.contains(x)).cloned().collect();
                println!("  {} of {} requested path(s) are free and {} are held by another chat; nothing was claimed, and the held ones are on WAITING ON.", free.len(), paths.len(), busy.len());
                if !free.is_empty() {
                    println!("  -> if the work on the free paths stands alone, claim them in their own @SCOPE ({}) and leave the rest waiting; when nothing in this script was applied, send @REDO <this script's number> with the @SCOPE line corrected.", free.iter().take(8).cloned().collect::<Vec<_>>().join(", "));
                }
                let items: Vec<(String, String)> = clashes.iter().map(|(n, x, _)| (x.clone(), n.clone())).collect();
                note_waiting(&mut reg, &me, &items, true);
                let _ = save_json(Path::new(&sp), &reg);
                return Ok(());
            }
            // Comment (decision): PM-459: a swarm worker's registry is in its own worktree, so a worker could claim a file its leader was changing in another folder; the other checkouts' uncommitted changes refuse the claim too
            let others = super::crossclaim::checkouts_now();
            for l in super::crossclaim::unread_lines(&others) {
                println!("{l}");
            }
            let cross = super::crossclaim::cross_clashes(&super::crossclaim::new_entries(&rec, &paths), &me, &others);
            if !cross.is_empty() {
                p["scope_refused"] = json!(true);
                FAIL_KINDS.lock().unwrap().insert("scope".to_string());
                for l in super::crossclaim::cross_lines(&cross) {
                    println!("{l}");
                }
                // Comment (invariant): like the refusals above, nothing is saved, so a claim of another session that lapsed for this request stays as it was
                return Ok(());
            }
            // Comment (invariant): 'at' is when this aim was first claimed, kept while the aim stays the same, so widening a scope never hides a message of the user that came before it from switch_hold
            let old = vget(&rec, "scope");
            let at = if same_aim(&vtext(vget(old, "aim")), &aim) && truthy(vget(old, "at")) { vget(old, "at").clone() } else { json!(now()) };
            reg[me.as_str()]["scope"] = json!({"aim": aim, "paths": paths, "at": at});
            if let Some((msg, said)) = moment.filter(|m| py_float(vget(&rec, "team_checked")) != m.0) {
                for l in switch_team_check(&reg, &me, &aim, &said, &paths) {
                    println!("{l}");
                }
                reg[me.as_str()]["team_checked"] = json!(msg);
            }
            if g(&MODE) == "git" {
                let (rc_br, cur_br, _) = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]);
                let cur_br = if rc_br == 0 { cur_br.trim().to_string() } else { String::new() };
                let m_tr = regex::Regex::new(r"^trust/(.+)-\d{8}-\d{6}$").unwrap().captures(&cur_br).map(|c| c[1].to_string());
                if !cur_br.is_empty() && cur_br != "HEAD" && !(m_tr.is_some() && m_tr.as_deref() != Some(me.as_str())) {
                    if !(m_tr.as_deref() == Some(me.as_str()) && truthy(vget(&reg[me.as_str()], "branch"))) {
                        reg[me.as_str()]["branch"] = json!(cur_br);
                    }
                }
            }
            event = json!({"session": me, "kind": "scope set", "aim": aim, "paths": paths});
        }
        let _ = save_json(Path::new(&sp), &reg);
        let ep = events_path();
        let mut log = load_json(Path::new(&ep), json!({"seq": 0, "events": []}));
        push_event(&mut log, event.clone());
        event = log["events"].as_array().and_then(|a| a.last()).cloned().unwrap_or(event);
        let _ = save_json(Path::new(&ep), &log);
    }
    let kind = vtext(vget(&event, "kind"));
    let paths = strs(vget(&event, "paths"));
    let tail = if paths.is_empty() { String::new() } else { format!(": {} | {}", vtext(vget(&event, "aim")), paths.join(", ")) };
    println!("  [SCOPE] {me} {kind}{tail}");
    if kind == "scope set" {
        let files = repo_files(".");
        let covered = files.iter().filter(|f| paths.iter().filter(|g| scope_item(g).1.is_empty()).any(|g| scope_path_covers(f, g))).count();
        if !files.is_empty() && (covered > 200 || covered * 3 > files.len()) {
            println!("  [SCOPE WIDE] this scope covers {} of {} files, and every other session is refused all of them: narrow it to the files this task changes and widen it later if needed.", covered, files.len());
        }
        if paths.iter().any(|g| matches!(literal_base(g).as_str(), "" | "docs" | "docs/trees")) {
            println!("  -> tree files are shared by every session: claim the tree_*.txt files this task edits, not the whole trees folder.");
        }
    }
    Ok(())
}

/// The files handed to this session (its inherited entries) that its scope still holds and `paths` leaves out: (path, giver).
pub fn given_kept(rec: &Value, paths: &[String]) -> Vec<(String, String)> {
    let held = strs(vget(vget(rec, "scope"), "paths"));
    let mut out: Vec<(String, String)> = vec![];
    for d in vget(rec, "inherited").as_array().cloned().unwrap_or_default() {
        let from = vstr(vget(&d, "from"));
        for p in strs(vget(&d, "paths")) {
            if held.contains(&p) && !paths.iter().any(|e| *e == p || scope_path_covers(&p, e)) && !out.iter().any(|(q, _)| *q == p) {
                out.push((p, from.clone()));
            }
        }
    }
    out
}

/// The line that says which handed files a new @SCOPE kept, and how to give them back.
pub fn kept_line(kept: &[(String, String)]) -> String {
    let mut givers: Vec<&String> = kept.iter().map(|(_, f)| f).collect();
    givers.dedup();
    let back = givers.iter().map(|f| format!("@RETURN {f} | <what was done>")).collect::<Vec<_>>().join(" or ");
    format!("  [SCOPE KEPT] the files handed to this session stay in its scope: {}; they leave it only when given back with {back}", kept.iter().map(|(p, _)| format!("/{p}")).collect::<Vec<_>>().join(", "))
}

/// Remember work session me could not do because another session holds it, and (once per item) tell the holder; call inside state_lock.
pub fn note_waiting(reg: &mut Value, me: &str, items: &[(String, String)], notify: bool) {
    note_blocked(reg, me, items, notify, false)
}

/// The same for files that hold another session's uncommitted changes, whether or not its scope covers them: that session is told, and [UNBLOCKED] comes once it commits or hands them over. Takes the state lock itself.
pub fn note_uncommitted(me: &str, items: &[(String, String)]) {
    let Ok(_lock) = state_lock("note_uncommitted") else { return };
    let sp = sessions_path();
    let mut reg = load_json(Path::new(&sp), json!({}));
    note_blocked(&mut reg, me, items, true, true);
    let _ = save_json(Path::new(&sp), &reg);
}

fn note_blocked(reg: &mut Value, me: &str, items: &[(String, String)], notify: bool, dirty: bool) {
    reg.as_object_mut().unwrap().entry(me.to_string()).or_insert(json!({}));
    let mut have: HashSet<(String, String)> = vget(&reg[me], "waiting").as_array().map(|a| a.iter().map(|w| (vstr(vget(w, "path")), vstr(vget(w, "owner")))).collect()).unwrap_or_default();
    for (path, owner) in items {
        if owner == me || have.contains(&(path.clone(), owner.clone())) {
            continue;
        }
        have.insert((path.clone(), owner.clone()));
        // Comment (decision): runs0 is the session's script count when the item was first blocked, so the footer can tell how many scripts the user relayed past it without settling it (unsettled_clash_lines)
        let runs0 = reg[me].get("runs").cloned().unwrap_or(json!(0));
        let mut entry = json!({"path": path, "owner": owner, "script": CURRENT_SCRIPT.lock().unwrap().clone(), "time": now(), "runs0": runs0});
        if dirty {
            entry["dirty"] = json!(true);
        }
        if reg[me].get("waiting").is_none() {
            reg[me]["waiting"] = json!([]);
        }
        if let Some(a) = reg[me]["waiting"].as_array_mut() {
            a.push(entry);
        }
        if notify && has(reg, owner) {
            let why = if dirty { format!("your uncommitted changes in {path}{}: commit them, or hand them over", chat_link(me)) } else { format!("your scope on {path}{}: finish and release it, or hand it over", chat_link(me)) };
            log_event(json!({"session": me, "kind": "message", "to": owner, "text": format!("session {me} is blocked by {why} (sent by the harness)")}));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(partition("a | b|c", "|"), ("a ", " b|c"));
        assert_eq!(partition("abc", "|"), ("abc", ""));
        assert_eq!(py_str(&json!(true)), "True");
        assert_eq!(py_str(&json!("x")), "x");
        assert!(session_end_other_refusal("w", "me").starts_with("  [SESSION END REFUSED] 'w' is another session, not this one (me)"));
        let mut log = json!({"seq": 0, "events": []});
        for i in 0..205 {
            push_event(&mut log, json!({"i": i}));
        }
        assert_eq!(log["seq"], 205);
        assert_eq!(log["events"].as_array().unwrap().len(), 200);
        assert_eq!(log["events"][0]["i"], 5);
    }

    #[test]
    fn a_new_scope_keeps_the_handed_files_until_they_are_returned() {
        let rec = json!({"scope": {"aim": "x", "paths": ["a.rs", "b.rs", "mine.rs"]}, "inherited": [{"from": "lead", "paths": ["a.rs", "b.rs", "gone.rs"]}]});
        let kept = given_kept(&rec, &["new.rs".to_string()]);
        assert_eq!(kept, vec![("a.rs".to_string(), "lead".to_string()), ("b.rs".to_string(), "lead".to_string())], "handed files stay; one already dropped (gone.rs) and the session's own (mine.rs) do not");
        assert_eq!(given_kept(&rec, &["a.rs".to_string(), "src/*".to_string()]), vec![("b.rs".to_string(), "lead".to_string())], "a handed file the new scope names is not added twice");
        assert!(given_kept(&rec, &["*.rs".to_string()]).is_empty(), "a glob that covers them keeps them already");
        let line = kept_line(&kept);
        assert!(line.contains("[SCOPE KEPT]") && line.contains("/a.rs, /b.rs") && line.contains("@RETURN lead | <what was done>"), "{line}");
        let plain = json!({"scope": {"aim": "x", "paths": ["a.rs"]}});
        assert!(given_kept(&plain, &["new.rs".to_string()]).is_empty(), "a session handed nothing claims exactly what it names");
        let returned = json!({"scope": {"aim": "x", "paths": ["a.rs"]}, "inherited": []});
        assert!(given_kept(&returned, &["new.rs".to_string()]).is_empty(), "after @RETURN nothing is kept");
    }

    #[test]
    fn unpushed_commits_warning_cases() {
        assert!(unpushed_commits_warning("local", "main", 0, &["abc fix".into()], &[], true).is_none());
        assert!(unpushed_commits_warning("git", "HEAD", 0, &["abc fix".into()], &[], true).is_none());
        assert!(unpushed_commits_warning("git", "main", 0, &[], &[], true).is_none());
        let w = unpushed_commits_warning("git", "trust/s1", 0, &["aaa one".into(), "bbb two".into()], &[], true).unwrap();
        assert!(w.contains("[UNPUSHED COMMITS]") && w.contains("trust/s1") && w.contains("2 commit(s)") && w.contains("aaa, bbb"));
        let w2 = unpushed_commits_warning("git", "feat/x", 128, &[], &["111 a".into(), "222 b".into(), "333 c".into(), "444 d".into()], true).unwrap();
        assert!(w2.contains("[UNPUSHED BRANCH]") && w2.contains("feat/x") && w2.contains("4 unpushed commit(s)") && w2.contains("+1 more"));
        assert!(unpushed_commits_warning("git", "feat/x", 128, &[], &[], true).is_none());
        assert!(unpushed_commits_warning("git", "feat/x", 128, &[], &["111 a".into()], false).is_none());
    }

    #[test]
    fn role_refusal_recovery_hint_cases() {
        let h1 = role_refusal_recovery_hint("ui-advisor", "D:\\proj", &[], &["docs/prototypes/a.html".into()], false);
        assert!(h1.contains("'@ROLE ba'") && h1.contains("--workspace \"D:\\proj\" --session-role ui-advisor ba"), "{h1}");
        let h2 = role_refusal_recovery_hint("ui-advisor", "D:\\proj", &[], &["src/app.rs".into()], false);
        assert!(h2.contains("--session-role ui-advisor worker"), "{h2}");
        let h3 = role_refusal_recovery_hint("ui-advisor", "D:\\proj", &[], &["docs/specs/x.md".into()], true);
        assert!(h3.contains("@DESK --session-role ui-advisor ba"), "{h3}");
    }
}
