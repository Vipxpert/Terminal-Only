// /llm_harness/rust/crates/harness-core/src/engine/suite_ports_sessions.rs
//! Rust unit-test ports of the M-012 session, solo, review-wait, wait-banner, git, footer, CLI and copy/setup suites.
//! Uses the shared `super::suite_ports::SERIAL` lock so env-changing tests never race other suite port modules.

use super::suite_ports::SERIAL;
use crate::engine::common::{load_json, now, pop_capture, push_capture, save_json};
use crate::engine::r1::footer_more::{_foot_solo_others, _foot_work_mode_unset};
use crate::engine::r1::journal::TEST_ASK_CONSOLE;
use crate::engine::r2::delegate::machine_shell;
use crate::engine::r2::sessions::sessions_path;
use crate::engine::r2::CURRENT_SESSION;
use crate::engine::r3::glossary::milestone_directive;
use crate::engine::r3::loans::{borrow_directive, loan_scripts};
use crate::engine::r3::mergeclip::merge_sessions;
use crate::engine::r3::opsexpand::{read_only, side_allowed};
use crate::engine::r3::review::{keep_and_trust, review_busy_path, review_wait, TEST_KEEP_AND_TRUST_NOW};
use crate::engine::r3::roledirs::takeover_directive;
use crate::engine::r3::switches::{solo_foreign_commits, solo_on};
use crate::engine::r3::waits::{print_wait_tail, wait_banner, wait_done, wait_plain, WAIT_LOG};
use crate::engine::r4::signals::_sig_work_mode_unset;
use crate::engine::r4::workspace::enter_workspace;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

fn fresh_dir(prefix: &str) -> PathBuf {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("lh-sess-{prefix}-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let canon = std::fs::canonicalize(&d).unwrap_or(d);
    let s = canon.to_string_lossy().into_owned();
    PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s))
}

struct EnvGuard {
    key: &'static str,
    prev: Option<String>,
}

impl EnvGuard {
    fn set(key: &'static str, val: &str) -> Self {
        let prev = std::env::var(key).ok();
        std::env::set_var(key, val);
        Self { key, prev }
    }
    fn remove(key: &'static str) -> Self {
        let prev = std::env::var(key).ok();
        std::env::remove_var(key);
        Self { key, prev }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        match &self.prev {
            Some(v) => std::env::set_var(self.key, v),
            None => std::env::remove_var(self.key),
        }
    }
}

struct HooksGuard;

impl Drop for HooksGuard {
    fn drop(&mut self) {
        *TEST_ASK_CONSOLE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *TEST_KEEP_AND_TRUST_NOW.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

fn git_run(cwd: &Path, args: &[&str], when: Option<i64>) -> (i32, String) {
    let mut c = Command::new("git");
    c.args(args).current_dir(cwd);
    if let Some(ts) = when {
        let s = format!("{ts} +0000");
        c.env("GIT_AUTHOR_DATE", &s).env("GIT_COMMITTER_DATE", &s);
    }
    let out = c.output().expect("git failed");
    (out.status.code().unwrap_or(1), String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn foot_one(ft: crate::engine::r1::FootText) -> String {
    match ft {
        crate::engine::r1::FootText::One(s) => s,
        crate::engine::r1::FootText::Many(v) => v.join("\n"),
    }
}

/// tests/borrow_test.py
#[test]
fn borrow_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _hg = HooksGuard;
    let home = fresh_dir("borrow-home");
    let ws = fresh_dir("borrow-ws");
    let prev_cwd = std::env::current_dir().unwrap();
    let _hg_env = EnvGuard::set("LLM_HARNESS_HOME", &home.to_string_lossy());
    for (n, t) in [("a.txt", "line one of alpha\n"), ("b.txt", "line one of bravo\n"), ("c.txt", "line one of charlie\n")] {
        std::fs::write(ws.join(n), t).unwrap();
    }
    enter_workspace(Some(&ws.to_string_lossy()));
    let sp = sessions_path();
    std::fs::create_dir_all(Path::new(&sp).parent().unwrap()).unwrap();
    save_json(
        Path::new(&sp),
        &json!({
            "owner": {"aim": "owner work", "last_active": now(), "scope": {"aim": "owner aim", "paths": ["a.txt", "b.txt"]}},
            "relief": {"aim": "relief work", "last_active": now(), "scope": {"aim": "relief aim", "paths": ["c.txt"]}},
            "third": {"aim": "third work", "last_active": now()}
        }),
    )
    .unwrap();

    let asked = Arc::new(Mutex::new(Vec::<String>::new()));
    let act = |p: Value, ans: Option<&str>| -> String {
        asked.lock().unwrap().clear();
        let a_clone = asked.clone();
        let v = ans.map(String::from);
        *TEST_ASK_CONSOLE.lock().unwrap() = Some(Box::new(move |prompt| {
            a_clone.lock().unwrap().push(prompt.to_string());
            v.clone()
        }));
        push_capture();
        borrow_directive(&p).unwrap();
        pop_capture()
    };
    let reg = || load_json(Path::new(&sessions_path()), json!({}));
    let paths = |n: &str| -> Vec<String> {
        reg().get(n).and_then(|s| s.get("scope")).and_then(|s| s.get("paths")).and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
            .unwrap_or_default()
    };

    let out = act(json!({"borrow": "owner", "session": "relief"}), None);
    assert!(out.contains("NOT DONE") && paths("owner").contains(&"a.txt".into()), "with no terminal nothing is lent: {out}");

    let out = act(json!({"borrow": "owner", "session": "relief"}), Some(""));
    let r = reg();
    let rp = paths("relief");
    assert!(
        rp.contains(&"a.txt".into()) && rp.contains(&"b.txt".into()) && rp.contains(&"c.txt".into())
            && paths("owner").is_empty()
            && r["owner"]["lent"]["to"] == "relief"
            && asked.lock().unwrap().len() == 1,
        "Enter lends owner's work to relief: {out} {r}"
    );

    let out = act(json!({"borrow": "owner", "session": "third"}), Some(""));
    let r = reg();
    assert!(
        paths("third").contains(&"a.txt".into())
            && paths("relief") == vec!["c.txt".to_string()]
            && r["owner"]["lent"]["to"] == "third"
            && r["owner"]["lent"]["holders"].as_array().map(|a| a.iter().any(|x| x == "relief")).unwrap_or(false),
        "second borrower takes over loan cleanly: {out} {r}"
    );

    let _ = act(json!({"reclaim": true, "session": "owner"}), Some("n"));
    let still = reg()["owner"]["lent"]["to"].as_str().unwrap_or("").to_string();
    let _ = act(json!({"reclaim": true, "session": "owner"}), Some(""));
    let r = reg();
    assert!(
        still == "third" && paths("owner").contains(&"a.txt".into()) && paths("owner").contains(&"b.txt".into()) && r["owner"].get("lent").is_none(),
        "@RECLAIM n asks, Enter takes work back: still={still} {r}"
    );

    let base = json!({"ops": [], "notes": [], "goal": null, "git": [], "undo": null, "runs": [], "git_init": null, "scope": null, "scope_end": null, "session_end": null, "msgs": [], "brake_ack": null, "verdicts": [], "campaigns": []});
    let mut b_borrow = base.clone();
    b_borrow["borrow"] = json!("owner");
    let mut b_reclaim = base.clone();
    b_reclaim["reclaim"] = json!(true);
    assert!(read_only(&base) && !read_only(&b_borrow) && !read_only(&b_reclaim) && !side_allowed(&b_borrow) && !side_allowed(&b_reclaim));
    assert!(loan_scripts("relief", &["a.txt".into()]).is_empty());

    // Merging lender into taker ends loan; merging borrower into new holder moves loan
    let mut r_cur = reg();
    r_cur["lender"] = json!({"aim": "lender", "last_active": now(), "scope": {"aim": "lender", "paths": ["x.txt"]}});
    r_cur["taker"] = json!({"aim": "taker", "last_active": now()});
    r_cur["pown"] = json!({"aim": "pown", "last_active": now(), "scope": {"aim": "pown", "paths": ["y.txt"]}});
    r_cur["qhold"] = json!({"aim": "qhold", "last_active": now()});
    r_cur["rnew"] = json!({"aim": "rnew", "last_active": now()});
    save_json(Path::new(&sessions_path()), &r_cur).unwrap();

    let _ = act(json!({"borrow": "lender", "session": "taker"}), Some(""));
    merge_sessions("lender", "taker").unwrap();
    let r = reg();
    assert!(r.get("lender").is_none() && paths("taker").contains(&"x.txt".into()) && r["taker"].get("borrowed").and_then(Value::as_array).map(|a| a.is_empty()).unwrap_or(true));

    let _ = act(json!({"borrow": "pown", "session": "qhold"}), Some(""));
    merge_sessions("qhold", "rnew").unwrap();
    let r = reg();
    assert!(
        r["pown"]["lent"]["to"] == "rnew"
            && r["rnew"]["borrowed"].as_array().map(|a| a.iter().any(|b| b["from"] == "pown")).unwrap_or(false)
            && paths("rnew").contains(&"y.txt".into())
    );

    let _ = std::env::set_current_dir(&prev_cwd);
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/takeover_test.py
#[test]
fn takeover_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _hg = HooksGuard;
    let home = fresh_dir("takeover-home");
    let ws = fresh_dir("takeover-ws");
    let prev_cwd = std::env::current_dir().unwrap();
    let _hg_env = EnvGuard::set("LLM_HARNESS_HOME", &home.to_string_lossy());
    std::fs::write(ws.join("a.txt"), "x\n").unwrap();
    enter_workspace(Some(&ws.to_string_lossy()));
    let sp = sessions_path();
    std::fs::create_dir_all(Path::new(&sp).parent().unwrap()).unwrap();
    save_json(
        Path::new(&sp),
        &json!({
            "alpha": {"aim": "alpha work", "last_active": now(), "scope": {"aim": "alpha aim", "paths": ["a.txt"]}},
            "beta": {"aim": "beta work", "last_active": now()}
        }),
    )
    .unwrap();

    let asked = Arc::new(Mutex::new(Vec::<String>::new()));
    let ask = |p: Value, ans: Option<&str>| -> String {
        asked.lock().unwrap().clear();
        let a_clone = asked.clone();
        let v = ans.map(String::from);
        *TEST_ASK_CONSOLE.lock().unwrap() = Some(Box::new(move |prompt| {
            a_clone.lock().unwrap().push(prompt.to_string());
            v.clone()
        }));
        push_capture();
        takeover_directive(&p).unwrap();
        pop_capture()
    };
    let reg = || load_json(Path::new(&sessions_path()), json!({}));

    let beta = json!({"takeover": "alpha", "session": "beta"});
    let out = ask(beta.clone(), None);
    assert!(reg().get("alpha").is_some() && out.contains("NOT DONE"), "no terminal changes nothing: {out}");

    let out = ask(beta.clone(), Some("n"));
    assert!(reg().get("alpha").is_some() && asked.lock().unwrap().len() == 1, "n leaves alpha: {out}");

    for bad in [
        json!({"takeover": "nobody", "session": "beta"}),
        json!({"takeover": "beta", "session": "beta"}),
        json!({"takeover": "alpha", "session": "beta", "side": true}),
        json!({"takeover": "alpha"}),
    ] {
        let out = ask(bad.clone(), Some(""));
        assert!(out.contains("REFUSED") && asked.lock().unwrap().is_empty(), "invalid takeover refused before asking: {bad} -> {out}");
    }

    let out = ask(beta, Some(""));
    let r = reg();
    let paths: Vec<String> = r["beta"]["scope"]["paths"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    assert!(r.get("alpha").is_none() && paths.iter().any(|p| p.contains("a.txt")), "Enter moves scope to beta: {out} {r}");

    let _ = std::env::set_current_dir(&prev_cwd);
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/solo_mode_test.py (in-process checks; subprocess CLI/@WORK_MODE checks stay active in solo_mode_test.py)
#[test]
fn solo_mode_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_dir("solo-home");
    let base = fresh_dir("solo-base");
    let prev_cwd = std::env::current_dir().unwrap();
    let _hg_env = EnvGuard::set("LLM_HARNESS_HOME", &home.to_string_lossy());
    let _wm_env = EnvGuard::remove("LLM_HARNESS_WORK_MODE");
    let bare = base.join("bare.git");
    let ws = base.join("ws");
    let other = base.join("other");

    assert_eq!(git_run(&base, &["init", "-q", "--bare", &bare.to_string_lossy()], None).0, 0);
    for d in [&ws, &other] {
        assert_eq!(git_run(&base, &["clone", "-q", &bare.to_string_lossy(), &d.to_string_lossy()], None).0, 0);
        assert_eq!(git_run(d, &["config", "user.name", "Owner"], None).0, 0);
        assert_eq!(git_run(d, &["config", "user.email", "owner@example.com"], None).0, 0);
    }
    let t = now() as i64;
    let commit = |d: &Path, name: &str, when: i64| {
        std::fs::write(d.join(name), format!("{name}\n")).unwrap();
        assert_eq!(git_run(d, &["add", name], None).0, 0);
        assert_eq!(git_run(d, &["commit", "-qm", name], Some(when)).0, 0);
    };
    commit(&ws, "a.txt", t - 5000);
    assert_eq!(git_run(&ws, &["push", "-q", "origin", "HEAD"], None).0, 0);
    let br = git_run(&ws, &["rev-parse", "--abbrev-ref", "HEAD"], None).1;
    assert_eq!(git_run(&ws, &["branch", "-q", "--set-upstream-to", &format!("origin/{br}")], None).0, 0);
    assert_eq!(git_run(&other, &["pull", "-q", "origin", &br], None).0, 0);
    commit(&other, "early.txt", t - 4000);
    assert_eq!(git_run(&other, &["push", "-q", "origin", "HEAD"], None).0, 0);
    assert_eq!(git_run(&ws, &["fetch", "-q"], None).0, 0);

    enter_workspace(Some(&ws.to_string_lossy()));
    // Switch solo on directly via solo_path()
    let sp = crate::engine::r3::switches::solo_path();
    std::fs::create_dir_all(Path::new(&sp).parent().unwrap()).unwrap();
    save_json(Path::new(&sp), &json!({"on": true, "at": now()})).unwrap();
    assert!(solo_on());
    assert!(solo_foreign_commits().is_empty(), "upstream commits with nothing unpushed never count");

    commit(&ws, "local.txt", t - 3000);
    commit(&other, "same-time.txt", t - 2000);
    assert_eq!(git_run(&other, &["push", "-q", "origin", "HEAD"], None).0, 0);
    assert_eq!(git_run(&ws, &["fetch", "-q"], None).0, 0);

    let new = solo_foreign_commits();
    assert!(new.len() == 1 && new[0]["who"] == "Owner", "foreign commit while unpushed counts: {new:?}");
    let line = foot_one(_foot_solo_others("why"));
    assert!(line.contains("two places") && line.contains("@WORK_MODE collab"), "solo footer line: {line}");
    assert!(solo_foreign_commits().is_empty(), "seen commit hides until next one");

    commit(&other, "again.txt", t - 1000);
    assert_eq!(git_run(&other, &["push", "-q", "origin", "HEAD"], None).0, 0);
    assert_eq!(git_run(&ws, &["fetch", "-q"], None).0, 0);
    assert_eq!(solo_foreign_commits().len(), 1, "next foreign commit shows again");

    let fresh = base.join("fresh");
    assert_eq!(git_run(&base, &["init", "-q", &fresh.to_string_lossy()], None).0, 0);
    enter_workspace(Some(&fresh.to_string_lossy()));
    assert!(!_sig_work_mode_unset().is_empty() && foot_one(_foot_work_mode_unset("why")).contains("@WORK_MODE solo"));

    let _ = std::env::set_current_dir(&prev_cwd);
    let _ = std::fs::remove_dir_all(&base);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/session_split_test.py (in-process checks; all 10 subprocess @SPLIT/@HANDSHAKE checks stay active in session_split_test.py)
#[test]
fn session_split_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_dir("split-home");
    let ws = fresh_dir("split-ws");
    let prev_cwd = std::env::current_dir().unwrap();
    let _hg_env = EnvGuard::set("LLM_HARNESS_HOME", &home.to_string_lossy());
    enter_workspace(Some(&ws.to_string_lossy()));
    let sp = sessions_path();
    std::fs::create_dir_all(Path::new(&sp).parent().unwrap()).unwrap();
    save_json(Path::new(&sp), &json!({"alpha": {"aim": "a", "last_active": now()}, "beta": {"aim": "b", "last_active": now()}})).unwrap();
    merge_sessions("alpha", "beta").unwrap();
    let reg = load_json(Path::new(&sp), json!({}));
    assert!(reg.get("alpha").is_none() && reg.get("beta").is_some(), "merge_sessions folds alpha into beta");

    if cfg!(windows) {
        assert_eq!(machine_shell(Some("bash")), "powershell");
        assert_eq!(machine_shell(Some("cmd")), "cmd");
        assert_eq!(machine_shell(Some("")), "powershell");
    } else {
        assert_eq!(machine_shell(Some("powershell")), "bash");
        assert_eq!(machine_shell(Some("zsh")), "zsh");
        assert_eq!(machine_shell(Some("")), "bash");
    }

    let _ = std::env::set_current_dir(&prev_cwd);
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/milestone_test.py
#[test]
fn milestone_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _hg = HooksGuard;
    let home = fresh_dir("mile-home");
    let ws = fresh_dir("mile-ws");
    let prev_cwd = std::env::current_dir().unwrap();
    let _hg_env = EnvGuard::set("LLM_HARNESS_HOME", &home.to_string_lossy());
    std::fs::write(ws.join("a.txt"), "x\n").unwrap();
    enter_workspace(Some(&ws.to_string_lossy()));
    let sp = sessions_path();
    std::fs::create_dir_all(Path::new(&sp).parent().unwrap()).unwrap();
    save_json(
        Path::new(&sp),
        &json!({
            "owner": {"aim": "owner work", "last_active": now(), "scope": {"aim": "owner aim", "paths": ["a.txt"]}},
            "relief": {"aim": "relief work", "last_active": now()}
        }),
    )
    .unwrap();
    *TEST_ASK_CONSOLE.lock().unwrap() = Some(Box::new(|_| Some(String::new())));
    push_capture();
    borrow_directive(&json!({"borrow": "owner", "session": "relief"})).unwrap();
    for i in 0..25 {
        milestone_directive(&json!({"session": "relief", "milestone": format!("step {i}")})).unwrap();
    }
    let _ = pop_capture();
    let reg = load_json(Path::new(&sessions_path()), json!({}));
    let log = reg["owner"]["milestones"].as_array().unwrap();
    assert!(log.len() == 20 && log.last().unwrap()["text"] == "step 24", "milestone log keeps last 20");

    let _ = std::env::set_current_dir(&prev_cwd);
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/review_wait_test.py
#[test]
fn review_wait_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _hg = HooksGuard;
    let home = fresh_dir("rw-home");
    let ws = fresh_dir("rw-ws");
    let prev_cwd = std::env::current_dir().unwrap();
    let _hg_env = EnvGuard::set("LLM_HARNESS_HOME", &home.to_string_lossy());
    let _ag_env = EnvGuard::set("LLM_HARNESS_AGENT", "claude-code");
    std::env::set_current_dir(&ws).unwrap();
    let key = crate::engine::norm_real_path(".");

    let wait_once = || -> (String, f64) {
        let t0 = now();
        push_capture();
        review_wait();
        (pop_capture(), now() - t0)
    };

    let (out, took) = wait_once();
    assert!(took < 0.5 && out.is_empty(), "no keep running does not wait: took={took} out={out}");

    let busy_p = review_busy_path();
    save_json(Path::new(&busy_p), &json!({&key: {"since": now(), "pid": std::process::id()}})).unwrap();
    let busy_p2 = busy_p.clone();
    let th = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1200));
        let _ = save_json(Path::new(&busy_p2), &json!({}));
    });
    let (out, took) = wait_once();
    th.join().unwrap();
    assert!((1.0..5.0).contains(&took) && out.contains("[WAITED"), "waits while keep runs: took={took} out={out}");

    save_json(Path::new(&busy_p), &json!({&key: {"since": now(), "pid": 99999999}})).unwrap();
    let (out, took) = wait_once();
    assert!(took < 0.5 && out.is_empty(), "dead pid mark makes no wait: took={took} out={out}");

    *TEST_KEEP_AND_TRUST_NOW.lock().unwrap() = Some(Box::new(|_, _, _, _| panic!("keep failed")));
    let _ = std::panic::catch_unwind(|| keep_and_trust(&json!({}), &key, false, false));
    assert!(load_json(Path::new(&busy_p), json!({})).get(&key).is_none(), "failing keep still clears its mark");

    let main_src = include_str!("r4b/mainrun.rs");
    assert!(
        main_src.matches("review_wait()").count() == 1
            && main_src.find("review_wait()").unwrap() < main_src.find("let trusted = trust_for(").unwrap(),
        "mainrun waits for keep once before reading trust"
    );

    let _ = std::env::set_current_dir(&prev_cwd);
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/wait_banner_test.py (in-process checks; harness_source text checks stay active in wait_banner_test.py)
#[test]
fn wait_banner_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_dir("waitb-home");
    let ws = fresh_dir("waitb-ws");
    let prev_cwd = std::env::current_dir().unwrap();
    let _hg_env = EnvGuard::set("LLM_HARNESS_HOME", &home.to_string_lossy());
    let prev_sess = CURRENT_SESSION.lock().unwrap().clone();
    WAIT_LOG.lock().unwrap().clear();

    let w = json!({"mids": ["M-014"], "targets": ["sidebar-tooltips"], "rules": {"M-014": "reply"}, "peer": true});
    assert_eq!(wait_plain(&w), "for sidebar-tooltips to reply to M-014");

    push_capture();
    wait_banner("ui-advisor", &w);
    let out = pop_capture();
    assert!(out.contains("WAITING NOW: session ui-advisor waits for sidebar-tooltips to reply to M-014") && out.contains("type BREAK M-014"), "wait_banner: {out}");

    enter_workspace(Some(&ws.to_string_lossy()));
    let sp = sessions_path();
    std::fs::create_dir_all(Path::new(&sp).parent().unwrap()).unwrap();
    save_json(Path::new(&sp), &json!({"ui-advisor": {"link": "https://claude.ai/chat/ui-adv-1"}})).unwrap();
    let w2 = json!({"mids": ["M-031"], "targets": ["ui-advisor"], "rules": {"M-031": "reply"}});
    push_capture();
    wait_banner("sidebar-tooltips", &w2);
    let out2 = pop_capture();
    assert!(
        out2.contains("WAITING NOW: session sidebar-tooltips waits for ui-advisor (https://claude.ai/chat/ui-adv-1) to reply to M-031"),
        "wait_banner includes chat URL: {out2}"
    );

    crate::engine::r3::waits::register_footer_rules_r3a();
    *CURRENT_SESSION.lock().unwrap() = None;
    wait_done(&w, "answered by M-015");
    push_capture();
    print_wait_tail();
    let tail = pop_capture();
    assert!(tail.contains("WAITS THIS RUN: M-014 answered by M-015"), "wait tail: {tail}");

    WAIT_LOG.lock().unwrap().clear();
    *CURRENT_SESSION.lock().unwrap() = prev_sess;
    let _ = std::env::set_current_dir(&prev_cwd);
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}
