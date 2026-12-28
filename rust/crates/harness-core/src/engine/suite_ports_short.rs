// /llm_harness/rust/crates/harness-core/src/engine/suite_ports_short.rs
//! Rust unit-test ports of short suites that checked harness.py's own functions in-process. A test that needs a project, a home or the working folder of its own runs in a process of its own (alone), so it holds up no other test.

use crate::engine::common::{load_json, now, pop_capture, push_capture, save_json};
use crate::engine::r1::consts::{gv, HARNESS_DIR, SHARED_DIR};
use crate::engine::r1::footer_git::user_runs_path;
use crate::engine::r1::run::bash_keep_win_paths;
use crate::engine::r1::tree_sync::tree_sync_branch;
use crate::engine::r1::user_runs::{show_user_runs, USER_RUNS_ROOM};
use crate::engine::r2::advisors::{inbox_listener_path, inbox_woke_take, wait_inbox};
use crate::engine::r2::desk::{desk_dir, desk_item_path, desk_name, desk_result_path};
use crate::engine::r2::deskfeed::{desk_entries, DeskCache};
use crate::engine::r2::deskguard::desk_front_is_mine;
use crate::engine::r2::deskopen::{desk_live_path, desk_stop_run};
use crate::engine::r2::guard::commit_order_warning;
use crate::engine::r2::scopes::scope_lapsed;
use crate::engine::r2::sessions::sessions_path;
use crate::engine::r2::sessiontree::session_tree_data;
use crate::engine::r2::state::{file_lock, lock_times_path};
use crate::engine::r2::swarm::swarm_path;
use crate::engine::r2::swarmwatch::swarm_pace_line;
use crate::engine::r2::treepage::{request_session_tree, session_tree_html, write_session_tree};
use crate::engine::r2::CURRENT_SESSION;
use crate::engine::r3::msgsend::print_ping;
use crate::engine::r3::peermsg::{mark_peer_message_delivered, record_peer_message};
use crate::engine::r3::peers::messages_path;
use crate::engine::r3::review::checkpoint_review;
use crate::engine::r3::trustbits::{trust_key, trust_path};
use crate::engine::r4::mode::{gitfile_dirs, set_mode};
use crate::engine::r4::workspace::enter_workspace;
use crate::engine::r4b::install::install_blocked;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// This test binary, set to run only the named test of a module (its module_path!()).
fn rerun(module: &str, test: &str) -> Command {
    let module = module.split_once("::").unwrap().1;
    let mut c = Command::new(std::env::current_exe().unwrap());
    // Comment (constraint): tests of the shared process enter temporary folders and remove them, so a child started at that moment inherited a folder that was gone and failed with 'No such file or directory' (three tests at once, 2026-12-24)
    c.current_dir(env!("CARGO_MANIFEST_DIR"));
    c.args(["--exact", &format!("{module}::{test}"), "--nocapture", "--test-threads=1"]);
    c
}

/// Whether this process is the test's own: when not, the test is run in one and must pass there, and the caller returns.
fn alone(test: &str) -> bool {
    alone_in(module_path!(), test)
}

pub(super) fn alone_in(module: &str, test: &str) -> bool {
    if std::env::var("LH_TEST_ALONE").as_deref() == Ok(test) {
        return true;
    }
    let mut c = rerun(module, test);
    for k in ["LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "LLM_HARNESS_PEER_DIR"] {
        c.env_remove(k);
    }
    c.env("LH_TEST_ALONE", test).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // Comment (constraint): a child copies the parent's environment when it starts; claude_cli_suite and copy_suite set PATH to an empty or fake folder under SERIAL, and a child started in that window could not find git (NotFound in 4 of 5 full runs, 2026-12-24), so the start waits for SERIAL and the child then runs without holding it
    let child = {
        let _s = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        c.spawn().unwrap()
    };
    let o = child.wait_with_output().unwrap();
    let out = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert!(o.status.success() && out.contains("1 passed"), "{test} in its own process:\n{out}");
    false
}

/// A folder of its own for one test, removed when it ends, with a harness home in it.
pub(super) struct Place {
    pub(super) dir: PathBuf,
    cwd: PathBuf,
}

impl Place {
    fn new(tag: &str, env: &[(&str, &str)]) -> Self {
        let dir = std::env::temp_dir().join(format!("lh short {tag} {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();
        let dir = PathBuf::from(dir.to_string_lossy().trim_start_matches(r"\\?\"));
        std::env::set_var("LLM_HARNESS_HOME", dir.join("home"));
        for (k, v) in env {
            std::env::set_var(k, v);
        }
        Self { dir, cwd: std::env::current_dir().unwrap() }
    }

    /// A git project of its own, entered.
    pub(super) fn project(tag: &str) -> Self {
        let p = Self::new(tag, &[]);
        let ws = p.dir.join("project");
        std::fs::create_dir_all(&ws).unwrap();
        git(&ws, &["init", "-q"]);
        assert_eq!(enter_workspace(Some(&ws.to_string_lossy())), "");
        set_mode("git");
        std::fs::create_dir_all(desk_dir()).unwrap();
        p
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::env::set_current_dir(&self.cwd);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub(super) fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git").arg("-C").arg(dir).args(["-c", "user.email=t@example.invalid", "-c", "user.name=t"]).args(args).output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

pub(super) fn real(p: impl AsRef<Path>) -> PathBuf {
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
    if !alone("user_runs_room") {
        return;
    }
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
    if !alone("worktree_gitfile") {
        return;
    }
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
    let want = (own.join("terminal-only"), common.join("terminal-only"));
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
    if !alone("friction_1215") {
        return;
    }
    let p = Place::new("friction", &[("LLM_HARNESS_AGENT", "claude-code"), ("LLM_HARNESS_HOST_SESSION", "H1"), ("LLM_HARNESS_REVIEW_CHOICE", "q")]);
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
}

/// A process that only waits, at the head of its own process group as a desk run is.
fn sleeper(secs: u32) -> Child {
    let mut c = if cfg!(windows) { Command::new("ping") } else { Command::new("sleep") };
    if cfg!(windows) {
        c.args(["-n", &(secs + 1).to_string(), "127.0.0.1"]);
    } else {
        c.arg(secs.to_string());
    }
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    c.stdin(Stdio::null()).stdout(Stdio::null()).spawn().unwrap()
}

/// The pid of a process that has ended.
pub(super) fn dead_pid() -> u32 {
    let mut c = sleeper(0);
    c.wait().unwrap();
    c.id()
}

pub(super) fn captured(f: impl FnOnce()) -> String {
    push_capture();
    f();
    pop_capture()
}

/// tests/desk_stop_test.py
#[test]
fn desk_stop() {
    if !alone("desk_stop") {
        return;
    }
    let p = Place::project("desk stop");
    let ws = p.dir.join("project").to_string_lossy().into_owned();
    let item = json!({"id": "123-abcdef", "session": "s1", "ws": ws, "script": "@LIST_DIR /"});
    save_json(Path::new(&desk_item_path(&item)), &item).unwrap();
    let (result, claim) = (desk_result_path(&item), format!("{}.claim", desk_result_path(&item)));
    let note = desk_stop_run(&item);
    assert!(note.contains("still starting") && !Path::new(&result).exists(), "a run with no claim yet is left alone: {note}");

    let mut run = sleeper(60);
    std::fs::write(&claim, run.id().to_string()).unwrap();
    std::fs::write(desk_live_path(&item), "line one\nline two\n").unwrap();
    let note = desk_stop_run(&item);
    let end = Instant::now() + Duration::from_secs(5);
    let mut ended = false;
    while !ended && Instant::now() < end {
        ended = run.try_wait().unwrap().is_some();
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = run.kill();
    assert!(ended, "e ends the runner's process: {note}");
    let res = load_json(Path::new(&result), json!({}));
    assert!(res["state"] == "ran" && res["exit"] == "stopped" && res["output"][0].as_str().unwrap().starts_with("[STOPPED]"), "the chat gets a result: {res}");
    assert!(res["output"].as_array().unwrap().contains(&json!("line two")), "with the output so far: {res}");
    assert!(!Path::new(&claim).exists() && note.starts_with("stopped 123-abcdef"), "the claim is gone and the tab says so: {note}");
    let runs = load_json(Path::new(&user_runs_path()), json!({}));
    let told = runs.as_object().unwrap().values().flat_map(|v| v.as_array().unwrap()).any(|r| r["what"].as_str().unwrap().contains("stopped by the user") && r["lines"][0].as_str().unwrap().contains("[STOPPED]"));
    assert!(told, "the stop reaches the chat's footer record: {runs}");
    assert!(desk_stop_run(&item).contains("already ended"), "a second e finds nothing to stop");
    std::fs::remove_file(desk_item_path(&item)).unwrap();
    std::fs::remove_file(&result).unwrap();

    let item = json!({"id": "456-abcdef", "session": "s1", "ws": ws, "script": "@LIST_DIR /"});
    save_json(Path::new(&desk_item_path(&item)), &item).unwrap();
    let claim = format!("{}.claim", desk_result_path(&item));
    std::fs::write(&claim, dead_pid().to_string()).unwrap();
    std::fs::write(desk_live_path(&item), "half way\n").unwrap();
    let entries = desk_entries("s1", &ws, &mut DeskCache::default());
    let res = load_json(Path::new(&desk_result_path(&item)), json!({}));
    assert!(res["exit"] == "interrupted" && res["output"][0].as_str().unwrap().starts_with("[INTERRUPTED]"), "a died run is recorded as interrupted: {res}");
    assert!(!entries.is_empty() && !entries.iter().any(|e| e.waiting), "and not offered again for y");
    assert!(!Path::new(&claim).exists(), "its stale claim is dropped");
}

/// Holds a lock for state_lock, in a process of its own; nothing to do in a normal run.
#[test]
fn lock_holder() {
    let Ok(lock) = std::env::var("LH_HOLD_LOCK") else { return };
    let _held = file_lock(&lock, "holder").unwrap();
    std::fs::write(std::env::var("LH_HOLD_READY").unwrap(), "").unwrap();
    std::thread::sleep(Duration::from_millis(std::env::var("LH_HOLD_MS").unwrap().parse().unwrap()));
}

/// tests/state_lock_test.py
#[test]
fn state_lock_suite() {
    if !alone("state_lock_suite") {
        return;
    }
    let p = Place::project("lock");
    let lock = p.dir.join("state.lock").to_string_lossy().into_owned();
    let hold = |tag: &str, ms: u32| {
        let ready = p.dir.join(tag);
        let child = rerun(module_path!(), "lock_holder").env("LH_HOLD_LOCK", &lock).env("LH_HOLD_READY", &ready).env("LH_HOLD_MS", ms.to_string()).stdout(Stdio::null()).spawn().unwrap();
        let end = Instant::now() + Duration::from_secs(20);
        while !ready.exists() {
            assert!(Instant::now() < end, "the holder never took the lock");
            std::thread::sleep(Duration::from_millis(20));
        }
        child
    };
    let wait_for = |path: &str| {
        let t = Instant::now();
        drop(file_lock(path, "test").unwrap());
        t.elapsed().as_secs_f64()
    };
    let mut child = hold("r1", 1500);
    let waited = wait_for(&lock);
    child.wait().unwrap();
    assert!(waited > 0.8, "a second process waits while the lock is held: {waited}");
    assert!(Path::new(&lock).exists(), "the lock file stays after release");
    let log = std::fs::read_to_string(lock_times_path()).unwrap_or_default();
    assert!(log.contains("state.lock wait="), "a wait that long is logged: {log}");

    let mut child = hold("r2", 60_000);
    child.kill().unwrap();
    child.wait().unwrap();
    let waited = wait_for(&lock);
    assert!(waited < 2.0, "a killed holder frees the lock at once: {waited}");

    let old = p.dir.join("old.lock");
    std::fs::write(&old, "12345").unwrap();
    std::fs::File::options().write(true).open(&old).unwrap().set_modified(std::time::SystemTime::now() - Duration::from_secs(3600)).unwrap();
    assert!(wait_for(&old.to_string_lossy()) < 1.0, "a lock file left by an old harness is no obstacle");

    save_json(Path::new(&sessions_path()), &json!({"a": {"aim": "x", "last_active": now()}})).unwrap();
    let page = Path::new(&sessions_path()).with_file_name("session_tree.html");
    let _ = std::fs::remove_file(&page);
    let held = file_lock(&lock, "test").unwrap();
    request_session_tree();
    assert!(!page.exists(), "a session tree asked for under the lock is not written while others wait");
    drop(held);
    assert!(page.exists(), "it is written once the lock is released");
    std::fs::remove_file(&page).unwrap();
    request_session_tree();
    assert!(page.exists(), "outside a lock it is written at once");
}

/// tests/swarm_pace_test.py
#[test]
fn swarm_pace() {
    if !alone("swarm_pace") {
        return;
    }
    let p = Place::project("pace");
    // Comment (constraint): the pace is a whole number of seconds cut down from floats; from a fractional now() the three runs 60s apart came out as 'about 59s each' (1 in 5 full runs, 2026-12-24)
    let t = now().floor();
    let gd = p.dir.join("worker git");
    let runs = gd.join("terminal-only").join("runs");
    std::fs::create_dir_all(&runs).unwrap();
    for (i, ago) in [240u64, 180, 120].iter().enumerate() {
        let f = runs.join(format!("S-{i}.json"));
        std::fs::write(&f, "{}").unwrap();
        std::fs::File::options().write(true).open(&f).unwrap().set_modified(std::time::UNIX_EPOCH + Duration::from_secs_f64(t - *ago as f64)).unwrap();
    }
    std::fs::write(runs.join("side_x.json"), "{}").unwrap();
    let w = json!({"leader": "lead", "state": "running", "started": t - 300.0, "git_dir": gd.to_string_lossy(), "pid": 0});
    let with = |k: &str, v: Value| {
        let mut w = w.clone();
        w[k] = v;
        w
    };
    let line = swarm_pace_line(&w, Some(t));
    assert!(line.contains("3 script(s) finished, about 60s each") && line.contains("the last 120s ago") && line.contains("wait at least 180s"), "a worker's pace: {line}");
    let fresh = swarm_pace_line(&with("git_dir", json!(p.dir.join("none").to_string_lossy())), Some(t));
    assert!(fresh.contains("no script finished yet, 300s after it started"), "a worker with no script yet: {fresh}");
    save_json(Path::new(&swarm_path()), &json!({"w1": w, "w2": with("leader", json!("other"))})).unwrap();
    let out = captured(|| print_ping(&json!({"ping": true, "session": "lead"})));
    assert!(out.contains("Your workers:") && out.contains("w1: ") && !out.contains("w2: ") && out.contains("60s each"), "a leader's @PING lists its own running workers: {out}");
    let gone = dead_pid();
    let line = swarm_pace_line(&with("pid", json!(gone)), Some(t));
    assert!(line.contains(&format!("ended (loop process {gone} stopped)")) && !line.contains("wait at least"), "a worker whose loop has exited is ended: {line}");

    let here = p.dir.join("project").to_string_lossy().into_owned();
    let other = p.dir.join("leader").to_string_lossy().into_owned();
    let send = |text: &str, id: &str| record_peer_message(&here, "w1", &other, "swarm", "lead", text, Some(id)).unwrap();
    let a = "Probed /README.md lines 1-20: title is \"My Project\" (a small tool). Task done, nothing left.";
    let b = "Probed /README.md lines 1-20; title is \"My Project\" (a small tool). Task complete, nothing left.";
    let (m1, d1) = send(a, "S-10");
    let (m2, d2) = send(b, "S-11");
    assert!(m1 == m2 && !d1 && d2, "the same report sent again, still unread, is queued once: {m1} {d1} {m2} {d2}");
    let (m3, d3) = send("Blocked: the build fails in scripts/x.py, need a decision", "S-12");
    assert!(m3 != m1 && !d3, "a different message is a new one");
    mark_peer_message_delivered(&[m1.clone()]);
    let (m4, d4) = send(a, "S-13");
    assert!(m4 != m1 && !d4, "once read, the same text sent again is new");
}

/// tests/session_tree_page_test.py
#[test]
fn session_tree_page() {
    if !alone("session_tree_page") {
        return;
    }
    let html = session_tree_html(&json!({}));
    assert!(!html.contains("&#9679; you"), "the old black 'you' root is gone");
    assert!(html.contains("<div class=\"node root\"><div class=\"goal\"><b>Goal</b>"), "the root is the goal card");
    assert!(html.contains("class=\"brand-home\"") && html.contains("src=\"session_tree_logo.png\"") && !html.contains("TERMINAL-ONLY"), "the logo sits in the header as a link");
    assert!(html.contains("' - Session tree'"), "the tab is titled '<project> - Session tree'");
    assert!(html.contains("function stale(n){return n.status=='idle'&&age(n)>STALE_S;}") && html.contains("st-chip") && html.contains(".node.stale{"), "an idle session past a day is stale");
    assert!(html.contains("stale:['stale (idle 1d+)'"), "a Stale filter sits under Has");

    let p = Place::project("tree page");
    let assets = p.dir.join("project").join("docs").join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    std::fs::write(assets.join("logo.png"), "logo").unwrap();
    write_session_tree(&json!({}));
    for f in ["session_tree.html", "session_tree_data.js", "session_tree_logo.png"] {
        assert!(Path::new(&sessions_path()).with_file_name(f).is_file(), "{f} is written beside the registry");
    }

    std::env::set_var("LLM_HARNESS_DESK_TEST_TAB", "1");
    let reg = json!({"alice": {"aim": "build the page", "last_active": now()}});
    let item = json!({"id": "123-abcdef", "session": "alice", "script": "x", "at": now()});
    save_json(Path::new(&desk_item_path(&item)), &item).unwrap();
    let line = "waits for your y in the desk tab: chat alice";
    let node = session_tree_data(&reg, None)["tree"][0].clone();
    assert!(node["status"] == "waiting" && node["now"] == line, "a session whose script waits in the desk tab is waiting: {node}");
    save_json(Path::new(&desk_result_path(&item)), &json!({"state": "ran", "at": now()})).unwrap();
    let node = session_tree_data(&reg, None)["tree"][0].clone();
    assert!(node["now"] != line, "once the user answered it, the card shows its own aim again: {node}");
}

/// tests/install_gone_checkpoint_test.py
#[test]
fn install_gone_checkpoint() {
    if !alone("install_gone_checkpoint") {
        return;
    }
    let p = Place::project("gone");
    let src = p.dir.join("project");
    let ws = src.to_string_lossy().into_owned();
    std::fs::write(src.join("a.txt"), "a\n").unwrap();
    git(&src, &["add", "a.txt"]);
    git(&src, &["commit", "-qm", "a"]);
    let base = git(&src, &["rev-parse", "HEAD"]);
    let record = |branch: &str| std::fs::write(trust_path(), json!({trust_key(): {"checkpoint": {"branch": branch, "base_sha": base}}}).to_string()).unwrap();
    record("trust/gone-1");
    assert_eq!(install_blocked(&ws), None, "a checkpoint whose branch is gone does not block the install");
    std::fs::write(src.join("a.txt"), "changed\n").unwrap();
    let why = install_blocked(&ws).unwrap_or_default();
    assert!(why.contains("1 file(s) changed"), "a gone branch with a file changed since still blocks it: {why}");
    git(&src, &["checkout", "-q", "--", "a.txt"]);
    git(&src, &["checkout", "-qb", "trust/live-1"]);
    git(&src, &["commit", "-q", "--allow-empty", "-m", "b"]);
    git(&src, &["checkout", "-q", "-"]);
    record("trust/live-1");
    let why = install_blocked(&ws).unwrap_or_default();
    assert!(why.contains("1 commit(s) on trust/live-1"), "a checkpoint whose branch holds commits still blocks it: {why}");

    assert_eq!(bash_keep_win_paths(r"cmd.exe /c .\run.cmd --install-only"), r"cmd.exe /c .\\run.cmd --install-only");
    let plain = r#"echo "C:\x" .\\y tests/z.py"#;
    assert_eq!(bash_keep_win_paths(plain), plain, "quoted, doubled and plain words are left alone");
}

/// The Windows half of tests/install_gone_checkpoint_test.py: Git Bash gets the paths whole, and a \$ stays a plain $
#[cfg(windows)]
#[test]
fn git_bash_keeps_paths() {
    let (args, extra) = crate::engine::r1::run::bash_run_args(r#"printf '%s|' .\run.cmd C:\Users\x\a.txt ..\up "a\$b" \$HOME"#);
    if args[0].is_empty() {
        return;
    }
    let o = Command::new(&args[0]).args(&args[1..]).envs(extra).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout), r".\run.cmd|C:\Users\x\a.txt|..\up|a$b|$HOME|");
}

/// tests/tree_sync_repeat_test.py: syncing a real file's branch of the real tree twice adds nothing the second time
#[test]
fn tree_sync_repeat() {
    if !alone("tree_sync_repeat") {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let lines = |p: &Path| std::fs::read_to_string(p).unwrap().replace("\r\n", "\n").split('\n').map(String::from).collect::<Vec<_>>();
    let tree = lines(&root.join("docs/trees/tree_master.txt"));
    let p = Place::new("tree", &[]);
    // Comment (constraint): the tree's format check wants its root line to name the folder it runs in
    let ws = p.dir.join(tree[1].trim().trim_start_matches('/').split(" (").next().unwrap());
    std::fs::create_dir_all(&ws).unwrap();
    std::env::set_current_dir(&ws).unwrap();
    for rel in ["rust/crates/harness-core/src/engine/r1/tree_sync.rs", "rust/crates/harness-core/src/engine/r2/desk.rs"] {
        let code = lines(&root.join(rel));
        let (m1, _, _, u1, e1) = tree_sync_branch(&tree, rel, &code, false, None);
        assert_eq!(e1, None, "a first sync of {rel} works");
        let (m2, a2, _, u2, e2) = tree_sync_branch(&m1, rel, &code, false, None);
        assert!(e2.is_none() && a2.is_empty() && u2.len() <= u1.len(), "a second sync right after adds nothing: {e2:?} {a2:?} {u2:?}");
        assert!(m2 == m1, "and leaves the tree as it was");
    }

    let name = ws.file_name().unwrap().to_string_lossy().into_owned();
    let start = vec![format!("# /{name}/docs/trees/tree_master.txt"), format!("/{name}")];
    let code: Vec<String> = ["def outer():", "    # Stage 1: Load the parts", "    def emit():", "        return 1", "    return emit()", "", "def other():", "    def emit():", "        return 2", "    return emit()"].map(String::from).to_vec();
    let (m1, _, _, _, e) = tree_sync_branch(&start, "a.py", &code, false, Some(&json!({"outer": "Builds the page"})));
    assert_eq!(e, None);
    let m1: Vec<String> = m1.iter().map(|l| if l.contains("# Stage 1: Load the parts") { l.replace("(L2-L5)", "(Reads them once)") } else { l.clone() }).collect();
    for (marker, desc) in [("outer()", "(Builds the page)"), ("# Stage 1: Load the parts", "(Reads them once)")] {
        let i = m1.iter().position(|l| l.contains(marker) && l.contains(desc)).unwrap_or_else(|| panic!("{marker} is described: {m1:#?}"));
        let mut dup = m1.clone();
        dup.insert(i, m1[i].replace(desc, "(L1-L2)").replace("\u{2514}", "\u{251c}"));
        let (m3, _, _, _, e3) = tree_sync_branch(&dup, "a.py", &code, true, None);
        let left: Vec<_> = m3.iter().filter(|l| l.contains(marker)).collect();
        assert!(e3.is_none() && left.iter().any(|l| l.contains(desc)) && !left.iter().any(|l| l.contains("(L1-L2)")), "a prune of a line-range copy keeps the described {marker}: {e3:?} {left:?}");
    }

    set_mode("git");
    let mut script = json!({"ops": [{"file": "CHANGELOG.md"}], "git": [{"kind": "commit", "paths": ["/a.py", "/CHANGELOG.md"], "after_edit": true, "msg": "fix: earlier verified work"}]});
    let out = captured(|| commit_order_warning(&mut script));
    assert!(out.contains("[COMMIT MOVED]") && !out.contains("REFUSED"), "a commit of earlier verified code after a changelog edit is moved: {out}");
    let mut script = json!({"ops": [{"file": "a.py"}], "git": [{"kind": "commit", "paths": ["/a.py"], "after_edit": true, "msg": "fix: unchecked"}]});
    let out = captured(|| commit_order_warning(&mut script));
    assert!(out.contains("[COMMIT REFUSED]") && out.contains("(/a.py)"), "code edited in the same script with no check is refused, and named: {out}");
}

/// One inbox wait of session alice, whose registry and messages are as given. -> (seconds it took, what it printed)
fn inbox(sessions: Value, msgs: Value, secs: f64) -> (f64, String) {
    save_json(Path::new(&sessions_path()), &sessions).unwrap();
    save_json(Path::new(&messages_path()), &json!({"seq": 1, "msgs": msgs})).unwrap();
    let t = Instant::now();
    let out = captured(|| wait_inbox("alice", secs));
    (t.elapsed().as_secs_f64(), out)
}

/// tests/inbox_wake_test.py: a wait of its own that is met wakes the chat, and one listener is enough
#[test]
fn inbox_wake_met() {
    if !alone("inbox_wake_met") {
        return;
    }
    let _p = Place::project("inbox met");
    let reg = json!({"alice": {"waiting_msg": {"mids": ["M-001"], "targets": ["bob"], "target_state": "completed", "session": "alice", "started_at": 1, "rules": {"M-001": "ack"}, "correlated": []}}, "bob": {}});
    let msg = |state: &str| json!([{"id": "M-001", "from": "alice", "time": 1, "text": "x", "receipts": {"bob": {"state": state}}}]);
    let (took, out) = inbox(reg.clone(), msg("queued"), 3.0);
    assert!(took >= 2.8 && out.contains("no message for alice"), "while the wait is not met it keeps listening: {took} {out}");
    let (took, out) = inbox(reg.clone(), msg("completed"), 30.0);
    assert!(took < 5.0 && out.contains("the wait on M-001 is met"), "a receipt reaching the wait's state ends it: {took} {out}");
    let kept = inbox_woke_take("alice");
    assert!(kept.contains("the wait on M-001 is met") && inbox_woke_take("alice").is_empty(), "why it woke is kept for the next run, and given once: {kept}");
    let mut other = sleeper(30);
    save_json(Path::new(&inbox_listener_path("alice")), &json!({"at": now(), "pid": other.id()})).unwrap();
    let (took, out) = inbox(reg, msg("completed"), 20.0);
    let _ = other.kill();
    let _ = other.wait();
    assert!(took < 3.0 && out.contains("already runs"), "a second listener ends at once while one runs: {took} {out}");
    assert!(inbox_woke_take("alice").is_empty(), "and keeps no wake reason of its own");
}

/// tests/inbox_wake_test.py: a registry read as empty (during another chat's replace) does not end the wait
#[test]
fn inbox_wake_empty_registry() {
    if !alone("inbox_wake_empty_registry") {
        return;
    }
    let _p = Place::project("inbox empty");
    let (took, out) = inbox(json!({}), json!([]), 12.0);
    assert!(took >= 11.5 && !out.contains("has ended"), "{took} {out}");
}

/// tests/inbox_wake_test.py: a session really gone from the registry ends the wait, on the second check
#[test]
fn inbox_wake_session_gone() {
    if !alone("inbox_wake_session_gone") {
        return;
    }
    let _p = Place::project("inbox gone");
    let (took, out) = inbox(json!({"bob": {}}), json!([]), 40.0);
    assert!(took < 16.0 && out.contains("has ended"), "{took} {out}");
}

/// tests/inbox_wake_test.py: a desk run of this chat's script ends the wait only when it lands during it
#[test]
fn inbox_wake_desk_run() {
    if !alone("inbox_wake_desk_run") {
        return;
    }
    let _p = Place::project("inbox desk");
    let done = |id: &str| Path::new(&desk_dir()).join(format!("{}.{id}.done.json", desk_name("alice")));
    save_json(&done("111-aaa"), &json!({"state": "ran", "at": now() - 100.0, "output": ["x"]})).unwrap();
    let (took, out) = inbox(json!({"alice": {}}), json!([]), 4.0);
    assert!(took >= 3.8 && !out.contains("at the desk"), "a desk run from before the wait does not end it: {took} {out}");
    let late = done("222-bbb");
    let land = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(1));
        save_json(&late, &json!({"state": "ran", "at": now(), "output": ["x"]})).unwrap();
    });
    let (took, out) = inbox(json!({"alice": {}}), json!([]), 30.0);
    land.join().unwrap();
    assert!(took < 6.0 && out.contains("222-bbb"), "one landing during the wait ends it: {took} {out}");
}
