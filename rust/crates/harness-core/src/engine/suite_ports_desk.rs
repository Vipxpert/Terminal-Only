// /llm_harness.swarm-readme-intro-desk-suites/rust/crates/harness-core/src/engine/suite_ports_desk.rs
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
    desk_act, desk_ensure_user_run, desk_exit_log, desk_flush_keys, desk_run_output, desk_run_recorded,
    run_console_input, DESK_RUN_FAILED_RE,
};
use crate::engine::r2::deskalert::{desk_chat_state, desk_notify, desk_notify_cmd, desk_notify_on, desk_settled_row};
use crate::engine::r2::deskfeed::{desk_entries, DeskCache, DESK_WAIT_CODE};
use crate::engine::r2::deskguard::{
    desk_answer_label, desk_key_too_soon, desk_mark_answer, desk_needs_console, desk_retry_fits, desk_run_cmd,
    desk_send_run, desk_take_back, desk_too_soon_reason, ps_quote_problem, DESK_ARM_S, DESK_RAW,
};
use crate::engine::r2::deskopen::{
    desk_cmd_rows, desk_crash_note, desk_crash_show, desk_crash_since, desk_live_path, desk_queue_review,
    desk_runs_in_view, desk_send, desk_widens, TEST_DESK_OPEN,
};
use crate::engine::r2::deskproxy::{desk_beat_once, desk_cmd_item, desk_wait};
use crate::engine::r2::deskreview::{desk_script_console, desk_send_cmd};
use crate::engine::r2::deskscreen::{desk_chat_chip, desk_header, desk_key_assemble, desk_key_decode, desk_note_raw};
use crate::engine::r2::deskview::{code_lang, code_paint, desk_hunk_view, desk_preview, CODE_COLORS};
use crate::engine::r2::deskwin::{
    desk_guide_toggle, desk_join_mode, desk_other_tab_alive, desk_pref_set, desk_prefs_path, desk_tab_zoom, desk_title_names,
    desk_window_prefs, desk_window_remember, desk_zoom_note, TEST_FIND_WIN, TEST_WIN_RECT,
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

static SERIAL: Mutex<()> = Mutex::new(());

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
    let a_shared = a.join(".git").join("llm_harness");
    let b_shared = b.join(".git").join("llm_harness");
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
    let shared = ws.join(".git").join("llm_harness");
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
    let _sd = SharedDirGuard::set(&ws.join(".git").join("llm_harness"));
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
    let _sd = SharedDirGuard::set(&ws.join(".git").join("llm_harness"));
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
    let _sd = SharedDirGuard::set(&ws.join(".git").join("llm_harness"));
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
        let mut p = Value::Object(parse_payload("@SESSION dd | dedupe\n@DESK --rules\n"));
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
    let _sd = SharedDirGuard::set(&ws.join(".git").join("llm_harness"));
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
    let _sd = SharedDirGuard::set(&ws.join(".git").join("llm_harness"));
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
    let sent = desk_run_cmd(&mut p, "ssh pi@10.0.0.5 sudo systemctl restart app");
    let _ = desk_run_cmd(&mut p, "ssh pi@10.0.0.5 sudo systemctl restart app");
    let out = pop_capture();
    let items = desk_pending("dr");
    assert!(sent && items.len() == 1 && items[0]["script"].as_str().unwrap_or("").contains("ssh pi@10.0.0.5 sudo systemctl restart app"), "it waits once in the desk tab: {items:?}");
    assert!(items[0]["console"] == json!(true) && !desk_runs_in_view(&items[0]), "on y it takes the tab's console");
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
