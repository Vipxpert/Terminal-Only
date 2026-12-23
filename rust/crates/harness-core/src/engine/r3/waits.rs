// /llm_harness/rust/crates/harness-core/src/engine/r3/waits.rs
// harness.py 14888-15103: how a message wait reads (requirements, plain sentence, banner, tail, the STILL WAITING footer line), breaking it, replies since a time, queueing a message's automatic wait, whether a wait is met, and auto-shell's background waits.

use super::stubs::*;
use super::messages::*;
use super::*;
use super::peers::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};

fn get_or(m: &Value, k: &str, default: &str) -> String {
    match m.get(k) {
        Some(v) => py_str(v),
        None => default.to_string(),
    }
}

pub fn _format_wait_requirements(w: &Value) -> String {
    _format_wait_core(w) + &_wait_idle_note(w)
}

pub fn _format_wait_core(w: &Value) -> String {
    let mids_l = strs(vget(w, "mids"));
    let mids = if mids_l.is_empty() { "(none)".to_string() } else { mids_l.join(", ") };
    let tl = strs(vget(w, "targets"));
    let targets = if tl.is_empty() { "(any)".to_string() } else { tl.join(", ") };
    let correlated = strs(vget(w, "correlated"));
    let corr: Vec<&String> = mids_l.iter().filter(|m| correlated.contains(m)).collect();
    if !corr.is_empty() {
        let rules = corr.iter().map(|m| format!("{m}={}", get_or(vget(w, "rules"), m, "ack"))).collect::<Vec<_>>().join(", ");
        return format!("msgs={mids} | recipients={targets} | rules {rules} (ack = an ack or a reply; reply = a reply naming the message; both = an ack and such a reply)");
    }
    format!("msgs={mids} | recipients={targets} | target_state={} or reply_to={}", get_or(w, "target_state", "ack"), get_or(w, "session", ""))
}

pub static WAIT_LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// One plain sentence of what a message wait is for: whose answer (with its chat URL when on file), to which message, and that message's first words.
pub fn wait_plain(w: &Value) -> String {
    let mids = strs(vget(w, "mids"));
    let targets: Vec<String> = strs(vget(w, "targets")).into_iter().filter(|t| !t.is_empty()).collect();
    let peer = truthy(vget(w, "peer"));
    let who = if truthy(vget(w, "to_alias")) {
        py_str(&w["to_alias"])
    } else if !targets.is_empty() {
        let reg = if peer { json!({}) } else { load_json(Path::new(&sessions_path()), json!({})) };
        targets
            .iter()
            .map(|t| {
                let link = vget(vget(&reg, t), "link").as_str();
                if valid_link(link) { format!("{t} ({})", link.unwrap_or("").trim()) } else { t.clone() }
            })
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        "any session".into()
    };
    let first_rule = mids.first().map(|m| vget(vget(w, "rules"), m).clone()).unwrap_or(Value::Null);
    let rule = [&first_rule, vget(w, "rule"), vget(w, "target_state")].into_iter().find(|v| truthy(v)).map(|v| py_str(v)).unwrap_or_else(|| "ack".into());
    let want = match rule.as_str() {
        "reply" => "to reply to".to_string(),
        "both" => "to acknowledge and reply to".to_string(),
        "ack" => "to acknowledge or reply to".to_string(),
        r => format!("to mark as {r}"),
    };
    let mut text = String::new();
    if !mids.is_empty() && !peer {
        let store = load_json(Path::new(&messages_path()), json!({"msgs": []}));
        if let Some(m) = vget(&store, "msgs").as_array().and_then(|a| a.iter().find(|m| vtext(vget(m, "id")).to_uppercase() == mids[0].to_uppercase())) {
            text = vtext(vget(m, "text")).split_whitespace().collect::<Vec<_>>().join(" ");
        }
    }
    let quoted = if text.is_empty() { String::new() } else { format!(" (\"{}{}\")", cprefix(&text, 90), if clen(&text) > 90 { "..." } else { "" }) };
    format!("for {who} {want} {}{quoted}", if mids.is_empty() { "its message".to_string() } else { mids.join(", ") })
}

/// The line a waiting run shows last, so the person at the terminal sees at once what it waits for and how to stop it.
pub fn wait_banner(me: &str, w: &Value) {
    let mids = strs(vget(w, "mids"));
    crate::engine::common::print(&format!("\n=== WAITING NOW: session {me} waits {}; it goes on by itself when that arrives. To stop waiting: type BREAK {} and press Enter ===", wait_plain(w), mids.first().cloned().unwrap_or_default()));
}

/// Record how a wait ended, for the line at the very bottom of this run's output.
pub fn wait_done(w: &Value, how: &str) {
    let mids = strs(vget(w, "mids"));
    WAIT_LOG.lock().unwrap().push(format!("{} {how}", if mids.is_empty() { "a wait".to_string() } else { mids.join(", ") }));
}

/// The last lines of a run: the waits this run ended and how, and a wait this session is still in.
pub fn print_wait_tail() {
    let log = WAIT_LOG.lock().unwrap().clone();
    if !log.is_empty() {
        crate::engine::common::print(&format!("=== WAITS THIS RUN: {} ===", log.join("; ")));
    }
    footer_rules_print(&["STILL WAITING"]);
}

/// Python's import-time @footer_rule registration of this range's STILL WAITING line; main calls it once at startup, after r2's.
pub fn register_footer_rules_r3a() {
    footer_rule("STILL WAITING", &["waits-for-message"], _foot_still_waiting);
}

pub fn _foot_still_waiting(_why: &str) -> Value {
    let w = vget(&foot_mine(), "waiting_msg").clone();
    let mids = strs(vget(&w, "mids"));
    let soft = strs(vget(&w, "soft"));
    let sess = foot_session().unwrap_or_else(|| "None".into());
    if mids.iter().all(|m| soft.contains(m)) {
        let who: Vec<String> = strs(vget(&w, "targets")).into_iter().filter(|t| !t.is_empty()).collect();
        return json!(format!("WAITING ON: {} ({}), which holds nothing up: session {sess} waits {}; its scripts run as usual, the answer wakes this chat through a background '@WAIT_MSG inbox', and '@WAIT_MSG drop <id>' stops waiting without taking the message back", mids.join(", "), if who.is_empty() { "anyone".to_string() } else { who.join(", ") }, wait_plain(&w)));
    }
    json!(format!("STILL WAITING: session {sess} waits {}; its next script waits for that first (to stop it, type BREAK {} at the terminal while it waits; a chat may send @UNSEND all alone, which takes back its messages no one has read yet and ends the wait on them)", wait_plain(&w), mids.first().cloned().unwrap_or_else(|| "WAIT".into())))
}

/// Require typing 'BREAK <first_mid>' (or 'BREAK') rather than Ctrl+C or a stray Enter so the user reads the active wait state.
pub fn _prompt_break_wait(w: &Value) -> bool {
    let mids = strs(vget(w, "mids"));
    let req = _format_wait_requirements(w);
    let primary = mids.first().cloned().unwrap_or_else(|| "WAIT".into());
    let key = env("LLM_HARNESS_WAIT_BREAK_CMD").unwrap_or_default().trim().to_string();
    let ans = if !key.is_empty() {
        Some(key)
    } else {
        ask_console(&format!("\nSession [{}] is waiting on message(s) ({req}).\n  Ctrl+C does NOT break this wait; press Enter to keep waiting, or type '{}' to break and report to the AI:\n> ", get_or(w, "session", "?"), if mids.is_empty() { "BREAK".to_string() } else { format!("BREAK {primary}") }), true)
    };
    let Some(ans) = ans else { return false };
    let norm = ans.trim().to_uppercase().split_whitespace().collect::<Vec<_>>().join(" ");
    let mut valid = vec!["BREAK".to_string()];
    valid.extend(mids.iter().map(|m| format!("BREAK {}", m.to_uppercase())));
    let broke = valid.contains(&norm);
    if broke {
        _notify_break(w);
    }
    broke
}

pub fn _new_replies_since(me: &str, senders: &[String], since_ts: f64, mid: Option<&str>) -> Vec<Value> {
    let store = load_json(Path::new(&messages_path()), json!({"seq": 0, "msgs": []}));
    let sender_set: Vec<String> = senders.iter().filter(|s| !s.is_empty()).map(|s| s.to_lowercase()).collect();
    let rx = mid.filter(|m| !m.is_empty()).map(|m| Regex::new(&format!(r"(?i)\b{}\b", regex::escape(m))).unwrap());
    vget(&store, "msgs")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|m| {
            let rc = vget(m, "receipts");
            py_float(vget(m, "time")) >= since_ts
                && sender_set.contains(&vtext(vget(m, "from")).to_lowercase())
                && rx.as_ref().map(|r| r.is_match(&vtext(vget(m, "text")))).unwrap_or(true)
                && (rc.get(me).is_some() || rc.get("*").is_some())
        })
        .collect()
}

/// Queues a message's automatic wait as [mid, rule, secs] in P["auto_waits"]; wait_rule is (rule, secs as the text '| wait <rule> <secs>' gave) or None.
pub fn _queue_auto_wait(p: &mut Value, mid: &str, text: &str, wait_rule: Option<(&str, Option<&str>)>) {
    if matches!(wait_rule, Some(("none", _))) {
        return;
    }
    // Comment (decision): plain replies ('re M-###') create no wait by default so two chats cannot lock each other in a chain; an explicit '| wait reply|ack|both' overrides that when a reply asks a follow-up question
    // Comment (workaround): 2026-12-22: 're PM-###' (an answer across folders, from a swarm worker or a redirected chat) queued a wait of its own and held the answering chat about 90 s
    static RE_REPLY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*re[:\s]+P?M-\d+").unwrap());
    if RE_REPLY.is_match(text) && wait_rule.is_none() {
        return;
    }
    let (rule, secs) = wait_rule.unwrap_or(("reply", None));
    if !p["auto_waits"].is_array() {
        p["auto_waits"] = json!([]);
    }
    p["auto_waits"].as_array_mut().unwrap().push(json!([mid, rule, secs]));
}

/// Whether a wait's rule is met, per recipient. -> (met, [(mid, to, state, note)], replies).
pub fn _wait_status(w: &Value, me: &str) -> (bool, Vec<(String, String, String, String)>, Vec<Value>) {
    let store = load_json(Path::new(&messages_path()), json!({"seq": 0, "msgs": []}));
    let mut by_id: HashMap<String, Value> = HashMap::new();
    for m in vget(&store, "msgs").as_array().cloned().unwrap_or_default() {
        by_id.insert(vtext(vget(&m, "id")).to_uppercase(), m);
    }
    let rules = vget(w, "rules");
    let correlated = strs(vget(w, "correlated"));
    let want = *MSG_RANK.get(get_or(w, "target_state", "ack").as_str()).unwrap_or(&2);
    let started = py_float(vget(w, "started_at"));
    let mids = strs(vget(w, "mids"));
    let (mut met, mut rows, mut replies): (bool, Vec<(String, String, String, String)>, Vec<Value>) = (!mids.is_empty(), vec![], vec![]);
    let empty = json!({});
    for mid in &mids {
        let rec = by_id.get(&mid.to_uppercase()).unwrap_or(&empty);
        let rcpts = vget(rec, "receipts").as_object().cloned().unwrap_or_default();
        if rcpts.is_empty() {
            met = false;
            continue;
        }
        let corr = correlated.contains(mid);
        let rule = get_or(rules, mid, "ack");
        let since = if truthy(vget(rec, "time")) { py_float(&rec["time"]) } else { started };
        // Comment (decision): when only one open wait addresses a recipient, its next message to this session is the answer, so a plain-words reply lifts the block; with two or more open waits on the same recipient the message id is required, so an unrelated message cannot answer the wrong question
        let mut open_to: HashMap<String, i64> = HashMap::new();
        for m2 in &mids {
            if let Some(o) = by_id.get(&m2.to_uppercase()).and_then(|r| vget(r, "receipts").as_object()) {
                for t2 in o.keys() {
                    *open_to.entry(t2.clone()).or_insert(0) += 1;
                }
            }
        }
        // Comment (invariant): a message a redirect moved to another folder is answered from there, over the bus, so its wait also reads the replies that folder sent here
        let per: HashMap<String, Vec<Value>> = rcpts
            .iter()
            .map(|(to, r)| {
                let mut reps = _new_replies_since(me, &[to.clone()], since, if corr && open_to.get(to).copied().unwrap_or(0) > 1 { Some(mid.as_str()) } else { None });
                let moved_ws = vtext(vget(r, "moved_ws"));
                if reps.is_empty() && !moved_ws.is_empty() {
                    reps = _new_peer_replies_since(me, &moved_ws, &[to.clone()], since);
                }
                (to.clone(), reps)
            })
            .collect();
        let any_rep = per.values().any(|v| !v.is_empty());
        let mut items: Vec<(&String, &Value)> = rcpts.iter().collect();
        items.sort_by(|a, b| a.0.cmp(b.0));
        for (to, r) in items {
            let reps = &per[to];
            for m in reps {
                if !replies.contains(m) {
                    replies.push(m.clone());
                }
            }
            let state = get_or(r, "state", "queued");
            let ranked = *MSG_RANK.get(state.as_str()).unwrap_or(&0) >= want;
            // Comment (decision): an uncorrelated @WAIT_MSG keeps its old meaning: any reply from any recipient ends it
            let ok = if !corr {
                ranked || any_rep
            } else if rule == "both" {
                ranked && !reps.is_empty()
            } else if rule == "reply" {
                !reps.is_empty()
            } else {
                ranked || !reps.is_empty()
            };
            met = met && ok;
            rows.push((mid.clone(), to.clone(), state, get_or(r, "note", "")));
        }
    }
    (met, rows, replies)
}

/// How long a message wait lasts when no number is given: no limit in the chat flow, 600 seconds in auto-shell.
pub fn default_wait_secs() -> f64 {
    if agent_mode() { 600.0 } else { f64::INFINITY }
}

/// Auto-shell: a message's automatic wait holds nothing up; it is recorded and the answer wakes the chat through its background @WAIT_MSG inbox. autos are [mid, rule, secs]. -> the automatic waits left to run here.
pub fn expect_replies(me: &str, autos: &[Value]) -> Result<Vec<Value>, String> {
    // Comment (decision): owner 2026-12-15: a chat that sent one question was held about ten minutes on each later script until the answer came (some 40 minutes in all), and BREAK had to be typed at a console no one saw; in auto-shell no one is at a terminal, so the wait waits in the background instead
    let store = load_json(Path::new(&messages_path()), json!({"seq": 0, "msgs": []}));
    let msgs = vget(&store, "msgs").as_array().cloned().unwrap_or_default();
    let mut left = vec![];
    for a in autos {
        let mid = vtext(&a[0]);
        let rule = vtext(&a[1]);
        let Some(rec) = msgs.iter().find(|m| vtext(vget(m, "id")).to_uppercase() == mid.to_uppercase()) else {
            // Comment (decision): a message to a swarm worker or another folder is a peer message (PM-###); found only among local ones, it fell through to a real wait, which held each of the leader's later scripts about 10 minutes (2026-12-23)
            if let Some(prec) = load_json(Path::new(&peer_messages_path()), json!({"msgs": []})).get("msgs").and_then(Value::as_array).and_then(|a| a.iter().find(|m| vtext(vget(m, "id")).to_uppercase() == mid.to_uppercase()).cloned()) {
                let id = vtext(&prec["id"]);
                let started = if truthy(vget(&prec, "time")) { py_float(&prec["time"]) } else { now() };
                _set_session_wait(me, Some(&json!({"mids": [id], "targets": [vtext(vget(&prec, "to_session"))], "target_state": "ack", "session": me, "started_at": started, "peer": true, "rule": rule.clone(), "rules": {id.clone(): rule.clone()}, "to_ws": prec.get("to_ws").cloned().unwrap_or(json!("")), "soft": [id]})), None)?;
                println!("  [REPLY EXPECTED] {id}: not waited for here, and this chat's next scripts run as usual; {} wakes this chat through its background '@WAIT_MSG inbox', so keep one running", if rule == "reply" || rule == "both" { "the reply" } else { "a reply (an acknowledgement settles it too)" });
                continue;
            }
            left.push(a.clone());
            continue;
        };
        let mut targets: Vec<String> = vget(rec, "receipts").as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
        targets.sort();
        let id = vtext(&rec["id"]);
        let started = if truthy(vget(rec, "time")) { py_float(&rec["time"]) } else { now() };
        _set_session_wait(me, Some(&json!({"mids": [id], "targets": targets, "target_state": "ack", "session": me, "started_at": started, "rules": {id.clone(): rule}, "correlated": [id], "soft": [id]})), None)?;
        let deaf: Vec<String> = targets.iter().filter(|t| *t != "*" && *t != me && !inbox_listening(t)).cloned().collect();
        println!("  [REPLY EXPECTED] {id}: not waited for here, and this chat's next scripts run as usual; {} wakes this chat through its background '@WAIT_MSG inbox', so keep one running{}", if rule == "reply" || rule == "both" { "the reply" } else { "a reply (an acknowledgement settles it too)" }, if deaf.is_empty() { String::new() } else { format!("; {} runs no inbox wait, so it reads the message at its own next run (tell the user if that chat is idle)", deaf.join(", ")) });
    }
    Ok(left)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_text() {
        assert_eq!(_format_wait_core(&json!({})), "msgs=(none) | recipients=(any) | target_state=ack or reply_to=");
        let w = json!({"mids": ["M-1", "M-2"], "targets": ["a"], "correlated": ["M-2"], "rules": {"M-2": "reply"}});
        assert_eq!(_format_wait_core(&w), "msgs=M-1, M-2 | recipients=a | rules M-2=reply (ack = an ack or a reply; reply = a reply naming the message; both = an ack and such a reply)");
        let mut p = json!({});
        _queue_auto_wait(&mut p, "M-3", "re M-2 yes", None);
        _queue_auto_wait(&mut p, "M-4", "fyi", Some(("none", None)));
        _queue_auto_wait(&mut p, "M-5", "question?", None);
        _queue_auto_wait(&mut p, "M-6", "note", Some(("ack", Some("30"))));
        _queue_auto_wait(&mut p, "M-7", "re M-2 which branch?", Some(("reply", Some("120"))));
        _queue_auto_wait(&mut p, "M-8", "re M-2 got it", Some(("none", None)));
        assert_eq!(p["auto_waits"], json!([["M-5", "reply", null], ["M-6", "ack", "30"], ["M-7", "reply", "120"]]));
        assert_eq!(wait_plain(&json!({"mids": ["PM-9"], "peer": true, "to_alias": "lead", "rule": "both"})), "for lead to acknowledge and reply to PM-9");
    }
}
