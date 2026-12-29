// /llm_harness/rust/crates/harness-git/src/shared_state.rs
//! The Python harness's shared state in `.git/llm_harness`: its `state.lock` and the
//! `sessions.json` format, so both harnesses see one set of sessions while they run side by side.

use crate::scope::{default_roles, ScopeClaim, SessionRecord, SessionRegistry};
use harness_core::hunk::write_atomic;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{self, OpenOptions, TryLockError};
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

/// How long a run waits for another harness run's state update (Python's LOCK_WAIT_S).
pub const LOCK_WAIT: Duration = Duration::from_secs(30);

/// Scope conflict notices have no place in Python's sessions.json (every top-level key there is a session).
pub const CONFLICTS_FILE: &str = "scope_conflicts.json";

/// Whether `path` is the Python harness's registry (`sessions.json`) rather than the old Rust-only `sessions_rs.json`.
pub fn is_python_sessions(path: &Path) -> bool {
    path.file_name().map(|n| n == "sessions.json").unwrap_or(false)
}

/// Run `f` holding `<dir>/state.lock`, the lock every Python harness run takes around its state updates.
// Comment (invariant): Python locks the file with flock (msvcrt.locking on byte 0 on Windows) and never deletes it; std's File::lock is flock on Unix and LockFileEx from offset 0 on Windows, so the two harnesses exclude each other (the Windows overlap is not yet checked on a real machine)
pub fn with_state_lock<T>(dir: &Path, wait: Duration, f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    harness_core::storage::make_dirs(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let path = dir.join("state.lock");
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    let deadline = Instant::now() + wait;
    loop {
        match file.try_lock() {
            Ok(()) => break,
            Err(TryLockError::WouldBlock) => {
                if Instant::now() >= deadline {
                    return Err(format!(
                        "another harness run held {} for over {}s, so nothing was written",
                        path.display(),
                        wait.as_secs_f32()
                    ));
                }
                sleep(Duration::from_millis(10));
            }
            Err(TryLockError::Error(e)) => return Err(format!("cannot lock {}: {e}", path.display())),
        }
    }
    let out = f();
    let _ = file.unlock();
    out
}

/// Read a JSON object; `Ok(None)` when the file is missing or empty.
// Comment (constraint): on Windows a reader's open is refused for a moment while the other harness replaces the file, so a failed read is tried again a few times, as Python's load_json does
pub fn read_object(path: &Path) -> Result<Option<Map<String, Value>>, String> {
    let mut last = String::new();
    for attempt in 0..6u64 {
        match fs::read_to_string(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => last = format!("cannot read {}: {e}", path.display()),
            Ok(raw) if raw.trim().is_empty() => return Ok(None),
            Ok(raw) => match serde_json::from_str::<Value>(&raw) {
                Ok(Value::Object(m)) => return Ok(Some(m)),
                Ok(_) => return Err(format!("{} is not a JSON object", path.display())),
                Err(e) => last = format!("{} is not valid JSON: {e}", path.display()),
            },
        }
        sleep(Duration::from_millis(10 * (attempt + 1)));
    }
    Err(last)
}

/// The text Python's `json.dump(obj, f, ensure_ascii=True, indent=1)` writes for `v`
/// (keys in serde_json's sorted order, which Python reads the same).
pub fn to_python_json(v: &Value) -> Result<String, String> {
    let mut buf = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, serde_json::ser::PrettyFormatter::with_indent(b" "));
    v.serialize(&mut ser).map_err(|e| format!("serialize failed: {e}"))?;
    let text = String::from_utf8(buf).map_err(|e| e.to_string())?;
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        // Comment (invariant): non-ASCII only occurs inside JSON strings, so escaping it here is safe; Python's ensure_ascii also escapes DEL (0x7f), which serde_json leaves raw
        if ch.is_ascii() && ch != '\u{7f}' {
            out.push(ch);
        } else {
            let mut units = [0u16; 2];
            for u in ch.encode_utf16(&mut units) {
                let _ = write!(out, "\\u{u:04x}");
            }
        }
    }
    Ok(out)
}

fn strings(v: Option<&Value>) -> Option<Vec<String>> {
    v.and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
}

/// Python's session_roles for an explicit role list: lower case, legacy `guide` is `advisor`, legacy `qa` is `advisor` + `worker`.
pub fn normalize_roles(list: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for x in list {
        let k = x.trim().to_ascii_lowercase();
        let parts: Vec<&str> = match k.as_str() {
            "guide" => vec!["advisor"],
            "qa" => vec!["advisor", "worker"],
            "" => vec![],
            other => vec![other],
        };
        for p in parts {
            if !out.iter().any(|o| o == p) {
                out.push(p.to_string());
            }
        }
    }
    if out.is_empty() {
        out.push("worker".to_string());
    }
    out
}

/// A Python session entry as a Rust session record.
// Comment (decision): a session with no explicit role reads as [worker, advisor], Python's default; Python narrows it to [worker] when an explicit advisor owns its territory, which this view does not repeat
pub fn record_from_python(o: &Map<String, Value>) -> SessionRecord {
    let roles = match strings(o.get("roles")) {
        Some(list) if !list.is_empty() => normalize_roles(&list),
        _ => match o.get("role").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
            Some(r) => normalize_roles(&[r.to_string()]),
            None => default_roles(),
        },
    };
    let scope = match o.get("scope") {
        Some(Value::Object(s)) => Some(ScopeClaim {
            aim: s.get("aim").and_then(Value::as_str).unwrap_or("").to_string(),
            paths: strings(s.get("paths")).unwrap_or_default(),
        }),
        _ => None,
    };
    SessionRecord {
        aim: o.get("aim").and_then(Value::as_str).unwrap_or("").to_string(),
        roles,
        lens: o.get("lens").and_then(Value::as_str).map(str::to_string),
        worker_limit: strings(o.get("worker_limit")),
        scope,
        dirty_files: strings(o.get("dirty_files")).unwrap_or_default(),
    }
}

/// Write into a Python session entry only the fields `rec` changed since `old` (every field when `old` is None),
/// so the many fields only Python keeps (last_active, used, rules_seen, link, waits) stay as they are.
// Comment (decision): roles are written only when they changed, because Python treats a session that has explicit roles differently from one on the default (advisor territory and the default narrowing)
pub fn record_into_python(o: &mut Map<String, Value>, rec: &SessionRecord, old: Option<&SessionRecord>) {
    if old.map_or(true, |r| r.aim != rec.aim) {
        o.insert("aim".into(), Value::String(rec.aim.clone()));
    }
    if old.map_or(rec.roles != default_roles(), |r| r.roles != rec.roles) {
        o.insert("roles".into(), json!(rec.roles));
    }
    if old.map_or(rec.lens.is_some(), |r| r.lens != rec.lens) {
        match &rec.lens {
            Some(l) => {
                o.insert("lens".into(), json!(l));
            }
            None => {
                o.remove("lens");
            }
        }
    }
    if old.map_or(rec.worker_limit.is_some(), |r| r.worker_limit != rec.worker_limit) {
        match &rec.worker_limit {
            Some(w) => {
                o.insert("worker_limit".into(), json!(w));
            }
            None => {
                o.remove("worker_limit");
            }
        }
    }
    if old.map_or(true, |r| r.scope != rec.scope) {
        match &rec.scope {
            Some(c) => {
                let mut s = match o.remove("scope") {
                    Some(Value::Object(m)) => m,
                    _ => Map::new(),
                };
                s.insert("aim".into(), json!(c.aim));
                s.insert("paths".into(), json!(c.paths));
                o.insert("scope".into(), Value::Object(s));
            }
            None => {
                o.insert("scope".into(), Value::Null);
            }
        }
    }
    if old.map_or(!rec.dirty_files.is_empty(), |r| r.dirty_files != rec.dirty_files) {
        if rec.dirty_files.is_empty() {
            o.remove("dirty_files");
        } else {
            o.insert("dirty_files".into(), json!(rec.dirty_files));
        }
    }
}

/// Load the Python registry at `path` as a SessionRegistry that remembers what it read.
pub fn load_registry(path: &Path) -> SessionRegistry {
    let mut reg = SessionRegistry::default();
    if let Ok(Some(doc)) = read_object(path) {
        for (name, v) in &doc {
            if let Value::Object(o) = v {
                reg.sessions.insert(name.clone(), record_from_python(o));
            }
        }
    }
    let side = path.parent().unwrap_or(Path::new(".")).join(CONFLICTS_FILE);
    reg.conflicts = fs::read_to_string(side)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    reg.loaded = Some(reg.sessions.clone());
    reg
}

/// Save `reg` into the Python registry at `path` under the state lock: the file is read again there, and only the
/// sessions and fields this run changed are written, so Python's own updates since the load are kept.
// Comment (invariant): a registry file that does not parse is never overwritten; writing an empty or partial registry over it would drop every live session (Python's save_json had that failure once)
pub fn save_registry(reg: &SessionRegistry, path: &Path) -> Result<(), String> {
    let dir = path.parent().unwrap_or(Path::new(".")).to_path_buf();
    with_state_lock(&dir, LOCK_WAIT, || {
        let mut doc = read_object(path)?.unwrap_or_default();
        let none = BTreeMap::new();
        let before = reg.loaded.as_ref().unwrap_or(&none);
        for name in before.keys() {
            if !reg.sessions.contains_key(name) {
                doc.remove(name);
            }
        }
        for (name, rec) in &reg.sessions {
            let old = before.get(name);
            if old == Some(rec) {
                continue;
            }
            let existed = doc.get(name).map(Value::is_object).unwrap_or(false);
            let slot = doc.entry(name.clone()).or_insert_with(|| Value::Object(Map::new()));
            if !slot.is_object() {
                *slot = Value::Object(Map::new());
            }
            if let Value::Object(o) = slot {
                record_into_python(o, rec, if existed { old } else { None });
            }
        }
        write_atomic(path, to_python_json(&Value::Object(doc))?.as_bytes())?;
        let side = dir.join(CONFLICTS_FILE);
        if !reg.conflicts.is_empty() || side.exists() {
            let text = serde_json::to_string_pretty(&reg.conflicts).map_err(|e| e.to_string())?;
            write_atomic(&side, text.as_bytes())?;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("harness_shared_{}_{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    const PY_DOC: &str = r#"{
 "alpha": {
  "aim": "caf\u00e9 work",
  "last_active": 1795371510.2971392,
  "used": [
   "@FILE"
  ],
  "scope": null,
  "rules_seen": {
   "[L1-Scope]": "de181a091157"
  }
 },
 "beta": {
  "aim": "review",
  "role": "guide",
  "scope": {
   "aim": "docs",
   "paths": [
    "docs/a.md"
   ],
   "since": 5
  }
 }
}"#;

    fn raw(path: &Path) -> Value {
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn reads_python_sessions_and_writes_back_only_what_changed() {
        let d = tmp("roundtrip");
        let p = d.join("sessions.json");
        fs::write(&p, PY_DOC).unwrap();
        let mut reg = SessionRegistry::load(&p);
        assert_eq!(reg.sessions["alpha"].aim, "caf\u{e9} work");
        assert_eq!(reg.sessions["alpha"].roles, vec!["worker", "advisor"]);
        assert_eq!(reg.sessions["beta"].roles, vec!["advisor"]);
        assert_eq!(reg.sessions["beta"].scope.as_ref().unwrap().paths, vec!["docs/a.md"]);

        reg.claim_scope("alpha", "code", &["/src/x.rs".into()]).unwrap();
        reg.save(&p).unwrap();

        let text = fs::read_to_string(&p).unwrap();
        assert!(text.is_ascii() && text.contains("caf\\u00e9") && text.starts_with("{\n \"alpha\""));
        let v = raw(&p);
        assert_eq!(v["alpha"]["last_active"], json!(1795371510.2971392));
        assert_eq!(v["alpha"]["rules_seen"]["[L1-Scope]"], json!("de181a091157"));
        assert_eq!(v["alpha"]["scope"]["paths"], json!(["src/x.rs"]));
        assert!(v["alpha"].get("roles").is_none(), "an unchanged default role set must stay implicit");
        assert_eq!(v["beta"], raw_beta());
    }

    // Comment (invariant): SessionRecord knows only aim, roles, lens, worker_limit, scope and dirty_files; a save writes those into the entry read again from disk, so the engine's role and name fields (job, jobs, duty, aliases, rename, mail_to) must come through untouched
    #[test]
    fn a_save_keeps_the_fields_session_record_does_not_know() {
        let d = tmp("unknown_fields");
        let p = d.join("sessions.json");
        let extra = json!({
            "job": "qa", "jobs": [{"role": "developer", "owes": "x", "state": "working"}], "duty": {"state": "working"},
            "aliases": ["old-name"], "rename": {"to": "ui-qa", "why": "w", "at": 1.5}, "mail_to": "D:/w", "area": "ui"
        });
        let mut gamma = extra.clone();
        gamma["aim"] = json!("g");
        gamma["scope"] = Value::Null;
        let mut doc: Value = serde_json::from_str(PY_DOC).unwrap();
        doc["gamma"] = gamma;
        fs::write(&p, serde_json::to_string(&doc).unwrap()).unwrap();
        let mut reg = SessionRegistry::load(&p);
        reg.claim_scope("gamma", "code", &["/src/g.rs".into()]).unwrap();
        reg.claim_scope("alpha", "code", &["/src/a.rs".into()]).unwrap();
        reg.save(&p).unwrap();
        let v = raw(&p);
        for (k, want) in extra.as_object().unwrap() {
            assert_eq!(&v["gamma"][k], want, "{k} was lost or changed by the save");
        }
        assert_eq!(v["gamma"]["scope"]["paths"], json!(["src/g.rs"]));
        assert_eq!(v["beta"], raw_beta());
    }

    fn raw_beta() -> Value {
        let v: Value = serde_json::from_str(PY_DOC).unwrap();
        v["beta"].clone()
    }

    #[test]
    fn keeps_what_python_wrote_after_the_load_and_removes_ended_sessions() {
        let d = tmp("concurrent");
        let p = d.join("sessions.json");
        fs::write(&p, PY_DOC).unwrap();
        let mut reg = SessionRegistry::load(&p);

        let mut v: Value = serde_json::from_str(PY_DOC).unwrap();
        v["alpha"]["idle_runs"] = json!(3);
        v["gamma"] = json!({"aim": "new python chat", "scope": null});
        fs::write(&p, v.to_string()).unwrap();

        reg.release_scope("beta");
        reg.sessions.remove("alpha");
        reg.save(&p).unwrap();
        let out = raw(&p);
        assert!(out.get("alpha").is_none());
        assert_eq!(out["gamma"]["aim"], json!("new python chat"));
        assert_eq!(out["beta"]["scope"], Value::Null);
        assert_eq!(out["beta"]["role"], json!("guide"));
    }

    #[test]
    fn never_overwrites_a_registry_that_does_not_parse() {
        let d = tmp("corrupt");
        let p = d.join("sessions.json");
        fs::write(&p, PY_DOC).unwrap();
        let mut reg = SessionRegistry::load(&p);
        fs::write(&p, "{\"alpha\": ").unwrap();
        reg.claim_scope("alpha", "code", &["/src/x.rs".into()]).unwrap();
        assert!(reg.save(&p).is_err());
        assert_eq!(fs::read_to_string(&p).unwrap(), "{\"alpha\": ");
    }

    #[test]
    fn the_old_rust_only_file_keeps_its_own_format() {
        let d = tmp("legacy");
        let p = d.join("sessions_rs.json");
        let mut reg = SessionRegistry::default();
        reg.claim_scope("w1", "edit", &["/a.rs".into()]).unwrap();
        reg.save(&p).unwrap();
        assert!(raw(&p).get("sessions").is_some());
        assert!(SessionRegistry::load(&p).owns_path("w1", "/a.rs"));
    }

    #[test]
    fn gives_up_on_a_state_lock_another_run_holds() {
        let d = tmp("lock");
        let held = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(d.join("state.lock")).unwrap();
        held.lock().unwrap();
        let err = with_state_lock(&d, Duration::from_millis(50), || Ok(())).unwrap_err();
        assert!(err.contains("state.lock"));
        held.unlock().unwrap();
        assert_eq!(with_state_lock(&d, Duration::from_millis(50), || Ok(7)).unwrap(), 7);
    }

    #[test]
    fn writes_the_same_text_as_python_json_dump() {
        let v: Value = serde_json::from_str(
            r#"{"a": [1, 2.5, 1795371510.2971392, -3], "b": {"x": "caf\u00e9 \ud83d\ude00 tab\t nl\n del\u007f q\"", "e": [], "o": {}}, "c": null, "d": true}"#,
        )
        .unwrap();
        let ours = to_python_json(&v).unwrap();
        assert!(ours.is_ascii());
        let script = "import json,sys; sys.stdout.write(json.dumps(json.load(sys.stdin), ensure_ascii=True, indent=1))";
        let Ok(mut child) = Command::new("python3").args(["-c", script]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn() else {
            eprintln!("python3 not found: the format cross-check was skipped");
            return;
        };
        child.stdin.take().unwrap().write_all(serde_json::to_string(&v).unwrap().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        // Comment (workaround): Windows Python text-mode stdout translates \n to \r\n while to_python_json emits LF
        assert_eq!(String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"), ours);
    }
}
