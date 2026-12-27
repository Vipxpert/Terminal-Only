// /llm_harness/rust/crates/harness-core/src/engine/r2/desktui.rs
// harness.py 12473-12880 and 13041-13075: reading one desk key from the console, the one-time Pygments offer, the desk tab's full-screen loop (desk_tui), and the Windows console mode snapshot it takes around a console run.

use super::deskact::*;
use super::deskalert::*;
use super::deskfeed::*;
use super::deskguard::*;
use super::deskopen::*;
use super::deskreview::*;
use super::deskscreen::*;
use super::deskwin::*;
use super::desk::*;
use super::pyutil::*;
use super::stubs::*;
use crate::engine::common::*;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::LazyLock;

#[cfg(windows)]
mod win {
    #[repr(C)]
    #[derive(Default)]
    pub struct ScreenInfo {
        pub size: [i16; 2],
        pub cursor: [i16; 2],
        pub attrs: u16,
        pub window: [i16; 4],
        pub max: [i16; 2],
    }
    #[link(name = "kernel32")]
    extern "system" {
        pub fn GetStdHandle(n: u32) -> isize;
        pub fn GetConsoleMode(h: isize, m: *mut u32) -> i32;
        pub fn SetConsoleMode(h: isize, m: u32) -> i32;
        pub fn FlushConsoleInputBuffer(h: isize) -> i32;
        pub fn GetConsoleScreenBufferInfo(h: isize, i: *mut ScreenInfo) -> i32;
    }
    // Comment (constraint): msvcrt.kbhit / getwch are the C runtime's _kbhit / _getwch, which the MSVC target links through the UCRT
    extern "C" {
        pub fn _kbhit() -> i32;
        pub fn _getwch() -> u16;
    }
}

#[cfg(not(windows))]
mod posix {
    #[repr(C)]
    pub struct PollFd {
        pub fd: i32,
        pub events: i16,
        pub revents: i16,
    }
    #[cfg(target_os = "linux")]
    pub type Nfds = std::ffi::c_ulong;
    #[cfg(not(target_os = "linux"))]
    pub type Nfds = std::ffi::c_uint;
    extern "C" {
        pub fn poll(fds: *mut PollFd, n: Nfds, timeout: i32) -> i32;
        pub fn read(fd: i32, buf: *mut u8, n: usize) -> isize;
    }
}

static ANSI_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]").unwrap());

/// sys.stdout as a Write: every byte goes through write_out, so a capture or a swapped stdout sees it (PM-030).
pub struct OutStream;

impl Write for OutStream {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        write_out(&String::from_utf8_lossy(b));
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// shutil.get_terminal_size((100, 30)): COLUMNS and LINES first, then the console, then 100 x 30.
// Comment (workaround): off Windows the size comes from `stty size` on stdin, since the crate has no libc binding for TIOCGWINSZ
pub fn term_size() -> (usize, usize) {
    let env = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<usize>().ok()).filter(|v| *v > 0);
    let (mut c, mut l) = (env("COLUMNS"), env("LINES"));
    if c.is_none() || l.is_none() {
        if let Some((oc, ol)) = os_term_size() {
            c = c.or(Some(oc));
            l = l.or(Some(ol));
        }
    }
    (c.unwrap_or(100), l.unwrap_or(30))
}

#[cfg(windows)]
fn os_term_size() -> Option<(usize, usize)> {
    let mut i = win::ScreenInfo::default();
    if unsafe { win::GetConsoleScreenBufferInfo(win::GetStdHandle((-11i32) as u32), &mut i) } == 0 {
        return None;
    }
    Some(((i.window[2] - i.window[0] + 1).max(0) as usize, (i.window[3] - i.window[1] + 1).max(0) as usize))
}

#[cfg(not(windows))]
fn os_term_size() -> Option<(usize, usize)> {
    let o = stty(&["size"])?;
    let v: Vec<usize> = o.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    (v.len() == 2 && v[0] > 0 && v[1] > 0).then(|| (v[1], v[0]))
}

fn stty(args: &[&str]) -> Option<String> {
    let o = Command::new("stty").args(args).stdin(Stdio::inherit()).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// One byte of stdin within wait seconds: None when none is ready, Some(None) at end of input.
#[cfg(not(windows))]
fn stdin_byte(wait: f64) -> Option<Option<u8>> {
    let mut p = posix::PollFd { fd: 0, events: 1, revents: 0 };
    if unsafe { posix::poll(&mut p, 1, (wait * 1000.0).ceil().max(0.0) as i32) } <= 0 {
        return None;
    }
    let mut b = [0u8];
    Some((unsafe { posix::read(0, b.as_mut_ptr(), 1) } == 1).then_some(b[0]))
}

// Comment (invariant): Python decodes each single byte with errors="ignore", so a byte of a multi-byte character reads as nothing
#[cfg(not(windows))]
fn byte_char(b: u8) -> Option<char> {
    (b < 0x80).then_some(b as char)
}

/// The character after first in one console key, or None when none comes within wait seconds; ready and read are _kbhit and _getwch.
// Comment (constraint): an arrow or function key comes as two characters, \0 or \u{e0} and a code, and the C runtime keeps the code for the next _getwch where _kbhit does not see it; asking _kbhit first lost the code, which then came back as a letter of its own: Up as H, Down as P, which is a desk key that keeps and pushes (owner, 2026-12-23)
// Comment (decision): a typed U+00E0 looks the same as the prefix, so it waits for the next key and takes it along; that loses a key at worst and never makes one up
pub fn next_of_key(first: char, wait: f64, ready: &mut dyn FnMut() -> bool, read: &mut dyn FnMut() -> char) -> Option<char> {
    if !matches!(first, '\0' | '\u{e0}') {
        let stop = now() + wait;
        while !ready() {
            if now() >= stop {
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    Some(read())
}

/// One key for the desk within timeout seconds (desk_key_decode), or None.
pub fn desk_read_key(timeout: f64, raw: bool) -> Option<String> {
    #[cfg(windows)]
    {
        let end = now() + timeout;
        let getwch = || char::from_u32(unsafe { win::_getwch() } as u32).unwrap_or('\u{fffd}');
        // Comment (constraint): the console is asked at least once, so a timeout of 0 reads a key that is already waiting (the desk takes queued scroll keys together)
        // Comment (decision): ssh.exe on Windows can leave ENABLE_VIRTUAL_TERMINAL_INPUT on CONIN$, turning arrow keys into ESC[A instead of 0xE0 pairs (2026-12-11); VT sequences are read here too, whole (desk_key_assemble)
        loop {
            if unsafe { win::_kbhit() } != 0 {
                let first = getwch();
                let seq = desk_key_assemble(first, &mut |wait| next_of_key(first, wait, &mut || unsafe { win::_kbhit() } != 0, &mut || getwch()));
                let key = desk_key_decode(&seq);
                desk_note_raw(&seq, key.as_deref(), None);
                return key.or_else(|| raw.then(|| "any".to_string()));
            }
            if now() >= end {
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    #[cfg(not(windows))]
    {
        let first = stdin_byte(timeout)?;
        let mut nxt = |w: f64| stdin_byte(w).flatten().and_then(byte_char);
        let seq = match first.and_then(byte_char) {
            Some(c) => desk_key_assemble(c, &mut nxt),
            None => String::new(),
        };
        let key = desk_key_decode(&seq);
        desk_note_raw(&seq, key.as_deref(), None);
        key.or_else(|| raw.then(|| "any".to_string()))
    }
}

fn pyg_note(err: &str) -> String {
    if err.is_empty() { "Pygments installed".to_string() } else { format!("Pygments was not installed: {err}") }
}

/// At a desk tab's first opening without Pygments: offer once to install it (a minimal install's first need); i in the tab offers it again later.
pub fn desk_offer_pygments() {
    if pygments_ready() {
        return;
    }
    let mark = join(&[&home_dir(), "pygments_asked.json"]);
    if Path::new(&mark).exists() {
        return;
    }
    makedirs(&home_dir());
    let _ = save_json(Path::new(&mark), &json!({"at": now()}));
    let k = ask_key(&paint("  Pygments colours the code here the way an editor does (some 500 languages); without it the desk uses simpler colours. Install it now with pip? y/n ", "1;33"), "yn", &[]);
    if k.as_deref() == Some("y") {
        let err = pygments_install();
        println!("{}", paint(&format!("  {}", pyg_note(&err)), if err.is_empty() { "32" } else { "1;31" }));
        std::thread::sleep(std::time::Duration::from_millis(1500));
    }
}

/// The terminal side of desk_tui: cbreak mode, the full screen and its title, and "press Enter to go back".
struct TuiTerm {
    real: bool,
    saved: Option<String>,
    keep_alt: bool,
    title: String,
}

impl TuiTerm {
    // Comment (workaround): tty.setcbreak and termios.tcsetattr are `stty -echo -icanon min 1 time 0` and `stty <saved -g>` here, since the crate has no termios binding
    fn raw(&self, on: bool) {
        if !self.real || cfg!(windows) {
            return;
        }
        if on {
            stty(&["-echo", "-icanon", "min", "1", "time", "0"]);
        } else if let Some(s) = &self.saved {
            stty(&[s.as_str()]);
        }
    }

    fn screen(&mut self, out: &mut dyn Write, on: bool) {
        // Comment (decision): the owner wanted the tab named after the chat's session (2026-12-10): the title is set here too, so a tab opened before this change takes the name on its next restart
        // Comment (decision): skipping ?1049h on every screen(True) of a restarted tab left it on the main screen buffer after any console run (2026-12-11); only the initial entry skips ?1049h
        if on {
            let enter = if self.keep_alt { "\x1b[?25l" } else { "\x1b[?1049h\x1b[?25l" };
            self.keep_alt = false;
            let _ = write!(out, "\x1b]0;{}\x07{}", self.title, enter);
        } else {
            let _ = out.write_all(b"\x1b[?25h\x1b[?1049l");
        }
        let _ = out.flush();
        self.raw(on);
    }

    fn any_key(&self, note: &str, read_key: &mut dyn FnMut(f64) -> Option<String>) {
        println!("{}", paint(&format!("  {note}"), "1;7"));
        // Comment (decision): "press any key to go back to the desk" froze in the owner's tab after a run that had the console (2026-12-10, twice; first it read only the desk's own letters, then even any key hung); a plain line read waits for Enter, and an input that has ended goes back at once instead of hanging
        if self.real {
            self.raw(false);
            ask_line("");
            return;
        }
        while read_key(1.0).is_none() {}
    }
}

fn accel(key: &str, st: &mut Value, rep: &mut Option<(&'static str, f64, i64)>) {
    // Comment (decision): smooth but capped at one line a key, scrolling still crawled for the owner (2026-12-10): an arrow that repeats the one before within 0.15 s (a held key, or the wheel's three arrows a notch) moves one line more each time, up to half a screen
    if !["up", "down", "k", "j"].contains(&key) {
        st["_mul"] = json!(1);
        *rep = None;
        return;
    }
    let (t, d) = (now(), if key == "up" || key == "k" { "up" } else { "down" });
    let n = match rep {
        Some((ld, lt, ln)) if *ld == d && t - *lt < 0.15 => *ln + 1,
        _ => 0,
    };
    *rep = Some((d, t, n));
    st["_mul"] = json!(1 + n);
}

/// `session` is the desk whose size is remembered, None for a window whose size is not.
fn resize_text(key: &str, real: bool, session: Option<&str>, base_font: &mut Option<i64>) -> bool {
    // Comment (decision): the owner asked for +/-/0 text resizing inside the desk tab (2026-12-11); Windows Terminal handles Ctrl+=/Ctrl+-/Ctrl+0 natively (triggered via keybd_event while focused), and standalone conhost resizes directly via SetCurrentConsoleFontEx
    if !real || !cfg!(windows) {
        return false;
    }
    // Comment (decision): the owner asked the desk to remember the window's size and the last text size (2026-12-12): each change is noted in desk_prefs.json, and desk_restore_view replays it in the next tab that opens
    if std::env::var("WT_SESSION").map(|v| !v.is_empty()).unwrap_or(false) {
        desk_send_zoom(match key { "+" => 1, "-" => -1, _ => 0 });
        if session.is_some() {
            desk_zoom_note(key, true, None, session);
        }
        return true;
    }
    let Some(cur) = desk_console_font(None).filter(|c| *c != 0) else { return false };
    let base = *base_font.get_or_insert(cur);
    let new_y = if key == "0" { base } else { (cur + if key == "+" { 2 } else { -2 }).clamp(8, 48) };
    if desk_console_font(Some(new_y)).is_none() {
        return false;
    }
    if session.is_some() {
        desk_zoom_note(key, false, Some(new_y), None);
    }
    true
}

fn fget(st: &Value, k: &str, d: f64) -> f64 {
    st.get(k).map(py_float).unwrap_or(d)
}

fn anchor_json(a: Option<(String, usize, usize, f64)>) -> Value {
    a.map(|(k, j, r, at)| json!([k, j, r, at])).unwrap_or(Value::Null)
}

fn run_here(item: &Value, choice: Option<&str>, cache: &mut DeskCache, st: &mut Value, real: bool) {
    // Comment (decision): the owner wanted a run's output appended under its script in the normal view, followed at the bottom, with the tab usable meanwhile (2026-12-10): the run is a process of its own and the tab follows its live file
    // Comment (decision): spawning python --desk-run took ~1s before .live appeared, leaving WAITS FOR YOU on screen and causing accidental double-presses/scrolls (2026-12-11); mark it starting immediately and flush buffered keys
    if desk_spawn_run(item, choice) {
        cache.starting.insert(py_str(vget(item, "id")), now());
        st["outputs"] = json!(true);
        st["follow"] = json!(true);
        if real {
            desk_flush_keys();
        }
    }
}

/// The desk tab as a full screen: a guide pinned at the top left, views of the scripts waiting for the user, the chat's own runs, or both, outputs shown or hidden, scrolling that stays on its line, and y or n for the script on screen. -> "quit", or "restart" when the harness file changed (the caller starts the new code).
// Comment (workaround): Python's KeyboardInterrupt paths (Ctrl+C during a run or in the loop) have no Rust counterpart; the run and the loop simply go on
pub fn desk_tui(session: &str, ws: &str, read_key: Option<&mut dyn FnMut(f64) -> Option<String>>, out: Option<&mut dyn Write>) -> String {
    full_screen(session, ws, None, read_key, out)
}

/// What a read-only window shows at one moment: its name in the first line, what it follows, the line at the bottom, and its entries.
#[derive(Clone, Debug)]
pub struct WatchView {
    pub head: String,
    pub aim: String,
    pub status: String,
    pub entries: Vec<DeskEntry>,
}

/// The desk tab's screen over other entries than a chat's desk, with nothing to answer: same colours, views, scrolling, selection and copy.
pub fn watch_tui(title: &str, ws: &str, watch: &mut dyn FnMut(&mut DeskCache) -> WatchView, read_key: Option<&mut dyn FnMut(f64) -> Option<String>>, out: Option<&mut dyn Write>) -> String {
    full_screen(title, ws, Some(watch), read_key, out)
}

/// Keys that answer, tell or arrange a chat's desk, and mean nothing in a read-only window.
const NOT_IN_WATCH: [&str; 14] = ["y", "n", "s", "t", "e", "f", "l", "g", "4", "p", "d", "r", "m", "x"];

/// How long after s the next prompt takes no answer: the user asked for it, so less than for one that comes by itself.
const SKIP_ARM_S: f64 = 0.3;

fn full_screen(session: &str, ws: &str, mut watch: Option<&mut dyn FnMut(&mut DeskCache) -> WatchView>, read_key: Option<&mut dyn FnMut(f64) -> Option<String>>, out: Option<&mut dyn Write>) -> String {
    // Comment (constraint): the desk's close request, window size and text size are kept per project or session; a read-only window neither obeys nor changes them
    let desk = watch.is_none();
    // Comment (decision): the owner wanted the guide fixed at the top left, keys to switch between what needs their approval, what the chat ran while it worked, or both, and outputs toggled without losing their place (2026-12-10); a scrolling print stream cannot pin a line, so the tab draws its own screen
    let real = read_key.is_none();
    let mut def_rk = |t: f64| desk_read_key(t, false);
    let read_key: &mut dyn FnMut(f64) -> Option<String> = match read_key { Some(r) => r, None => &mut def_rk };
    let mut def_out = OutStream;
    let out: &mut dyn Write = match out { Some(o) => o, None => &mut def_out };
    let mut st = json!({"view": "both", "outputs": true, "follow": true, "anchor": null, "pyg": pygments_ready()});
    let (mut seen, mut seen_end): (HashSet<String>, HashSet<String>) = (HashSet::new(), HashSet::new());
    // Comment (decision): clearing on the first frame flashed a restarted tab black halfway through a run (2026-12-10); only a size that changes while the tab runs clears the screen
    let mut size = term_size();
    let stamp = desk_code_stamp();
    let mut cache = DeskCache { async_review: real, ..Default::default() };
    // Comment (decision): the restarted tab entered the full screen again, which Windows Terminal answers by wiping it, so it stayed black until the new code built its first frame and then kept rows of the old size (seen 2026-12-10, twice): a restarted tab only hides the cursor, and its first frame clears the old screen in the same write
    let restarted = std::env::var("LLM_HARNESS_DESK_PARENT").map(|v| !v.is_empty()).unwrap_or(false);
    let mut clear = restarted;
    let mut restore: Option<f64> = (desk && real && cfg!(windows) && !restarted).then(|| now() + 5.0);
    let saved = if real && !cfg!(windows) { stty(&["-g"]) } else { None };
    let mut term = TuiTerm { real, saved, keep_alt: restarted, title: session.to_string() };
    let mut base_font: Option<i64> = None;
    let win_group = desk_window_group(ws);
    let (mut lay, mut last_frame, mut next_key): (Option<(u64, Rows)>, Option<String>, Option<String>) = (None, None, None);
    let (mut rep, mut geo_at, mut restart, mut again) = (None, 0.0, false, false);
    term.screen(out, true);
    let result = loop {
        if real && desk_code_stamp() != stamp {
            // Comment (decision): leaving the full screen before the new code takes it again flashed the tab black (2026-12-10); a restart keeps it
            restart = true;
            break "restart";
        }
        if desk && real && super::deskopen::desk_close_asked(session) {
            break "quit";
        }
        let guide_now = desk_guide_open(Some(&mut cache));
        if !st["guide"].is_null() && st["guide"] != json!(guide_now) {
            clear = true;
        }
        st["guide"] = json!(guide_now);
        st["focus"] = json!(desk_focus_on(Some(&mut cache)));
        let entries = match watch.as_mut() {
            Some(look) => {
                let v = look(&mut cache);
                st["watch"] = json!({"head": v.head, "aim": v.aim, "status": v.status});
                v.entries
            }
            None => desk_entries(session, ws, &mut cache),
        };
        let fresh: Vec<&DeskEntry> = entries.iter().filter(|e| e.waiting && !seen.contains(&e.key)).collect();
        seen.extend(fresh.iter().map(|e| e.key.clone()));
        // Comment (invariant): y runs only a script the user has had in view: the pinned one, which only its own answer or s changes; one that arrives meanwhile changes only the count
        if desk && !entries.iter().any(|e| e.waiting && st["pin"].as_str() == Some(e.key.as_str())) {
            super::deskscreen::desk_pin(&mut st, entries.iter().find(|e| e.waiting));
        }
        if let Some(f0) = fresh.first() {
            if real {
                desk_notify(session, f0.item.as_ref().unwrap_or(&Value::Null));
            }
            if real && st.get("focus").map(truthy).unwrap_or(true) {
                desk_raise_window(session, Some(&mut *out));
            }
        }
        let (cols, lines) = term_size();
        let mut frame = desk_frame(&st, &mut lay, session, &entries, Some(cols), Some(lines));
        let tgt = if frame.waiting.is_empty() { Value::Null } else { frame.target.as_ref().and_then(|t| t.item.as_ref()).map(|i| vget(i, "id").clone()).unwrap_or(Value::Null) };
        if &tgt != vget(&st, "_armed_for") {
            st["_armed_for"] = tgt;
            st["_armed_at"] = json!(now());
        }
        if desk && real && cfg!(windows) {
            let front = desk_in_front(session, &mut st);
            st["_front_at"] = if front { if truthy(vget(&st, "_front_at")) { st["_front_at"].clone() } else { json!(now()) } } else { Value::Null };
        }
        // Comment (decision): after the owner resized the window, the terminal's re-wrapped leftovers stayed until a second resize (2026-12-10): a new size clears the screen before the frame, and every frame clears below its last row
        let resized = size != (cols, lines);
        let cleared = resized || std::mem::take(&mut clear);
        if cleared {
            size = (cols, lines);
            frame.text = format!("\x1b[H\x1b[2J{}", frame.text);
        }
        // Comment (decision): writing rows without synchronized output caused a visible flash on y confirmation in Windows Terminal (2026-12-11); DEC Mode 2026 (?2026h/?2026l) swaps the frame atomically and unchanged frames skip redraw
        // Comment (workaround): owner 2026-12-27: a review's bar stood without its last row, the row of the frame before ("nothing waits for your answer") in its place, and stayed so, since an unchanged frame is never drawn again; what lost the row in Windows Terminal is not known, so the bar of each new frame is drawn once more at the next look, each row at its own place on the screen
        let changed = cleared || last_frame.as_deref() != Some(frame.text.as_str());
        if !changed && std::mem::take(&mut again) {
            let first = frame.header.len() + frame.body.len() + 1;
            let bar: String = frame.foot.iter().enumerate().filter(|(i, _)| first + i <= lines).map(|(i, r)| format!("\x1b[{};1H{r}\x1b[0m\x1b[K", first + i)).collect();
            let _ = write!(out, "\x1b[?2026h{bar}\x1b[?2026l");
            let _ = out.flush();
        }
        if changed {
            again = true;
            let _ = write!(out, "\x1b[?2026h{}\x1b[?2026l", frame.text);
            let _ = out.flush();
            last_frame = Some(frame.text.clone());
        }
        if let Some(r) = restore {
            if desk_restore_view(session, &mut st, &mut base_font, Some(&win_group)) || now() > r {
                restore = None;
            }
        } else if desk && real && cfg!(windows) && now() - geo_at > 2.0 {
            geo_at = now();
            desk_window_remember(session, Some(&win_group));
        }
        for k in &frame.win {
            if frame.ends.get(k).copied().unwrap_or(1 << 30) < frame.top + frame.height {
                seen_end.insert(k.clone());
            }
        }
        let running = entries.iter().find(|e| e.running);
        let fed = next_key.take();
        let fed_some = fed.is_some();
        let Some(key) = fed.or_else(|| read_key(if desk && running.is_some() { 0.1 } else { 0.4 })) else { continue };
        if (key == "y" || key == "n") && vget(&st, "_typed_key").as_str() == Some(key.as_str()) {
            st["_prev_typed"] = json!(fget(&st, "_run_before", -1e9));
        } else {
            let t = fget(&st, "_typed_at", -1e9);
            st["_prev_typed"] = json!(t);
            st["_run_before"] = json!(t);
        }
        let printable = key.chars().count() == 1 && !key.chars().next().unwrap().is_control();
        if printable {
            st["_typed_key"] = json!(key);
        }
        if real && !fed_some {
            // Comment (decision): owner 2026-12-15: input the desk takes as no key (the rest of a terminal reply, a digit, a ;) did not count as typing, so a y right after it read as a key pressed on its own; any console input before an answer now counts
            let prev = DESK_RAW.lock().unwrap().prev;
            st["_prev_typed"] = json!(fget(&st, "_prev_typed", -1e9).max(prev));
        }
        // Comment (decision): owner 2026-12-23: skipping has to be quick: input up to and including s does not count as typing before the next answer; the prompt s shows still takes none for SKIP_ARM_S, so a typed word cannot answer it
        if fget(&st, "_prev_typed", -1e9) <= fget(&st, "_skip_at", -2e9) {
            st["_prev_typed"] = json!(-1e9);
        }
        if printable {
            st["_typed_at"] = json!(now());
        }
        if key == "q" {
            break "quit";
        }
        if let Some(m) = st.as_object_mut() {
            m.remove("note");
        }
        let k = key.as_str();
        if !desk && NOT_IN_WATCH.contains(&k) {
            st["note"] = json!(format!("{k} does nothing here: this window only shows what the swarm does; answers go in the chat's desk tab"));
            continue;
        }
        if k == "h" {
            st["guide"] = json!(desk_guide_toggle());
            cache.prefs_mt = None;
            clear = true;
            continue;
        }
        if k == "f" {
            st["focus"] = json!(desk_focus_toggle());
            cache.focus_mt = None;
            continue;
        }
        if ["+", "-", "0"].contains(&k) {
            resize_text(k, real, desk.then_some(session), &mut base_font);
            clear = true;
            continue;
        }
        if k == "l" {
            // Comment (decision): the owner asked for desk tabs combined as Windows Terminal split panes as they appear (2026-12-14); no documented interface reads a window's live pane layout, so the arrangement is a preference applied when each new desk opens, not something observed
            let l = if desk_join_mode() == "split" { "tabs" } else { "split" };
            desk_pref_set(&json!({"layout": l}));
            st["note"] = json!(format!("new desk tabs of this project now open as {}", if l == "split" { "split panes of the focused tab" } else { "tabs of their own" }));
            continue;
        }
        if k == "t" {
            // Comment (decision): the owner wanted to type something to the chat from the tab, reusing the menu's tell (2026-12-10): t opens a line at the bottom, so y and n stay single keys; the chat sees it at its next run, as with --tell
            let _ = out.write_all(b"\r\x1b[2K\x1b[?25h");
            let _ = out.flush();
            term.raw(false);
            let msg = ask_line(&format!("  tell chat {session} (Enter sends it, an empty line cancels): ")).unwrap_or_default();
            let _ = out.write_all(b"\x1b[?25l");
            term.raw(true);
            if !msg.is_empty() {
                tell_chat(session, &msg);
                st["note"] = json!(format!("told chat {session}; it sees this at its next harness run"));
            }
            continue;
        }
        if k == "e" {
            let runs: Vec<&DeskEntry> = entries.iter().filter(|e| e.running).collect();
            let on_screen: Vec<&&DeskEntry> = runs.iter().filter(|e| frame.win.contains(&e.key)).collect();
            // Comment (invariant): e never guesses which of several runs to stop: it takes the only one, or the only one on screen
            let pick = if runs.len() == 1 { runs.first() } else if on_screen.len() == 1 { on_screen.first().copied() } else { None };
            if !runs.is_empty() {
                let note = match pick {
                    Some(r) => desk_stop_run(r.item.as_ref().unwrap_or(&Value::Null)),
                    None => format!("e not taken: {} runs are going; scroll until only the one to stop is on screen, then press e", runs.len()),
                };
                desk_log_line(&format!("[e: {note}]"));
                st["note"] = json!(note);
                continue;
            }
        }
        let answer = k == "y" || k == "n" || DESK_REVIEW_KEYS.contains(&k);
        let waiting = !frame.waiting.is_empty();
        // Comment (decision): owner 2026-12-15: y pressed again and again for 15 seconds did nothing and said nothing; every answer key the desk does not take now says why on screen, with its numbers, and the same line goes to the key log
        if answer && waiting && desk_key_too_soon(&st, None) {
            let why = desk_too_soon_reason(&st, None);
            st["note"] = json!(format!("{k} not taken: {why}; wait a moment and press it once"));
            desk_log_line(&format!("[ignored {k}: {why}]"));
            continue;
        }
        if running.is_some() && answer && !waiting && frame.shown.iter().any(|e| e.queued) {
            st["note"] = json!(format!("{k} not taken: what is queued waits for the run that touches the same; it is taken once that ends"));
            desk_log_line(&format!("[ignored {k}: a run is going]"));
            continue;
        }
        let target = if waiting { frame.target.clone() } else { None };
        if let Some(t) = &target {
            let mut item = t.item.clone().unwrap_or(Value::Null);
            if desk_is_review(&item) && DESK_REVIEW_KEYS.contains(&k) {
                let mut choice = k.to_string();
                if ["r", "m", "x"].contains(&k) {
                    let _ = out.write_all(b"\r\x1b[2K\x1b[?25h");
                    let _ = out.flush();
                    term.raw(false);
                    let what = match k { "r" => "roll back to commit", "m" => "merge the earlier work", _ => "delete the earlier branch" };
                    let ans = ask_line(&format!("  {what} ({}; Enter cancels): ", if k == "r" { "a number from the list" } else { "b1, b2 and so on" })).unwrap_or_default();
                    let _ = out.write_all(b"\x1b[?25l");
                    term.raw(true);
                    if ans.is_empty() {
                        continue;
                    }
                    choice = format!("{k} {ans}");
                }
                desk_mark_answer(&mut item, &st, None);
                run_here(&item, Some(&choice), &mut cache, &mut st, real);
                continue;
            }
        }
        if (k == "y" || k == "n") && waiting {
            // Comment (decision): y once required a second press to scroll through long scripts or jump to a waiting script (2026-12-11); y/n now act immediately on the script on screen, and g stays the separate key to jump to what waits
            let Some(t) = frame.target.clone() else { continue };
            let mut item = t.item.clone().unwrap_or(Value::Null);
            if k == "y" {
                desk_mark_answer(&mut item, &st, None);
            }
            if k == "n" {
                push_capture();
                desk_act(&item, "n", false, None, None);
                let _ = pop_capture();
                continue;
            }
            if desk_runs_in_view(&item) {
                run_here(&item, None, &mut cache, &mut st, real);
                continue;
            }
            if truthy(vget(&item, "console")) || truthy(vget(&item, "argv")) {
                console_run(&item, session, &frame, &mut *out, &term, &mut *read_key);
                desk_flush_keys();
                st["outputs"] = json!(true);
                st["follow"] = json!(true);
                clear = true;
                last_frame = None;
                continue;
            }
            term.screen(out, false);
            let what = match vget(&item, "argv").as_array() {
                Some(a) if !a.is_empty() => a.iter().map(py_str).collect::<Vec<_>>().join(" "),
                _ => "its command".to_string(),
            };
            println!("\n{}", paint(&format!("=== running {what} from chat {session} as you; answer its questions here ==="), "1;36"));
            desk_act(&item, "y", false, None, None);
            term.any_key("press Enter to go back to the desk", &mut *read_key);
            desk_flush_keys();
            last_frame = None;
            term.screen(out, true);
            continue;
        }
        let rows_n = frame.rows.len();
        let follow = truthy(vget(&st, "follow"));
        if k == "v" && rows_n > 0 {
            // Comment (decision): the owner wanted scroll-select copy inside the desk tab (2026-12-11); v starts/cancels visual line selection extending across scrolling, and c copies the highlighted range
            if truthy(vget(&st, "sel")) {
                st["sel"] = Value::Null;
            } else {
                let cur = if follow { (rows_n - 1).min(frame.top + frame.height - 1) } else { frame.top };
                st["sel"] = json!([cur, cur]);
            }
            continue;
        }
        if k == "esc" && truthy(vget(&st, "sel")) {
            st["sel"] = Value::Null;
            continue;
        }
        if k == "s" {
            match super::deskscreen::desk_next_prompt(&st, &frame.waiting).cloned() {
                Some(e) => {
                    super::deskscreen::desk_pin(&mut st, Some(&e));
                    st["_armed_for"] = e.item.as_ref().map_or(Value::Null, |i| vget(i, "id").clone());
                    st["_armed_at"] = json!(now() - *super::deskguard::DESK_ARM_S + SKIP_ARM_S);
                    st["_skip_at"] = json!(now());
                }
                None => st["note"] = json!(if frame.waiting.is_empty() { "nothing waits for your answer; b opens the mouse scrollback" } else { "no other prompt waits; b opens the mouse scrollback" }),
            }
            continue;
        }
        // Comment (decision): b was s until 2026-12-23, when the owner gave s to the next prompt
        if k == "b" && rows_n > 0 {
            // Comment (decision): alt-screen disables native Windows Terminal mouse drag-scroll selection (2026-12-11); s dumps the view to the real main scrollback buffer so left-mouse drag + scroll works natively, then Enter returns
            st["sel"] = Value::Null;
            term.screen(out, false);
            let _ = out.write_all(b"\x1b[H\x1b[2J");
            for r in &frame.rows[rows_n.saturating_sub(2000)..] {
                let _ = write!(out, "{}\x1b[0m\r\n", r.2);
            }
            let _ = out.flush();
            term.any_key("native scrollback: hold left-mouse + scroll to select & copy (Ctrl+C / right-click), then press Enter to return to the desk", &mut *read_key);
            desk_flush_keys();
            last_frame = None;
            term.screen(out, true);
            continue;
        }
        if k == "c" && rows_n > 0 {
            if let Some(sel) = vget(&st, "sel").as_array().filter(|a| a.len() >= 2) {
                let v: Vec<i64> = sel.iter().map(py_int).collect();
                let (lo, hi) = (v.iter().min().unwrap().max(&0).to_owned(), (*v.iter().max().unwrap()).min(rows_n as i64 - 1));
                let txt = (lo..=hi).map(|i| ANSI_RE.replace_all(&frame.rows[i as usize].2, "").replace('\r', "")).collect::<Vec<_>>().join("\n");
                let (ok, how) = copy_to_clipboard(&txt, None);
                st["sel"] = Value::Null;
                st["note"] = json!(if ok { format!("copied {} selected line(s) ({} chars) to {}", hi - lo + 1, txt.chars().count(), how) } else { format!("could not copy: {how}") });
            } else {
                let pick = &frame.rows[if follow { (rows_n - 1).min(frame.top + frame.height - 1) } else { frame.top }];
                if let Some(ent) = frame.shown.iter().find(|e| e.key == pick.0) {
                    let txt = desk_entry_plain(ent);
                    let (ok, how) = copy_to_clipboard(&txt, None);
                    st["note"] = json!(if ok { format!("copied entry ({} lines, {} chars) to {}", txt.matches('\n').count() + 1, txt.chars().count(), how) } else { format!("could not copy: {how}") });
                }
            }
            continue;
        }
        if k == "i" && !truthy(vget(&st, "pyg")) {
            term.screen(out, false);
            let err = pygments_install();
            st["pyg"] = json!(pygments_ready());
            cache = DeskCache::default();
            term.any_key(&format!("{}; press Enter to go back to the desk", pyg_note(&err)), &mut *read_key);
            term.screen(out, true);
            continue;
        }
        // Comment (decision): a held arrow key or the mouse wheel (three arrows a notch) queued one full redraw per key; the keys already waiting are applied together and the screen is drawn once
        let mut key = key.clone();
        loop {
            accel(&key, &mut st, &mut rep);
            let scroll = DESK_SCROLL_KEYS.contains(&key.as_str());
            let sel = vget(&st, "sel").as_array().filter(|a| a.len() >= 2).map(|a| (py_int(&a[0]), py_int(&a[1])));
            if let (Some((a_s, b_s)), true, false) = (sel, scroll, frame.rows.is_empty()) {
                let (h_s, n) = (frame.height as i64, frame.rows.len() as i64);
                let mut step = match key.as_str() { "up" | "k" => Some(-1), "down" | "j" => Some(1), "pgup" => Some(-(h_s - 1)), "pgdn" => Some(h_s - 1), _ => None };
                if ["up", "down", "k", "j"].contains(&key.as_str()) {
                    let mul = if truthy(vget(&st, "_mul")) { py_int(vget(&st, "_mul")) } else { 1 };
                    step = step.map(|s| s * mul.min(h_s / 2).max(1));
                }
                let nb = match key.as_str() { "home" => 0, "end" => n - 1, _ => (b_s + step.unwrap_or(0)).min(n - 1).max(0) };
                st["sel"] = json!([a_s, nb]);
                let top = frame.top as i64;
                if nb < top {
                    st["follow"] = json!(false);
                    st["anchor"] = anchor_json(desk_anchor(&frame.rows, nb, &frame.shown));
                } else if nb >= top + h_s {
                    let nt = (nb - h_s + 1).max(0);
                    let f = nt >= frame.maxtop as i64;
                    st["follow"] = json!(f);
                    if !f {
                        st["anchor"] = anchor_json(desk_anchor(&frame.rows, nt, &frame.shown));
                    }
                }
            } else {
                if ["1", "2", "3", "4", "o", "g"].contains(&key.as_str()) {
                    st["sel"] = Value::Null;
                }
                desk_step(&mut st, &key, &frame);
            }
            let Some(nk) = (if scroll { read_key(0.0) } else { None }) else { break };
            if !DESK_SCROLL_KEYS.contains(&nk.as_str()) {
                next_key = Some(nk);
                break;
            }
            key = nk;
            frame = desk_frame(&st, &mut lay, session, &entries, Some(cols), Some(lines));
        }
    };
    if restart {
        term.raw(false);
    } else {
        term.screen(out, false);
    }
    result.to_string()
}

/// y on a script that needs the console (ssh, sudo, a review): its live output appended under the kept rows, with a retry offer when it failed for want of a password.
fn console_run(item: &Value, session: &str, frame: &DeskFrame, out: &mut dyn Write, term: &TuiTerm, read_key: &mut dyn FnMut(f64) -> Option<String>) {
    // Comment (decision): wiping the screen with \x1b[2J hid all scrolling history during a console/SSH run (2026-12-11); keep the pinned header and existing body rows in view, append the running banner and live output directly below them inside the VT scroll region, and follow the bottom on return so history and output stay together
    // Comment (decision): a whole review opened with y left for a screen of its own and asked for Enter to come back; the owner wants only the live output appended (2026-12-12), so it runs here too, with the console for its questions
    let (_, rows_n) = term_size();
    let hdr = &frame.header;
    let mut hist = frame.body.clone();
    while hist.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
        hist.pop();
    }
    // Comment (decision): owner 2026-12-15: after y the screen went dark, the owner looked away and missed ssh's password prompt again and again; ssh asks at the console itself, so the harness cannot see the prompt, and the whole run is marked instead: a yellow bar here, and Windows Terminal's yellow (paused) progress state on the tab and the taskbar button until the run ends
    let banner = paint(&format!("  PASSWORD? {} from chat {session} runs as you: type any password or key it asks for HERE; the tab and its taskbar button stay yellow until it ends  ", desk_item_summary(item)), "1;30;43");
    let scroll_top = rows_n.min(hdr.len() + 1);
    let avail = rows_n.saturating_sub(hdr.len() + 1).max(1);
    let kept: Vec<String> = hist[hist.len().saturating_sub(avail)..].iter().map(|l| desk_settled_row(l)).collect();
    let cur_row = rows_n.min(hdr.len() + kept.len() + 1);
    let mut s = String::from("\x1b[H");
    for l in hdr.iter().chain(kept.iter()) {
        s.push_str(&format!("{l}\x1b[0m\x1b[K\r\n"));
    }
    let _ = write!(out, "{s}\x1b[J");
    // Comment (decision): in Windows Terminal's alt screen, mouse-wheel scrolling injects ^[[A/^[[B into CONIN$ via Alternate Scroll Mode (?1007h), corrupting ssh/sudo password prompts (2026-12-11); disable ?1007l during console runs and restore ?1007h on return
    let _ = write!(out, "\x1b[?1007l\x1b[{scroll_top};{rows_n}r\x1b[{cur_row};1H\x1b[?25h");
    let _ = write!(out, "\x1b]9;4;4;100\x07{banner}\r\n");
    let _ = out.flush();
    // Comment (decision): Windows ssh.exe alters CONIN$/CONOUT$ modes (leaving VT input on so arrows stop scrolling, or dropping VT output/alt-screen so fixed guides vanish, 2026-12-11); snapshot and restore both handles around the console run
    let win_modes = if term.real { win_console_modes() } else { None };
    term.raw(false);
    loop {
        if !truthy(vget(item, "console")) {
            desk_act(item, "y", false, None, None);
            break;
        }
        let mut shown: Vec<String> = vec![];
        {
            let mut cb = |l: &str| {
                println!("{l}");
                shown.push(l.to_string());
            };
            desk_act(item, "y", true, None, Some(&mut cb));
        }
        if !shown.iter().any(|l| DESK_RUN_FAILED_RE.is_match(l)) || !desk_retry_fits(item, &shown) {
            break;
        }
        // Comment (decision): missed SSH passwords or 120s sshd LoginGraceTime disconnects left the user waiting for the chat to resend the script (2026-12-11); offer instant r/y retry right here
        println!("{}", paint("  the command failed (e.g. missed password / SSH timeout): type r (or y) + Enter to retry now, or Enter to return to the desk", "1;7"));
        let retry = if term.real {
            term.raw(false);
            let a = ask_line("  retry? [r/Enter]: ").unwrap_or_default().trim().to_lowercase();
            a == "r" || a == "y"
        } else {
            matches!(read_key(1.0).as_deref(), Some("r") | Some("y"))
        };
        if !retry {
            break;
        }
        let rp = desk_result_path(item);
        for p in [rp.clone(), format!("{rp}.claim")] {
            let _ = std::fs::remove_file(p);
        }
        println!("\n{}", paint(&format!("=== retrying {} from chat {session} ===", desk_item_summary(item)), "1;36"));
    }
    if win_modes.is_some() {
        win_restore_console_modes(win_modes);
    }
    // Comment (workaround): after the window grew during an ssh run the redraw lost its header and left the bottom of the window empty (2026-12-14, fourth probe: every console API said 59x54), as if the full screen kept the height it had when the run began and the 54-row frame scrolled its top away; ?1049h while already on it does not make a new one, so it is left and entered again to get one of the current size (the owner confirmed the fix the same day)
    let _ = out.write_all(b"\x1b]9;4;0;0\x07\x1b[?1049l\x1b[?1049h\x1b[?1007h\x1b[r\x1b[?25l");
    let _ = out.flush();
    term.raw(true);
}

/// Snapshot Windows STD_INPUT_HANDLE and STD_OUTPUT_HANDLE console modes so an interactive child like ssh.exe cannot leave VT input/output broken. -> (in_mode, out_mode) or None.
pub fn win_console_modes() -> Option<(Option<u32>, Option<u32>)> {
    #[cfg(windows)]
    unsafe {
        let (mut i, mut o) = (0u32, 0u32);
        let oi = win::GetConsoleMode(win::GetStdHandle((-10i32) as u32), &mut i);
        let oo = win::GetConsoleMode(win::GetStdHandle((-11i32) as u32), &mut o);
        return Some(((oi != 0).then_some(i), (oo != 0).then_some(o)));
    }
    #[cfg(not(windows))]
    None
}

/// Restore Windows console input/output modes saved by win_console_modes(), clear stale VT input flags, flush console input, and re-enable VT output processing.
pub fn win_restore_console_modes(modes: Option<(Option<u32>, Option<u32>)>) {
    #[cfg(windows)]
    unsafe {
        let Some((mi, mo)) = modes else { return };
        let (h_in, h_out) = (win::GetStdHandle((-10i32) as u32), win::GetStdHandle((-11i32) as u32));
        if let Some(m) = mi {
            win::SetConsoleMode(h_in, m & !0x0200);
            win::FlushConsoleInputBuffer(h_in);
        }
        if let Some(m) = mo {
            win::SetConsoleMode(h_out, m | 0x0004);
        }
    }
    #[cfg(not(windows))]
    let _ = modes;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accel_and_console_helpers() {
        let mut st = json!({});
        let mut rep = None;
        accel("down", &mut st, &mut rep);
        assert_eq!(st["_mul"], json!(1));
        accel("j", &mut st, &mut rep);
        assert_eq!(st["_mul"], json!(2));
        accel("up", &mut st, &mut rep);
        assert_eq!(st["_mul"], json!(1));
        accel("pgup", &mut st, &mut rep);
        assert!(rep.is_none());
        assert_eq!(win_console_modes(), None);
        assert!(!resize_text("+", true, Some("s"), &mut None));
        assert_eq!(anchor_json(Some(("a".into(), 1, 2, 3.0))), json!(["a", 1, 2, 3.0]));
        assert_eq!(pyg_note("boom"), "Pygments was not installed: boom");
        let mut o = OutStream;
        push_capture();
        let _ = o.write_all(b"hi");
        assert_eq!(pop_capture(), "hi");
    }
}
