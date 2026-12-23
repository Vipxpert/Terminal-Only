// /llm_harness/rust/crates/harness-core/src/engine/suite_ports_short.rs
//! Rust unit-test ports of short suites that checked harness.py's own functions in-process: desk_front, user_runs_room, worktree_gitfile, friction_1215.

use super::suite_ports::SERIAL;
use crate::engine::common::{load_json, now, pop_capture, push_capture};
use crate::engine::r1::consts::{gv, HARNESS_DIR, SHARED_DIR};
use crate::engine::r1::user_runs::{show_user_runs, USER_RUNS_ROOM};
use crate::engine::r2::deskguard::desk_front_is_mine;
use crate::engine::r2::scopes::scope_lapsed;
use crate::engine::r2::sessions::sessions_path;
use crate::engine::r2::CURRENT_SESSION;
use crate::engine::r3::review::checkpoint_review;
use crate::engine::r3::trustbits::trust_path;
use crate::engine::r4::mode::{gitfile_dirs, set_mode};
use crate::engine::r4::workspace::enter_workspace;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

/// A folder of its own for one test, with the working folder and the named variables put back when it ends.
struct Place {
    dir: PathBuf,
    cwd: PathBuf,
    env: Vec<(&'static str, Option<String>)>,
}

impl Place {
    fn new(tag: &str, env: &[(&'static str, Option<&str>)]) -> Self {
        let dir = std::env::temp_dir().join(format!("lh short {tag} {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();
        let mut kept = vec![("LLM_HARNESS_HOME", std::env::var("LLM_HARNESS_HOME").ok())];
        std::env::set_var("LLM_HARNESS_HOME", dir.join("home"));
        for (k, v) in env {
            kept.push((*k, std::env::var(k).ok()));
            put(k, *v);
        }
        Self { dir, cwd: std::env::current_dir().unwrap(), env: kept }
    }
}

fn put(key: &str, val: Option<&str>) {
    match val {
        Some(v) => std::env::set_var(key, v),
        None => std::env::remove_var(key),
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::env::set_current_dir(&self.cwd);
        for (k, v) in &self.env {
            put(k, v.as_deref());
        }
        *CURRENT_SESSION.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *USER_RUNS_ROOM.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git").arg("-C").arg(dir).args(["-c", "user.email=t@example.invalid", "-c", "user.name=t"]).args(args).output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn real(p: impl AsRef<Path>) -> PathBuf {
    std::fs::canonicalize(p.as_ref()).unwrap_or_else(|e| panic!("{}: {e}", p.as_ref().display()))
}

/// tests/desk_front_test.py
#[test]
fn desk_front() {
    let mut st = json!({"_hwnd": 100, "_hwnd_titled": true});
    assert!(desk_front_is_mine(100, "", "msg-visibility", &mut st), "the handle found before is in front");
    assert!(desk_front_is_mine(200, "chat msg-visibility", "msg-visibility", &mut st) && st["_hwnd"] == 200, "a stale handle: the window in front named for this chat is taken as its own");
    assert!(!desk_front_is_mine(300, "chat readme-roles", "msg-visibility", &mut st) && st["_hwnd"] == 200, "another chat's window is not this tab's");
    assert!(!desk_front_is_mine(0, "", "msg-visibility", &mut st), "no window in front is not this tab's");
}

/// tests/user_runs_room_test.py
#[test]
fn user_runs_room() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _p = Place::new("room", &[]);
    let show = |runs: &mut [Value]| {
        push_capture();
        show_user_runs(runs, Some("host-1"));
        pop_capture()
    };
    let lines: Vec<String> = (0..200).map(|i| format!("log line {i:04} {}", "x".repeat(60))).collect();
    let mut runs = [json!({"at": now(), "what": "the chat's script 1-big", "lines": lines, "seen": []}), json!({"at": now(), "what": "the chat's script 2-small", "lines": ["done"], "seen": []})];
    *USER_RUNS_ROOM.lock().unwrap() = Some(6000);
    let out = show(&mut runs);
    assert!(out.contains("1-big") && out.contains("too long for the prompt hook") && !out.contains("log line 0000"), "in the hook a long run gets its heading and a note: {out}");
    assert_eq!(runs[0]["seen"], json!([]), "and stays unseen for the next harness run");
    assert!(out.contains("2-small") && out.contains("  | done") && runs[1]["seen"] == json!(["host-1"]), "a short run after it fits and is marked seen: {out}");
    *USER_RUNS_ROOM.lock().unwrap() = None;
    let out = show(&mut runs[..1]);
    assert!(out.contains("log line 0199") && runs[0]["seen"] == json!(["host-1"]), "outside the hook the long run is shown whole");
}

/// tests/worktree_gitfile_test.py
#[test]
fn worktree_gitfile() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let p = Place::new("gitfile", &[]);
    let (repo, wt) = (p.dir.join("main repo"), p.dir.join("the worker"));
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "start"]);
    git(&repo, &["worktree", "add", "-q", "-b", "w1", &wt.to_string_lossy()]);
    let (own, common) = (real(wt.join(git(&wt, &["rev-parse", "--git-dir"]))), real(repo.join(".git")));

    let found = gitfile_dirs(&wt.to_string_lossy()).expect("a worktree's .git file is read");
    assert_eq!((real(found.0), real(found.1)), (own.clone(), common.clone()));
    assert_eq!(gitfile_dirs(&repo.to_string_lossy()), None, "a main checkout's .git is a folder");

    std::env::set_current_dir(&wt).unwrap();
    let dirs = || {
        std::fs::create_dir_all(gv(&HARNESS_DIR)).unwrap();
        std::fs::create_dir_all(gv(&SHARED_DIR)).unwrap();
        (real(gv(&HARNESS_DIR)), real(gv(&SHARED_DIR)))
    };
    let want = (own.join("llm_harness"), common.join("llm_harness"));
    set_mode("git");
    assert_eq!(dirs(), want, "with git working, a path with spaces stays whole");
    std::fs::remove_file(own.join("HEAD")).unwrap();
    assert!(!Command::new("git").args(["rev-parse", "--git-dir"]).output().unwrap().status.success(), "git refuses this worktree now");
    set_mode("git");
    assert_eq!(dirs(), want, "with git refusing, the folders come from the .git file");
    set_mode("nogit");
}

/// tests/friction_1215_test.py
#[test]
fn friction_1215() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let p = Place::new("friction", &[("LLM_HARNESS_AGENT", Some("claude-code")), ("LLM_HARNESS_HOST_SESSION", Some("H1")), ("CLAUDE_CODE_SESSION_ID", None), ("LLM_HARNESS_REVIEW_CHOICE", Some("q"))]);
    let src = p.dir.join("src");
    std::fs::create_dir_all(&src).unwrap();
    git(&src, &["init", "-q"]);
    std::fs::write(src.join("a.txt"), "a\n").unwrap();
    git(&src, &["add", "a.txt"]);
    git(&src, &["commit", "-qm", "a"]);
    assert_eq!(enter_workspace(Some(&src.to_string_lossy())), "");
    let released = |host: &str| scope_lapsed("s", &json!({"unclaimed": true, "host_session_id": host, "last_active": now()})).is_some();
    assert!(released("H1"), "a scope this chat released lapses at once");
    assert!(!released("H2"), "one another chat released does not");
    assert!(scope_lapsed("s", &json!({"host_session_id": "H1", "last_active": now()})).is_none(), "a claimed session of this chat does not");
    std::env::remove_var("LLM_HARNESS_HOST_SESSION");
    let sp = sessions_path();
    std::fs::create_dir_all(Path::new(&sp).parent().unwrap()).unwrap();
    std::fs::write(&sp, json!({"me": {"host_session_id": "H1"}}).to_string()).unwrap();
    assert!(!released("H1"), "with no host id and no session, nobody is known");
    *CURRENT_SESSION.lock().unwrap() = Some("me".into());
    assert!(released("H1"), "at the desk (no host id) the session record names the chat");
    assert!(!released("H2"), "at the desk another chat's released scope still holds");

    let data = json!({"k": {"checkpoint": {"branch": "trust/gone-1", "base_branch": "main", "base_sha": git(&src, &["rev-parse", "HEAD"]), "since": now()}}});
    std::fs::write(trust_path(), data.to_string()).unwrap();
    push_capture();
    checkpoint_review(data, "k");
    let out = pop_capture();
    let saved = load_json(Path::new(&trust_path()), json!({}));
    assert!(saved["k"].is_object() && saved["k"].get("checkpoint").is_none(), "a review of a gone checkpoint branch clears its record: {saved} {out}");
    set_mode("nogit");
}
