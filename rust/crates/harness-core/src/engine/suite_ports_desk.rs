// /llm_harness/rust/crates/harness-core/src/engine/suite_ports_desk.rs
//! In-process checks of the desk Python suites (`tests/desk_*_test.py`) ported to Rust unit tests so they continue
//! guarding the engine once `harness.py` is absent (`sh tools/rust_suite.sh --strict desk_`).

use crate::engine::common::{load_json, now, pop_capture, push_capture, save_json, TEST_RENAME_FAIL, TEST_SAVE_FAIL};
use crate::engine::r1::consts::{gset, gv, SHARED_DIR};
use crate::engine::r1::payload::parse_payload;
use crate::engine::r1::footer_git::user_runs_path;
use crate::engine::r1::user_runs::desk_deliver_done_runs;
use crate::engine::r2::desk::{
    desk_available, desk_dir, desk_item_path, desk_name, desk_pending, desk_queue, desk_result_path, desk_script,
    desk_tab_path, desk_wanted, paint, paint_line, path_on_network,
};
use crate::engine::r2::deskact::{
    desk_act, desk_code_stamp, desk_ensure_user_run, desk_exit_log, desk_feed_add, desk_feed_path, desk_flush_keys,
    desk_follow_cli, desk_run_output, desk_run_recorded, desk_track, run_console_input, DESK_RUN_FAILED_RE,
};
use crate::engine::r2::deskalert::{
    desk_chat_state, desk_focus_on, desk_focus_toggle, desk_notify, desk_notify_cmd, desk_notify_on, desk_settled_row,
};
use crate::engine::r2::deskfeed::{ansi_wrap, desk_entries, desk_script_cat, DeskCache, DeskEntry, DESK_WAIT_CODE};
use crate::engine::r2::deskguard::{
    desk_age_warning, desk_answer_label, desk_key_too_soon, desk_mark_answer, desk_needs_console, desk_retry_fits,
    desk_run_cmd, desk_send_run, desk_take_back, desk_too_soon_reason, ps_quote_problem, DESK_ARM_S, DESK_RAW,
    TEST_NO_TAB,
};
use crate::engine::r2::deskopen::{
    desk_cmd_rows, desk_crash_note, desk_crash_show, desk_crash_since, desk_live_path, desk_open, desk_queue_review,
    desk_runs_in_view, desk_send, desk_widens, TEST_DESK_OPEN,
};
use crate::engine::r2::deskproxy::{desk_beat_once, desk_cmd_item, desk_show_window, desk_tab_alive, desk_wait, wt_hidden_pids};
use crate::engine::r2::deskreview::{
    desk_color_output, desk_feed_rows, desk_item_summary, desk_not_applied, desk_review_choices, desk_script_console,
    desk_send_cmd,
};
use crate::engine::r2::deskscreen::{
    desk_chat_chip, desk_entry_plain, desk_frame, desk_header, desk_key_assemble, desk_key_decode, desk_note_raw,
    desk_step, DeskFrame,
};
use crate::engine::r2::desktui::desk_tui;
use crate::engine::r2::deskview::{code_lang, code_paint, desk_hunk_view, desk_preview, CODE_COLORS};
use crate::engine::r2::deskwin::{
    desk_guide_open, desk_guide_toggle, desk_join_mode, desk_other_tab_alive, desk_pref_set, desk_prefs_path,
    desk_tab_zoom, desk_title_names, desk_window_prefs, desk_window_remember, desk_zoom_note, TEST_FIND_WIN,
    TEST_WIN_RECT,
};
use crate::engine::r2::sessions::sessions_path;
use crate::engine::r2::swarm::{win_launch_tab, TEST_WT_LAUNCH};
use crate::engine::r2::CURRENT_SESSION;
use crate::engine::r3::agent_turn_path;
use crate::engine::r3::sandbox::sandbox_mount_missing;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Mutex;

// Comment (constraint): tests in suite_ports and here both change process-wide env vars (LLM_HARNESS_HOME and the like) and cargo runs the modules' tests in parallel, so each module having its own lock let them clobber each other's home (event_log and desk_dedupe failed together); every suite port module takes the one lock in suite_ports
use super::suite_ports::SERIAL;

fn fresh_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("harness-desk-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn fresh_home(tag: &str) -> PathBuf {
    let h = fresh_dir(&format!("{tag}-home"));
    unsafe { std::env::set_var("LLM_HARNESS_HOME", &h) };
    h
}

struct SharedDirGuard(String);
impl SharedDirGuard {
    fn set(path: &Path) -> Self {
        let prev = gv(&SHARED_DIR);
        gset(&SHARED_DIR, &path.to_string_lossy());
        Self(prev)
    }
}
impl Drop for SharedDirGuard {
    fn drop(&mut self) {
        gset(&SHARED_DIR, &self.0);
    }
}

struct EnvGuard {
    key: &'static str,
    prev: Option<String>,
}
impl EnvGuard {
    fn set(key: &'static str, val: &str) -> Self {
        let prev = std::env::var(key).ok();
        unsafe { std::env::set_var(key, val) };
        Self { key, prev }
    }
    fn remove(key: &'static str) -> Self {
        let prev = std::env::var(key).ok();
        unsafe { std::env::remove_var(key) };
        Self { key, prev }
    }
}
impl Drop for EnvGuard {
    fn drop(&mut self) {
        match &self.prev {
            Some(v) => unsafe { std::env::set_var(self.key, v) },
            None => unsafe { std::env::remove_var(self.key) },
        }
    }
}

/// tests/desk_local_test.py
#[test]
fn desk_local() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_home("local");
    let a = fresh_dir("proj-a");
    let b = fresh_dir("proj-b");
    let a_shared = a.join(".git").join("terminal-only");
    let b_shared = b.join(".git").join("terminal-only");
    let _sd = SharedDirGuard::set(&a_shared);
    {
        let _net = EnvGuard::set("LLM_HARNESS_DESK_NETWORK", "0");
        assert_eq!(Path::new(&desk_dir()), a_shared.join("desk"), "a local project keeps its desk in its shared folder");
    }
    let da = {
        let _net = EnvGuard::set("LLM_HARNESS_DESK_NETWORK", "1");
        let da = desk_dir();
        let want_prefix = format!("{}{}", home.join("desk").display(), std::path::MAIN_SEPARATOR);
        assert!(da.starts_with(&want_prefix), "a project on a network drive keeps its desk under the harness home: {da}");
        assert_eq!(desk_dir(), da, "the same project finds the same folder each time");
        gset(&SHARED_DIR, &b_shared.to_string_lossy());
        assert_ne!(desk_dir(), da, "another project gets a folder of its own");
        save_json(Path::new(&desk_tab_path("x")), &json!({"pid": 1})).unwrap();
        assert!(Path::new(&desk_dir()).join("_tab_x.json").is_file(), "tab records are written there");
        da
    };
    let _ = da;
    let _net = EnvGuard::remove("LLM_HARNESS_DESK_NETWORK");
    assert!(!path_on_network(&std::env::temp_dir().to_string_lossy()), "a temporary folder is not taken for a network drive");
    let _ = std::fs::remove_dir_all(&a);
    let _ = std::fs::remove_dir_all(&b);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/desk_start_state_test.py
#[test]
fn desk_start_state() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_home("dss");
    let ws = fresh_dir("dss-ws");
    let shared = ws.join(".git").join("terminal-only");
    let _sd = SharedDirGuard::set(&shared);
    let _net = EnvGuard::set("LLM_HARNESS_DESK_NETWORK", "0");
    let t = now();
    let item = json!({"id": "1-000000", "session": "a", "at": t, "script": "@SESSION a\n", "ws": ws.to_string_lossy()});
    save_json(Path::new(&desk_item_path(&item)), &item).unwrap();

    let mut cache = DeskCache::default();
    cache.starting.insert("1-000000".into(), t);

    let state = |cache: &mut DeskCache| -> &'static str {
        let es = desk_entries("a", &ws.to_string_lossy(), cache);
        let e = es.iter().find(|x| x.kind == "ask").expect("ask entry present");
        if e.running { "running" } else if e.waiting { "waiting" } else { "other" }
    };

    assert_eq!(state(&mut cache), "running", "just answered with y, it shows as running");
    let live = desk_live_path(&item);
    std::fs::write(&live, b"").unwrap();
    let s1 = state(&mut cache);
    let s2 = state(&mut cache);
    assert!(s1 == "running" && s2 == "running", "its live file with no claim yet keeps it running, on this look and the next: ({s1}, {s2})");
    let claim = format!("{}.claim", desk_result_path(&item));
    std::fs::write(&claim, std::process::id().to_string()).unwrap();
    assert_eq!(state(&mut cache), "running", "with its claim it is running");
    std::fs::remove_file(&claim).unwrap();
    std::fs::remove_file(&live).unwrap();
    save_json(Path::new(&desk_result_path(&item)), &json!({"state": "ran", "exit": 0})).unwrap();
    let _ = state(&mut cache);
    assert!(!cache.starting.contains_key("1-000000"), "once it has a result the starting mark goes: {:?}", cache.starting);
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/desk_beat_test.py
#[test]
fn desk_beat() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_home("beat");
    let ws = fresh_dir("beat-ws");
    let _sd = SharedDirGuard::set(&ws.join(".git").join("terminal-only"));
    let _net = EnvGuard::set("LLM_HARNESS_DESK_NETWORK", "0");

    let tab = desk_tab_path("bb");
    save_json(Path::new(&tab), &json!({"pid": std::process::id(), "beat": 1})).unwrap();
    assert!(desk_beat_once("bb"), "a beat writes the tab's record");
    let beat_v = load_json(Path::new(&tab), json!({}))["beat"].as_f64().unwrap_or(0.0);
    assert!(beat_v > 1.0, "beat timestamp advanced: {beat_v}");

    TEST_SAVE_FAIL.store(true, Ordering::SeqCst);
    let ok = !desk_beat_once("bb");
    TEST_SAVE_FAIL.store(false, Ordering::SeqCst);
    assert!(ok, "a failed write is skipped, not panicked, so the beat goes on");

    let target = ws.join("x.json");
    TEST_RENAME_FAIL.store(true, Ordering::SeqCst);
    let res = save_json(&target, &json!({"a": 1}));
    TEST_RENAME_FAIL.store(false, Ordering::SeqCst);
    assert!(res.is_ok(), "save_json succeeds when rename fails: {res:?}");
    assert_eq!(load_json(&target, Value::Null), json!({"a": 1}), "save_json writes in place when the replace keeps failing");

    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/desk_notify_test.py
#[test]
fn desk_notify_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_home("dn");
    let _no_tabs = EnvGuard::remove("LLM_HARNESS_NO_REAL_TABS");
    let _suite = EnvGuard::remove("LLM_SUITE_RUN");

    let evil = "x'); Remove-Item C:\\ -Recurse; ('";
    let (args, env) = desk_notify_cmd("chat a waits", evil);
    assert!(
        !args.join(" ").contains(evil) && env.get("_LH_BODY").map(String::as_str) == Some(evil) && env.get("_LH_TITLE").map(String::as_str) == Some("chat a waits"),
        "the texts go through the environment, never into the script: {args:?}"
    );
    assert!(
        args.first().map(String::as_str) == Some("powershell") && args.iter().any(|a| a == "-NoProfile") && args.iter().any(|a| a == "Hidden"),
        "it uses Windows PowerShell, hidden, with no profile: {args:?}"
    );
    assert!(desk_notify_on(), "notifications are on by default");
    desk_pref_set(&json!({"notify": false}));
    assert!(!desk_notify_on(), "notify false in desk_prefs.json turns them off");
    desk_pref_set(&json!({"notify": true}));
    {
        let _t = EnvGuard::set("LLM_HARNESS_NO_REAL_TABS", "1");
        assert!(!desk_notify_on(), "the test runner never sends one");
    }
    {
        let _s = EnvGuard::set("LLM_SUITE_RUN", "1");
        assert!(!desk_notify_on(), "nor under the suite marker a test cannot drop with the LLM_HARNESS_ prefix");
    }
    if !cfg!(windows) {
        assert!(!desk_notify("a", &json!({"id": "1", "script": "@SESSION a\n"})), "off Windows nothing is sent");
    }
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/desk_crash_test.py
#[test]
fn desk_crash() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_home("crash");
    let ws = fresh_dir("crash-ws");
    let _sd = SharedDirGuard::set(&ws.join(".git").join("terminal-only"));
    let _net = EnvGuard::set("LLM_HARNESS_DESK_NETWORK", "0");

    let t0 = now() - 1.0;
    assert!(desk_crash_note("cc").is_none() && !desk_crash_since("cc", t0), "no error yet: nothing to tell");
    push_capture();
    desk_crash_show("cc", "Traceback (most recent call last):\n  File x\nValueError: boom\n", false);
    let out = pop_capture();
    assert!(out.contains("\x1b[?1049l") && out.contains("ValueError: boom"), "the error leaves the full-screen view and stays readable: {out:?}");
    assert!(desk_crash_since("cc", t0), "the error is saved");
    let note = desk_crash_note("cc");
    assert!(
        note.as_deref().map_or(false, |n| n.contains("ValueError: boom")) && desk_crash_note("cc").is_none(),
        "the chat's next run is told its last line once: {note:?}"
    );
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/desk_retry_quoting_test.py
#[test]
fn desk_retry_quoting() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let item = json!({"script": "@RUN_BLOCK\nssh -t pi@10.0.0.2 \"make\"\n@END_RUN_BLOCK"});
    assert!(
        item["script"].as_str().unwrap().lines().any(desk_needs_console),
        "the test item counts as a console run"
    );
    let s = |xs: &[&str]| xs.iter().map(|x| x.to_string()).collect::<Vec<String>>();
    assert!(
        !desk_retry_fits(&item, &s(&["Connection to 10.0.0.2 closed.", "[exit 1 | 420.4s]", "-> exited with code 1"])),
        "the remote command's own failure gets no retry"
    );
    assert!(
        desk_retry_fits(&item, &s(&["Connection closed by 10.0.0.2 port 22", "[exit 255 | 120.0s]"])),
        "a login the server closed gets the retry"
    );
    assert!(desk_retry_fits(&item, &s(&["[exit 255 | 2.2s]", "-> exited with code 255"])), "ssh's own exit 255 gets the retry");
    assert!(desk_retry_fits(&item, &s(&["pi@10.0.0.2: Permission denied (publickey,password).", "[exit 255 | 30s]"])), "a rejected password gets the retry");
    assert!(desk_retry_fits(&item, &s(&["Sorry, try again.", "[exit 1 | 40s]"])), "a wrong sudo password gets the retry");
    assert!(!desk_retry_fits(&item, &s(&["[REFUSED] nope", "[exit 255 | 0s]"])), "a refusal never gets it");
    let bad = r#"ssh -t pi@h "cd x && for f in *.so; do [ -f ../bin/\$(basename \$f) ] && cp \$f ../bin/; done""#;
    assert!(ps_quote_problem(bad).is_some(), "bash escaping inside double quotes is named");
    assert!(ps_quote_problem(r#"ssh pi@h 'echo \$HOME'"#).is_none(), "single quotes are left alone");
    assert!(ps_quote_problem(r#"ssh pi@h "make && echo done""#).is_none(), "a plain command is left alone");
}

/// tests/desk_settled_row_test.py
#[test]
fn desk_settled_row_suite() {
    let wait = paint("-- 09:10  WAITS FOR YOU  the harness command --trust review ", DESK_WAIT_CODE);
    let got = desk_settled_row(&wait);
    assert!(!got.contains(&format!("\x1b[{DESK_WAIT_CODE}m")) && !got.contains("\x1b[7"), "the waiting title loses its reverse yellow: {got:?}");
    assert!(got.contains("RUNNING") && !got.contains("WAITS FOR YOU") && got.contains("--trust review"), "and says RUNNING instead: {got:?}");
    let other = paint("  some output", "32");
    assert_eq!(desk_settled_row(&other), other, "other rows stay as they are");
}

/// tests/desk_console_script_test.py
#[test]
fn desk_console_script() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let p = Value::Object(parse_payload("@SESSION s | x\n@RUN ssh -t pi@10.0.0.2 \"ls\"\n"));
    assert!(desk_script_console(&p), "a @RUN line with ssh needs the console: {p}");
    let p = Value::Object(parse_payload("@SESSION s | x\n@RUN_BLOCK\ncd /x\nsudo systemctl restart foo\n@END_RUN_BLOCK\n"));
    assert!(desk_script_console(&p), "a block line with sudo needs the console: {p}");
    let p = Value::Object(parse_payload("@SESSION s | x\n@RUN python3 -c \"print('ssh')\"\n"));
    assert!(!desk_script_console(&p), "a run that only mentions ssh does not: {p}");
    let p = Value::Object(parse_payload("@SESSION s | x\n@GREP ssh | /x\n"));
    assert!(!desk_script_console(&p), "a script with no run does not");
    if !cfg!(windows) {
        crate::engine::r2::deskguard::desk_watch_close("s");
    }
}

/// tests/desk_take_back_test.py
#[test]
fn desk_take_back_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_home("tb");
    let ws = fresh_dir("tb-ws");
    let _sd = SharedDirGuard::set(&ws.join(".git").join("terminal-only"));
    let _net = EnvGuard::set("LLM_HARNESS_DESK_NETWORK", "0");

    let take = |arg: &str| -> (Vec<String>, String) {
        push_capture();
        let got = desk_take_back(&json!({"session": "tb"}), arg);
        (got, pop_capture())
    };

    let p = Value::Object(parse_payload("@SESSION tb | x\n@DESK --take-back\n@DESK --take-back all\n"));
    assert_eq!(p["desk_takebacks"], json!(["", "all"]), "@DESK --take-back parses, with or without an argument");

    let ws_s = ws.to_string_lossy().into_owned();
    let a = desk_cmd_item("tb", &ws_s, &json!(["--trust", "show"]), "--trust show");
    std::thread::sleep(std::time::Duration::from_millis(15));
    let b = desk_cmd_item("tb", &ws_s, &json!(["--trust", "review"]), "--trust review");
    let a_id = a["id"].as_str().unwrap().to_string();
    let b_id = b["id"].as_str().unwrap().to_string();

    let (got, out) = take("");
    let pending_ids: Vec<String> = desk_pending("tb").iter().map(|i| i["id"].as_str().unwrap_or("").to_string()).collect();
    assert!(got == vec![b_id.clone()] && pending_ids == vec![a_id.clone()], "with no id the newest waiting item is taken back: {got:?} {pending_ids:?} {out}");

    push_capture();
    let state = desk_act(&b, "n", false, None, None);
    let _ = pop_capture();
    assert!(state == "taken" && !Path::new(&desk_result_path(&b)).exists(), "the tab does not act on an item that was taken back: {state}");

    let claim = format!("{}.claim", desk_result_path(&a));
    std::fs::write(&claim, std::process::id().to_string()).unwrap();
    let (got, out) = take(&a_id);
    assert!(got.is_empty() && out.contains("already running") && desk_pending("tb").len() == 1, "an item already running is not taken back: {out}");
    std::fs::remove_file(&claim).unwrap();

    std::thread::sleep(std::time::Duration::from_millis(5));
    let c = desk_cmd_item("tb", &ws_s, &json!(["--trust", "off"]), "--trust off");
    let c_id = c["id"].as_str().unwrap().to_string();
    let (mut got, out) = take("all");
    got.sort();
    let mut want = vec![a_id, c_id];
    want.sort();
    assert!(got == want && desk_pending("tb").is_empty(), "all takes back every waiting item: {got:?} {out}");

    let (got, out) = take("");
    assert!(got.is_empty() && out.contains("nothing to take back"), "with nothing waiting it says so: {out}");

    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/desk_dedupe_test.py
#[test]
fn desk_dedupe() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_home("dedupe");
    let ws = fresh_dir("dedupe-ws");
    let prev_cwd = std::env::current_dir().unwrap();
    crate::engine::r4::workspace::enter_workspace(Some(&ws.to_string_lossy()));
    let _net = EnvGuard::set("LLM_HARNESS_DESK_NETWORK", "0");
    let _np = EnvGuard::set("LLM_HARNESS_NO_PROMPT", "1");
    let _ag = EnvGuard::remove("LLM_HARNESS_AGENT");
    let _cc = EnvGuard::remove("CLAUDE_CODE_SESSION_ID");
    let _cx = EnvGuard::remove("CODEX_SESSION_ID");
    let _ct = EnvGuard::remove("CODEX_THREAD_ID");
    let _dk = EnvGuard::remove("LLM_HARNESS_DESK");
    let _sw = EnvGuard::remove("LLM_HARNESS_SWARM_WORKER");
    let _wt = EnvGuard::set("LLM_HARNESS_DESK_WAIT", "0");
    let prev_sess = CURRENT_SESSION.lock().unwrap().clone();

    {
        let _tt = EnvGuard::set("LLM_HARNESS_DESK_TEST_TAB", "1");
        let mut p = Value::Object(parse_payload("@SESSION dd | dedupe\n@DESK --rules\n@DESK --recommend y | only prints the rules\n"));
        push_capture();
        assert!(desk_send_cmd(&mut p, "--rules"));
        assert!(desk_send_cmd(&mut p, "--rules"));
        assert!(desk_send_cmd(&mut p, "--trust review"));
        let out = pop_capture();

        let mut cmds: Vec<String> = desk_pending("dd")
            .into_iter()
            .filter(|i| i.get("argv").map(|v| v.is_array()).unwrap_or(false))
            .map(|i| {
                i["argv"].as_array().unwrap().iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(" ")
            })
            .collect();
        cmds.sort();
        assert_eq!(cmds, vec!["--rules".to_string(), "--trust review".to_string()], "the same desk command sent twice waits once, and a different one still queues");
        assert!(out.contains("already waits in the desk tab"), "the resend waits on the first copy and says so: {out}");

        let script = "@SESSION dd | s\n@PROBE /a.txt | Lines | 1-1\n";
        push_capture();
        assert!(desk_send(&mut p, script));
        assert!(desk_send(&mut p, script));
        let s_out = pop_capture();
        let scripts: Vec<Value> = desk_pending("dd").into_iter().filter(|i| !i.get("argv").map(|v| v.is_array()).unwrap_or(false)).collect();
        assert!(scripts.len() == 1 && s_out.contains("already waits in the desk tab"), "the same script sent twice waits once: {scripts:?} {s_out}");

        *CURRENT_SESSION.lock().unwrap() = Some("rv".into());
        push_capture();
        let _ = desk_queue_review();
        let _ = desk_queue_review();
        let _ = pop_capture();
        let rv = desk_pending("rv");
        assert!(rv.len() == 1 && rv[0]["argv"] == json!(["--trust", "review"]), "a trusted commit queues one --trust review, however many commits follow: {rv:?}");
    }

    {
        // With TEST_TAB unset and NO_REAL_TABS=1, desk_available stays true on Windows (or via TEST_TAB off + desk_open returning None), so force desk_open -> None while desk_available -> true:
        // On non-Windows desk_available needs TEST_TAB=1, whereas on Windows NO_REAL_TABS=1 makes desk_open return None; to test the resend-when-tab-cannot-open branch uniformly across Linux and Windows, place an older-stamp live tab record with RESTART_WAIT=0 so desk_open returns None while TEST_TAB is unset on Windows, or set an older stamp without TEST_TAB:
        let _nr = EnvGuard::set("LLM_HARNESS_NO_REAL_TABS", "1");
        let _rw = EnvGuard::set("LLM_HARNESS_DESK_RESTART_WAIT", "0");
        let mut p = Value::Object(parse_payload("@SESSION dd | dedupe\n@DESK --rules\n"));
        let script = "@SESSION dd | s\n@PROBE /a.txt | Lines | 1-1\n";
        push_capture();
        let _ = desk_send(&mut p, script);
        let _ = pop_capture();
        let scripts: Vec<Value> = desk_pending("dd").into_iter().filter(|i| !i.get("argv").map(|v| v.is_array()).unwrap_or(false)).collect();
        assert_eq!(scripts.len(), 1, "a resend whose tab cannot open leaves the waiting copy in place");
    }

    *CURRENT_SESSION.lock().unwrap() = prev_sess;
    let _ = std::env::set_current_dir(&prev_cwd);
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/desk_view_memory_test.py
#[test]
fn desk_view_memory() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_home("dvm");
    let d = fresh_dir("dvm-desk");
    let _sd = SharedDirGuard::set(&d);
    let _net = EnvGuard::set("LLM_HARNESS_DESK_NETWORK", "0");

    let prefs = || load_json(Path::new(&desk_prefs_path()), json!({}));
    desk_guide_toggle();
    desk_zoom_note("+", true, None, None);
    desk_zoom_note("+", true, None, None);
    desk_zoom_note("-", true, None, None);
    assert!(prefs()["zoom"] == 1 && prefs()["guide"] == false, "+ + - leaves a zoom of 1, and the guide preference stays: {}", prefs());
    desk_zoom_note("0", true, None, None);
    assert_eq!(prefs()["zoom"], 0, "0 resets the zoom");
    desk_zoom_note("+", false, Some(18), None);
    assert_eq!(prefs()["font_y"], 18, "a console window keeps its font height");

    *TEST_FIND_WIN.lock().unwrap() = Some((1234, true));
    *TEST_WIN_RECT.lock().unwrap() = Some(Some(json!({"max": false, "rect": [10, 20, 900, 600]})));
    assert!(
        desk_window_remember("a", None) && prefs()["rect"] == json!([10, 20, 900, 600]) && prefs()["max"] == false,
        "a window's place and size are saved: {}",
        prefs()
    );
    assert!(!desk_window_remember("a", None), "an unchanged window is not saved again");

    *TEST_WIN_RECT.lock().unwrap() = Some(Some(json!({"max": true})));
    assert!(
        desk_window_remember("a", None) && prefs()["max"] == true && prefs()["rect"] == json!([10, 20, 900, 600]),
        "a maximised window is remembered as maximised, keeping the last normal size: {}",
        prefs()
    );

    *TEST_WIN_RECT.lock().unwrap() = Some(None);
    assert!(!desk_window_remember("a", None), "a minimised window is not saved");

    *TEST_FIND_WIN.lock().unwrap() = Some((1234, false));
    *TEST_WIN_RECT.lock().unwrap() = Some(Some(json!({"max": false, "rect": [0, 0, 500, 400]})));
    assert!(
        !desk_window_remember("a", None) && prefs()["rect"] == json!([10, 20, 900, 600]),
        "a window only guessed at is not saved"
    );

    *TEST_FIND_WIN.lock().unwrap() = None;
    *TEST_WIN_RECT.lock().unwrap() = None;

    std::fs::create_dir_all(desk_dir()).unwrap();
    assert!(!desk_other_tab_alive("a"), "with no other tab record, the window is this tab's own");
    std::fs::write(Path::new(&desk_dir()).join("_tab_b.json"), json!({"pid": 99999999, "at": 0, "beat": 0}).to_string()).unwrap();
    assert!(!desk_other_tab_alive("a"), "a dead tab's record does not share the window");

    let _ = std::fs::remove_dir_all(&d);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/desk_layout_test.py
#[test]
fn desk_layout() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_home("dl");
    let prefs = || load_json(Path::new(&desk_prefs_path()), json!({}));

    *TEST_FIND_WIN.lock().unwrap() = Some((1234, true));
    *TEST_WIN_RECT.lock().unwrap() = Some(Some(json!({"max": false, "rect": [10, 20, 900, 600]})));
    assert!(
        desk_window_remember("a", Some("llm-desk-A")) && prefs()["windows"]["llm-desk-A"]["rect"] == json!([10, 20, 900, 600]),
        "window A's place is saved under its name: {}",
        prefs()
    );
    *TEST_WIN_RECT.lock().unwrap() = Some(Some(json!({"max": false, "rect": [1000, 0, 700, 500]})));
    assert!(
        desk_window_remember("b", Some("llm-desk-B"))
            && prefs()["windows"]["llm-desk-B"]["rect"] == json!([1000, 0, 700, 500])
            && prefs()["windows"]["llm-desk-A"]["rect"] == json!([10, 20, 900, 600]),
        "window B's place is saved apart: {}",
        prefs()
    );
    assert!(!desk_window_remember("b", Some("llm-desk-B")), "an unchanged window is not saved again");

    *TEST_FIND_WIN.lock().unwrap() = None;
    *TEST_WIN_RECT.lock().unwrap() = None;

    let p = prefs();
    assert!(
        desk_window_prefs(&p, Some("llm-desk-A"))["rect"] == json!([10, 20, 900, 600])
            && desk_window_prefs(&p, Some("llm-desk-B"))["rect"] == json!([1000, 0, 700, 500]),
        "each window restores its own place"
    );
    assert_eq!(desk_window_prefs(&p, Some("llm-desk-C"))["rect"], json!([1000, 0, 700, 500]), "a window never seen takes the last one saved");

    desk_zoom_note("+", true, None, Some("a"));
    desk_zoom_note("+", true, None, Some("a"));
    desk_zoom_note("-", true, None, Some("b"));
    let p = prefs();
    assert!(desk_tab_zoom(&p, "a") == 2 && desk_tab_zoom(&p, "b") == 1, "each tab keeps its own zoom: {p}");
    assert_eq!(desk_tab_zoom(&p, "c"), 1, "a new tab starts at the last zoom set");
    assert_eq!(desk_join_mode(), "tabs", "the layout defaults to tabs");
    desk_pref_set(&json!({"layout": "split"}));
    assert_eq!(desk_join_mode(), "split", "and can be split panes");

    *TEST_WT_LAUNCH.lock().unwrap() = Some(vec![]);
    let wait_ok = |_t: f64, _p: Option<&mut std::process::Child>| Some(1u32);
    let cmd = vec!["py".to_string()];
    win_launch_tab("llm-desk-A", "a", &cmd, ".", Some(HashMap::new()), true, Some(&wait_ok), None, true);
    win_launch_tab("llm-desk-A", "b", &cmd, ".", Some(HashMap::new()), true, Some(&wait_ok), None, false);
    let seen = TEST_WT_LAUNCH.lock().unwrap().take().unwrap_or_default();
    assert!(
        !seen.is_empty() && seen[0][..5] == ["-w", "llm-desk-A", "split-pane", "--title", "a"],
        "split asks wt for split-pane with the tab's title: {seen:?}"
    );
    assert!(seen.len() > 1 && seen[1][2] == "new-tab", "otherwise a new tab: {seen:?}");

    assert!(desk_title_names("msg-visibility", "msg-visibility") && desk_title_names("chat msg-visibility", "msg-visibility"), "a title names the chat by its whole name");
    assert!(!desk_title_names("msg-visibility-2", "msg-visibility") && !desk_title_names("old-msg-visibility", "msg-visibility"), "a longer name does not count");

    let _ = std::fs::remove_dir_all(&home);
}

/// tests/desk_arm_test.py
#[test]
fn desk_arm() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_home("arm");
    let ws = fresh_dir("arm-ws");
    let _sd = SharedDirGuard::set(&ws.join(".git").join("terminal-only"));
    let _net = EnvGuard::set("LLM_HARNESS_DESK_NETWORK", "0");
    {
        let mut raw = DESK_RAW.lock().unwrap();
        raw.log.clear();
        raw.prev = -1e9;
        raw.last = -1e9;
    }

    let arm_s = *DESK_ARM_S;
    let st = json!({"_armed_for": "1-abc", "_armed_at": 100.0});
    assert!(desk_key_too_soon(&st, Some(100.5)), "a key half a second after the script shows is too soon");
    assert!(!desk_key_too_soon(&st, Some(100.0 + arm_s + 0.1)), "a key after the arm delay counts");
    assert!(!desk_key_too_soon(&json!({"_armed_for": null, "_armed_at": 100.0}), Some(100.1)), "with no script waiting nothing is held back");
    assert!(desk_key_too_soon(&json!({"_armed_for": "1-abc", "_armed_at": 100.0, "_prev_typed": 109.8}), Some(110.0)), "a y right after another typed key is no answer");
    assert!(!desk_key_too_soon(&json!({"_armed_for": "1-abc", "_armed_at": 100.0, "_prev_typed": 100.0 + arm_s}), Some(110.0)), "a y pressed on its own, after a pause, is an answer");
    assert!(desk_key_too_soon(&json!({"_armed_for": "1-abc", "_armed_at": 100.0, "_front_at": null}), Some(110.0)), "a key while the tab's window is not in front is no answer");
    assert!(desk_key_too_soon(&json!({"_armed_for": "1-abc", "_armed_at": 100.0, "_front_at": 109.5}), Some(110.0)), "a key just after the window came to the front is no answer");
    assert!(!desk_key_too_soon(&json!({"_armed_for": "1-abc", "_armed_at": 100.0, "_front_at": 105.0}), Some(110.0)), "a key once the window has been in front a while is an answer");

    let mut it = json!({"id": "x-1"});
    desk_mark_answer(&mut it, &json!({"_armed_at": 100.0, "_prev_typed": 104.0}), Some(106.5));
    assert_eq!(
        desk_answer_label(&it),
        "the chat's script x-1, approved with y in its desk tab (the key came 6.5s after the script showed, 2.5s after the key before it)"
    );
    assert_eq!(desk_answer_label(&json!({"id": "x-2"})), "the chat's script x-2, approved with y in its desk tab");

    let ssh = json!({"script": "@SESSION s | x\n@RUN_BLOCK\nssh pi@board sudo systemctl restart app\n@END_RUN_BLOCK\n"});
    let git = json!({"script": "@SESSION s | x\n@RUN_BLOCK\ngit switch -c feature/x\n@END_RUN_BLOCK\n"});
    assert!(desk_retry_fits(&ssh, &["-> exited with code 255".into()]), "a failed ssh run gets the retry");
    assert!(!desk_retry_fits(&git, &["-> exited with code 1".into()]), "a plain command gets no retry");
    assert!(!desk_retry_fits(&ssh, &["  [REFUSED] git commands that change history".into()]), "a harness refusal gets no retry, even for ssh");

    let feed = |stream: &str, gaps_in: &[usize]| -> (Vec<Option<String>>, Vec<String>) {
        let mut chars: Vec<char> = stream.chars().collect();
        let total = chars.len();
        let mut gaps: HashSet<usize> = gaps_in.iter().copied().collect();
        let mut keys = vec![];
        let mut seqs = vec![];
        while !chars.is_empty() {
            let first = chars.remove(0);
            let mut nxt = |_wait: f64| -> Option<char> {
                let at = total - chars.len();
                if chars.is_empty() || gaps.contains(&at) {
                    gaps.remove(&at);
                    return None;
                }
                Some(chars.remove(0))
            };
            let seq = desk_key_assemble(first, &mut nxt);
            keys.push(desk_key_decode(&seq));
            seqs.push(seq);
        }
        (keys, seqs)
    };

    let (keys, seqs) = feed("\x1b[?2026;2$y", &[]);
    assert!(!keys.iter().any(|k| k.as_deref() == Some("y")) && seqs == vec!["\x1b[?2026;2$y"], "mode report ending in $y gives no y: {keys:?} {seqs:?}");
    let (keys, _) = feed("\x1b]11;rgb:1e1e/1e1e/1e1e\x1b\\", &[]);
    assert_eq!(keys, vec![None], "a colour reply (OSC) gives no key");
    let (keys, _) = feed("\x1b[A\x00H\x1bOHy\x1b[5~", &[]);
    let want: Vec<Option<String>> = ["up", "up", "home", "y", "pgup"].iter().map(|s| Some(s.to_string())).collect();
    assert_eq!(keys, want, "arrows, Windows pairs, SS3 keys, y and page keys still read");
    assert_eq!(feed("\x1b", &[]).0, vec![Some("esc".to_string())], "a lone Escape is Escape");
    let (keys, _) = feed("\x1b[?2026;2$y", &[7]);
    assert!(keys.iter().any(|k| k.as_deref() == Some("y")), "a reply cut by a pause can still end in a y");

    desk_note_raw(";", None, Some(200.0));
    desk_note_raw("y", Some("y"), Some(200.05));
    let prev = DESK_RAW.lock().unwrap().prev;
    assert!(prev == 200.0 && desk_key_too_soon(&json!({"_armed_for": "1-abc", "_armed_at": 100.0, "_prev_typed": prev}), Some(200.05)), "unmapped input counts as input before an answer");
    let mut it3 = json!({"id": "x-3"});
    desk_mark_answer(&mut it3, &json!({"_armed_at": 195.0}), Some(200.06));
    assert!(it3["answered"].as_str().unwrap_or("").contains("the console's input before it: ';' 0.1s before"), "answer record lists console input: {}", it3["answered"]);

    let s1 = desk_script("@GIT_COMMIT fix: x\n/a.py\n@END_GIT_COMMIT", "W", "");
    let l1: Vec<&str> = s1.split('\n').collect();
    assert_eq!(&l1[..2], &["@WORKSPACE W", "@GIT_COMMIT fix: x"], "commit block gets workspace line first");
    let s2 = desk_script("@SESSION s | x\n@GIT_STATUS", "W", "");
    assert_eq!(s2.split('\n').nth(1), Some("@WORKSPACE W"), "after @SESSION header it goes second");

    desk_note_raw("x", Some("x"), Some(300.0));
    desk_note_raw("y", Some("y"), Some(305.0));
    desk_note_raw("y", Some("y"), Some(305.4));
    assert_eq!(DESK_RAW.lock().unwrap().prev, 300.0, "a y pressed again keeps the time before the first y");
    desk_note_raw(";", None, Some(306.0));
    desk_note_raw("y", Some("y"), Some(306.1));
    assert_eq!(DESK_RAW.lock().unwrap().prev, 306.0, "a y right after other input is still input after input");

    assert!(desk_retry_fits(&ssh, &["Connection closed by 192.168.50.30 port 22".into(), "-> exited with code 1".into()]), "ssh login closed by server gets retry");
    let t = 1000.0;
    assert!(desk_too_soon_reason(&json!({"_armed_for": "x", "_armed_at": 900.0, "_front_at": t - 0.3, "_prev_typed": 0.0}), Some(t)).contains("came to the front 0.3s ago"));
    assert!(desk_too_soon_reason(&json!({"_armed_for": "x", "_armed_at": 900.0, "_front_at": 900.0, "_prev_typed": t - 0.2}), Some(t)).contains("another key came 0.2s before it"));
    assert!(desk_too_soon_reason(&json!({"_armed_for": "x", "_armed_at": 900.0, "_front_at": null, "_prev_typed": 0.0}), Some(t)).contains("not the one in front"));
    assert_eq!(desk_too_soon_reason(&json!({"_armed_for": "x", "_armed_at": 900.0, "_front_at": 900.0, "_prev_typed": 0.0}), Some(t)), "");

    {
        let mut raw = DESK_RAW.lock().unwrap();
        raw.log.clear();
        raw.prev = -1e9;
        raw.last = -1e9;
    }
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/desk_reopen_test.py
#[test]
fn desk_reopen() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_home("reopen");
    let ws = fresh_dir("reopen-ws");
    let _sd = SharedDirGuard::set(&ws.join(".git").join("terminal-only"));
    let _net = EnvGuard::set("LLM_HARNESS_DESK_NETWORK", "0");

    let item = json!({"id": "1-abc000", "session": "s1"});
    *TEST_DESK_OPEN.lock().unwrap() = Some(vec![]);
    let _ = desk_wait(&item, 2.4, Some("/proj"));
    let opened = TEST_DESK_OPEN.lock().unwrap().take().unwrap_or_default();
    assert!(!opened.is_empty() && opened[0] == ("s1".to_string(), "/proj".to_string()), "a closed tab is opened again while the script waits: {opened:?}");

    save_json(Path::new(&desk_tab_path("s1")), &json!({"pid": std::process::id(), "beat": now()})).unwrap();
    *TEST_DESK_OPEN.lock().unwrap() = Some(vec![]);
    let _ = desk_wait(&item, 2.4, Some("/proj"));
    let opened = TEST_DESK_OPEN.lock().unwrap().take().unwrap_or_default();
    assert!(opened.is_empty(), "an open tab is left alone: {opened:?}");

    let _ = std::fs::remove_file(desk_tab_path("s1"));
    *TEST_DESK_OPEN.lock().unwrap() = Some(vec![]);
    let _ = desk_wait(&item, 2.4, None);
    let opened = TEST_DESK_OPEN.lock().unwrap().take().unwrap_or_default();
    assert!(opened.is_empty(), "a wait with no project opens nothing: {opened:?}");

    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/desk_run_cmd_test.py (in-process checks; the Python _Mirror run_console_output monkeypatch stays Python-only, and the FRESH_RUN subprocess check stays active in desk_run_cmd_test.py)
#[test]
fn desk_run_cmd_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_home("deskrun");
    let ws = fresh_dir("deskrun-ws");
    let prev_cwd = std::env::current_dir().unwrap();
    crate::engine::r4::workspace::enter_workspace(Some(&ws.to_string_lossy()));
    let _net = EnvGuard::set("LLM_HARNESS_DESK_NETWORK", "0");
    let _np = EnvGuard::set("LLM_HARNESS_NO_PROMPT", "1");
    let _tt = EnvGuard::set("LLM_HARNESS_DESK_TEST_TAB", "1");
    let _wt = EnvGuard::set("LLM_HARNESS_DESK_WAIT", "0");
    let _dk = EnvGuard::remove("LLM_HARNESS_DESK");
    let _sw = EnvGuard::remove("LLM_HARNESS_SWARM_WORKER");
    let prev_sess = CURRENT_SESSION.lock().unwrap().clone();

    let mut p = Value::Object(parse_payload("@SESSION dr | board restart\n@DESK --run ssh pi@10.0.0.5 sudo systemctl restart app\n@DESK --trust review\n"));
    assert_eq!(p["desk_runs"], json!(["ssh pi@10.0.0.5 sudo systemctl restart app"]));
    assert_eq!(p["desk_cmds"], json!(["--trust review"]));

    push_capture();
    let unsaid = desk_run_cmd(&mut p, "ssh pi@10.0.0.5 sudo systemctl restart app");
    let out = pop_capture();
    assert!(!unsaid && out.contains("[DESK REFUSED]") && out.contains("--recommend <y|n>") && desk_pending("dr").is_empty(), "a command with no recommended answer never reaches the user: {out}");
    p["desk_cmds"] = json!(["--trust review", "--recommend y | the service needs the restart"]);

    push_capture();
    let sent = desk_run_cmd(&mut p, "ssh pi@10.0.0.5 sudo systemctl restart app");
    let _ = desk_run_cmd(&mut p, "ssh pi@10.0.0.5 sudo systemctl restart app");
    let out = pop_capture();
    let items = desk_pending("dr");
    assert!(sent && items.len() == 1 && items[0]["script"].as_str().unwrap_or("").contains("ssh pi@10.0.0.5 sudo systemctl restart app"), "it waits once in the desk tab: {items:?}");
    assert!(items[0]["console"] == json!(true) && !desk_runs_in_view(&items[0]), "on y it takes the tab's console");
    assert_eq!(items[0]["recommend"], json!({"key": "y", "why": "the service needs the restart"}), "the queued command keeps the chat's answer for the tab to show");
    assert!(out.contains("already waits in the desk tab"), "a resend waits on the same one: {out}");
    assert!(desk_runs_in_view(&json!({"script": "@RUN_BLOCK\nx\n@END_RUN_BLOCK"})), "an ordinary script still runs in the view");
    assert!(
        desk_needs_console("ssh -t pi@10.0.0.5 sudo reboot")
            && desk_needs_console("C:\\Windows\\System32\\OpenSSH\\scp.exe a b")
            && desk_needs_console("sudo ls")
            && !desk_needs_console("npm test")
            && !desk_needs_console(""),
        "ssh, scp and sudo ask at the console; other commands do not"
    );

    *CURRENT_SESSION.lock().unwrap() = Some("dr".into());
    push_capture();
    let _ = desk_send_run("ssh pi@10.0.0.5 uptime");
    let _ = desk_send_run("cargo build");
    let _ = pop_capture();
    let pending = desk_pending("dr");
    let ssh_item = pending.iter().find(|i| i["script"].as_str().unwrap_or("").contains("ssh pi@10.0.0.5 uptime")).unwrap();
    let cargo_item = pending.iter().find(|i| i["script"].as_str().unwrap_or("").contains("cargo build")).unwrap();
    assert!(ssh_item["console"] == json!(true) && cargo_item.get("console").and_then(Value::as_bool) != Some(true), "ssh runs at console, cargo build in background");

    assert!(DESK_RUN_FAILED_RE.is_match("  -> exited with code 255: judge it") && DESK_RUN_FAILED_RE.is_match("  [FAILED] x") && !DESK_RUN_FAILED_RE.is_match("  [exit 0 | 7.9s]"));
    std::fs::create_dir_all(desk_dir()).unwrap();
    desk_exit_log("dr", "the view ended: None");
    let log_txt = std::fs::read_to_string(Path::new(&desk_dir()).join(format!("_tab_{}.log", desk_name("dr")))).unwrap();
    assert!(log_txt.contains("the view ended: None"), "a tab's end is logged next to its record");
    let _ = desk_flush_keys();
    let _ = run_console_input();

    let fake_item = json!({"id": "9999-test-fallback", "session": "dr"});
    let ws_s = ws.to_string_lossy().into_owned();
    let cap_lines = vec![
        "\x1b[1;36m=== RUN: ssh pi ===\x1b[0m".to_string(),
        "  [Bluetooth Daemon] active".to_string(),
        "=== THIS SESSION: dr ===".to_string(),
    ];
    desk_ensure_user_run(&fake_item, &ws_s, &cap_lines, "the chat's script 9999-test-fallback, approved with y in its desk tab").unwrap();
    let joined = desk_run_output(&fake_item).join("\n");
    assert!(desk_run_recorded(&fake_item) && joined.contains("[Bluetooth Daemon] active") && !joined.contains("THIS SESSION"), "desk_ensure_user_run strips ANSI and footer: {joined}");

    let done_it = json!({"id": "8888-fallback-only", "session": "dr"});
    save_json(
        Path::new(&desk_result_path(&done_it)),
        &json!({"state": "ran", "exit": 0, "at": now(), "output": ["\x1b[32m  [Bluetooth Daemon] ok\x1b[0m", "=== THIS SESSION: dr ==="]}),
    )
    .unwrap();
    push_capture();
    desk_deliver_done_runs("host-1", &HashSet::new());
    let fb1 = pop_capture();
    push_capture();
    desk_deliver_done_runs("host-1", &HashSet::new());
    let fb2 = pop_capture();
    assert!(fb1.contains("[Bluetooth Daemon] ok") && !fb1.contains("THIS SESSION") && fb2.is_empty(), "desk_deliver_done_runs delivers once per host: ({fb1:?}, {fb2:?})");

    std::fs::write(ws.join("README.md"), "hi\n").unwrap();
    assert!(sandbox_mount_missing(&ws_s, "").iter().any(|x| x == "README.md"));
    assert!(sandbox_mount_missing(&ws_s, ".git\n.llm_harness\n.venv\n").iter().any(|x| x == "README.md"));
    assert!(sandbox_mount_missing(&ws_s, ".git\nREADME.md\n").is_empty());

    *CURRENT_SESSION.lock().unwrap() = prev_sess;
    let _ = std::env::set_current_dir(&prev_cwd);
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}

/// A chat inside Antigravity's sandbox with no desk tab open: its request waits unseen in the queue, once, and is never reported as sent.
#[test]
fn desk_no_tab_waits_unseen() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_home("desknotab");
    let ws = fresh_dir("desknotab-ws");
    let prev_cwd = std::env::current_dir().unwrap();
    crate::engine::r4::workspace::enter_workspace(Some(&ws.to_string_lossy()));
    let _net = EnvGuard::set("LLM_HARNESS_DESK_NETWORK", "0");
    let _np = EnvGuard::set("LLM_HARNESS_NO_PROMPT", "1");
    let _tt = EnvGuard::set("LLM_HARNESS_DESK_TEST_TAB", "1");
    let _wt = EnvGuard::set("LLM_HARNESS_DESK_WAIT", "0");
    let _ag = EnvGuard::set("LLM_HARNESS_AGENT", "antigravity");
    let _dk = EnvGuard::remove("LLM_HARNESS_DESK");
    let _sw = EnvGuard::remove("LLM_HARNESS_SWARM_WORKER");
    let prev_sess = CURRENT_SESSION.lock().unwrap().clone();
    TEST_NO_TAB.with(|c| c.set(true));

    let cmd = "ssh pi@10.0.0.5 uptime";
    let mut p = Value::Object(parse_payload(&format!("@SESSION nt | sandboxed chat\n@DESK --run {cmd}\n@DESK --recommend y | only reads the uptime\n")));
    push_capture();
    let sent = desk_run_cmd(&mut p, cmd);
    let again = desk_run_cmd(&mut p, cmd);
    let out = pop_capture();
    let items = desk_pending("nt");
    assert!(sent && again && items.len() == 1 && items[0]["unseen"] == json!(true) && items[0]["console"] == json!(true), "it waits once, marked unseen: {items:?}");
    assert!(
        out.contains("NOT SEEN YET") && out.contains("Nothing ran and nobody has seen it") && out.contains("--desk nt") && out.contains("Antigravity's sandbox") && out.contains(&desk_dir()),
        "the chat hears plainly that it waits, why, and what to open once: {out}"
    );
    assert!(!out.contains("[REFUSED]") && !out.contains("went to the tab") && !out.contains("has not answered yet"), "an unseen request is never reported as sent: {out}");
    assert!(out.contains("already waits in the desk tab"), "a resend waits on the same one: {out}");

    *CURRENT_SESSION.lock().unwrap() = Some("nt".into());
    push_capture();
    let sent_run = desk_send_run("cargo build");
    let out_run = pop_capture();
    assert!(sent_run && out_run.contains("NOT SEEN YET") && !out_run.contains("went on its own to the tab"), "an off-list @RUN waits unseen too: {out_run}");
    assert!(desk_pending("nt").iter().filter(|i| i["unseen"] == json!(true)).count() == 2);

    std::fs::create_dir_all(desk_dir()).unwrap();
    save_json(Path::new(&desk_tab_path("ns")), &json!({"pid": std::process::id(), "beat": now(), "code": "older"})).unwrap();
    let mut ps = Value::Object(parse_payload(&format!("@SESSION ns | stale tab\n@DESK --run {cmd}\n@DESK --recommend y | only reads the uptime\n")));
    push_capture();
    let stale = desk_run_cmd(&mut ps, cmd);
    let out_stale = pop_capture();
    assert!(!stale && out_stale.contains("[REFUSED]") && out_stale.contains("older harness") && desk_pending("ns").is_empty(), "a live tab that would not restart is never handed a request: {out_stale}");

    let t = now();
    let old = json!({"id": "1-abcdef", "session": "nt", "at": t - 1200.0, "unseen": true});
    let w = desk_age_warning(&old, t).unwrap_or_default();
    assert!(w.contains("waited 20 min") && w.contains("check that it still fits"), "an old unseen request warns of its age: {w}");
    assert!(desk_age_warning(&json!({"at": t - 1200.0}), t).is_none() && desk_age_warning(&json!({"at": t - 60.0, "unseen": true}), t).is_none(), "a seen or fresh request carries no warning");

    TEST_NO_TAB.with(|c| c.set(false));
    *CURRENT_SESSION.lock().unwrap() = prev_sess;
    let _ = std::env::set_current_dir(&prev_cwd);
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/desk_chat_state_test.py (in-process checks; subprocess --new-turn/--turn-end checks stay active in desk_chat_state_test.py)
#[test]
fn desk_chat_state_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_home("chatstate");
    let ws = fresh_dir("chatstate-ws");
    let prev_cwd = std::env::current_dir().unwrap();
    crate::engine::r4::workspace::enter_workspace(Some(&ws.to_string_lossy()));

    let turn_p = agent_turn_path();
    let t0 = now();
    save_json(Path::new(&turn_p), &json!({"hosts": {"h1": {"session": "s", "turn_at": t0}}})).unwrap();
    assert!(desk_chat_state("other").is_none() && desk_chat_chip("other").is_empty(), "a session with no turn shows no sign");
    let st = desk_chat_state("s");
    assert!(st.as_ref().map(|x| x.0.as_str()) == Some("turn"), "host without end-of-turn shows turn: {st:?}");

    save_json(Path::new(&sessions_path()), &json!({"s": {"last_active": now()}})).unwrap();
    assert!(desk_chat_chip("s").contains("CHAT WORKING"), "recent script shows CHAT WORKING: {}", desk_chat_chip("s"));

    save_json(Path::new(&sessions_path()), &json!({"s": {"last_active": now() - 3600.0}})).unwrap();
    let chip = desk_chat_chip("s");
    assert!(chip.contains("chat quiet") && !chip.contains("CHAT WORKING"), "idle host shows chat quiet: {chip}");

    save_json(Path::new(&turn_p), &json!({"hosts": {"h1": {"session": "s", "turn_at": t0, "ended_at": t0 + 1.0}}})).unwrap();
    let st = desk_chat_state("s");
    assert!(st.as_ref().map(|x| x.0.as_str()) == Some("done") && desk_chat_chip("s").contains("CHAT DONE"), "ended turn shows done: {st:?}");

    save_json(Path::new(&turn_p), &json!({"hosts": {"h1": {"session": "s", "turn_at": t0 + 2.0, "ended_at": t0 + 1.0}}})).unwrap();
    let st = desk_chat_state("s");
    let hdr = desk_header("s", &json!({"view": "both", "outputs": true, "follow": true}), 200);
    assert!(st.as_ref().map(|x| x.0.as_str()) == Some("working") && hdr[0].contains("CHAT WORKING"), "next prompt shows working in header: {st:?} {}", hdr[0]);

    let _ = std::env::set_current_dir(&prev_cwd);
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/desk_test.py (in-process checks; subprocess @TAKEOVER/@DESK checks stay active in desk_test.py, and desk_handle 'y' spawning current_exe() stays covered by subprocess suites)
#[test]
fn desk_core() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_home("desk-core");
    let ws = fresh_dir("desk-core-ws");
    let prev_cwd = std::env::current_dir().unwrap();
    let a = ws.join("a.txt");
    std::fs::write(&a, "one\ntwo\nthree\nfour\n").unwrap();
    crate::engine::r4::workspace::enter_workspace(Some(&ws.to_string_lossy()));
    let ws_s = ws.to_string_lossy().into_owned();
    let _net = EnvGuard::set("LLM_HARNESS_DESK_NETWORK", "0");
    let _np = EnvGuard::set("LLM_HARNESS_NO_PROMPT", "1");
    let _ag = EnvGuard::remove("LLM_HARNESS_AGENT");
    let _dk = EnvGuard::remove("LLM_HARNESS_DESK");
    let _sw = EnvGuard::remove("LLM_HARNESS_SWARM_WORKER");
    let prev_sess = CURRENT_SESSION.lock().unwrap().clone();

    let ansi = regex::Regex::new(r"\x1b\[[0-9;]*m").unwrap();
    let strip = |s: &str| ansi.replace_all(s, "").into_owned();

    assert!(desk_wanted(&Value::Object(parse_payload("@SESSION a | x\n@TEXT_REPLACE /a.txt\n=== OLD ===\ntwo\n=== NEW ===\nTWO\n=== END ===\n"))));
    assert!(desk_wanted(&Value::Object(parse_payload("@SESSION a | x\n@GIT_COMMIT m\n/a.txt\n@END_GIT_COMMIT\n"))));
    assert!(!desk_wanted(&Value::Object(parse_payload("@SESSION a | x\n@GIT_STATUS\n@PROBE /a.txt | Lines | all\n"))));
    let s = desk_script("@SESSION a | x\n@PROBE /a.txt | Lines | all", &ws_s, "");
    assert!(s.split('\n').nth(1) == Some(format!("@WORKSPACE {ws_s}").as_str()) && desk_script("@SESSION a\n@WORKSPACE /x\n", &ws_s, "") == "@SESSION a\n@WORKSPACE /x\n");

    let script = [
        "@SESSION a | x", "@FILE /a.txt", "@HUNK TOP | t", "=== OLD ===", "two", "three", "=== NEW ===", "TWO", "THREE", "=== END ===",
        "@TEXT_REPLACE /a.txt", "=== OLD ===", "gone line", "=== NEW ===", "x", "=== END ===",
        "@NEW_FILE /b.txt", "brand new", "@END_NEW_FILE", "@RUN_BLOCK", "del /q C:\\temp\\x", "@END_RUN_BLOCK", "@GIT_PUSH",
    ]
    .join("\n");
    let v = desk_preview(&script, &ws_s);
    let p: Vec<String> = v.iter().map(|l| strip(l)).collect();
    let joined = p.join("\n");
    assert!(
        p.iter().any(|l| l == "  at line 2 of /a.txt")
            && p.iter().any(|l| l == "    1   one")
            && p.iter().any(|l| l == "    2 - two")
            && p.iter().any(|l| l == "    3 - three")
            && p.iter().any(|l| l == "    2 + TWO")
            && p.iter().any(|l| l == "    4   four")
            && v.iter().any(|l| l.contains("48;5;52m") && l.contains("two"))
            && v.iter().any(|l| l.contains("48;5;22m") && l.contains("TWO")),
        "hunk preview diff failed:\n{joined}"
    );
    let sv = |xs: &[&str]| xs.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let rows: Vec<String> = desk_hunk_view(Some("/a.txt"), &sv(&["one", "two"]), &sv(&["one", "# hi", "two"]), "=== NEW ===", Some(&sv(&["one", "two", "three", "four", ""])), false)
        .iter()
        .map(|r| strip(r))
        .collect();
    assert!(rows.iter().any(|r| r == "    1   one") && rows.iter().any(|r| r == "    2 + # hi") && rows.iter().any(|r| r == "    2   two") && !rows.iter().any(|r| r.starts_with("    1 -")), "hunk context rows: {rows:?}");

    let c = code_paint("def f(x): return 'a' + 1  # hi", Some("py"), "");
    assert!(
        c.contains(&format!("{}mdef", CODE_COLORS["kw"]))
            && c.contains(&format!("{}mf", CODE_COLORS["fn"]))
            && c.contains(&format!("{}m'a'", CODE_COLORS["str"]))
            && c.contains(&format!("{}m1", CODE_COLORS["num"]))
            && c.contains(&format!("{}m# hi", CODE_COLORS["com"]))
            && strip(&c) == "def f(x): return 'a' + 1  # hi"
            && code_lang(Some("/x.ts")) == Some("c")
            && code_paint("plain", code_lang(Some("/x.md")), "") == "plain",
        "code_paint: {c:?}"
    );
    assert!(joined.contains("OLD is not found in /a.txt"));
    assert!(joined.contains("<- new file") && p.iter().any(|l| l == "    1 + brand new"));
    assert!(joined.contains("RUNS ON THIS COMPUTER AS YOU") && p.iter().any(|l| l == "  del /q C:\\temp\\x") && joined.contains("publishes"));
    for l in script.split('\n') {
        if !l.trim().is_empty() && !l.starts_with("===") {
            assert!(joined.contains(l.trim()), "preview omitted line: {l}");
        }
    }
    assert!(paint_line("  [REFUSED] no").starts_with("\x1b[1;31m") && paint_line("  [OK] yes").starts_with("\x1b[32m") && paint_line("plain") == "plain");

    let ok_script = ["@SESSION alpha | desk test", "@SCOPE desk test | a.txt", "@TEXT_REPLACE /a.txt", "=== OLD ===", "two", "=== NEW ===", "TWO", "=== END ===", ""].join("\n");
    let item = desk_queue("alpha", &ok_script, &ws_s);
    assert!(desk_pending("alpha").iter().map(|i| i["id"].clone()).collect::<Vec<_>>() == vec![item["id"].clone()] && desk_pending("beta").is_empty());
    push_capture();
    let st = desk_act(&item, "n", false, None, None);
    let _ = pop_capture();
    let ur = load_json(Path::new(&user_runs_path()), json!({}));
    let has_cancel = ur.as_object().map(|m| m.values().any(|v| v.as_array().map(|arr| arr.iter().any(|r| r["what"].as_str().unwrap_or("").contains("CANCELLED"))).unwrap_or(false))).unwrap_or(false);
    assert!(
        st == "cancelled"
            && std::fs::read_to_string(&a).unwrap() == "one\ntwo\nthree\nfour\n"
            && desk_pending("alpha").is_empty()
            && desk_wait(&item, 0.1, None).and_then(|r| r["state"].as_str().map(String::from)).as_deref() == Some("cancelled")
            && has_cancel,
        "n cancels and notifies chat: st={st} has_cancel={has_cancel}"
    );

    {
        let _no_tt = EnvGuard::remove("LLM_HARNESS_DESK_TEST_TAB");
        assert_eq!(desk_available(), cfg!(windows), "the desk exists only on Windows");
    }

    let _tt = EnvGuard::set("LLM_HARNESS_DESK_TEST_TAB", "1");
    let _wt = EnvGuard::set("LLM_HARNESS_DESK_WAIT", "0");
    let mut p_ok = Value::Object(parse_payload(&ok_script));
    push_capture();
    let sent = desk_send(&mut p_ok, &ok_script);
    let out = pop_capture();
    assert!(sent && out.contains("[DESK]") && out.contains("has not answered yet") && desk_pending("alpha").len() == 1, "desk_send queues and waits: {out}");

    *CURRENT_SESSION.lock().unwrap() = Some("alpha".into());
    push_capture();
    let sent_run = desk_send_run("npm test");
    let out_run = pop_capture();
    assert!(sent_run && out_run.contains("[DESK]") && desk_pending("alpha").iter().any(|i| i["script"].as_str().unwrap_or("").contains("@RUN_BLOCK\nnpm test\n@END_RUN_BLOCK")));
    for i in desk_pending("alpha") {
        if i["script"].as_str().unwrap_or("").contains("npm test") {
            let _ = std::fs::remove_file(desk_item_path(&i));
        }
    }

    let mut pc = Value::Object(parse_payload("@SESSION alpha | desk cmd\n@DESK --rules\n"));
    assert!(pc["desk_cmds"] == json!(["--rules"]) && pc.get("desk").and_then(Value::as_bool) != Some(true));
    push_capture();
    let bad1 = desk_send_cmd(&mut pc, "--workspace /x --rules");
    let bad2 = desk_send_cmd(&mut pc, "del /q x");
    let bad_out = pop_capture();
    assert!(!bad1 && !bad2 && bad_out.matches("[REFUSED] @DESK").count() == 2, "refuses bad @DESK cmds: {bad_out}");
    assert!(
        desk_widens(&sv(&["--trust", "alpha"]))
            && desk_widens(&sv(&["--agent-allow", "npm"]))
            && !desk_widens(&sv(&["--trust", "review"]))
            && desk_cmd_rows(&json!({"ws": ws_s, "argv": ["--trust", "alpha"]})).join("").contains("widens")
    );

    *CURRENT_SESSION.lock().unwrap() = prev_sess;
    let _ = std::env::set_current_dir(&prev_cwd);
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/desk_tui_test.py
// Comment (decision): M-008 Python-only internals kept in tests/desk_tui_test.py (not faked here):
// (1) harness_core.py Python launcher stamp via g.__file__ reassignment;
// (2) KeyboardInterrupt raised from a monkeypatched desk_act during console/SSH run (Rust has no KeyboardInterrupt);
// (3) Python monkeypatches of desk_act/desk_spawn_run/desk_review_rows/ask_line/copy_to_clipboard/shutil.get_terminal_size
//     and spawning current_exe() in desk_act/desk_spawn_run (covered by subprocess desk suites).
#[test]
fn desk_tui_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_home("tui");
    let ws = fresh_dir("tui-ws");
    let prev_cwd = std::env::current_dir().unwrap();
    crate::engine::r4::workspace::enter_workspace(Some(&ws.to_string_lossy()));
    let ws_s = ws.to_string_lossy().into_owned();
    let _net = EnvGuard::set("LLM_HARNESS_DESK_NETWORK", "0");
    let _np = EnvGuard::set("LLM_HARNESS_NO_PROMPT", "1");
    let _dk = EnvGuard::remove("LLM_HARNESS_DESK");
    let _sw = EnvGuard::remove("LLM_HARNESS_SWARM_WORKER");
    let _nr = EnvGuard::remove("LLM_HARNESS_NO_REAL_TABS");
    let _sr = EnvGuard::remove("LLM_SUITE_RUN");

    let ansi = regex::Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]").unwrap();
    let plain = |s: &str| ansi.replace_all(s, "").into_owned();

    // 1. ansi_wrap and desk_key_decode
    let mut line = String::from("\x1b[42m");
    for i in 0..20 {
        line.push_str(&format!("\x1b[3{}mab\x1b[39m", i % 7 + 1));
    }
    let wr = ansi_wrap(&line, 10);
    assert!(
        wr.len() >= 4 && wr[1..].iter().all(|r| r.starts_with("\x1b[42") || r.chars().take(12).collect::<String>().contains("\x1b[42")),
        "wrapped line keeps background on every row: {wr:?}"
    );
    let rows = ansi_wrap(&format!("\x1b[31m{}", "x".repeat(25)), 10);
    assert!(
        rows.len() == 3
            && rows.iter().map(|r| plain(r)).collect::<String>() == "x".repeat(25)
            && rows.iter().all(|r| plain(r).len() <= 10)
            && rows[1].starts_with("\x1b[31m"),
        "ansi_wrap cuts by visible width and carries colour: {rows:?}"
    );
    let decoded: Vec<Option<String>> = ["\u{e0}H", "\x00Q", "\x1b[5~", "\x1b[F", "o", "Z", "3", "k", "p", "\r", "+", "=", "-", "0", "t", "h", "f"]
        .iter()
        .map(|s| desk_key_decode(s))
        .collect();
    let want_dec: Vec<Option<String>> = [Some("up"), Some("pgdn"), Some("pgup"), Some("end"), Some("o"), None, Some("3"), Some("k"), Some("p"), None, Some("+"), Some("+"), Some("-"), Some("0"), Some("t"), Some("h"), Some("f")]
        .iter()
        .map(|o| o.map(String::from))
        .collect();
    assert_eq!(decoded, want_dec, "keys decode from Windows pairs, escape sequences and letters");

    // 2. desk_frame, desk_step, anchoring, view filters 1-4, desk_script_cat, follow/home/end, _mul
    let mk_entry = |key: &str, kind: &'static str, cat: &str, at: f64, body_n: usize, out_n: usize, long: bool, waiting: bool, item: Option<Value>| -> DeskEntry {
        let mut b: Vec<String> = (0..body_n).map(|i| format!("  {key} body {i}")).collect();
        if long {
            b.insert(0, format!("  {}", "w".repeat(200)));
        }
        DeskEntry {
            key: key.into(),
            kind,
            cat: cat.into(),
            at,
            title: format!("T {key}"),
            body: b,
            out: (0..out_n).map(|i| format!("  {key} out {i}")).collect(),
            waiting,
            running: false, queued: false,
            item,
        }
    };
    let e_base = vec![
        mk_entry("r1", "run", "read", 1.0, 3, 5, false, false, None),
        mk_entry("a1", "ask", "change", 2.0, 2, 0, false, false, None),
        mk_entry("r2", "run", "read", 3.0, 2, 4, false, false, None),
        mk_entry("r4", "run", "read", 4.0, 2, 0, true, false, None),
        mk_entry("r3", "run", "read", 5.0, 30, 0, false, false, None),
    ];
    let frame = |st: &Value, entries: &[DeskEntry]| -> (DeskFrame, (String, usize, String)) {
        let mut lay = None;
        let f = desk_frame(st, &mut lay, "s", entries, Some(80), Some(12));
        let top_row = f.rows[f.top].clone();
        (f, top_row)
    };

    let mut st = json!({"view": "both", "outputs": true, "follow": false, "anchor": ["r2", 0, 0, 3.0], "pyg": true});
    let (f, r) = frame(&st, &e_base);
    assert!(r.0 == "r2" && r.1 == 0, "the anchor puts its entry's line at the top: {r:?}");
    desk_step(&mut st, "o", &f);
    let (f, r) = frame(&st, &e_base);
    assert!(r.0 == "r2" && r.1 == 0 && st["outputs"] == json!(false), "hiding outputs keeps the same line at the top: {r:?}");
    st["outputs"] = json!(true);
    st["anchor"] = json!(["r1", 6, 0, 1.0]);
    let (f, r) = frame(&st, &e_base);
    assert!(r.0 == "r1" && r.1 == 6, "a line inside an output can be the top: {r:?}");
    desk_step(&mut st, "o", &f);
    let (f, r) = frame(&st, &e_base);
    assert!(r.0 == "r1" && plain(&r.2).contains("output hidden"), "when output is hidden, top is hidden-output line: {r:?}");
    st["outputs"] = json!(true);
    st["anchor"] = json!(["a1", 0, 0, 2.0]);
    desk_step(&mut st, "2", &f);
    let (f, r) = frame(&st, &e_base);
    assert!(r.0 == "r2" && f.shown.iter().all(|e| e.kind == "run"), "view without anchored entry shows next entry in time: {r:?}");
    desk_step(&mut st, "3", &f);
    let (_, r) = frame(&st, &e_base);
    assert!(r.0 == "a1" && r.1 == 0, "switching back returns to anchored entry: {r:?}");

    let mut e3 = e_base.clone();
    e3.push(mk_entry("c1", "run", "change", 2.5, 2, 0, false, false, None));
    e3.push(mk_entry("w1", "ask", "change", 2.7, 2, 0, false, true, Some(json!({"id": "w1"}))));
    let mut views: HashMap<&str, Vec<String>> = HashMap::new();
    for k in ["1", "2", "3", "4"] {
        let mut s3 = json!({"view": "both", "outputs": true, "follow": true, "anchor": null, "pyg": true});
        let mut lay = None;
        let f0 = desk_frame(&s3, &mut lay, "s", &e3, Some(80), Some(12));
        desk_step(&mut s3, k, &f0);
        let f1 = desk_frame(&s3, &mut lay, "s", &e3, Some(80), Some(12));
        views.insert(k, f1.shown.iter().map(|e| e.key.clone()).collect());
    }
    assert!(
        views["1"].contains(&"c1".into())
            && views["1"].contains(&"a1".into())
            && !views["2"].contains(&"c1".into())
            && views["2"].contains(&"r1".into())
            && !views["2"].contains(&"a1".into()),
        "views 1 and 2 split changes vs thinking: {views:?}"
    );
    assert!(views["4"] == vec!["w1".to_string()] && views["3"].len() == e3.len(), "view 4 shows waiting only, 3 shows all: {views:?}");
    assert!(
        desk_script_cat("@SESSION a | b\n@FILE /x.py") == "change"
            && desk_script_cat("@GIT_COMMIT m") == "change"
            && desk_script_cat("@GIT_STATUS\n@PROBE /x | Lines | 1-2\n@RUN pytest") == "read"
            && desk_script_cat("@TAKEOVER beta") == "change"
    );

    st["anchor"] = json!(["r4", 1, 0, 4.0]);
    let (mut f, _) = frame(&st, &e_base);
    let mut tops = vec![f.top];
    for _ in 0..3 {
        desk_step(&mut st, "down", &f);
        let (nf, _) = frame(&st, &e_base);
        tops.push(nf.top);
        f = nf;
    }
    assert_eq!(tops, vec![tops[0], tops[0] + 1, tops[0] + 2, tops[0] + 3], "Down moves one row at a time through wrapped lines");

    let mut st = json!({"view": "both", "outputs": true, "follow": true, "anchor": null, "pyg": true});
    let (f1, _) = frame(&st, &e_base);
    let mut e2 = e_base.clone();
    e2.push(mk_entry("r9", "run", "read", 9.0, 2, 0, false, false, None));
    let (f2, _) = frame(&st, &e2);
    assert!(f2.top == f2.maxtop && f2.rows[f2.rows.len() - 2].0 == "r9" && f2.top > f1.top, "at bottom, view follows new entries");
    desk_step(&mut st, "home", &f2);
    let mut e2b = e2.clone();
    e2b.push(mk_entry("r10", "run", "read", 10.0, 2, 0, false, false, None));
    let (f3, _) = frame(&st, &e2b);
    assert!(f3.top == 0 && st["follow"] == json!(false), "scrolled up, new entries leave view where it is");
    desk_step(&mut st, "end", &f3);
    assert_eq!(st["follow"], json!(true), "End follows again");

    // Repeated arrow cap (_mul)
    let big_rows: Vec<(String, usize, String)> = (0..520).map(|i| ("e".to_string(), i, "x".to_string())).collect();
    let fr_big = DeskFrame {
        text: String::new(),
        rows: big_rows,
        top: 50,
        height: 20,
        maxtop: 500,
        shown: vec![mk_entry("e", "run", "read", 0.0, 1, 0, false, false, None)],
        waiting: vec![],
        body: vec![],
        header: vec![],
        bar: String::new(),
        ends: HashMap::new(),
        win: HashSet::new(),
        target: None,
    };
    let mut sa = json!({"follow": false, "anchor": null, "_mul": 6});
    desk_step(&mut sa, "down", &fr_big);
    let mut sb = json!({"follow": false, "anchor": null, "_mul": 99});
    desk_step(&mut sb, "down", &fr_big);
    assert!(sa["anchor"][1] == 56 && sb["anchor"][1] == 60, "repeated arrow moves by _mul capped at half screen");

    // 3. desk_feed_add, desk_entries, desk_track, desk_follow_cli
    {
        let _ag = EnvGuard::set("CLAUDE_CODE_SESSION_ID", "h1");
        let _tt = EnvGuard::set("LLM_HARNESS_DESK_TEST_TAB", "1");
        let p_run = json!({"session": "s1", "id": "S-7"});
        let big_out = "line\n".repeat(400);
        for _ in 0..65 {
            desk_feed_add(&p_run, "@SESSION s1 | look at things\n@FILE /x.py\n@HUNK f | g\n=== OLD ===\na = 1\n=== NEW ===\na = 2\n=== END ===", &big_out).unwrap();
        }
        let feed = load_json(Path::new(&desk_feed_path("s1")), json!([]));
        let arr = feed.as_array().unwrap();
        let last_lines = arr.last().unwrap()["output"].as_str().unwrap().split('\n').count();
        assert!(arr.len() == 60 && last_lines <= 301, "feed keeps newest 60 runs and cuts output to 300 lines");

        let mut cache = DeskCache::default();
        let ents = desk_entries("s1", &ws_s, &mut cache);
        let runs: Vec<&DeskEntry> = ents.iter().filter(|e| e.kind == "run").collect();
        let last_run = runs.last().unwrap();
        assert!(
            plain(&last_run.title).contains("look at things")
                && last_run.body.iter().any(|b| plain(b).trim().starts_with("@FILE"))
                && last_run.body.iter().any(|b| plain(b).trim().ends_with("- a = 1"))
                && last_run.body.iter().any(|b| plain(b).trim().ends_with("+ a = 2")),
            "run shows aim, directives, and OLD/NEW diff"
        );

        *TEST_DESK_OPEN.lock().unwrap() = Some(vec![]);
        push_capture();
        desk_track(&p_run);
        desk_track(&p_run);
        let _ = pop_capture();
        let calls_len = TEST_DESK_OPEN.lock().unwrap().as_ref().unwrap().len();
        assert_eq!(calls_len, 2, "with no tab open, each run opens it again");

        save_json(Path::new(&desk_tab_path("s1")), &json!({"pid": std::process::id()})).unwrap();
        push_capture();
        desk_track(&p_run);
        let _ = pop_capture();
        assert_eq!(TEST_DESK_OPEN.lock().unwrap().as_ref().unwrap().len(), 2, "a live tab is never opened a second time");

        save_json(Path::new(&desk_tab_path("s1")), &json!({})).unwrap();
        push_capture();
        desk_follow_cli("off").unwrap();
        desk_track(&p_run);
        let fo = pop_capture();
        assert!(TEST_DESK_OPEN.lock().unwrap().as_ref().unwrap().len() == 2 && fo.contains("OFF"), "follow off opens no tab");

        push_capture();
        desk_follow_cli("on").unwrap();
        desk_track(&p_run);
        let _ = pop_capture();
        let calls = TEST_DESK_OPEN.lock().unwrap().take().unwrap();
        assert_eq!(calls.len(), 3, "follow on opens it again");
    }

    // 4. desk_open older-code refusal, current-code reuse, and NO_REAL_TABS
    {
        let _no_tt = EnvGuard::remove("LLM_HARNESS_DESK_TEST_TAB");
        let _rw = EnvGuard::set("LLM_HARNESS_DESK_RESTART_WAIT", "0.2");
        std::fs::create_dir_all(desk_dir()).unwrap();
        save_json(Path::new(&desk_tab_path("s2")), &json!({"pid": std::process::id(), "code": "old"})).unwrap();
        push_capture();
        let got = desk_open("s2", &ws_s);
        let out = pop_capture();
        assert!(got.is_none() && out.contains("older harness"), "live tab on older code is refused: {got:?} {out}");
        let renewed = desk_tab_path("s2").replace(crate::engine::r2::pyutil::basename(&desk_tab_path("s2")), "_renewed_s2.json");
        save_json(Path::new(&renewed), &json!({"code": desk_code_stamp(), "at": 100.0})).unwrap();
        save_json(Path::new(&desk_tab_path("s2")), &json!({"pid": std::process::id(), "code": "never matches", "at": 101.0})).unwrap();
        assert_eq!(desk_open("s2", &ws_s), Some(json!(std::process::id())), "the tab this program opened as the replacement is used, whatever its stamp");
        save_json(Path::new(&desk_tab_path("s2")), &json!({"pid": std::process::id(), "code": "never matches", "at": 99.0})).unwrap();
        push_capture();
        let older = desk_open("s2", &ws_s);
        pop_capture();
        assert!(older.is_none(), "a tab from before the replacement is not");
        std::fs::remove_file(&renewed).unwrap();

        save_json(Path::new(&desk_tab_path("s2")), &json!({"pid": std::process::id(), "code": desk_code_stamp()})).unwrap();
        assert_eq!(desk_open("s2", &ws_s), Some(json!(std::process::id())), "live tab on current code is reused");

        let _nr2 = EnvGuard::set("LLM_HARNESS_NO_REAL_TABS", "1");
        assert!(desk_open("s10", &ws_s).is_none(), "under suite runner no real desk tab opens");

        // Verify desk_code_stamp_for includes bin/llm_harness_engine(.exe) unless args_on_python is true,
        // and verify seed_worktree_work_mode copies uncommitted work_mode without clobbering existing worktree policy.
        let fake_home = ws.join("fake_stamp_home");
        std::fs::create_dir_all(fake_home.join("bin")).unwrap();
        let fake_me = fake_home.join("harness.py");
        let fake_core = fake_home.join("harness_core.py");
        let eng_name = if cfg!(windows) { "llm_harness_engine.exe" } else { "llm_harness_engine" };
        let fake_eng = fake_home.join("bin").join(eng_name);
        std::fs::write(&fake_me, "launcher").unwrap();
        std::fs::write(&fake_core, "core").unwrap();
        std::fs::write(&fake_eng, "eng-v1").unwrap();
        let fake_me_s = fake_me.to_string_lossy().into_owned();
        let s_rust_v1 = crate::engine::r2::deskact::desk_code_stamp_for(&fake_me_s, false);
        let s_py = crate::engine::r2::deskact::desk_code_stamp_for(&fake_me_s, true);
        assert_ne!(s_rust_v1, s_py, "Rust stamp must include engine binary while LLM_HARNESS_ENGINE_ARGS=0 omits it");
        std::fs::write(&fake_eng, "eng-v2-longer").unwrap();
        let s_rust_v2 = crate::engine::r2::deskact::desk_code_stamp_for(&fake_me_s, false);
        assert_ne!(s_rust_v1, s_rust_v2, "engine-only binary update must change desk_code_stamp");
        assert_eq!(s_py, crate::engine::r2::deskact::desk_code_stamp_for(&fake_me_s, true));

        let src_wt = ws.join("fake_src_ws");
        let dst_wt = ws.join("fake_dst_ws");
        std::fs::create_dir_all(&src_wt).unwrap();
        std::fs::create_dir_all(&dst_wt).unwrap();
        crate::session::write_work_mode(&src_wt, crate::session::WorkMode::Solo).unwrap();
        crate::engine::r3::swarmlife::seed_worktree_work_mode(&src_wt, &dst_wt);
        assert_eq!(crate::session::read_work_mode(&dst_wt), Some(crate::session::WorkMode::Solo));
        crate::session::write_work_mode(&src_wt, crate::session::WorkMode::Collab).unwrap();
        crate::engine::r3::swarmlife::seed_worktree_work_mode(&src_wt, &dst_wt);
        assert_eq!(crate::session::read_work_mode(&dst_wt), Some(crate::session::WorkMode::Solo), "existing worktree work_mode must not be overwritten");
    }

    // 5. desk_tui full-screen loop (alt screen, title, sync output, restarted tab, 60-key batch, scrollback s, select v, view 2 y/g guard)
    {
        let _cols = EnvGuard::set("COLUMNS", "90");
        let _lines = EnvGuard::set("LINES", "20");
        let mut ks = ["2", "o", "3", "q"].into_iter().map(String::from);
        let mut rk = |_t: f64| ks.next().or_else(|| Some("q".into()));
        let mut buf: Vec<u8> = vec![];
        let why = desk_tui("s1", &ws_s, Some(&mut rk), Some(&mut buf));
        let txt = String::from_utf8_lossy(&buf).into_owned();
        let pt = plain(&txt);
        assert!(
            why == "quit"
                && txt.contains("\x1b[?1049h")
                && txt.contains("\x1b]0;s1\x07")
                && txt.contains("\x1b[?2026h")
                && txt.contains("\x1b[?2026l")
                && pt.contains("DESK  chat s1")
                && pt.contains("2 thinking")
                && pt.contains("4 waits for you"),
            "full screen draws pinned guide, title, sync output and closes on q"
        );

        let mut ks = ["q"].into_iter().map(String::from);
        let mut rk = |_t: f64| ks.next().or_else(|| Some("q".into()));
        let mut buf: Vec<u8> = vec![];
        let _ = desk_tui("s1", &ws_s, Some(&mut rk), Some(&mut buf));
        let txt = String::from_utf8_lossy(&buf).into_owned();
        assert!(!txt.contains("\x1b[2J") && txt.contains("\x1b[K\x1b[J"), "first frame does not clear screen and clears below last row");

        {
            let _par = EnvGuard::set("LLM_HARNESS_DESK_PARENT", "1");
            let mut ks = ["q"].into_iter().map(String::from);
            let mut rk = |_t: f64| ks.next().or_else(|| Some("q".into()));
            let mut buf: Vec<u8> = vec![];
            let _ = desk_tui("s1", &ws_s, Some(&mut rk), Some(&mut buf));
            let txt = String::from_utf8_lossy(&buf).into_owned();
            assert!(!txt.contains("\x1b[?1049h") && txt.contains("\x1b[H\x1b[2J\x1b[H"), "restarted tab skips ?1049h and clears in first frame");
        }

        let mut seq: Vec<String> = std::iter::repeat("down".to_string()).take(60).collect();
        seq.push("o".into());
        seq.push("q".into());
        let mut it_k = seq.into_iter();
        let mut rk = |_t: f64| it_k.next();
        let mut buf: Vec<u8> = vec![];
        let _ = desk_tui("s1", &ws_s, Some(&mut rk), Some(&mut buf));
        let txt = String::from_utf8_lossy(&buf).into_owned();
        assert!(txt.matches("\x1b[H").count() <= 4 && it_k.next().is_none(), "60 queued scroll keys batch into <= 4 draws");

        save_json(
            Path::new(&desk_feed_path("s_copy")),
            &json!([{"id": "S-99", "at": 100.0, "script": "@SESSION s_copy | copy check\n@PROBE /a.py | Lines | 1-1", "output": "LINE_ONE\nLINE_TWO\nLINE_THREE"}]),
        )
        .unwrap();
        let mut cache_c = DeskCache::default();
        let ents_c = desk_entries("s_copy", &ws_s, &mut cache_c);
        let plain_e = desk_entry_plain(&ents_c[0]);
        assert!(plain_e.contains("LINE_ONE") && plain_e.contains("LINE_THREE") && !plain_e.contains("\x1b["), "desk_entry_plain strips ANSI and keeps full output");

        let mut ks = ["b", "any", "q"].into_iter().map(String::from);
        let mut rk = |_t: f64| ks.next().or_else(|| Some("q".into()));
        let mut buf: Vec<u8> = vec![];
        let _ = desk_tui("s_copy", &ws_s, Some(&mut rk), Some(&mut buf));
        let s_out = String::from_utf8_lossy(&buf).into_owned();
        assert!(s_out.contains("\x1b[?1049l") && s_out.matches("\x1b[?1049h").count() >= 2 && s_out.contains("LINE_THREE"), "b enters native scrollback and returns");

        let mut ks = ["v", "up", "up", "q"].into_iter().map(String::from);
        let mut rk = |_t: f64| ks.next().or_else(|| Some("q".into()));
        let mut buf: Vec<u8> = vec![];
        let _ = desk_tui("s_copy", &ws_s, Some(&mut rk), Some(&mut buf));
        let v_out = plain(&String::from_utf8_lossy(&buf));
        assert!(v_out.contains("SELECTING"), "v starts visual selection mode");
    }

    // 6. Narrow status bar wrapping & waiting script history clamping
    let long_a = desk_queue("s1", &format!("@SESSION s1 | long\n{}", (0..60).map(|i| format!("@PROBE /x{i} | Lines | 1-1")).collect::<Vec<_>>().join("\n")), &ws_s);
    let mut cache_n = DeskCache::default();
    let ents_n = desk_entries("s1", &ws_s, &mut cache_n);
    let mut lay_n = None;
    let narrow = desk_frame(
        &json!({"view": "both", "outputs": true, "follow": false, "anchor": [format!("a:{}", long_a["id"].as_str().unwrap()), 0, 0, long_a["at"]], "pyg": true}),
        &mut lay_n,
        "s1",
        &ents_n,
        Some(45),
        Some(20),
    );
    assert!(
        plain(&narrow.text).contains("n cancels it") && narrow.header.len() + narrow.body.len() + ansi_wrap(&narrow.bar, 44).len() == 20,
        "bottom status bar wraps on narrow terminals"
    );

    let hist_feed: Vec<Value> = (1..8).map(|i| json!({"id": format!("S-{i}"), "at": i as f64, "script": format!("@SESSION s_hist | hist {i}\n@PROBE /a.py | Lines | 1-1"), "output": "ok"})).collect();
    save_json(Path::new(&desk_feed_path("s_hist")), &json!(hist_feed)).unwrap();
    let mut w_hist = desk_queue("s_hist", "@SESSION s_hist | ssh check\n@RUN_BLOCK\nssh pi@10.0.0.5 uptime\n@END_RUN_BLOCK\n", &ws_s);
    w_hist["console"] = json!(true);
    save_json(Path::new(&desk_item_path(&w_hist)), &w_hist).unwrap();
    let mut cache_h = DeskCache::default();
    let ents_h = desk_entries("s_hist", &ws_s, &mut cache_h);
    let mut lay_h = None;
    let fr_h = desk_frame(
        &json!({"view": "both", "outputs": false, "follow": false, "anchor": [format!("a:{}", w_hist["id"].as_str().unwrap()), 0, 0, w_hist["at"]], "pyg": true, "guide": true}),
        &mut lay_h,
        "s_hist",
        &ents_h,
        Some(100),
        Some(30),
    );
    let body_txt = fr_h.body.iter().map(|l| plain(l)).collect::<Vec<_>>().join("\n");
    assert!(
        fr_h.top <= fr_h.maxtop && body_txt.contains("hist 7") && fr_h.target.as_ref().map(|t| t.key.as_str()) == Some(format!("a:{}", w_hist["id"].as_str().unwrap()).as_str()),
        "waiting script at bottom keeps prior history visible above it"
    );

    // 6b. The pinned prompt: it stays at the bottom while the view scrolls, s goes round the waiting ones, and a scrolled view stays where it is
    {
        use crate::engine::r2::deskscreen::{desk_next_prompt, desk_pin};
        let mut ents = ents_h.clone();
        let mut two = ents.iter().find(|e| e.waiting).unwrap().clone();
        two.key = "a:two".into();
        two.title = "SECOND PROMPT".into();
        ents.push(two);
        let waits: Vec<_> = ents.iter().filter(|e| e.waiting).cloned().collect();
        let mut st = json!({"view": "both", "outputs": true, "follow": true, "anchor": null, "pyg": true, "guide": false});
        desk_pin(&mut st, waits.first());
        assert!(st["pin"] == json!(waits[0].key) && st["follow"] == json!(false) && st["anchor"][0] == json!(waits[0].key), "a view that follows goes to the prompt: {st}");
        // The user scrolls to the top: the prompt stays below, and y still acts on it
        let frame = |st: &Value| desk_frame(st, &mut None, "s_hist", &ents, Some(100), Some(16));
        let f = frame(&st);
        desk_step(&mut st, "home", &f);
        let f = frame(&st);
        let rows: Vec<String> = f.text.split("\r\n").map(plain).collect();
        assert!(f.top == 0 && !f.win.contains(&waits[0].key) && f.target.as_ref().unwrap().key == waits[0].key, "scrolled away, the pinned prompt is still the target");
        assert!(rows.len() == 16 && rows.iter().any(|r| r.contains(plain(&waits[0].title).trim())) && plain(&f.bar).contains("1 more wait, s shows the next"), "the prompt shows above the bar and the screen keeps its height: {rows:?}");
        // s: the next one, then round to the first; the scrolled view does not move
        let at = st["anchor"].clone();
        let n = desk_next_prompt(&st, &waits).unwrap().clone();
        desk_pin(&mut st, Some(&n));
        assert!(n.key == "a:two" && st["anchor"] == at && frame(&st).target.unwrap().key == "a:two" && plain(&frame(&st).text).contains("SECOND PROMPT"), "s shows the next prompt");
        assert_eq!(desk_next_prompt(&st, &waits).unwrap().key, waits[0].key, "a skipped prompt comes back");
        assert!(desk_next_prompt(&st, &waits[1..]).is_none(), "nothing to skip to when only one waits");
        // g shows the pinned one in full, not the first that waits
        let f = frame(&st);
        desk_step(&mut st, "g", &f);
        assert!(st["anchor"][0] == json!("a:two") && frame(&st).win.contains("a:two"));
    }

    // 7. Review choices, item summary, feed rows, not_applied, color_output, header/guide/focus, runs_in_view
    let ch = desk_review_choices("  -> run --trust review at your terminal to choose: k keep it (merge into main); c keep it and go on trusting s1 (a new checkpoint from main); p keep it and push main, then go on trusting s1; d discard it (back to main; the work stays on trust/x); r <n> roll back to commit n (later ones go to a backup branch); m b<n> merge that work into main (after k or d); x b<n> delete that branch");
    let ch_keys: Vec<&str> = ch.iter().map(|c| c.0.as_str()).collect();
    assert!(ch_keys == vec!["k", "c", "p", "d", "r <n>", "m b<n>", "x b<n>"] && ch[3].1.ends_with("trust/x)"), "review choices parse with inner semicolon");

    let sm = desk_item_summary(&json!({"script": "@SESSION s1 | fix the parser\n@FILE /a.py\n@HUNK f | x\n@TEXT_REPLACE /b.py\n@RUN_BLOCK\npytest\n@END_RUN_BLOCK\n@GIT_COMMIT fix: x\n/a.py\n@END_GIT_COMMIT\n@GIT_PUSH"}));
    assert!(sm.starts_with("'fix the parser': edits /a.py, /b.py; runs a block of commands; 1 commit(s); a push"), "summary: {sm}");
    assert_eq!(desk_item_summary(&json!({"argv": ["--trust", "review"]})), "the harness command --trust review");

    let hk = "@SESSION s1 | edit\n@FILE /x.py\n@HUNK f | g\n=== OLD ===\na = 1\n=== NEW ===\na = 2\n=== END ===";
    let (gb, _) = desk_feed_rows(&json!({"script": hk, "output": "  [MISMATCH] /x.py | Scope: f | g | Check: -\n  [REFUSED (held back)] /y.py | Scope: TOP | h"}));
    assert!(plain(&gb[0]).contains("NOT APPLIED (mismatch)") && gb[1..].iter().all(|r| r.contains("\x1b[90m")) && !gb.iter().any(|r| r.contains("\x1b[41") || r.contains("\x1b[42")));
    let (ok_b, _) = desk_feed_rows(&json!({"script": hk, "output": "  [OK] /x.py | Scope: f | g | Check: PASS\n  [RELEASE REFUSED] this session's changes are not committed yet"}));
    assert!(!plain(&ok_b[0]).contains("NOT APPLIED"));

    let g80: Vec<String> = desk_header("s1", &json!({"view": "both", "outputs": true, "pyg": true, "follow": true}), 80).iter().map(|l| plain(l)).collect();
    let g80_txt = g80.join("\n");
    assert!(g80_txt.contains("t tell the chat") && g80_txt.contains("v select+scroll") && g80_txt.contains("b mouse-scrollback") && g80_txt.contains("s next prompt") && g80_txt.contains("+/-/0 text") && g80_txt.contains("q close") && g80_txt.contains("f pop on"));
    let g_col: Vec<String> = desk_header("s1", &json!({"view": "both", "outputs": true, "pyg": true, "follow": true, "guide": false}), 80).iter().map(|l| plain(l)).collect();
    assert!(!g_col.iter().any(|l| l.contains("t tell the chat")) && g_col.iter().any(|l| l.contains("h guide off")));
    assert!(desk_guide_open(None) && !desk_guide_toggle() && !desk_guide_open(None) && desk_guide_toggle());
    assert!(desk_focus_on(None) && !desk_focus_toggle() && !desk_focus_on(None) && desk_focus_toggle());

    let probe_col = desk_color_output(&[
        "=== FILE: /demo.py (Total: 2L | Line-1 Header: Valid) ===".into(),
        "--- [On-Disk Lines 1-2 of 2] ---".into(),
        "def hi():".into(),
        "    return 'ok'".into(),
        "  (0.1s)".into(),
    ]);
    assert!(probe_col.iter().any(|l| l.contains("\x1b[") && l.contains("def")) && probe_col.iter().any(|l| l.contains("\x1b[") && plain(l).contains("'ok'")));
    let toc_col = desk_color_output(&[
        "=== FILE: /demo.py (Total: 50L | Line-1 Header: Valid) ===".into(),
        "--- [SCOPE NOT RESOLVED: 'foo' not found | Signature TOC shown instead] ---".into(),
        "  L4104: def wsl_launcher(path):".into(),
        "  (0.1s)".into(),
    ]);
    assert!(toc_col.iter().any(|l| l.contains("L4104:") && l.contains("\x1b[") && l.contains("def") && l.contains("wsl_launcher")));

    assert!(desk_runs_in_view(&json!({"argv": ["--trust", "s1", "--no-sandbox"]})) && desk_runs_in_view(&json!({"script": "@SESSION s1 | x"})) && !desk_runs_in_view(&json!({"argv": ["--trust", "review"]})));
    assert!(desk_not_applied(&["  [REFUSED] the sandbox did not start: docker: Error".into()]).is_none() && desk_not_applied(&["  [REFUSED (held back)] /y.py | Scope: TOP | h".into()]).as_deref() == Some("refused"));

    // 8. Waiting sort order, starting state, wt_hidden_pids, desk_show_window, desk_tab_alive, dead/live claims, running bar
    save_json(Path::new(&desk_feed_path("s_sort")), &json!([{"id": "S-1", "at": 100.0, "script": "@SESSION s_sort | run\n@PROBE /a.py | Lines | 1-1", "output": "ok"}])).unwrap();
    let mut w_sort = desk_queue("s_sort", "@SESSION s_sort | ask\n@FILE /a.py", &ws_s);
    w_sort["at"] = json!(1.0);
    save_json(Path::new(&desk_item_path(&w_sort)), &w_sort).unwrap();
    let ents_sort = desk_entries("s_sort", &ws_s, &mut DeskCache::default());
    assert!(ents_sort.last().unwrap().waiting && ents_sort.last().unwrap().key == format!("a:{}", w_sort["id"].as_str().unwrap()));
    let mut c_st = DeskCache::default();
    c_st.starting.insert(w_sort["id"].as_str().unwrap().into(), now());
    let ents_st = desk_entries("s_sort", &ws_s, &mut c_st);
    assert!(ents_st.last().unwrap().running && !ents_st.last().unwrap().waiting);

    assert_eq!(wt_hidden_pids(Some("23560 0\n4410 132498\nnoise\n")), vec![23560]);
    assert_eq!(wt_hidden_pids(Some("4410 132498\n")), Vec::<i64>::new());
    assert_eq!(wt_hidden_pids(Some("ANY 1\n23560 0\n4410 132498\n")), vec![23560]);
    assert_eq!(wt_hidden_pids(Some("ANY 0\n8256 0\n")), Vec::<i64>::new());
    assert_eq!(desk_show_window(), cfg!(windows));

    let me = std::process::id();
    assert!(desk_tab_alive(&json!({"pid": me, "beat": now()})) && !desk_tab_alive(&json!({"pid": me, "beat": now() - 60.0})) && desk_tab_alive(&json!({"pid": me})) && !desk_tab_alive(&json!({"pid": 99999999, "beat": now()})));

    // Dead claim + non-empty live file -> recorded as interrupted (owner 2026-12-15); dead claim without live file -> waits for y and stale claim is taken over
    let itx = desk_queue("s7", "@SESSION s7 | x\n@PROBE /a.txt | Lines | 1-1", &ws_s);
    std::fs::write(format!("{}.claim", desk_result_path(&itx)), "99999999").unwrap();
    std::fs::write(desk_live_path(&itx), "half a run\n").unwrap();
    let ents7 = desk_entries("s7", &ws_s, &mut DeskCache::default());
    assert!(!ents7.last().unwrap().waiting && !ents7.last().unwrap().running && plain(&ents7.last().unwrap().title).contains("interrupted"));

    let itx2 = desk_queue("s7", "@SESSION s7 | x2\n@PROBE /a.txt | Lines | 1-1", &ws_s);
    std::fs::write(format!("{}.claim", desk_result_path(&itx2)), "99999999").unwrap();
    let ents7b = desk_entries("s7", &ws_s, &mut DeskCache::default());
    assert!(ents7b.last().unwrap().waiting && !ents7b.last().unwrap().running);
    push_capture();
    let r_stale = desk_act(&itx2, "n", false, None, None);
    let _ = pop_capture();
    assert!(r_stale != "taken" && load_json(Path::new(&desk_result_path(&itx2)), json!({}))["state"] == "cancelled");

    let ity = desk_queue("s7", "@SESSION s7 | y\n@PROBE /a.txt | Lines | 1-1", &ws_s);
    std::fs::write(format!("{}.claim", desk_result_path(&ity)), me.to_string()).unwrap();
    assert_eq!(desk_act(&ity, "n", false, None, None), "taken");

    // Running item shows RUNNING with live output and bar says y and n wait until it ends
    // Comment: a read holds no folder (owner 2026-12-29, the desk channels), so the run that holds the next edit back is an edit itself
    let it3 = desk_queue("s9", "@SESSION s9 | slow one\n@FILE /b.txt", &ws_s);
    std::fs::write(desk_live_path(&it3), "first line\n").unwrap();
    std::fs::write(format!("{}.claim", desk_result_path(&it3)), me.to_string()).unwrap();
    let ents9 = desk_entries("s9", &ws_s, &mut DeskCache::default());
    let e3 = ents9.iter().find(|e| e.key == format!("a:{}", it3["id"].as_str().unwrap())).unwrap();
    assert!(e3.running && !e3.waiting && plain(&e3.title).contains("RUNNING") && e3.out.iter().any(|l| plain(l).contains("first line")));
    let mut lay9 = None;
    let fr3 = desk_frame(&json!({"view": "both", "outputs": true, "follow": true, "anchor": null}), &mut lay9, "s9", &ents9, Some(100), Some(30));
    assert!(plain(&fr3.bar).contains("y and n wait until it ends"));
    let it4 = desk_queue("s9", "@SESSION s9 | next one\n@FILE /a.txt", &ws_s);
    let k4 = format!("a:{}", it4["id"].as_str().unwrap());
    let find4 = |es: &[DeskEntry]| es.iter().find(|e| e.key == k4).unwrap().clone();
    let e4 = find4(&desk_entries("s9", &ws_s, &mut DeskCache::default()));
    assert!(e4.queued && !e4.waiting && plain(&e4.title).contains("QUEUED behind") && !plain(&e4.title).contains("WAITS FOR YOU"), "behind a run it asks nothing of the user: {}", e4.title);
    assert_eq!(plain(&e4.body[0]).trim(), "it will ask: y runs it as you | n cancels it");
    assert!(e4.body[0].starts_with("\x1b[2m"), "greyed out: {:?}", e4.body[0]);
    let claim3 = format!("{}.claim", desk_result_path(&it3));
    std::fs::remove_file(&claim3).unwrap();
    std::fs::remove_file(desk_live_path(&it3)).unwrap();
    save_json(Path::new(&desk_result_path(&it3)), &json!({"state": "ran", "exit": 0, "output": []})).unwrap();
    let e4 = find4(&desk_entries("s9", &ws_s, &mut DeskCache::default()));
    assert!(e4.waiting && !e4.queued && plain(&e4.title).contains("WAITS FOR YOU"), "once the run ended it waits for the user: {}", e4.title);
    assert!(!e4.body.iter().any(|l| plain(l).contains("it will ask")), "then the bar names the keys, not a greyed line");

    // A swarm worker's window is the desk's screen over that worker's scripts: the same colours, scrolling and keys, and nothing to answer
    use crate::engine::r2::deskwatch::WatchTrack;
    let wgd = format!("{ws_s}/wgit");
    std::fs::create_dir_all(format!("{wgd}/terminal-only/runs")).unwrap();
    std::fs::write(format!("{wgd}/host.log"), "the worker's own words\n").unwrap();
    let edit = "@SESSION w1 | second\n@TEXT_REPLACE /a.py\n=== OLD ===\nx = 1\n=== NEW ===\nx = 2\n=== END ===";
    let ran = json!({"id": "S-5", "key": "k5", "payload": edit, "output": "  [OK] /a.py | Scope: TEXT"});
    save_json(Path::new(&format!("{wgd}/terminal-only/runs/S-5.json")), &ran).unwrap();
    save_json(Path::new(&format!("{wgd}/terminal-only/inflight.json")), &json!({"k6": {"pid": std::process::id(), "started": now(), "payload": "@SESSION w1 | third\n@RUN ls"}})).unwrap();
    let worker = json!({"state": "running", "host": "claude", "git_dir": wgd, "log": format!("{wgd}/host.log")});
    let (mut track, mut wcache) = (WatchTrack::new("w1"), DeskCache::default());
    let (_, infl) = track.look(&worker);
    let we = track.entries(&infl, "", &mut wcache);
    let of_key = |l: &[DeskEntry], k: &str| l.iter().filter(|e| e.key == format!("w:w1:{k}")).cloned().collect::<Vec<_>>();
    assert_eq!(of_key(&we, "k5")[0].body, desk_feed_rows(&json!({"script": edit, "output": ran["output"]})).0, "a worker's edit is coloured as the desk colours a chat's own");
    assert!(of_key(&we, "k5")[0].cat == "change" && of_key(&we, "k6")[0].running && we.iter().any(|e| e.body.iter().any(|l| l.contains("the worker's own words"))));
    save_json(Path::new(&format!("{wgd}/terminal-only/runs/S-6.json")), &json!({"id": "S-6", "key": "k6", "payload": "@RUN ls", "output": "DIR"})).unwrap();
    let (_, infl) = track.look(&worker);
    let we = track.entries(&infl, "", &mut wcache);
    assert!(of_key(&we, "k6").len() == 1 && !of_key(&we, "k6")[0].running, "a script that ended keeps its place, once");
    let mut keys = ["y", "home", "q"].iter().map(|k| k.to_string());
    let mut wrk = |_: f64| Some(keys.next().unwrap_or("q".into()));
    let mut wbuf: Vec<u8> = vec![];
    let mut wview = |c: &mut DeskCache| crate::engine::r2::desktui::WatchView { head: " SWARM WORKER w1 ".into(), aim: "aim: x".into(), status: "idle".into(), entries: track.entries(&infl, "", c) };
    assert_eq!(crate::engine::r2::desktui::watch_tui("swarm worker w1", &ws_s, &mut wview, Some(&mut wrk), Some(&mut wbuf)), "quit");
    let wseen = plain(&String::from_utf8_lossy(&wbuf));
    assert!(wseen.contains("SWARM WORKER w1") && wseen.contains("y does nothing here") && wseen.contains("[scrolled]") && wseen.contains("x = 2"), "{wseen}");
    assert!(!wseen.contains("waits for you") && !wseen.contains("tell the chat"), "a read-only window names no key it does not take");

    // A merge of a branch whose review waits is queued behind that review, in the tab and for the page's y; any other request is not
    use crate::engine::{norm_real_path, trust_path};
    let had = load_json(Path::new(&trust_path()), json!({}));
    let mut trust = had.clone();
    trust[norm_real_path(&ws_s)] = json!({"checkpoint": {"base_branch": "feat-x", "branch": "trust/feat-x-1"}});
    save_json(Path::new(&trust_path()), &trust).unwrap();
    let rev = json!({"id": "rev1", "session": "s11", "ws": ws_s, "argv": ["--trust", "review"]});
    let ask = |script: &str| json!({"id": "m1", "session": "s11", "ws": ws_s, "script": script});
    use crate::engine::r2::deskchannel::{desk_as_open, desk_blocker, desk_open_items};
    let behind = |script: &str, reviews: &[Value]| desk_blocker(&desk_as_open(&ask(script), false, &ws_s), &reviews.iter().map(|r| desk_as_open(r, false, &ws_s)).collect::<Vec<_>>()).is_some();
    assert!(behind("@SESSION s11 | x\n@GIT_MERGE origin/feat-x\n@GIT_PUSH", &[rev.clone()]) && behind("@GIT_MERGE feat-x", &[rev.clone()]));
    assert!(!behind("@GIT_MERGE origin/feat-xy", &[rev.clone()]) && !behind("@GIT_PUSH", &[rev.clone()]) && !behind("@GIT_MERGE feat-x", &[]));
    let mg = desk_queue("s11", "@SESSION s11 | land it\n@GIT_MERGE origin/feat-x\n@GIT_PUSH", &ws_s);
    let mut rv = desk_queue("s11", "@SESSION s11 | placeholder", &ws_s);
    rv["script"] = Value::Null;
    rv["argv"] = json!(["--trust", "review"]);
    save_json(Path::new(&desk_item_path(&rv)), &rv).unwrap();
    let of = |i: &Value| desk_entries("s11", &ws_s, &mut DeskCache::default()).into_iter().find(|e| e.key == format!("a:{}", i["id"].as_str().unwrap())).unwrap();
    let (m, r) = (of(&mg), of(&rv));
    assert!(m.queued && !m.waiting && plain(&m.title).contains("answer that one first"), "the merge waits for the review: {}", m.title);
    assert!(r.waiting && !r.queued, "the review itself still waits for the user: {}", r.title);
    let said = crate::engine::r2::deskweb::desk_web_answer("s11", mg["id"].as_str().unwrap(), "y");
    assert!(said.as_ref().is_err_and(|e| e.contains("answer that one first")), "the page's y is refused too: {said:?}");
    save_json(Path::new(&desk_result_path(&rv)), &json!({"state": "ran", "exit": 0, "output": []})).unwrap();
    assert!(of(&mg).waiting, "once the review is answered the merge waits for the user");

    // While a kept review runs, what needs its folder or branch is queued; once it only installs from its own copy, everything else can be answered beside it
    let mut kept = desk_queue("s11", "@SESSION s11 | placeholder", &ws_s);
    kept["script"] = Value::Null;
    kept["argv"] = json!(["--trust", "review"]);
    save_json(Path::new(&desk_item_path(&kept)), &kept).unwrap();
    std::fs::write(desk_live_path(&kept), "KEPT: trust/feat-x-1 merged into feat-x\n  installing the kept harness (this folder is where the installed harness comes from)...\n").unwrap();
    std::fs::write(format!("{}.claim", desk_result_path(&kept)), std::process::id().to_string()).unwrap();
    assert!(of(&mg).queued && of(&kept).running, "an install that reads this folder still holds it");
    std::fs::write(desk_live_path(&kept), "KEPT: trust/feat-x-1 merged into feat-x\n  installing the kept harness (abc1234) from a copy of its own; the chat need not wait for it\n").unwrap();
    assert!(of(&mg).waiting && of(&kept).running, "a reinstall from its own copy holds nothing back: {}", of(&mg).title);
    let mg_id = mg["id"].as_str().unwrap();
    assert!(!desk_open_items("s11", &ws_s).iter().any(|o| o.running == (o.item["id"].as_str() == Some(mg_id))), "the page sees the same two");
    let told = crate::engine::r2::deskchannel::desk_state_line("s11", &ws_s).unwrap();
    assert!(told.contains("RUNNING the harness command --trust review") && told.contains("WAITS FOR THE USER 'land it'") && !told.contains("QUEUED"), "{told}");
    assert!(crate::engine::r2::deskchannel::desk_state_line("nobody", &ws_s).is_none());
    let both = desk_entries("s11", &ws_s, &mut DeskCache::default());
    let bar = plain(&desk_frame(&json!({"view": "both", "outputs": true, "follow": true, "anchor": null}), &mut None, "s11", &both, Some(200), Some(40)).bar);
    assert!(bar.contains("waits for you") && bar.contains("1 running"), "the bar asks for the answer and counts the run: {bar}");
    std::fs::remove_file(format!("{}.claim", desk_result_path(&kept))).unwrap();
    std::fs::remove_file(desk_live_path(&kept)).unwrap();
    save_json(Path::new(&desk_result_path(&kept)), &json!({"state": "ran", "exit": 0, "output": []})).unwrap();

    // Comment: owner 2026-12-29 "Press s to switch to another channel prompt. Is it working yet or not?": a message and a team approval touch no folder, so both wait for the user beside the merge and s goes from one to the other and back; two commits of one folder still queue
    let tell = desk_queue("s11", "@SESSION s11 | tell\n@MESSAGE other:z | hello | wait none", &ws_s);
    let team = desk_queue("s11", "@SESSION s11 | approve\n@TEAM approve", &ws_s);
    let (t, a) = (of(&tell), of(&team));
    assert!(t.waiting && !t.queued && a.waiting && !a.queued, "both can be answered: {} / {}", t.title, a.title);
    let pair = vec![t.clone(), a.clone()];
    let next = |pin: &str| crate::engine::r2::deskscreen::desk_next_prompt(&json!({"pin": pin}), &pair).unwrap().key.clone();
    assert_eq!((next(&t.key), next(&a.key)), (a.key.clone(), t.key.clone()), "s goes to the other and back");
    let c1 = desk_queue("s11", "@SESSION s11 | one\n@GIT_COMMIT fix: a\n/a.py\n@END_GIT_COMMIT", &ws_s);
    let c2 = desk_queue("s11", "@SESSION s11 | two\n@GIT_COMMIT fix: b\n/b.py\n@END_GIT_COMMIT", &ws_s);
    assert!(of(&c2).queued, "a second commit of the folder queues: {}", of(&c2).title);
    for i in [&tell, &team, &c1, &c2] {
        save_json(Path::new(&desk_result_path(i)), &json!({"state": "ran", "exit": 0, "output": []})).unwrap();
    }

    // A review whose files the chat is editing again is queued until they are committed; other files, and edits left behind long ago, do not hold it
    use crate::engine::r2::deskreview::review_held;
    let repo = format!("{ws_s}/held_repo");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| assert!(std::process::Command::new("git").args(["-C", &repo, "-c", "user.name=t", "-c", "user.email=t@example.invalid"]).args(args).output().unwrap().status.success(), "git {args:?}");
    let put = |f: &str, t: &str| std::fs::write(format!("{repo}/{f}"), t).unwrap();
    git(&["init", "-q", "-b", "feat-y"]);
    put("a.txt", "1\n");
    put("b.txt", "1\n");
    git(&["add", "-A"]);
    git(&["commit", "-qm", "one"]);
    git(&["switch", "-qc", "trust/feat-y-1"]);
    put("a.txt", "2\n");
    git(&["commit", "-qam", "two"]);
    trust[norm_real_path(&repo)] = json!({"checkpoint": {"base_branch": "feat-y", "branch": "trust/feat-y-1"}});
    save_json(Path::new(&trust_path()), &trust).unwrap();
    assert_eq!(review_held(&repo, now()), None);
    put("b.txt", "2\n");
    assert_eq!(review_held(&repo, now()), None, "a file the reviewed commits do not touch is left as it is by a keep");
    put("a.txt", "3\n");
    assert!(review_held(&repo, now()).is_some_and(|h| h.contains("a.txt")) && review_held(&repo, now() + 3600.0).is_none());
    let mut hv = desk_queue("s12", "@SESSION s12 | placeholder", &repo);
    hv["script"] = Value::Null;
    hv["argv"] = json!(["--trust", "review"]);
    save_json(Path::new(&desk_item_path(&hv)), &hv).unwrap();
    let hof = || desk_entries("s12", &repo, &mut DeskCache::default()).into_iter().next().unwrap();
    assert!(hof().queued && plain(&hof().title).contains("unfinished edits to a.txt"), "{}", hof().title);
    let said = crate::engine::r2::deskweb::desk_web_answer("s12", hv["id"].as_str().unwrap(), "p");
    assert!(said.as_ref().is_err_and(|e| e.contains("a.txt")), "the page's p is refused with the reason: {said:?}");
    git(&["commit", "-qam", "three"]);
    assert!(hof().waiting, "once the chat committed, the review waits for the user");
    save_json(Path::new(&trust_path()), &had).unwrap();

    let prev_sig = lay9.as_ref().unwrap().0;
    let _ = desk_frame(&json!({"view": "both", "outputs": true, "follow": true, "anchor": null}), &mut lay9, "s9", &ents9, Some(100), Some(30));
    assert_eq!(lay9.as_ref().unwrap().0, prev_sig, "layout cache signature stays identical when nothing changes");

    let _ = std::env::set_current_dir(&prev_cwd);
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn antigravity_desk_and_review_fresh_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_home("ag-desk");
    let ws = fresh_dir("ag-desk-ws");
    let prev_cwd = std::env::current_dir().unwrap();
    crate::engine::r4::workspace::enter_workspace(Some(&ws.to_string_lossy()));
    let ws_s = ws.to_string_lossy().into_owned();
    let _ag = EnvGuard::set("LLM_HARNESS_AGENT", "antigravity");
    let _hs = EnvGuard::set("LLM_HARNESS_HOST_SESSION", "ag-test-rs");
    let _nr = EnvGuard::set("LLM_HARNESS_NO_REAL_TABS", "1");

    // 1. desk_tab_alive trusts a fresh heartbeat in Antigravity even when pid is not visible in sandbox
    let alive_rec = json!({"pid": 999_999_999, "beat": now() - 2.0});
    assert!(desk_tab_alive(&alive_rec), "fresh heartbeat in Antigravity should be alive");
    let stale_rec = json!({"pid": 999_999_999, "beat": now() - 600.0});
    assert!(!desk_tab_alive(&stale_rec), "stale heartbeat with dead pid should not be alive");

    // 2. git_head_stamp advances when a new commit lands so waiting --trust review refreshes
    let git = |args: &[&str]| assert!(std::process::Command::new("git").args(["-C", &ws_s, "-c", "user.name=t", "-c", "user.email=t@example.invalid"]).args(args).output().unwrap().status.success(), "git {args:?}");
    git(&["init", "-q", "-b", "main"]);
    std::fs::write(ws.join("a.txt"), "1\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "c1"]);
    let s1 = crate::engine::r2::deskreview::git_head_stamp(&ws_s);
    assert!(!s1.is_empty() && s1.contains(':'), "expected valid git_head_stamp: {s1}");
    std::fs::write(ws.join("a.txt"), "2\n").unwrap();
    git(&["commit", "-qam", "c2"]);
    let s2 = crate::engine::r2::deskreview::git_head_stamp(&ws_s);
    assert_ne!(s1, s2, "git_head_stamp must advance on new commit");

    let _ = std::env::set_current_dir(&prev_cwd);
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}
