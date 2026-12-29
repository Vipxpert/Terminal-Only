// /llm_harness/rust/crates/harness-core/src/engine/r3/enforce.rs
// harness.py 15430-15730: holding a locked session until its wait is met (typed BREAK at the console), the brake, --release / --unbrake, the auto line's markers, and the check gate (content fingerprint, check_exempt, commit_check_problem, check_evidence, evidence_text).

use super::stubs::*;
use super::messages::*;
use super::peermsg::*;
use super::peers::*;
use super::waits::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::{json, Value};
use std::io::{IsTerminal, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{LazyLock, Mutex};

pub static _TYPED_KEYS: Mutex<Vec<char>> = Mutex::new(Vec::new());

#[cfg(windows)]
extern "C" {
    fn _kbhit() -> i32;
    fn _getwch() -> u16;
}

/// Python's sys.__stdout__: the real console, past any capture, for echoing typed keys.
// Comment (workaround): Python echoed the keys on sys.__stdout__, the real console, past its own output swap; so this writes to std's stdout directly, not through print/write_out
fn raw_out(s: &str) {
    let mut o = std::io::stdout();
    let _ = o.write_all(s.as_bytes());
    let _ = o.flush();
}

/// Wait up to secs seconds while reading keys typed at the Windows console; Ok(Some(line)) when Enter is pressed, Ok(None) when the time ran out, Err(()) for Ctrl+C (Python raised KeyboardInterrupt). Elsewhere it only sleeps.
pub fn _poll_typed(secs: f64) -> Result<Option<String>, ()> {
    if !cfg!(windows) || !std::io::stdout().is_terminal() {
        std::thread::sleep(std::time::Duration::from_secs_f64(secs.max(0.0)));
        return Ok(None);
    }
    #[cfg(windows)]
    {
        let end = now() + secs;
        while now() < end {
            if unsafe { _kbhit() } == 0 {
                std::thread::sleep(std::time::Duration::from_millis(50));
                continue;
            }
            let ch = char::from_u32(unsafe { _getwch() } as u32).unwrap_or('\u{fffd}');
            let mut keys = _TYPED_KEYS.lock().unwrap();
            match ch {
                '\r' | '\n' => {
                    let line: String = keys.drain(..).collect();
                    raw_out("\n");
                    return Ok(Some(line));
                }
                '\x03' => return Err(()),
                '\x08' => {
                    if keys.pop().is_some() {
                        raw_out("\x08 \x08");
                    }
                }
                '\x00' | '\u{e0}' => {
                    unsafe { _getwch() };
                }
                c => {
                    keys.push(c);
                    raw_out(&c.to_string());
                }
            }
        }
    }
    Ok(None)
}

/// Whether a typed line breaks a wait on mids: BREAK, or BREAK and one of its message ids, in any case and spacing.
pub fn is_break_word(typed: &str, mids: &[String]) -> bool {
    let norm = typed.to_uppercase().split_whitespace().collect::<Vec<_>>().join(" ");
    norm == "BREAK" || mids.iter().any(|x| norm == format!("BREAK {}", x.trim().to_uppercase()))
}

fn broke_line(me: &str, w: &Value) -> Result<String, String> {
    _set_session_wait(me, None, None)?;
    let mids = strs(vget(w, "mids"));
    println!("  [WAIT_BROKEN] user broke persisted wait on [{}] ({})", mids.first().cloned().unwrap_or_else(|| "WAIT".into()), _format_wait_requirements(w));
    Ok("broken".into())
}

/// Keep a locked session waiting until its message wait is met. -> 'met', 'broken', 'timeout' or 'skipped'.
pub fn _poll_session_wait(me: &str, w: &Value) -> Result<String, String> {
    let forced = env("LLM_HARNESS_WAIT_POLL").unwrap_or_default().trim().to_string();
    let limit = if !forced.is_empty() {
        forced.parse::<f64>().map_err(|_| format!("could not convert string to float: {}", py_repr(&forced)))?
    } else if agent_mode() || std::io::stdout().is_terminal() {
        default_wait_secs()
    } else {
        return Ok("skipped".into());
    };
    let mids = strs(vget(w, "mids"));
    wait_banner(me, w);
    let deadline = now() + limit;
    loop {
        let cur = vget(vget(&load_json(Path::new(&sessions_path()), json!({})), me), "waiting_msg").clone();
        if !truthy(&cur) {
            return Ok("met".into());
        }
        if truthy(vget(&cur, "peer")) {
            if !_new_peer_replies_since(me, &vtext(vget(&cur, "to_ws")), &strs(vget(&cur, "targets")), py_float(vget(&cur, "started_at"))).is_empty() {
                return Ok("met".into());
            }
            let rule = vtext(vget(&cur, "rule"));
            let cmids = strs(vget(&cur, "mids"));
            if rule != "reply" && rule != "both" && !cmids.is_empty() {
                let ps = load_json(Path::new(&peer_messages_path()), json!({"msgs": []}));
                let all = vget(&ps, "msgs").as_array().cloned().unwrap_or_default();
                let ts = match cur.get("target_state") { Some(v) => py_str(v), None => "ack".into() };
                let want = *MSG_RANK.get(ts.as_str()).unwrap_or(&2);
                let ok = cmids.iter().all(|x| {
                    let st = all.iter().find(|m| vtext(vget(m, "id")).to_uppercase() == x.to_uppercase()).map(|m| vget(m, "receipt").get("state").map(py_str).unwrap_or_else(|| "queued".into())).unwrap_or_else(|| "queued".into());
                    *MSG_RANK.get(st.as_str()).unwrap_or(&0) >= want
                });
                if ok {
                    return Ok("met".into());
                }
            }
        } else if _wait_status(&cur, me).0 {
            return Ok("met".into());
        }
        if now() >= deadline {
            return Ok("timeout".into());
        }
        match _poll_typed((deadline - now()).max(0.05).min(0.5)) {
            Ok(Some(typed)) => {
                if is_break_word(&typed, &mids) {
                    _notify_break(w);
                    return broke_line(me, w);
                }
            }
            Ok(None) => {}
            Err(()) => {
                if _prompt_break_wait(w) {
                    return broke_line(me, w);
                }
            }
        }
    }
}

fn with_mids(w: &Value, mids: &[String]) -> Value {
    let mut c = w.clone();
    c["mids"] = json!(mids);
    c
}

fn block_ops(p: &mut Value, why: &str) {
    if let Some(ops) = p.get_mut("ops").and_then(|o| o.as_array_mut()) {
        for op in ops.iter_mut().filter(|o| o.is_object()) {
            op["blocked"] = json!(why);
        }
    }
}

fn print_local_replies(me: &str, replies: &[Value]) {
    if !replies.is_empty() {
        mark_messages_delivered(me, &replies.iter().map(|m| vtext(&m["id"])).collect::<Vec<_>>());
        for rep_m in replies {
            println!("  [REPLY] [{}] from {}: {}", vtext(&rep_m["id"]), rep_m.get("from").map(py_str).unwrap_or_else(|| "?".into()), rep_m.get("text").map(py_str).unwrap_or_default());
        }
    }
}

fn print_peer_replies(w: &Value, replies: &[Value]) {
    if replies.is_empty() {
        return;
    }
    mark_peer_message_delivered(&replies.iter().map(|m| vtext(&m["id"])).collect::<Vec<_>>());
    let alias = if truthy(vget(w, "to_alias")) { py_str(&w["to_alias"]) } else { "peer".into() };
    for rep_m in replies {
        println!("  [REPLY] [{}] from {alias}:{}: {}", vtext(&rep_m["id"]), rep_m.get("from_session").map(py_str).unwrap_or_else(|| "?".into()), rep_m.get("text").map(py_str).unwrap_or_default());
    }
}

/// Whether a peer wait is answered: a reply from the awaited session since the wait began, or, for an ack rule, every message's receipt at the wanted state. -> (met, the replies)
fn peer_wait_met(me: &str, w: &Value) -> (bool, Vec<Value>) {
    let replies = _new_peer_replies_since(me, &vtext(vget(w, "to_ws")), &strs(vget(w, "targets")), py_float(vget(w, "started_at")));
    if !replies.is_empty() {
        return (true, replies);
    }
    let (rule, mids) = (vtext(vget(w, "rule")), strs(vget(w, "mids")));
    if rule == "reply" || rule == "both" || mids.is_empty() {
        return (false, replies);
    }
    let ps = load_json(Path::new(&peer_messages_path()), json!({"msgs": []}));
    let all = vget(&ps, "msgs").as_array().cloned().unwrap_or_default();
    let ts = match w.get("target_state") { Some(v) => py_str(v), None => "ack".into() };
    let want = *MSG_RANK.get(ts.as_str()).unwrap_or(&2);
    let ok = mids.iter().all(|x| {
        let st = all.iter().find(|m| vtext(vget(m, "id")).to_uppercase() == x.to_uppercase()).map(|m| vget(m, "receipt").get("state").map(py_str).unwrap_or_else(|| "queued".into())).unwrap_or_else(|| "queued".into());
        *MSG_RANK.get(st.as_str()).unwrap_or(&0) >= want
    });
    (ok, replies)
}

/// If a previous @WAIT_MSG was interrupted, keep the session blocked until the awaited receipt/reply arrives or the user types BREAK <M-###>.
pub fn enforce_session_wait(p: &mut Value) -> Result<(), String> {
    let me = vtext(vget(p, "session"));
    if me.is_empty() || truthy(vget(p, "side")) {
        return Ok(());
    }
    let w = vget(vget(&load_json(Path::new(&sessions_path()), json!({})), &me), "waiting_msg").clone();
    if !truthy(&w) {
        return Ok(());
    }
    let mids = strs(vget(&w, "mids"));
    let t = |k: &str| truthy(vget(p, k));
    // Comment (invariant): a waiting session must still be able to answer, or two chats waiting on each other could never release one another; so a script that only sends messages or acks (no edits, notes, git, @RUN, scope or session changes) skips the lock, and everything else still waits
    if (t("msgs") || t("msg_acks")) && !(t("ops") || t("notes") || t("goal") || t("git") || t("undo") || t("runs") || t("git_init") || !vget(p, "scope").is_null() || t("scope_end") || t("session_end")) {
        return Ok(());
    }
    let soft = strs(vget(&w, "soft"));
    // Comment (decision): owner 2026-12-15: an auto-shell chat's scripts run in the desk as the user, outside agent mode, and there its expected-reply wait (soft) locked the edits; a wait of only soft messages goes this way wherever the script runs
    if (agent_mode() || (!mids.is_empty() && mids.iter().all(|m| soft.contains(m)))) && env("LLM_HARNESS_WAIT_POLL").unwrap_or_default().trim().is_empty() {
        // Comment (decision): owner 2026-12-15: in auto-shell the lock polled up to 600s on every script and then asked a console no one sees for BREAK; an answered wait is settled here, an expected reply (expect_replies) holds nothing up, and a wait the chat chose with @WAIT_MSG holds its changes back at once, with the ways out named
        let peer = truthy(vget(&w, "peer"));
        // Comment (decision): 2026-12-23: a message to a swarm worker is a peer wait, which here polled up to 600s on each of the leader's later scripts, reads included; it is settled when answered, as a local wait is, and otherwise holds back only a wait the chat chose with @WAIT_MSG
        let peer_met = if peer { peer_wait_met(&me, &w) } else { (false, vec![]) };
        let done: Vec<String> = if peer {
            if peer_met.0 { mids.clone() } else { vec![] }
        } else {
            mids.iter().filter(|m| _wait_status(&with_mids(&w, &[(*m).clone()]), &me).0).cloned().collect()
        };
        if !done.is_empty() {
            if peer {
                _set_session_wait(&me, None, None)?;
                print_peer_replies(&w, &peer_met.1);
            } else {
                let replies = _wait_status(&with_mids(&w, &done), &me).2;
                _set_session_wait(&me, None, Some(&done))?;
                print_local_replies(&me, &replies);
            }
            println!("  [WAIT_MSG] {} answered (the answer is above); this script goes on", done.join(", "));
            wait_done(&with_mids(&w, &done), "answered");
        }
        let hard: Vec<&String> = mids.iter().filter(|m| !soft.contains(m) && !done.contains(m)).collect();
        if hard.is_empty() {
            return Ok(());
        }
        let req = _format_wait_requirements(&w);
        let h = hard[0];
        println!("  [WAIT_LOCKED] session {me} still waits on [{h}] ({req}), a wait this chat chose with @WAIT_MSG, so its changes are held back; wait for it in the background with '@WAIT_MSG {h}', or take the message back with '@UNSEND {h}'");
        block_ops(p, &format!("session {me} is locked in @WAIT_MSG ({req})"));
        return Ok(());
    }
    if _poll_session_wait(&me, &w)? == "broken" {
        return Ok(());
    }
    let (mut rows, mut replies): (Vec<(String, String, String, String)>, Vec<Value>) = (vec![], vec![]);
    if truthy(vget(&w, "peer")) {
        let ts = match w.get("target_state") { Some(v) => py_str(v), None => "ack".into() };
        let want_rank = *MSG_RANK.get(ts.as_str()).unwrap_or(&2);
        let started_at = py_float(vget(&w, "started_at"));
        let pstore = if isfile(&peer_messages_path()) { load_json(Path::new(&peer_messages_path()), json!({"seq": 0, "msgs": []})) } else { json!({"seq": 0, "msgs": []}) };
        let all = vget(&pstore, "msgs").as_array().cloned().unwrap_or_default();
        replies = _new_peer_replies_since(&me, &vtext(vget(&w, "to_ws")), &strs(vget(&w, "targets")), started_at);
        let all_ok = !mids.is_empty()
            && mids.iter().all(|mid| match all.iter().find(|m| vtext(vget(m, "id")).to_uppercase() == mid.to_uppercase()) {
                Some(m) => *MSG_RANK.get(vget(m, "receipt").get("state").map(py_str).unwrap_or_else(|| "queued".into()).as_str()).unwrap_or(&0) >= want_rank,
                None => false,
            });
        let rule = vtext(vget(&w, "rule"));
        if !replies.is_empty() || (all_ok && rule != "reply" && rule != "both") {
            _set_session_wait(&me, None, None)?;
            if !replies.is_empty() {
                mark_peer_message_delivered(&replies.iter().map(|m| vtext(&m["id"])).collect::<Vec<_>>());
                let alias = if truthy(vget(&w, "to_alias")) { py_str(&w["to_alias"]) } else { "peer".into() };
                for rep_m in &replies {
                    println!("  [REPLY] [{}] from {alias}:{}: {}", vtext(&rep_m["id"]), rep_m.get("from_session").map(py_str).unwrap_or_else(|| "?".into()), rep_m.get("text").map(py_str).unwrap_or_default());
                }
            }
            println!("  [WAIT_MSG] {} answered while away (the answer is above); this script goes on", if mids.is_empty() { "wait".to_string() } else { mids.join(", ") });
            wait_done(&w, "answered while away");
            return Ok(());
        }
    } else {
        let (met, r, rp) = _wait_status(&w, &me);
        rows = r;
        replies = rp;
        if met {
            _set_session_wait(&me, None, None)?;
            print_local_replies(&me, &replies);
            println!("  [WAIT_MSG] {} answered while away (the answer is above); this script goes on", if mids.is_empty() { "wait".to_string() } else { mids.join(", ") });
            wait_done(&w, "answered while away");
            return Ok(());
        }
    }
    let req = _format_wait_requirements(&w);
    let primary = mids.first().cloned().unwrap_or_else(|| "WAIT".into());
    if _prompt_break_wait(&w) {
        _set_session_wait(&me, None, None)?;
        println!("  [WAIT_BROKEN] user broke persisted wait on [{primary}] ({req})");
        return Ok(());
    }
    println!("  [WAIT_LOCKED] session {me} is still waiting on [{primary}] ({req}); Ctrl+C does not clear \u{2014} rerun and type 'BREAK {primary}' to break and report to the AI; a chat may send '@UNSEND {primary}' alone to take back a message no one has read yet, which ends its wait.");
    for (row_mid, to, st, note) in &rows {
        println!("    {row_mid} {to}: {st}{}", if note.is_empty() { String::new() } else { format!(" ({note})") });
    }
    for rep_m in &replies {
        println!("    reply so far [{}] from {}: {}", vtext(&rep_m["id"]), rep_m.get("from").map(py_str).unwrap_or_else(|| "?".into()), rep_m.get("text").map(py_str).unwrap_or_default());
    }
    block_ops(p, &format!("session {me} is locked in @WAIT_MSG ({req})"));
    Ok(())
}

/// A braked session acknowledges with @BRAKE_ACK before it changes anything; reads and searches still run.
pub fn enforce_brake(p: &mut Value) -> Result<(), String> {
    let me = vtext(vget(p, "session"));
    if me.is_empty() {
        return Ok(());
    }
    let ack = truthy(vget(p, "brake_ack"));
    let brake;
    {
        let _lock = state_lock("enforce_brake")?;
        let mut reg = load_json(Path::new(&sessions_path()), json!({}));
        brake = vget(vget(&reg, &me), "brake").clone();
        if truthy(&brake) && ack {
            reg[&me]["brake"] = Value::Null;
            let _ = save_json(Path::new(&sessions_path()), &reg);
            log_event(json!({"session": me, "kind": "brake acknowledged", "to": brake["from"], "text": format!("{me} read your brake and continues")}));
        }
    }
    if !truthy(&brake) {
        return Ok(());
    }
    let from = py_str(&brake["from"]);
    if ack {
        println!("  [BRAKE ACKNOWLEDGED] the brake from session {from} is lifted");
        return Ok(());
    }
    println!("  [BRAKED] session {from} (an AI, not the user) paused this session's changes: {}", py_str(&brake["text"]));
    println!("  -> take it into account, tell the user, and add @BRAKE_ACK to the next script; until then file changes, git and @RUN are refused here (reads still run).");
    block_ops(p, &format!("this session is braked by session {from}; add @BRAKE_ACK first"));
    p["git"] = json!([]);
    p["runs"] = json!([]);
    p["undo"] = json!([]);
    Ok(())
}

/// User-only commands: --release <session> ends a session and frees its scope; --unbrake <session> lifts a brake on it.
pub fn session_cli(flag: &str) -> Result<(), String> {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let i = args.iter().position(|a| a == flag).unwrap_or(0);
    let sess = args.get(i + 1).cloned().unwrap_or_default();
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() || sess.is_empty() {
        println!("usage: harness.py --workspace <project folder> {flag} <session>{}", if err.is_empty() { String::new() } else { format!(" | {err}") });
        return Ok(());
    }
    // Comment (decision): owner 2026-12-29: '@DESK --release port-r1' answered "no session named port-r1", since its record sat in another checkout's registry; a name not recorded here is looked up in the project's other folders and released there only when exactly one holds it, so two records of one name never lose the wrong one
    if load_json(Path::new(&sessions_path()), json!({})).get(&sess).is_none() {
        let found = session_folders(&sess);
        if found.len() > 1 {
            println!("session {sess} is not recorded in this folder but in {} others: {}; nothing changed, since releasing one could end the other: release it from the folder it belongs to", found.len(), found.join(", "));
            return Ok(());
        }
        if let Some(f) = found.first() {
            let err = enter_workspace(Some(f));
            if !err.is_empty() {
                println!("session {sess} is recorded in the folder {f}, which could not be entered: {err}; nothing changed");
                return Ok(());
            }
            println!("session {sess} is recorded in the folder {f}, not here, so it is released there");
        }
    }
    let kind;
    {
        let _lock = state_lock("session_cli")?;
        let mut reg = load_json(Path::new(&sessions_path()), json!({}));
        if reg.get(&sess).is_none() {
            let mut names: Vec<String> = reg.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
            names.sort();
            println!("no session named {sess} in this folder or the project's other folders; sessions here: {}", if names.is_empty() { "none".to_string() } else { names.join(", ") });
            return Ok(());
        }
        if flag == "--release" {
            let freed = strs(vget(vget(&reg[&sess], "scope"), "paths"));
            reg.as_object_mut().unwrap().remove(&sess);
            wake_waiters(&mut reg, &sess, &freed);
            kind = "session released by the user";
        } else {
            reg[&sess]["brake"] = Value::Null;
            kind = "brake lifted by the user";
        }
        let _ = save_json(Path::new(&sessions_path()), &reg);
        log_event(json!({"session": sess, "kind": kind}));
    }
    println!("{}: {sess}", kind.to_uppercase());
    Ok(())
}

/// The project's other folders (main checkout and worktrees on disk) whose session registry records `name`.
pub fn session_folders(name: &str) -> Vec<String> {
    sibling_checkouts().into_iter().filter(|(_, state)| load_json(Path::new(&join(&[state, "sessions.json"])), json!({})).get(name).is_some()).map(|(f, _)| f).collect()
}

pub static AUTO_LINE: Mutex<String> = Mutex::new(String::new());
pub const AUTO_MAX: i64 = 10;
pub static _AUTO_BAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\s*(?:-> )?\[(?:REFUSED|SCOPE REFUSED|SCOPE ALERT|SHARED FILE|BRAKED|NOT SENT|RELEASE REFUSED|MALFORMED|ROLLED BACK)\b").unwrap());

/// True when the running session currently holds another session's lent work.
pub fn is_borrower() -> bool {
    let cur = CURRENT_SESSION.lock().unwrap().clone();
    match cur.filter(|c| !c.is_empty()) {
        Some(c) => std::panic::catch_unwind(|| truthy(vget(vget(&load_json(Path::new(&sessions_path()), json!({})), &c), "borrowed"))).unwrap_or(false),
        None => false,
    }
}

pub const CHECK_EXEMPT: &[&str] = &["**/*.md", "docs/**"];

fn exempt_globs(policy: &Value) -> Vec<String> {
    let g = strs(vget(policy, "check_exempt"));
    if g.is_empty() { CHECK_EXEMPT.iter().map(|s| s.to_string()).collect() } else { g }
}

/// A hash of the working tree's contents, independent of commits, so a check stays evidence exactly while the files it ran on are unchanged. None outside git.
pub fn content_fingerprint() -> Option<String> {
    if run_git(&["rev-parse", "--is-inside-work-tree"]).0 != 0 {
        return None;
    }
    // Comment (decision): a private index kept between runs, so git re-hashes only changed files; the real index and HEAD are never touched
    let hd = g(&HARNESS_DIR);
    let index = abspath(&join(&[&hd, "fingerprint.index"]));
    let mut excl: Vec<String> = crate::storage::MEMORY_DIRS.iter().map(|d| format!(":(exclude){d}")).collect();
    excl.extend(exempt_globs(&git_policy()).iter().map(|gl| format!(":(exclude,glob){gl}")));
    makedirs(&hd);
    // Comment (workaround): run_timeout inherits stderr unless redirected, so 'git add -A' on Windows leaked 'LF will be replaced by CRLF' ahead of the held harness header in agent mode (2026-12-21).
    let mut add = Command::new("git");
    add.args(["add", "-A", "--", "."]).args(&excl).env("GIT_INDEX_FILE", &index).stdin(Stdio::null()).stderr(Stdio::null());
    if !run_timeout(&mut add, 120.0).map(|(s, _)| s.success()).unwrap_or(false) {
        return None;
    }
    let mut wt = Command::new("git");
    wt.args(["write-tree"]).env("GIT_INDEX_FILE", &index).stdin(Stdio::null()).stderr(Stdio::null());
    let (st, out) = run_timeout(&mut wt, 60.0)?;
    if !st.success() {
        return None;
    }
    let t = String::from_utf8_lossy(&out).trim().to_string();
    if t.is_empty() { None } else { Some(t) }
}

/// True for a path whose changes need no check: the harness's memory, or a git.json check_exempt glob (Markdown and docs/ by default).
pub fn check_exempt(path: &str, policy: &Value) -> bool {
    let p = path.trim().replace('\\', "/");
    let p = p.trim_start_matches('/');
    crate::storage::in_memory_dir(p) || exempt_globs(policy).iter().any(|gl| fnmatch(p, gl) || (gl.starts_with("**/") && fnmatch(p, &gl[3..])))
}

/// Why git.json's require_check refuses this commit, or ''.
pub fn commit_check_problem(need: &Value, paths: &[String], policy: &Value) -> String {
    if paths.iter().all(|p| check_exempt(p, policy)) {
        return String::new();
    }
    let Some(cur) = content_fingerprint() else {
        println!("  [CHECK GATE] the working tree could not be fingerprinted, so the require_check gate was skipped for this commit");
        return String::new();
    };
    let need_any = *need == Value::Bool(true);
    let need_s = py_str(need);
    // Comment (workaround): Python searched with re; the regex crate is the nearest, and a pattern it rejects falls back to a plain substring test as Python's did on re.error
    let rx = if need_any { None } else { Some(Regex::new(&need_s)) };
    let matches = |cmd: &str| match &rx {
        None => true,
        Some(Ok(r)) => r.is_match(cmd),
        Some(Err(_)) => cmd.contains(&need_s),
    };
    if let Some(o) = load_json(Path::new(&sessions_path()), json!({})).as_object() {
        for rec in o.values() {
            if vget(rec, "checks").as_array().map(|cs| cs.iter().any(|c| c["exit"] == 0 && c["fp"] == cur.as_str() && matches(&vtext(vget(c, "cmd"))))).unwrap_or(false) {
                return String::new();
            }
        }
    }
    format!("this project's git.json requires a passing check ({}) on the files exactly as they are now, and none matches: run it with @RUN in a script before this commit (a script's commits run before its @RUN), then commit", if need_any { "any @RUN".to_string() } else { need_s })
}

fn history_recs() -> Vec<Value> {
    py_glob(&join(&[&g(&HISTORY_DIR), "*.json"])).iter().map(|hp| load_json(Path::new(hp), Value::Null)).filter(|r| truthy(r) && truthy(vget(r, "files"))).collect()
}

/// What the harness itself saw check this session's latest edits: its newest @RUN in or after its last file-changing script, or why there is none.
pub fn check_evidence(session: &str) -> Value {
    let checks = vget(vget(&load_json(Path::new(&sessions_path()), json!({})), session), "checks").as_array().cloned().unwrap_or_default();
    let recs: Vec<Value> = history_recs().into_iter().filter(|r| r["session"] == session).collect();
    let last = recs.iter().map(|r| py_int(vget(r, "num"))).max().unwrap_or(0).max(0);
    let after: Vec<&Value> = checks.iter().filter(|c| py_int(vget(c, "num")) >= last).collect();
    if let Some(c) = after.last() {
        return json!({"cmd": vget(c, "cmd"), "exit": vget(c, "exit"), "at": vget(c, "script"), "num": py_int(vget(c, "num")), "fp": vget(c, "fp")});
    }
    let edit = recs.iter().find(|r| py_int(vget(r, "num")) == last).map(|r| vget(r, "id").clone()).filter(|v| truthy(v));
    json!({"none": match edit { Some(e) => format!("no @RUN since its last edit ({})", py_str(&e)), None => "no edit or @RUN recorded".into() }})
}

/// A milestone's evidence for the footer: the check and its exit code, OUTDATED once any later script changed files.
pub fn evidence_text(ev: &Value) -> String {
    if !truthy(ev) {
        return String::new();
    }
    if truthy(vget(ev, "none")) {
        return format!(" [UNVERIFIED: {}]", py_str(&ev["none"]));
    }
    let cur = if truthy(vget(ev, "fp")) { content_fingerprint() } else { None };
    let stale = match cur {
        // Comment (decision): in git the check is compared with the files themselves, so an unrelated script does not outdate it and an edit made outside the harness does
        Some(c) => if ev["fp"] == c.as_str() { String::new() } else { ", OUTDATED: the files changed since this check ran".into() },
        None => {
            let n = py_int(vget(ev, "num"));
            let mut later: Vec<String> = history_recs().into_iter().filter(|r| py_int(vget(r, "num")) > n).map(|r| if truthy(vget(&r, "id")) { py_str(&r["id"]) } else { "?".into() }).collect();
            later.sort();
            if later.is_empty() { String::new() } else { format!(", OUTDATED: files changed since by {}", later[..later.len().min(3)].join(", ")) }
        }
    };
    let ok = ev.get("exit").and_then(|v| v.as_f64()) == Some(0.0);
    format!(" [{}: {} -> exit {} at {}{stale}]", if ok { "checked" } else { "CHECK FAILED" }, py_str(vget(ev, "cmd")), py_str(vget(ev, "exit")), py_str(vget(ev, "at")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_bits() {
        assert!(_AUTO_BAD.is_match("ok\n  -> [SCOPE REFUSED] x"));
        assert!(!_AUTO_BAD.is_match("[REFUSEDX] y"));
        let pol = json!({});
        assert!(check_exempt("README.md", &pol) && check_exempt("/a/b/c.md", &pol) && check_exempt("docs/x.txt", &pol) && check_exempt(".llm_harness/notes.json", &pol));
        assert!(!check_exempt("src/main.rs", &pol));
        assert!(check_exempt("src/gen.rs", &json!({"check_exempt": ["src/gen.rs"]})));
        assert_eq!(evidence_text(&json!({})), "");
        assert_eq!(evidence_text(&json!({"none": "no edit or @RUN recorded"})), " [UNVERIFIED: no edit or @RUN recorded]");
        assert_eq!(_poll_typed(0.0), Ok(None));
    }

    #[test]
    fn only_break_or_break_with_its_id_ends_a_wait() {
        let mids = vec!["M-12".to_string(), "PM-7".to_string()];
        for ok in ["BREAK", "break", "  Break  ", "BREAK M-12", "break   m-12", "Break pm-7"] {
            assert!(is_break_word(ok, &mids), "{ok}");
        }
        for no in ["", "n", "BREAK M-13", "BREAKM-12", "please break", "BREAK M-12 now"] {
            assert!(!is_break_word(no, &mids), "{no}");
        }
    }
}
