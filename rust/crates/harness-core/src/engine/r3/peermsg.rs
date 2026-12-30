// /llm_harness/rust/crates/harness-core/src/engine/r3/peermsg.rs
// harness.py 14472-14554: recording a cross-workspace PM-### message (with its same-message guard), marking peer messages delivered, and the peer's replies since a time.

use super::peers::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;

fn store_of() -> Value {
    let s = load_json(Path::new(&peer_messages_path()), json!({"seq": 0, "msgs": []}));
    if truthy(&s) { s } else { json!({"seq": 0, "msgs": []}) }
}

fn msgs(store: &Value) -> Vec<Value> {
    vget(store, "msgs").as_array().cloned().unwrap_or_default()
}

/// Records a message on the peer bus. -> (its id, whether it was already there). Err when the peer-bus lock could not be had (Python raised).
pub fn record_peer_message(from_ws: &str, from_session: &str, to_ws: &str, to_alias: &str, to_session: &str, text: &str, script_id: Option<&str>) -> Result<(String, bool), String> {
    let _lock = peer_bus_lock()?;
    let peers_doc = {
        let d = load_json(Path::new(&peers_path()), json!({"peers": {}}));
        if truthy(&d) { d } else { json!({"peers": {}}) }
    };
    let from_alias = _peer_alias_for_ws(&peers_doc, &_norm_ws(from_ws), "");
    let mut store = store_of();
    let sid = script_id.unwrap_or("");
    let key = format!("{sid}|{}|{from_session}|{}|{}|{text}", _norm_ws(from_ws), _norm_ws(to_ws), to_session.to_lowercase());
    let all = msgs(&store);
    if !sid.is_empty() {
        if let Some(m) = all.iter().find(|m| m["key"] == key.as_str()) {
            return Ok((vtext(&m["id"]), true));
        }
    }
    // Comment (workaround): antigravity trials 2026-12-13 (swarm_smoke_w10, w12): a worker whose @MESSAGE command ran for about 50 s over SSHFS sent its report again under a new script, so the leader got the same report twice; a message nearly the same as one still unread by the same receiver, from the same sender within SAME_MESSAGE_S, is that message
    let now_t = now();
    for m in all.iter().rev() {
        if _norm_ws(&vtext(vget(m, "from_ws"))) == _norm_ws(from_ws)
            && m["from_session"] == from_session
            && _norm_ws(&vtext(vget(m, "to_ws"))) == _norm_ws(to_ws)
            && vtext(vget(m, "to_session")).to_lowercase() == to_session.to_lowercase()
            && vget(vget(m, "receipt"), "state") == "queued"
            && now_t - py_float(vget(m, "time")) < SAME_MESSAGE_S
            && same_message(&vtext(vget(m, "text")), text)
        {
            return Ok((vtext(&m["id"]), true));
        }
    }
    let seq = py_int(vget(&store, "seq")) + 1;
    store["seq"] = json!(seq);
    let mid = format!("PM-{seq:03}");
    let mut rec = json!({
        "id": mid,
        "from_ws": abspath(from_ws),
        "from_alias": from_alias,
        "from_session": from_session,
        "to_ws": abspath(to_ws),
        "to_alias": to_alias,
        "to_session": to_session,
        "text": text,
        "key": key,
        "time": now_t,
        "receipt": {"state": "queued", "note": "", "time": now_t},
    });
    // Comment (decision): the IDs ride on the message, so a later run reads them from the bus without opening either project's folder (C points to to_link; a reply matches when its from_chat is one of to_chats, the IDs of every session of the target's chat)
    let to_rec = super::chatid::record_at(to_ws, to_session);
    let to_ids = super::chatid::ids_of_chat(to_ws, to_session);
    if !to_ids.is_empty() {
        rec["to_chats"] = json!(to_ids);
    }
    if let Some(link) = super::chatid::manual_link(&to_rec) {
        rec["to_link"] = json!(link);
        rec["to_owner"] = vget(&to_rec, "owner").clone();
    }
    if let Some(id) = super::chatid::chat_id(&super::chatid::record_at(from_ws, from_session)) {
        rec["from_chat"] = json!(id);
    }
    let mut all = all;
    all.push(rec);
    let start = all.len().saturating_sub(500);
    store["msgs"] = json!(all[start..].to_vec());
    let _ = save_json(Path::new(&peer_messages_path()), &store);
    Ok((mid, false))
}

pub const SAME_MESSAGE_S: f64 = 1800.0;

/// difflib.SequenceMatcher(None, a, b).ratio(), over characters, with its autojunk rule (a b of 200 or more drops characters seen in over 1% of it from the index).
// Comment (workaround): no difflib in Rust; this follows CPython's find_longest_match and get_matching_blocks
pub fn seq_ratio(a: &str, b: &str) -> f64 {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (la, lb) = (a.len(), b.len());
    if la + lb == 0 {
        return 1.0;
    }
    let mut b2j: HashMap<char, Vec<usize>> = HashMap::new();
    for (i, c) in b.iter().enumerate() {
        b2j.entry(*c).or_default().push(i);
    }
    if lb >= 200 {
        let ntest = lb / 100 + 1;
        b2j.retain(|_, v| v.len() <= ntest);
    }
    let find = |alo: usize, ahi: usize, blo: usize, bhi: usize| -> (usize, usize, usize) {
        let (mut besti, mut bestj, mut bestsize) = (alo, blo, 0usize);
        let mut j2len: HashMap<usize, usize> = HashMap::new();
        for i in alo..ahi {
            let mut newj2len: HashMap<usize, usize> = HashMap::new();
            if let Some(js) = b2j.get(&a[i]) {
                for &j in js {
                    if j < blo {
                        continue;
                    }
                    if j >= bhi {
                        break;
                    }
                    let k = if j == 0 { 0 } else { j2len.get(&(j - 1)).copied().unwrap_or(0) } + 1;
                    newj2len.insert(j, k);
                    if k > bestsize {
                        besti = i + 1 - k;
                        bestj = j + 1 - k;
                        bestsize = k;
                    }
                }
            }
            j2len = newj2len;
        }
        while besti > alo && bestj > blo && a[besti - 1] == b[bestj - 1] {
            besti -= 1;
            bestj -= 1;
            bestsize += 1;
        }
        while besti + bestsize < ahi && bestj + bestsize < bhi && a[besti + bestsize] == b[bestj + bestsize] {
            bestsize += 1;
        }
        (besti, bestj, bestsize)
    };
    let mut queue = vec![(0, la, 0, lb)];
    let mut matched = 0usize;
    while let Some((alo, ahi, blo, bhi)) = queue.pop() {
        let (i, j, k) = find(alo, ahi, blo, bhi);
        if k > 0 {
            matched += k;
            if alo < i && blo < j {
                queue.push((alo, i, blo, j));
            }
            if i + k < ahi && j + k < bhi {
                queue.push((i + k, ahi, j + k, bhi));
            }
        }
    }
    2.0 * matched as f64 / (la + lb) as f64
}

/// Two message texts that say the same thing: equal once case, punctuation and spacing are set aside, or at least 85% alike.
pub fn same_message(a: &str, b: &str) -> bool {
    static RX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\w]+").unwrap());
    let norm = |t: &str| RX.replace_all(&t.to_lowercase(), " ").split_whitespace().collect::<Vec<_>>().join(" ");
    let (na, nb) = (norm(a), norm(b));
    na == nb || seq_ratio(&na, &nb) >= 0.85
}

pub fn mark_peer_message_delivered(ids: &[String]) {
    if ids.is_empty() {
        return;
    }
    // Comment (invariant): as mark_messages_delivered: a held run marks its messages once its output went out, and one a cut kept back stays queued
    if crate::engine::r1::tee::tee_held() {
        PEER_DUE.lock().unwrap().extend(ids.iter().cloned());
        return;
    }
    mark_peer_now(ids);
}

static PEER_DUE: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// After the run's output went out: the held peer messages it showed are delivered, but for those a cut kept from the chat.
pub fn settle_peer_deliveries(cut: &[String]) {
    let due: Vec<String> = std::mem::take(&mut *PEER_DUE.lock().unwrap()).into_iter().filter(|id| !crate::engine::r3::glossary::kept_back(id, cut)).collect();
    if !due.is_empty() {
        mark_peer_now(&due);
    }
}

/// Unread bus messages for `me` that wait at one of these folders are addressed to `here` from now on. -> their ids.
pub fn readdress(me: &str, folders: &[String], here: &str) -> Vec<String> {
    let waits = |m: &Value| vget(vget(m, "receipt"), "state") == "queued" && vtext(vget(m, "to_session")).eq_ignore_ascii_case(me) && folders.iter().any(|f| _norm_ws(f) == _norm_ws(&vtext(vget(m, "to_ws"))));
    if folders.is_empty() || !isfile(&peer_messages_path()) || !msgs(&store_of()).iter().any(waits) {
        return vec![];
    }
    let Ok(_lock) = peer_bus_lock() else { return vec![] };
    let mut store = store_of();
    let mut ids = vec![];
    for m in store.get_mut("msgs").and_then(|m| m.as_array_mut()).into_iter().flatten().filter(|m| waits(m)) {
        m["to_ws"] = json!(abspath(here));
        ids.push(vtext(&m["id"]));
    }
    let _ = save_json(Path::new(&peer_messages_path()), &store);
    ids
}

fn mark_peer_now(ids: &[String]) {
    // Comment (constraint): N094: a background @WAIT_MSG inbox run's output is hidden from the chat on hosts like Claude Code, so its own footer must not mark peer messages delivered before the wake-up hook or next run delivers them
    if crate::engine::r2::advisors::INBOX_WAITED.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let want: HashSet<String> = ids.iter().filter(|i| !i.is_empty()).map(|i| i.to_uppercase()).collect();
    // Comment (workaround): Python's file_lock raised here; a lock that cannot be had leaves the receipts as they are
    let Ok(_lock) = peer_bus_lock() else { return };
    let mut store = store_of();
    let mut changed = false;
    let now_t = now();
    if let Some(arr) = store.get_mut("msgs").and_then(|m| m.as_array_mut()) {
        for m in arr.iter_mut() {
            if want.contains(&vtext(vget(m, "id")).to_uppercase()) {
                if !m["receipt"].is_object() {
                    m["receipt"] = json!({"state": "queued", "note": "", "time": now_t});
                }
                let r = &mut m["receipt"];
                if r["state"] == "queued" {
                    r["state"] = json!("delivered");
                    r["time"] = json!(now_t);
                    changed = true;
                }
            }
        }
    }
    if changed {
        let _ = save_json(Path::new(&peer_messages_path()), &store);
    }
}

/// The folder a message from `me` (here) to `to` goes back to, when `to` reached me through a redirect: an 're PM-###' names the message; otherwise the newest redirected one counts, and only when `to` is no session of this folder.
pub fn redirect_back_ws(me: &str, to: &str, text: &str, known_here: bool) -> Option<String> {
    if !isfile(&peer_messages_path()) {
        return None;
    }
    static RE_PM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^re\s+(PM-\d+)\b").unwrap());
    let here = _norm_ws(&std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default());
    let all = msgs(&store_of());
    let fits = |m: &Value| vget(m, "to_alias") == "redirect" && _norm_ws(&vtext(vget(m, "to_ws"))) == here && vtext(vget(m, "to_session")).eq_ignore_ascii_case(me) && vtext(vget(m, "from_session")).eq_ignore_ascii_case(to);
    if let Some(c) = RE_PM.captures(text.trim()) {
        let id = c[1].to_uppercase();
        if let Some(m) = all.iter().find(|m| vtext(vget(m, "id")).to_uppercase() == id && fits(m)) {
            return Some(vtext(vget(m, "from_ws")));
        }
    }
    if known_here {
        return None;
    }
    all.iter().rev().find(|m| fits(m)).map(|m| vtext(vget(m, "from_ws")))
}

/// The IDs of the sessions of the chats `me` (in folder `here`) waits on, as stamped on what it sent them: a reply from that chat counts under any of its names.
pub fn awaited_chats(store: &Value, me: &str, here: &str, sessions: &[String]) -> HashSet<String> {
    msgs(store)
        .iter()
        .filter(|m| vtext(vget(m, "from_session")).eq_ignore_ascii_case(me) && _norm_ws(&vtext(vget(m, "from_ws"))) == _norm_ws(here) && sessions.iter().any(|s| s.eq_ignore_ascii_case(&vtext(vget(m, "to_session")))))
        .flat_map(|m| vget(m, "to_chats").as_array().cloned().unwrap_or_default())
        .map(|c| vtext(&c))
        .filter(|c| !c.is_empty())
        .collect()
}

pub fn _new_peer_replies_since(me: &str, peer_ws: &str, peer_sessions: &[String], since_ts: f64) -> Vec<Value> {
    if !isfile(&peer_messages_path()) {
        return vec![];
    }
    let store = store_of();
    let here_norm = _norm_ws(&std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default());
    let peer_norm = _norm_ws(peer_ws);
    let sender_set: HashSet<String> = peer_sessions.iter().filter(|s| !s.is_empty()).map(|s| s.to_lowercase()).collect();
    let chats = awaited_chats(&store, me, &here_norm, peer_sessions);
    msgs(&store)
        .into_iter()
        .filter(|m| {
            py_float(vget(m, "time")) >= since_ts
                && _norm_ws(&vtext(vget(m, "to_ws"))) == here_norm
                && (sender_set.contains(&vtext(vget(m, "from_session")).to_lowercase()) || chats.contains(&vtext(vget(m, "from_chat"))))
                && vtext(vget(m, "to_session")).to_lowercase() == me.to_lowercase()
                // Comment (invariant): the message may have been passed on to another checkout of that repository, and the answer comes from there
                && super::address::same_repo(&vtext(vget(m, "from_ws")), &peer_norm)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peer_messages() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(seq_ratio("abcd", "bcde"), 0.75);
        assert!((seq_ratio("abxcd", "abcd") - 8.0 / 9.0).abs() < 1e-12);
        assert_eq!(seq_ratio("abc", "xyz"), 0.0);
        assert_eq!(seq_ratio("", ""), 1.0);
        assert!(same_message("Done: r3 ported!", "done r3   ported"));
        assert!(same_message("the range r3 is finished now", "the range r3 is finished now."));
        assert!(!same_message("r3 done", "blocked on r4"));
        let d = std::env::temp_dir().join(format!("r3pm-{}", super::super::util::uuid4_hex()));
        crate::storage::make_dirs(&d).unwrap();
        std::env::set_var("LLM_HARNESS_PEER_DIR", &d);
        let here = std::env::current_dir().unwrap().to_string_lossy().into_owned();
        let doc = json!({"seq": 2, "msgs": [
            {"id": "PM-001", "from_ws": "/tmp/lead", "to_ws": here, "from_session": "Lead", "to_session": "w1", "time": 10.0},
            {"id": "PM-002", "from_ws": "/tmp/lead", "to_ws": here, "from_session": "lead", "to_session": "W1", "time": 5.0}]});
        std::fs::write(d.join("peer_messages.json"), doc.to_string()).unwrap();
        let got: Vec<String> = _new_peer_replies_since("w1", "/tmp/lead", &["lead".into()], 6.0).iter().map(|m| vtext(&m["id"])).collect();
        assert_eq!(got, vec!["PM-001"]);
        std::env::remove_var("LLM_HARNESS_PEER_DIR");
        let _ = std::fs::remove_dir_all(&d);
    }
}
