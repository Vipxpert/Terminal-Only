// /llm_harness/rust/crates/harness-core/src/engine/r3/focus.rs
// harness.py 17201-17473: whether this run's terminal is in front (xterm focus events on POSIX, the foreground window on Windows), one-key answers at the terminal (ask_key), and copying the run's output to the clipboard (offer_copy).

use super::stubs::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::bytes::Regex as BRegex;
use serde_json::{json, Value};
use std::io::{IsTerminal, Read, Write};
use std::path::Path;
use std::sync::{LazyLock, Mutex};

#[cfg(target_os = "linux")]
pub mod tio {
    /// glibc's struct termios on Linux.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Termios {
        pub c_iflag: u32,
        pub c_oflag: u32,
        pub c_cflag: u32,
        pub c_lflag: u32,
        pub c_line: u8,
        pub c_cc: [u8; 32],
        pub c_ispeed: u32,
        pub c_ospeed: u32,
    }
    extern "C" {
        pub fn tcgetattr(fd: i32, t: *mut Termios) -> i32;
        pub fn tcsetattr(fd: i32, act: i32, t: *const Termios) -> i32;
        pub fn tcflush(fd: i32, q: i32) -> i32;
    }
    pub const ICANON: u32 = 0o2;
    pub const ECHO: u32 = 0o10;
    pub const TCSANOW: i32 = 0;
    pub const TCSADRAIN: i32 = 1;
    pub const TCIFLUSH: i32 = 0;
    pub const VTIME: usize = 5;
    pub const VMIN: usize = 6;
    pub const O_NONBLOCK: i32 = 0o4000;

    pub fn get(fd: i32) -> Option<Termios> {
        let mut t: Termios = unsafe { std::mem::zeroed() };
        if unsafe { tcgetattr(fd, &mut t) } == 0 { Some(t) } else { None }
    }
}

#[cfg(windows)]
mod win {
    // Comment (invariant): match the isize HWND signature used in deskalert.rs, deskguard.rs, and deskwin.rs so harness-core has no clashing extern declarations on Windows.
    #[link(name = "user32")]
    extern "system" {
        pub fn GetForegroundWindow() -> isize;
        pub fn GetWindowThreadProcessId(h: isize, pid: *mut u32) -> u32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        pub fn GetConsoleWindow() -> isize;
    }
    extern "C" {
        pub fn _getwch() -> u16;
    }
}

/// Python's TTY_FOCUS dict: DECSET 1004 focus reporting on /dev/tty while a run lasts.
// Comment (workaround): termios is reached by FFI on Linux only (std has no termios and no crate may be added); on other POSIX systems focus reporting and the one-key prompt stay off, as if no terminal answered
pub struct TtyFocus {
    pub active: bool,
    pub fd: Option<std::fs::File>,
    #[cfg(target_os = "linux")]
    pub old: Option<tio::Termios>,
    pub buf: Vec<u8>,
    pub focused: Option<bool>,
    pub reason: String,
}

pub static TTY_FOCUS: LazyLock<Mutex<TtyFocus>> = LazyLock::new(|| {
    Mutex::new(TtyFocus {
        active: false,
        fd: None,
        #[cfg(target_os = "linux")]
        old: None,
        buf: vec![],
        focused: None,
        reason: String::new(),
    })
});

/// Scan raw TTY bytes for xterm DECSET 1004 focus events in arrival order; keep any trailing incomplete ESC or ESC [ prefix for the next read.
pub fn parse_focus_events(buf: &[u8], focused: Option<bool>, reason: &str) -> (Option<bool>, String, Vec<u8>) {
    static RX: LazyLock<BRegex> = LazyLock::new(|| BRegex::new(r"\x1b\[([IO])").unwrap());
    let (mut focused, mut reason) = (focused, reason.to_string());
    for c in RX.captures_iter(buf) {
        if &c[1] == b"I" {
            focused = Some(true);
            reason = "terminal focus event".into();
        } else {
            focused = Some(false);
            reason = String::new();
        }
    }
    let tail = if buf.ends_with(b"\x1b[") { b"\x1b[".to_vec() } else if buf.ends_with(b"\x1b") { b"\x1b".to_vec() } else { vec![] };
    (focused, reason, tail)
}

fn env_set(k: &str) -> bool {
    env(k).map(|v| !v.is_empty()).unwrap_or(false)
}

/// Enable xterm DECSET 1004 focus reporting on /dev/tty with ECHO/ICANON off (keeping ISIG for Ctrl-C).
pub fn start_tty_focus(resume: bool) {
    let mut st = TTY_FOCUS.lock().unwrap();
    if cfg!(windows) || st.active || env_set("LLM_HARNESS_NO_COPY") || env_set("LLM_HARNESS_NO_PROMPT") || !std::io::stdout().is_terminal() {
        return;
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        use std::os::unix::io::AsRawFd;
        let Ok(mut f) = std::fs::OpenOptions::new().read(true).write(true).custom_flags(tio::O_NONBLOCK).open("/dev/tty") else { return };
        let fd = f.as_raw_fd();
        let Some(old) = tio::get(fd) else { return };
        let mut cur = old;
        // Comment (constraint): suppress ICANON and ECHO while focus reporting is on so \033[O / \033[I never echo as ^[[O^[[I on screen, while keeping ISIG so Ctrl-C still raises SIGINT
        cur.c_lflag &= !(tio::ICANON | tio::ECHO);
        unsafe { tio::tcsetattr(fd, tio::TCSANOW, &cur) };
        if f.write_all(b"\x1b[?1004h").is_err() {
            return;
        }
        if !resume {
            let is_ssh = (env_set("SSH_CONNECTION") || env_set("SSH_TTY")) && !env_set("TMUX");
            st.focused = if is_ssh { Some(true) } else { None };
            st.reason = if is_ssh { "SSH terminal stayed focused".into() } else { String::new() };
            st.buf.clear();
        }
        st.active = true;
        st.fd = Some(f);
        st.old = Some(old);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = resume;
}

fn poll_locked(st: &mut TtyFocus) {
    if !st.active {
        return;
    }
    let Some(f) = st.fd.as_mut() else { return };
    let mut chunks: Vec<u8> = vec![];
    let mut b = [0u8; 1024];
    loop {
        match f.read(&mut b) {
            Ok(0) => break,
            Ok(n) => chunks.extend_from_slice(&b[..n]),
            Err(_) => break,
        }
    }
    if !chunks.is_empty() {
        let mut all = st.buf.clone();
        all.extend(chunks);
        let (fo, re, tail) = parse_focus_events(&all, st.focused, &st.reason);
        st.focused = fo;
        st.reason = re;
        st.buf = tail;
    }
}

/// Read any non-blocking bytes from /dev/tty while DECSET 1004 is active and update focus state.
pub fn poll_tty_focus() {
    poll_locked(&mut TTY_FOCUS.lock().unwrap());
}

/// Disable DECSET 1004, harvest final focus events, and restore original /dev/tty termios.
pub fn stop_tty_focus(keep_state: bool) {
    let mut st = TTY_FOCUS.lock().unwrap();
    if !st.active {
        return;
    }
    poll_locked(&mut st);
    if let Some(f) = st.fd.as_mut() {
        let _ = f.write_all(b"\x1b[?1004l");
    }
    poll_locked(&mut st);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::io::AsRawFd;
        if let (Some(f), Some(old)) = (st.fd.as_ref(), st.old.as_ref()) {
            unsafe { tio::tcsetattr(f.as_raw_fd(), tio::TCSADRAIN, old) };
        }
        st.old = None;
    }
    st.fd = None;
    st.active = false;
    st.buf.clear();
    if !keep_state {
        st.focused = None;
        st.reason.clear();
    }
}

/// (focused, why): True when the window in front is this run's own terminal.
pub fn terminal_has_focus() -> (bool, String) {
    if !cfg!(windows) {
        let mut st = TTY_FOCUS.lock().unwrap();
        poll_locked(&mut st);
        if st.focused == Some(true) {
            return (true, if st.reason.is_empty() { "terminal focus event".into() } else { st.reason.clone() });
        }
        return (false, String::new());
    }
    #[cfg(windows)]
    unsafe {
        let front = win::GetForegroundWindow();
        if front == 0 {
            return (false, String::new());
        }
        if front == win::GetConsoleWindow() {
            return (true, "console window".into());
        }
        let mut owner: u32 = 0;
        win::GetWindowThreadProcessId(front, &mut owner);
        if owner != 0 && ancestors(std::process::id(), &process_parents()).contains(&owner) {
            return (true, format!("terminal program {owner}"));
        }
    }
    (false, String::new())
}

pub static AUTO_COPY: Mutex<bool> = Mutex::new(false);

fn alias_of(aliases: &[(&str, &str)], ch: &str) -> Option<String> {
    aliases.iter().find(|(a, _)| *a == ch).map(|(_, k)| k.to_string())
}

/// Wait at the terminal for one of the keys in keys (lowercase letters), without Enter; aliases map other characters to a key; Esc and Ctrl-C return the last key (the way out). None when no one is there.
pub fn ask_key(prompt: &str, keys: &str, aliases: &[(&str, &str)]) -> Option<String> {
    if env_set("LLM_HARNESS_NO_PROMPT") || agent_mode() || !std::io::stdout().is_terminal() {
        return None;
    }
    let way_out = keys.chars().last()?.to_string();
    #[cfg(windows)]
    {
        let mut fo = std::fs::OpenOptions::new().write(true).open("CONOUT$").ok()?;
        drain_console(&fo);
        let _ = fo.write_all(prompt.as_bytes());
        let _ = fo.flush();
        let key = loop {
            let ch = char::from_u32(unsafe { win::_getwch() } as u32).unwrap_or('\u{0}');
            if ch == '\u{0}' || ch == '\u{e0}' {
                unsafe { win::_getwch() };
            } else if ch == '\x03' || ch == '\x1b' {
                break way_out.clone();
            } else if let Some(k) = alias_of(aliases, &ch.to_string()) {
                break k;
            } else if keys.contains(&ch.to_lowercase().to_string()) {
                break ch.to_lowercase().to_string();
            }
        };
        let _ = fo.write_all(format!("{}\n", key.to_uppercase()).as_bytes());
        return Some(key);
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::io::AsRawFd;
        let mut f = std::fs::OpenOptions::new().read(true).write(true).open("/dev/tty").ok()?;
        let fd = f.as_raw_fd();
        let old = tio::get(fd)?;
        let mut cb = old;
        cb.c_lflag &= !(tio::ICANON | tio::ECHO);
        cb.c_cc[tio::VMIN] = 1;
        cb.c_cc[tio::VTIME] = 0;
        unsafe {
            tio::tcsetattr(fd, tio::TCSANOW, &cb);
            tio::tcflush(fd, tio::TCIFLUSH);
        }
        let _ = f.write_all(prompt.as_bytes());
        let mut b = [0u8; 1];
        let key = loop {
            let n = f.read(&mut b).unwrap_or(0);
            let ch = if n == 0 { String::new() } else { String::from_utf8(b.to_vec()).unwrap_or_default() };
            if n == 0 || ch == "\x1b" {
                break way_out.clone();
            } else if let Some(k) = alias_of(aliases, &ch) {
                break k;
            } else if !ch.is_empty() && keys.contains(&ch.to_lowercase()) {
                break ch.to_lowercase();
            }
        };
        unsafe { tio::tcsetattr(fd, tio::TCSADRAIN, &old) };
        let _ = f.write_all(format!("{}\n", key.to_uppercase()).as_bytes());
        return Some(key);
    }
    #[allow(unreachable_code)]
    {
        let _ = (prompt, aliases, way_out);
        None
    }
}

/// 12,345: Python's format(n, ",").
pub fn commas(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// At a real terminal, copy the whole output of this run to the clipboard so it can be pasted straight into the chat.
pub fn offer_copy(paste_to: Option<&str>) {
    if env_set("LLM_HARNESS_NO_COPY") || env_set("LLM_HARNESS_NO_PROMPT") || !std::io::stdout().is_terminal() {
        return;
    }
    let mut text = stdout_text();
    if text.trim().is_empty() {
        return;
    }
    let tail = unfinished_tail(&text);
    if !tail.is_empty() {
        println!("{tail}");
        text = stdout_text();
    }
    // Comment (decision): a replay is instant and a terminal still in front means the user is looking at it, so there is nothing to wait for; a terminal left in the background waits, so the clipboard is never replaced behind the user's back
    let mode = env("LLM_HARNESS_COPY").unwrap_or_default().to_lowercase();
    let auto = *AUTO_COPY.lock().unwrap();
    let why = if auto {
        "after a replay".to_string()
    } else if mode == "auto" {
        "LLM_HARNESS_COPY=auto".into()
    } else if mode != "ask" {
        let (focused, reason) = terminal_has_focus();
        if focused { format!("the terminal is in front: {reason}") } else { String::new() }
    } else {
        String::new()
    };
    stop_tty_focus(false);
    if why.is_empty() && ask_key("\nPress C or Enter to copy this output to the clipboard, X to skip: ", "cx", &[("\r", "c"), ("\n", "c")]).as_deref() != Some("c") {
        return;
    }
    let (ok, how) = copy_to_clipboard(&text, None);
    if !ok {
        println!("  [NOT COPIED] {how}. Select the output by hand.");
        return;
    }
    let (tok, sess_tok, bucket_tok, proj_tok, pastes, bkey, sess) = record_copied_tokens(&text, auto, None, None);
    let scope_part = if bucket_tok != proj_tok { format!("~{} tok {bkey}, ~{} tok project total", commas(bucket_tok), commas(proj_tok)) } else { format!("~{} tok project total [{bkey}]", commas(proj_tok)) };
    println!("  [COPIED] {} characters (~{} tok this paste, ~{} tok session {sess}, {scope_part} across {pastes} paste{}) via {how}{}.", clen(&text), commas(tok), commas(sess_tok), if pastes == 1 { "" } else { "s" }, if why.is_empty() { String::new() } else { format!(" (without asking: {why})") });
    // Comment (decision): the owner wants the last line to say where the paste goes: the session's chat URL when one is on file; this line and [COPIED] print after the copy, so neither is in the pasted text
    let rec = if sess.is_empty() { json!({}) } else { vget(&load_json(Path::new(&sessions_path()), json!({})), &sess).clone() };
    let link = vget(&rec, "link").as_str();
    let mut target = match paste_to {
        Some(p) => p.to_string(),
        None => if valid_link(link) { format!("the chat at {}", link.unwrap_or("").trim()) } else { "the chat you are working with".into() },
    };
    // Comment (decision): the owner asked that a split's output name both places it goes: the chat that split, and the new chat that sends the first script it carries
    let nu: Vec<String> = NEW_UNCLAIMED.lock().unwrap().iter().map(vtext).collect();
    if !nu.is_empty() && paste_to.is_none() {
        target += &format!(", and a new chat to claim the split session{} ({})", if nu.len() > 1 { "s" } else { "" }, nu.join(", "));
    }
    let hint = reply_rerun_hint(&sess);
    if !hint.is_empty() {
        target += &format!("; {hint}");
    }
    println!("\nPASTE IT INTO: {target}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_bits() {
        assert_eq!(parse_focus_events(b"x\x1b[Iy\x1b[O\x1b[I", None, ""), (Some(true), "terminal focus event".to_string(), vec![]));
        assert_eq!(parse_focus_events(b"\x1b[O\x1b[", Some(true), "r"), (Some(false), String::new(), b"\x1b[".to_vec()));
        assert_eq!(parse_focus_events(b"ab\x1b", None, ""), (None, String::new(), b"\x1b".to_vec()));
        assert_eq!(commas(1234567), "1,234,567");
        assert_eq!(commas(999), "999");
        assert_eq!(commas(-1000), "-1,000");
    }
}
