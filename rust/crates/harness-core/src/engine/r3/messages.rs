// /llm_harness.swarm-readme-intro-integrate/rust/crates/harness-core/src/engine/r3/messages.rs
// harness.py 14555-14857: local M-### messages: delivery receipts, @UNSEND and --unsend, recording a message, @MSG_ACK, the session's wait record, why a wait may be stuck, and telling the awaited sessions of a BREAK.

use super::stubs::*;
use super::peers::*;
use super::peermsg::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashSet};
use std::path::Path;
use std::sync::LazyLock;

fn store_at(path: &str) -> Value {
    let s = load_json(Path::new(path), json!({"seq": 0, "msgs": []}));
    if truthy(&s) { s } else { json!({"seq": 0, "msgs": []}) }
}

fn msgs(store: &Value) -> Vec<Value> {
    vget(store, "msgs").as_array().cloned().unwrap_or_default()
}

fn cwd() -> String {
    std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

/// m.get(k, default): the default only when the key is missing.
fn get_or(m: &Value, k: &str, default: &str) -> String {
    match m.get(k) {
        Some(v) => py_str(v),
        None => default.to_string(),
    }
}

// Comment (workaround): Python's state_lock raised out of this; callers in r2 expect no result, so a lock that cannot be had leaves the receipts as they are
pub fn mark_messages_delivered(me: &str, ids: &[String]) {
    if me.is_empty() || ids.is_empty() {
        return;
    }
    let Ok(_lock) = state_lock("mark_messages_delivered") else { return };
    let mut store = load_json(Path::new(&messages_path()), json!({"seq": 0, "msgs": []}));
    let mut changed = false;
    let now_t = now();
    if let Some(arr) = store.get_mut("msgs").and_then(|m| m.as_array_mut()) {
        for m in arr.iter_mut() {
            if ids.iter().any(|i| m["id"] == i.as_str()) {
                if let Some(r) = m.get_mut("receipts").and_then(|r| r.get_mut(me)).filter(|r| truthy(r)) {
                    if r["state"] == "queued" {
                        r["state"] = json!("delivered");
                        r["time"] = json!(now_t);
                        changed = true;
                    }
                }
            }
        }
    }
    if changed {
        let _ = save_json(Path::new(&messages_path()), &store);
    }
}

/// The ids, 'last' and 'all' words of @UNSEND arguments.
pub fn unsend_words(args: &[String]) -> Vec<String> {
    static RX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[,\s]+").unwrap());
    args.iter().flat_map(|a| RX.split(a).map(|w| w.trim().to_string()).collect::<Vec<_>>()).filter(|w| !w.is_empty()).collect()
}

fn pick(words: &[String], mine: &[Value], unread: &dyn Fn(&Value) -> bool, force: bool) -> HashSet<String> {
    let mut out = HashSet::new();
    for w in words {
        let wl = w.to_lowercase();
        if wl == "all" {
            out.extend(mine.iter().filter(|m| force || unread(m)).map(|m| vtext(&m["id"]).to_uppercase()));
        } else if wl == "last" {
            if let Some(m) = mine.last() {
                out.insert(vtext(&m["id"]).to_uppercase());
            }
        } else {
            out.insert(w.to_uppercase());
        }
    }
    out
}

fn sorted_keys(v: &Value) -> Vec<String> {
    let mut k: Vec<String> = v.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
    k.sort();
    k
}

/// Take back this session's messages named by args (ids, 'last', 'all'). -> the read messages left, as (id, states).
pub fn unsend_core(me: &str, args: &[String], force: bool) -> Result<Vec<(String, String)>, String> {
    let here = _norm_ws(&cwd());
    let words = unsend_words(args);
    let (mut taken, mut kept, mut notify): (Vec<(String, String, String, bool)>, Vec<(String, String)>, Vec<(&str, Value, Vec<String>)>) = (vec![], vec![], vec![]);
    let by_time = |a: &Value, b: &Value| py_float(vget(a, "time")).partial_cmp(&py_float(vget(b, "time"))).unwrap_or(std::cmp::Ordering::Equal);
    {
        let _lock = state_lock("unsend_core")?;
        let mut store = store_at(&messages_path());
        let all = msgs(&store);
        let mut mine: Vec<Value> = all.iter().filter(|m| m["from"] == me).cloned().collect();
        mine.sort_by(by_time);
        let unread = |m: &Value| vget(m, "receipts").as_object().map(|o| o.values().all(|r| !r.is_object() || r.get("state").map(|s| s == "queued").unwrap_or(true))).unwrap_or(true);
        let want = pick(&words, &mine, &unread, force);
        let mut left = vec![];
        for m in &all {
            if m["from"] == me && want.contains(&vtext(vget(m, "id")).to_uppercase()) {
                let readers = sorted_keys(vget(m, "receipts"));
                if unread(m) || force {
                    taken.push((vtext(&m["id"]), readers.join(", "), get_or(m, "text", ""), !unread(m)));
                    if !unread(m) {
                        notify.push(("local", m.clone(), readers));
                    }
                    continue;
                }
                let rs = vget(m, "receipts");
                kept.push((vtext(&m["id"]), sorted_keys(rs).iter().map(|t| format!("{t} {}", py_str(vget(&rs[t], "state")))).collect::<Vec<_>>().join(", ")));
            }
            left.push(m.clone());
        }
        if left.len() != all.len() {
            store["msgs"] = json!(left);
            let _ = save_json(Path::new(&messages_path()), &store);
        }
    }
    if isfile(&peer_messages_path()) {
        let _lock = peer_bus_lock()?;
        let mut pstore = store_at(&peer_messages_path());
        let all = msgs(&pstore);
        let mut pmine: Vec<Value> = all.iter().filter(|m| _norm_ws(&vtext(vget(m, "from_ws"))) == here && vtext(vget(m, "from_session")).to_lowercase() == me.to_lowercase()).cloned().collect();
        pmine.sort_by(by_time);
        let punread = |m: &Value| vget(m, "receipt").get("state").map(|s| s == "queued").unwrap_or(true);
        let pwant = pick(&words, &pmine, &punread, force);
        let mut pleft = vec![];
        for m in &all {
            if pmine.contains(m) && pwant.contains(&vtext(vget(m, "id")).to_uppercase()) {
                if punread(m) || force {
                    taken.push((vtext(&m["id"]), get_or(m, "to_session", "?"), get_or(m, "text", ""), !punread(m)));
                    if !punread(m) {
                        notify.push(("peer", m.clone(), vec![vtext(vget(m, "to_session"))]));
                    }
                    continue;
                }
                kept.push((vtext(&m["id"]), format!("{} {}", get_or(m, "to_session", "?"), py_str(vget(vget(m, "receipt"), "state")))));
            }
            pleft.push(m.clone());
        }
        if pleft.len() != all.len() {
            pstore["msgs"] = json!(pleft);
            let _ = save_json(Path::new(&peer_messages_path()), &pstore);
        }
    }
    for (kind, m, readers) in &notify {
        let note = format!("I took back my message [{}], which you had already read (\"{}\"): disregard it", vtext(&m["id"]), cprefix(&vtext(vget(m, "text")), 160));
        let res: Result<(), String> = if *kind == "local" {
            state_lock("unsend_core").map(|_l| {
                record_message(me, readers, &note, None, false);
            })
        } else {
            let to_alias = vtext(vget(m, "to_alias"));
            record_peer_message(&cwd(), me, &vtext(vget(m, "to_ws")), if to_alias.is_empty() { "peer" } else { &to_alias }, &vtext(vget(m, "to_session")), &note, None).map(|_| ())
        };
        if let Err(e) = res {
            println!("  [NOTE] {}: its reader could not be told ({e})", vtext(&m["id"]));
        }
    }
    let gone: HashSet<String> = taken.iter().map(|t| t.0.to_uppercase()).collect();
    for (mid, to, text, was_read) in &taken {
        println!("  [UNSENT] [{mid}] to {to}, {}: {}", if *was_read { "already read, so the reader is told to disregard it" } else { "never read" }, cprefix(text, 120));
    }
    for (mid, states) in &kept {
        println!("  [NOT UNSENT] [{mid}] was already read ({states}): taking it back is the user's call");
    }
    let mut found = gone.clone();
    found.extend(kept.iter().map(|k| k.0.to_uppercase()));
    for w in &words {
        if !["all", "last"].contains(&w.to_lowercase().as_str()) && !found.contains(&w.to_uppercase()) {
            println!("  [NOT UNSENT] {w}: no message of yours by that id");
        }
    }
    if taken.is_empty() && kept.is_empty() && words.iter().any(|w| ["all", "last"].contains(&w.to_lowercase().as_str())) {
        println!("  [NOT UNSENT] you have no {}message to take back", if force { "" } else { "unread " });
    }
    if !gone.is_empty() {
        end_own_wait(me, &gone, "its message was taken back")?;
    }
    Ok(kept)
}

/// End session me's own wait on the messages ids (upper-case ids), saying why; a wait on other messages stays.
pub fn end_own_wait(me: &str, ids: &HashSet<String>, why: &str) -> Result<(), String> {
    let _lock = state_lock("end_own_wait")?;
    let mut reg = load_json(Path::new(&sessions_path()), json!({}));
    let cur = vget(vget(&reg, me), "waiting_msg").clone();
    let mids = strs(vget(&cur, "mids"));
    if !(truthy(&cur) && !mids.is_empty()) || !mids.iter().any(|x| ids.contains(&x.to_uppercase())) {
        return Ok(());
    }
    let rest: Vec<String> = mids.iter().filter(|x| !ids.contains(&x.to_uppercase())).cloned().collect();
    if !rest.is_empty() {
        let mut cur = cur;
        cur["mids"] = json!(rest);
        reg[me]["waiting_msg"] = cur;
        println!("  [WAIT_MSG] still waiting on {}", rest.join(", "));
    } else {
        reg[me].as_object_mut().map(|o| o.remove("waiting_msg"));
        println!("  [WAIT_MSG] the wait on {} ended: {why}", mids.join(", "));
    }
    let _ = save_json(Path::new(&sessions_path()), &reg);
    Ok(())
}

/// @UNSEND <id> | last | all: take back messages this session sent that no one has read yet; a read one goes to the user.
pub fn unsend_messages(p: &mut Value) -> Result<(), String> {
    // Comment (decision): antigravity trial 2026-12-13: a leader's wait on a message its dead worker could never read held every next script until the user typed BREAK at a terminal an auto-shell chat does not have
    // Comment (decision): owner 2026-12-13: an unread message is the chat's own to take back, with no confirmation; one already read has been acted on, so taking it back asks the user
    let args = strs(vget(p, "unsends"));
    let me = vtext(vget(p, "session"));
    if args.is_empty() {
        return Ok(());
    }
    if me.is_empty() {
        println!("  [UNSEND REFUSED] @UNSEND needs an @SESSION line. Nothing changed.");
        return Ok(());
    }
    let kept = unsend_core(&me, &args, false)?;
    if kept.is_empty() {
        return Ok(());
    }
    let ids = kept.iter().map(|k| k.0.clone()).collect::<Vec<_>>().join(",");
    // Comment (decision): 2026-12-19, proj-advisor: a chat that takes back a message its reader already read no longer wants the reply, so its own wait ends at once instead of holding every next script until BREAK; only taking the message from its reader waits for the user
    end_own_wait(&me, &kept.iter().map(|k| k.0.to_uppercase()).collect(), "you took it back; its reader already read it, so the message itself stays with them unless the user agrees to take it back")?;
    if agent_mode() && desk_available() {
        desk_send_cmd(p, &format!("--unsend {me} {ids}"));
        return Ok(());
    }
    // Comment (decision): N015/N031: in a manual chat the user is at this terminal, so the harness asks here instead of handing them a command to type
    let ans = ask_console(&format!("\nSession {me} asks to take back {ids}, already read ({}).\n  What this is: the message is removed and its reader is told to disregard it.\nPress Enter or y to agree, or type n to leave it with its reader: ", kept.iter().map(|k| k.1.clone()).collect::<Vec<_>>().join("; ")), true);
    match ans {
        Some(a) if ["", "y", "yes"].contains(&a.trim().to_lowercase().as_str()) => {
            unsend_core(&me, &[ids], true)?;
        }
        Some(_) => println!("  [NOT UNSENT] the user left {ids} with its reader"),
        None => println!("  -> the user can take it back anyway, which tells its reader to disregard it: {} --workspace '{}' --unsend {me} {ids}", harness_call(if cfg!(windows) { "powershell" } else { "sh" }), cwd()),
    }
    Ok(())
}

/// User command: harness.py --workspace <project> --unsend <session> <id>[,<id>...].
pub fn unsend_cli() -> Result<(), String> {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let i = args.iter().position(|a| a == "--unsend").unwrap_or(0);
    let rest: Vec<String> = args[i + 1..].iter().filter(|a| !a.starts_with("--")).take(2).cloned().collect();
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() || rest.len() < 2 {
        println!("usage: harness.py --workspace <project folder> --unsend <session> <message id>[,<id>...]{}", if err.is_empty() { String::new() } else { format!(" | {err}") });
        return Ok(());
    }
    unsend_core(&rest[0], &[rest[1].clone()], true).map(|_| ())
}

pub fn record_message(me: &str, targets: &[String], text: &str, script_id: Option<&str>, broadcast: bool) -> (String, bool) {
    let mut store = load_json(Path::new(&messages_path()), json!({"seq": 0, "msgs": []}));
    let sid = script_id.unwrap_or("");
    let key = format!("{sid}|{me}|{}|{text}", if broadcast { "*".to_string() } else { targets.join(",") });
    let all = msgs(&store);
    if !sid.is_empty() {
        if let Some(m) = all.iter().find(|m| m["key"] == key.as_str()) {
            return (vtext(&m["id"]), true);
        }
    }
    // Comment (decision): a script cancelled during its wait never saves its run, so pasting it again gets a new number and would send the same message again; identical text from the same sender to the same recipients inside the window is therefore the same message (LLM_HARNESS_DUP_SECS changes the window, 0 turns it off)
    let window = env("LLM_HARNESS_DUP_SECS").unwrap_or_else(|| "600".into()).trim().parse::<f64>().unwrap_or(600.0);
    if window > 0.0 {
        let mut want: Vec<String> = targets.to_vec();
        want.sort();
        for m in all.iter().rev() {
            if now() - py_float(vget(m, "time")) > window {
                break;
            }
            if m["from"] == me && m["text"] == text && truthy(vget(m, "broadcast")) == broadcast && sorted_keys(vget(m, "receipts")) == want {
                return (vtext(&m["id"]), true);
            }
        }
    }
    let seq = py_int(vget(&store, "seq")) + 1;
    store["seq"] = json!(seq);
    let mid = format!("M-{seq:03}");
    let now_t = now();
    let receipts: serde_json::Map<String, Value> = targets.iter().map(|t| (t.clone(), json!({"state": "queued", "note": "", "time": now_t}))).collect();
    let mut all = all;
    all.push(json!({"id": mid, "from": me, "text": text, "key": key, "time": now_t, "broadcast": broadcast, "receipts": receipts}));
    let start = all.len().saturating_sub(500);
    store["msgs"] = json!(all[start..].to_vec());
    let _ = save_json(Path::new(&messages_path()), &store);
    (mid, false)
}

fn ack_state(parts: &[String]) -> (String, String) {
    let tok = if parts.len() > 1 && !parts[1].is_empty() { parts[1].to_lowercase() } else { "ack".into() };
    match MSG_STATE_MAP.get(tok.as_str()) {
        Some(st) => (st.to_string(), parts.get(2..).map(|p| p.join(" | ")).unwrap_or_default().trim().to_string()),
        None => ("ack".into(), parts.get(1..).map(|p| p.join(" | ")).unwrap_or_default().trim().to_string()),
    }
}

pub fn apply_msg_acks(p: &Value) -> Result<(), String> {
    let acks = strs(vget(p, "msg_acks"));
    if acks.is_empty() {
        return Ok(());
    }
    let me = vtext(vget(p, "session"));
    if me.is_empty() {
        println!("  [MSG_ACK REFUSED] @MSG_ACK needs an @SESSION line.");
        return Ok(());
    }
    let _lock = state_lock("apply_msg_acks")?;
    let mut store = load_json(Path::new(&messages_path()), json!({"seq": 0, "msgs": []}));
    let mut changed = false;
    let mut acked: HashSet<String> = HashSet::new();
    let here_norm = _norm_ws(&cwd());
    for arg in &acks {
        let parts: Vec<String> = arg.split('|').map(|x| x.trim().to_string()).collect();
        let mid = parts.first().map(|s| s.to_uppercase()).unwrap_or_default();
        if mid.starts_with("PM-") {
            let _plock = peer_bus_lock()?;
            let mut pstore = store_at(&peer_messages_path());
            let Some(pm) = pstore.get_mut("msgs").and_then(|a| a.as_array_mut()).and_then(|a| a.iter_mut().find(|m| vtext(vget(m, "id")).to_uppercase() == mid)) else {
                println!("  [MSG_ACK] unknown peer message '{mid}'");
                continue;
            };
            if _norm_ws(&vtext(vget(pm, "to_ws"))) != here_norm || vtext(vget(pm, "to_session")).to_lowercase() != me.to_lowercase() {
                println!("  [MSG_ACK] {mid} is not addressed to {me} in this workspace");
                continue;
            }
            let (st, note) = ack_state(&parts);
            if !pm["receipt"].is_object() {
                pm["receipt"] = json!({"state": "queued", "note": "", "time": now()});
            }
            pm["receipt"]["state"] = json!(st);
            pm["receipt"]["time"] = json!(now());
            if !note.is_empty() {
                pm["receipt"]["note"] = json!(note);
            }
            let _ = save_json(Path::new(&peer_messages_path()), &pstore);
            println!("  [MSG_ACK] {mid} -> {st} (by {me}){}", if note.is_empty() { String::new() } else { format!(": {note}") });
            continue;
        }
        let Some(m) = store.get_mut("msgs").and_then(|a| a.as_array_mut()).and_then(|a| a.iter_mut().filter(|m| truthy(vget(m, "id"))).find(|m| vtext(&m["id"]).to_uppercase() == mid)) else {
            println!("  [MSG_ACK] unknown message '{mid}'");
            continue;
        };
        let Some(r) = m.get_mut("receipts").and_then(|r| r.get_mut(&me)).filter(|r| truthy(r)) else {
            println!("  [MSG_ACK] {mid} is not addressed to session '{me}'");
            continue;
        };
        let (st, note) = ack_state(&parts);
        r["state"] = json!(st);
        r["time"] = json!(now());
        if !note.is_empty() {
            r["note"] = json!(note);
        }
        changed = true;
        acked.insert(mid.clone());
        println!("  [MSG_ACK] {mid} -> {st} (by {me}){}", if note.is_empty() { String::new() } else { format!(": {note}") });
    }
    if changed {
        let _ = save_json(Path::new(&messages_path()), &store);
    }
    // Comment (decision): the ack is where a reply gets forgotten, so it says so there; send_messages runs first, so a reply in the same script already counts and gets no warning
    for (waiter, to, m) in unanswered_reply_waits(&load_json(Path::new(&sessions_path()), json!({}))) {
        let id = vtext(&m["id"]);
        if to == me && acked.contains(&id.to_uppercase()) {
            println!("  [MSG_ACK] {waiter} is still blocked: it waits for your reply to {id}, and an ack (even with a note, accepted or completed) does not end that wait; answer with @MESSAGE {waiter} | re {id} <your answer>");
        }
    }
    Ok(())
}

fn merge_list(cur: &Value, add: &Value) -> Value {
    let mut out = strs(cur);
    for m in strs(add) {
        if !out.contains(&m) {
            out.push(m);
        }
    }
    json!(out)
}

/// A new wait joins the session's open one (each message keeps its own rule); clear_mids drops only those messages; neither drops the whole wait.
pub fn _set_session_wait(me: &str, wait_info: Option<&Value>, clear_mids: Option<&[String]>) -> Result<(), String> {
    if me.is_empty() {
        return Ok(());
    }
    let _lock = state_lock("_set_session_wait")?;
    let mut reg = load_json(Path::new(&sessions_path()), json!({}));
    if reg.get(me).is_none() {
        return Ok(());
    }
    let cur = vget(&reg[me], "waiting_msg").clone();
    let wi = wait_info.filter(|w| truthy(w));
    // Comment (invariant): one session can wait on several messages at once; overwriting the record would silently drop an earlier unanswered message
    if let (Some(w), true) = (wi, truthy(&cur) && truthy(vget(&cur, "mids"))) {
        let mut merged = cur.clone();
        merged["mids"] = merge_list(&cur["mids"], vget(w, "mids"));
        let targets: BTreeSet<String> = strs(vget(&cur, "targets")).into_iter().chain(strs(vget(w, "targets"))).collect();
        merged["targets"] = json!(targets.into_iter().collect::<Vec<_>>());
        let mut rules = vget(&cur, "rules").as_object().cloned().unwrap_or_default();
        if let Some(o) = vget(w, "rules").as_object() {
            for (k, v) in o {
                rules.insert(k.clone(), v.clone());
            }
        }
        merged["rules"] = Value::Object(rules);
        merged["correlated"] = merge_list(vget(&cur, "correlated"), vget(w, "correlated"));
        merged["soft"] = merge_list(vget(&cur, "soft"), vget(w, "soft"));
        reg[me]["waiting_msg"] = merged;
    } else if let Some(w) = wi {
        reg[me]["waiting_msg"] = w.clone();
    } else if let (Some(clear), true) = (clear_mids.filter(|c| !c.is_empty()), truthy(&cur)) {
        let left: Vec<String> = strs(vget(&cur, "mids")).into_iter().filter(|m| !clear.contains(m)).collect();
        if !left.is_empty() {
            let mut cur = cur;
            cur["mids"] = json!(left);
            reg[me]["waiting_msg"] = cur;
        } else {
            reg[me].as_object_mut().map(|o| o.remove("waiting_msg"));
        }
    } else {
        reg[me].as_object_mut().map(|o| o.remove("waiting_msg"));
    }
    let _ = save_json(Path::new(&sessions_path()), &reg);
    Ok(())
}

fn idle_notes(reg: &Value, targets: &[String], missing: &str) -> Vec<String> {
    let mut notes = vec![];
    for t in targets {
        let rec = vget(reg, t);
        if !truthy(rec) {
            notes.push(format!("{t} is not a known session{missing}"));
            continue;
        }
        let age = now() - py_float(vget(rec, "last_active"));
        if age > 600.0 {
            notes.push(format!("{t} has not run a script for {}m", (age / 60.0).floor() as i64));
        }
    }
    notes
}

/// Why a wait may be stuck: an awaited session that has not run a script for a while, or that no longer exists.
pub fn _wait_idle_note(w: &Value) -> String {
    let targets = strs(vget(w, "targets"));
    let notes = if truthy(vget(w, "peer")) {
        // Comment (decision): a peer wait stores the awaited folder as to_ws; its session list is .git/llm_harness/sessions.json in a git project and .llm_harness/sessions.json otherwise, and it is only read, never written
        let ws = vtext(vget(w, "to_ws"));
        let mut preg = json!({});
        for p in [join(&[&ws, ".git", "llm_harness", "sessions.json"]), join(&[&ws, ".llm_harness", "sessions.json"])] {
            if isfile(&p) {
                preg = load_json(Path::new(&p), json!({}));
                break;
            }
        }
        idle_notes(&preg, &targets, " in that folder")
    } else {
        idle_notes(&load_json(Path::new(&sessions_path()), json!({})), &targets, "")
    };
    if notes.is_empty() { String::new() } else { format!(" | NOTE: {} (only BREAK ends this wait, or @UNSEND <id> while its message is unread)", notes.join("; ")) }
}

/// BREAK is the user's override, not an answer: tell the awaited sessions so neither side mistakes it for a reply.
pub fn _notify_break(w: &Value) {
    let me = vtext(vget(w, "session"));
    let mids = strs(vget(w, "mids")).join(", ");
    if !me.is_empty() && truthy(vget(w, "peer")) {
        // Comment (decision): BREAK is the user's override, so the awaited session in the other folder is told, as for a local wait; the peer wait record holds the folder, alias and session, which is all record_peer_message needs
        let alias = vtext(vget(w, "to_alias"));
        for t in strs(vget(w, "targets")).into_iter().filter(|x| !x.is_empty()) {
            let _ = record_peer_message(&cwd(), &me, &vtext(vget(w, "to_ws")), if alias.is_empty() { "peer" } else { &alias }, &t, &format!("the user stopped my wait on {mids} (a user override, not an answer from you); you need not reply to it"), None);
        }
        return;
    }
    if me.is_empty() {
        return;
    }
    let targets: Vec<String> = strs(vget(w, "targets")).into_iter().filter(|t| !t.is_empty() && *t != me).collect();
    if targets.is_empty() {
        return;
    }
    if let Ok(_lock) = state_lock("_notify_break") {
        record_message(&me, &targets, &format!("the user stopped my wait on {mids} (a user override, not an answer from you); you need not reply to it"), None, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_bits() {
        assert_eq!(unsend_words(&["M-001, m-002".into(), " last ".into()]), vec!["M-001", "m-002", "last"]);
        assert_eq!(ack_state(&["M-1".into(), "done".into(), "a".into(), "b".into()]), ("completed".to_string(), "a | b".to_string()));
        assert_eq!(ack_state(&["M-1".into(), "looks good".into()]), ("ack".to_string(), "looks good".to_string()));
        assert_eq!(ack_state(&["M-1".into()]), ("ack".to_string(), String::new()));
        let d = std::env::temp_dir().join(format!("r3wait-{}", super::super::util::uuid4_hex()));
        std::fs::create_dir_all(d.join(".llm_harness")).unwrap();
        std::fs::write(d.join(".llm_harness/sessions.json"), json!({"a": {"last_active": now() - 1250.0}, "c": {"last_active": now()}}).to_string()).unwrap();
        let w = json!({"peer": true, "to_ws": d.to_string_lossy(), "targets": ["a", "b", "c"]});
        assert_eq!(_wait_idle_note(&w), " | NOTE: a has not run a script for 20m; b is not a known session in that folder (only BREAK ends this wait, or @UNSEND <id> while its message is unread)");
        let _ = std::fs::remove_dir_all(&d);
    }
}
