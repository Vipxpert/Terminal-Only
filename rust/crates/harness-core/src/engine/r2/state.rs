// /llm_harness/rust/crates/harness-core/src/engine/r2/state.rs
// harness.py 6772-6990: saved runs, cross-process locks, script numbers, the state file, live processes and in-flight scripts.

use super::pyutil::*;
use super::stubs::*;
use super::treepage::flush_session_tree;
use super::{LOCK_DEPTH, TREE_PENDING};
use crate::engine::common::*;
use serde_json::{json, Value};
use std::fs::{File, OpenOptions};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::{Duration, Instant};

// Comment (decision): owner 2026-12-27: the context view reads what a chat was given from these, and a long chat runs well over 50 scripts before it is compacted
pub const RUNS_KEEP: usize = 200;

fn harness_dir() -> String {
    crate::engine::r2::pyutil::g(&HARNESS_DIR)
}

fn state_path() -> String {
    crate::engine::r2::pyutil::g(&STATE_PATH)
}

/// Python's atexit registry: functions run last-registered first by atexit_run, which main calls before it exits.
pub static ATEXIT: Mutex<Vec<Box<dyn FnOnce() + Send>>> = Mutex::new(Vec::new());

pub fn atexit_register(f: Box<dyn FnOnce() + Send>) {
    ATEXIT.lock().unwrap().push(f);
}

pub fn atexit_run() {
    loop {
        let f = ATEXIT.lock().unwrap().pop();
        match f {
            Some(f) => f(),
            None => break,
        }
    }
}

/// Fingerprint of a payload that ignores trailing spaces and blank edges, so a re-pasted script matches its first run.
pub fn payload_key(txt: &str) -> String {
    let lines: Vec<&str> = txt.trim().split('\n').map(|l| l.trim_end()).collect();
    sha1_hex(lines.join("\n").as_bytes())
}

pub fn runs_dir() -> String {
    join(&[&harness_dir(), "runs"])
}

pub const LOCK_WAIT_S: f64 = 30.0;
pub const LOCK_LOG_S: f64 = 0.25;

pub fn lock_times_path() -> String {
    join(&[&home_dir(), "lock_times.log"])
}

/// After a lock is released: a line in the harness home's lock_times.log when the wait for it or the hold of it took LOCK_LOG_S or more.
pub fn lock_time_note(path: &str, by: &str, wait: f64, hold: f64) {
    if wait < LOCK_LOG_S && hold < LOCK_LOG_S {
        return;
    }
    let p = lock_times_path();
    makedirs(&dirname(&p));
    if let Ok(m) = std::fs::metadata(&p) {
        if m.is_file() && m.len() > 256 * 1024 {
            let _ = std::fs::rename(&p, format!("{p}.1"));
        }
    }
    use std::io::Write;
    if let Ok(mut f) = OpenOptions::new().append(true).create(true).open(&p) {
        let _ = write!(
            f,
            "{} {} wait={:.3}s hold={:.3}s by={} pid={}\n",
            strftime("%Y-%m-%d %H:%M:%S", &localtime(now())),
            basename(path),
            wait,
            hold,
            by,
            std::process::id()
        );
    }
}

/// Takes the system's lock on the open lock file, or fails at once when another process has it.
// Comment (workaround): Python locked byte 0 (msvcrt.locking / flock); std's File::try_lock locks the whole file (LockFileEx / flock), which overlaps that byte, so Python and Rust runs still exclude each other
pub fn _os_lock(f: &File) -> std::io::Result<()> {
    match f.try_lock() {
        Ok(()) => Ok(()),
        Err(std::fs::TryLockError::WouldBlock) => Err(std::io::Error::from(std::io::ErrorKind::WouldBlock)),
        Err(std::fs::TryLockError::Error(e)) => Err(e),
    }
}

pub fn _os_unlock(f: &File) {
    let _ = f.unlock();
}

/// Cross-process lock around shared state updates; held only for those updates, never while commands run.
pub fn state_lock(by: &str) -> Result<FileLock, String> {
    static MADE: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let shared = crate::engine::r2::pyutil::g(&SHARED_DIR);
    let folders = [harness_dir(), shared.clone()];
    // Comment (constraint): a run takes this lock about 20 times, and asking each time whether both folders are there was a tenth of all it asks a network drive; one removed since is made again by file_lock, or by the save that misses it
    if cfg!(test) || !folders.iter().all(|f| MADE.lock().unwrap().contains(f)) {
        for f in &folders {
            makedirs(f);
        }
        MADE.lock().unwrap().extend(folders);
    }
    file_lock(&join(&[&shared, "state.lock"]), by)
}

/// Cross-process lock around trust.json in the harness home, which every project on this machine shares.
pub fn home_lock(by: &str) -> Result<FileLock, String> {
    makedirs(&home_dir());
    file_lock(&join(&[&home_dir(), "trust.lock"]), by)
}

/// A held file_lock; dropping it releases the lock (Python's contextmanager exit).
pub struct FileLock {
    file: Option<File>,
    path: String,
    by: String,
    t0: Instant,
    t1: Instant,
}

impl Drop for FileLock {
    fn drop(&mut self) {
        LOCK_DEPTH.fetch_sub(1, Ordering::SeqCst);
        if let Some(f) = self.file.take() {
            _os_unlock(&f);
        }
        lock_time_note(&self.path, &self.by, (self.t1 - self.t0).as_secs_f64(), self.t1.elapsed().as_secs_f64());
        if LOCK_DEPTH.load(Ordering::SeqCst) == 0 && TREE_PENDING.load(Ordering::SeqCst) {
            TREE_PENDING.store(false, Ordering::SeqCst);
            super::treepage::request_session_tree();
        }
    }
}

/// Cross-process lock at path, held only for a state update: the system's lock on a file that stays, so the system frees it when its holder dies. `by` is the caller's name (Python read it from the stack).
pub fn file_lock(path: &str, by: &str) -> Result<FileLock, String> {
    // Comment (decision): owner 2026-12-15, after ChatGPT checked Microsoft's docs: the old lock was a file created and deleted, and one older than 120s was taken as left behind and deleted, so a run paused that long (a suspended process, a slow disk) lost its lock while still writing and two runs changed the state at once; a lock the system holds has no such guess, and with no delete there is no Windows "delete pending" race either
    let busy = || format!("could not get the harness state lock at {} within {}s (another harness run holds it)", path, LOCK_WAIT_S as i64);
    let t0 = Instant::now();
    let deadline = now() + LOCK_WAIT_S;
    let mut fd: Option<File> = None;
    loop {
        if fd.is_none() {
            match OpenOptions::new().read(true).write(true).create(true).open(path) {
                Ok(f) => fd = Some(f),
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                    // Comment (decision): owner 2026-12-16: Antigravity's sandbox refused to create .git\llm_harness\state.lock, and after 30s the run said another harness run held the lock; a refused open is not a busy lock, so it says so at once
                    return Err(format!("the harness may not write its state folder {} ([Errno 13] Permission denied: {}): nothing ran. In an AI app's terminal sandbox (Antigravity), allow writing to that folder in its permissions; it is not another harness run", dirname(&abspath(path)), py_repr(path)));
                }
                Err(e) => {
                    if now() > deadline {
                        return Err(busy());
                    }
                    if e.kind() == std::io::ErrorKind::NotFound {
                        makedirs(&dirname(&abspath(path)));
                    }
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                }
            }
        }
        match _os_lock(fd.as_ref().unwrap()) {
            Ok(()) => break,
            Err(_) => {
                if now() > deadline {
                    return Err(busy());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
    let t1 = Instant::now();
    LOCK_DEPTH.fetch_add(1, Ordering::SeqCst);
    Ok(FileLock { file: fd, path: path.to_string(), by: by.to_string(), t0, t1 })
}

/// Give an unnumbered script the next free number, atomically across concurrent harness processes.
pub fn assign_number(p: &mut Value, state: &mut Value) -> Result<(), String> {
    super::treepage::session_tree_beside();
    {
        let _lock = state_lock("assign_number")?;
        let sp = state_path();
        let mut cur = load_json(Path::new(&sp), json!({}));
        let num = py_int(vget(&cur, "last_num")).max(py_int(vget(state, "last_num"))) + 1;
        let prefix = if truthy(vget(p, "id")) { vstr(&p["id"]) } else { "S".to_string() };
        let id = format!("{prefix}-{num}");
        p["num"] = json!(num);
        p["id"] = json!(id);
        cur["last_num"] = json!(num);
        cur["last_id"] = json!(id);
        let _ = save_json(Path::new(&sp), &cur);
    }
    state["last_num"] = p["num"].clone();
    state["last_id"] = p["id"].clone();
    Ok(())
}

/// Record a script's own number unless another process took it since this run started. -> claimed
pub fn claim_number(p: &Value, state: &mut Value) -> Result<bool, String> {
    {
        let _lock = state_lock("claim_number")?;
        let sp = state_path();
        let mut cur = load_json(Path::new(&sp), json!({}));
        if py_int(vget(p, "num")) <= py_int(vget(&cur, "last_num")) {
            return Ok(false);
        }
        cur["last_num"] = p["num"].clone();
        cur["last_id"] = p["id"].clone();
        let _ = save_json(Path::new(&sp), &cur);
    }
    state["last_num"] = p["num"].clone();
    state["last_id"] = p["id"].clone();
    Ok(true)
}

/// Write this run's state fields without rolling back numbers that other sessions took meanwhile.
pub fn save_state(state: &Value) -> Result<(), String> {
    let _lock = state_lock("save_state")?;
    let sp = state_path();
    let mut cur = load_json(Path::new(&sp), json!({}));
    for k in ["goal", "committed_through", "shell"] {
        if let Some(v) = state.get(k) {
            cur[k] = v.clone();
        }
    }
    if py_int(vget(state, "last_num")) >= py_int(vget(&cur, "last_num")) {
        cur["last_num"] = state["last_num"].clone();
        cur["last_id"] = state["last_id"].clone();
    }
    let _ = save_json(Path::new(&sp), &cur);
    Ok(())
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        pub fn GetExitCodeProcess(h: *mut c_void, code: *mut u32) -> i32;
        pub fn CloseHandle(h: *mut c_void) -> i32;
    }
}

#[cfg(unix)]
unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

/// Whether a process id still runs (a zombie, which a container's first process may never reap, counts as ended).
// Comment: harness.py defines pid_alive twice (6914 and 9444); Python binds the later one at import, so this is the 9444 definition
pub fn pid_alive(pid: i64) -> bool {
    if pid == 0 {
        return false;
    }
    // Comment (decision): this asked tasklist, a whole program per question; the worker windows ask every second for every worker, so 243 of them started in 12 s and the Windows service that answers them (WmiPrvSE) used 3 of 16 cores all day (measured on the owner's PC, 2026-12-30); the system call starts nothing
    #[cfg(windows)]
    {
        const QUERY_LIMITED: u32 = 0x1000;
        const STILL_ACTIVE: u32 = 259;
        const ACCESS_DENIED: i32 = 5;
        let Ok(id) = u32::try_from(pid) else { return false };
        unsafe {
            let h = win::OpenProcess(QUERY_LIMITED, 0, id);
            if h.is_null() {
                // Comment (constraint): a program of another user or outside a host's sandbox may not be opened, but it runs; an id nobody has gives another error
                return std::io::Error::last_os_error().raw_os_error() == Some(ACCESS_DENIED);
            }
            let mut code = 0u32;
            let known = win::GetExitCodeProcess(h, &mut code) != 0;
            win::CloseHandle(h);
            return !known || code == STILL_ACTIVE;
        }
    }
    #[cfg(unix)]
    {
        let r = unsafe { kill(pid as i32, 0) };
        if r != 0 {
            // ESRCH (3): ProcessLookupError; EPERM: PermissionError, it runs
            return std::io::Error::last_os_error().raw_os_error() != Some(3);
        }
        return match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
            Ok(s) => match s.rsplit_once(')').map(|(_, t)| t).unwrap_or(&s).split_whitespace().next() {
                Some(st) => st != "Z",
                None => true,
            },
            Err(_) => true,
        };
    }
    #[allow(unreachable_code)]
    true
}

pub fn inflight_path() -> String {
    join(&[&harness_dir(), "inflight.json"])
}

/// Drop this process's claim on a script fingerprint.
pub fn release_inflight(key: &str) {
    let Ok(_lock) = state_lock("release_inflight") else { return };
    let p = inflight_path();
    let mut cur = load_json(Path::new(&p), json!({}));
    let mine = py_int(vget(vget(&cur, key), "pid")) == std::process::id() as i64;
    if mine {
        if let Some(o) = cur.as_object_mut() {
            o.remove(key);
        }
        let _ = save_json(Path::new(&p), &cur);
    }
}

/// Register this process as running the script with this fingerprint. -> None when it was free, else the entry of the live run that holds it.
pub fn claim_inflight(key: &str, payload: Option<&str>) -> Result<Option<Value>, String> {
    {
        let _lock = state_lock("claim_inflight")?;
        let p = inflight_path();
        let loaded = load_json(Path::new(&p), json!({}));
        let mut cur = serde_json::Map::new();
        if let Some(o) = loaded.as_object() {
            for (k, v) in o {
                if pid_alive(py_int(vget(v, "pid"))) {
                    cur.insert(k.clone(), v.clone());
                }
            }
        }
        if let Some(held) = cur.get(key) {
            if truthy(held) && py_int(vget(held, "pid")) != std::process::id() as i64 {
                let held = held.clone();
                let _ = save_json(Path::new(&p), &Value::Object(cur));
                return Ok(Some(held));
            }
        }
        // Comment (decision): the swarm watcher shows a worker's script while it runs, so the owner sees work in progress rather than a silent window (2026-12-09)
        cur.insert(key.to_string(), json!({"pid": std::process::id(), "started": now(), "payload": cprefix(payload.unwrap_or(""), 4000)}));
        let _ = save_json(Path::new(&p), &Value::Object(cur));
    }
    let k = key.to_string();
    atexit_register(Box::new(move || release_inflight(&k)));
    Ok(None)
}

/// Saved run whose payload fingerprint matches, so an identical re-paste of an unnumbered script replays.
pub fn find_run_by_key(key: &str) -> Option<Value> {
    let rd = std::path::absolute(runs_dir()).ok()?;
    let cache = super::filecache::cache_path("run-keys", &rd.to_string_lossy());
    let known = if cfg!(test) { json!({}) } else { load_json(&cache, json!({})) };
    let (found, now_known) = run_by_key(&rd, key, &known);
    if !cfg!(test) && now_known != known {
        let _ = save_json_raw(&cache, &now_known);
    }
    found
}

/// The saved run in `dir` with this key, and each record's key and stamp for the next question; `known` is what the last one gave.
// Comment (constraint): every run asks this, and opening all 200 records with their whole output took about 4 s on an SSHFS drive before a run even had its number (2026-12-29). A record is opened again when its size or time changed, since a number can be saved twice
fn run_by_key(dir: &Path, key: &str, known: &Value) -> (Option<Value>, Value) {
    let mut now_known = serde_json::Map::new();
    let mut found = None;
    for ent in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = ent.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".json") || name.starts_with('.') || name.starts_with("side_") {
            continue;
        }
        let stamp = ent.metadata().ok().map(|m| format!("{} {}", m.len(), m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos()))).unwrap_or_default();
        let seen = vget(known, &name);
        let mut its_key = seen["key"].as_str().filter(|_| !stamp.is_empty() && seen["stamp"].as_str() == Some(stamp.as_str())).map(String::from);
        if its_key.is_none() || found.is_none() && its_key.as_deref() == Some(key) {
            let e = load_json(&ent.path(), Value::Null);
            // Comment (invariant): a record that could not be read is not noted, so the next run tries it again
            its_key = truthy(&e).then(|| vget(&e, "key").as_str().unwrap_or("").to_string());
            if found.is_none() && its_key.as_deref() == Some(key) {
                found = Some(e);
            }
        }
        if let Some(k) = its_key {
            now_known.insert(name, json!({"key": k, "stamp": stamp}));
        }
    }
    (found, Value::Object(now_known))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_key_ignores_trailing_space_and_blank_edges() {
        assert_eq!(payload_key("\n a  \nb\t\n\n"), payload_key("a\nb"));
        assert_ne!(payload_key("a\nb"), payload_key("a\nc"));
    }

    #[test]
    fn a_saved_run_is_found_by_its_key_and_only_new_or_changed_records_are_opened() {
        let d = std::env::temp_dir().join(format!("run_keys_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let put = |n: &str, k: &str, out: &str| std::fs::write(d.join(n), json!({"key": k, "output": out}).to_string()).unwrap();
        put("000001_S-1.json", "one", "first");
        put("000002_S-2.json", "two", "second");
        put("side_9.json", "side", "no");
        let (hit, known) = run_by_key(&d, "two", &json!({}));
        assert_eq!((hit.unwrap()["output"].as_str(), known.as_object().unwrap().len()), (Some("second"), 2));
        let mut told = known.clone();
        told["000001_S-1.json"]["key"] = json!("from the note");
        assert_eq!(run_by_key(&d, "three", &told).1["000001_S-1.json"]["key"], "from the note", "an unchanged record is not opened");
        assert!(run_by_key(&d, "side", &known).0.is_none());
        put("000001_S-1.json", "another", "saved again under its number");
        assert!(run_by_key(&d, "one", &known).0.is_none() && run_by_key(&d, "another", &known).0.is_some(), "a changed record is opened again");
        std::fs::remove_file(d.join("000002_S-2.json")).unwrap();
        let (gone, left) = run_by_key(&d, "two", &known);
        assert!(gone.is_none() && left.as_object().unwrap().len() == 1, "a deleted run is not found and not kept in mind");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn pid_alive_sees_self_and_rejects_zero() {
        assert!(pid_alive(std::process::id() as i64));
        assert!(!pid_alive(0));
        assert!(!pid_alive(-5));
        // Comment: the test program itself, asked only to list its tests, stands in for any program that ends on its own
        let mut child = std::process::Command::new(std::env::current_exe().unwrap()).arg("--list").stdout(std::process::Stdio::null()).spawn().unwrap();
        let id = child.id() as i64;
        child.wait().unwrap();
        drop(child);
        assert!(!pid_alive(id), "a program that has ended");
        let t0 = std::time::Instant::now();
        for _ in 0..500 {
            assert!(pid_alive(std::process::id() as i64));
        }
        assert!(t0.elapsed().as_secs() < 5, "500 questions took {:?}: does each one start a program?", t0.elapsed());
    }
}
