// /llm_harness/rust/crates/harness-mcp/tests/guard.rs
//! The run guards of run.rs: refused names, the per-run lock (also across a process that dies) and reads and writes that stay in the run.

use harness_mcp::Run;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

static COUNTER: AtomicU64 = AtomicU64::new(0);
const HOLD: &str = "HARNESS_MCP_GUARD_HOLD";

fn base(label: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("harness-mcp-guard-{label}-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_at(dir: &Path) -> Run {
    let r = Run { id: "run-1".into(), root: dir.join("workspace"), state: dir.join("state") };
    fs::create_dir_all(&r.root).unwrap();
    fs::create_dir_all(&r.state).unwrap();
    r
}

fn new_run(label: &str) -> Run {
    run_at(&base(label).join("run-1"))
}

#[test]
fn names_windows_can_not_hold_are_refused_on_every_system() {
    let r = new_run("names");
    for name in ["CON", "con.txt", "dir/NUL", "aux.tar.gz", "COM1", "lpt9.log", "a:b", "c:/x", "file.txt:stream", "x/y.", "y ", "dir./a", "dir /a"] {
        assert!(r.resolve(name).is_err(), "{name:?} should be refused");
        assert!(r.write_file(name, b"x").is_err(), "{name:?} should not be written");
    }
    for name in ["a.txt", "dir/sub/file.rs", "CONFIG.txt", "com10.txt", "COM0", "console.log", ".hidden", "a b.txt", "./a.txt"] {
        assert!(r.resolve(name).is_ok(), "{name:?} should pass");
    }
}

#[test]
fn a_lock_excludes_other_holders_until_it_is_dropped() {
    let r = new_run("lock");
    let held = r.try_lock("edits").unwrap().expect("free at first");
    assert!(r.try_lock("edits").unwrap().is_none(), "another holder in the same process is kept out");
    assert!(r.try_lock("other").unwrap().is_some(), "another name is free");
    assert!(new_run("lock-b").try_lock("edits").unwrap().is_some(), "another run is free");
    // Comment (decision): exclusion is proven with flags, not with a measured wait: a waiter thread that starts late on a busy PC measured less than 150ms on the owner's Windows machine although the lock kept it out
    let inside = Arc::new(AtomicBool::new(true));
    let got_in = Arc::new(AtomicBool::new(false));
    let (rc, inside_w, got_w) = (r.clone(), inside.clone(), got_in.clone());
    let waiter = thread::spawn(move || {
        let _held = rc.lock("edits").unwrap();
        got_w.store(true, Ordering::SeqCst);
        !inside_w.load(Ordering::SeqCst)
    });
    thread::sleep(Duration::from_millis(200));
    assert!(!got_in.load(Ordering::SeqCst), "the waiter got the lock while it was held");
    inside.store(false, Ordering::SeqCst);
    drop(held);
    assert!(waiter.join().unwrap(), "the waiter got in before the first holder let go");
    for name in ["", "../x", "a/b", "a b", "CON"] {
        assert!(r.try_lock(name).is_err(), "{name:?}");
    }
}

// Comment: not a test on its own; a_lock_is_freed_when_its_process_dies runs this binary again with HOLD set, to hold the lock in a second process
#[test]
fn helper_holds_the_lock_until_killed() {
    let Ok(dir) = std::env::var(HOLD) else { return };
    let r = run_at(Path::new(&dir));
    let _held = r.try_lock("edits").unwrap().expect("free for the helper");
    fs::write(Path::new(&dir).join("ready"), "").unwrap();
    thread::sleep(Duration::from_secs(60));
}

#[test]
fn a_lock_is_freed_when_its_process_dies() {
    let dir = base("dies").join("run-1");
    let r = run_at(&dir);
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["helper_holds_the_lock_until_killed", "--exact", "--nocapture", "--test-threads=1"])
        .env(HOLD, &dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while !dir.join("ready").exists() {
        assert!(start.elapsed() < Duration::from_secs(30), "the helper never took the lock");
        thread::sleep(Duration::from_millis(20));
    }
    assert!(r.try_lock("edits").unwrap().is_none(), "held by the other process");
    child.kill().unwrap();
    child.wait().unwrap();
    let start = Instant::now();
    while r.try_lock("edits").unwrap().is_none() {
        assert!(start.elapsed() < Duration::from_secs(5), "not freed when the process died");
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn files_are_read_and_written_inside_the_run() {
    let r = new_run("rw");
    assert_eq!(r.read_file("a/b/c.txt").unwrap(), None, "no such file");
    r.write_file("a/b/c.txt", b"one").unwrap();
    assert_eq!(r.read_file("a/b/c.txt").unwrap().as_deref(), Some(&b"one"[..]));
    r.write_file("a/b/c.txt", b"two, longer").unwrap();
    r.write_file("a/b/c.txt", b"3").unwrap();
    assert_eq!(fs::read(r.root.join("a/b/c.txt")).unwrap(), b"3", "a shorter write leaves no old tail");
    assert!(r.remove_file("a/b/c.txt").unwrap());
    assert!(!r.remove_file("a/b/c.txt").unwrap());
    assert!(r.write_file("../state/x", b"x").is_err());
    assert!(r.read_file("a").is_err(), "a folder is not a file");
    assert!(r.write_file("a", b"x").is_err());
}

#[cfg(unix)]
#[test]
fn links_out_of_the_run_are_never_followed() {
    use std::os::unix::fs::symlink;
    let dir = base("links");
    let r = run_at(&dir.join("run-1"));
    let outside = dir.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.txt"), "secret").unwrap();
    symlink(&outside, r.root.join("out")).unwrap();
    symlink(outside.join("secret.txt"), r.root.join("s.txt")).unwrap();
    fs::write(r.root.join("inside.txt"), "inside").unwrap();
    symlink("inside.txt", r.root.join("in.txt")).unwrap();

    assert!(r.read_file("s.txt").is_err());
    assert!(r.read_file("out/secret.txt").is_err());
    assert!(r.write_file("out/new.txt", b"x").is_err());
    assert!(r.write_file("s.txt", b"x").is_err());
    assert!(r.write_file("out/deeper/new.txt", b"x").is_err());
    assert_eq!(fs::read_to_string(outside.join("secret.txt")).unwrap(), "secret");
    assert!(!outside.join("new.txt").exists() && !outside.join("deeper").exists());

    assert!(r.remove_file("out/secret.txt").is_err(), "a parent that links out is refused");
    let _ = r.remove_file("s.txt");
    assert_eq!(fs::read_to_string(outside.join("secret.txt")).unwrap(), "secret", "removing never reaches outside the run");
    assert_eq!(r.read_file("in.txt").unwrap().as_deref(), Some(&b"inside"[..]), "a link inside the run is followed");
    r.write_file("in.txt", b"via link").unwrap();
    assert_eq!(fs::read_to_string(r.root.join("inside.txt")).unwrap(), "via link");
}
