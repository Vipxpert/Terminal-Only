// /llm_harness/rust/crates/harness-core/src/engine/r2/deskwatch.rs
// The swarm windows (--swarm-watch): one worker's scripts, the harness's answers and its host's own output, or every worker's together, as entries for the desk tab's screen. Read-only.

use super::desk::*;
use super::deskcli::{_vt_on, run_new_code};
use super::deskfeed::*;
use super::deskreview::desk_feed_rows;
use super::deskscreen::desk_entry_plain;
use super::desktui::{watch_tui, WatchView};
use super::pyutil::*;
use super::state::*;
use super::stubs::*;
use super::swarm::*;
use super::swarmwatch::*;
use crate::engine::common::*;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::{IsTerminal, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::LazyLock;

static SECS_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+)s").unwrap());

/// How many finished scripts a window takes in at its first look; the entry on top says how many came before.
const WATCH_KEEP: usize = 60;
const LOG_TAIL: u64 = 200_000;
const LOG_LINES: usize = 400;

/// A worker's status line cut to a word and its seconds, for the combined window's status row.
pub fn _watch_short(status: &str) -> String {
    let word = if status.contains("thinking") { "thinking".to_string() } else { status.split(':').next().unwrap_or("").split(' ').next().unwrap_or("").to_string() };
    match SECS_RE.captures(status) {
        Some(m) => format!("{word} {}s", &m[1]),
        None => word,
    }
}

fn hms(t: f64) -> String {
    strftime("%H:%M:%S", &localtime(t))
}

fn mtime(p: &str) -> f64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn history_path(name: &str) -> String {
    join(&[&g(&SHARED_DIR), "swarm", &format!("{name}.history.txt")])
}

enum WatchWhat {
    /// A finished script: {script, output}, coloured as the desk colours a chat's own run.
    Run(Value),
    Text(String),
    Rows(Vec<String>),
}

struct WatchItem {
    key: String,
    at: f64,
    title: String,
    what: WatchWhat,
}

/// What a window knows of one worker: its finished scripts, its state changes and how much of its host's log was read.
pub struct WatchTrack {
    pub name: String,
    seen: HashSet<String>,
    items: Vec<WatchItem>,
    older: usize,
    state: Value,
    log: String,
    logpos: u64,
}

fn feed_entry(key: String, at: f64, cat: &str, title: String, body: Vec<String>, out: Vec<String>, running: bool) -> DeskEntry {
    DeskEntry { key, kind: "run", cat: cat.into(), at, title, body, out, waiting: false, running, queued: false, item: None }
}

impl WatchTrack {
    pub fn new(name: &str) -> Self {
        WatchTrack { name: name.to_string(), seen: HashSet::new(), items: vec![], older: 0, state: Value::Null, log: String::new(), logpos: 0 }
    }

    fn key(&self, what: &str) -> String {
        format!("w:{}:{what}", self.name)
    }

    fn has_runs(&self) -> bool {
        self.items.iter().any(|i| matches!(i.what, WatchWhat::Run(_)))
    }

    /// The record kept when the worker's worktree was removed, once, when none of its scripts were read before. -> whether the window has a record to show.
    fn history(&mut self) -> bool {
        let (p, key) = (history_path(&self.name), self.key("history"));
        if self.has_runs() || self.items.iter().any(|i| i.key == key) {
            return true;
        }
        let Ok(text) = std::fs::read(&p) else { return false };
        let text = String::from_utf8_lossy(&text).into_owned();
        let rows = splitlines(&text).iter().map(|l| paint_line(&format!("  {l}"))).collect();
        self.items.push(WatchItem { key, at: mtime(&p), title: paint(&format!("-- the kept record of {}", self.name), "1;36"), what: WatchWhat::Rows(rows) });
        true
    }

    /// Take in what is new of the worker. -> (its runs folder, its scripts in progress).
    pub fn look(&mut self, w: &Value) -> (String, Value) {
        if vget(w, "state") != &self.state {
            let (first, started) = (self.state.is_null(), vget(w, "started"));
            self.state = vget(w, "state").clone();
            let at = if first && truthy(started) { py_float(started) } else { now() };
            let more = if self.state == "closed" { "; this window stays open as its record" } else { "" };
            self.items.push(WatchItem { key: self.key(&format!("state:{at}")), at, title: paint(&format!("-- {}  {}: {}{more}", hms(at), self.name, py_str(&self.state)), "1;35"), what: WatchWhat::Text(String::new()) });
        }
        let gd = vtext(vget(w, "git_dir"));
        let rd = crate::storage::state_file(&gd, &["runs"]);
        let mut infl = load_json(Path::new(&crate::storage::state_file(&gd, &["inflight.json"])), json!({}));
        if !infl.is_object() {
            infl = json!({});
        }
        let files = std::fs::read_dir(&rd).map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>()).unwrap_or_default();
        let mut fresh: Vec<(f64, String)> = files.into_iter().filter(|f| f.ends_with(".json") && !f.starts_with("side_") && !self.seen.contains(f)).map(|f| (mtime(&join(&[&rd, &f])), f)).collect();
        fresh.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        for (_, f) in fresh.drain(..fresh.len().saturating_sub(WATCH_KEEP)) {
            self.seen.insert(f);
            self.older += 1;
        }
        for (at, f) in fresh {
            let run = load_json(Path::new(&join(&[&rd, &f])), json!({}));
            if !truthy(&run) {
                continue;
            }
            let (k, id) = (vget(&run, "key"), vget(&run, "id"));
            let key = self.key(&if truthy(k) { py_str(k) } else { f.clone() });
            let title = format!("script {}", if truthy(id) { py_str(id) } else { f.clone() });
            self.items.push(WatchItem { key, at, title, what: WatchWhat::Run(json!({"script": vget(&run, "payload"), "output": vget(&run, "output")})) });
            self.seen.insert(f);
        }
        if !Path::new(&rd).is_dir() {
            self.history();
        }
        self.read_log(&vtext(vget(w, "log")), &py_str(vget(w, "host")));
        let over = self.items.len().saturating_sub(4 * WATCH_KEEP);
        self.items.drain(..over);
        self.older += over;
        (rd, infl)
    }

    fn read_log(&mut self, log: &str, host: &str) {
        if log.is_empty() {
            return;
        }
        let len = std::fs::metadata(log).map(|m| if m.is_file() { m.len() } else { 0 }).unwrap_or(0);
        if log != self.log || len < self.logpos {
            (self.log, self.logpos) = (log.to_string(), 0);
        }
        if len <= self.logpos {
            return;
        }
        let mut chunk = vec![];
        if let Ok(mut fh) = std::fs::File::open(log) {
            self.logpos = self.logpos.max(len.saturating_sub(LOG_TAIL));
            let _ = fh.seek(SeekFrom::Start(self.logpos));
            let _ = fh.read_to_end(&mut chunk);
        }
        self.logpos += chunk.len() as u64;
        let more = String::from_utf8_lossy(&chunk).into_owned();
        // Comment (order): output that follows the last output goes on in the same entry, so a host that prints line by line does not fill the window with titles
        if !self.items.last().is_some_and(|i| i.key.contains(":log:")) {
            let at = mtime(log);
            self.items.push(WatchItem { key: self.key(&format!("log:{}", self.logpos)), at, title: format!("{host}'s own output"), what: WatchWhat::Text(String::new()) });
        }
        if let Some(WatchItem { what: WatchWhat::Text(t), .. }) = self.items.last_mut() {
            t.push_str(&more);
            let cut = {
                let lines = splitlines(t);
                (lines.len() > LOG_LINES).then(|| format!("{}\n", lines[lines.len() - LOG_LINES..].join("\n")))
            };
            if let Some(c) = cut {
                *t = c;
            }
        }
    }

    /// The worker's entries for the desk's screen; `lab` names it in each title, for the combined window.
    pub fn entries(&self, infl: &Value, lab: &str, cache: &mut DeskCache) -> Vec<DeskEntry> {
        let mut out = vec![];
        if self.older > 0 {
            out.push(feed_entry(self.key("older"), 0.0, "read", paint(&format!("-- {}: {} older entries are not shown", self.name, self.older), "2"), vec![], vec![], false));
        }
        for i in &self.items {
            let (cat, title, body, answer) = match &i.what {
                WatchWhat::Run(run) => {
                    let (body, answer) = cache.runs.entry(i.key.clone()).or_insert_with(|| {
                        let (body, rows) = desk_feed_rows(run);
                        (body, if rows.is_empty() { rows } else { [vec![paint("  harness answered:", "2")], rows].concat() })
                    });
                    let cat = desk_script_cat(&vtext(vget(run, "script")));
                    let title = paint(&format!("-- {}  {lab}{} {}", hms(i.at), if cat == "change" { "changed files or git in" } else { "ran" }, i.title), "1;36");
                    (cat, title, body.clone(), answer.clone())
                }
                WatchWhat::Text(t) if t.is_empty() => ("read", i.title.clone(), vec![], vec![]),
                WatchWhat::Text(t) => ("read", paint(&format!("-- {}  {lab}{}", hms(i.at), i.title), "1;34"), splitlines(t).iter().map(|l| paint_line(&format!("  {l}"))).collect(), vec![]),
                WatchWhat::Rows(r) => ("read", i.title.clone(), r.clone(), vec![]),
            };
            out.push(feed_entry(i.key.clone(), i.at, cat, title, body, answer, false));
        }
        for (k, v) in infl.as_object().into_iter().flatten() {
            let key = self.key(k);
            if !pid_alive(py_int(vget(v, "pid"))) || self.items.iter().any(|i| i.key == key) {
                continue;
            }
            let (st, payload) = (vget(v, "started"), vtext(vget(v, "payload")));
            let at = if truthy(st) { py_float(st) } else { now() };
            let body = if payload.is_empty() { vec![paint("  (its text shows when it ends)", "2")] } else { desk_script_rows(&payload) };
            out.push(feed_entry(key, at, desk_script_cat(&payload), paint(&format!("-- {}  {lab}RUNNING, its answer comes when it ends ", hms(at)), "1;7;36"), body, vec![], true));
        }
        out
    }
}

/// One swarm window: a named worker, or every worker of the project when the name is empty.
pub struct SwarmWatch {
    name: String,
    once: bool,
    tracks: Vec<WatchTrack>,
    t0: f64,
    last: Option<(f64, WatchView)>,
}

impl SwarmWatch {
    pub fn new(name: &str, once: bool) -> Self {
        SwarmWatch { name: name.to_string(), once, tracks: vec![], t0: now(), last: None }
    }

    /// What the window shows now; the workers' folders are read once a second at most.
    pub fn look(&mut self, cache: &mut DeskCache) -> WatchView {
        if let Some((t, v)) = &self.last {
            if now() - t < 1.0 {
                return v.clone();
            }
        }
        let mut roster = load_json(Path::new(&swarm_path()), json!({}));
        if !roster.is_object() {
            roster = json!({});
        }
        let view = self.view(&roster, cache);
        self.last = Some((now(), view.clone()));
        view
    }

    fn view(&mut self, roster: &Value, cache: &mut DeskCache) -> WatchView {
        let one = !self.name.is_empty();
        let names: Vec<String> = if one {
            vec![self.name.clone()]
        } else {
            let mut l: Vec<(f64, String)> = roster.as_object().into_iter().flatten().filter_map(|(n, w)| {
                let started = vget(w, "started");
                let at = if truthy(started) { py_float(started) } else { 0.0 };
                (self.once || matches!(vget(w, "state").as_str(), Some("running" | "paused")) || at >= self.t0).then(|| (at, n.clone()))
            }).collect();
            l.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            l.into_iter().map(|x| x.1).collect()
        };
        for n in names {
            if !self.tracks.iter().any(|t| t.name == n) {
                self.tracks.push(WatchTrack::new(&n));
            }
        }
        let (mut entries, mut states) = (vec![], vec![]);
        for t in self.tracks.iter_mut() {
            let lab = if one { String::new() } else { format!("[{}] ", t.name) };
            let (infl, status) = match roster.get(&t.name) {
                Some(w) => {
                    let (rd, infl) = t.look(w);
                    let s = swarm_watch_status(w, &rd, &infl);
                    (infl, s)
                }
                None if t.history() => (json!({}), "closed and removed; this window stays open as its record".to_string()),
                None if swarm_watch_waits(&history_path(&t.name), self.once, self.t0, None) => (json!({}), format!("waiting for worker {} to start", t.name)),
                None => (json!({}), format!("No worker named {} on this project's swarm roster.", t.name)),
            };
            entries.extend(t.entries(&infl, &lab, cache));
            states.push(if one { status } else { format!("{}: {}", t.name, _watch_short(&status)) });
        }
        entries.sort_by(|a, b| (a.running, a.at).partial_cmp(&(b.running, b.at)).unwrap_or(std::cmp::Ordering::Equal));
        let status = format!("[{}] {}", hms(now()), if states.is_empty() { "no worker open yet".to_string() } else { states.join(" | ") });
        let (head, aim) = match roster.get(&self.name).filter(|_| one) {
            Some(w) => {
                let aim = vget(w, "aim");
                (format!(" SWARM WORKER {} | {} | leader {} | branch {} ", self.name, py_str(vget(w, "host")), py_str(vget(w, "leader")), py_str(vget(w, "branch"))),
                 format!("aim: {} | read-only: closing this window does not stop the worker", if truthy(aim) { py_str(aim) } else { "(not recorded)".into() }))
            }
            None if one => (format!(" SWARM WORKER {} ", self.name), "read-only".to_string()),
            None => (format!(" SWARM: ALL WORKERS of this project ({} followed) ", self.tracks.len()), "read-only: each title names its [worker], and every worker also has a window of its own".to_string()),
        };
        WatchView { head, aim, status, entries }
    }
}

/// --workspace <leader's project> --swarm-watch [<worker>] [--once]: the window that follows one worker, or every worker when none is named; --once, or no terminal, prints it as text and ends.
// Comment (decision): owner 2026-12-23: these windows had a screen of their own, with no colours, no scrolling, no views and no copy; they now show their entries on the desk tab's screen, so whatever that one learns they have too
pub fn swarm_watch_cli() {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let i = args.iter().position(|a| a == "--swarm-watch").unwrap_or(0);
    let name = args.get(i + 1).filter(|a| !a.starts_with("--")).cloned().unwrap_or_default();
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() {
        println!("usage: harness.py --workspace <leader's project> --swarm-watch [<worker>] [--once] | {err}");
        return;
    }
    let once = args.iter().any(|a| a == "--once") || !std::io::stdout().is_terminal() || !std::io::stdin().is_terminal();
    let mut watch = SwarmWatch::new(&name, once);
    if once {
        let v = watch.look(&mut DeskCache::default());
        println!("{}", v.head);
        for e in &v.entries {
            println!("\n{}", desk_entry_plain(e));
        }
        println!("  {}", v.status);
        return;
    }
    // Comment (constraint): the leader's chat starts this window, and with its host's variables a copy or an install asked for here would be refused as a chat's
    for k in DESK_AGENT_ENV {
        std::env::remove_var(k);
    }
    if cfg!(windows) {
        _vt_on();
    }
    let _ = save_json(Path::new(&_watch_pid_path(Some(&name))), &json!({"pid": std::process::id()}));
    let title = if name.is_empty() { "swarm: all workers".to_string() } else { format!("swarm worker {name}") };
    let cwd = std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    if watch_tui(&title, &cwd, &mut |c| watch.look(c), None, None) == "restart" {
        let (rc, _) = run_new_code(&args, &mut |m| println!("{m}"));
        std::process::exit(rc as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_is_cut_to_a_word_and_its_seconds() {
        assert_eq!(_watch_short("thinking 12s (x)"), "thinking 12s");
        assert_eq!(_watch_short("idle: nothing"), "idle");
        assert_eq!(_watch_short("working 5s: S-12"), "working 5s");
    }
}
