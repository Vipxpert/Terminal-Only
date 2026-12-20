// /port-r2/rust/crates/harness-core/src/engine/r3/swarmext.rs
// RUST-ONLY EXTENSION (not in harness.py; PM-043 from the user, 2026-12-20): what happens when a swarm worker's run ends without a done or blocked report.
// (1) the leader's inbox gets '[WORKER ENDED] <name>: <reason from its log tail>' so its @WAIT_MSG wakes;
// (2) a run ended by a host compaction is resumed on its host session by itself;
// (3) a run ended by a host usage limit is resumed when the limit resets (parsed from the log), and the leader is woken then.
// swarm_sweep_ended(leader) does all three; r2's wait_inbox calls it every 10 s, and a leader's main run may call it too.

use super::peermsg::*;
use super::split::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::LazyLock;

/// Usage-limit texts per host ("*" = any host): each regex has either h / m / ap groups (a clock time the limit resets at) or rh / rm groups (hours / minutes until it resets).
// TODO(PM-043): the hosts' exact limit texts are not known yet; add each host's real wording here as (host, regex) when a worker log shows one (claude-code, codex, antigravity, opencode). These generic forms are guesses.
pub const USAGE_LIMIT_PATTERNS: &[(&str, &str)] = &[
    ("*", r"(?i)(?:usage|rate|session) limit[^\n]*?\breset(?:s)?\b[^\n]*?\b(?:at\s+)?(?P<h>\d{1,2})(?::(?P<m>\d{2}))?\s*(?P<ap>am|pm)\b"),
    ("*", r"(?i)(?:usage|rate|session) limit[^\n]*?\b(?:try again|resets?)\s+in\s+(?:(?P<rh>\d+)\s*h(?:ours?|rs?)?)?\s*(?:(?P<rm>\d+)\s*m(?:in(?:utes?)?)?)?"),
];

/// Texts that show a host compacted the conversation and ended the run, per host.
// TODO(PM-043): guessed wording; replace with the hosts' real compaction lines when a worker log shows one.
pub const COMPACTION_MARKERS: &[(&str, &str)] = &[
    ("*", r"(?i)\b(?:compacting|compacted|auto-compact(?:ing|ed)?)\b[^\n]*\b(?:conversation|context)\b"),
    ("*", r"(?i)\bcontext (?:window|limit) (?:exceeded|reached)\b"),
];

pub const SWARM_COMPACT_RESUME_PROMPT: &str = "Your host compacted your conversation and your run ended. Send a harness script as session {name} (for example @LIST_DIR /) to get the standing rules and your messages again, then go on with your task where you stopped, and report back with @MESSAGE {leader} | ... | wait none.";
pub const SWARM_LIMIT_RESUME_PROMPT: &str = "Your host's usage limit stopped your last run; it has reset now. Send a harness script as session {name} (for example @LIST_DIR /) to read any messages, then go on with your task where you stopped, and report back with @MESSAGE {leader} | ... | wait none.";

/// How a worker's run ended, read from its log tail.
#[derive(Debug, Clone, PartialEq)]
pub enum RunEnd {
    /// The host's usage limit, which resets at this epoch time; the matched text.
    Limit(f64, String),
    Compacted,
    /// Anything else, with the last log line as the reason.
    Ended(String),
}

fn host_rows<'a>(table: &'a [(&'a str, &'a str)], host: &str) -> impl Iterator<Item = &'a str> + 'a {
    let host = host.to_string();
    table.iter().filter(move |(h, _)| *h == "*" || *h == host).map(|(_, r)| *r)
}

/// When a limit reset named in text falls, as an epoch time after now_t; None when no row matches.
pub fn limit_reset_at(host: &str, text: &str, now_t: f64) -> Option<(f64, String)> {
    for rx in host_rows(USAGE_LIMIT_PATTERNS, host) {
        let Ok(re) = Regex::new(rx) else { continue };
        let Some(c) = re.captures_iter(text).last() else { continue };
        let num = |k: &str| c.name(k).and_then(|m| m.as_str().parse::<f64>().ok());
        let matched = c[0].to_string();
        if let Some(h) = num("h") {
            let mut h = h % 12.0;
            if c.name("ap").map(|m| m.as_str().eq_ignore_ascii_case("pm")).unwrap_or(false) {
                h += 12.0;
            }
            let lt = localtime(now_t);
            let cur = (lt.hour * 3600 + lt.min * 60 + lt.sec) as f64;
            let mut delta = h * 3600.0 + num("m").unwrap_or(0.0) * 60.0 - cur;
            if delta <= 0.0 {
                delta += 86400.0;
            }
            // a minute of slack, so the resume lands after the reset
            return Some((now_t + delta + 60.0, matched));
        }
        let (rh, rm) = (num("rh"), num("rm"));
        if rh.is_some() || rm.is_some() {
            return Some((now_t + rh.unwrap_or(0.0) * 3600.0 + rm.unwrap_or(0.0) * 60.0 + 60.0, matched));
        }
    }
    None
}

/// How a worker's run ended, from the tail of its log.
pub fn classify_run_end(host: &str, tail: &str, now_t: f64) -> RunEnd {
    if let Some((t, m)) = limit_reset_at(host, tail, now_t) {
        return RunEnd::Limit(t, m);
    }
    if host_rows(COMPACTION_MARKERS, host).any(|rx| Regex::new(rx).map(|r| r.is_match(tail)).unwrap_or(false)) {
        return RunEnd::Compacted;
    }
    let last = tail.lines().rev().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or("");
    RunEnd::Ended(if last.is_empty() { "its run ended and its log is empty".into() } else { format!("its run ended; last log line: {}", cprefix(last, 300)) })
}

/// A message that reports the task done or blocked.
pub fn is_final_report(text: &str) -> bool {
    static RX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(?:done|finished|complete[d]?|blocked|stuck|cannot continue|range done)\b").unwrap());
    RX.is_match(text)
}

fn log_tail_raw(w: &Value, n: usize) -> String {
    let Ok(b) = std::fs::read(vtext(vget(w, "log"))) else { return String::new() };
    let t = String::from_utf8_lossy(&b);
    let lines: Vec<&str> = t.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// The worker's last message to its leader on the peer bus, or None.
pub fn last_report_to_leader(name: &str, w: &Value) -> Option<String> {
    let leader = vtext(vget(w, "leader")).to_lowercase();
    let lws = super::peers::_norm_ws(&vtext(vget(w, "leader_ws")));
    let store = load_json(Path::new(&super::peers::peer_messages_path()), json!({"msgs": []}));
    let mut mine: Vec<Value> = vget(&store, "msgs").as_array().cloned().unwrap_or_default().into_iter().filter(|m| vtext(vget(m, "from_session")).to_lowercase() == name.to_lowercase() && vtext(vget(m, "to_session")).to_lowercase() == leader && super::peers::_norm_ws(&vtext(vget(m, "to_ws"))) == lws).collect();
    mine.sort_by(|a, b| py_float(vget(a, "time")).partial_cmp(&py_float(vget(b, "time"))).unwrap_or(std::cmp::Ordering::Equal));
    mine.last().map(|m| vtext(vget(m, "text")))
}

/// Posts text from the worker to its leader's inbox (the peer bus), so the leader's @WAIT_MSG wakes.
pub fn post_to_leader(name: &str, w: &Value, text: &str) {
    let _ = record_peer_message(&vtext(vget(w, "worktree")), name, &vtext(vget(w, "leader_ws")), "swarm", &vtext(vget(w, "leader")), text, None);
}

fn fill(t: &str, name: &str, leader: &str) -> String {
    t.replace("{name}", name).replace("{leader}", leader)
}

/// One worker whose run has ended (state running, process gone): post, resume or schedule, once per run. -> what was done, for tests and logs.
pub fn swarm_run_end(name: &str) -> Option<String> {
    let mut roster = load_json(Path::new(&swarm_path()), json!({}));
    let w = vget(&roster, name).clone();
    let pid = py_int(vget(&w, "pid"));
    if w["state"] != "running" || pid_alive(pid) || (truthy(vget(&w, "end_noticed")) && py_int(&w["end_noticed"]) == pid) || truthy(vget(&w, "resume_at")) {
        return None;
    }
    let leader = vtext(vget(&w, "leader"));
    roster[name]["end_noticed"] = json!(pid);
    let host = vtext(vget(&w, "host"));
    let out = match classify_run_end(&host, &log_tail_raw(&w, 40), now()) {
        RunEnd::Limit(at, text) => {
            roster[name]["resume_at"] = json!(at);
            let _ = save_json(Path::new(&swarm_path()), &roster);
            post_to_leader(name, &w, &format!("[WORKER ENDED] {name}: its host's usage limit stopped it (\"{}\"); the harness resumes it at {} and tells you then", cprefix(&text, 160), strftime("%Y-%m-%d %H:%M", &localtime(at))));
            "limit"
        }
        RunEnd::Compacted => {
            let _ = save_json(Path::new(&swarm_path()), &roster);
            if swarm_wake(&leader, name, Some(&fill(SWARM_COMPACT_RESUME_PROMPT, name, &leader))) {
                "compacted, resumed"
            } else {
                post_to_leader(name, &w, &format!("[WORKER ENDED] {name}: its host compacted its conversation and ended the run, and it could not be resumed (see the lines above in the harness output)"));
                "compacted, not resumed"
            }
        }
        RunEnd::Ended(reason) => {
            let _ = save_json(Path::new(&swarm_path()), &roster);
            if last_report_to_leader(name, &w).map(|t| is_final_report(&t)).unwrap_or(false) {
                "reported"
            } else {
                post_to_leader(name, &w, &format!("[WORKER ENDED] {name}: {reason}"));
                "ended"
            }
        }
    };
    Some(out.to_string())
}

/// Workers of this leader whose usage limit has reset: resumed, and the leader told.
pub fn swarm_resume_due(me: &str) -> Vec<String> {
    let mut roster = load_json(Path::new(&swarm_path()), json!({}));
    let due: Vec<String> = roster.as_object().map(|o| o.iter().filter(|(_, w)| w["leader"] == me && w["state"] == "running" && truthy(vget(w, "resume_at")) && py_float(&w["resume_at"]) <= now()).map(|(n, _)| n.clone()).collect()).unwrap_or_default();
    for n in &due {
        roster[n.as_str()].as_object_mut().map(|o| o.remove("resume_at"));
    }
    if !due.is_empty() {
        let _ = save_json(Path::new(&swarm_path()), &roster);
    }
    for n in &due {
        let w = roster[n.as_str()].clone();
        let ok = swarm_wake(me, n, Some(&fill(SWARM_LIMIT_RESUME_PROMPT, n, me)));
        post_to_leader(n, &w, &format!("[WORKER RESUMED] {n}: its host's usage limit reset{}", if ok { ", so the harness resumed it" } else { ", but it could not be resumed (see the harness output)" }));
    }
    due
}

/// RUST-ONLY: the leader's look after its swarm workers (PM-043): ended runs, compactions and usage limits.
pub fn swarm_sweep_ended(me: &str) {
    if me.is_empty() {
        return;
    }
    let roster = load_json(Path::new(&swarm_path()), json!({}));
    let mine: Vec<String> = roster.as_object().map(|o| o.iter().filter(|(_, w)| w["leader"] == me && w["state"] == "running").map(|(n, _)| n.clone()).collect()).unwrap_or_default();
    for n in mine {
        swarm_run_end(&n);
    }
    swarm_resume_due(me);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_end_classes() {
        let t0 = 1_000_000.0;
        match classify_run_end("claude-code", "x\nClaude usage limit reached. Try again in 2h 30m\n", t0) {
            RunEnd::Limit(at, _) => assert_eq!(at, t0 + 9000.0 + 60.0),
            o => panic!("{o:?}"),
        }
        match classify_run_end("codex", "Rate limit hit; resets at 5pm", t0) {
            RunEnd::Limit(at, _) => assert!(at > t0 && at <= t0 + 86400.0 + 60.0),
            o => panic!("{o:?}"),
        }
        assert_eq!(classify_run_end("claude-code", "Compacting conversation...\n", t0), RunEnd::Compacted);
        assert_eq!(classify_run_end("x", "a\nbye  \n\n", t0), RunEnd::Ended("its run ended; last log line: bye".into()));
        assert_eq!(classify_run_end("x", "", t0), RunEnd::Ended("its run ended and its log is empty".into()));
        assert!(is_final_report("r3 done, stubs left: ...") && is_final_report("BLOCKED on r4") && !is_final_report("status: halfway"));
    }
}
