// /llm_harness/rust/crates/harness-core/src/engine/r2/deskcli.rs
// harness.py 12873-13038: the desk tab's entry point (--desk), and the restart with newly installed code that the swarm windows share.

use super::deskact::*;
use super::deskguard::*;
use super::deskopen::*;
use super::deskproxy::*;
use super::desktui::*;
use super::deskview::*;
use super::desk::*;
use super::pyutil::*;
use super::stubs::*;
use crate::engine::common::*;
use serde_json::{json, Value};
use std::io::IsTerminal;
use std::path::Path;

#[cfg(windows)]
mod win {
    #[link(name = "kernel32")]
    extern "system" {
        pub fn GetStdHandle(n: u32) -> isize;
        pub fn GetConsoleMode(h: isize, m: *mut u32) -> i32;
        pub fn SetConsoleMode(h: isize, m: u32) -> i32;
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
            // Comment (decision): the record lost its pid while the new code started, and a chat's run in that gap opened a second tab (seen 2026-12-10); the pid stays, and the child, told its parent, takes the record over
            let (rc, t0) = run_new_code(&args, &mut |m| desk_exit_log(&session, m));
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

/// Run this window again with the newly installed code, in the same tab. -> its exit code and when it was started; `failed` hears why it could not start.
// Comment (constraint): a restart runs the new code as a child, not os.execv: on Windows execv ends this process, and a Windows Terminal tab closes when its first process ends
// Comment (decision): another project's tab ended with exit code 1 while a keep installed the harness (2026-12-10): the tab saw the new file while it was still being written; the restart waits until the file stops changing, and a start that fails within seconds is tried again
pub fn run_new_code(args: &[String], failed: &mut dyn FnMut(&str)) -> (i64, f64) {
    crate::engine::r2::deskproxy::HANDED_OVER.store(true, std::sync::atomic::Ordering::Relaxed);
    start_until_it_runs(60.0, 1.0, || {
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
        match std::process::Command::new(&cmd[0]).args(&cmd[1..]).args(args).env("LLM_HARNESS_DESK_PARENT", std::process::id().to_string()).status() {
            Ok(s) => (exit_code(&s), t0),
            Err(e) => {
                failed(&format!("the new code could not be started: {}: {e}", cmd[0]));
                (1, t0)
            }
        }
    })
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
