// /llm_harness/rust/crates/harness-core/src/engine/r3/swarmext.rs
// RUST-ONLY EXTENSION (not in harness.py; PM-043 and PM-048 from the user, 2026-12-20): what happens when a swarm worker's run ends without a done or blocked report.
// (1) the leader's inbox gets '[WORKER ENDED] <name>: <reason from its log tail>' so its @WAIT_MSG wakes;
// (2) a run a host usage limit stopped is resumed when the limit resets (a reset time in the host's text, agy usage --json, or a retry every 15 minutes), and the leader is woken then.
// Comment (decision): PM-048: in all five hosts a compaction does not end a run, so a run that ended right after a compaction is an ended run like any other (the earlier compaction case is gone)
// swarm_sweep_ended(leader) does both; r2's wait_inbox calls it every 10 s, and a leader's main run may call it too.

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

// Comment (constraint): host behaviour relayed by the user from ChatGPT, 2026-12-20, unverified on this machine:
// Comment (constraint): CLAUDE CODE: claude -p exits 1 on a limit; --output-format json gives is_error true, api_error_status 429, result = the text. Texts: "You've hit your session limit · resets 3:45pm", the same with "5-hour limit", "weekly limit", "Opus limit"; the reset is local time, as "3:45pm", "Mon 12:00am" or "Nov 13, 9:56am". Resume: claude -p "<prompt>" --resume <id>. Hooks: StopFailure (matcher rate_limit), SessionEnd, PreCompact/PostCompact.
// Comment (constraint): CODEX: "You've hit your usage limit ... try again at <time>" (or "for <limit name>. Switch to another model now, or try again at <time>"), the time as "3:15 PM" or "Oct 6th, 2026 3:15 PM", or "try again later" with no time; the exit code is not reliable; codex exec --json has {"type":"turn.failed","error":{"message":...}} and {"type":"error","message":...}; the id comes from the thread.started event; resume: codex exec resume <id> "<prompt>".
// Comment (constraint): GEMINI CLI: no fixed limit text; exit 1 on API errors (53 is the turn cap, not a quota); stream-json ends with {"type":"result","status":"error","error":{"type","message"}}; resume: gemini --resume <id> -p "<prompt>".
// Comment (constraint): ANTIGRAVITY agy: no fixed text, a non-zero exit, json status and error fields; the reset time comes from agy usage --json; resume: agy -p "<prompt>" --conversation <id>.
// Comment (constraint): OPENCODE: "Free usage limit reached.", "Workspace usage limit reached.", "You've reached the spend limit for this model.", "OpenCode Go <name> usage limit reached.", "ChatGPT usage limit reached."; usually no reset time; the exit code is unreliable and a headless run can hang (--standalone avoids one known hang); resume: opencode run --session <id> "<prompt>".
// Comment (decision): PM-048: the json error fields are read first and the text second; a reset time is parsed only when the text has one; agy is asked agy usage --json; otherwise the worker is retried every 15 minutes

/// Usage-limit texts per host: a row's <when> group, when it matches, holds the reset time as the host wrote it.
pub const USAGE_LIMIT_PATTERNS: &[(&str, &str)] = &[
    ("claude-code", r"(?i)You['\x{2019}]ve hit your (?:session|5-hour|weekly|opus) limit\s*\x{00B7}\s*resets\s+(?P<when>[^\n(]+)"),
    ("codex", r"(?im)You['\x{2019}]ve hit your usage limit[^\n]*?try again (?:at\s+(?P<when>[^\n]+)|later)"),
    ("opencode", r"(?i)Free usage limit reached\.|Workspace usage limit reached\.|You['\x{2019}]ve reached the spend limit for this model\.|OpenCode Go [^\n]+? usage limit reached\.|ChatGPT usage limit reached\."),
];

/// A json error message that reads as a quota or rate limit (Gemini CLI and agy have no fixed limit text).
pub static QUOTA_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)quota|rate.?limit|resource.?exhausted|usage limit|\b429\b").unwrap());

/// How long a limit with no reset time waits before the worker is tried again.
pub const LIMIT_RETRY_S: f64 = 900.0;

pub const SWARM_LIMIT_RESUME_PROMPT: &str = "Your host's usage limit stopped your last run; it has reset now. Send a harness script as session {name} (for example @LIST_DIR /) to read any messages, then go on with your task where you stopped, and report back with @MESSAGE {leader} | ... | wait none.";

/// How a worker's run ended, read from its log tail.
#[derive(Debug, Clone, PartialEq)]
pub enum RunEnd {
    /// The host's usage limit; the epoch time the worker is resumed at; the matched text.
    Limit(f64, String),
    /// Anything else, with the last log line as the reason.
    Ended(String),
}

/// Days since 1970-01-01 of a calendar date (proleptic Gregorian).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// The epoch time of a local calendar time, with the UTC offset in force at now_t.
// Comment (workaround): std has no mktime; the offset at now_t stands in, which can be an hour off across a DST change before the reset
fn local_epoch(now_t: f64, y: i64, mo: i64, d: i64, h: i64, mi: i64) -> f64 {
    let lt = localtime(now_t);
    let local_now = days_from_civil(lt.year as i64, lt.mon as i64, lt.mday as i64) * 86400 + (lt.hour * 3600 + lt.min * 60 + lt.sec) as i64;
    let off = local_now - now_t.floor() as i64;
    (days_from_civil(y, mo, d) * 86400 + h * 3600 + mi * 60 - off) as f64
}

/// When a reset written as the hosts write it ("3:45pm", "Mon 12:00am", "Nov 13, 9:56am", "3:15 PM", "Oct 6th, 2026 3:15 PM") falls, as an epoch time after now_t, with a minute of slack; None when the text holds no time.
pub fn parse_reset(when: &str, now_t: f64) -> Option<f64> {
    static RX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^\s*(?:(?P<wd>mon|tue|wed|thu|fri|sat|sun)[a-z]*\.?,?\s+)?(?:(?P<mon>jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\.?\s+(?P<day>\d{1,2})(?:st|nd|rd|th)?,?\s+(?:(?P<year>\d{4}),?\s+)?)?(?P<h>\d{1,2})(?::(?P<m>\d{2}))?\s*(?P<ap>am|pm)\b").unwrap()
    });
    let c = RX.captures(when)?;
    let num = |k: &str| c.name(k).and_then(|m| m.as_str().parse::<i64>().ok());
    let mut h = num("h")? % 12;
    if c["ap"].eq_ignore_ascii_case("pm") {
        h += 12;
    }
    let mi = num("m").unwrap_or(0);
    let lt = localtime(now_t);
    let (y0, m0, d0) = (lt.year as i64, lt.mon as i64, lt.mday as i64);
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let at = if let Some(mon) = c.name("mon") {
        let mo = MONTHS.iter().position(|m| mon.as_str().to_lowercase().starts_with(m))? as i64 + 1;
        let day = num("day")?;
        match num("year") {
            Some(y) => local_epoch(now_t, y, mo, day, h, mi),
            None => {
                let t = local_epoch(now_t, y0, mo, day, h, mi);
                if t < now_t - 86400.0 { local_epoch(now_t, y0 + 1, mo, day, h, mi) } else { t }
            }
        }
    } else if let Some(wd) = c.name("wd") {
        const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
        let want = DAYS.iter().position(|d| wd.as_str().to_lowercase().starts_with(d))? as i64;
        let ahead = (want - lt.wday as i64).rem_euclid(7);
        let t = local_epoch(now_t, y0, m0, d0, h, mi) + (ahead * 86400) as f64;
        if t <= now_t { t + 7.0 * 86400.0 } else { t }
    } else {
        let t = local_epoch(now_t, y0, m0, d0, h, mi);
        if t <= now_t { t + 86400.0 } else { t }
    };
    Some(at + 60.0)
}

/// The last error a host wrote as json in the log tail: (its message, whether it said 429).
pub fn json_error(tail: &str) -> Option<(String, bool)> {
    let mut found = None;
    for line in tail.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else { continue };
        if !v.is_object() {
            continue;
        }
        let msg_of = |e: &Value| if e.is_object() { [vtext(vget(e, "type")), vtext(vget(e, "message"))].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(": ") } else { vtext(e) };
        if truthy(vget(&v, "is_error")) {
            found = Some((vtext(vget(&v, "result")), py_int(vget(&v, "api_error_status")) == 429));
        } else if v["type"] == "turn.failed" {
            found = Some((vtext(vget(vget(&v, "error"), "message")), false));
        } else if v["type"] == "error" {
            found = Some((vtext(vget(&v, "message")), false));
        } else if v["status"] == "error" {
            found = Some((msg_of(vget(&v, "error")), false));
        }
    }
    found
}

/// agy's own reset time: the first number named like a reset in agy usage --json, as an epoch time (milliseconds read as such), plus a minute of slack.
// TODO(PM-048): agy usage --json's field names are not known yet; this reads any number under a key containing "reset" and falls back to the 15-minute retry
pub fn agy_usage_reset(now_t: f64) -> Option<f64> {
    let mut c = std::process::Command::new(host_cli_path("agy")?);
    c.args(["usage", "--json"]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let (st, out) = run_timeout(&mut c, 30.0)?;
    if !st.success() {
        return None;
    }
    let v: Value = serde_json::from_slice(&out).ok()?;
    fn find(v: &Value) -> Option<f64> {
        match v {
            Value::Object(o) => o.iter().find_map(|(k, x)| if k.to_lowercase().contains("reset") { x.as_f64() } else { None }).or_else(|| o.values().find_map(find)),
            Value::Array(a) => a.iter().find_map(find),
            _ => None,
        }
    }
    let t = find(&v)?;
    let t = if t > 1e12 { t / 1000.0 } else { t };
    if t > now_t { Some(t + 60.0) } else { None }
}

fn rows_for(host: &str) -> Vec<&'static str> {
    let known = USAGE_LIMIT_PATTERNS.iter().any(|(h, _)| *h == host);
    USAGE_LIMIT_PATTERNS.iter().filter(|(h, _)| !known || *h == host).map(|(_, r)| *r).collect()
}

/// How a worker's run ended, from the tail of its log: the json error fields first, then the host's limit texts.
pub fn classify_run_end(host: &str, tail: &str, now_t: f64) -> RunEnd {
    let jerr = json_error(tail);
    let text = jerr.as_ref().map(|(m, _)| m.clone()).filter(|m| !m.is_empty()).unwrap_or_else(|| tail.to_string());
    let retry = || if host == "antigravity" { agy_usage_reset(now_t).unwrap_or(now_t + LIMIT_RETRY_S) } else { now_t + LIMIT_RETRY_S };
    for rx in rows_for(host) {
        let Ok(re) = Regex::new(rx) else { continue };
        if let Some(c) = re.captures_iter(&text).last() {
            let at = c.name("when").and_then(|w| parse_reset(w.as_str(), now_t)).unwrap_or_else(retry);
            return RunEnd::Limit(at, c[0].trim().to_string());
        }
    }
    if let Some((m, is429)) = &jerr {
        if *is429 || QUOTA_RE.is_match(m) {
            return RunEnd::Limit(retry(), m.clone());
        }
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

/// One worker whose run has ended (state running, process gone): post or schedule, once per run. -> what was done.
pub fn swarm_run_end(name: &str) -> Option<String> {
    let mut roster = load_json(Path::new(&swarm_path()), json!({}));
    let w = vget(&roster, name).clone();
    let pid = py_int(vget(&w, "pid"));
    if w["state"] != "running" || pid_alive(pid) || (truthy(vget(&w, "end_noticed")) && py_int(&w["end_noticed"]) == pid) || truthy(vget(&w, "resume_at")) {
        return None;
    }
    roster[name]["end_noticed"] = json!(pid);
    let out = match classify_run_end(&vtext(vget(&w, "host")), &log_tail_raw(&w, 40), now()) {
        RunEnd::Limit(at, text) => {
            roster[name]["resume_at"] = json!(at);
            let _ = save_json(Path::new(&swarm_path()), &roster);
            let other = if swarm_model_problem(&vtext(vget(&w, "host")), "a/b").is_none() { format!("; to go on now on another model: '@BRAKE {name} | model <model>'") } else { String::new() };
            post_to_leader(name, &w, &format!("[WORKER ENDED] {name}: its host's usage limit stopped it (\"{}\"); the harness resumes it at {} and tells you then{other}", cprefix(&text, 160), strftime("%Y-%m-%d %H:%M", &localtime(at))));
            "limit"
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

/// Workers of this leader whose usage limit has reset (or whose retry time came): resumed, and the leader told.
pub fn swarm_resume_due(me: &str) -> Vec<String> {
    let mut roster = load_json(Path::new(&swarm_path()), json!({}));
    let due: Vec<String> = roster.as_object().map(|o| o.iter().filter(|(_, w)| w["leader"] == me && w["state"] == "running" && truthy(vget(w, "resume_at")) && py_float(&w["resume_at"]) <= now()).map(|(n, _)| n.clone()).collect()).unwrap_or_default();
    if due.is_empty() {
        return due;
    }
    // Comment (decision): PM-265: held like any wake while this leader's folder lacks upstream commits; resume_at stays, so the first sweep after the pull resumes it, and the leader is told once; this runs in @WAIT_MSG's 10-second sweep too, long after the script's early look, so it asks git afresh (its fetch is rate-limited)
    if let Some(st) = crate::engine::r1::footer_git::upstream_fresh() {
        let fresh: Vec<String> = due.iter().filter(|n| !truthy(vget(&roster[n.as_str()], "limit_held"))).cloned().collect();
        for n in &fresh {
            roster[n.as_str()]["limit_held"] = json!(true);
            let w = roster[n.as_str()].clone();
            post_to_leader(n, &w, super::split::held_line(n, "its host's usage limit reset, but it is not resumed until this folder has them", &st).trim_start());
        }
        if !fresh.is_empty() {
            let _ = save_json(Path::new(&swarm_path()), &roster);
        }
        return vec![];
    }
    for n in &due {
        roster[n.as_str()].as_object_mut().map(|o| { o.remove("resume_at"); o.remove("limit_held") });
    }
    if !due.is_empty() {
        let _ = save_json(Path::new(&swarm_path()), &roster);
    }
    for n in &due {
        let w = roster[n.as_str()].clone();
        let ok = swarm_wake(me, n, Some(&fill(SWARM_LIMIT_RESUME_PROMPT, n, me)), true);
        post_to_leader(n, &w, &format!("[WORKER RESUMED] {n}: its host's usage limit reset{}", if ok { ", so the harness resumed it" } else { ", but it could not be resumed (see the harness output)" }));
    }
    due
}

/// RUST-ONLY: the leader's look after its swarm workers (PM-043, PM-048): ended runs and usage limits.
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

    const NOW: f64 = 1_700_000_000.0;

    fn at_of(r: RunEnd) -> f64 {
        match r {
            RunEnd::Limit(at, _) => at,
            o => panic!("{o:?}"),
        }
    }

    fn hm(at: f64) -> (i32, i32) {
        let t = localtime(at - 60.0);
        (t.hour, t.min)
    }

    #[test]
    fn claude_forms() {
        for kind in ["session", "5-hour", "weekly", "Opus"] {
            let at = at_of(classify_run_end("claude-code", &format!("x\nYou've hit your {kind} limit \u{00B7} resets 3:45pm\n"), NOW));
            assert!(at > NOW && at <= NOW + 86400.0 + 60.0);
            assert_eq!(hm(at), (15, 45));
        }
        let at = at_of(classify_run_end("claude-code", "You\u{2019}ve hit your weekly limit \u{00B7} resets Mon 12:00am", NOW));
        let t = localtime(at - 60.0);
        assert_eq!((t.wday, t.hour, t.min), (0, 0, 0));
        assert!(at > NOW && at <= NOW + 7.0 * 86400.0 + 60.0);
        let at = at_of(classify_run_end("claude-code", "You've hit your Opus limit \u{00B7} resets Nov 13, 9:56am", NOW));
        let t = localtime(at - 60.0);
        assert_eq!((t.mon, t.mday, t.hour, t.min), (11, 13, 9, 56));
        assert!(at > NOW - 86400.0);
        let j = r#"{"type":"result","is_error":true,"api_error_status":429,"result":"You've hit your session limit · resets 3:45pm"}"#;
        assert_eq!(hm(at_of(classify_run_end("claude-code", j, NOW))), (15, 45));
        let j = r#"{"type":"result","is_error":true,"api_error_status":429,"result":"something else"}"#;
        assert_eq!(at_of(classify_run_end("claude-code", j, NOW)), NOW + LIMIT_RETRY_S);
    }

    #[test]
    fn codex_forms() {
        assert_eq!(hm(at_of(classify_run_end("codex", "You've hit your usage limit. Upgrade or try again at 3:15 PM.", NOW))), (15, 15));
        let at = at_of(classify_run_end("codex", "You\u{2019}ve hit your usage limit for GPT-5. Switch to another model now, or try again at Oct 6th, 2026 3:15 PM.", NOW));
        let t = localtime(at - 60.0);
        assert_eq!((t.year, t.mon, t.mday, t.hour, t.min), (2026, 10, 6, 15, 15));
        assert_eq!(at_of(classify_run_end("codex", "You've hit your usage limit. Please try again later.", NOW)), NOW + LIMIT_RETRY_S);
        let j = r#"{"type":"turn.failed","error":{"message":"You've hit your usage limit. try again at 3:15 PM"}}"#;
        assert_eq!(hm(at_of(classify_run_end("codex", j, NOW))), (15, 15));
        let j = r#"{"type":"error","message":"stream disconnected"}"#;
        assert!(matches!(classify_run_end("codex", j, NOW), RunEnd::Ended(_)));
    }

    #[test]
    fn other_hosts() {
        assert_eq!(at_of(classify_run_end("opencode", "OpenCode Go Pro usage limit reached.", NOW)), NOW + LIMIT_RETRY_S);
        assert_eq!(at_of(classify_run_end("opencode", "Free usage limit reached.", NOW)), NOW + LIMIT_RETRY_S);
        let j = r#"{"type":"result","status":"error","error":{"type":"ApiError","message":"Quota exceeded for metric"}}"#;
        assert_eq!(at_of(classify_run_end("gemini", j, NOW)), NOW + LIMIT_RETRY_S);
        assert!(matches!(classify_run_end("gemini", r#"{"type":"result","status":"error","error":{"type":"x","message":"bad request"}}"#, NOW), RunEnd::Ended(_)));
        assert_eq!(classify_run_end("x", "Compacting conversation...\nbye", NOW), RunEnd::Ended("its run ended; last log line: bye".into()));
        assert_eq!(classify_run_end("x", "", NOW), RunEnd::Ended("its run ended and its log is empty".into()));
        assert!(parse_reset("soon", NOW).is_none());
        assert!(is_final_report("r3 done") && !is_final_report("halfway"));
    }
}
