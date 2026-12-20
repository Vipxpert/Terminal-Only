// /llm_harness.swarm-readme-intro-desk-suites/rust/crates/harness-core/src/engine/suite_ports_desk.rs
//! In-process checks of the desk Python suites (`tests/desk_*_test.py`) ported to Rust unit tests so they continue
//! guarding the engine once `harness.py` is absent (`sh tools/rust_suite.sh --strict desk_`).

use crate::engine::common::{load_json, now, pop_capture, push_capture, save_json, TEST_RENAME_FAIL, TEST_SAVE_FAIL};
use crate::engine::r1::consts::{gset, gv, SHARED_DIR};
use crate::engine::r1::payload::parse_payload;
use crate::engine::r2::desk::{desk_dir, desk_item_path, desk_pending, desk_result_path, desk_tab_path, paint, path_on_network};
use crate::engine::r2::deskact::desk_act;
use crate::engine::r2::deskalert::{desk_notify, desk_notify_cmd, desk_notify_on, desk_settled_row};
use crate::engine::r2::deskfeed::{desk_entries, DeskCache, DESK_WAIT_CODE};
use crate::engine::r2::deskguard::{desk_needs_console, desk_retry_fits, desk_take_back, ps_quote_problem};
use crate::engine::r2::deskopen::{desk_crash_note, desk_crash_show, desk_crash_since, desk_live_path, desk_queue_review, desk_send};
use crate::engine::r2::deskproxy::{desk_beat_once, desk_cmd_item};
use crate::engine::r2::deskreview::{desk_script_console, desk_send_cmd};
use crate::engine::r2::deskwin::{
    desk_guide_toggle, desk_join_mode, desk_other_tab_alive, desk_pref_set, desk_prefs_path, desk_tab_zoom, desk_title_names,
    desk_window_prefs, desk_window_remember, desk_zoom_note, TEST_FIND_WIN, TEST_WIN_RECT,
};
use crate::engine::r2::swarm::{win_launch_tab, TEST_WT_LAUNCH};
use crate::engine::r2::CURRENT_SESSION;
use serde_json::{json, Value};
use std::collections::HashMap;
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
