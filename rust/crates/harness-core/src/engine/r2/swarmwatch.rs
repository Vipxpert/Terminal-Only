// /llm_harness/rust/crates/harness-core/src/engine/r2/swarmwatch.rs
// harness.py 9698-9769: a worker's kept history, its status and pace lines, and the combined watcher window.

use super::pyutil::*;
use super::state::*;
use super::swarm::*;
use crate::engine::common::*;
use serde_json::{json, Value};
use std::path::Path;

fn or_empty(v: &Value) -> String {
    if truthy(v) { py_str(v) } else { String::new() }
}

fn listdir_sorted(d: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(d).map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    v.sort();
    v
}

fn mtime(p: &str) -> f64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// w.get(a) or w.get(b) or fallback, as a float.
fn first_time(w: &Value, fallback: f64) -> f64 {
    for k in ["resumed", "started"] {
        let v = vget(w, k);
        if truthy(v) {
            return py_float(v);
        }
    }
    fallback
}

/// Every script a worker sent with the harness's answer, then its host's own output: what swarm_tidy keeps in <name>.history.txt.
pub fn swarm_history_text(w: &Value) -> String {
    let rd = crate::storage::state_file(&or_empty(vget(w, "git_dir")), &["runs"]);
    let mut parts = vec![];
    if isdir(&rd) {
        for f in listdir_sorted(&rd) {
            if f.ends_with(".json") && !f.starts_with("side_") {
                let p = join(&[&rd, &f]);
                let run = load_json(Path::new(&p), json!({}));
                if truthy(&run) {
                    parts.push(swarm_run_text(&p, &run, false));
                }
            }
        }
    }
    let log = vget(w, "log");
    if truthy(log) && isfile(&py_str(log)) {
        if let Ok(b) = std::fs::read(py_str(log)) {
            parts.push(format!("\n--- {}'s own output ---\n{}", py_str(vget(w, "host")), _watch_pad(&String::from_utf8_lossy(&b))));
        }
    }
    format!("Swarm worker {} ({}, branch {}), kept when its worktree was removed on {}\n{}\n", or_empty(vget(w, "name")), py_str(vget(w, "host")), py_str(vget(w, "branch")), strftime("%Y-%m-%d %H:%M", &localtime(now())), parts.join("\n"))
}

/// One short line on what a worker is doing now: running a script, thinking between scripts, idle once its run ended, or paused.
pub fn swarm_watch_status(w: &Value, rd: &str, inflight: &Value) -> String {
    let t = now();
    if let Some(st @ ("paused" | "closed")) = vget(w, "state").as_str() {
        return format!("{st} by its leader");
    }
    let live: Vec<&Value> = inflight.as_object().map(|o| o.values().filter(|v| pid_alive(py_int(vget(v, "pid")))).collect()).unwrap_or_default();
    if !live.is_empty() {
        let first = live.iter().map(|v| { let s = vget(v, "started"); if truthy(s) { py_float(s) } else { t } }).fold(f64::INFINITY, f64::min);
        return format!("working: a harness script has run for {}s", (t - first) as i64);
    }
    let marks: Vec<f64> = if isdir(rd) { listdir_sorted(rd).iter().map(|f| mtime(&join(&[rd, f]))).collect() } else { vec![] };
    let ago = t - marks.iter().cloned().chain([first_time(w, t)]).fold(f64::NEG_INFINITY, f64::max);
    if pid_alive(py_int(vget(w, "pid"))) {
        return format!("working: thinking, last activity {}s ago", ago as i64);
    }
    format!("idle: its run ended; waits for a leader message ({}s)", ago as i64)
}

/// A leader's line on one worker: what it does now and how long its scripts take, so a slow worker is not taken for a stuck one.
pub fn swarm_pace_line(w: &Value, now_t: Option<f64>) -> String {
    // Comment (workaround): antigravity trial 2026-12-13 (swarm_smoke_w12): over SSHFS each worker script took 45 to 56 s and the whole task about 4.5 minutes; the leader saw no new script for 3 minutes, called the worker stuck and stopped checking, though it reported a minute later
    let t = now_t.unwrap_or_else(now);
    let gd = or_empty(vget(w, "git_dir"));
    let rd = crate::storage::state_file(&gd, &["runs"]);
    let infl = { let v = load_json(Path::new(&crate::storage::state_file(&gd, &["inflight.json"])), json!({})); if truthy(&v) { v } else { json!({}) } };
    let mut marks: Vec<f64> = if isdir(&rd) { listdir_sorted(&rd).iter().filter(|f| f.ends_with(".json") && !f.starts_with("side_")).map(|f| mtime(&join(&[&rd, f]))).collect() } else { vec![] };
    marks.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let status = swarm_watch_status(w, &rd, &infl);
    let begun = first_time(w, marks.first().cloned().unwrap_or(t));
    // Comment (decision): backlog 2026-12-13: a leader's @PING listed a worker whose loop process had exited as active and told the leader to keep waiting; when a real pid (>0) is dead and no script is inflight, mark it ended instead
    let pid = py_int(vget(w, "pid"));
    let live_infl = infl.as_object().map(|o| o.values().any(|v| pid_alive(py_int(vget(v, "pid"))))).unwrap_or(false);
    if pid > 0 && !live_infl && !pid_alive(pid) && vget(w, "state").as_str() == Some("running") {
        return match marks.last() {
            None => format!("ended (loop process {} stopped); no script finished ({}s after start)", pid, (t - begun) as i64),
            Some(last) => format!("ended (loop process {} stopped); {} script(s) finished, the last {}s ago (send @MESSAGE to wake or @SESSION_END to close)", pid, marks.len(), (t - last) as i64),
        };
    }
    let Some(last) = marks.last().cloned() else {
        return format!("{}; no script finished yet, {}s after it started (a first script, the handshake, can take a minute or more)", status, (t - begun) as i64);
    };
    let each = f64::max(1.0, (last - begun) / marks.len() as f64);
    format!("{}; {} script(s) finished, about {}s each including its thinking, the last {}s ago: before calling it stuck, wait at least {}s with no new script", status, marks.len(), each as i64, (t - last) as i64, f64::max(120.0, 3.0 * each) as i64)
}

/// When a worker last finished a script, and that script's id: the newest run record in its own worktree, where its runs are kept (the same records @PING reads).
// Comment (decision): leader PM-467: a leader's OTHER SESSIONS said 'last S-8560, 3h ago' for a worker that @PING showed active seconds ago, since a worker records its runs in its own worktree and the leader's registry only knows when it last reported
pub fn worker_last_run(w: &Value) -> Option<(f64, String)> {
    let rd = join(&[&or_empty(vget(w, "git_dir")), "llm_harness", "runs"]);
    if !isdir(&rd) {
        return None;
    }
    listdir_sorted(&rd)
        .into_iter()
        .filter(|f| f.ends_with(".json") && !f.starts_with("side_"))
        // Comment (invariant): a run record is named <script number, six digits>_<key>.json (opsexpand find_run); its letters are not in the name, so the id is S-<number>, as '@MORE runs' names it
        .map(|f| (mtime(&join(&[&rd, &f])), f.split('_').next().and_then(|n| n.parse::<i64>().ok()).map_or(String::new(), |n| format!("S-{n}"))))
        .fold(None, |best: Option<(f64, String)>, cur| match best {
            Some(b) if b.0 >= cur.0 => Some(b),
            _ => Some(cur),
        })
}

/// The combined watcher window, opened once two or more workers are open; one per project, reused while it runs.
pub fn swarm_watch_all_open(roster: &Value) -> Option<Launch> {
    // Comment (decision): the owner asked for one window that combines every worker's watch once there are two or more (2026-12-09)
    if !cfg!(windows) || std::env::var("LLM_HARNESS_SWARM_WATCH").map(|v| v == "0").unwrap_or(false) {
        return None;
    }
    let open = roster.as_object().map(|o| o.values().filter(|w| matches!(vget(w, "state").as_str(), Some("running" | "paused"))).count()).unwrap_or(0);
    if open < 2 {
        return None;
    }
    let rec = load_json(Path::new(&_watch_pid_path(Some(""))), json!({}));
    let pid = vget(&rec, "pid");
    if truthy(pid) && pid_alive(py_int(pid)) {
        return Some(Launch::Pid(py_int(pid) as u32));
    }
    _watch_spawn(Some(""), &abspath("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pace_and_status() {
        let w = json!({"state": "paused"});
        assert_eq!(swarm_watch_status(&w, "/no/dir", &json!({})), "paused by its leader");
        let w = json!({"state": "running", "started": 100.0, "git_dir": "/no/dir"});
        // Comment: swarm_watch_status reads the real clock (as Python's does), so only the pace part depends on now_t
        let line = swarm_pace_line(&w, Some(160.0));
        assert!(line.starts_with("idle: its run ended; waits for a leader message ("));
        assert!(line.ends_with("; no script finished yet, 60s after it started (a first script, the handshake, can take a minute or more)"));
    }
}
