// /llm_harness/rust/crates/harness-core/src/engine/r2/deskguard.rs
// harness.py 10730-10985: the desk tab's close log, the answer-key guards (arm delay, key bursts, window in front) and the answer record, the console retry, PowerShell quoting refusals, console programs, queueing, take-back, @DESK --run and an off-list @RUN sent alone, and a cancel told to the chat.

use super::desk::*;
use super::deskact::*;
use super::deskopen::*;
use super::deskproxy::*;
use super::deskreview::*;
use super::deskwin::*;
use super::pyutil::*;
use super::scopes::*;
use super::sessions::*;
use super::state::*;
use super::stubs::*;
use super::CURRENT_SESSION;
use crate::engine::common::*;
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{LazyLock, Mutex};

#[cfg(windows)]
mod win {
    #[link(name = "user32")]
    extern "system" {
        pub fn GetForegroundWindow() -> isize;
        pub fn GetWindowTextW(h: isize, buf: *mut u16, n: i32) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        pub fn SetConsoleCtrlHandler(h: Option<unsafe extern "system" fn(u32) -> i32>, add: i32) -> i32;
    }
    pub fn title(h: isize, n: usize) -> String {
        let mut buf = vec![0u16; n];
        let got = unsafe { GetWindowTextW(h, buf.as_mut_ptr(), n as i32) };
        String::from_utf16_lossy(&buf[..got.max(0) as usize])
    }
}

/// The desk tab's raw console input: each (time, text, key), and the times of the last two keys.
pub struct DeskRaw {
    pub log: Vec<(f64, String, Value)>,
    pub prev: f64,
    pub last: f64,
}
// Comment (order): Python defines DESK_RAW at harness.py 12414; it lives here because desk_answer_context reads it first
pub static DESK_RAW: LazyLock<Mutex<DeskRaw>> = LazyLock::new(|| Mutex::new(DeskRaw { log: vec![], prev: -1e9, last: -1e9 }));

static CLOSE_SESSION: Mutex<String> = Mutex::new(String::new());

#[cfg(windows)]
unsafe extern "system" fn on_console_event(ev: u32) -> i32 {
    let what = match ev {
        0 => "Ctrl+C".to_string(),
        1 => "Ctrl+Break".to_string(),
        2 => "its window or tab was closed".to_string(),
        5 => "the user signed out".to_string(),
        6 => "Windows shut down".to_string(),
        n => n.to_string(),
    };
    let s = CLOSE_SESSION.lock().map(|g| g.clone()).unwrap_or_default();
    desk_exit_log(&s, &format!("console event: {what}"));
    0
}

/// On Windows, note in the tab's log the console event that ends it before Windows ends the process, which runs none of the program's own exit code.
pub fn desk_watch_close(session: &str) {
    // Comment (decision): another project's tab vanished again and again with nothing in its log (2026-12-11): closing a console ends the process without an exception, so only a console handler can say it was a close and not a kill
    if !cfg!(windows) {
        return;
    }
    if let Ok(mut g) = CLOSE_SESSION.lock() {
        *g = session.to_string();
    }
    #[cfg(windows)]
    unsafe {
        win::SetConsoleCtrlHandler(Some(on_console_event), 1);
    }
}

fn env_f(k: &str) -> Option<f64> {
    std::env::var(k).ok().filter(|v| !v.is_empty()).and_then(|v| v.parse().ok())
}

pub static DESK_ARM_S: LazyLock<f64> = LazyLock::new(|| env_f("LLM_HARNESS_DESK_ARM").unwrap_or(1.5));
pub static DESK_BURST_S: LazyLock<f64> = LazyLock::new(|| env_f("LLM_HARNESS_DESK_BURST").unwrap_or(if *DESK_ARM_S != 0.0 { 0.8 } else { 0.0 }));

fn st_f(st: &Value, k: &str, d: f64) -> f64 {
    match st.get(k) {
        None | Some(Value::Null) => d,
        Some(v) => py_float(v),
    }
}

/// st.get("_front_at", 0): None when the key holds None.
fn st_front(st: &Value) -> Option<f64> {
    match st.get("_front_at") {
        None => Some(0.0),
        Some(Value::Null) => None,
        Some(v) => Some(py_float(v)),
    }
}

/// Write into the queued item how its answer key came, so the chat's 'approved with y' line says it.
pub fn desk_mark_answer(item: &mut Value, st: &Value, now: Option<f64>) {
    // Comment (decision): owner 2026-12-15: asked whether they pressed y for a run reported 'approved with y', the owner could only say 'maybe'; the record now says how the key came
    let now = now.unwrap_or_else(crate::engine::common::now);
    let prev = st_f(st, "_prev_typed", -1e9);
    let front = st_front(st).unwrap_or(0.0);
    let mut a = format!(
        "the key came {:.1}s after the script showed, {}{}",
        now - st_f(st, "_armed_at", now),
        if prev > 0.0 { format!("{:.1}s after the key before it", now - prev) } else { "with no key before it".to_string() },
        if front != 0.0 { format!(", the tab's window in front for {:.1}s", now - front) } else { String::new() }
    );
    a.push_str(&desk_answer_context(st, now));
    item["answered"] = json!(a);
    let _ = save_json(Path::new(&desk_item_path(item)), item);
}

/// The line the chat reads for a run the user approved in the tab, with how the key came when the tab recorded it.
pub fn desk_answer_label(item: &Value) -> String {
    let a = vget(item, "answered");
    if a.as_str() == Some(super::deskweb::WEB_ANSWER) {
        return format!("the chat's script {}, approved with y {}", py_str(vget(item, "id")), super::deskweb::WEB_ANSWER);
    }
    format!("the chat's script {}, approved with y in its desk tab{}", py_str(vget(item, "id")), if truthy(a) { format!(" ({})", py_str(a)) } else { String::new() })
}

/// Whether a y, n or review key cannot be an answer to the waiting script (too soon after it showed, after another key, or with the window not in front long enough).
pub fn desk_key_too_soon(st: &Value, now: Option<f64>) -> bool {
    // Comment (decision): the owner was typing elsewhere when a script popped up, and a typed letter cancelled it (2026-12-13): the first DESK_ARM_S seconds after a script shows take no answer keys
    // Comment (decision): owner 2026-12-15: a script that edited, committed, pushed and installed ran 'approved with y' while the owner, with four windows open, saw nothing to confirm; the arm delay counts only from the script showing, so a sentence typed into the risen tab past that delay could answer it; an answer now has to be a key pressed on its own
    if matches!(st.get("_armed_for"), None | Some(Value::Null)) {
        return false;
    }
    let now = now.unwrap_or_else(crate::engine::common::now);
    // Comment (decision): owner 2026-12-15: a y the owner did not press approved a script (the record: 2.0s after it showed, no key before it) while the owner saw no tab; the source was not found, so a key is taken as an answer only while the tab's window has been in front for DESK_ARM_S, where the user can see what they approve
    let front = st_front(st);
    now - st_f(st, "_armed_at", 0.0) < *DESK_ARM_S || now - st_f(st, "_prev_typed", -1e9) < *DESK_BURST_S || front.is_none() || now - front.unwrap_or(0.0) < *DESK_ARM_S
}

/// Why desk_key_too_soon refuses a key now, with its numbers; '' when it does not.
pub fn desk_too_soon_reason(st: &Value, now: Option<f64>) -> String {
    let now = now.unwrap_or_else(crate::engine::common::now);
    let arm = *DESK_ARM_S;
    let armed = st_f(st, "_armed_at", 0.0);
    if now - armed < arm {
        return format!("the script showed {:.1}s ago (an answer needs {:.1}s)", now - armed, arm);
    }
    let Some(front) = st_front(st) else {
        return format!("this window is not the one in front (the desk found {})", if truthy(vget(st, "_hwnd_titled")) { "its own window" } else { "only a guess at its window" });
    };
    if now - front < arm {
        return format!("this window came to the front {:.1}s ago (an answer needs {:.1}s)", now - front, arm);
    }
    let prev = st_f(st, "_prev_typed", -1e9);
    if now - prev < *DESK_BURST_S {
        return format!("another key came {:.1}s before it (an answer is a key pressed on its own, {:.1}s apart)", now - prev, *DESK_BURST_S);
    }
    String::new()
}

/// Whether this tab's window is the one in front on Windows; True when its window cannot be found.
pub fn desk_in_front(session: &str, st: &mut Value) -> bool {
    #[cfg(windows)]
    {
        if !truthy(vget(st, "_hwnd")) && now() - st_f(st, "_hwnd_at", 0.0) > 5.0 {
            st["_hwnd_at"] = json!(now());
            let (h, titled) = desk_find_window(session);
            st["_hwnd"] = json!(h);
            st["_hwnd_titled"] = json!(titled);
        }
        if !truthy(vget(st, "_hwnd")) {
            return true;
        }
        let fg = unsafe { win::GetForegroundWindow() } as i64;
        let title = if fg != 0 && fg != py_int(vget(st, "_hwnd")) { win::title(fg as isize, 512) } else { String::new() };
        return desk_front_is_mine(fg, &title, session, st);
    }
    #[cfg(not(windows))]
    {
        let _ = (session, st);
        true
    }
}

/// Whether the window in front (handle fg, its title) is this desk tab's: the handle found before, or a window whose title names this session, which then becomes the handle.
pub fn desk_front_is_mine(fg: i64, title: &str, session: &str, st: &mut Value) -> bool {
    // Comment (decision): owner 2026-12-15: y was refused as 'not the one in front' while the owner typed into the tab (desk_keys.log 17:54); the handle was looked up once by title and kept, and with several desk tabs and Windows Terminal windows it went stale; a window in front whose title names this session is this tab's window
    if fg != 0 && Some(fg) == vget(st, "_hwnd").as_i64() {
        return true;
    }
    if fg != 0 && desk_title_names(title, session) {
        st["_hwnd"] = json!(fg);
        st["_hwnd_titled"] = json!(true);
        return true;
    }
    false
}

/// What else the answer record says: the console input that came just before the key, and on Windows the titles of the window in front and of the tab's window. -> text to add, or ''.
pub fn desk_answer_context(st: &Value, now: f64) -> String {
    let mut parts = vec![];
    {
        let raw = DESK_RAW.lock().unwrap();
        let recent: Vec<(f64, String)> = raw.log.iter().filter(|(t, _, _)| *t < raw.last && now - t < 30.0).map(|(t, s, _)| (*t, s.clone())).collect();
        let recent = &recent[recent.len().saturating_sub(8)..];
        if !recent.is_empty() {
            parts.push(format!("the console's input before it: {}", recent.iter().map(|(t, s)| format!("{} {:.1}s before", py_repr(s), now - t)).collect::<Vec<_>>().join(", ")));
        }
    }
    #[cfg(windows)]
    if truthy(vget(st, "_hwnd")) {
        let fg = unsafe { win::GetForegroundWindow() };
        parts.push(format!("window in front {}, the tab's window {}{}", py_repr(&win::title(fg, 200)), py_repr(&win::title(py_int(vget(st, "_hwnd")) as isize, 200)), if truthy(vget(st, "_hwnd_titled")) { "" } else { " (a guess: no window title names this chat)" }));
    }
    #[cfg(not(windows))]
    let _ = st;
    parts.iter().map(|p| format!("; {p}")).collect()
}

pub static DESK_RETRY_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\[exit 255\b|exited with code 255\b|Permission denied|Connection timed out|Connection refused|Connection closed by|kex_exchange_identification|Operation timed out|Timeout, server|No route to host|Too many authentication failures|incorrect password|Sorry, try again|Connection reset").unwrap());

/// Whether a failed console run gets the desk's instant retry: only a console program that failed the way a missed password or a dropped connection does.
pub fn desk_retry_fits(item: &Value, shown: &[String]) -> bool {
    // Comment (decision): a plain git command sent with @DESK --run was refused by the guard, and the tab offered a retry naming a missed password (2026-12-13), which read as a sudo prompt on Windows
    if shown.iter().any(|l| l.contains("[REFUSED]")) {
        return false;
    }
    // Comment (decision): an ssh build that ran 7 minutes and failed in its own remote command (exit 1) was offered the missed-password retry (owner, 2026-12-14); only a failure that looks like the login or the connection gets it
    if !shown.iter().any(|l| DESK_RETRY_RE.is_match(l)) {
        return false;
    }
    let sc = vget(item, "script");
    splitlines(&if truthy(sc) { py_str(sc) } else { String::new() }).iter().any(|l| desk_needs_console(l))
}

/// The part of a script a retry runs again: its commands that failed or never ran, and a commit or push that was held for them; None when the output does not tell them apart.
// Comment (decision): owner 2026-12-28: after a missed ssh password the retry sent the whole script again, so an edit that had gone in was refused the second time and the ssh command was skipped
pub fn retry_script(script: &str, shown: &[String]) -> Option<String> {
    static COLOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]").unwrap());
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*@([A-Z][A-Z0-9_]*)\b").unwrap());
    static EXIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*\[exit (-?\d+) \|").unwrap());
    let mut passed: Vec<bool> = vec![];
    let mut held = (false, false);
    for l in shown {
        let l = COLOR.replace_all(l, "");
        if l.starts_with("=== RUN: ") {
            passed.push(false);
        } else if let (Some(c), Some(last)) = (EXIT.captures(&l), passed.last_mut()) {
            *last = &c[1] == "0";
        }
        held.0 |= l.contains("[COMMIT HELD]");
        held.1 |= l.contains("[PUSH HELD]");
    }
    let (mut out, mut runs, mut kept) = (vec![], 0, 0);
    // The line that ends the block being read, and whether the block is kept
    let mut block: Option<(String, bool)> = None;
    for l in splitlines(script) {
        if let Some((end, keep)) = &block {
            let (over, keep) = (l.trim() == end, *keep);
            if keep {
                out.push(l);
            }
            if over {
                block = None;
            }
            continue;
        }
        let Some(word) = WORD.captures(&l).map(|c| c[1].to_string()) else { continue };
        let keep = match word.as_str() {
            "SCRIPT" | "SESSION" | "WORKSPACE" => true,
            "RUN" | "RUN_ALWAYS" | "RUN_BLOCK" => {
                runs += 1;
                let again = passed.get(runs - 1) == Some(&false);
                kept += again as usize;
                again
            }
            "GIT_COMMIT" => held.0 && runs > 0,
            "GIT_PUSH" => held.1 && runs > 0,
            "CONFIRM" => return None,
            _ => false,
        };
        block = match word.as_str() {
            "RUN_BLOCK" | "GIT_COMMIT" | "NEW_FILE" | "PREFETCH" => Some((format!("@END_{word}"), keep)),
            "TEXT_REPLACE" | "HUNK" => Some(("=== END ===".to_string(), false)),
            _ => None,
        };
        if keep {
            out.push(l);
        }
    }
    (kept > 0 && runs == passed.len() && block.is_none()).then(|| out.join("\n") + "\n")
}

static PSQ_INLINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)\b(?:python3?|py|node|ruby|perl)(?:\.exe)?\s+-[ce]\s+""#).unwrap());
static PSQ_DOLLAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""[^"]*\\\$[^"]*""#).unwrap());

/// Why a run would be mangled by Windows PowerShell before the program sees it. -> the refusal text, or None.
pub fn ps_quote_problem(cmd: &str) -> Option<String> {
    // Comment (decision): a chat's 'python -c "..."' build wrapper failed with a SyntaxError because PowerShell ends a double-quoted text at \" (a backslash is no escape there), so the program reached Python cut (halagames-tools, 2026-12-19)
    if PSQ_INLINE.is_match(cmd) && cmd.contains("\\\"") {
        return Some(r#"on Windows a run goes through PowerShell, where a backslash does not escape a double quote: the \" in this inline program ends its "..." early, so the program reaches the interpreter cut. A program longer than a line or two goes in a file: @NEW_FILE /tools/<name>.py (marked @REPEATABLE when the user will rerun it), then @RUN python tools/<name>.py; a short one uses only single quotes inside. Nothing was run."#.to_string());
    }
    if !PSQ_DOLLAR.is_match(cmd) {
        return None;
    }
    Some(r#"on Windows a run goes through PowerShell, where a backslash does not escape $: inside "..." PowerShell expands $VAR and runs $(...) on this computer before the program (ssh) sees it. Put the remote command in single quotes, which PowerShell passes as they are (double a ' inside them), or write `$ (backtick) for a $ the remote shell should get; for a remote script with pipes, quotes or loops, send it on ssh's standard input instead: a single-quoted here-string piped to ssh -T <host> bash -s. Nothing was run."#.to_string())
}

/// os.path.splitext(name)[0] (leading dots are not an extension).
fn splitext_root(name: &str) -> &str {
    match name.rfind('.') {
        Some(i) if i > 0 && !name[..i].chars().all(|c| c == '.') => &name[..i],
        _ => name,
    }
}

/// Whether a command sent to the desk asks the user something at the console (a password), so it runs at the tab's console instead of in the background.
pub fn desk_needs_console(cmd: &str) -> bool {
    let Some(w) = cmd.split_whitespace().next() else { return false };
    let w = w.trim_matches(['\'', '"']).replace('\\', "/");
    let base = w.rsplit('/').next().unwrap_or("");
    DESK_CONSOLE_PROGRAMS.contains(&splitext_root(base).to_lowercase().as_str())
}

#[cfg(test)]
mod retry_tests {
    use super::*;

    const SCRIPT: &str = "@SCRIPT [CR: x]\n@WORKSPACE x:/p\n@SESSION s | t\n@SCOPE t | a.py\n@TEXT_REPLACE /a.py\n=== OLD ===\n@RUN not a command\n=== NEW ===\ny\n=== END ===\n@NEW_FILE /b.txt\n@RUN nor this\n@END_NEW_FILE\n@RUN make\n@RUN ssh -t pi@h sudo systemctl restart x\n@RUN_BLOCK\nssh pi@h true\n@END_RUN_BLOCK\n@GIT_COMMIT fix: x\n/a.py\n@END_GIT_COMMIT\n@GIT_PUSH\n@DESK --recommend y | w\n";

    fn lines(s: &str) -> Vec<String> {
        s.lines().map(String::from).collect()
    }

    #[test]
    fn a_retry_runs_only_what_failed_or_was_held() {
        let shown = lines("=== RUN: make ===\n  [exit 0 | 1.0s]\n\x1b[36m=== RUN: ssh -t pi@h sudo ===\x1b[0m\n  Connection closed by h port 22\n\x1b[2m  [exit 255 | 120.0s]\x1b[0m\n=== RUN: ssh pi@h true ===\n  [exit 0 | 1.0s]\n  [COMMIT HELD] the @GIT_COMMIT");
        let again = retry_script(SCRIPT, &shown).unwrap();
        assert_eq!(again, "@SCRIPT [CR: x]\n@WORKSPACE x:/p\n@SESSION s | t\n@RUN ssh -t pi@h sudo systemctl restart x\n@GIT_COMMIT fix: x\n/a.py\n@END_GIT_COMMIT\n");
        let twice = retry_script(&again, &lines("=== RUN: ssh ===\n  [exit 255 | 1s]\n  [PUSH HELD] x\n  [COMMIT HELD] x")).unwrap();
        assert_eq!(twice, again, "a second retry is the same");
        assert!(!retry_script(SCRIPT, &lines("=== RUN: a ===\n [exit 0 | 1s]\n=== RUN: b ===\n [exit 0 | 1s]\n=== RUN: c ===\n [exit 1 | 1s]")).unwrap().contains("@GIT_COMMIT"), "a commit that was made is not made again");
        assert_eq!(retry_script(SCRIPT, &lines("=== RUN: a ===\n [exit 1 | 1s]")), None, "output that does not match the script tells nothing");
    }
}

#[cfg(test)]
thread_local! {
    /// Tests: no desk tab is open and none can open, as inside Antigravity's sandbox with no tab open outside it.
    pub static TEST_NO_TAB: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn desk_tab_opens(session: &str, ws: &str) -> bool {
    #[cfg(test)]
    if TEST_NO_TAB.with(|c| c.get()) {
        return false;
    }
    desk_open(session, ws).map(|v| truthy(&v)).unwrap_or(false)
}

/// Why no desk tab could open for this chat, from the causes the harness can tell apart, with the desk folder, which shows a project seen under two different paths.
pub fn desk_no_tab_cause(session: &str) -> String {
    let sandboxed = std::env::var("LLM_HARNESS_AGENT").map(|v| v == "antigravity").unwrap_or(false) && !sys_argv().into_iter().skip(1).any(|a| a == "--new-turn");
    let why = if sandboxed {
        "this chat runs inside Antigravity's sandbox, which starts no window, and no desk tab of this chat is open outside it".to_string()
    } else if super::deskalert::no_real_tabs() {
        "LLM_HARNESS_NO_REAL_TABS is set, so no window opens".to_string()
    } else {
        format!("the desk window did not start (its log: {})", join(&[&desk_dir(), &format!("_tab_{}.log", desk_name(session))]))
    };
    format!("{why}; desk folder {}", desk_dir())
}

/// Session names of any live desk tabs currently open in this workspace other than `exclude_session`.
fn live_desk_tab_sessions(exclude_session: &str) -> Vec<String> {
    let d = desk_dir();
    let Ok(rd) = std::fs::read_dir(&d) else { return Vec::new() };
    let mine = basename(&desk_tab_path(exclude_session)).to_string();
    let mut out = Vec::new();
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if !n.starts_with("_tab_") || !n.ends_with(".json") || n == mine {
            continue;
        }
        let r = load_json(Path::new(&join(&[&d, &n])), json!({}));
        if desk_tab_alive(if truthy(&r) { &r } else { &Value::Null }) {
            let s = vget(&r, "session")
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| n.trim_start_matches("_tab_").trim_end_matches(".json").to_string());
            if !s.is_empty() && s != exclude_session && !out.contains(&s) {
                out.push(s);
            }
        }
    }
    out.sort();
    out
}

/// How many requests of this run a desk tab can show (main compares it with what the script asked).
pub static IN_TAB: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A request queued while no desk tab could show it: tell the chat plainly that it waits unseen and what the user opens once. -> True when the item is such a one.
// Comment (invariant): every way into the desk tab calls this once its request is queued, so the count is kept here and nowhere else
pub fn desk_waits_unseen(item: &Value, session: &str, ws: &str, what: &str) -> bool {
    if vget(item, "unseen").as_bool() != Some(true) {
        IN_TAB.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        return false;
    }
    let shell = if cfg!(windows) { "powershell" } else { "sh" };
    print(&format!("  [DESK] NOT SEEN YET: {what} waits in this project's desk queue, but no desk tab is open to show it ({}). Nothing ran and nobody has seen it. The user opens the desk once, in a terminal outside any sandbox: {} --workspace '{}' --desk {} ; it shows there for y or n, and its output (or the cancel) reaches you in a later harness run's footer.", desk_no_tab_cause(session), harness_call(shell), ws, session));
    let other_live = live_desk_tab_sessions(session);
    if !other_live.is_empty() {
        print(&format!("  [DESK HINT] a live desk tab is already open in this workspace for session(s): {}. If you renamed @SESSION by mistake, take this item back (@DESK --take-back) and resend under that session name instead of asking the user to open another tab.", other_live.join(", ")));
    }
    print("  -> for the AI: tell the user in plain words that it waits unseen, and give them that one command to open the desk; never call it sent, never send it again and never hand them a script for it (@DESK --take-back takes it back).");
    true
}

/// The warning a request queued while no tab could show it carries once it has waited 5 minutes or more, or None.
// Comment (decision): 2026-12-24: such a request can come up long after its chat went on, so the tab says so before the key
pub fn desk_age_warning(item: &Value, t: f64) -> Option<String> {
    let at = vget(item, "at");
    let mins = (f64::max(0.0, t - if truthy(at) { py_float(at) } else { t }) / 60.0).floor() as i64;
    (vget(item, "unseen").as_bool() == Some(true) && mins >= 5).then(|| format!("  it waited {mins} min with no desk tab open to show it, and its chat has gone on since: check that it still fits before y"))
}

/// Queue a script for the chat's desk tab, or find the same one already waiting, and make sure the tab is open. -> the item (marked unseen when no tab could open), or None when a tab is open but cannot take it.
pub fn desk_put(session: &str, raw: &str, ws: &str, extra: Option<&Value>) -> Option<Value> {
    let existing = desk_queued_same(session, &desk_script(raw, ws, ""));
    // Comment (order): verify/open the desk tab before queuing a fresh item so an older-stamp tab cannot grab it during desk_open()'s restart wait
    let opened = desk_tab_opens(session, ws);
    let rec = load_json(Path::new(&desk_tab_path(session)), json!({}));
    // Comment (invariant): a live tab that runs an older harness and would not restart is never handed a request, as before; only a chat with no live tab at all queues one unseen
    if !opened && desk_tab_alive(if rec.is_object() { &rec } else { &Value::Null }) {
        return None;
    }
    let mut item = match existing {
        Some(i) => {
            print(&desk_same_note(&i));
            i
        }
        None => {
            let mut i = desk_queue(session, raw, ws);
            if let Some(Value::Object(m)) = extra.filter(|e| truthy(e)) {
                for (k, v) in m {
                    i[k.as_str()] = v.clone();
                }
                let _ = save_json(Path::new(&desk_item_path(&i)), &i);
            }
            i
        }
    };
    // Comment (decision): 2026-12-24: an Antigravity chat on an sshfs project got 'no desk tab could open, so nothing was sent' and handed the user a script to paste; the user wants no such hand-overs, so the request waits for a tab the user opens once, marked so that tab warns of its age
    if !opened && vget(&item, "unseen").as_bool() != Some(true) {
        item["unseen"] = json!(true);
        let _ = save_json(Path::new(&desk_item_path(&item)), &item);
    }
    Some(item)
}

/// @DESK --take-back [<id>|all]: the chat takes back its own script still waiting in its desk tab, the newest one by default. -> the ids taken back.
pub fn desk_take_back(p: &Value, arg: &str) -> Vec<String> {
    // Comment (decision): the owner wanted a chat to take back a prompt it sent by mistake (2026-12-11), rather than leave it waiting until they answer n
    let session = vtext(vget(p, "session"));
    let waiting = if session.is_empty() { vec![] } else { desk_pending(&session) };
    let id = |i: &Value| py_str(vget(i, "id"));
    let chosen: Vec<Value> = if arg == "all" {
        waiting.clone()
    } else if !arg.is_empty() {
        waiting.iter().filter(|i| id(i) == arg || id(i).starts_with(arg)).cloned().collect()
    } else {
        waiting.last().cloned().into_iter().collect()
    };
    if chosen.is_empty() {
        let why = if waiting.is_empty() { format!("no script of chat {session} waits in its desk tab") } else { format!("no waiting script has the id {} (waiting: {})", arg, waiting.iter().map(id).collect::<Vec<_>>().join(", ")) };
        print(&format!("  [DESK] nothing to take back: {why}"));
        return vec![];
    }
    let mut done = vec![];
    for item in &chosen {
        let claim = format!("{}.claim", desk_result_path(item));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&claim) {
            Ok(mut f) => {
                use std::io::Write;
                let _ = f.write_all(std::process::id().to_string().as_bytes());
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if desk_claim_live(item, None) {
                    print(&format!("  [DESK] {} ({}) is already running in the tab, so it was not taken back; its result reaches you as usual", id(item), desk_item_summary(item)));
                    continue;
                }
            }
            Err(_) => {}
        }
        // Comment (workaround): the error shows Rust's io::Error text where Python printed the OSError
        match std::fs::remove_file(desk_item_path(item)) {
            Ok(()) => {
                done.push(id(item));
                print(&format!("  [DESK] took back {} ({}): it no longer waits in the tab 'chat {}', and nothing from it ran", id(item), desk_item_summary(item), session));
            }
            Err(e) => print(&format!("  [DESK] could not take back {}: {}", id(item), e)),
        }
        let _ = std::fs::remove_file(&claim);
    }
    done
}

fn session_aim(session: &str) -> String {
    let a = vget(vget(&load_json(Path::new(&sessions_path()), json!({})), session), "aim").clone();
    if truthy(&a) { py_str(&a) } else { "a command the user runs".to_string() }
}

fn cwd() -> String {
    std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

/// What to send instead of a git command the harness never runs as a plain command: the directive for it, and for a named branch the folder it can be pushed from.
fn git_directive_for(cmd: &str, hit: &str) -> String {
    let sub = hit.split_whitespace().last().unwrap_or("").to_lowercase();
    let ask = "with '@DESK --recommend y | <why>' and a line '@DESK' in the same script, which asks the user";
    match sub.as_str() {
        "push" => {
            let place = cmd.split_whitespace().rev().find_map(|w| crate::engine::r1::repo_ops::push_folder_hint(w.trim_matches(|c| c == '"' || c == '\'')));
            format!("use '@GIT_PUSH' (this branch), '@GIT_PUSH <branch>' (the branch this folder's checkpoint started from) or '@GIT_PUSH tag <name>', {ask}{}", place.unwrap_or_default())
        }
        "commit" => format!("use '@GIT_COMMIT', {ask}"),
        "pull" => format!("use '@GIT_PULL', {ask}"),
        "merge" => format!("use '@GIT_MERGE <branch>', {ask}"),
        "checkout" | "switch" => format!("use '@GIT_BRANCH <name>', {ask}"),
        "worktree" => format!("use '@GIT_WORKTREE', {ask}"),
        "tag" => format!("use '@GIT_TAG', {ask}"),
        "cherry-pick" => format!("use '@GIT_PICK <commit> onto <branch>', {ask}"),
        _ => "the harness has no directive for it (@HELP COMMANDS lists the @GIT_ ones): tell the user what needs doing and why".into(),
    }
}

/// @DESK --run <command>: one command that needs the user's own console goes to the chat's desk tab, trusted or not; on y it runs there as the user. -> True when it went there.
pub fn desk_run_cmd(p: &mut Value, cmd: &str) -> bool {
    // Comment (decision): a trusted chat on the owner's sshfs project could not restart a service on a board over ssh (no network in the sandbox, no console for the password) and asked the owner to run it by hand (2026-12-10)
    let session = vtext(vget(p, "session"));
    if session.is_empty() || !desk_available() {
        print(&format!("  [REFUSED] @DESK --run {cmd}: no desk tab here (it needs Windows); nothing was sent."));
        return false;
    }
    // Comment (decision): 2026-12-28: a git push sent this way was refused only after the user's y, so they answered for nothing; what the run would refuse is said to the chat before anyone is asked
    if let Some(hit) = crate::engine::r1::run::git_write_hit(cmd) {
        print(&format!("  [REFUSED] @DESK --run {cmd}: '{hit}' would be refused after the user's y too, so nothing was sent and they were not asked -> {}", git_directive_for(cmd, &hit)));
        return false;
    }
    if super::deskreview::desk_unrecommended(p, &format!("'@DESK --run {cmd}'"), false) {
        return false;
    }
    name_session(p);
    let ws = cwd();
    let aim = session_aim(&session);
    let rec = super::deskreview::recommendation_for(p, &format!("--run {}", cmd.trim())).map(|(k, why)| json!({"key": k, "why": why}));
    let Some(item) = desk_put(&session, &format!("@SESSION {session} | {aim}\n@RUN_BLOCK\n{cmd}\n@END_RUN_BLOCK\n"), &ws, Some(&json!({"console": true, "recommend": rec}))) else {
        print(&format!("  [REFUSED] @DESK --run {cmd}: the desk tab of chat {session} is open but runs an older harness and could not take it, so nothing was sent."));
        return false;
    };
    if desk_waits_unseen(&item, &session, &ws, &format!("the command '{cmd}'")) {
        return true;
    }
    print(&format!("  [DESK] the command went to the tab 'chat {session}' of this project's desk window; on y it runs there as the user, at their console (outside any sandbox: it may ask them for a password and reaches their network), or n cancels it."));
    match desk_wait(&item, env_f("LLM_HARNESS_DESK_WAIT").unwrap_or(900.0), Some(&ws)) {
        None => print("  -> for the AI: the user has not answered yet; its output (or the cancel) reaches you in a later harness run's footer. Never send it again, and never hand the user the command (to take it back before the user answers: @DESK --take-back)."),
        Some(r) if vget(&r, "state").as_str() == Some("ran") => print(&format!("  [DESK] the user ran it with y (exit {}); {}", py_str(vget(&r, "exit")), if desk_run_recorded(&item) { "its output is in this footer under THE USER RAN AT THEIR TERMINAL" } else { "its output was not recorded: ask the user what it showed" })),
        Some(_) => print("  [DESK] the user cancelled it with n."),
    }
    true
}

/// An off-list @RUN in untrusted auto-shell: that command alone goes to the chat's desk tab while the rest of this script goes on here. -> True when it went there.
pub fn desk_send_run(cmd: &str) -> bool {
    let Some(session) = CURRENT_SESSION.lock().unwrap().clone().filter(|s| !s.is_empty()) else { return false };
    if !desk_available() {
        return false;
    }
    let ws = cwd();
    let aim = session_aim(&session);
    let extra = if desk_needs_console(cmd) { Some(json!({"console": true})) } else { None };
    let Some(item) = desk_put(&session, &format!("@SESSION {session} | {aim}\n@RUN_BLOCK\n{cmd}\n@END_RUN_BLOCK\n"), &ws, extra.as_ref()) else {
        return false;
    };
    if desk_waits_unseen(&item, &session, &ws, &format!("the command '{cmd}'")) {
        return true;
    }
    print(&format!("  [DESK] this command went on its own to the tab 'chat {session}' of this project's desk window, where the user answers y to run it as them (on this computer, outside any sandbox) or n; its output (or the cancel) reaches you in a later harness run's footer. Go on meanwhile and never send it again (to take it back before the user answers: @DESK --take-back)."));
    true
}

/// os.path.normcase(os.path.realpath(p)).
fn norm_real(p: &str) -> String {
    let r = std::fs::canonicalize(p).map(|x| x.to_string_lossy().into_owned()).unwrap_or_else(|_| abspath(p));
    let r = r.strip_prefix(r"\\?\").map(String::from).unwrap_or(r);
    if cfg!(windows) { r.to_lowercase().replace('/', "\\") } else { r }
}

/// Tell the chat, through the user-runs record its footer reads, that the user cancelled its script.
pub fn desk_note_cancel(item: &Value) -> Result<(), String> {
    let w = vget(item, "ws");
    let key = norm_real(&if truthy(w) { py_str(w) } else { ".".to_string() });
    let _lock = home_lock("desk_note_cancel")?;
    let mut data = load_json(Path::new(&user_runs_path()), json!({}));
    if !data.is_object() {
        data = json!({});
    }
    let mut runs: Vec<Value> = vget(&data, &key).as_array().cloned().unwrap_or_default().into_iter().filter(|r| r.is_object()).collect();
    runs = runs[runs.len().saturating_sub(8)..].to_vec();
    runs.push(json!({"at": now(), "what": format!("the chat's script {}, CANCELLED in its desk tab", py_str(vget(item, "id"))), "lines": ["the user answered n (or Esc): nothing from that script ran"], "seen": [], "session": vget(item, "session")}));
    data[key.as_str()] = json!(runs);
    let _ = save_json(Path::new(&user_runs_path()), &data);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answer_guards_and_console() {
        assert!(!desk_key_too_soon(&json!({}), Some(100.0)));
        let st = json!({"_armed_for": "x", "_armed_at": 99.5, "_front_at": 0});
        assert!(desk_key_too_soon(&st, Some(100.0)));
        assert_eq!(desk_too_soon_reason(&st, Some(100.0)), "the script showed 0.5s ago (an answer needs 1.5s)");
        let st = json!({"_armed_for": "x", "_armed_at": 90.0, "_front_at": null});
        assert!(desk_key_too_soon(&st, Some(100.0)));
        assert_eq!(desk_too_soon_reason(&st, Some(100.0)), "this window is not the one in front (the desk found only a guess at its window)");
        let st = json!({"_armed_for": "x", "_armed_at": 90.0, "_front_at": 80.0, "_prev_typed": 50.0});
        assert!(!desk_key_too_soon(&st, Some(100.0)));
        assert_eq!(desk_too_soon_reason(&st, Some(100.0)), "");
        assert!(desk_needs_console("'C:\\Windows\\ssh.exe' host"));
        assert!(desk_needs_console("sudo ls"));
        assert!(!desk_needs_console("git status"));
        assert!(!desk_needs_console(""));
        assert_eq!(splitext_root(".ssh"), ".ssh");
        assert!(desk_retry_fits(&json!({"script": "@RUN ssh pi"}), &["[exit 255 | 1s]".into()]) == false);
        assert!(desk_retry_fits(&json!({"script": "ssh pi"}), &["Permission denied".into()]));
        assert!(ps_quote_problem(r#"python -c "print(\"x\")""#).unwrap().contains("backslash does not escape a double quote"));
        assert!(ps_quote_problem(r#"ssh h "echo \$HOME""#).unwrap().contains("backslash does not escape $"));
        assert_eq!(ps_quote_problem("ssh h 'ls'"), None);
        assert_eq!(desk_answer_label(&json!({"id": "1-a", "answered": "k"})), "the chat's script 1-a, approved with y in its desk tab (k)");
    }
}
