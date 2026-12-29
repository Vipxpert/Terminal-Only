// /llm_harness/rust/crates/harness-core/src/engine/r2/advisors.rs
// harness.py 7560-7759: advisor territories and session-tree links, the @WAIT_MSG inbox listener, and the contract files.

use super::desk::*;
use super::pyutil::*;
use super::scopes::*;
use super::sessions::*;
use super::state::*;
use super::stubs::*;
use crate::engine::common::*;
use serde_json::{json, Value};
use std::path::Path;

/// The globs a session advises; [] for an advisor of the whole project.
pub fn advisor_territory(rec: &Value) -> Vec<String> {
    match vget(rec, "territory") {
        Value::Array(a) => a.iter().map(vstr).collect(),
        _ => vec![],
    }
}

/// Whether two territories can share a file, by their fixed folder parts alone; one nesting in the other counts.
pub fn territory_overlap(a: &[String], b: &[String]) -> bool {
    for x in a {
        for y in b {
            let p = literal_base(&scope_item(x).0);
            let q = literal_base(&scope_item(y).0);
            if p.is_empty() || q.is_empty() || p == q || p.starts_with(&format!("{q}/")) || q.starts_with(&format!("{p}/")) {
                return true;
            }
        }
    }
    false
}

/// How session <to> is linked to <me> on the session tree, '' when it is not.
pub fn tree_link(reg: &Value, me: &str, to: &str) -> String {
    // Comment (decision): owner 2026-12-15: one shared protocol, not a new channel: a split session asks its parent, a parent answers its splits, an advisor and the sessions it advises talk; every other message still goes through the user
    let b = vget(reg, to);
    if !b.is_object() || to.is_empty() || to == me {
        return String::new();
    }
    let a = vget(reg, me);
    if vget(a, "created_by").as_str() == Some(to) {
        return "it split this session off".into();
    }
    if vget(b, "created_by").as_str() == Some(me) {
        return "this session split it off".into();
    }
    if advisor_for(reg, me).as_deref() == Some(to) {
        return "it advises this session's files".into();
    }
    if advisor_for(reg, to).as_deref() == Some(me) {
        return "this session advises its files".into();
    }
    String::new()
}

pub const INBOX_WAIT_S: f64 = 86400.0;

/// The beat file of session <me>'s running @WAIT_MSG inbox, beside the session registry.
pub fn inbox_listener_path(me: &str) -> String {
    listener_path_in(&dirname(&sessions_path()), me)
}

fn listener_path_in(state: &str, me: &str) -> String {
    let safe = regex::Regex::new(r"[^A-Za-z0-9_.-]").unwrap().replace_all(me, "_").into_owned();
    join(&[state, "listeners", &(safe + ".json")])
}

/// Whether a @WAIT_MSG inbox runs for session <me> now (its beat is under 30s old).
pub fn inbox_listening(me: &str) -> bool {
    listening_in(&dirname(&sessions_path()), me)
}

/// The same for a session whose records are in the state folder `state`, of any checkout or project.
pub fn listening_in(state: &str, me: &str) -> bool {
    let rec = load_json(Path::new(&listener_path_in(state, me)), json!({}));
    now() - py_float(vget(&rec, "at")) < 30.0
}

fn beat(beat_path: &str) {
    makedirs(&dirname(beat_path));
    let _ = save_json(Path::new(beat_path), &json!({"at": now(), "pid": std::process::id()}));
}

/// The file that says session <me>'s inbox wait also ends on a clean keep ('@WAIT_MSG inbox | desk'); it is there while such a wait runs.
fn inbox_desk_path(me: &str) -> String {
    inbox_listener_path(me) + ".desk"
}

/// Whether any key the user presses for session <me> wakes it now.
pub fn inbox_wakes_on_desk(me: &str) -> bool {
    inbox_listening(me) && isfile(&inbox_desk_path(me))
}

pub fn wait_inbox(me: &str, secs: f64) {
    wait_inbox_for(me, secs, false);
}

/// @WAIT_MSG inbox [| desk] [| <sec>]: ends as soon as a message to this session is waiting, so a chat that started it in the background is woken by its end; with desk, any answer in the desk tab ends it too.
// Comment (decision): owner 2026-12-28, after a chat asked for a c on a review and ended its turn: "You ask me if I want to press c but didn't put a listener and wait for my manual input?"; a clean keep still wakes no chat that did not ask for the key (2026-12-16), so the chat that asks says so with desk
pub fn wait_inbox_for(me: &str, secs: f64, desk: bool) {
    INBOX_WAITED.store(true, std::sync::atomic::Ordering::SeqCst);
    // Comment (decision): owner 2026-12-15: a message should wake the other chat when it is an auto-shell chat too; the only wake a host offers an idle chat is the end of a background command, so the inbox wait beats while it runs, and a sender and the footer (LISTEN) can tell a chat that can be woken from one that cannot
    let deadline = now() + secs;
    let (mut checked, mut gone) = (0.0f64, false);
    // Comment (decision): owner 2026-12-15: a wait's own condition (an ack, a done, a reply naming the message) should wake the chat too, not only a new message, since an ack or done changes a receipt and sends no message; every 2 seconds the inbox wait looks whether one of this session's message waits is met
    let (mut met_checked, mut met): (f64, Vec<String>) = (0.0, vec![]);
    // Comment (constraint): the background listener kept ending with no message: while another chat replaces sessions.json a read can fail past its retries and give {}, which looked like this session had ended; a session counts as ended only when a registry that did load lacks it on two checks in a row
    let mut absent_before = false;
    // Comment (decision): owner 2026-12-15 & 2026-12-16: a desk run (.done.json), a user terminal run (--trust, --trust review, user script in user_runs.json) or a user terminal message (user_messages.json) for this session wakes the inbox wait so the user never has to report it manually
    let started = now();
    let (mut ran, mut user_ran, mut user_said): (Vec<String>, Vec<String>, Vec<String>) = (vec![], vec![], vec![]);
    let mut answered: Vec<String> = vec![];
    let host = host_session_id();
    let beat_path = inbox_listener_path(me);
    let desk_path = inbox_desk_path(me);
    if desk {
        makedirs(&dirname(&desk_path));
        let _ = std::fs::write(&desk_path, "");
    }
    // Comment (decision): owner 2026-12-15: a chat started a second listener while the first still ran, and each later woke it for the same event; a listener that finds a live one for its session ends at once (still inside the chat's turn, so its end wakes nothing) and leaves no WOKE reason
    let rec = load_json(Path::new(&beat_path), json!({}));
    let pid = py_int(vget(&rec, "pid"));
    if inbox_listening(me) && truthy(vget(&rec, "pid")) && pid != std::process::id() as i64 && pid_alive(pid) {
        println!("\n=== INBOX: a listener already runs for {} (process {}), so this one ends at once; that one wakes the chat{} ===", me, vstr(&rec["pid"]), if desk { ", now also on any key in the desk tab" } else { "" });
        return;
    }
    if !desk {
        let _ = std::fs::remove_file(&desk_path);
    }
    beat(&beat_path);
    let here_norm = _norm_ws(&std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default());
    let mut waiting: Vec<Value>;
    loop {
        let store = load_json(Path::new(&messages_path()), json!({"seq": 0, "msgs": []}));
        waiting = vget(&store, "msgs")
            .as_array()
            .map(|a| a.iter().filter(|m| vget(vget(vget(m, "receipts"), me), "state").as_str() == Some("queued")).cloned().collect())
            .unwrap_or_default();
        // Comment (decision): cross-worktree redirected messages and peer messages land in peer_messages.json, not workspace messages.json; poll queued peer messages for (here_norm, me) so @WAIT_MSG inbox wakes immediately on redirected replies
        if isfile(&peer_messages_path()) {
            let pstore = load_json(Path::new(&peer_messages_path()), json!({"seq": 0, "msgs": []}));
            waiting.extend(queued_peer_messages(&pstore, &here_norm, me));
        }
        // Comment (decision): owner 2026-12-22: a copy of a question another group member answers asks for nothing, so it waits for this chat's next run instead of waking it
        waiting.retain(|m| !vtext(vget(m, "text")).starts_with(crate::engine::r3::groups::GROUP_COPY));
        if now() - checked > 10.0 {
            let reg_now = load_json(Path::new(&sessions_path()), json!({}));
            let absent = truthy(&reg_now) && !has(&reg_now, me);
            checked = now();
            gone = absent && absent_before;
            absent_before = absent;
            beat(&beat_path);
            // Comment (decision): Rust-only, not in harness.py (PM-043, from the user): a leader waiting in its inbox looks after its swarm workers here, so a worker whose run ended silently, was compacted or hit a usage limit posts to this inbox (or is resumed) and the wait wakes
            crate::engine::r3::swarm_sweep_ended(me);
        }
        if now() - met_checked > 2.0 {
            met_checked = now();
            let any_key = isfile(&desk_path);
            // Comment (order): a key pressed after the chat's last run and before this wait began is still news to the chat; 'seen' leaves out what a footer already showed
            let ran_since = if any_key && !host.is_empty() { started - 3600.0 } else { started };
            let reg = load_json(Path::new(&sessions_path()), json!({}));
            let w = vget(vget(&reg, me), "waiting_msg").clone();
            met = vec![];
            if !truthy(vget(&w, "peer")) {
                for m in vget(&w, "mids").as_array().cloned().unwrap_or_default() {
                    let mut w1 = if w.is_object() { w.clone() } else { json!({}) };
                    w1["mids"] = json!([m.clone()]);
                    if _wait_status(&w1, me).0 {
                        met.push(vstr(&m));
                    }
                }
            }
            let (ddir, pre) = (desk_dir(), format!("{}.", desk_name(me)));
            if let Ok(rd) = std::fs::read_dir(&ddir) {
                for ent in rd.flatten() {
                    let f = ent.file_name().to_string_lossy().into_owned();
                    let p = join(&[&ddir, &f]);
                    let mtime = std::fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64()).unwrap_or(0.0);
                    if f.starts_with(&pre) && f.ends_with(".done.json") && mtime > started {
                        let d = load_json(Path::new(&p), Value::Null);
                        if d.is_object() && vget(&d, "state").as_str() == Some("ran") && py_float(vget(&d, "at")) > started {
                            let out_lines: Vec<String> = vget(&d, "output").as_array().map(|a| a.iter().map(vstr).collect()).unwrap_or_default();
                            // Comment (decision): owner 2026-12-16: a clean k/c/p keep in --trust review needs no LLM reaction; waking an idle chat just to say "merged" burns a full context turn
                            let is_clean_keep = out_lines.iter().any(|l| l.starts_with("KEPT:")) && !out_lines.iter().any(|l| l.contains("[FAILED]"));
                            if any_key || !is_clean_keep {
                                // Comment (decision): leader PM-482: the chat woken by a desk run (an install) is told how it ended and its last lines, so it need not spend a script to learn whether it installed
                                let exit = vget(&d, "exit").as_i64().unwrap_or(0);
                                let tail: Vec<&str> = out_lines.iter().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
                                let tail = tail[tail.len().saturating_sub(3)..].join(" / ");
                                let how = if exit == 0 { "exit 0".to_string() } else { format!("FAILED, exit {exit}") };
                                ran.push(format!("{} ({how}{})", &f[pre.len()..f.len() - ".done.json".len()], if tail.is_empty() { String::new() } else { format!("; last lines: {}", cprefix(&tail, 300)) }));
                            }
                        }
                    }
                }
            }
            answered = super::team::team_answers(me);
            let ur = load_json(Path::new(&user_runs_path()), json!({}));
            let mut keys = vec![trust_key()];
            let alt = normcase(&abspath("."));
            if !keys.contains(&alt) {
                keys.push(alt);
            }
            for k in &keys {
                for r in vget(&ur, k).as_array().cloned().unwrap_or_default() {
                    let seen: Vec<String> = vget(&r, "seen").as_array().map(|a| a.iter().map(vstr).collect()).unwrap_or_default();
                    if !(r.is_object() && py_float(vget(&r, "at")) > ran_since && (host.is_empty() || !seen.contains(&host))) {
                        continue;
                    }
                    let rsess = vget(&r, "session");
                    let what = if truthy(vget(&r, "what")) { vstr(&r["what"]) } else { "a terminal command".to_string() };
                    // Comment (decision): owner 2026-12-16: never wake session <me> on another session's terminal script (session=None generic script) or on a clean k/c/p --trust review keep
                    if rsess.as_str() == Some(me) {
                        if !any_key && what.contains("--trust review") && ["answered with k", "answered with c", "answered with p"].iter().any(|a| what.contains(a)) {
                            continue;
                        }
                        user_ran.push(what);
                    } else if rsess.is_null() && [format!("--trust {me}"), format!("--session-role {me}"), "--grant".into(), "--release".into(), "--unbrake".into()].iter().any(|t| what.contains(t.as_str())) {
                        user_ran.push(what);
                    }
                }
            }
            let um = load_json(Path::new(&user_messages_path()), json!({}));
            for m in vget(&um, &trust_key()).as_array().cloned().unwrap_or_default() {
                let seen: Vec<String> = vget(&m, "seen").as_array().map(|a| a.iter().map(vstr).collect()).unwrap_or_default();
                if m.is_object() && vget(&m, "session").as_str() == Some(me) && py_float(vget(&m, "at")) > started && (host.is_empty() || !seen.contains(&host)) {
                    user_said.push(cprefix(&vtext(vget(&m, "text")).split_whitespace().collect::<Vec<_>>().join(" "), 80).to_string());
                }
            }
        }
        if !waiting.is_empty() || gone || !met.is_empty() || !ran.is_empty() || !user_ran.is_empty() || !user_said.is_empty() || !answered.is_empty() || now() >= deadline {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    let _ = std::fs::remove_file(&beat_path);
    let _ = std::fs::remove_file(&desk_path);
    let why = if gone && waiting.is_empty() {
        format!("session {me} has ended, so the wait stops")
    } else if !answered.is_empty() && waiting.is_empty() {
        "the user answered this chat's team proposal, so the wait ends; the answer is in this chat's next run's footer".to_string()
    } else if !ran.is_empty() && waiting.is_empty() {
        format!("the user ran this chat's script {} at the desk, so the wait ends; its output is in this chat's next run's footer", ran.join(", "))
    } else if !user_ran.is_empty() && waiting.is_empty() {
        format!("the user ran {} at their terminal, so the wait ends; its output is in this chat's next run's footer", user_ran.iter().take(3).cloned().collect::<Vec<_>>().join(", "))
    } else if !user_said.is_empty() && waiting.is_empty() {
        format!("the user sent a terminal message to {me}, so the wait ends; it is in this chat's next run's footer")
    } else if !met.is_empty() && waiting.is_empty() {
        format!("the wait on {} is met (its own condition: an ack, a done or a reply), so the wait ends; this chat's next run settles it", met.join(", "))
    } else if !waiting.is_empty() {
        let mut froms: Vec<String> = waiting.iter().map(|m| {
            let f = vtext(vget(m, "from"));
            let f = if f.is_empty() { vtext(vget(m, "from_session")) } else { f };
            if f.is_empty() { "?".to_string() } else { f }
        }).collect();
        froms.sort();
        froms.dedup();
        format!("{} message(s) for {} from {}: delivered in this run's footer below", waiting.len(), me, froms.join(", "))
    } else {
        format!("no message for {} within {}s: send @WAIT_MSG inbox again, in the background, to keep listening", me, fmt_g(secs))
    };
    println!("\n=== INBOX: {why} ===");
    // Comment (decision): owner 2026-12-15: a chat woken by its background listener is told only "completed" by its host, and its hooks keep it from reading the background output, so it spent a script finding out why it woke; the reason is kept and the next run's footer says it once
    let _ = std::fs::write(inbox_woke_path(me), format!("{} {}", strftime("%H:%M:%S", &localtime(now())), why));
}

/// Whether this run is itself an inbox wait. Its output stays in the background, where the chat cannot read it, so it leaves the WOKE line to the chat's next run.
pub static INBOX_WAITED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn inbox_woke_path(me: &str) -> String {
    join(&[&g(&SHARED_DIR), &format!("inbox_woke_{}.txt", desk_name(me))])
}

/// Why session <me>'s last @WAIT_MSG inbox ended, once: the text is removed as it is read. -> the text or ''.
pub fn inbox_woke_take(me: &str) -> String {
    let p = inbox_woke_path(me);
    let Ok(text) = std::fs::read_to_string(&p) else { return String::new() };
    if std::fs::remove_file(&p).is_err() {
        return String::new();
    }
    text.trim().to_string()
}

/// The advisor of session <me>'s work: itself when it is a contract-owning advisor, else the one whose territory covers its files (the narrowest), else the one with no territory, else None.
pub fn advisor_for(reg: &Value, me: &str) -> Option<String> {
    // Comment (decision): owner 2026-12-15 & 2026-12-16: advisors may split the project into territories (a BA for the game UI, another for the API), so a worker is pointed at the advisor of the files it holds, not at whichever advisor was registered first; watch-only advisors (pm, qa) read without owning territory or routing workers
    let mut advs: Vec<(String, Vec<String>)> = vec![];
    if let Some(o) = reg.as_object() {
        for (n, r) in o {
            if r.is_object() && (truthy(vget(r, "role")) || truthy(vget(r, "roles"))) && session_owns_advisor_scope(r, None, None) {
                advs.push((n.clone(), advisor_territory(r)));
            }
        }
    }
    if advs.iter().any(|(n, _)| n == me) {
        return Some(me.to_string());
    }
    let held = held_paths(vget(reg, me));
    let mut best: Option<(&String, usize)> = None;
    for (n, t) in &advs {
        if !t.is_empty() && !held.is_empty() && !scope_overlap(&held, t).is_empty() {
            let k = t.iter().map(|x| clen(&scope_item(x).0)).max().unwrap_or(0);
            if best.map(|(_, bk)| k > bk).unwrap_or(true) {
                best = Some((n, k));
            }
        }
    }
    if let Some((n, _)) = best {
        return Some(n.clone());
    }
    advs.iter().find(|(_, t)| t.is_empty()).map(|(n, _)| n.clone())
}

pub const CONTRACT_STANDING_CAP: usize = 800;

/// (delivery file, standing file): a delivery contract lives beside the session registry on this machine; a standing one lives in the project memory git carries.
pub fn contract_files() -> (String, String) {
    (join(&[&dirname(&sessions_path()), "contracts.json"]), join(&[&g(&WORKSPACE_NOTES_DIR), "contracts.json"]))
}

/// The contracts still open: every standing one, and each delivery one whose opening session still exists.
pub fn contracts_open(cs: &Value, reg: &Value) -> Value {
    let mut out = serde_json::Map::new();
    if let Some(o) = cs.as_object() {
        for (k, c) in o {
            if c.is_object() && (vget(c, "kind").as_str() == Some("standing") || vget(reg, &vtext(vget(c, "opener"))).is_object()) {
                out.insert(k.clone(), c.clone());
            }
        }
    }
    Value::Object(out)
}

/// {id: contract} from both contract files, the closed delivery contracts left out.
pub fn load_contracts(reg: Option<&Value>) -> Value {
    let (d, s) = contract_files();
    let mut out = serde_json::Map::new();
    let paths = if abspath(&d) == abspath(&s) { vec![d] } else { vec![d, s] };
    for p in paths {
        if let Value::Object(o) = load_json(Path::new(&p), json!({})) {
            out.extend(o);
        }
    }
    let regv = match reg {
        Some(r) => r.clone(),
        None => load_json(Path::new(&sessions_path()), json!({})),
    };
    contracts_open(&Value::Object(out), &regv)
}

pub fn save_contracts(cs: &Value) {
    let (d, s) = contract_files();
    if abspath(&d) == abspath(&s) {
        let _ = save_json(Path::new(&d), cs);
        return;
    }
    let pick = |standing: bool| {
        let mut m = serde_json::Map::new();
        if let Some(o) = cs.as_object() {
            for (k, c) in o {
                if (vget(c, "kind").as_str() == Some("standing")) == standing {
                    m.insert(k.clone(), c.clone());
                }
            }
        }
        m
    };
    for (path, part) in [(d, pick(false)), (s, pick(true))] {
        if !part.is_empty() || isfile(&path) {
            let _ = save_json(Path::new(&path), &Value::Object(part));
        }
    }
}

/// C### from a counter kept beside the registry, so a closed contract's id is never given again.
pub fn next_contract_id(cs: &Value) -> String {
    let seq = join(&[&dirname(&sessions_path()), "contracts_seq.json"]);
    let got = load_json(Path::new(&seq), json!({}));
    let mut n = if got.is_object() { py_int(vget(&got, "n")) } else { 0 };
    if let Some(o) = cs.as_object() {
        for k in o.keys() {
            let tail: String = k.chars().skip(1).collect();
            if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit()) {
                n = n.max(tail.parse().unwrap_or(0));
            }
        }
    }
    n += 1;
    let _ = save_json(Path::new(&seq), &json!({"n": n}));
    format!("C{n:03}")
}

/// The files a session holds: its scope and the work handed to it.
pub fn held_paths(rec: &Value) -> Vec<String> {
    let mut out: Vec<String> = vget(vget(rec, "scope"), "paths").as_array().map(|a| a.iter().map(vstr).collect()).unwrap_or_default();
    if let Some(inh) = vget(rec, "inherited").as_array() {
        for d in inh {
            if d.is_object() {
                if let Some(ps) = vget(d, "paths").as_array() {
                    out.extend(ps.iter().map(vstr));
                }
            }
        }
    }
    out
}

/// Queued peer/redirected messages in peer_messages.json addressed to (here_norm, me).
pub fn queued_peer_messages(pstore: &Value, here_norm: &str, me: &str) -> Vec<Value> {
    vget(pstore, "msgs")
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|m| {
                    _norm_ws(&vtext(vget(m, "to_ws"))) == here_norm
                        && vtext(vget(m, "to_session")).eq_ignore_ascii_case(me)
                        && vget(vget(m, "receipt"), "state").as_str() == Some("queued")
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queued_peer_messages_matches_only_queued_for_workspace_and_session() {
        let ws = _norm_ws("D:/Work/Web/project/llm_harness");
        let pstore = json!({
            "msgs": [
                {"id": "PM-1", "to_ws": "D:/Work/Web/project/llm_harness", "to_session": "rust-infra", "from_session": "cli-redesign", "receipt": {"state": "queued"}},
                {"id": "PM-2", "to_ws": "D:/Work/Web/project/llm_harness", "to_session": "RUST-INFRA", "from_session": "cli-redesign", "receipt": {"state": "delivered"}},
                {"id": "PM-3", "to_ws": "D:/Work/Web/project/other", "to_session": "rust-infra", "from_session": "cli-redesign", "receipt": {"state": "queued"}},
                {"id": "PM-4", "to_ws": "D:/Work/Web/project/llm_harness", "to_session": "other-sess", "from_session": "cli-redesign", "receipt": {"state": "queued"}}
            ]
        });
        let got = queued_peer_messages(&pstore, &ws, "rust-infra");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0]["id"], "PM-1");
    }

    #[test]
    fn fmt_g_like_python() {
        assert_eq!(fmt_g(600.0), "600");
        assert_eq!(fmt_g(86400.0), "86400");
        assert_eq!(fmt_g(2.5), "2.5");
        assert_eq!(fmt_g(1234567.0), "1.23457e+06");
        assert_eq!(fmt_g(0.0001), "0.0001");
        assert_eq!(fmt_g(0.00001), "1e-05");
    }

    #[test]
    fn held_paths_and_territory() {
        let rec = json!({"scope": {"paths": ["a.rs"]}, "inherited": [{"paths": ["b.rs"]}, 3], "territory": ["docs/**"]});
        assert_eq!(held_paths(&rec), vec!["a.rs", "b.rs"]);
        assert_eq!(advisor_territory(&rec), vec!["docs/**"]);
        assert!(advisor_territory(&json!({})).is_empty());
    }

    #[test]
    fn contracts_open_keeps_standing_and_live_delivery() {
        let cs = json!({"C001": {"kind": "standing"}, "C002": {"opener": "w1"}, "C003": {"opener": "gone"}, "C004": 5});
        let open = contracts_open(&cs, &json!({"w1": {}}));
        let keys: Vec<&String> = open.as_object().unwrap().keys().collect();
        assert_eq!(keys, vec!["C001", "C002"]);
    }
}
