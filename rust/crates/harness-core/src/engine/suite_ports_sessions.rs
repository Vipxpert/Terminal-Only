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
        *crate::engine::r1::pick::TEST_DESK_SEND_CMD.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *crate::engine::r1::pick::TEST_PICK_ONTO.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *crate::engine::r3::sandbox::TEST_SETUP_INTERACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *crate::engine::r3::sandbox::TEST_SETUP_ASK.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *crate::engine::r3::hostsetup::TEST_RUN_HERE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *crate::engine::r3::extras::TEST_SETUP_PROFILE_INPUT.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *crate::engine::r3::extras::TEST_ENSURE_DOCKER.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *crate::engine::r3::extras::TEST_OFFER_CLAUDE_CLI.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *crate::engine::r3::extras::TEST_OFFER_SWARM_HOSTS.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *crate::engine::r3::extras::TEST_PYGMENTS_READY.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *crate::engine::r3::extras::TEST_PYGMENTS_INSTALL.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *crate::engine::r4b::home::TEST_ASK_LINE_INPUT.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *crate::engine::r4b::mainrun::COMMIT_RECOMMEND.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *crate::engine::r4b::mainrun::TRUSTED.lock().unwrap_or_else(|e| e.into_inner()) = json!({});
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
    // Comment (constraint): the sandbox (and some other tests) set GIT_AUTHOR_NAME and friends, which beat each clone's user.name, so both clones would commit as one person and the foreign commit's author would not be "Owner"
    let _id_env: Vec<EnvGuard> = ["GIT_AUTHOR_NAME", "GIT_AUTHOR_EMAIL", "GIT_COMMITTER_NAME", "GIT_COMMITTER_EMAIL"].iter().map(|k| EnvGuard::remove(k)).collect();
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
    let sp = crate::engine::r3::switches::solo_path();
    crate::session::write_work_mode(&ws, crate::session::WorkMode::Solo).unwrap();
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
    let sp_txt = std::fs::read_to_string(&sp).unwrap_or_default();
    assert!(!sp_txt.contains("\"on\""), "solo.json must not duplicate work_mode: {sp_txt}");

    commit(&other, "again.txt", t - 1000);
    assert_eq!(git_run(&other, &["push", "-q", "origin", "HEAD"], None).0, 0);
    assert_eq!(git_run(&ws, &["fetch", "-q"], None).0, 0);
    assert_eq!(solo_foreign_commits().len(), 1, "next foreign commit shows again");
    crate::session::write_work_mode(&ws, crate::session::WorkMode::OneMachine).unwrap();
    assert!(solo_on() && crate::engine::r3::switches::one_machine() && solo_foreign_commits().is_empty(), "one machine: solo, and nothing is compared with GitHub's copy");
    assert_eq!(crate::engine::r1::footer_git::upstream_early(), None, "one machine: a run does not look at the upstream");
    crate::engine::r1::footer_git::upstream_forget();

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
        assert!(review_wait(true));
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

    save_json(Path::new(&busy_p), &json!({&key: {"since": now() - 900.0, "pid": std::process::id()}})).unwrap();
    push_capture();
    let reads = review_wait(false);
    let out = pop_capture();
    assert!(reads && out.contains("[REVIEW RUNNING]"), "a script that only reads goes on at once: {out}");
    {
        let _w = EnvGuard::set("LLM_HARNESS_REVIEW_WAIT", "0.6");
        push_capture();
        let may = review_wait(true);
        let out = pop_capture();
        assert!(!may && out.contains("nothing of this script ran and the user was not asked"), "a review of 15 minutes still counts as running, and the script never goes to the user: {out}");
    }

    {
        let trust_p = crate::engine::r3::trust_path();
        save_json(Path::new(&trust_p), &json!({&key: {"session": "w", "worker_of": {"key": "lead-key", "session": "lead"}}})).unwrap();
        save_json(Path::new(&busy_p), &json!({"lead-key": {"since": now(), "pid": std::process::id()}, "other": {"since": now(), "pid": std::process::id()}})).unwrap();
        let _w = EnvGuard::set("LLM_HARNESS_REVIEW_WAIT", "0.6");
        push_capture();
        let may = review_wait(true);
        let out = pop_capture();
        assert!(!may && out.contains("your leader's work"), "a worker waits while its leader's review runs: {out}");
        save_json(Path::new(&busy_p), &json!({"other": {"since": now(), "pid": std::process::id()}})).unwrap();
        let (out, took) = wait_once();
        assert!(took < 0.5 && out.is_empty(), "another chat's review holds nobody else: took={took} out={out}");
        save_json(Path::new(&trust_p), &json!({})).unwrap();
    }

    save_json(Path::new(&busy_p), &json!({&key: {"since": now(), "pid": 99999999}})).unwrap();
    let (out, took) = wait_once();
    assert!(took < 0.5 && out.is_empty(), "dead pid mark makes no wait: took={took} out={out}");

    *TEST_KEEP_AND_TRUST_NOW.lock().unwrap() = Some(Box::new(|_, _, _, _| panic!("keep failed")));
    let _ = std::panic::catch_unwind(|| keep_and_trust(&json!({}), &key, false, false));
    assert!(load_json(Path::new(&busy_p), json!({})).get(&key).is_none(), "failing keep still clears its mark");

    let main_src = include_str!("r4b/mainrun.rs");
    assert!(
        main_src.matches("review_wait(needs_trust)").count() == 1
            && main_src.find("review_wait(needs_trust)").unwrap() < main_src.find("let trusted = trust_for(").unwrap(),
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

/// tests/commit_recommend_test.py
#[test]
fn commit_recommend_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _hg = HooksGuard;
    let home = fresh_dir("crec-home");
    let repo = fresh_dir("crec-repo");
    let prev_cwd = std::env::current_dir().unwrap();
    let prev_sess = CURRENT_SESSION.lock().unwrap().clone();
    let _hg_env = EnvGuard::set("LLM_HARNESS_HOME", &home.to_string_lossy());
    let _ag_env = EnvGuard::set("LLM_HARNESS_AGENT", "claude-code");
    let _nr_env = EnvGuard::set("LLM_HARNESS_NO_REAL_TABS", "1");
    let _dn_env = EnvGuard::set("LLM_HARNESS_DESK_NETWORK", "0");

    assert_eq!(git_run(&repo, &["init", "-q", "-b", "trust/x"], None).0, 0);
    assert_eq!(git_run(&repo, &["config", "user.email", "t@example.com"], None).0, 0);
    assert_eq!(git_run(&repo, &["config", "user.name", "t"], None).0, 0);
    std::fs::write(repo.join("a.txt"), "1\n").unwrap();
    assert_eq!(git_run(&repo, &["add", "a.txt"], None).0, 0);
    assert_eq!(git_run(&repo, &["commit", "-qm", "start"], None).0, 0);

    std::env::set_current_dir(&repo).unwrap();
    *crate::engine::r4b::mainrun::TRUSTED.lock().unwrap() = json!({"session": "s"});
    *CURRENT_SESSION.lock().unwrap() = None;
    let op = json!({"kind": "commit", "msg": "fix(x): change a", "paths": ["a.txt"]});
    std::fs::write(repo.join("a.txt"), "2\n").unwrap();

    push_capture();
    let ok = crate::engine::r1::git_ops::run_git_ops(&[op.clone()]);
    let out = pop_capture();
    assert!(
        !ok && out.contains("COMMIT REFUSED") && git_run(&repo, &["log", "--oneline"], None).1.lines().count() == 1,
        "without recommendation trusted commit is refused: {out}"
    );

    *crate::engine::r4b::mainrun::COMMIT_RECOMMEND.lock().unwrap() = Some((json!({"session": "s"}), "--recommend p | tested".into()));
    push_capture();
    let ok = crate::engine::r1::git_ops::run_git_ops(&[op]);
    let out = pop_capture();
    assert!(ok && out.contains("COMMITTED"), "with recommendation it commits: {out}");

    let head = git_run(&repo, &["rev-parse", "HEAD"], None).1;
    crate::engine::r2::deskreview::save_recommendation("k", "trust/x", "p", "tested", "s", &head);
    assert_eq!(
        crate::engine::r2::deskreview::review_recommendation("k", "trust/x").and_then(|v| v["key"].as_str().map(String::from)).as_deref(),
        Some("p"),
        "recommendation shows for the commit it was given for"
    );

    std::fs::create_dir_all(repo.join(".llm_harness")).unwrap();
    std::fs::write(repo.join(".llm_harness").join("notes.md"), "n\n").unwrap();
    assert_eq!(git_run(&repo, &["add", ".llm_harness/notes.md"], None).0, 0);
    assert_eq!(git_run(&repo, &["commit", "-qm", "chore(harness): update project memory"], None).0, 0);
    assert_eq!(
        crate::engine::r2::deskreview::review_recommendation("k", "trust/x").and_then(|v| v["key"].as_str().map(String::from)).as_deref(),
        Some("p"),
        "later memory-only commit keeps recommendation"
    );

    std::fs::write(repo.join("CHANGELOG.md"), "c\n").unwrap();
    assert_eq!(git_run(&repo, &["add", "CHANGELOG.md"], None).0, 0);
    assert_eq!(git_run(&repo, &["commit", "-qm", "chore(shared): update CHANGELOG.md"], None).0, 0);
    assert_eq!(
        crate::engine::r2::deskreview::review_recommendation("k", "trust/x").and_then(|v| v["key"].as_str().map(String::from)).as_deref(),
        Some("p"),
        "the harness's shared-file commit keeps recommendation"
    );

    std::fs::write(repo.join("a.txt"), "3\n").unwrap();
    assert_eq!(git_run(&repo, &["commit", "-qam", "fix(x): more"], None).0, 0);
    assert!(
        crate::engine::r2::deskreview::review_recommendation("k", "trust/x").is_none(),
        "later code commit hides recommendation"
    );

    *CURRENT_SESSION.lock().unwrap() = prev_sess;
    let _ = std::env::set_current_dir(&prev_cwd);
    let _ = std::fs::remove_dir_all(&repo);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/git_pick_test.py
#[test]
fn git_pick_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _hg = HooksGuard;
    let home = fresh_dir("pick-home");
    let root = fresh_dir("pick-root");
    let prev_cwd = std::env::current_dir().unwrap();
    let _hg_env = EnvGuard::set("LLM_HARNESS_HOME", &home.to_string_lossy());
    let _np_env = EnvGuard::set("LLM_HARNESS_NO_PROMPT", "1");
    let _ag1 = EnvGuard::remove("LLM_HARNESS_AGENT");
    let _ag2 = EnvGuard::remove("CLAUDE_CODE_SESSION_ID");
    let _ag3 = EnvGuard::remove("OPENCODE_SESSION_ID");

    let bare = root.join("remote.git");
    let ws = root.join("ws");
    let other = root.join("other");
    assert_eq!(git_run(&root, &["init", "-q", "--bare", "-b", "main", &bare.to_string_lossy()], None).0, 0);
    assert_eq!(git_run(&root, &["clone", "-q", &bare.to_string_lossy(), &ws.to_string_lossy()], None).0, 0);
    let ident = |d: &Path| {
        assert_eq!(git_run(d, &["config", "user.email", "t@example.com"], None).0, 0);
        assert_eq!(git_run(d, &["config", "user.name", "T"], None).0, 0);
    };
    ident(&ws);
    let _ = git_run(&ws, &["checkout", "-q", "-b", "main"], None);
    std::fs::write(ws.join("a.txt"), "one\n").unwrap();
    std::fs::write(ws.join("b.txt"), "x\n").unwrap();
    assert_eq!(git_run(&ws, &["add", "-A"], None).0, 0);
    assert_eq!(git_run(&ws, &["commit", "-q", "-m", "base"], None).0, 0);
    assert_eq!(git_run(&ws, &["push", "-q", "-u", "origin", "main"], None).0, 0);
    assert_eq!(git_run(&ws, &["checkout", "-q", "-b", "feature"], None).0, 0);
    std::fs::write(ws.join("b.txt"), "x\ny\n").unwrap();
    assert_eq!(git_run(&ws, &["commit", "-q", "-am", "feat: b gets y"], None).0, 0);
    let x_sha = git_run(&ws, &["rev-parse", "HEAD"], None).1;
    std::fs::write(ws.join("a.txt"), "one\nfeature\n").unwrap();
    assert_eq!(git_run(&ws, &["commit", "-q", "-am", "feat: a gets feature"], None).0, 0);
    let y_sha = git_run(&ws, &["rev-parse", "HEAD"], None).1;

    assert_eq!(git_run(&root, &["clone", "-q", &bare.to_string_lossy(), &other.to_string_lossy()], None).0, 0);
    ident(&other);
    std::fs::write(other.join("a.txt"), "one\nmain\n").unwrap();
    assert_eq!(git_run(&other, &["commit", "-q", "-am", "fix: a gets main"], None).0, 0);
    assert_eq!(git_run(&other, &["push", "-q", "origin", "main"], None).0, 0);
    std::fs::write(ws.join("b.txt"), "x\ny\nuncommitted\n").unwrap();
    std::fs::write(ws.join("new.txt"), "untracked\n").unwrap();

    enter_workspace(Some(&ws.to_string_lossy()));
    std::env::set_current_dir(&ws).unwrap();

    let x7 = x_sha[..7].to_string();
    push_capture();
    let ok = crate::engine::r1::pick::pick_onto("main", &[x7.clone()], true);
    let out = pop_capture();
    let remote_main = git_run(&bare, &["rev-parse", "main"], None).1;
    assert!(
        ok && git_run(&bare, &["show", "main:b.txt"], None).1 == "x\ny"
            && git_run(&bare, &["show", "main:a.txt"], None).1 == "one\nmain"
            && git_run(&bare, &["log", "-1", "--format=%B", "main"], None).1.contains("cherry picked from commit"),
        "pick onto main reaches remote on top of pushed commits: {out}"
    );
    assert!(
        git_run(&ws, &["rev-parse", "--abbrev-ref", "HEAD"], None).1 == "feature"
            && std::fs::read_to_string(ws.join("b.txt")).unwrap() == "x\ny\nuncommitted\n"
            && ws.join("new.txt").exists(),
        "checkout stays on feature with uncommitted and untracked files"
    );
    assert!(
        git_run(&ws, &["rev-parse", "main"], None).1 == remote_main
            && git_run(&ws, &["worktree", "list"], None).1.lines().count() == 1,
        "local main moves and no worktree left behind"
    );

    push_capture();
    let ok2 = crate::engine::r1::pick::pick_onto("main", &[y_sha], true);
    let out2 = pop_capture();
    assert!(
        !ok2 && out2.contains("a.txt")
            && git_run(&bare, &["rev-parse", "main"], None).1 == remote_main
            && git_run(&ws, &["worktree", "list"], None).1.lines().count() == 1,
        "conflicting pick changes nothing and names file: {out2}"
    );

    push_capture();
    let ok3 = crate::engine::r1::pick::pick_onto("main", &[x_sha.clone()], true);
    let out3 = pop_capture();
    assert!(ok3 && out3.contains("already has") && git_run(&bare, &["rev-parse", "main"], None).1 == remote_main, "duplicate pick is no-op: {out3}");

    assert_eq!(git_run(&other, &["fetch", "-q", "origin"], None).0, 0);
    assert_eq!(git_run(&other, &["reset", "-q", "--hard", "origin/main"], None).0, 0);
    std::fs::write(other.join("c.txt"), "c\n").unwrap();
    assert_eq!(git_run(&other, &["add", "c.txt"], None).0, 0);
    assert_eq!(git_run(&other, &["commit", "-q", "-m", "feat: c"], None).0, 0);
    let z_sha = git_run(&other, &["rev-parse", "HEAD"], None).1;
    assert_eq!(git_run(&other, &["push", "-q", "origin", "main"], None).0, 0);
    assert_eq!(git_run(&ws, &["fetch", "-q", "origin"], None).0, 0);

    push_capture();
    let ok4 = crate::engine::r1::pick::pick_onto("feature", &[z_sha.clone()], true);
    let out4 = pop_capture();
    assert!(
        ok4 && git_run(&ws, &["rev-parse", "--abbrev-ref", "HEAD"], None).1 == "feature"
            && std::fs::read_to_string(ws.join("c.txt")).unwrap() == "c\n"
            && std::fs::read_to_string(ws.join("b.txt")).unwrap() == "x\ny\nuncommitted\n"
            && git_run(&ws, &["worktree", "list"], None).1.lines().count() == 1,
        "pick onto checked-out branch fast-forwards and keeps uncommitted files: {out4}"
    );

    let side = root.join("side");
    assert_eq!(git_run(&ws, &["branch", "side", &x_sha], None).0, 0);
    assert_eq!(git_run(&ws, &["worktree", "add", "-q", &side.to_string_lossy(), "side"], None).0, 0);
    push_capture();
    let ok5 = crate::engine::r1::pick::pick_onto("side", &[z_sha], true);
    let out5 = pop_capture();
    assert!(!ok5 && out5.contains("checked out"), "branch checked out elsewhere is refused: {out5}");

    let sent = Arc::new(Mutex::new(Vec::<String>::new()));
    let ran = Arc::new(Mutex::new(Vec::<(String, Vec<String>)>::new()));
    {
        let s = sent.clone();
        *crate::engine::r1::pick::TEST_DESK_SEND_CMD.lock().unwrap() = Some(Box::new(move |_p, a| {
            s.lock().unwrap().push(a.to_string());
            true
        }));
    }
    {
        let r = ran.clone();
        *crate::engine::r1::pick::TEST_PICK_ONTO.lock().unwrap() = Some(Box::new(move |b, c, _push| {
            r.lock().unwrap().push((b.to_string(), c.to_vec()));
            true
        }));
    }
    push_capture();
    crate::engine::r1::pick::git_pick_directive(&json!({"session": "s1"}), &json!({"commits": [&x7], "branch": "main"}));
    crate::engine::r1::pick::git_pick_directive(&json!({"session": "s1"}), &json!({"commits": [&x7], "branch": "dev"}));
    let _ = pop_capture();
    assert_eq!(*sent.lock().unwrap(), vec![format!("--pick main {x7}")]);
    assert_eq!(*ran.lock().unwrap(), vec![("dev".to_string(), vec![x7.clone()])]);

    {
        let _ag = EnvGuard::set("LLM_HARNESS_AGENT", "claude-code");
        push_capture();
        crate::engine::r1::pick::git_pick_directive(&json!({"session": "s1"}), &json!({"commits": [&x7], "branch": "dev"}));
        let bad = crate::engine::r1::pick::git_pick_directive(&json!({"session": "s1"}), &json!({"commits": ["--force"], "branch": "main"}));
        let _ = pop_capture();
        let s = sent.lock().unwrap();
        assert!(s.last().map(String::as_str) == Some(format!("--pick dev {x7}").as_str()) && !bad && s.len() == 2);
    }

    let parsed = crate::engine::r1::payload::parse_payload("@SESSION s1 | t\n@GIT_PICK abc1234 def5678 onto main\n");
    assert_eq!(parsed.get("picks"), Some(&json!([{"commits": ["abc1234", "def5678"], "branch": "main"}])));

    let _ = std::env::set_current_dir(&prev_cwd);
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/footer_rules_test.py
#[test]
fn footer_rules_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_dir("foot-home");
    let repo = fresh_dir("foot-repo");
    let prev_cwd = std::env::current_dir().unwrap();
    let _hg_env = EnvGuard::set("LLM_HARNESS_HOME", &home.to_string_lossy());
    let _wm_env = EnvGuard::remove("LLM_HARNESS_WORK_MODE");

    // Register all range footer rules (mirrors engine startup)
    crate::engine::r2::footlines::register_footer_rules_r2();
    crate::engine::r2::sessiontree::register_footer_rules_r2b();
    crate::engine::r2::guard::register_footer_rules_r2c();
    crate::engine::r3::waits::register_footer_rules_r3a();
    crate::engine::r3::opsexpand::register_footer_rules_r3b();
    crate::engine::r3::trustbits::register_footer_rules_r3c();
    crate::engine::r3::trustui::register_footer_rules_r3d();
    crate::engine::r3::agentrun::register_footer_rules_r3e();

    let sig_names: std::collections::HashSet<&str> = crate::engine::r4::signals::LAYER_SIGNALS.iter().map(|(n, _)| *n).collect();
    let chk_names: std::collections::HashSet<&str> = crate::engine::r4::signals::SIGNAL_CHECKS.keys().copied().collect();
    assert_eq!(sig_names, chk_names, "every signal has a check");
    assert!(crate::engine::r4::signals::LAYER_SIGNALS.iter().all(|(_, d)| !d.is_empty()), "every signal has a meaning");

    let sec_map: std::collections::HashMap<&str, &str> = crate::engine::r4::signals::SIGNAL_SECTIONS.iter().copied().collect();
    for (n, _) in crate::engine::r4::signals::LAYER_SIGNALS.iter() {
        let grp = crate::engine::r4::signals::SIGNAL_GROUP.get(n).and_then(|g| *g);
        assert!(grp.and_then(|g| sec_map.get(g)).map(|d| !d.is_empty()).unwrap_or(false), "signal {n} has a described group");
    }

    {
        let fr = crate::engine::r1::footer_git::FOOTER_RULES.lock().unwrap();
        assert!(!fr.is_empty());
        for (rid, (sigs, _)) in fr.iter() {
            for s in sigs {
                assert!(sig_names.contains(s), "footer rule {rid} names unknown signal {s}");
            }
        }
        for req in ["THIS SESSION", "WAITING ON", "WAITING ON YOU", "DEADLOCK", "INHERITED", "DELEGATED", "LENT", "BORROWING", "MILESTONES", "OTHER SESSIONS"] {
            assert!(fr.contains_key(req), "session list line {req} is registered as a footer rule");
        }
    }

    for s in ["trusted", "untrusted", "checkpoint", "trust-elsewhere", "install-stale"] {
        assert!(crate::engine::r4::layered::layer_signal_known(&json!(s)), "trust signal {s} is known");
    }
    let nr = crate::engine::r4::notes::note_rule(&json!({"id": "N9", "text": "(when: untrusted) ASK for trust before editing"}));
    assert!(nr["signals"] == json!(["untrusted"]) && nr["unknown"].as_array().map(|a| a.is_empty()).unwrap_or(true), "note rule parses trust signal: {nr}");

    // Control a real signal (work-mode-unset) to test brief_reason and footer_rules_print
    assert_eq!(git_run(&repo, &["init", "-q"], None).0, 0);
    enter_workspace(Some(&repo.to_string_lossy()));
    assert!(!crate::engine::r4::signals::brief_reason(&["work-mode-unset"]).is_empty());

    let quiet = Arc::new(Mutex::new(false));
    let q2 = quiet.clone();
    crate::engine::r1::footer_git::footer_rule("TEST LINE", &["work-mode-unset"], move |why| {
        crate::engine::r1::FootText::One(if *q2.lock().unwrap() { String::new() } else { format!("TEST LINE: shown because {why}") })
    });
    crate::engine::r1::footer_git::footer_rule("TEST LIST", &["work-mode-unset"], |_why| {
        crate::engine::r1::FootText::Many(vec!["TEST LIST (newest first)".to_string(), "  one: item".into(), "TEST LIST second line".into()])
    });

    push_capture();
    crate::engine::r1::footer_git::footer_rules_print(&["TEST LINE"]);
    let out = pop_capture();
    assert!(out.trim().starts_with("=== TEST LINE: shown because ") && out.trim().ends_with(" ==="), "footer rule prints when signal holds: {out}");

    *quiet.lock().unwrap() = true;
    push_capture();
    crate::engine::r1::footer_git::footer_rules_print(&["TEST LINE"]);
    assert!(pop_capture().is_empty(), "wording returning empty stays quiet");

    push_capture();
    crate::engine::r1::footer_git::footer_rules_print(&["TEST LIST"]);
    let list_out = pop_capture();
    assert_eq!(list_out, "=== TEST LIST (newest first) ===\n  one: item\n=== TEST LIST second line ===\n");

    // Clean up temporary test rules
    let mut fr = crate::engine::r1::footer_git::FOOTER_RULES.lock().unwrap();
    fr.remove("TEST LINE");
    fr.remove("TEST LIST");
    drop(fr);

    let _ = std::env::set_current_dir(&prev_cwd);
    let _ = std::fs::remove_dir_all(&repo);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/claude_cli_test.py
#[test]
fn claude_cli_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _hg = HooksGuard;
    let root = fresh_dir("claude-cli");
    let hh = root.join("hh");
    let empty_path = root.join("empty-bin");
    let path_bin = root.join("path-bin");
    std::fs::create_dir_all(&empty_path).unwrap();
    std::fs::create_dir_all(&path_bin).unwrap();
    let _h1 = EnvGuard::set("HOME", &root.to_string_lossy());
    let _h2 = EnvGuard::set("USERPROFILE", &root.to_string_lossy());
    let _h3 = EnvGuard::set("LLM_HARNESS_HOME", &hh.to_string_lossy());
    let _h4 = EnvGuard::remove("LLM_SKIP_CLAUDE");
    let _h5 = EnvGuard::set("PATH", &empty_path.to_string_lossy());

    let bindir = root.join(".local").join("bin");
    let exe_name = if cfg!(windows) { "claude.exe" } else { "claude" };
    let exe = bindir.join(exe_name);

    assert!(crate::engine::r3::hostsetup::host_cli_path("claude").is_none(), "no claude anywhere -> None");
    std::fs::create_dir_all(&bindir).unwrap();
    std::fs::write(&exe, b"").unwrap();
    assert_eq!(crate::engine::r3::hostsetup::host_cli_path("claude").as_deref(), Some(exe.to_string_lossy().as_ref()), "claude in ~/.local/bin found");

    {
        let on_path = path_bin.join(exe_name);
        std::fs::write(&on_path, b"#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&on_path, std::fs::Permissions::from_mode(0o755));
        }
        let _p2 = EnvGuard::set("PATH", &path_bin.to_string_lossy());
        assert_eq!(crate::engine::r3::hostsetup::host_cli_path("claude").as_deref(), Some(on_path.to_string_lossy().as_ref()), "claude on PATH wins");
    }

    let _ = std::fs::remove_file(&exe);
    let asks = Arc::new(Mutex::new(Vec::<String>::new()));
    let installs = Arc::new(Mutex::new(Vec::<Vec<String>>::new()));
    let answer_yes = Arc::new(Mutex::new(true));
    {
        let a = asks.clone();
        let ay = answer_yes.clone();
        *crate::engine::r3::sandbox::TEST_SETUP_ASK.lock().unwrap() = Some(Box::new(move |q| {
            a.lock().unwrap().push(q.to_string());
            *ay.lock().unwrap()
        }));
    }
    {
        let inst = installs.clone();
        let exe_c = exe.clone();
        let bd_c = bindir.clone();
        *crate::engine::r3::hostsetup::TEST_RUN_HERE.lock().unwrap() = Some(Box::new(move |cmd| {
            inst.lock().unwrap().push(cmd.to_vec());
            std::fs::create_dir_all(&bd_c).unwrap();
            std::fs::write(&exe_c, b"").unwrap();
            "0".into()
        }));
    }

    *crate::engine::r3::sandbox::TEST_SETUP_INTERACTIVE.lock().unwrap() = Some(false);
    crate::engine::r3::hostsetup::offer_claude_cli(false);
    assert!(asks.lock().unwrap().is_empty() && installs.lock().unwrap().is_empty(), "non-interactive skips");

    *crate::engine::r3::sandbox::TEST_SETUP_INTERACTIVE.lock().unwrap() = Some(true);
    {
        let _sk = EnvGuard::set("LLM_SKIP_CLAUDE", "1");
        crate::engine::r3::hostsetup::offer_claude_cli(false);
        assert!(asks.lock().unwrap().is_empty() && installs.lock().unwrap().is_empty(), "LLM_SKIP_CLAUDE=1 skips");
    }

    *answer_yes.lock().unwrap() = false;
    push_capture();
    crate::engine::r3::hostsetup::offer_claude_cli(false);
    let out = pop_capture();
    assert!(asks.lock().unwrap().len() == 1 && installs.lock().unwrap().is_empty() && out.contains("install it later"), "no installs nothing: {out}");

    push_capture();
    crate::engine::r3::hostsetup::offer_claude_cli(false);
    let _ = pop_capture();
    assert_eq!(asks.lock().unwrap().len(), 1, "no is not asked again");

    let _ = std::fs::remove_file(hh.join("claude_cli_asked.json"));
    asks.lock().unwrap().clear();
    *answer_yes.lock().unwrap() = true;
    push_capture();
    crate::engine::r3::hostsetup::offer_claude_cli(false);
    let out = pop_capture();
    assert!(
        installs.lock().unwrap().len() == 1 && installs.lock().unwrap()[0] == crate::engine::r3::hostsetup::CLAUDE_CLI_INSTALL(),
        "yes runs installer"
    );
    assert!(out.contains("sign in to Claude Code once"), "says to sign in once: {out}");
    if !cfg!(windows) {
        assert!(out.contains("export PATH=") && out.contains(&bindir.to_string_lossy().into_owned()), "Linux/macOS shows export PATH: {out}");
    }

    installs.lock().unwrap().clear();
    asks.lock().unwrap().clear();
    push_capture();
    crate::engine::r3::hostsetup::offer_claude_cli(false);
    let _ = pop_capture();
    assert!(installs.lock().unwrap().is_empty() && !asks.lock().unwrap().iter().any(|q| q.contains("install")), "already installed asks no install");

    let _ = std::fs::remove_dir_all(&root);
}

/// tests/copy_test.py (in-process checks; POSIX PTY checks stay active in tests/copy_test.py)
#[test]
fn copy_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let fake = fresh_dir("copy-fake");
    let ws = fresh_dir("copy-tok");
    let prev_cwd = std::env::current_dir().unwrap();
    let _tmux = EnvGuard::remove("TMUX");

    let tty_out = fake.join("tty_osc52.bin");
    std::fs::write(&tty_out, b"").unwrap();
    let tty_s = tty_out.to_string_lossy().into_owned();

    let (ok, how) = crate::engine::r3::mergeclip::osc52_copy("hello \u{2014} ssh".as_bytes(), Some(&tty_s)).unwrap();
    let raw = std::fs::read(&tty_out).unwrap();
    assert!(ok && how.contains("OSC 52") && raw.starts_with(b"\x1b]52;c;") && raw.ends_with(b"\x07"), "OSC 52 sequence: {how} {raw:?}");

    std::fs::write(&tty_out, b"").unwrap();
    {
        let _tm = EnvGuard::set("TMUX", "/tmp/tmux-1000/default,123,0");
        let _ = crate::engine::r3::mergeclip::osc52_copy(b"hi", Some(&tty_s)).unwrap();
        let raw_tmux = std::fs::read(&tty_out).unwrap();
        assert!(raw_tmux.starts_with(b"\x1bPtmux;\x1b\x1b]52;c;") && raw_tmux.ends_with(b"\x1b\\"), "tmux passthrough: {raw_tmux:?}");
    }

    let f1 = crate::engine::r3::focus::parse_focus_events(b"", Some(true), "SSH terminal stayed focused");
    let f2 = crate::engine::r3::focus::parse_focus_events(b"\x1b[O", Some(true), "SSH terminal stayed focused");
    let f3 = crate::engine::r3::focus::parse_focus_events(b"\x1b[Onoise\x1b[I\x1b[", Some(true), "SSH terminal stayed focused");
    let f4 = crate::engine::r3::focus::parse_focus_events(b"", None, "");
    assert_eq!(f1, (Some(true), "SSH terminal stayed focused".into(), vec![]));
    assert_eq!((f2.0, f2.1), (Some(false), String::new()));
    assert_eq!(f3, (Some(true), "terminal focus event".into(), b"\x1b[".to_vec()));
    assert_eq!(f4.0, None);

    // Comment (constraint): the folder the program itself uses now: which name that is depends on what ran before in this process, so a fixed name failed when this test ran alone
    std::fs::create_dir_all(ws.join(std::path::Path::new(&crate::engine::r3::tokens::tokens_path()).parent().unwrap())).unwrap();
    std::env::set_current_dir(&ws).unwrap();
    let r_a = crate::engine::r3::tokens::record_copied_tokens(&"x".repeat(400), false, Some("alice@laptop"), Some("s1"));
    let r_b = crate::engine::r3::tokens::record_copied_tokens(&"y".repeat(200), false, Some("alice@laptop"), Some("s2"));
    let r_rep = crate::engine::r3::tokens::record_copied_tokens(&"z".repeat(280), true, Some("alice@laptop"), Some("s2"));
    let r_other = crate::engine::r3::tokens::record_copied_tokens(&"w".repeat(160), false, Some("bob@desktop"), Some("s1"));
    assert_eq!((r_a.0, r_a.1, r_a.2, r_a.3, r_a.4, r_a.5.as_str()), (100, 100, 100, 100, 1, "alice@laptop"));
    assert_eq!((r_b.0, r_b.1, r_b.2, r_b.3, r_b.4, r_b.5.as_str()), (50, 50, 150, 150, 2, "alice@laptop"));
    assert_eq!((r_rep.0, r_rep.1, r_rep.2, r_rep.3, r_rep.4, r_rep.5.as_str()), (70, 70, 170, 170, 2, "alice@laptop"));
    assert_eq!((r_other.0, r_other.1, r_other.2, r_other.3, r_other.4, r_other.5.as_str()), (40, 40, 40, 210, 3, "bob@desktop"));

    let m_json = crate::state::merge_tokens_text(
        r#"{"buckets":{"alice@laptop":{"tokens":100,"pastes":1,"chars":400,"sessions":{"s1":{"tokens":100,"pastes":1,"chars":400}}}}}"#,
        r#"{"buckets":{"alice@laptop":{"tokens":150,"pastes":2,"chars":600,"sessions":{"s1":{"tokens":150,"pastes":2,"chars":600}}}}}"#,
        r#"{"buckets":{"alice@laptop":{"tokens":100,"pastes":1,"chars":400,"sessions":{"s1":{"tokens":100,"pastes":1,"chars":400}}},"bob@desktop":{"tokens":80,"pastes":1,"chars":320,"sessions":{"s1":{"tokens":80,"pastes":1,"chars":320}}}}}"#,
    )
    .unwrap();
    let m_doc: Value = serde_json::from_str(&m_json).unwrap();
    assert_eq!(m_doc["buckets"]["alice@laptop"]["tokens"], 150);
    assert_eq!(m_doc["buckets"]["bob@desktop"]["tokens"], 80);

    let p1: std::collections::HashMap<u32, u32> = [(5, 4), (4, 3), (3, 0)].into_iter().collect();
    let p2: std::collections::HashMap<u32, u32> = [(1, 2), (2, 1)].into_iter().collect();
    assert_eq!(crate::engine::r3::mergeclip::ancestors(5, &p1), [4, 3].into_iter().collect());
    assert_eq!(crate::engine::r3::mergeclip::ancestors(1, &p2), [1, 2].into_iter().collect());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let clip = fake.join("clipboard.txt");
        let xclip = fake.join("xclip");
        std::fs::write(&xclip, "#!/bin/sh\n/bin/cat > \"$LLM_TEST_CLIP\"\n").unwrap();
        std::fs::set_permissions(&xclip, std::fs::Permissions::from_mode(0o755)).unwrap();
        let _p = EnvGuard::set("PATH", &fake.to_string_lossy());
        let _c = EnvGuard::set("LLM_TEST_CLIP", &clip.to_string_lossy());
        let _s1 = EnvGuard::remove("SSH_TTY");
        {
            std::fs::write(&tty_out, b"").unwrap();
            let _s2 = EnvGuard::set("SSH_CONNECTION", "10.0.0.1 55555 10.0.0.2 22");
            let (ok_ssh, how_ssh) = crate::engine::r3::mergeclip::copy_to_clipboard("ssh clip", Some(&tty_s));
            assert!(ok_ssh && how_ssh.contains("OSC 52") && !clip.exists() && std::fs::read(&tty_out).unwrap().starts_with(b"\x1b]52;c;"));
        }
        let _s3 = EnvGuard::remove("SSH_CONNECTION");
        let sample = "h\u{00e9}llo \u{2014} \u{251c}\u{2500}\u{2500} line two\n";
        let (ok, how) = crate::engine::r3::mergeclip::copy_to_clipboard(sample, None);
        assert!(ok && how == "xclip" && std::fs::read_to_string(&clip).unwrap() == sample);
    }

    let _ = std::env::set_current_dir(&prev_cwd);
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&fake);
}

/// tests/cli_copy_test.py (in-process ask_line check; POSIX PTY check stays active in tests/cli_copy_test.py)
#[test]
fn cli_copy_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _hg = HooksGuard;
    *crate::engine::r4b::home::TEST_ASK_LINE_INPUT.lock().unwrap() = Some("c\n".into());
    let ans = crate::engine::r4b::home::ask_line("choose: ");
    assert_eq!(ans.as_deref(), Some("c"), "ask_line trims typed answer");
}

/// tests/setup_profile_test.py
#[test]
fn setup_profile_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _hg = HooksGuard;
    let home = fresh_dir("setup-profile");
    let _hg_env = EnvGuard::set("LLM_HARNESS_HOME", &home.to_string_lossy());

    let calls = Arc::new(Mutex::new(Vec::<String>::new()));
    let asked = Arc::new(Mutex::new(0usize));
    let answer_text = Arc::new(Mutex::new(String::new()));

    {
        let c = calls.clone();
        *crate::engine::r3::extras::TEST_ENSURE_DOCKER.lock().unwrap() = Some(Box::new(move |_| {
            c.lock().unwrap().push("docker".into());
            None
        }));
    }
    {
        let c = calls.clone();
        *crate::engine::r3::extras::TEST_OFFER_CLAUDE_CLI.lock().unwrap() = Some(Box::new(move |yes| {
            c.lock().unwrap().push(if yes { "claude-yes" } else { "claude-ask" }.into());
        }));
    }
    *crate::engine::r3::extras::TEST_OFFER_SWARM_HOSTS.lock().unwrap() = Some(Box::new(|_| {}));
    *crate::engine::r3::extras::TEST_PYGMENTS_READY.lock().unwrap() = Some(false);
    {
        let c = calls.clone();
        *crate::engine::r3::extras::TEST_PYGMENTS_INSTALL.lock().unwrap() = Some(Box::new(move || {
            c.lock().unwrap().push("pygments".into());
            String::new()
        }));
    }
    {
        let a = asked.clone();
        let at = answer_text.clone();
        *crate::engine::r3::extras::TEST_SETUP_PROFILE_INPUT.lock().unwrap() = Some(Box::new(move || {
            *a.lock().unwrap() += 1;
            at.lock().unwrap().clone()
        }));
    }
    *crate::engine::r3::sandbox::TEST_SETUP_INTERACTIVE.lock().unwrap() = Some(true);

    let run = |txt: &str| -> (String, String) {
        calls.lock().unwrap().clear();
        *asked.lock().unwrap() = 0;
        *answer_text.lock().unwrap() = txt.into();
        push_capture();
        let prof = crate::engine::r3::extras::setup_extras();
        (prof, pop_capture())
    };

    let mark = home.join("setup_profile.json");
    let (prof, _) = run("f");
    assert!(prof == "full" && *asked.lock().unwrap() == 1 && *calls.lock().unwrap() == vec!["docker", "claude-yes", "pygments"] && mark.exists());

    std::fs::remove_file(&mark).unwrap();
    let (prof, out) = run("");
    assert!(prof == "minimal" && calls.lock().unwrap().is_empty() && out.contains("first"), "minimal install: {out}");

    std::fs::write(home.join("harness.py"), b"").unwrap();
    let (prof, _) = run("f");
    assert!(prof == "minimal" && *asked.lock().unwrap() == 0 && calls.lock().unwrap().is_empty());

    std::fs::remove_file(&mark).unwrap();
    let (prof, _) = run("f");
    assert!(prof == "existing" && *asked.lock().unwrap() == 0 && *calls.lock().unwrap() == vec!["docker", "claude-ask"]);

    *crate::engine::r3::sandbox::TEST_SETUP_INTERACTIVE.lock().unwrap() = Some(false);
    std::fs::remove_file(home.join("harness.py")).unwrap();
    let (prof, _) = run("f");
    assert!(prof == "existing" && *asked.lock().unwrap() == 0 && !mark.exists());

    let _ = std::fs::remove_dir_all(&home);
}
