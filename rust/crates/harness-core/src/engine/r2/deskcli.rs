// /llm_harness/rust/crates/harness-core/src/engine/r2/deskcli.rs
// harness.py 12873-13038 and 13078-13262: the desk tab's entry point (--desk), and the swarm watcher window (--swarm-watch) with its pinned label and status row and what it has shown of each worker.

use super::deskact::*;
use super::deskguard::*;
use super::deskopen::*;
use super::deskproxy::*;
use super::desktui::*;
use super::deskview::*;
use super::desk::*;
use super::pyutil::*;
use super::state::*;
use super::stubs::*;
use super::swarm::*;
use super::swarmwatch::*;
use crate::engine::common::*;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{IsTerminal, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::LazyLock;

#[cfg(windows)]
mod win {
    #[link(name = "kernel32")]
    extern "system" {
        pub fn GetStdHandle(n: u32) -> isize;
        pub fn GetConsoleMode(h: isize, m: *mut u32) -> i32;
        pub fn SetConsoleMode(h: isize, m: u32) -> i32;
        pub fn SetConsoleTitleW(t: *const u16) -> i32;
    }
}

fn sleep_s(s: f64) {
    std::thread::sleep(std::time::Duration::from_secs_f64(s));
}

/// User side, opened by the harness: harness.py --workspace <folder> --desk <session>, the desk tab of one chat. It shows each script the chat sends that changes files or git and runs it as the user on y.
pub fn desk_cli() {
    // Comment (decision): the owner found the pasted hand-over scripts of untrusted auto-shell hard to read with no colour (2026-12-10) and asked for a terminal tab per chat that shows them and takes a key instead; the tab is the user's, so it drops the host's agent variables, which would make the harness refuse its own questions
    for k in DESK_AGENT_ENV {
        std::env::remove_var(k);
    }
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let i = args.iter().position(|a| a == "--desk").unwrap_or(0);
    let session = args.get(i + 1).filter(|a| !a.starts_with("--")).cloned().unwrap_or_default();
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() || session.is_empty() {
        println!("usage: harness.py --workspace <project folder> --desk <session>{}", if err.is_empty() { String::new() } else { format!(" | {err}") });
        return;
    }
    // Comment (workaround): Python's os.system("") is a known way to switch a Windows console to VT processing; _vt_on does that directly
    if cfg!(windows) {
        _vt_on();
    }
    let parent = std::env::var("LLM_HARNESS_DESK_PARENT").unwrap_or_default();
    let mut rec = load_json(Path::new(&desk_tab_path(&session)), json!({}));
    if !rec.is_object() {
        rec = json!({});
    }
    let pid = std::process::id() as i64;
    if truthy(vget(&rec, "pid")) && py_int(vget(&rec, "pid")) != pid && py_str(vget(&rec, "pid")) != parent && desk_tab_alive(&rec) {
        println!("the desk tab of chat {} is already open (process {}); this one closes.", session, py_str(vget(&rec, "pid")));
        sleep_s(3.0);
        return;
    }
    makedirs(&desk_dir());
    for (k, v) in [("pid", json!(pid)), ("at", json!(now())), ("code", desk_code_stamp()), ("beat", json!(now()))] {
        rec[k] = v;
    }
    let _ = save_json(Path::new(&desk_tab_path(&session)), &rec);
    desk_beat(session.clone());
    desk_proxy_worker(session.clone());
    desk_exit_log(&session, &format!("started{}", if parent.is_empty() { String::new() } else { format!(" as the restart of process {parent}") }));
    desk_watch_close(&session);
    if std::io::stdout().is_terminal() && std::io::stdin().is_terminal() && std::env::var("LLM_HARNESS_DESK_PLAIN").as_deref() != Ok("1") {
        let cwd = std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        // Comment (workaround): Python's `except Exception` around the view is a caught panic here; its message stands in for the traceback's last line
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            desk_offer_pygments();
            desk_tui(&session, &cwd, None, None)
        }));
        let outcome = match run {
            Ok(o) => o,
            Err(e) => {
                let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "panic".into());
                desk_exit_log(&session, &format!("error: {msg}"));
                desk_crash_show(&session, &msg, true);
                std::process::exit(1);
            }
        };
        desk_exit_log(&session, &format!("the view ended: {outcome}"));
        if outcome == "restart" {
            // Comment (constraint): a restart runs the new code as a child, not os.execv: on Windows execv ends this process, and a Windows Terminal tab closes when its first process ends
            // Comment (decision): the record lost its pid while the new code started, and a chat's run in that gap opened a second tab (seen 2026-12-10); the pid stays, and the child, told its parent, takes the record over
            // Comment (decision): another project's tab ended with exit code 1 while a keep installed the harness (2026-12-10): the tab saw the new file while it was still being written; the restart waits until the file stops changing, and a start that fails within seconds is tried again
            let (rc, t0) = start_until_it_runs(60.0, 1.0, || {
                let mut last: Option<Value> = None;
                for _ in 0..20 {
                    let cur = desk_code_stamp();
                    if last.as_ref() == Some(&cur) {
                        break;
                    }
                    last = Some(cur);
                    sleep_s(0.5);
                }
                let t0 = now();
                let cmd = engine_cmd();
                match std::process::Command::new(&cmd[0]).args(&cmd[1..]).args(&args).env("LLM_HARNESS_DESK_PARENT", pid.to_string()).status() {
                    Ok(s) => (exit_code(&s), t0),
                    Err(e) => {
                        desk_exit_log(&session, &format!("the new code could not be started: {}: {e}", cmd[0]));
                        (1, t0)
                    }
                }
            });
            // Comment (decision): closing the tab's window ended its restarted code with 0x40010004, which was then reported to the chat as a failed start (2026-12-11); a closed window or Ctrl+C is no failure
            desk_exit_log(&session, &format!("the restarted code ended with exit {rc}"));
            if rc != 0 && ![0x40010004, 0xC000013A, -1073741510].contains(&rc) && !desk_crash_since(&session, t0) {
                desk_crash_show(&session, &format!("the desk tab's new code did not start (exit {rc}); the chat's next run opens the tab again"), true);
            }
            std::process::exit(rc as i32);
        }
        return;
    }
    let cwd = std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    println!("{}", paint(&format!("=== DESK: chat {session} | {cwd} ==="), "1;36"));
    println!("{}", paint("  Each script this chat sends that changes files or git shows here first: y runs it as you, n (or Esc) cancels, and the chat hears either way. Close this tab when the chat is done.", "2"));
    let mut idle = false;
    loop {
        let items = desk_pending(&session);
        if items.is_empty() {
            if !idle {
                println!("{}", paint(&format!("\n  waiting for the next script from chat {session} ..."), "2"));
                idle = true;
            }
            sleep_s(0.5);
            continue;
        }
        idle = false;
        for item in &items {
            if desk_handle(item, false).is_none() {
                println!("{}", paint("  no console to answer in; the script stays queued", "1;31"));
                return;
            }
        }
    }
}

/// Run start until its program ends well, lives past ten seconds or is closed by the user, for at most `limit` seconds. -> its exit code and when it was started.
// Comment (invariant): an install moves the running engine aside and then copies the new one, so for a moment there is no program to start; three tries without a pause were spent within a second, and both open tabs stayed dead at 'press Enter' with every approval refused (2026-12-22)
fn start_until_it_runs(limit: f64, pause: f64, mut start: impl FnMut() -> (i64, f64)) -> (i64, f64) {
    let begun = now();
    loop {
        let (rc, t0) = start();
        if [0, 0x40010004, 0xC000013A, -1073741510].contains(&rc) || now() - t0 > 10.0 || now() - begun > limit {
            return (rc, t0);
        }
        sleep_s(pause);
    }
}

#[cfg(test)]
mod restart_tests {
    use super::*;

    #[test]
    fn a_restart_outlasts_an_install_but_not_a_closed_tab() {
        let mut n = 0;
        let got = start_until_it_runs(5.0, 0.01, || { n += 1; (if n < 8 { 1 } else { 0 }, now()) });
        assert_eq!((got.0, n), (0, 8), "more than three quick failures are outlasted");
        let mut n = 0;
        assert_eq!(start_until_it_runs(5.0, 0.01, || { n += 1; (-1073741510, now()) }).0, -1073741510);
        assert_eq!(n, 1, "a tab the user closed is not started again");
        let mut n = 0;
        assert_eq!(start_until_it_runs(0.05, 0.01, || { n += 1; (1, now()) }).0, 1);
        assert!(n > 1, "a program that never starts is given up after the limit");
    }
}

/// subprocess's returncode: the exit code, or minus the signal that ended the child.
fn exit_code(s: &std::process::ExitStatus) -> i64 {
    if let Some(c) = s.code() {
        return c as i64;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        return -(s.signal().unwrap_or(1) as i64);
    }
    #[allow(unreachable_code)]
    1
}

static SECS_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+)s").unwrap());

/// A worker's status line cut to a word and its seconds, for the combined window's status row.
pub fn _watch_short(status: &str) -> String {
    let word = if status.contains("thinking") { "thinking".to_string() } else { status.split(':').next().unwrap_or("").split(' ').next().unwrap_or("").to_string() };
    match SECS_RE.captures(status) {
        Some(m) => format!("{word} {}s", &m[1]),
        None => word,
    }
}

/// Whether this console takes VT escape sequences (turned on here for a Windows console).
pub fn _vt_on() -> bool {
    if !std::io::stdout().is_terminal() {
        return false;
    }
    #[cfg(windows)]
    unsafe {
        let h = win::GetStdHandle((-11i32) as u32);
        let mut mode = 0u32;
        return win::GetConsoleMode(h, &mut mode) != 0 && win::SetConsoleMode(h, mode | 0x0004) != 0;
    }
    #[cfg(not(windows))]
    true
}

/// A watcher console: a label pinned to the top two rows and a status row pinned to the bottom, with the output scrolling between them (a VT scroll region, redrawn when the window is resized); plain printing where the console cannot do that.
// Comment (decision): the owner asked for a label at a fixed place saying what each window is (2026-12-09); a scroll region keeps it in view however much the worker prints
pub struct WatchScreen {
    pub fancy: bool,
    pub size: Option<(usize, usize)>,
    pub head: (String, String),
    pub status: String,
    pub width: usize,
    pub said: bool,
}

impl WatchScreen {
    pub fn new() -> Self {
        WatchScreen { fancy: _vt_on(), size: None, head: (String::new(), String::new()), status: String::new(), width: 0, said: false }
    }

    fn row(&self, r: usize, text: &str, style: &str) {
        let cols = self.size.map(|s| s.0).unwrap_or(100);
        write_out(&format!("\x1b7\x1b[{r};1H\x1b[2K{style}{}\x1b[0m\x1b8", cprefix(text, cols.saturating_sub(1).max(10))));
    }

    fn layout(&mut self) {
        let size = term_size();
        if Some(size) != self.size {
            self.size = Some(size);
            write_out(&format!("\x1b[2J\x1b[3;{}r\x1b[{};1H", size.1 - 1, size.1 - 1));
            self.row(1, &self.head.0, "\x1b[7m");
            self.row(2, &self.head.1, "\x1b[1m");
            self.row(size.1, &self.status, "\x1b[7m");
        }
    }

    pub fn header(&mut self, a: &str, b: &str) {
        if (a, b) == (self.head.0.as_str(), self.head.1.as_str()) {
            return;
        }
        self.head = (a.to_string(), b.to_string());
        if self.fancy {
            self.layout();
            self.row(1, a, "\x1b[7m");
            self.row(2, b, "\x1b[1m");
        } else if !self.said {
            self.said = true;
            println!("{a}\n{b}");
        }
    }

    pub fn show(&mut self, text: &str) {
        if self.fancy {
            self.layout();
        } else if self.width > 0 {
            write_out(&format!("\r{}\r", " ".repeat(self.width)));
            self.width = 0;
        }
        println!("{text}");
    }

    pub fn state(&mut self, line: &str) {
        self.status = line.to_string();
        if self.fancy {
            self.layout();
            self.row(self.size.map(|s| s.1).unwrap_or(30), line, "\x1b[7m");
        } else {
            // Comment (constraint): without VT the status line is redrawn in place with a carriage return, so show() wipes it before anything else prints, and it stays under 80 columns so a narrow console does not wrap it
            let line = cprefix(line, 79).to_string();
            let n = line.chars().count();
            write_out(&format!("\r{line}{}", " ".repeat(self.width.saturating_sub(n))));
            self.width = self.width.max(n);
        }
    }
}

/// What one watcher has shown of one worker: scripts seen and started, its state and how much of its host log.
pub struct WatchTrack {
    pub name: String,
    pub seen: HashSet<String>,
    pub started: HashMap<String, Value>,
    pub state: Value,
    pub logpos: u64,
    pub told: bool,
}

fn hms(t: f64) -> String {
    strftime("%H:%M:%S", &localtime(t))
}

impl WatchTrack {
    pub fn new(name: &str) -> Self {
        WatchTrack { name: name.to_string(), seen: HashSet::new(), started: HashMap::new(), state: Value::Null, logpos: 0, told: false }
    }

    /// -> (new text blocks since the last step, its runs folder, its in-flight claims); tag names the worker in each block, for the combined window.
    pub fn step(&mut self, w: &Value, tag: bool) -> (Vec<String>, String, Value) {
        let mut out = vec![];
        let lab = if tag { format!("[{}] ", self.name) } else { String::new() };
        if vget(w, "state") != &self.state {
            self.state = vget(w, "state").clone();
            out.push(format!("\n=== {} {}: {} ===", hms(now()), self.name, py_str(&self.state)));
        }
        let gd = vtext(vget(w, "git_dir"));
        let rd = join(&[&gd, "llm_harness", "runs"]);
        let mut infl = load_json(Path::new(&join(&[&gd, "llm_harness", "inflight.json"])), json!({}));
        if !infl.is_object() {
            infl = json!({});
        }
        for (k, v) in infl.as_object().unwrap() {
            if !self.started.contains_key(k) && pid_alive(py_int(vget(v, "pid"))) {
                self.started.insert(k.clone(), v.clone());
                let st = vget(v, "started");
                let payload = vget(v, "payload");
                out.push(format!("\n--- {} {lab}script started ---\n{}", hms(if truthy(st) { py_float(st) } else { now() }), _watch_pad(&if truthy(payload) { py_str(payload) } else { "(its text shows when it ends)".into() })));
            }
        }
        let mut files: Vec<String> = std::fs::read_dir(&rd).map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        files.sort();
        for f in files {
            if self.seen.contains(&f) || !f.ends_with(".json") || f.starts_with("side_") {
                continue;
            }
            let p = join(&[&rd, &f]);
            let run = load_json(Path::new(&p), json!({}));
            if !truthy(&run) {
                continue;
            }
            self.seen.insert(f);
            let key = py_str(vget(&run, "key"));
            let fin = run.get("key").is_some() && self.started.get(&key).map(|s| truthy(vget(s, "payload"))).unwrap_or(false);
            let b = swarm_run_text(&p, &run, fin);
            out.push(b.replacen("\n--- ", &format!("\n--- {lab}"), 1));
        }
        let hist = join(&[&g(&SHARED_DIR), "swarm", &format!("{}.history.txt", self.name)]);
        if !Path::new(&rd).is_dir() && self.seen.is_empty() && !self.told && Path::new(&hist).is_file() {
            self.told = true;
            out.push(std::fs::read_to_string(&hist).unwrap_or_default());
        }
        let log = vtext(vget(w, "log"));
        if !log.is_empty() && std::fs::metadata(&log).map(|m| m.is_file() && m.len() > self.logpos).unwrap_or(false) {
            let mut chunk = vec![];
            if let Ok(mut fh) = std::fs::File::open(&log) {
                let _ = fh.seek(SeekFrom::Start(self.logpos));
                let _ = fh.read_to_end(&mut chunk);
            }
            self.logpos += chunk.len() as u64;
            out.push(format!("\n--- {lab}{}'s own output ---\n{}", py_str(vget(w, "host")), _watch_pad(&String::from_utf8_lossy(&chunk))));
        }
        (out, rd, infl)
    }
}

/// harness.py --workspace <leader's project> --swarm-watch [<worker>] [--once]: shows each harness script the worker starts, the harness's answer when it ends and its host's own output, under a pinned label and above a pinned status row; with no worker named it follows every worker of the project in one window. Read-only.
pub fn swarm_watch_cli() {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let i = args.iter().position(|a| a == "--swarm-watch").unwrap_or(0);
    let name = args.get(i + 1).filter(|a| !a.starts_with("--")).cloned().unwrap_or_default();
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() {
        println!("usage: harness.py --workspace <leader's project> --swarm-watch [<worker>] [--once] | {err}");
        return;
    }
    let once = args.iter().any(|a| a == "--once");
    #[cfg(windows)]
    {
        let t: Vec<u16> = (if name.is_empty() { "swarm: all workers".to_string() } else { format!("swarm worker {name}") }).encode_utf16().chain(std::iter::once(0)).collect();
        unsafe { win::SetConsoleTitleW(t.as_ptr()) };
    }
    let mut scr = if once { None } else { Some(WatchScreen::new()) };
    if !once {
        let _ = save_json(Path::new(&_watch_pid_path(Some(&name))), &json!({"pid": std::process::id()}));
    }
    let (mut tracks, t0, mut closed_said): (Vec<WatchTrack>, f64, bool) = (vec![], now(), false);
    loop {
        let mut roster = load_json(Path::new(&swarm_path()), json!({}));
        if !roster.is_object() {
            roster = json!({});
        }
        if !name.is_empty() {
            if roster.get(&name).is_none() {
                let hist = join(&[&g(&SHARED_DIR), "swarm", &format!("{name}.history.txt")]);
                if swarm_watch_waits(&hist, once, t0, None) {
                    sleep_s(0.5);
                    continue;
                }
                println!("{}", if Path::new(&hist).is_file() { std::fs::read_to_string(&hist).unwrap_or_default() } else { format!("No worker named {name} on this project's swarm roster.") });
                return;
            }
            if !tracks.iter().any(|t| t.name == name) {
                tracks.push(WatchTrack::new(&name));
            }
        } else {
            for (n, w) in roster.as_object().unwrap() {
                let st = vtext(vget(w, "state"));
                let started = vget(w, "started");
                if !tracks.iter().any(|t| &t.name == n) && (once || st == "running" || st == "paused" || (if truthy(started) { py_float(started) } else { 0.0 }) >= t0) {
                    tracks.push(WatchTrack::new(n));
                }
            }
        }
        let started_of = |n: &str| roster.get(n).map(|w| vget(w, "started")).filter(|s| truthy(s)).map(py_float).unwrap_or(0.0);
        tracks.sort_by(|a, b| started_of(&a.name).partial_cmp(&started_of(&b.name)).unwrap_or(std::cmp::Ordering::Equal));
        let (mut out, mut longs, mut shorts): (Vec<String>, Vec<String>, Vec<String>) = (vec![], vec![], vec![]);
        for t in tracks.iter_mut() {
            let Some(w) = roster.get(&t.name) else { continue };
            let (o, rd, infl) = t.step(w, name.is_empty());
            out.extend(o);
            longs.push(swarm_watch_status(w, &rd, &infl));
            shorts.push(format!("{}: {}", t.name, _watch_short(longs.last().unwrap())));
        }
        let (head, status) = if !name.is_empty() {
            let w = &roster[&name];
            let aim = vget(w, "aim");
            ((
                format!(" SWARM WORKER {name}  |  {}  |  leader {}  |  branch {}", py_str(vget(w, "host")), py_str(vget(w, "leader")), py_str(vget(w, "branch"))),
                format!(" aim: {}  |  read-only: closing this window does not stop the worker", if truthy(aim) { py_str(aim) } else { "(not recorded)".into() }),
            ), longs.first().cloned().unwrap_or_default())
        } else {
            ((
                format!(" SWARM: ALL WORKERS of this project in one window ({} followed)  |  read-only", tracks.len()),
                " each block is tagged [worker]; every worker also has a window of its own".to_string(),
            ), if shorts.is_empty() { "no worker open yet".to_string() } else { shorts.join(" | ") })
        };
        let line = format!("  [{}] {}", hms(now()), status);
        let Some(scr) = scr.as_mut() else {
            println!("{}", head.0);
            if !out.is_empty() {
                println!("{}", out.join("\n"));
            }
            println!("{line}");
            return;
        };
        scr.header(&head.0, &head.1);
        if !out.is_empty() {
            scr.show(&out.join("\n"));
        }
        let closed = tracks.iter().any(|t| t.name == name && t.state == "closed");
        if !name.is_empty() && closed && !closed_said {
            closed_said = true;
            scr.show("\nThe worker is closed. This window stays open as its record; close it when you are done.");
        }
        scr.state(&line);
        sleep_s(1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watch_short_and_plain_screen() {
        assert_eq!(_watch_short("thinking 12s (x)"), "thinking 12s");
        assert_eq!(_watch_short("idle: nothing"), "idle");
        assert_eq!(_watch_short("working 5s: S-12"), "working 5s");
        let mut s = WatchScreen { fancy: false, size: None, head: (String::new(), String::new()), status: String::new(), width: 0, said: false };
        push_capture();
        s.header("A", "B");
        s.header("A", "B");
        s.state("busy");
        s.show("text");
        assert_eq!(pop_capture(), "A\nB\n\rbusy\r    \rtext\n");
        // Comment (constraint): WatchTrack::step reads SHARED_DIR, an r1 stub that panics until merge, so only its start state is checked here
        let t = WatchTrack::new("w");
        assert!(t.state.is_null() && t.logpos == 0 && !t.told);
    }
}
