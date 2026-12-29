// /llm_harness/rust/crates/harness-core/src/engine/r3/msgsend.rs
// harness.py 15104-15429: @WAIT_MSG (wait_for_messages), @PING, sending @MESSAGE / @SCOPE_REQUEST / @BRAKE (send_messages), and the replay's wait note and rerun hint.

use super::stubs::*;
use super::messages::*;
use super::peermsg::*;
use super::peers::*;
use super::split::*;
use super::swarmlife::*;
use super::swarmrun::*;
use super::waits::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::LazyLock;

fn get_or(m: &Value, k: &str, default: &str) -> String {
    match m.get(k) {
        Some(v) => py_str(v),
        None => default.to_string(),
    }
}

fn cwd() -> String {
    std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

fn store_at(path: &str) -> Value {
    let s = load_json(Path::new(path), json!({"seq": 0, "msgs": []}));
    if truthy(&s) { s } else { json!({"seq": 0, "msgs": []}) }
}

fn msgs(store: &Value) -> Vec<Value> {
    vget(store, "msgs").as_array().cloned().unwrap_or_default()
}

fn clean(s: &str) -> String {
    crate::engine::r2::names::clean_session_name(s)
}

/// One step of a message wait: reads what the user types at the console until the next check (enforce::_poll_typed); true when they broke the wait with BREAK (or BREAK <id>), or confirmed a break after Ctrl+C.
// Comment (decision): owner 2026-12-29 "I can't type into WAITING NOW.": these loops only slept and never read a key, though the banner says to type BREAK; _poll_typed reads the real console (_kbhit/_getwch), so a piped stdin does not stop it
fn nap_or_break(deadline: f64, w: &Value) -> bool {
    let mids = strs(vget(w, "mids"));
    match crate::engine::r3::enforce::_poll_typed((deadline - now()).max(0.05).min(0.25)) {
        Ok(Some(typed)) if crate::engine::r3::enforce::is_break_word(&typed, &mids) => {
            _notify_break(w);
            true
        }
        Ok(_) => false,
        Err(()) => _prompt_break_wait(w),
    }
}

fn note_paren(note: &str) -> String {
    if note.is_empty() { String::new() } else { format!(" ({note})") }
}

/// Who reads a message to a session with this registry record now: None when a chat works as it and ran a script within ACTIVE_S, or can be woken (`wakes`), else why nobody does.
pub fn nobody_reads(to: &str, rec: Option<&Value>, t: f64, wakes: bool) -> Option<String> {
    let Some(rec) = rec.filter(|r| r.is_object()) else { return Some(format!("no chat works as {to} there: no session of that name exists in that folder")) };
    if truthy(vget(rec, "unclaimed")) {
        return Some(format!("no chat works as {to} yet: no chat has taken it up"));
    }
    // Comment (decision): leader PM-551: a chat with no script for 15 minutes still reads a message when its '@WAIT_MSG inbox' runs in the background or it is this chat's worker, which the message wakes; the wait holds for those
    if wakes {
        return None;
    }
    let idle = t - py_float(vget(rec, "last_active"));
    (idle >= crate::engine::r1::git::ACTIVE_S as f64).then(|| format!("{to}'s chat has run nothing for {} min", (idle / 60.0) as i64))
}

/// The sessions of a project, from the registry of each of its folders: 'Sessions in that project: a (active), b (idle, in <folder>), ...', the most recently active record of a name winning.
pub fn project_sessions(stores: &[(String, Value)], t: f64) -> String {
    let mut best: std::collections::BTreeMap<String, (f64, String, String)> = std::collections::BTreeMap::new();
    let first = stores.first().map(|s| s.0.clone()).unwrap_or_default();
    for (folder, reg) in stores {
        for (name, rec) in reg.as_object().into_iter().flatten() {
            let at = py_float(vget(rec, "last_active"));
            let state = if truthy(vget(rec, "unclaimed")) { "no chat yet" } else if nobody_reads(name, Some(rec), t, false).is_none() { "active" } else { "idle" };
            if best.get(name).map_or(true, |b| at > b.0) {
                best.insert(name.clone(), (at, state.to_string(), folder.clone()));
            }
        }
    }
    if best.is_empty() {
        return "That project has no sessions yet.".into();
    }
    let rows: Vec<String> = best.into_iter().map(|(n, (_, st, f))| if f == first { format!("{n} ({st})") } else { format!("{n} ({st}, in {f})") }).collect();
    format!("Sessions in that project: {}.", rows.join(", "))
}

/// Whether session `name`, its records in the folder `state`, is woken by a message now: its '@WAIT_MSG inbox' beats there (the same file inbox_listener_path names for this folder), or it is a worker of `me` that is not paused.
fn wakes_in(state: &str, name: &str, me: &str) -> bool {
    let safe: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || "_.-".contains(c) { c } else { '_' }).collect();
    let beat = load_json(Path::new(&join(&[state, "listeners", &(safe + ".json")])), json!({}));
    let w = vget(&load_json(Path::new(&swarm_path()), json!({})), name).clone();
    now() - py_float(vget(&beat, "at")) < 30.0 || (vtext(vget(&w, "leader")) == me && !matches!(vtext(vget(&w, "state")).as_str(), "" | "paused"))
}

/// Each folder of this project (this one first, then the main checkout and the other worktrees) with its session registry.
fn local_stores(reg: &Value) -> Vec<(String, Value)> {
    let mut out: Vec<(String, Value)> = vec![(cwd(), reg.clone())];
    for (folder, state) in sibling_checkouts() {
        if _norm_ws(&folder) != _norm_ws(&cwd()) {
            out.push((folder, load_json(Path::new(&join(&[&state, "sessions.json"])), json!({}))));
        }
    }
    out
}

/// The line under a message no chat reads now: why, that no wait holds the sender, and which sessions there are.
// Comment (decision): owner 2026-12-29 "Got any message sent to you?": a message to a session nobody works as, or one whose chat is idle, held its sender in a wait nothing could answer; it is queued for the chat that takes the session up, and the sender sees which sessions exist
fn no_wait_line(to: &str, why: &str, sessions: &str) -> String {
    format!("    nobody reads it now ({why}), so no wait holds this chat; it stays in {to}'s mailbox for the chat that takes {to} up. {sessions}")
}

/// @WAIT_MSG (and a message's automatic wait): waits until the rule of each awaited message is met, the user types BREAK, or its time runs out.
// Comment (workaround): Python caught KeyboardInterrupt in its wait loops to offer BREAK instead of leaving; std Rust has no Ctrl+C hook (no crate may be added), so Ctrl+C ends the run and the session's wait record stays, as Python's did
pub fn wait_for_messages(p: &Value) -> Result<(), String> {
    let me = vtext(vget(p, "session"));
    let mut explicit = strs(vget(p, "wait_msgs"));
    let auto_waits = vget(p, "auto_waits").as_array().cloned().unwrap_or_default();
    if explicit.is_empty() && auto_waits.is_empty() {
        return Ok(());
    }
    if me.is_empty() {
        println!("  [WAIT_MSG REFUSED] @WAIT_MSG needs an @SESSION line.");
        return Ok(());
    }
    // Comment (invariant): a waiting run mostly goes to the background, where the chat may never read its output, so nothing it prints counts as shown
    crate::engine::r3::glossary::LINES_UNREAD.store(true, std::sync::atomic::Ordering::SeqCst);
    static SECS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*\d+(?:\.\d+)?s?\s*$").unwrap());
    let inbox: Vec<String> = explicit.iter().filter(|x| x.split('|').next().unwrap_or("").trim().to_lowercase() == "inbox").cloned().collect();
    for x in inbox {
        if let Some(pos) = explicit.iter().position(|e| *e == x) {
            explicit.remove(pos);
        }
        // Comment (decision): owner 2026-12-15: a background inbox wait that ended every ten minutes woke the chat for nothing each time ("such waste of turns"); with no number it now lasts until a message comes or the session ends
        let secs = x.split('|').skip(1).find(|p| SECS.is_match(p)).and_then(|p| p.trim().trim_end_matches('s').parse::<f64>().ok()).unwrap_or(INBOX_WAIT_S);
        let desk = x.split('|').skip(1).any(|p| p.trim().eq_ignore_ascii_case("desk"));
        crate::engine::r2::advisors::wait_inbox_for(&me, secs, desk);
    }
    let drops: Vec<String> = explicit.iter().filter(|x| x.trim().to_lowercase().starts_with("drop ")).cloned().collect();
    for x in drops {
        explicit.retain(|e| *e != x);
        let id = x.trim()[5..].split('|').next().unwrap_or("").trim().to_uppercase();
        let open = strs(vget(vget(vget(&load_json(Path::new(&sessions_path()), json!({})), &me), "waiting_msg"), "mids"));
        if open.iter().any(|m| m.to_uppercase() == id) {
            _set_session_wait(&me, None, Some(&open.into_iter().filter(|m| m.to_uppercase() == id).collect::<Vec<_>>()))?;
            println!("  [WAIT_MSG] stopped waiting on {id}; the message stays sent, and an answer to it still reaches this chat");
        } else {
            println!("  [WAIT_MSG] this session does not wait on {id}");
        }
    }
    if explicit.is_empty() && auto_waits.is_empty() {
        return Ok(());
    }
    // Comment (decision): resolve 'last'/empty IDs to messages sent in the same script (local M-### or peer PM-###) so a single turn can send a question and wait for the reply or ack
    let here_norm = _norm_ws(&cwd());
    let pid = vtext(vget(p, "id"));
    let from_script = |m: &Value| pid.is_empty() || vtext(vget(m, "key")).starts_with(&format!("{pid}|"));
    let mut sent_all: Vec<Value> = msgs(&store_at(&messages_path())).into_iter().filter(|m| m["from"] == me.as_str() && from_script(m)).collect();
    if isfile(&peer_messages_path()) {
        sent_all.extend(msgs(&store_at(&peer_messages_path())).into_iter().filter(|m| _norm_ws(&vtext(vget(m, "from_ws"))) == here_norm && vtext(vget(m, "from_session")).to_lowercase() == me.to_lowercase() && from_script(m)));
    }
    sent_all.sort_by(|a, b| py_float(vget(a, "time")).partial_cmp(&py_float(vget(b, "time"))).unwrap_or(std::cmp::Ordering::Equal));
    let default_mids: Vec<String> = sent_all.iter().map(|m| vtext(&m["id"])).collect();
    // Comment (invariant): an explicit @WAIT_MSG on a message (also through 'last') replaces that message's automatic wait, so one message never gets two waits
    let explicit_ids: Vec<String> = explicit
        .iter()
        .map(|x| {
            let first = x.split('|').next().unwrap_or("").trim().to_string();
            if !first.is_empty() && first.to_lowercase() != "last" { first.to_uppercase() } else { default_mids.last().map(|m| m.to_uppercase()).unwrap_or_default() }
        })
        .collect();
    let mut autos: Vec<Value> = auto_waits.into_iter().filter(|a| !explicit_ids.contains(&vtext(&a[0]).to_uppercase())).collect();
    if agent_audience() && !autos.is_empty() && env("LLM_HARNESS_WAIT_POLL").unwrap_or_default().trim().is_empty() {
        autos = expect_replies(&me, &autos)?;
    }
    // Comment (decision): a wait without a number lasts default_wait_secs(): until answered in the chat flow, 600s in auto-shell; LLM_HARNESS_AUTO_WAIT_SECS still sets a shorter limit (the tests use it)
    let auto_secs = env("LLM_HARNESS_AUTO_WAIT_SECS").unwrap_or_default();
    let mut args = explicit.clone();
    args.extend(autos.iter().map(|a| format!("{} | rule:{} | {}", vtext(&a[0]), vtext(&a[1]), if truthy(&a[2]) { py_str(&a[2]) } else { auto_secs.clone() })));
    static NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+(?:\.\d+)?s?$").unwrap());
    for arg in &args {
        let parts: Vec<String> = arg.split('|').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
        let raw_id = parts.first().cloned().unwrap_or_default();
        let mid = if !raw_id.is_empty() && raw_id.to_lowercase() != "last" { raw_id.to_uppercase() } else { default_mids.last().cloned().unwrap_or_default() };
        let (mut target_st, mut timeout_s, mut rule, mut correlate) = ("ack".to_string(), default_wait_secs(), "ack".to_string(), false);
        for pp in parts.iter().skip(1) {
            let pl = pp.to_lowercase();
            if let Some(r) = pl.strip_prefix("rule:") {
                rule = r.to_string();
                correlate = true;
            } else if ["delivered", "ack", "accepted", "rejected", "done", "complete", "completed"].contains(&pl.as_str()) {
                target_st = if pl == "delivered" { "delivered".into() } else { MSG_STATE_MAP.get(pl.as_str()).map(|s| s.to_string()).unwrap_or(pl.clone()) };
            } else if NUM.is_match(&pl) {
                timeout_s = pl.trim_end_matches('s').parse::<f64>().unwrap_or(0.0).max(0.1);
            }
        }
        if mid.starts_with("PM-") {
            let pstore = if isfile(&peer_messages_path()) { load_json(Path::new(&peer_messages_path()), json!({"seq": 0, "msgs": []})) } else { json!({"seq": 0, "msgs": []}) };
            let Some(mut prec) = msgs(&pstore).into_iter().find(|m| vtext(vget(m, "id")).to_uppercase() == mid && _norm_ws(&vtext(vget(m, "from_ws"))) == here_norm && vtext(vget(m, "from_session")).to_lowercase() == me.to_lowercase()) else {
                println!("  [WAIT_MSG] unknown peer message '{mid}'");
                continue;
            };
            let peers_doc = {
                let d = load_json(Path::new(&peers_path()), json!({"peers": {}}));
                if truthy(&d) { d } else { json!({"peers": {}}) }
            };
            let to_alias = vtext(vget(&prec, "to_alias"));
            let peer_alias = _peer_alias_for_ws(&peers_doc, &_norm_ws(&vtext(vget(&prec, "to_ws"))), if to_alias.is_empty() { "peer" } else { &to_alias });
            let to_label = format!("{peer_alias}:{}", get_or(&prec, "to_session", "?"));
            let wait_started = now();
            let wait_info = json!({
                "mids": [prec["id"]],
                "targets": [prec.get("to_session").cloned().unwrap_or(json!(""))],
                "target_state": target_st,
                "session": me,
                "started_at": wait_started,
                "peer": true,
                "rule": rule,
                "to_ws": prec.get("to_ws").cloned().unwrap_or(json!("")),
                "to_alias": peer_alias,
            });
            _set_session_wait(&me, Some(&wait_info), None)?;
            if timeout_s > 0.0 {
                wait_banner(&me, &wait_info);
            }
            let want_rank = *MSG_RANK.get(target_st.as_str()).unwrap_or(&2);
            let deadline = wait_started + timeout_s;
            let (mut reached, mut broken) = (false, false);
            let mut replies: Vec<Value>;
            let pid_up = vtext(&prec["id"]).to_uppercase();
            loop {
                let ps = store_at(&peer_messages_path());
                if let Some(m) = msgs(&ps).into_iter().find(|m| vtext(vget(m, "id")).to_uppercase() == pid_up) {
                    prec = m;
                }
                let r = vget(&prec, "receipt").clone();
                let since = if truthy(vget(&prec, "time")) { py_float(&prec["time"]) } else { wait_started };
                replies = _new_peer_replies_since(&me, &vtext(vget(&prec, "to_ws")), &[vtext(vget(&prec, "to_session"))], since);
                if !replies.is_empty() || (rule != "reply" && rule != "both" && *MSG_RANK.get(get_or(&r, "state", "queued").as_str()).unwrap_or(&0) >= want_rank) {
                    reached = true;
                    break;
                }
                if now() >= deadline {
                    break;
                }
                if nap_or_break(deadline, &wait_info) {
                    broken = true;
                    break;
                }
            }
            let r = vget(&prec, "receipt").clone();
            println!("\n=== WAIT_MSG: {} (target: {target_st}) ===", vtext(&prec["id"]));
            println!("  {to_label}: {}{}", get_or(&r, "state", "queued"), if truthy(vget(&r, "note")) { format!(" ({})", py_str(&r["note"])) } else { String::new() });
            if !replies.is_empty() {
                mark_peer_message_delivered(&replies.iter().map(|m| vtext(&m["id"])).collect::<Vec<_>>());
                for rep_m in &replies {
                    println!("  [REPLY] [{}] from {peer_alias}:{}: {}", vtext(&rep_m["id"]), get_or(rep_m, "from_session", "?"), get_or(rep_m, "text", ""));
                }
            }
            let by = if replies.is_empty() { String::new() } else { format!(" by {}", replies.iter().map(|m| vtext(&m["id"])).collect::<Vec<_>>().join(", ")) };
            if reached {
                _set_session_wait(&me, None, None)?;
                println!("  [WAIT_MSG] reached");
                wait_done(&wait_info, &format!("answered{by}"));
            } else if broken {
                _set_session_wait(&me, None, None)?;
                println!("  [WAIT_BROKEN] user broke wait on [{}] ({})", vtext(&prec["id"]), _format_wait_requirements(&wait_info));
            } else {
                println!("  [WAIT_MSG] timed out after {}s (session {me} remains in waiting_msg until satisfied or broken with 'BREAK {}')", fmt_g(timeout_s), vtext(&prec["id"]));
            }
            continue;
        }
        let store = load_json(Path::new(&messages_path()), json!({"seq": 0, "msgs": []}));
        let Some(rec) = msgs(&store).into_iter().find(|m| vtext(vget(m, "id")).to_uppercase() == mid) else {
            println!("  [WAIT_MSG] unknown message '{mid}'");
            continue;
        };
        let mut targets: Vec<String> = vget(&rec, "receipts").as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
        targets.sort();
        let wait_started = now();
        let id = vtext(&rec["id"]);
        let wait_info = json!({
            "mids": [id],
            "targets": targets,
            "target_state": target_st,
            "session": me,
            // Comment (invariant): a correlated wait counts replies from the message's own time, so a reply that arrives before the wait loop starts is not missed
            // Comment (decision): every wait counts replies from the message's own time, not from when the wait began; a plain @WAIT_MSG used to ignore a reply that had already arrived (for example one the lock consumed) and then waited out its whole limit
            "started_at": if truthy(vget(&rec, "time")) { py_float(&rec["time"]) } else { wait_started },
            "rules": {id.clone(): rule},
            "correlated": if correlate { json!([id]) } else { json!([]) },
        });
        _set_session_wait(&me, Some(&wait_info), None)?;
        if timeout_s > 0.0 {
            wait_banner(&me, &wait_info);
        }
        let deadline = wait_started + timeout_s;
        let mut broken = false;
        // Comment (decision): owner 2026-12-15: @UNSEND cleared the session's wait but a run already waiting kept waiting and held the desk tab; once a second the loop looks whether the session still waits on this message
        let (mut withdrawn, mut checked) = (false, now());
        // Comment (constraint): Ctrl+C must not clear the session wait state; only an explicit BREAK <M-###> confirmation breaks it and reports [WAIT_BROKEN] to the AI
        loop {
            if _wait_status(&wait_info, &me).0 || now() >= deadline {
                break;
            }
            if now() - checked >= 1.0 {
                checked = now();
                let still = strs(vget(vget(vget(&load_json(Path::new(&sessions_path()), json!({})), &me), "waiting_msg"), "mids"));
                if !still.contains(&id) {
                    withdrawn = true;
                    break;
                }
            }
            if nap_or_break(deadline, &wait_info) {
                broken = true;
                break;
            }
        }
        let (reached, rows, replies) = _wait_status(&wait_info, &me);
        println!("\n=== WAIT_MSG: {id} (target: {}) ===", if correlate { format!("rule {rule}") } else { target_st.clone() });
        for (_row_mid, to, st, note) in &rows {
            println!("  {to}: {st}{}", note_paren(note));
        }
        if !replies.is_empty() {
            mark_messages_delivered(&me, &replies.iter().map(|m| vtext(&m["id"])).collect::<Vec<_>>());
            for rep_m in &replies {
                println!("  [REPLY] [{}] from {}: {}", vtext(&rep_m["id"]), get_or(rep_m, "from", "?"), get_or(rep_m, "text", ""));
            }
        }
        let by = if replies.is_empty() { String::new() } else { format!(" by {}", replies.iter().map(|m| vtext(&m["id"])).collect::<Vec<_>>().join(", ")) };
        if broken {
            _set_session_wait(&me, None, Some(&[id.clone()]))?;
            println!("  [WAIT_BROKEN] user broke wait on [{id}] ({})", _format_wait_requirements(&wait_info));
        } else if reached {
            _set_session_wait(&me, None, Some(&[id.clone()]))?;
            println!("  [WAIT_MSG] reached");
            wait_done(&wait_info, &format!("answered{by}"));
        } else if withdrawn {
            println!("  [WAIT_MSG] the wait on {id} ended: its message was taken back, or its wait was ended elsewhere");
        } else {
            println!("  [WAIT_MSG] timed out after {}s (session {me} remains in waiting_msg until satisfied or broken with 'BREAK {id}')", fmt_g(timeout_s));
        }
    }
    Ok(())
}

pub fn print_ping(p: &Value) {
    if !truthy(vget(p, "ping")) {
        return;
    }
    let me = vtext(vget(p, "session"));
    println!("\n=== PING: {} ===", if me.is_empty() { "no session" } else { &me });
    if me.is_empty() {
        println!("  @PING needs an @SESSION line.");
        return;
    }
    let store = load_json(Path::new(&messages_path()), json!({"seq": 0, "msgs": []}));
    let all = msgs(&store);
    let incoming: Vec<&Value> = all.iter().filter(|m| vget(m, "receipts").get(&me).map(|r| r["state"] == "queued" || r["state"] == "delivered").unwrap_or(false)).collect();
    if !incoming.is_empty() {
        mark_messages_delivered(&me, &incoming.iter().map(|m| vtext(&m["id"])).collect::<Vec<_>>());
        println!("  Incoming:");
        for m in &incoming {
            println!("    [{}] from {}: {}", vtext(&m["id"]), py_str(&m["from"]), py_str(&m["text"]));
        }
    }
    let mine: Vec<&Value> = all.iter().filter(|m| m["from"] == me.as_str()).collect();
    let sent = &mine[mine.len().saturating_sub(10)..];
    if !sent.is_empty() {
        println!("  Sent receipts:");
        for m in sent {
            let rs = vget(m, "receipts");
            let mut keys: Vec<&String> = rs.as_object().map(|o| o.keys().collect()).unwrap_or_default();
            keys.sort();
            let summary = keys.iter().map(|t| { let r = &rs[t.as_str()]; format!("{t}={}{}", get_or(r, "state", "queued"), if truthy(vget(r, "note")) { format!("({})", py_str(&r["note"])) } else { String::new() }) }).collect::<Vec<_>>().join(", ");
            println!("    [{}] {} -> {summary}", vtext(&m["id"]), cprefix(&vtext(&m["text"]), 60));
        }
    }
    if incoming.is_empty() && sent.is_empty() {
        println!("  no messages or receipts");
    }
    let roster = load_json(Path::new(&swarm_path()), json!({}));
    let mut workers: Vec<(&String, &Value)> = roster.as_object().map(|o| o.iter().filter(|(_, w)| w["leader"] == me.as_str() && (w["state"] == "running" || w["state"] == "paused")).collect()).unwrap_or_default();
    if !workers.is_empty() {
        workers.sort_by(|a, b| a.0.cmp(b.0));
        println!("  Your workers:");
        for (n, w) in workers {
            println!("    {n}: {}", swarm_pace_line(w, None));
        }
    }
}

/// True when auto-shell permits sending a `@MESSAGE` to the target session.
pub fn autoshell_message_allowed(
    messages_only: bool,
    has_swarm_ws: bool,
    is_reply: bool,
    tree_linked: bool,
    is_wait_none: bool,
    is_claimed_sibling: bool,
) -> bool {
    !messages_only || has_swarm_ws || is_reply || tree_linked || (is_wait_none && is_claimed_sibling)
}

/// @MESSAGE, @SCOPE_REQUEST and @BRAKE: notes this session writes for another one, delivered once on that session's next run.
pub fn send_messages(p: &mut Value) -> Result<(), String> {
    let items = vget(p, "msgs").as_array().cloned().unwrap_or_default();
    if items.is_empty() {
        return Ok(());
    }
    let me = vtext(vget(p, "session"));
    if me.is_empty() {
        println!("  [NOT SENT] @MESSAGE, @SCOPE_REQUEST and @BRAKE need an @SESSION line.");
        return Ok(());
    }
    let script_id = p.get("id").filter(|v| truthy(v)).map(vtext);
    let sid = script_id.as_deref();
    let messages_only = truthy(vget(p, "swarm_messages_only"));
    static WAIT_RX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^wait\s+(ack|reply|both|none)(?:\s+(\d+(?:\.\d+)?)s?)?$").unwrap());
    let _lock = state_lock("send_messages")?;
    let mut reg = load_json(Path::new(&sessions_path()), json!({}));
    for item in &items {
        let (kind, arg) = (vtext(&item[0]), vtext(&item[1]));
        if kind == "delegate" || kind == "return" {
            if kind == "delegate" { hand_over_work(&mut reg, &me, &arg) } else { take_back_work(&mut reg, &me, &arg) }
            continue;
        }
        if kind == "new session" || kind == "split" {
            create_session(&mut reg, &me, &kind, &arg);
            continue;
        }
        let mut parts: Vec<String> = arg.split('|').map(|x| x.trim().to_string()).collect();
        let behind_ok = (kind == "message" || kind == "brake") && take_behind_ok(&mut parts);
        let raw_to = parts.first().cloned().unwrap_or_default();
        let mut text = parts[1..].join(" | ").trim().to_string();
        let mut wait_rule: Option<(String, Option<String>)> = None;
        if kind == "message" && parts.len() > 2 {
            if let Some(c) = WAIT_RX.captures(&parts.last().unwrap().trim().to_lowercase()) {
                wait_rule = Some((c[1].to_string(), c.get(2).map(|m| m.as_str().to_string())));
                text = parts[1..parts.len() - 1].join(" | ").trim().to_string();
            }
        }
        // Comment (decision): leader PM-431: a message's text arrives as written, bars and lines kept; the split above stays for the other directives, whose bars are fields
        let (raw_to, mut text, behind_ok, wait_rule) = if kind == "message" {
            let m = super::msgtext::message_parts(&arg);
            (m.to, m.text, m.behind_ok, m.wait)
        } else {
            (raw_to, text, behind_ok, wait_rule)
        };
        let wr = wait_rule.as_ref().map(|(r, s)| (r.as_str(), s.as_deref()));
        let mut to_clean = clean(&raw_to);
        // Comment (decision): a renamed session keeps its old name as an alias (docs/specs/team-and-roles.md 1c), so a message to the old name goes to the session that holds it
        if reg.get(&to_clean).is_none() {
            if let Some(h) = crate::engine::r2::names::name_holder(&reg, &to_clean) { to_clean = h; }
        }
        let swarm_ws = if kind == "message" && !text.is_empty() { swarm_route(&me, &to_clean) } else { None };
        // Comment (decision): the leader's brief (2026-12-22): a reply to a message that reached this chat through a redirect goes back to the sender's folder, whose mailbox the sender reads
        let back_ws = if kind == "message" && !text.is_empty() && swarm_ws.is_none() && raw_to != "*" && !raw_to.contains(':') { redirect_back_ws(&me, &to_clean, &text, reg.get(&to_clean).is_some()) } else { None };
        if kind == "brake" {
            let wrec = vget(&load_json(Path::new(&swarm_path()), json!({})), &to_clean).clone();
            // Comment (decision): a brake on a worker would sit in the leader's registry, which the worker never reads (decision 9), and the worker could lift it itself with @BRAKE_ACK, so a leader's brake on its own worker stops its run instead (decision 8: paused = not resumed, messages wait)
            if wrec["leader"] == me.as_str() && (wrec["state"] == "running" || wrec["state"] == "paused") {
                swarm_pause(&me, &to_clean, &text, behind_ok);
                continue;
            }
            if messages_only {
                println!("  [NOT SENT] brake on '{raw_to}': in auto-shell @BRAKE only pauses this leader's own swarm workers (@BRAKE <worker> | <reason>) and resumes them (@BRAKE <worker> | resume)");
                continue;
            }
        }
        // Comment (decision): the owner never wanted auto-shell chats kept from answering or coordinating proactively:
        // replies ('re M-###', 2026-12-21) go to any session, and non-blocking check-ins ('| wait none') go to any
        // claimed sibling session so auto-shell chats can coordinate before editing without stalling or asking the user to relay.
        static REPLY_RX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^re\s+P?M-\d+\b").unwrap());
        let is_wait_none = wr.map(|(r, _)| r == "none").unwrap_or(false);
        let is_claimed_sibling = back_ws.is_some() || reg.get(&to_clean).map(|r| !truthy(vget(r, "unclaimed"))).unwrap_or(false);
        let tree_linked = !tree_link(&reg, &me, &to_clean).is_empty();
        if kind == "message" && !autoshell_message_allowed(messages_only, swarm_ws.is_some(), REPLY_RX.is_match(&text), tree_linked, is_wait_none, is_claimed_sibling) {
            println!("  [NOT SENT] message to '{raw_to}': in auto-shell @MESSAGE goes along the session tree, between a swarm leader and its own workers, between two running workers of one leader, as an 're M-###' reply, or as a non-blocking '| wait none' check-in to a claimed sibling session; blocking messages to other chats go from the user, at their terminal");
            continue;
        }
        if let Some(ws) = &swarm_ws {
            let to = to_clean.clone();
            let is_mine = || vget(vget(&load_json(Path::new(&swarm_path()), json!({})), &to), "leader") == me.as_str();
            // Comment (decision): antigravity trial 2026-12-13: a message to a worker that died before claiming its session was queued and its wait latched the leader until BREAK, though nothing could ever read it; it is refused before it is queued, with the worker's log
            if let Some(dead) = if is_mine() { swarm_unclaimed_dead(&to) } else { None } {
                println!("  [NOT SENT] message to {to} (nothing waits for it): {dead}");
                continue;
            }
            let (mid, dup) = record_peer_message(&cwd(), &me, ws, "swarm", &to, &text, sid)?;
            if !dup {
                _queue_auto_wait(p, &mid, &text, wr);
            }
            log_event(json!({"session": me, "kind": kind, "to": to, "text": text, "msg_id": mid}));
            println!("  [SENT{}] message [{mid}] to {to} (swarm, in {ws}): {text}", if dup { " (duplicate)" } else { "" });
            if !dup && is_mine() {
                swarm_wake(&me, &to, None, behind_ok);
            }
            continue;
        }
        if let Some(ws) = &back_ws {
            if !isdir(ws) {
                println!("  [NOT SENT] message to {to_clean}: it wrote to this chat from {ws}, which is gone");
                continue;
            }
            let (mid, dup) = record_peer_message(&cwd(), &me, ws, "redirect", &to_clean, &text, sid)?;
            if !dup {
                _queue_auto_wait(p, &mid, &text, wr);
                log_event(json!({"session": me, "kind": kind, "to": to_clean, "text": text, "msg_id": mid}));
            }
            println!("  [SENT{}] message [{mid}] to {to_clean} (back to its folder {ws}): {text}", if dup { " (duplicate)" } else { "" });
            continue;
        }
        if kind == "message" && raw_to == "*" {
            let mut targets: Vec<String> = reg.as_object().map(|o| o.iter().filter(|(n, r)| **n != me && !truthy(vget(r, "unclaimed"))).map(|(n, _)| n.clone()).collect()).unwrap_or_default();
            targets.sort();
            if targets.is_empty() || text.is_empty() {
                println!("  [NOT SENT] broadcast to '*': {}", if !targets.is_empty() { "no text" } else { "no other active sessions" });
                continue;
            }
            let (mid, dup) = record_message(&me, &targets, &text, sid, true);
            if !dup {
                _queue_auto_wait(p, &mid, &text, wr);
            }
            if dup {
                println!("  [SENT (duplicate)] broadcast [{mid}] to {}: {text}", targets.join(", "));
                continue;
            }
            for to in &targets {
                log_event(json!({"session": me, "kind": kind, "to": to, "text": text, "msg_id": mid}));
            }
            println!("  [SENT] broadcast [{mid}] to {}: {text}", targets.join(", "));
            continue;
        }
        if kind == "message" && raw_to.contains(':') {
            let (raw_peer, raw_sess) = raw_to.split_once(':').map(|(a, b)| (a.trim().to_string(), b.trim().to_string())).unwrap();
            let peer_alias = clean(&raw_peer);
            let target_sess = clean(&raw_sess);
            let resolved = resolve_peer_workspace_in(
                &peer_alias,
                &peers_path(),
                &crate::engine::r3::directives::folders_path(),
            );
            let Some((matched_alias, to_ws)) = resolved.filter(|_| !target_sess.is_empty() && !text.is_empty()) else {
                let why_peer = if resolve_peer_workspace_in(
                    &peer_alias,
                    &peers_path(),
                    &crate::engine::r3::directives::folders_path(),
                )
                .is_none()
                {
                    let known = list_known_peer_aliases(&peers_path(), &crate::engine::r3::directives::folders_path());
                    let known_str = if known.is_empty() { String::new() } else { format!("; known: {}", known.join(", ")) };
                    format!(
                        "unknown peer '{raw_peer}' (register with @PEER {} <workspace_path> or @ATTACH {} inspect <workspace_path>{known_str})",
                        if peer_alias.is_empty() { "<alias>" } else { &peer_alias },
                        if peer_alias.is_empty() { "<alias>" } else { &peer_alias }
                    )
                } else if target_sess.is_empty() {
                    "no target session after ':'".into()
                } else {
                    "no text".into()
                };
                println!("  [NOT SENT] peer message to '{raw_to}': {why_peer}");
                continue;
            };
            if to_ws.is_empty() || !isdir(&to_ws) {
                println!("  [NOT SENT] peer message to '{raw_to}': registered workspace missing on disk ({to_ws})");
                continue;
            }
            let to_ws = crate::engine::r3::address::home_of(&target_sess, &to_ws);
            if _norm_ws(&to_ws) == _norm_ws(&cwd()) && target_sess.to_lowercase() == me.to_lowercase() {
                println!("  [NOT SENT] peer message to '{raw_to}': cannot send to self");
                continue;
            }
            let peer_reg = load_json(Path::new(&join(&[&crate::storage::own_state_dir(Path::new(&to_ws)).to_string_lossy(), "sessions.json"])), json!({}));
            let peer_rec = peer_reg.as_object().and_then(|o| o.iter().find(|(n, _)| n.eq_ignore_ascii_case(&target_sess)).map(|(_, r)| r.clone()));
            let unread = nobody_reads(&target_sess, peer_rec.as_ref(), now(), wakes_in(&crate::storage::own_state_dir(Path::new(&to_ws)).to_string_lossy(), &target_sess, &me));
            let (mid, dup) = record_peer_message(&cwd(), &me, &to_ws, &matched_alias, &target_sess, &text, sid)?;
            if !dup && unread.is_none() {
                _queue_auto_wait(p, &mid, &text, wr);
            }
            if dup {
                println!("  [SENT (duplicate)] peer message [{mid}] to {matched_alias}:{target_sess}: {text}");
                continue;
            }
            println!("  [SENT] peer message [{mid}] to {matched_alias}:{target_sess}: {text}");
            match &unread {
                Some(why) => println!("{}", no_wait_line(&target_sess, why, &project_sessions(&[(to_ws.clone(), peer_reg.clone())], now()))),
                None => println!("{}", crate::engine::r3::address::reach(&target_sess, &to_ws, &me)),
            }
            continue;
        }
        let to = to_clean;
        let known = reg.get(&to).is_some();
        if !known || to == me || text.is_empty() {
            println!("  [NOT SENT] {kind} to '{}': {}", parts.first().cloned().unwrap_or_default(), if known && to != me { "no text" } else { "no other session by that name" });
            if !known {
                println!("    {}", project_sessions(&local_stores(&reg), now()));
            }
            continue;
        }
        if kind == "scope request" {
            let items: Vec<(String, String)> = parts.get(1).map(|s| s.as_str()).unwrap_or("").split(',').filter(|x| !x.trim().is_empty()).map(|x| (x.trim().replace('\\', "/").trim_start_matches('/').to_string(), to.clone())).collect();
            note_waiting(&mut reg, &me, &items, false);
            text = format!("asks for write access to {text}");
        }
        if kind == "brake" {
            reg[&to]["brake"] = json!({"from": me, "text": text});
        }
        let mail_to = vtext(vget(vget(&reg, &to), "mail_to"));
        if kind == "message" && !mail_to.is_empty() {
            // Comment (decision): the leader's brief (2026-12-22): every checkout has its own mailbox, so a session whose chat moved into a worktree gets its messages through the cross-folder bus; a folder that is gone keeps the message here and says so
            if isdir(&mail_to) {
                let (mid, dup) = record_peer_message(&cwd(), &me, &mail_to, "redirect", &to, &text, sid)?;
                if !dup {
                    _queue_auto_wait(p, &mid, &text, wr);
                    log_event(json!({"session": me, "kind": kind, "to": to, "text": text, "msg_id": mid}));
                }
                println!("  [SENT{}] message [{mid}] to {to} (redirected to its folder {mail_to}): {text}", if dup { " (duplicate)" } else { "" });
                continue;
            }
            println!("  [REDIRECT BROKEN] {to}'s messages go to {mail_to}, which is gone: this one stays in this folder's mailbox ({to} clears it with @MSG_REDIRECT off, or sets another folder)");
        }
        if kind == "message" {
            let unread = nobody_reads(&to, reg.get(&to), now(), wakes_in(&dirname(&sessions_path()), &to, &me));
            let (mid, dup) = record_message(&me, &[to.clone()], &text, sid, false);
            // Comment (invariant): a duplicate is a message already sent, so it must not queue a second wait; otherwise pasting a script again after BREAK trapped its sender in a new wait on the same message
            if !dup && unread.is_none() {
                _queue_auto_wait(p, &mid, &text, wr);
            }
            if dup {
                println!("  [SENT (duplicate)] message [{mid}] to {to}: {text}");
                continue;
            }
            log_event(json!({"session": me, "kind": kind, "to": to, "text": text, "msg_id": mid}));
            println!("  [SENT] {kind} [{mid}] to {to}: {text}");
            if let Some(why) = &unread {
                println!("{}", no_wait_line(&to, why, &project_sessions(&local_stores(&reg), now())));
            }
        } else {
            log_event(json!({"session": me, "kind": kind, "to": to, "text": text}));
            println!("  [SENT] {kind} to {to}: {text}");
        }
    }
    let _ = save_json(Path::new(&sessions_path()), &reg);
    Ok(())
}

/// After a replay's saved output: where the session's open message waits stand now. Prints only.
pub fn replay_wait_note(me: &str) {
    if me.is_empty() {
        return;
    }
    let w = vget(vget(&load_json(Path::new(&sessions_path()), json!({})), me), "waiting_msg").clone();
    if !truthy(&w) {
        return;
    }
    let (met, rows, replies) = _wait_status(&w, me);
    println!("\n  === WAIT STATE (replay; nothing was re-sent) ===");
    for (row_mid, to, st, note) in &rows {
        println!("    {row_mid} {to}: {st}{}", note_paren(note));
    }
    for rep_m in &replies {
        println!("    reply [{}] from {}: {}", vtext(&rep_m["id"]), get_or(rep_m, "from", "?"), get_or(rep_m, "text", ""));
    }
    if met {
        println!("  the rule is met: the next script clears the wait ({})", _format_wait_requirements(&w));
    } else {
        println!("  still waiting: the lock holds on the next script until it is met or the user types BREAK ({})", _format_wait_requirements(&w));
        println!("  -> {}", reply_rerun_hint(me));
    }
}

/// The hint for a script whose message still waits on its answer; '' when nothing waits.
pub fn reply_rerun_hint(me: &str) -> String {
    // Comment (decision): the owner (2026-12-08): a script that sent a message ends before the other chat answers, so both the replay and the paste guide say how to bring the reply in without a new script
    if me.is_empty() {
        return String::new();
    }
    let w = vget(vget(&load_json(Path::new(&sessions_path()), json!({})), me), "waiting_msg").clone();
    if !truthy(&w) || _wait_status(&w, me).0 {
        return String::new();
    }
    "once the messaged chat answers, paste this same script into the terminal again: its replay adds the reply, so this chat gets it with no new script".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_forms() {
        let mut p = json!({"msgs": [["message", "x | hi"]]});
        push_capture();
        let r = send_messages(&mut p);
        print_ping(&json!({"ping": true}));
        let out = pop_capture();
        assert!(r.is_ok());
        assert!(out.contains("[NOT SENT] @MESSAGE, @SCOPE_REQUEST and @BRAKE need an @SESSION line."));
        assert!(out.contains("=== PING: no session ===") && out.contains("@PING needs an @SESSION line."));
        assert_eq!(clean(" a b!"), "a-b");
        assert!(WAIT_FORM.is_match("wait reply 30s") && !WAIT_FORM.is_match("wait maybe"));
    }

    #[test]
    fn autoshell_allows_wait_none_checkins_to_claimed_siblings_only() {
        assert!(autoshell_message_allowed(false, false, false, false, false, false));
        assert!(autoshell_message_allowed(true, true, false, false, false, false));
        assert!(autoshell_message_allowed(true, false, true, false, false, false));
        assert!(autoshell_message_allowed(true, false, false, true, false, false));
        assert!(autoshell_message_allowed(true, false, false, false, true, true));
        assert!(!autoshell_message_allowed(true, false, false, false, false, true));
        assert!(!autoshell_message_allowed(true, false, false, false, true, false));
    }

    static WAIT_FORM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^wait\s+(ack|reply|both|none)(?:\s+(\d+(?:\.\d+)?)s?)?$").unwrap());
}

/// Resolve a peer alias for `@MESSAGE <alias>:<session>` by checking `@PEER` (`peers.json`) first
/// and falling back to `@ATTACH` (`folders.json`, both `inspect` and `normal` modes).
pub(crate) fn resolve_peer_workspace_in(
    alias: &str,
    peers_file: &str,
    folders_file: &str,
) -> Option<(String, String)> {
    if alias.is_empty() {
        return None;
    }
    let want = alias.to_lowercase();
    let pdoc = load_json(Path::new(peers_file), json!({"peers": {}}));
    if let Some(o) = vget(&pdoc, "peers").as_object() {
        if let Some((k, info)) = o.iter().find(|(k, _)| k.to_lowercase() == want) {
            let p = if info.is_object() { vtext(vget(info, "path")) } else if truthy(info) { py_str(info) } else { String::new() };
            return Some((k.clone(), p));
        }
    }
    let fdoc = load_json(Path::new(folders_file), json!({"folders": {}}));
    if let Some(o) = vget(&fdoc, "folders").as_object() {
        if let Some((k, info)) = o.iter().find(|(k, _)| k.to_lowercase() == want) {
            let p = vtext(vget(info, "path"));
            return Some((k.clone(), p));
        }
    }
    None
}

/// Sorted list of known cross-repo aliases from both `@PEER` (`peers.json`) and `@ATTACH` (`folders.json`).
pub(crate) fn list_known_peer_aliases(peers_file: &str, folders_file: &str) -> Vec<String> {
    let mut names: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let pdoc = load_json(Path::new(peers_file), json!({"peers": {}}));
    if let Some(o) = vget(&pdoc, "peers").as_object() {
        for k in o.keys() {
            names.insert(k.clone());
        }
    }
    let fdoc = load_json(Path::new(folders_file), json!({"folders": {}}));
    if let Some(o) = vget(&fdoc, "folders").as_object() {
        for k in o.keys() {
            names.insert(k.clone());
        }
    }
    names.into_iter().collect()
}

#[cfg(test)]
mod peer_attach_tests {
    use super::*;

    #[test]
    fn resolve_peer_workspace_falls_back_to_attached_folders() {
        let base = std::env::temp_dir().join(format!("peer-attach-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let pf = base.join("peers.json");
        let ff = base.join("folders.json");
        std::fs::write(&pf, json!({"peers": {"hala": {"path": "/ws/hala"}}}).to_string()).unwrap();
        std::fs::write(&ff, json!({"folders": {"llm_harness": {"path": "/ws/llm", "mode": "inspect"}}}).to_string()).unwrap();

        assert_eq!(
            resolve_peer_workspace_in("hala", &pf.to_string_lossy(), &ff.to_string_lossy()),
            Some(("hala".into(), "/ws/hala".into()))
        );
        assert_eq!(
            resolve_peer_workspace_in("llm_harness", &pf.to_string_lossy(), &ff.to_string_lossy()),
            Some(("llm_harness".into(), "/ws/llm".into()))
        );
        assert_eq!(
            list_known_peer_aliases(&pf.to_string_lossy(), &ff.to_string_lossy()),
            vec!["hala".to_string(), "llm_harness".to_string()]
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod reader_tests {
    use super::*;

    #[test]
    fn nobody_reads_a_missing_unclaimed_or_idle_session() {
        let t = 100_000.0;
        assert!(nobody_reads("a", None, t, false).unwrap().starts_with("no chat works as a there"));
        assert!(nobody_reads("a", None, t, true).is_some(), "a listener of a name no folder knows is no reader");
        assert!(nobody_reads("a", Some(&json!({"unclaimed": true, "last_active": t})), t, false).unwrap().starts_with("no chat works as a yet"));
        assert_eq!(nobody_reads("a", Some(&json!({"last_active": t - 60.0})), t, false), None, "ran a script a minute ago");
        assert_eq!(nobody_reads("a", Some(&json!({"last_active": t - 20.0 * 60.0})), t, false).unwrap(), "a's chat has run nothing for 20 min");
        assert_eq!(nobody_reads("a", Some(&json!({"last_active": t - 20.0 * 60.0})), t, true), None, "quiet, but its inbox wait runs or it is a worker this chat wakes");
    }

    #[test]
    fn the_sessions_of_every_folder_are_listed_once() {
        let t = 100_000.0;
        let here = json!({"lead": {"last_active": t}, "w1": {"last_active": t - 3600.0}});
        let other = json!({"w1": {"last_active": t - 5.0}, "fresh": {"unclaimed": true}});
        let line = project_sessions(&[("/p".into(), here), ("/p.wt".into(), other)], t);
        assert_eq!(line, "Sessions in that project: fresh (no chat yet, in /p.wt), lead (active), w1 (active, in /p.wt).");
        assert_eq!(project_sessions(&[("/p".into(), json!({}))], t), "That project has no sessions yet.");
    }
}
