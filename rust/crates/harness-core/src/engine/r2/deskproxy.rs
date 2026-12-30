// /llm_harness/rust/crates/harness-core/src/engine/r2/deskproxy.rs
// harness.py 9906-10164: waiting on the desk, tab liveness and its beat, the Antigravity proxy (requests a sandboxed trusted chat sends to its desk tab), claims, hidden Windows Terminal processes, and a queued command item.

use super::desk::*;
use super::deskopen::desk_open;
use super::pyutil::*;
use super::state::*;
use super::stubs::*;
use crate::engine::common::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

fn sleep_s(s: f64) {
    std::thread::sleep(Duration::from_secs_f64(s));
}

fn obj_or_empty(v: Value) -> Value {
    if truthy(&v) { v } else { json!({}) }
}

/// Wait up to secs for the user's answer in the desk tab, extending while a claimed command runs; with ws, a tab the user closed while the item waits is opened again. -> the result or None.
pub fn desk_wait(item: &Value, secs: f64, ws: Option<&str>) -> Option<Value> {
    // Comment (decision): the owner closed the tab while a '@DESK --trust' waited in it (2026-12-13), and the item sat unseen until the chat sent it again; a tab closed while something waits for an answer now comes back within a few seconds
    let end = now() + secs;
    // Comment (decision): an approved install outlived the extra minute this gave, so the chat heard 'not answered yet' and told the user their y had done nothing (2026-12-22); a run that is going is waited for until it ends, an hour at most
    let claim_end = end + 3600.0;
    let mut look = now() + 2.0;
    loop {
        let r = load_json(Path::new(&desk_result_path(item)), Value::Null);
        if r.is_object() && truthy(vget(&r, "state")) {
            return Some(r);
        }
        let t = now();
        let session = vtext(vget(item, "session"));
        if let Some(ws) = ws.filter(|w| !w.is_empty()) {
            if !session.is_empty() && t >= look {
                look = t + 2.0;
                if !desk_tab_alive(&obj_or_empty(load_json(Path::new(&desk_tab_path(&session)), json!({})))) && !desk_claim_live(item, None) {
                    desk_open(&session, ws);
                }
            }
        }
        if t >= end {
            // Comment (decision): when the user pressed y near the 90s timeout and ssh was still finishing, desk_wait returned None and falsely reported 'not answered yet' (2026-12-11); keep waiting while its claim is live
            if t >= claim_end || !desk_claim_live(item, None) {
                return None;
            }
        }
        sleep_s(0.3);
    }
}

/// Whether a desk tab's record belongs to a tab that still runs: its process lives and, once it beats, its last beat is under 20 seconds old.
pub fn desk_tab_alive(rec: &Value) -> bool {
    // Comment (decision): after the owner closed every window, a chat's --trust opened no tab (2026-12-10): Windows reuses process ids, so a closed tab's id could name another program; a tab now beats every 5 seconds and a stale beat counts as closed
    if !truthy(vget(rec, "pid")) {
        return false;
    }
    let fresh_beat = has(rec, "beat") && now() - py_float(vget(rec, "beat")) < 20.0;
    // Comment (decision): inside Antigravity's Windows sandbox, tasklist cannot see host PIDs outside the sandbox, so pid_alive returns False even for a live desk tab (2026-12-16); a fresh <20s heartbeat proves the outside-sandbox tab is alive
    if !pid_alive(py_int(vget(rec, "pid"))) {
        return fresh_beat && std::env::var("LLM_HARNESS_AGENT").map(|v| v == "antigravity").unwrap_or(false) && !crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).any(|a| a == "--new-turn");
    }
    !has(rec, "beat") || fresh_beat
}

/// Set once this window has handed its tab to newly installed code and only waits for that to end.
pub static HANDED_OVER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether another process has taken this tab's record over after a restart, so this one's background work is done.
// Comment (decision): each install leaves the old code of a tab waiting for the new one, and its proxy loop went on asking four times a second whether the new process lives; nine such leftovers since the morning slowed the owner's whole PC (2026-12-30). Until the new code has the record, the old one goes on, so the tab never looks closed in between
fn taken_over(session: &str, handed_over: bool) -> bool {
    handed_over && of_another(&obj_or_empty(load_json(Path::new(&desk_tab_path(session)), json!({}))))
}

/// Whether a tab's record names a process, and not this one.
fn of_another(rec: &Value) -> bool {
    let pid = py_int(vget(rec, "pid"));
    pid != 0 && pid != std::process::id() as i64
}

/// Keep this tab's record beating every 5 seconds while it is the record's process.
pub fn desk_beat(session: String) {
    std::thread::spawn(move || {
        while !taken_over(&session, HANDED_OVER.load(std::sync::atomic::Ordering::Relaxed)) {
            sleep_s(5.0);
            desk_beat_once(&session);
        }
    });
}

/// Whether this Antigravity sandboxed trusted chat has a live outside-sandbox desk tab that can execute Docker @RUN and checkpoint @GIT_COMMIT for it.
pub fn desk_proxy_ready(session: Option<&str>) -> bool {
    let Some(s) = session.filter(|s| !s.is_empty()) else { return false };
    if !(std::env::var("LLM_HARNESS_AGENT").map(|v| v == "antigravity").unwrap_or(false) && agent_mode() && truthy(&TRUSTED.lock().unwrap()) && desk_available()) {
        return false;
    }
    desk_tab_alive(&obj_or_empty(load_json(Path::new(&desk_tab_path(s)), json!({}))))
}

fn urandom4_hex() -> String {
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    format!("{:08x}", h.finish() as u32)
}

/// Send one strictly-scoped trusted request (sandbox_run or git_commit) to the live outside-sandbox desk tab and wait for its result dict, or None on timeout.
pub fn desk_proxy_call(session: Option<&str>, payload: &Value, wait_secs: f64) -> Option<Value> {
    let dd = desk_dir();
    makedirs(&dd);
    let rid = format!("{}-{}", (now() * 1000.0) as i64, urandom4_hex());
    let base = format!("_proxy_{}_{}", desk_name(session.unwrap_or("")), rid);
    let req_p = join(&[&dd, &format!("{base}.req.json")]);
    let res_p = join(&[&dd, &format!("{base}.res.json")]);
    let mut body = payload.clone();
    body["session"] = json!(session);
    body["host_session_id"] = json!(host_session_id());
    body["ws"] = json!(std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default());
    let _ = save_json(Path::new(&req_p), &body);
    let deadline = now() + f64::max(10.0, if wait_secs != 0.0 { wait_secs } else { 180.0 });
    let mut result = None;
    while now() < deadline {
        if isfile(&res_p) {
            let res = load_json(Path::new(&res_p), Value::Null);
            if res.is_object() {
                let _ = std::fs::remove_file(&res_p);
                result = Some(res);
                break;
            }
        }
        sleep_s(0.15);
    }
    for p in [&req_p, &res_p] {
        if isfile(p) {
            let _ = std::fs::remove_file(p);
        }
    }
    result
}

/// subprocess.run(args, stdout=PIPE, stderr=STDOUT, timeout=secs): Ok(Some((rc, output))), Ok(None) on timeout.
// Comment (workaround): std cannot point stderr at the stdout pipe, so stderr is read apart and appended after stdout
fn run_merged_timeout(args: &[String], secs: f64) -> std::io::Result<Option<(i64, Vec<u8>)>> {
    run_merged_in(args, secs, None, None)
}

/// run_merged_timeout with a whole environment (env) and a working folder (cwd).
pub(crate) fn run_merged_in(args: &[String], secs: f64, env: Option<&HashMap<String, String>>, cwd: Option<&str>) -> std::io::Result<Option<(i64, Vec<u8>)>> {
    let mut c = Command::new(&args[0]);
    c.args(&args[1..]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(e) = env {
        c.env_clear().envs(e);
    }
    if let Some(d) = cwd {
        c.current_dir(d);
    }
    let mut child = c.spawn()?;
    let reader = |r: Option<Box<dyn Read + Send>>| std::thread::spawn(move || { let mut b = vec![]; if let Some(mut r) = r { let _ = r.read_to_end(&mut b); } b });
    let ho = reader(child.stdout.take().map(|x| Box::new(x) as Box<dyn Read + Send>));
    let he = reader(child.stderr.take().map(|x| Box::new(x) as Box<dyn Read + Send>));
    let t0 = std::time::Instant::now();
    loop {
        if let Some(st) = child.try_wait()? {
            let mut out = ho.join().unwrap_or_default();
            out.extend(he.join().unwrap_or_default());
            return Ok(Some((st.code().unwrap_or(-1) as i64, out)));
        }
        if t0.elapsed().as_secs_f64() > secs {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
        sleep_s(0.02);
    }
}

fn last_chars(s: &str, n: usize) -> String {
    let c: Vec<char> = s.chars().collect();
    c[c.len().saturating_sub(n)..].iter().collect()
}

fn serve_one(session: &str, busy_p: &str, res_p: &str) -> Result<(), String> {
    let req = obj_or_empty(load_json(Path::new(busy_p), json!({})));
    let _ = std::fs::remove_file(busy_p);
    let save = |v: Value| save_json(Path::new(res_p), &v);
    // Comment (invariant): trust is verified fresh from trust.json on disk by the outside-sandbox desk tab, never taken on faith from the request; retry briefly on transient Windows replace/lock read races
    let ok = |t: &Value| vget(t, "session").as_str() == Some(session) && (vget(t, "until").is_null() || py_float(vget(t, "until")) > now()) && vget(t, "host_session_id") == vget(&req, "host_session_id");
    let mut t = json!({});
    for _ in 0..3 {
        let td = load_json(Path::new(&trust_path()), json!({}));
        t = obj_or_empty(vget(&td, &trust_key()).clone());
        if ok(&t) {
            break;
        }
        sleep_s(0.05);
    }
    if !ok(&t) {
        return save(json!({"ok": false, "rc": 1, "out": "", "err": "session is not currently trusted for this host"}));
    }
    let kind = vget(&req, "kind");
    match kind.as_str() {
        Some("sandbox_run") => {
            let sb = vget(&t, "sandbox");
            if !truthy(sb) {
                return save(json!({"ok": false, "rc": 1, "out": "", "err": "no Docker sandbox is active for this trusted session"}));
            }
            let c = vget(&req, "cmd");
            let cmd = if truthy(c) { py_str(c) } else { String::new() };
            let tv = vget(&req, "timeout");
            let timeout = if truthy(tv) { py_int(tv) } else { 300 };
            let (args, why) = sandbox_args(sb, &cmd, Some(timeout as f64));
            let Some(args) = args else {
                return save(json!({"ok": false, "rc": 1, "out": "", "err": if why.is_empty() { "sandbox unavailable".to_string() } else { why }}));
            };
            let (mut online, mut note) = (false, String::new());
            if dependency_command(&cmd) {
                let (on, nwhy) = sandbox_network(sb, true);
                online = on;
                note = if on { "(dependency install: the sandbox has the network for this command only)\n".to_string() } else { format!("(dependency install, but the sandbox could not join the network ({}), so it runs offline)\n", last_chars(&nwhy, 200)) };
            }
            let r = match run_merged_timeout(&args, (timeout + 30) as f64) {
                Ok(Some((rc, out))) => save(json!({"ok": true, "rc": rc, "out": format!("{}{}", note, String::from_utf8_lossy(&out)), "err": ""})),
                Ok(None) => save(json!({"ok": true, "rc": 124, "out": note, "err": format!("timed out after {timeout}s")})),
                Err(e) => save(json!({"ok": false, "rc": 1, "out": "", "err": e.to_string()})),
            };
            if online {
                sandbox_network(sb, false);
            }
            r
        }
        Some("git_commit") => {
            let cpb = vget(vget(&t, "checkpoint"), "branch");
            let cur_br = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1;
            if !truthy(cpb) || cur_br != py_str(cpb) {
                return save(json!({"ok": false, "rc": 1, "out": "", "err": format!("refused: HEAD ({}) is not on checkpoint branch ({})", cur_br, if truthy(cpb) { py_str(cpb) } else { "none".to_string() })}));
            }
            let paths: Vec<Option<String>> = vget(&req, "paths").as_array().cloned().unwrap_or_default().iter().map(|p| {
                let k = py_str(p).trim().replace('\\', "/").trim_start_matches('/').to_string();
                crate::engine::r1::git::is_memory_file(&k).then(|| k.clone()).or_else(|| safe_rel(&py_str(p), false))
            }).collect();
            let m = vget(&req, "msg");
            let msg = if truthy(m) { py_str(m).trim().to_string() } else { String::new() };
            if msg.is_empty() || paths.is_empty() || paths.iter().any(|p| p.is_none()) {
                return save(json!({"ok": false, "rc": 1, "out": "", "err": "invalid commit message or paths"}));
            }
            let paths: Vec<String> = paths.into_iter().flatten().collect();
            let mut add: Vec<&str> = if truthy(vget(&req, "add_all")) { vec!["add", "-A", "--"] } else { vec!["add", "--"] };
            add.extend(paths.iter().map(|s| s.as_str()));
            let (rc, _, err) = run_git(&add);
            if rc != 0 {
                return save(json!({"ok": true, "rc": rc, "out": "", "err": format!("git add: {err}")}));
            }
            let mut c: Vec<&str> = vec!["commit", "-m", &msg, "--"];
            c.extend(paths.iter().map(|s| s.as_str()));
            let (rc, out, err) = run_git(&c);
            let sha = if rc == 0 { run_git(&["rev-parse", "--short", "HEAD"]).1 } else { String::new() };
            save(json!({"ok": true, "rc": rc, "out": out, "err": err, "sha": sha}))
        }
        _ => {
            let k = match kind.as_str() { Some(s) => py_repr(s), None => py_str(kind) };
            save(json!({"ok": false, "rc": 1, "out": "", "err": format!("unsupported proxy kind: {k}")}))
        }
    }
}

/// Desk-tab side (outside Antigravity's sandbox): serve any pending trusted proxy requests for session; only the registered live desk tab process serves them.
pub fn desk_proxy_serve_once(session: &str) -> i64 {
    let ddir = desk_dir();
    if !isdir(&ddir) {
        return 0;
    }
    // Comment (invariant): owner 2026-12-16: if a duplicate desk tab is open for the same session, only the registered live owner PID serves proxy requests so two tabs never race for _proxy_*.req.json
    let tab = obj_or_empty(load_json(Path::new(&desk_tab_path(session)), json!({})));
    let owner_pid = py_int(vget(&tab, "pid"));
    if owner_pid != 0 && owner_pid != std::process::id() as i64 && pid_alive(owner_pid) {
        return 0;
    }
    let prefix = format!("_proxy_{}_", desk_name(session));
    let mut names: Vec<String> = std::fs::read_dir(&ddir).map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    names.retain(|f| f.starts_with(&prefix) && f.ends_with(".req.json"));
    names.sort();
    let mut served = 0;
    for name in names {
        let req_p = join(&[&ddir, &name]);
        let stem = &req_p[..req_p.len() - ".req.json".len()];
        let (busy_p, res_p) = (format!("{stem}.busy.json"), format!("{stem}.res.json"));
        if std::fs::rename(&req_p, &busy_p).is_err() {
            continue;
        }
        served += 1;
        if let Err(e) = serve_one(session, &busy_p, &res_p) {
            let _ = save_json(Path::new(&res_p), &json!({"ok": false, "rc": 1, "out": "", "err": e}));
        }
    }
    served
}

/// Run desk_proxy_serve_once in a background thread inside the desk tab.
pub fn desk_proxy_worker(session: String) {
    std::thread::spawn(move || {
        while !taken_over(&session, HANDED_OVER.load(std::sync::atomic::Ordering::Relaxed)) {
            desk_proxy_serve_once(&session);
            sleep_s(0.25);
        }
    });
}

/// One beat of the tab's record; a failed read or write is skipped, so the next beat tries again.
pub fn desk_beat_once(session: &str) -> bool {
    // Comment (decision): another project's chat (on an sshfs drive) opened its desk tab again on every run (2026-12-10): one error in the beat ended its thread for good, the beat went stale, and the open tab looked closed
    let p = desk_tab_path(session);
    let mut rec = obj_or_empty(load_json(Path::new(&p), json!({})));
    if py_int(vget(&rec, "pid")) == std::process::id() as i64 {
        rec["beat"] = json!(now());
        return save_json(Path::new(&p), &rec).is_ok();
    }
    false
}

/// Whether the run that claimed an item still goes: a claim with no process older than 30 minutes, or whose process ended, is stale.
pub fn desk_claim_live(item: &Value, cache: Option<&mut HashMap<String, (f64, bool)>>) -> bool {
    // Comment (decision): closing the tab during a run that had the console left its claim behind, so y said nothing and the chat waited for ever (2026-12-10); a stale claim no longer holds the item, which waits for y again
    let path = format!("{}.claim", desk_result_path(item));
    let t = now();
    let key = py_str(vget(item, "id"));
    if let Some(c) = &cache {
        if let Some((ts, live)) = c.get(&key) {
            if *ts > t - 3.0 {
                return *live;
            }
        }
    }
    let read = std::fs::read_to_string(&path).and_then(|s| std::fs::metadata(&path).and_then(|m| m.modified()).map(|m| (s, m)));
    let live = match read {
        Err(_) => false,
        Ok((s, m)) => {
            let pid = s.trim();
            let age = t - m.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
            if !pid.is_empty() && pid.chars().all(|c| c.is_ascii_digit()) { pid_alive(pid.parse().unwrap_or(0)) } else { age < 1800.0 }
        }
    };
    // Comment (decision): a no was kept for 3 seconds, so a claim written just after the first look still showed the item as waiting; only a yes is kept
    if let Some(c) = cache {
        if live {
            c.insert(key, (t, live));
        }
    }
    live
}

/// Whether a started program gets SW_SHOWNORMAL (Python returns Popen's startupinfo for it on Windows, {} elsewhere).
// Comment (workaround): std's Command cannot take a STARTUPINFO, so callers only learn whether Python would have asked for a shown window
pub fn desk_show_window() -> bool {
    cfg!(windows)
}

/// Ids of Windows Terminal processes that run with no visible window (main window handle 0), from 'id handle' lines; on Windows the lines come from PowerShell's Get-Process.
pub fn wt_hidden_pids(text: Option<&str>) -> Vec<i64> {
    // Comment (decision): the owner's desk tabs and even a double-clicked run.cmd opened nowhere: one WindowsTerminal.exe ran with no window and took every new tab and console (process listing, 2026-12-10)
    // Comment (decision): an Antigravity auto-shell chat saw a visible Windows Terminal (MainWindowHandle != 0 in the owner's PowerShell) as handle 0 because a UI-isolated job/sandbox hides every process's MainWindowHandle (2026-12-11); an 'ANY 0/1' canary line skips the check when no process on the machine has a visible window handle
    let text = match text {
        Some(t) => t.to_string(),
        None => {
            if !cfg!(windows) {
                return vec![];
            }
            let ps_cmd = "$p = Get-Process -ErrorAction SilentlyContinue; if ($p | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1) { 'ANY 1' } else { 'ANY 0' }; $p | Where-Object { $_.ProcessName -eq 'WindowsTerminal' } | ForEach-Object { '{0} {1}' -f $_.Id, [int64]$_.MainWindowHandle }";
            let mut c = Command::new("powershell");
            c.args(["-NoProfile", "-NonInteractive", "-Command", ps_cmd]).stdin(Stdio::null()).stderr(Stdio::null());
            match run_timeout(&mut c, 20.0) {
                Some((_, b)) => String::from_utf8_lossy(&b).into_owned(),
                None => return vec![],
            }
        }
    };
    let mut out = vec![];
    for line in splitlines(&text) {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts == ["ANY", "0"] {
            return vec![];
        }
        if parts.len() == 2 && !parts[0].is_empty() && parts[0].chars().all(|c| c.is_ascii_digit()) && parts[1] == "0" {
            out.push(parts[0].parse().unwrap_or(0));
        }
    }
    out
}

/// A desk item for a harness command (argv), saved in the queue. -> the item.
pub fn desk_cmd_item(session: &str, ws: &str, argv: &Value, args: &str) -> Value {
    makedirs(&desk_dir());
    let item = json!({"id": format!("{}-{}", (now() * 1000.0) as i64, &sha1_hex(args.as_bytes())[..6]), "session": session, "host": host_session_id(), "ws": ws, "argv": argv, "script": format!("@DESK {args}"), "at": now()});
    let _ = save_json(Path::new(&desk_item_path(&item)), &item);
    item
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_pids_and_tab_liveness() {
        assert_eq!(wt_hidden_pids(Some("ANY 1\n12 0\n13 456\nx 0\n")), vec![12]);
        assert_eq!(wt_hidden_pids(Some("12 0\nANY 0\n")), Vec::<i64>::new());
        assert!(!desk_tab_alive(&json!({})));
        let me = std::process::id();
        assert!(desk_tab_alive(&json!({"pid": me})));
        assert!(desk_tab_alive(&json!({"pid": me, "beat": now()})));
        assert!(!desk_tab_alive(&json!({"pid": me, "beat": now() - 60.0})));
        assert_eq!(last_chars("abcdef", 3), "def");
        // Comment: a replaced tab goes on until the new process has the record, then stops; a tab that was not replaced never stops
        assert!(!of_another(&json!({})) && !of_another(&json!({"pid": me})) && of_another(&json!({"pid": me as i64 + 4})));
        assert!(!taken_over("no such session", false) && !taken_over("no such session", true));
    }
}
