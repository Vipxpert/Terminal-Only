// /llm_harness/rust/crates/harness-desk/src/one_server.rs
//! One web page server at a time for this user: web_ui.json in the harness's home names the newest one, any other stops when it reads that, and a server whose program was updated starts the new one on the same address.
// Comment (decision): owner 2026-12-28: "only one html server can active at once. New one kill the old one." The old one stops itself instead of being killed, so a command approved on its page still finishes, and no process id is ever guessed at.

use crate::web::home_harness_dir;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

const CHILD: &str = "LLM_HARNESS_UI_CHILD";
const UPDATED: i32 = 75;
const LOOK_EVERY: Duration = Duration::from_millis(300);
const SETTLED: Duration = Duration::from_secs(2);

/// The server that is the active one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ActiveUi {
    pub id: String,
    pub port: u16,
    pub token: String,
    pub workspace: String,
    #[serde(default)]
    pub lan: bool,
    /// It holds the address; before that the server it takes over from still answers there, with the same token.
    #[serde(default)]
    pub ready: bool,
}

/// Why a server stopped.
#[derive(Debug, Clone, PartialEq)]
pub enum End {
    Replaced(String),
    Updated,
}

fn record_path() -> Option<PathBuf> {
    home_harness_dir().map(|h| h.join("web_ui.json"))
}

pub fn read_active() -> Option<ActiveUi> {
    serde_json::from_slice(&fs::read(record_path()?).ok()?).ok()
}

/// Name this server as the active one; every other server stops once it reads it.
fn write_active(rec: &ActiveUi) -> Result<(), String> {
    let path = record_path().ok_or("no home folder")?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let put = || -> std::io::Result<()> {
        if let Some(d) = path.parent() {
            fs::create_dir_all(d)?;
        }
        let mut o = fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        // Comment (constraint): the record holds the page's token, so on a shared Linux machine only this user may read it; a Windows profile folder is already private
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        o.open(&tmp)?.write_all(&serde_json::to_vec(rec)?)?;
        fs::rename(&tmp, &path)
    };
    put().map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })
}

/// Whether a server of ours answers there with that token.
fn answers(port: u16, token: &str) -> bool {
    let Ok(mut s) = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(500)) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
    let mut out = String::new();
    s.write_all(format!("GET /api/page HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Harness-Token: {token}\r\n\r\n").as_bytes()).is_ok()
        && s.read_to_string(&mut out).is_ok()
        && out.starts_with("HTTP/1.1 200")
}

/// This server's place: its listener, its token, and its name in the record ("" when that could not be written).
pub struct Place {
    pub listener: TcpListener,
    pub token: String,
    pub id: String,
    pub took_over: bool,
}

/// Bind, and become the active server. With no port asked for, a running server's address and token are taken over, so the pages it showed go on with the new one.
pub fn take_place(workspace: &Path, port: u16, lan: bool, child: bool) -> Result<Place, String> {
    let ip = if lan { "0.0.0.0" } else { "127.0.0.1" };
    let bind = |p: u16| TcpListener::bind((ip, p));
    let old = read_active().filter(|a| a.port != 0 && !a.token.is_empty() && (child || answers(a.port, &a.token)));
    let id = crate::web::generate_token();
    let mut rec = ActiveUi { id: id.clone(), port, token: old.as_ref().map(|a| a.token.clone()).unwrap_or_else(crate::web::generate_token), workspace: workspace.display().to_string(), lan, ready: false };
    let mut got = None;
    if let Some(a) = old.as_ref().filter(|a| port == 0 || port == a.port) {
        // Comment (order): the record goes first, since the old server frees the address only once it reads there that it is no longer the active one
        rec.port = a.port;
        if write_active(&rec).is_ok() {
            let until = Instant::now() + Duration::from_secs(10);
            while got.is_none() && Instant::now() < until {
                got = bind(a.port).ok();
                if got.is_none() {
                    thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }
    let took_over = got.is_some();
    let listener = match got {
        Some(l) => l,
        None => bind(port).map_err(|e| format!("failed to bind {ip}:{port}: {e}"))?,
    };
    rec.port = listener.local_addr().map_err(|e| format!("local_addr failed: {e}"))?.port();
    rec.ready = true;
    let id = match write_active(&rec) {
        Ok(()) => id,
        Err(e) => {
            println!("  NOTE: other page servers are not stopped, since this one could not be recorded ({e})");
            String::new()
        }
    };
    Ok(Place { listener, token: rec.token, id, took_over })
}

/// The requests being answered; a server waits for them before it stops.
#[derive(Clone, Default)]
pub struct Busy(Arc<AtomicUsize>);

pub struct BusyOne(Busy);

impl Busy {
    pub fn one(&self) -> BusyOne {
        self.0.fetch_add(1, Ordering::SeqCst);
        BusyOne(self.clone())
    }
    fn none(&self) -> bool {
        self.0.load(Ordering::SeqCst) == 0
    }
    pub fn wait(&self) {
        while !self.none() {
            thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for BusyOne {
    fn drop(&mut self) {
        self.0 .0.fetch_sub(1, Ordering::SeqCst);
    }
}

pub type Stamp = Option<(SystemTime, u64)>;

pub fn stamp(exe: &Path) -> Stamp {
    let m = fs::metadata(exe).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// Watch from a thread for a newer server or a program that is no longer <first>; says why in <end> and wakes the listener, which then stops.
pub fn watch(id: String, port: u16, exe: Option<PathBuf>, first: Stamp, busy: Busy, end: Arc<Mutex<Option<End>>>) {
    thread::spawn(move || {
        let mut seen: (Stamp, Instant) = (first, Instant::now());
        let mut refused: Stamp = None;
        loop {
            thread::sleep(LOOK_EVERY);
            let mut why = None;
            if let Some(a) = read_active().filter(|a| !id.is_empty() && a.id != id) {
                why = Some(End::Replaced(a.workspace));
            } else if let Some(exe) = exe.as_deref().filter(|_| !id.is_empty() && first.is_some()) {
                let now = stamp(exe);
                if now != seen.0 {
                    seen = (now, Instant::now());
                }
                // Comment (constraint): an install puts the program in place while the page's own request may be the one running it, so the swap waits until the file rests, starts, and no request is open
                if now.is_some() && now != first && now != refused && seen.1.elapsed() >= SETTLED && busy.none() {
                    if Command::new(exe).arg("--version").output().is_ok_and(|o| o.status.success()) {
                        why = Some(End::Updated);
                    } else {
                        refused = now;
                    }
                }
            }
            if why.is_some() {
                *end.lock().unwrap_or_else(|e| e.into_inner()) = why;
                let _ = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(1));
                return;
            }
        }
    });
}

/// Run the page's server in the background and open the browser; a server that already runs for this project is used as it is. -> the page's address.
// Comment (decision): owner 2026-12-28: "make the Terminal CLI doesn't hostage one whole Terminal Windows just to run the server"; the menu's own process used to be the server
pub fn start_background(workspace: &Path, port: u16, lan: bool, auto_open: bool) -> Result<String, String> {
    let ws = harness_core::storage::find_project_root(workspace).unwrap_or_else(|| workspace.to_path_buf());
    let done = |a: &ActiveUi| {
        let url = format!("http://127.0.0.1:{}/?token={}", a.port, a.token);
        if auto_open {
            crate::web::open_browser(&url);
        }
        Ok(url)
    };
    let was = read_active();
    if let Some(a) = was.as_ref().filter(|a| a.workspace == ws.display().to_string() && a.lan == lan && (port == 0 || port == a.port) && answers(a.port, &a.token)) {
        return done(a);
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut c = Command::new(exe);
    c.args(["--ui", "--foreground", "--no-open", "--port", &port.to_string(), "--workspace"]).arg(&ws).env_remove(CHILD);
    if lan {
        c.arg("--lan");
    }
    c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    // Comment (constraint): a console of its own without a window (CREATE_NO_WINDOW), not none at all: the programs the server starts share that one, while from a process without a console each would open a window; closing the terminal then ends neither
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x08000000 | 0x00000200);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    let mut child = c.spawn().map_err(|e| format!("the page server did not start: {e}"))?;
    let old = was.map(|a| a.id).unwrap_or_default();
    let until = Instant::now() + Duration::from_secs(20);
    while Instant::now() < until {
        if let Some(a) = read_active().filter(|a| a.id != old && a.ready && answers(a.port, &a.token)) {
            return done(&a);
        }
        if let Ok(Some(st)) = child.try_wait() {
            return Err(format!("the page server ended at once ({st}); 'llm_harness --ui --foreground' shows why"));
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err("the page server gave no answer within 20 seconds; 'llm_harness --ui --foreground' shows why".to_string())
}

/// Stop the page's server, wherever it was started. -> whether one ran.
pub fn stop_running() -> Result<bool, String> {
    let Some(a) = read_active().filter(|a| a.port != 0 && answers(a.port, &a.token)) else { return Ok(false) };
    write_active(&ActiveUi { id: "stopped".to_string(), ..Default::default() })?;
    let until = Instant::now() + Duration::from_secs(10);
    while answers(a.port, &a.token) {
        if Instant::now() > until {
            return Err("the page server still answers after 10 seconds".to_string());
        }
        thread::sleep(Duration::from_millis(100));
    }
    Ok(true)
}

/// Whether --ui runs in the background: asked for, or at a person's terminal; never for a server that run_updated started.
pub fn in_background(asked: bool, foreground: bool, terminal: bool) -> bool {
    !foreground && std::env::var_os(CHILD).is_none() && (asked || terminal)
}

/// Whether this process was started by run_updated; the mark is taken off, so programs this one starts do not carry it.
pub fn is_child() -> bool {
    let child = std::env::var(CHILD).is_ok_and(|v| v == "1");
    std::env::remove_var(CHILD);
    child
}

/// After an update: a child tells its parent, and the first server runs the new program in its own terminal until that one ends.
// Comment (decision): the first process stays as the parent, so the terminal it was started in keeps its Ctrl+C and the menu comes back when the page is stopped; every later update only replaces the child
pub fn run_updated(exe: &Path, workspace: &Path, lan: bool, child: bool) -> Result<(), String> {
    if child {
        std::process::exit(UPDATED);
    }
    loop {
        let mut c = Command::new(exe);
        c.args(["--ui", "--foreground", "--no-open", "--workspace"]).arg(workspace).env(CHILD, "1");
        if lan {
            c.arg("--lan");
        }
        match c.status().map_err(|e| format!("the updated page server did not start: {e}"))?.code() {
            Some(UPDATED) => continue,
            Some(0) => return Ok(()),
            code => return Err(format!("the updated page server ended with {code:?}; start the page again")),
        }
    }
}
