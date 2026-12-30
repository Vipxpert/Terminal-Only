// /llm_harness/rust/crates/harness-core/src/engine/r3/messages.rs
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
    // Comment (invariant): PM-184 (2026-12-23): a held run's output may be cut before it reaches the chat, so a message shown in it is delivered once the output went out (settle_deliveries), and one a cut kept back stays queued
    if crate::engine::r1::tee::tee_held() {
        DUE.lock().unwrap().extend(ids.iter().map(|i| (me.to_string(), i.clone())));
        return;
    }
    mark_now(me, ids);
}

static DUE: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

/// After the run's output went out: the held messages it showed are delivered, but for those a cut kept from the chat.
pub fn settle_deliveries(cut: &[String]) {
    let due = std::mem::take(&mut *DUE.lock().unwrap());
    let mut by: Vec<(String, Vec<String>)> = vec![];
    for (me, id) in due.into_iter().filter(|(_, id)| !crate::engine::r3::glossary::kept_back(id, cut)) {
        match by.iter_mut().find(|(m, _)| *m == me) {
            Some((_, ids)) => ids.push(id),
            None => by.push((me, vec![id])),
        }
    }
    for (me, ids) in by {
        mark_now(&me, &ids);
    }
}

fn mark_now(me: &str, ids: &[String]) {
    // Comment (constraint): N094: a background @WAIT_MSG inbox run's output is hidden from the chat on hosts like Claude Code, so its own footer must not mark messages delivered before the wake-up hook or next run delivers them
    if crate::engine::r2::advisors::INBOX_WAITED.load(std::sync::atomic::Ordering::SeqCst) {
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

/// Moves this checkout's unread messages for `me` onto the peer bus, addressed to `to_ws`, each once. -> (M-id, PM-id) per message moved. The caller holds the state lock.
pub fn move_queued_messages(me: &str, to_ws: &str) -> Vec<(String, String)> {
    move_queued_at(&messages_path(), &cwd(), me, to_ws)
}

/// The same for the mailbox at `msgs_path`, which belongs to the checkout at `here`.
fn move_queued_at(msgs_path: &str, here: &str, me: &str, to_ws: &str) -> Vec<(String, String)> {
    let msgs_path = msgs_path.to_string();
    let mut store = store_at(&msgs_path);
    let mut moved = vec![];
    if let Some(arr) = store.get_mut("msgs").and_then(|m| m.as_array_mut()) {
        for m in arr.iter_mut() {
            let Some(r) = m.get("receipts").and_then(|r| r.get(me)).filter(|r| r.is_object()) else { continue };
            if r["state"] != "queued" || truthy(vget(r, "moved_to")) {
                continue;
            }
            let mid = vtext(&m["id"]);
            // Comment (invariant): the script id 'redirect:<M-id>' keys the bus copy, so setting a redirect again never moves the same message twice; the sender's folder stays from_ws, so the reply finds its way back
            let Ok((pm, _)) = record_peer_message(here, &vtext(vget(m, "from")), to_ws, "redirect", me, &vtext(vget(m, "text")), Some(&format!("redirect:{mid}"))) else { continue };
            super::passreads::carry(m, me, &pm);
            let r = &mut m["receipts"][me];
            r["state"] = json!("delivered");
            r["note"] = json!(format!("moved to {pm} in {to_ws}"));
            r["moved_to"] = json!(pm);
            r["moved_ws"] = json!(to_ws);
            r["time"] = json!(now());
            moved.push((mid, pm));
        }
    }
    if !moved.is_empty() {
        let _ = save_json(Path::new(&msgs_path), &store);
    }
    moved
}

fn moved_tail(moved: &[(String, String)]) -> String {
    if moved.is_empty() { String::new() } else { format!("; moved {} waiting there: {}", moved.len(), moved.iter().map(|(a, b)| format!("{a} -> {b}")).collect::<Vec<_>>().join(", ")) }
}

/// Every other checkout of this repository that is on disk: (its folder, its state folder), read from the common git folder without running git.
pub fn sibling_checkouts() -> Vec<(String, String)> {
    if g(&MODE) != "git" {
        return vec![];
    }
    let parent = |p: &str| Path::new(p).parent().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
    let shared = abspath(&g(&SHARED_DIR));
    let common = parent(&shared);
    let mut out = vec![];
    if Path::new(&common).file_name().map(|n| n == ".git").unwrap_or(false) {
        out.push((parent(&common), shared.clone()));
    }
    if let Ok(rd) = std::fs::read_dir(Path::new(&common).join("worktrees")) {
        for e in rd.flatten() {
            let Ok(gd) = std::fs::read_to_string(e.path().join("gitdir")) else { continue };
            out.push((parent(gd.trim()), crate::storage::git_state_subdir(&e.path()).to_string_lossy().into_owned()));
        }
    }
    let here = _norm_ws(&cwd());
    out.retain(|(f, _)| !f.is_empty() && _norm_ws(f) != here && isdir(f));
    out
}

/// A chat that has no role in this folder keeps the one it has under the same session name in another checkout of this repository. -> the line that says so.
// Comment (decision): 2026-12-28: each checkout keeps its own sessions, so one chat was told to pick a role again in the project's other folder and its push was refused; only the very same host chat counts, since a role is its session's own
pub fn carry_role(me: &str) -> Option<String> {
    use crate::engine::r3::duty::{duty_closed, gate_job, recorded_job};
    let host_id = host_session_id();
    if me.is_empty() || host_id.is_empty() || !gate_job(vget(&load_json(Path::new(&sessions_path()), json!({})), me)).is_empty() {
        return None;
    }
    let (folder, theirs) = sibling_checkouts().into_iter().find_map(|(folder, state)| {
        let r = vget(&load_json(Path::new(&join(&[&state, "sessions.json"])), json!({})), me).clone();
        (vtext(vget(&r, "host_session_id")) == host_id && !recorded_job(&r).is_empty() && !duty_closed(&r)).then_some((folder, r))
    })?;
    let _lock = state_lock("carry_role").ok()?;
    let mut own = load_json(Path::new(&sessions_path()), json!({}));
    if !own[me].is_object() {
        own[me] = json!({"host_session_id": host_id, "aim": vget(&theirs, "aim")});
    }
    for k in ["job", "job_text"] {
        if !vget(&theirs, k).is_null() {
            own[me][k] = vget(&theirs, k).clone();
        }
    }
    save_json(Path::new(&sessions_path()), &own).ok()?;
    Some(format!("  [ROLE] {me} keeps the role {} here, which this same chat has in {folder}", recorded_job(&theirs)))
}

/// How long another checkout's record must be quiet before a chat with a new host id counts as its continuation.
const CONTINUED_QUIET_S: f64 = 1800.0;

/// Whether the record another checkout keeps is this same chat: the same host id, or the same user's session on the same machine and host that went quiet there while it runs here.
// Comment (decision): a host gives a continued chat a new id, and the owner's own chat got no redirect because the main folder still held the old one (2026-12-22); the quiet time keeps two live chats of one name apart, and the other one gets its messages back by running there again
fn same_chat(theirs: &Value, own: &Value, now: f64) -> bool {
    let (a, b) = (|k: &str| vtext(vget(theirs, k)), |k: &str| vtext(vget(own, k)));
    if b("host_session_id").is_empty() {
        return false;
    }
    if a("host_session_id") == b("host_session_id") {
        return true;
    }
    !a("host_session_id").is_empty()
        && ["owner", "last_machine", "host"].iter().all(|k| !a(k).is_empty() && a(k) == b(k))
        && !truthy(vget(theirs, "unclaimed"))
        && vget(theirs, "last_active").as_f64().is_some_and(|t| now - t > CONTINUED_QUIET_S)
}

/// What waits for `me` in checkouts that do not know the name comes here, unless a chat works under it in yet another one. The caller holds the state lock.
// Comment (decision): 2026-12-29: such mail waited for ever, since the redirect only follows a chat that has worked in that folder; it holds for a manual chat too, because nobody there could read it
fn take_in_strays(me: &str, sibs: &[(String, String)]) {
    let known: Vec<Option<bool>> = sibs.iter().map(|(_, state)| super::address::worked_on(state, me)).collect();
    if known.contains(&Some(true)) {
        return;
    }
    let here = abspath(&cwd());
    let strays: Vec<&(String, String)> = sibs.iter().zip(&known).filter(|(_, k)| k.is_none()).map(|(s, _)| s).collect();
    let mut got: Vec<String> = strays.iter().filter(|(_, state)| isfile(&join(&[state, "messages.json"]))).flat_map(|(folder, state)| move_queued_at(&join(&[state, "messages.json"]), folder, me, &here)).map(|(m, pm)| format!("{m} -> {pm}")).collect();
    got.extend(super::peermsg::readdress(me, &strays.iter().map(|(f, _)| f.clone()).collect::<Vec<_>>(), &here));
    if !got.is_empty() {
        println!("\n  [MAIL FOUND] {} waited for {me} in another folder of this project where no chat has that name; it is here now", got.join(", "));
    }
}

/// The automatic redirect: another checkout of this repository whose record of `me` belongs to this same host chat sends its messages for `me` here from now on, and what waits there moves along once. Holds the state lock, which the common git folder keeps for every checkout.
pub fn auto_redirect(me: &str) {
    if me.is_empty() {
        return;
    }
    // Comment (decision): owner 2026-12-30 (PM-806): a record from before gets its ID once, the first time a run of it passes here
    super::chatid::give_own_id(me);
    // Comment (order): every run passes here before it shows its messages, so a message that waits in another manual chat of this user is named first; it takes and frees the locks itself, before the one below
    for line in super::chatid::waiting_elsewhere(me) {
        println!("\n{line}");
    }
    let mail = super::chatid::chat_mail(me);
    if !mail.is_empty() {
        println!("\n{}", mail.join("\n"));
    }
    let sibs = sibling_checkouts();
    if sibs.is_empty() {
        return;
    }
    let Ok(_lock) = state_lock("auto_redirect") else { return };
    take_in_strays(me, &sibs);
    let mut own = load_json(Path::new(&sessions_path()), json!({}));
    let host_id = vtext(vget(vget(&own, me), "host_session_id"));
    // Comment (decision): the leader's brief (2026-12-22): only the same host chat under the same session name is the same chat; a manual chat has no host id, so it sets its redirect by hand with @MSG_REDIRECT
    if host_id.is_empty() {
        return;
    }
    let here = abspath(&cwd());
    // Comment (invariant): a chat that went into a worktree and came back reads this folder's bus messages only, so the automatic redirect away from here ends when it runs here again; one set by hand stays until @MSG_REDIRECT off
    let gone_to = vtext(vget(vget(&own, me), "mail_to"));
    if !gone_to.is_empty() && truthy(vget(vget(&own, me), "mail_to_auto")) {
        if let Some(o) = own[me].as_object_mut() {
            o.remove("mail_to");
            o.remove("mail_to_auto");
        }
        let _ = save_json(Path::new(&sessions_path()), &own);
        println!("\n  [REDIRECT AUTO] this chat runs {me} here again, so messages sent to {me} from this folder stay here instead of going to {gone_to}");
    }
    for (folder, state) in sibs {
        let sp = join(&[&state, "sessions.json"]);
        if !isfile(&sp) {
            continue;
        }
        let mut reg = load_json(Path::new(&sp), json!({}));
        let r = vget(&reg, me);
        if !r.is_object() || !same_chat(r, vget(&own, me), now()) || _norm_ws(&vtext(vget(r, "mail_to"))) == _norm_ws(&here) || _norm_ws(&vtext(vget(r, "mail_to_off"))) == _norm_ws(&here) {
            continue;
        }
        if let Some(o) = reg[me].as_object_mut() {
            o.insert("mail_to".into(), json!(here));
            o.insert("mail_to_auto".into(), json!(true));
            o.remove("mail_to_off");
        }
        let _ = save_json(Path::new(&sp), &reg);
        let moved = move_queued_at(&join(&[&state, "messages.json"]), &folder, me, &here);
        println!("\n  [REDIRECT AUTO] this chat also runs {me} in {folder}, so messages sent to {me} there now come to this folder{} ('@MSG_REDIRECT off' here stops it)", moved_tail(&moved));
    }
}

/// '@MSG_REDIRECT off' sent here also ends the redirects other checkouts keep for this same chat into this folder. -> the folders cleared.
fn clear_redirects_into_here(me: &str, host_id: &str) -> Vec<String> {
    let here = _norm_ws(&cwd());
    let mut cleared = vec![];
    for (folder, state) in sibling_checkouts() {
        let sp = join(&[&state, "sessions.json"]);
        let mut reg = load_json(Path::new(&sp), json!({}));
        let r = vget(&reg, me);
        if !r.is_object() || host_id.is_empty() || (vtext(vget(r, "host_session_id")) != host_id && !truthy(vget(r, "mail_to_auto"))) || _norm_ws(&vtext(vget(r, "mail_to"))) != here {
            continue;
        }
        if let Some(o) = reg[me].as_object_mut() {
            let was = o.remove("mail_to").unwrap_or(Value::Null);
            o.insert("mail_to_off".into(), was);
        }
        let _ = save_json(Path::new(&sp), &reg);
        cleared.push(folder);
    }
    cleared
}

/// Sets this session's redirect in this checkout and moves its queued messages there. -> the lines to print. The caller holds the state lock.
pub fn set_mail_to(reg: &mut Value, me: &str, target: &str) -> String {
    if let Some(o) = reg.get_mut(me).and_then(|r| r.as_object_mut()) {
        o.insert("mail_to".into(), json!(abspath(target)));
        o.remove("mail_to_off");
        o.remove("mail_to_auto");
    }
    let _ = save_json(Path::new(&sessions_path()), reg);
    let moved = move_queued_messages(me, target);
    format!("messages to {me} sent from this folder now go to {}{}", abspath(target), moved_tail(&moved))
}

/// @MSG_REDIRECT <folder | off>: this session's messages sent from this checkout go on to another folder (the worktree its chat now works in), or stay here again.
pub fn msg_redirect(p: &mut Value) -> Result<(), String> {
    let Some(arg) = p.get("msg_redirect").map(vtext) else { return Ok(()) };
    let me = vtext(vget(p, "session"));
    // Comment (decision): the leader's brief (2026-12-22): a chat may redirect only its own session, so the directive takes no session name and changes only the @SESSION line's record
    if me.is_empty() {
        println!("  [REDIRECT REFUSED] @MSG_REDIRECT needs an @SESSION line: a chat redirects only its own session's messages");
        return Ok(());
    }
    let arg = arg.trim().trim_matches('"').trim_matches('\'').to_string();
    let _lock = state_lock("msg_redirect")?;
    let mut reg = load_json(Path::new(&sessions_path()), json!({}));
    if !vget(&reg, &me).is_object() {
        println!("  [REDIRECT REFUSED] {me} has no record in this folder's sessions, so nothing is sent here for it to redirect");
        return Ok(());
    }
    let was = vtext(vget(&reg[&me], "mail_to"));
    if arg.is_empty() {
        println!("  [REDIRECT] messages to {me} sent from this folder {}", if was.is_empty() { "stay in its mailbox".to_string() } else { format!("go to {was}{}", if isdir(&was) { "" } else { " (gone: they stay here until it is back or cleared)" }) });
        return Ok(());
    }
    if arg.eq_ignore_ascii_case("off") {
        if let Some(o) = reg[&me].as_object_mut() {
            o.remove("mail_to");
            if !was.is_empty() {
                // Comment (invariant): remembers the folder switched off, so the automatic redirect does not set it again on the chat's next run there
                o.insert("mail_to_off".into(), json!(was));
            }
        }
        let _ = save_json(Path::new(&sessions_path()), &reg);
        let cleared = clear_redirects_into_here(&me, &vtext(vget(&reg[&me], "host_session_id")));
        println!("  [REDIRECT OFF] messages to {me} stay in this folder's mailbox{}", if was.is_empty() { " (none was set here)".to_string() } else { format!(" (they went to {was}; the automatic redirect leaves that folder alone until @MSG_REDIRECT <folder> sets it again)") });
        for f in &cleared {
            println!("  [REDIRECT OFF] messages to {me} sent from {f} stay there again instead of coming here");
        }
        return Ok(());
    }
    let target = abspath(&arg);
    if !isdir(&target) {
        println!("  [REDIRECT REFUSED] {arg}: no such folder, so messages to {me} stay in this folder's mailbox");
        return Ok(());
    }
    if _norm_ws(&target) == _norm_ws(&cwd()) {
        println!("  [REDIRECT REFUSED] {target} is this folder, whose own mailbox needs no redirect (@MSG_REDIRECT off clears one)");
        return Ok(());
    }
    println!("  [REDIRECT SET] {}", set_mail_to(&mut reg, &me, &target));
    Ok(())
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
        // Comment (constraint): in a worktree (every swarm worker's folder) .git is a file, so .git/llm_harness never exists there and a running worker read as 'not a known session'
        for p in [crate::storage::own_state_dir(Path::new(&ws)).join("sessions.json").to_string_lossy().into_owned(), join(&[&ws, crate::storage::project_dir_name(Path::new(&ws)), "sessions.json"])] {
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
        crate::storage::make_dirs(d.join(".llm_harness")).unwrap();
        // Comment (constraint): with the move on, a folder counts as the memory folder only when it holds what the harness writes (storage::is_ours), here a session with last_active and last_script
        std::fs::write(d.join(".llm_harness/sessions.json"), json!({"a": {"last_active": now() - 1250.0, "last_script": "S-1"}, "c": {"last_active": now(), "last_script": "S-2"}}).to_string()).unwrap();
        let w = json!({"peer": true, "to_ws": d.to_string_lossy(), "targets": ["a", "b", "c"]});
        assert_eq!(_wait_idle_note(&w), " | NOTE: a has not run a script for 20m; b is not a known session in that folder (only BREAK ends this wait, or @UNSEND <id> while its message is unread)");
        let (wt, gd) = (d.join("wt"), d.join("main.git/worktrees/wt"));
        crate::storage::make_dirs(gd.join("llm_harness")).unwrap();
        crate::storage::make_dirs(&wt).unwrap();
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", gd.display())).unwrap();
        std::fs::write(gd.join("llm_harness/sessions.json"), json!({"worker": {"last_active": now()}}).to_string()).unwrap();
        assert_eq!(_wait_idle_note(&json!({"peer": true, "to_ws": wt.to_string_lossy(), "targets": ["worker"]})), "", "a running worker in a worktree is known");
        let _ = std::fs::remove_dir_all(&d);
    }
}
