// /port-r2/rust/crates/harness-core/src/engine/r2/deskalert.rs
// harness.py 12039-12263: a waiting title settled after y, restoring a new tab's window place and text size, the auto-surface preference, native notifications, raising the desk window, and what the chat behind a tab is doing.

use super::deskfeed::*;
use super::deskreview::*;
use super::deskwin::*;
use super::desk::*;
use super::pyutil::*;
use super::stubs::*;
use crate::engine::common::*;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;

#[cfg(windows)]
mod win {
    #[repr(C)]
    pub struct FlashInfo {
        pub cb_size: u32,
        pub hwnd: isize,
        pub flags: u32,
        pub count: u32,
        pub timeout: u32,
    }
    #[link(name = "user32")]
    extern "system" {
        pub fn GetForegroundWindow() -> isize;
        pub fn IsWindowVisible(h: isize) -> i32;
        pub fn GetWindow(h: isize, cmd: u32) -> isize;
        pub fn GetWindowThreadProcessId(h: isize, pid: *mut u32) -> u32;
        pub fn GetWindowTextLengthW(h: isize) -> i32;
        pub fn GetWindowTextW(h: isize, buf: *mut u16, n: i32) -> i32;
        pub fn EnumWindows(cb: unsafe extern "system" fn(isize, isize) -> i32, lp: isize) -> i32;
        pub fn IsIconic(h: isize) -> i32;
        pub fn ShowWindow(h: isize, cmd: i32) -> i32;
        pub fn SetForegroundWindow(h: isize) -> i32;
        pub fn BringWindowToTop(h: isize) -> i32;
        pub fn AttachThreadInput(a: u32, b: u32, attach: i32) -> i32;
        pub fn SetWindowPos(h: isize, after: isize, x: i32, y: i32, w: i32, hh: i32, flags: u32) -> i32;
        pub fn keybd_event(vk: u8, scan: u8, flags: u32, extra: usize);
        pub fn FlashWindowEx(fi: *const FlashInfo) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        pub fn GetConsoleWindow() -> isize;
        pub fn GetCurrentThreadId() -> u32;
    }
}

static ANSI_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]").unwrap());

/// A screen row as it stays above a run the user just started: the reverse-yellow WAITS FOR YOU title becomes a plain cyan RUNNING line; other rows stay as they are.
pub fn desk_settled_row(row: &str) -> String {
    // Comment (decision): the owner found the reverse-yellow waiting title still lit after pressing y, scrolling up with the live output, hard on the eyes (2026-12-14)
    if !row.contains(&format!("\x1b[{DESK_WAIT_CODE}m")) {
        return row.to_string();
    }
    paint(&ANSI_RE.replace_all(row, "").replace("WAITS FOR YOU", "RUNNING"), "36")
}

fn prefs() -> Value {
    let p = load_json(Path::new(&desk_prefs_path()), json!({}));
    if p.is_object() { p } else { json!({}) }
}

/// A desk tab that has just opened takes the remembered window place and size (only when no other desk tab of this project shares its window) and text size. -> True when done, False to try again shortly.
pub fn desk_restore_view(session: &str, st: &mut Value, base_font: &mut Option<i64>, group: Option<&str>) -> bool {
    if !cfg!(windows) {
        return true;
    }
    let (hwnd, titled) = desk_find_window(session);
    if hwnd == 0 || !titled {
        return false;
    }
    let p = prefs();
    if !truthy(vget(st, "_win_done")) {
        st["_win_done"] = json!(true);
        if !desk_other_tab_alive(session) {
            desk_window_restore(hwnd, &desk_window_prefs(&p, group));
        }
    }
    if std::env::var("WT_SESSION").map(|v| v.is_empty()).unwrap_or(true) {
        let fy = vget(&p, "font_y");
        let cur = desk_console_font(if truthy(fy) { Some(py_int(fy)) } else { None });
        if base_font.is_none() && cur.map(|c| c != 0).unwrap_or(false) {
            *base_font = cur;
        }
        return true;
    }
    let z = desk_tab_zoom(&p, session);
    if z == 0 {
        return true;
    }
    #[cfg(windows)]
    {
        if unsafe { win::GetForegroundWindow() } as i64 != hwnd {
            return false;
        }
    }
    desk_send_zoom(z);
    true
}

fn pref_default_true(p: &Value, k: &str) -> bool {
    match p.get(k) {
        None => true,
        Some(v) => truthy(v),
    }
}

/// Whether the desk auto-surfaces its terminal window when a new script waits for approval (default True), cached by prefs file mtime.
pub fn desk_focus_on(cache: Option<&mut DeskCache>) -> bool {
    let p = desk_prefs_path();
    let mt = std::fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64());
    if let Some(c) = &cache {
        if c.focus_mt == Some(mt) {
            return c.focus_on;
        }
    }
    let val = if mt.is_some() { pref_default_true(&prefs(), "focus") } else { true };
    if let Some(c) = cache {
        c.focus_mt = Some(mt);
        c.focus_on = val;
    }
    val
}

/// Flip the shared auto-surface preference on disk across all open desk tabs. -> new bool.
pub fn desk_focus_toggle() -> bool {
    let mut p = prefs();
    let v = !pref_default_true(&p, "focus");
    p["focus"] = json!(v);
    makedirs(&dirname(&desk_prefs_path()));
    let _ = save_json(Path::new(&desk_prefs_path()), &p);
    v
}

pub const NOTIFY_PS: &str = concat!(
    "$m=[Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime];",
    "$x=[Windows.Data.Xml.Dom.XmlDocument,Windows.Data.Xml.Dom.XmlDocument,ContentType=WindowsRuntime]::new();",
    "$x.LoadXml('<toast><visual><binding template=\"ToastGeneric\"><text></text><text></text></binding></visual></toast>');",
    "$n=$x.GetElementsByTagName('text');[void]$n.Item(0).AppendChild($x.CreateTextNode($env:_LH_TITLE));[void]$n.Item(1).AppendChild($x.CreateTextNode($env:_LH_BODY));",
    "$m::CreateToastNotifier('{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe').Show([Windows.UI.Notifications.ToastNotification]::new($x))"
);

/// The Windows PowerShell command that shows a native notification; the texts go in through the environment, never into the script, so nothing in them can run. -> (args, env).
pub fn desk_notify_cmd(title: &str, body: &str) -> (Vec<String>, HashMap<String, String>) {
    let mut env: HashMap<String, String> = std::env::vars().collect();
    env.insert("_LH_TITLE".into(), cprefix(title, 120).to_string());
    env.insert("_LH_BODY".into(), cprefix(body, 240).to_string());
    (["powershell", "-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", NOTIFY_PS].iter().map(|s| s.to_string()).collect(), env)
}

/// True under the test runner: no desk tab, watcher window or notification opens.
pub fn no_real_tabs() -> bool {
    // Comment (decision): seen 2026-12-14: test chats ag and s7 opened real desk tabs on the owner's machine, since about 16 tests drop every LLM_HARNESS_ variable to start clean, LLM_HARNESS_NO_REAL_TABS with them; the runner's LLM_SUITE_RUN is outside that prefix
    let set = |k: &str| std::env::var(k).map(|v| !v.is_empty()).unwrap_or(false);
    set("LLM_HARNESS_NO_REAL_TABS") || set("LLM_SUITE_RUN")
}

/// Whether the desk sends native notifications: on unless desk_prefs.json says "notify": false, and never under the test runner.
pub fn desk_notify_on() -> bool {
    if no_real_tabs() {
        return false;
    }
    pref_default_true(&prefs(), "notify")
}

/// A native Windows notification that a script of chat <session> waits for the user's y or n, unless its desk window is already in front. -> True when one was sent.
pub fn desk_notify(session: &str, item: &Value) -> bool {
    // Comment (decision): the owner asked for an OS notification each time the desk needs a confirmation (2026-12-12): the bell and the raised window are missed when they are away from the window or the window cannot come to the front
    if !cfg!(windows) || !desk_notify_on() {
        return false;
    }
    #[cfg(windows)]
    {
        let (hwnd, titled) = desk_find_window(session);
        if hwnd != 0 && titled && unsafe { win::GetForegroundWindow() } as i64 == hwnd {
            return false;
        }
        let (args, env) = desk_notify_cmd(&format!("chat {session} waits for you"), &format!("{}: y runs it, n cancels (in its desk tab)", desk_item_summary(item)));
        use std::os::windows::process::CommandExt;
        return std::process::Command::new(&args[0]).args(&args[1..]).env_clear().envs(&env).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).creation_flags(0x08000000).spawn().is_ok();
    }
    #[cfg(not(windows))]
    {
        let _ = (session, item);
        false
    }
}

#[cfg(windows)]
struct RaiseState {
    session: String,
    ancs: std::collections::HashSet<u32>,
    exact: Vec<isize>,
    same_pid: Vec<isize>,
    title_only: Vec<isize>,
}

#[cfg(windows)]
unsafe extern "system" fn raise_enum(h: isize, lp: isize) -> i32 {
    let st = &mut *(lp as *mut RaiseState);
    if win::IsWindowVisible(h) == 0 || win::GetWindow(h, 4) != 0 {
        return 1;
    }
    let mut pid: u32 = 0;
    win::GetWindowThreadProcessId(h, &mut pid);
    let n = win::GetWindowTextLengthW(h);
    let mut title = String::new();
    if n > 0 {
        let mut buf = vec![0u16; n as usize + 1];
        let got = win::GetWindowTextW(h, buf.as_mut_ptr(), n + 1);
        title = String::from_utf16_lossy(&buf[..got.max(0) as usize]);
    }
    let matched = !st.session.is_empty() && title.contains(&st.session);
    if st.ancs.contains(&pid) {
        if matched { st.exact.push(h) } else { st.same_pid.push(h) }
    } else if matched {
        st.title_only.push(h);
    }
    1
}

/// Bring this desk tab's terminal window to the foreground on Windows (and ring the terminal bell) when a new prompt awaits approval.
pub fn desk_raise_window(session: &str, out: Option<&mut dyn std::io::Write>) -> bool {
    if let Some(o) = out {
        let _ = o.write_all(b"\x07");
        let _ = o.flush();
    }
    #[cfg(windows)]
    unsafe {
        let mut hwnd: isize = 0;
        if std::env::var("WT_SESSION").map(|v| !v.is_empty()).unwrap_or(false) {
            // Comment (decision): all Windows Terminal windows share one WindowsTerminal.exe PID (2026-12-11); prefer the visible WT window whose title matches this session so we surface the right desk window instead of an unrelated PowerShell window
            let mut st = RaiseState { session: session.to_string(), ancs: ancestors(std::process::id(), &process_parents()), exact: vec![], same_pid: vec![], title_only: vec![] };
            win::EnumWindows(raise_enum, &mut st as *mut RaiseState as isize);
            hwnd = st.exact.first().or(st.title_only.first()).or(st.same_pid.first()).copied().unwrap_or(0);
        }
        if hwnd == 0 {
            hwnd = win::GetConsoleWindow();
        }
        if hwnd == 0 {
            return false;
        }
        if win::GetForegroundWindow() == hwnd {
            return true;
        }
        win::ShowWindow(hwnd, if win::IsIconic(hwnd) != 0 { 9 } else { 5 });
        // Comment (decision): Windows 11 blocks SetForegroundWindow from a buried background terminal; pulsing extended Alt (VK_MENU) unlocks foreground activation cleanly before SetForegroundWindow, with AttachThreadInput + TOPMOST pop + taskbar flash as fallbacks
        win::keybd_event(0x12, 0, 0x0001, 0);
        win::keybd_event(0x12, 0, 0x0003, 0);
        win::SetForegroundWindow(hwnd);
        win::BringWindowToTop(hwnd);
        if win::GetForegroundWindow() != hwnd {
            let fg = win::GetForegroundWindow();
            let cur_tid = win::GetCurrentThreadId();
            let fg_tid = if fg != 0 { win::GetWindowThreadProcessId(fg, std::ptr::null_mut()) } else { 0 };
            let attached = fg_tid != 0 && fg_tid != cur_tid && win::AttachThreadInput(cur_tid, fg_tid, 1) != 0;
            win::SetWindowPos(hwnd, -1, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0040);
            win::SetWindowPos(hwnd, -2, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0040);
            win::BringWindowToTop(hwnd);
            win::SetForegroundWindow(hwnd);
            if attached {
                win::AttachThreadInput(cur_tid, fg_tid, 0);
            }
        }
        if win::GetForegroundWindow() != hwnd {
            let fi = win::FlashInfo { cb_size: std::mem::size_of::<win::FlashInfo>() as u32, hwnd, flags: 0x00000003 | 0x0000000C, count: 3, timeout: 0 };
            win::FlashWindowEx(&fi);
        }
        return true;
    }
    #[cfg(not(windows))]
    {
        let _ = session;
        false
    }
}

/// What the chat behind a desk tab is doing, from the host hooks' turn record: ("working", s) while a prompt turn runs, ("done", s) once the end-of-turn hook marked it, ("turn", s) for a host that never marks an end; None when no turn is known.
// Comment (workaround): Python returns whole seconds (int); the f64 keeps the stub's signature that sessiontree.rs reads, holding the same truncated value
pub fn desk_chat_state(session: &str) -> Option<(String, f64)> {
    let data = load_json(Path::new(&agent_turn_path()), json!({}));
    let hosts = vget(&data, "hosts");
    let mine: Vec<&Value> = hosts.as_object()?.values().filter(|h| h.is_object() && vget(h, "session").as_str() == Some(session) && truthy(vget(h, "turn_at"))).collect();
    let h = mine.iter().copied().max_by(|a, b| py_float(vget(a, "turn_at")).partial_cmp(&py_float(vget(b, "turn_at"))).unwrap_or(std::cmp::Ordering::Equal))?;
    let t = now();
    let (turn, ended) = (py_float(vget(h, "turn_at")), vget(h, "ended_at"));
    if truthy(ended) && py_float(ended) >= turn {
        return Some(("done".into(), (t - py_float(ended)).trunc()));
    }
    let kind = if mine.iter().any(|x| truthy(vget(x, "ended_at"))) { "working" } else { "turn" };
    Some((kind.into(), (t - turn).trunc()))
}

pub const DESK_TURN_QUIET_S: f64 = 180.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settled_rows_and_notify_cmd() {
        let row = paint("-- 10:00  WAITS FOR YOU  x ", DESK_WAIT_CODE);
        assert_eq!(desk_settled_row(&row), paint("-- 10:00  RUNNING  x ", "36"));
        assert_eq!(desk_settled_row("plain"), "plain");
        let (args, env) = desk_notify_cmd(&"t".repeat(200), "b");
        assert_eq!(args[0], "powershell");
        assert_eq!(args[6], NOTIFY_PS);
        assert_eq!(env["_LH_TITLE"].len(), 120);
        assert!(NOTIFY_PS.contains("{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell"));
        assert!(!desk_raise_window("s", None));
    }
}
