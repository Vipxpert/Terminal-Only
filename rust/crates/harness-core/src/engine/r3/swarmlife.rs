// /llm_harness/rust/crates/harness-core/src/engine/r3/swarmlife.rs
// harness.py 13264-13640: a swarm worker's life seen from its leader (launch, pause and resume, tidy and close), the resume command per host, and the session compactor (session surgery) that cuts old standing-rule prints out of a woken claude-code worker's history.

use super::stubs::*;
use super::util::*;
use super::swarmrun::*;
use super::split::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::sync::LazyLock;

pub fn launch_json(l: Option<Launch>) -> Value {
    match l {
        Some(Launch::Pid(p)) => json!(p),
        Some(Launch::Wt) => json!("wt"),
        Some(Launch::Explorer) => json!("explorer"),
        None => Value::Null,
    }
}

fn obj(v: Value) -> Value {
    if v.is_object() { v } else { json!({}) }
}

// Comment (decision): committed .llm_harness/git.json travels into worktrees automatically (1ca00ff), and when main's git.json is still uncommitted (e.g. on a protected branch) copy its work_mode into the new worktree so the worker never hits WORK MODE NOT SET.
pub fn seed_worktree_work_mode(src_ws: &Path, wt_ws: &Path) {
    if !wt_ws.as_os_str().is_empty() && wt_ws.is_dir() && crate::session::read_work_mode(wt_ws).is_none() {
        if let Some(wm) = crate::session::read_work_mode(src_ws) {
            let _ = crate::session::write_work_mode(wt_ws, wm);
        }
    }
}

/// The host session a closed worker ran in: kept with its roster entry when it was closed, else in its worktree's own registry.
pub fn closed_worker_chat(name: &str, w: &Value) -> String {
    let sid = vtext(vget(w, "host_session_id"));
    if !sid.is_empty() {
        return sid;
    }
    let reg = load_json(Path::new(&crate::storage::state_file(&vtext(vget(w, "git_dir")), &["sessions.json"])), json!({}));
    vtext(vget(vget(&reg, name), "host_session_id"))
}

/// Why a closed worker's chat cannot be resumed on this machine, or None.
pub fn closed_worker_unreachable(name: &str, w: &Value) -> Option<String> {
    let (host, sid) = (vtext(vget(w, "host")), closed_worker_chat(name, w));
    if sid.is_empty() {
        return Some("the chat it ran in was never recorded".into());
    }
    if std::env::var("LLM_HARNESS_SWARM_RESUME_CMD").is_ok_and(|v| !v.is_empty()) {
        return None;
    }
    if !SWARM_RESUME.contains_key(host.as_str()) {
        return Some(format!("no resume command is known for {host}"));
    }
    if host == "claude-code" && claude_session_file(&sid).is_none() {
        return Some("Claude Code no longer keeps that chat's history on this machine".into());
    }
    None
}

fn git_in(path: &str, a: &[&str]) -> (bool, String) {
    let mut c = std::process::Command::new("git");
    c.args(["-C", path]).args(a).stdin(std::process::Stdio::null());
    run_timeout(&mut c, 60.0).map(|(st, o)| (st.success(), String::from_utf8_lossy(&o).into_owned())).unwrap_or((false, String::new()))
}

fn dirty_in(path: &str) -> Vec<String> {
    splitlines(&git_in(path, &["status", "--porcelain"]).1).into_iter().filter(|l| !l.trim().is_empty()).map(|l| rest3(&l)).collect()
}

/// The work a closed worker's branch or worktree still holds, which reopening it would lose or mix, or None.
pub fn closed_worker_work(w: &Value) -> Option<String> {
    let (path, br) = (vtext(vget(w, "worktree")), vtext(vget(w, "branch")));
    if !isdir(&path) {
        return None;
    }
    let ahead = run_git(&["rev-list", "--count", &format!("HEAD..{br}")]);
    if ahead.0 != 0 || ahead.1.trim() != "0" {
        return Some(format!("its branch {br} holds {} commit(s) that are not merged here", ahead.1.trim()));
    }
    let dirty = dirty_in(&path);
    let work: Vec<&String> = dirty.iter().filter(|p| !crate::storage::in_memory_dir(p) && p.as_str() != ".claude/settings.local.json").collect();
    if work.is_empty() { None } else { Some(format!("its worktree holds uncommitted work: {}", work.iter().take(6).map(|p| format!("/{p}")).collect::<Vec<_>>().join(", "))) }
}

/// The worktree of a closed worker, brought up to this checkout's commit, with the chat to resume in "resume"; Err says why it cannot be reopened, and then nothing changed.
pub fn swarm_reopen(me: &str, name: &str) -> Result<Value, String> {
    let roster = obj(load_json(Path::new(&swarm_path()), json!({})));
    let w = vget(&roster, name).clone();
    if !truthy(&w) || w["state"] != "closed" {
        return Err(if truthy(&w) { format!("it is {}, not closed", py_str(&w["state"])) } else { "no closed worker of that name is on record; a new one ends with '| run <host>'".into() });
    }
    if w["leader"] != me {
        return Err(format!("it was {}'s worker", py_str(&w["leader"])));
    }
    if let Some(why) = closed_worker_unreachable(name, &w) {
        return Err(format!("{why}; the user decides whether a new worker takes its place"));
    }
    let sid = closed_worker_chat(name, &w);
    let (path, br) = (vtext(vget(&w, "worktree")), vtext(vget(&w, "branch")));
    // Comment (constraint): a host finds a chat by the folder it ran in, so the worker gets the very same path back, also when its empty worktree was removed at the close
    if !isdir(&path) {
        run_git(&["worktree", "prune"]);
        let mut wt = swarm_worktree(me, name)?;
        wt["resume"] = json!(sid);
        return Ok(wt);
    }
    if let Some(held) = closed_worker_work(&w) {
        return Err(held);
    }
    let git_there = |a: &[&str]| git_in(&path, a);
    let dirty = dirty_in(&path);
    // Comment (decision): the token counts a worker's own harness wrote there would stop the fast-forward, and they are no work, as swarm_tidy also holds
    for p in dirty.iter().filter(|p| p.ends_with("/tokens.json")) {
        git_there(&["checkout", "-q", "--", p]);
    }
    let head = run_git(&["rev-parse", "HEAD"]).1.trim().to_string();
    if !git_there(&["merge", "-q", "--ff-only", &head]).0 {
        return Err(format!("its worktree {path} could not be brought up to this checkout's commit"));
    }
    Ok(json!({"path": path, "branch": br, "git_dir": vget(&w, "git_dir"), "resume": sid}))
}

/// Start a worker: its session seeded UNCLAIMED in the worktree's own registry, the host CLI started detached in the worktree with the leader's task, its output in a log, and the worker added to the roster. Call inside state_lock, after create_session set up the session here.
pub fn swarm_launch(reg: &mut Value, me: &str, name: &str, aim: &str, brief: &str, host: &str, model: Option<&str>, wt: &Value) {
    let (wt_path, wt_git, wt_branch) = (vtext(vget(wt, "path")), vtext(vget(wt, "git_dir")), vtext(vget(wt, "branch")));
    seed_worktree_work_mode(Path::new("."), Path::new(&wt_path));
    let wreg_path = crate::storage::state_file(&wt_git, &["sessions.json"]);
    makedirs(&dirname(&wreg_path));
    let mut wreg = obj(load_json(Path::new(&wreg_path), json!({})));
    let mut seed = json!({});
    for k in ["aim", "brief", "created_by", "last_active", "last_script", "scope", "handoff", "prefetch"] {
        if let Some(v) = reg[name].get(k) {
            seed[k] = v.clone();
        }
    }
    seed["unclaimed"] = json!(true);
    seed["swarm"] = json!({"leader": me, "host": host});
    wreg[name] = seed;
    let _ = save_json(Path::new(&wreg_path), &wreg);
    let shell = if cfg!(windows) { "bare".to_string() } else { machine_shell(vget(&load_json(Path::new(&g(&STATE_PATH)), json!({})), "shell").as_str()) };
    let script = first_script(Some(&shell), name, aim, &wt_path);
    let prompt = py_format(SWARM_PROMPT, &[("name", name), ("leader", me), ("branch", &wt_branch), ("aim", aim), ("brief", brief), ("script", &script)]);
    // Comment (decision): LLM_HARNESS_SWARM_HOST_CMD replaces the host's command line, as --host-cmd does for --conformance, so tests run a fake host
    let resume = vtext(vget(wt, "resume"));
    let over = std::env::var(if resume.is_empty() { "LLM_HARNESS_SWARM_HOST_CMD" } else { "LLM_HARNESS_SWARM_RESUME_CMD" }).ok().filter(|v| !v.is_empty());
    let base = match &over {
        Some(o) => shlex_split(o, true).unwrap_or_default(),
        None if resume.is_empty() => CONFORMANCE_HOSTS.get(host).cloned().unwrap_or_default(),
        None => SWARM_RESUME.get(host).map(|t| t.iter().map(|s| s.to_string()).collect()).unwrap_or_default(),
    };
    let template = swarm_lean(&swarm_with_model(base, host, model, over.is_none()), host);
    let exe = host_cli_path(&template[0]).unwrap_or_else(|| template[0].clone());
    let mut cmd: Vec<String> = std::iter::once(exe.clone()).chain(template[1..].iter().map(|a| if a == "{prompt}" { prompt.clone() } else if a == "{session}" { resume.clone() } else { a.clone() })).collect();
    let mut env = swarm_env(me, name);
    let _ = host_context_trim(host, Some(&wt_path), None);
    if host == "antigravity" && over.is_none() {
        if let Some(note) = agy_allow_harness(&swarm_agy_dirs(wt)).filter(|n| !n.is_empty()) {
            println!("  {note}");
        }
    }
    let token = format!("{}{}", uuid4_hex(), uuid4_hex());
    let lead = obj(vget(&load_json(Path::new(&trust_path()), json!({})), &trust_key()).clone());
    // Comment (invariant): a sandbox record names its container, and the leader's container mounts the leader's checkout, so a worker given the leader's record ran its @RUN on the wrong folder (the owner's first real worker, 2026-12-08); the worker gets its own container, rooted at its worktree, with the leader's image
    let mut wsb = Value::Null;
    let image = vget(vget(&lead, "sandbox"), "image").clone();
    if truthy(&image) {
        let here = std::env::current_dir().unwrap_or_default();
        let _ = std::env::set_current_dir(&wt_path);
        let err = sandbox_start(&vtext(&image));
        wsb = json!({"image": image, "container": sandbox_name()});
        let _ = std::env::set_current_dir(here);
        if let Some(e) = err.filter(|e| !e.is_empty()) {
            println!("  [WORKER SANDBOX NOT STARTED] {name}: {e}; its @RUN fails until its container runs");
        }
    }
    save_trust(&norm_real_path(&wt_path), Some(json!({"session": name, "host": host, "host_session_id": null, "since": now(), "until": vget(&lead, "until"), "sandbox": wsb,
        "worker_of": {"key": trust_key(), "session": me}, "branch": wt_branch, "token_hash": sha256_hex(token.as_bytes())})));
    env.insert("LLM_HARNESS_SWARM_TOKEN".into(), token);
    let log = join(&[&g(&SHARED_DIR), "swarm", &format!("{name}.log")]);
    makedirs(&dirname(&log));
    let mut host_log = None;
    if host == "antigravity" && over.is_none() {
        let hl = abspath(&join(&[&dirname(&log), &format!("{name}.agy.log")]));
        cmd.splice(1..1, ["--log-file".to_string(), hl.clone()]);
        host_log = Some(hl);
    }
    let mut roster = obj(load_json(Path::new(&swarm_path()), json!({})));
    let mut entry = json!({"leader": me, "aim": aim, "host": host, "worktree": wt_path, "git_dir": wt_git, "branch": wt_branch, "log": log, "started": now(), "leader_ws": abspath("."),
        "leader_messages": abspath(&messages_path()), "worker_messages": crate::storage::state_file(&wt_git, &["messages.json"])});
    if let Some(hl) = &host_log {
        entry["host_log"] = json!(hl);
    }
    if let Some(m) = model {
        entry["model"] = json!(m);
    }
    let (pid, err) = swarm_spawn_host(name, if over.is_some() { "" } else { host }, &cmd, &wt_path, &env, &log);
    match pid {
        Some(p) => {
            entry["pid"] = json!(p);
            entry["state"] = json!("running");
        }
        None => {
            entry["pid"] = Value::Null;
            entry["state"] = json!("failed");
            entry["error"] = json!(err);
        }
    }
    if pid.is_some() {
        entry["watch_pid"] = launch_json(swarm_watch_open(Some(name), &entry));
        let mut all = roster.clone();
        all[name] = entry.clone();
        entry["watch_all_pid"] = launch_json(swarm_watch_all_open(&all));
    }
    roster[name] = entry.clone();
    let _ = save_json(Path::new(&swarm_path()), &roster);
    reg[name]["swarm"] = json!({"host": host, "branch": wt_branch, "worktree": wt_path});
    // Comment (decision): the worker claims its session in its own worktree's registry, so here it would stay UNCLAIMED and the footer asked for a new chat to take it (seen with the first real worker)
    reg[name]["unclaimed"] = json!(false);
    if entry["state"] != "running" {
        println!("  [WORKER NOT STARTED] {name}: {exe} could not start ({}); its session, worktree and branch are set up: close it with @SESSION_END {name}", py_str(vget(&entry, "error")));
        return;
    }
    println!("  [WORKER {}] {name} on {host}{}{} (process {}) in {wt_path}, branch {wt_branch}: it claims session {name} itself and reports to you with @MESSAGE; its output goes to {log}; close it with @SESSION_END {name}", if resume.is_empty() { "OPENED" } else { "REOPENED" }, model.map_or(String::new(), |m| format!(", model {m}")), if resume.is_empty() { "" } else { ", in the chat it had before" }, py_int(&entry["pid"]));
    // Comment (workaround): Python names its own file (__file__); the Rust program names itself
    let me_file = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    println!("  [WATCH] {name}: {}{}", if truthy(vget(&entry, "watch_pid")) { "a window on the user's screen shows each script it sends and the harness's answer".to_string() } else { format!("the user can watch it with: python \"{me_file}\" --workspace \"{}\" --swarm-watch {name}", abspath(".")) },
        if truthy(vget(&entry, "watch_all_pid")) { "; with two or more workers open, one more window follows them all together" } else { "" });
}

/// '@BRAKE <worker> | model <model>' from its leader: the worker's run stops and its host session goes on with that model ('default' = the host's own), also when it was paused or a usage limit had stopped it. Call inside state_lock.
fn swarm_model_switch(me: &str, name: &str, model: &str, behind_ok: bool) {
    // Comment (order): the switch stops a running worker before it resumes it, so the hold comes first, or a held switch would leave the worker stopped
    if let Some(l) = super::split::wake_held(name, "its model is not changed and its run is not stopped", behind_ok) {
        println!("{l}");
        return;
    }
    let mut roster = obj(load_json(Path::new(&swarm_path()), json!({})));
    let w = obj(vget(&roster, name).clone());
    let host = vtext(vget(&w, "host"));
    let new = Some(model).filter(|m| !m.eq_ignore_ascii_case("default"));
    let key = norm_real_path(&vtext(vget(&w, "worktree")));
    let has_session = truthy(vget(vget(&load_json(Path::new(&trust_path()), json!({})), &key), "host_session_id")) || swarm_host_conversation(&w).is_some();
    let problem = if w["state"] != "running" && w["state"] != "paused" {
        Some(format!("it is {}", py_str(vget(&w, "state"))))
    } else if let Some(p) = new.and_then(|m| swarm_model_problem(&host, m)) {
        Some(p)
    } else if !has_session {
        // Comment (invariant): checked before its run is stopped, since a worker with no host session yet could not be started again
        Some("it has not sent its first harness script yet, so there is no host session to carry over".to_string())
    } else {
        None
    };
    if let Some(p) = problem {
        println!("  [WORKER MODEL NOT CHANGED] {name}: {p}. Nothing changed.");
        return;
    }
    let pid = py_int(vget(&w, "pid"));
    if pid_alive(pid) {
        pid_stop(pid);
        for _ in 0..50 {
            if !pid_alive(pid) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if pid_alive(pid) {
            println!("  [WORKER MODEL NOT CHANGED] {name}: its run (process {pid}) did not stop within 5 s. Nothing changed; send it again.");
            return;
        }
    }
    let was = vtext(vget(&w, "model"));
    if let Some(r) = roster[name].as_object_mut() {
        r.remove("resume_at");
        r.remove("model");
        r.insert("state".into(), json!("running"));
        r.insert("paused".into(), Value::Null);
        if let Some(m) = new {
            r.insert("model".into(), json!(m));
        }
    }
    let _ = save_json(Path::new(&swarm_path()), &roster);
    println!("  [WORKER MODEL] {name}: now {}, was {}", new.unwrap_or("the host's default"), if was.is_empty() { "the host's default" } else { &was });
    let prompt = "Your swarm leader {leader} moved you to another model. Send a harness script as session {name} (for example @LIST_DIR /) to read any messages in its footer, then go on with your task where you stopped and report back with @MESSAGE {leader} | ... | wait none.";
    if !swarm_wake(me, name, Some(prompt), true) {
        let mut roster = obj(load_json(Path::new(&swarm_path()), json!({})));
        roster[name]["state"] = json!("paused");
        let _ = save_json(Path::new(&swarm_path()), &roster);
        println!("  [WORKER STILL PAUSED] {name} could not be resumed (see above); @SESSION_END {name} closes it");
    }
}

/// The model in '@BRAKE <worker> | model <model>', which is exactly those two words, so a reason that only starts with "model" stays a reason.
fn model_order(text: &str) -> Option<&str> {
    let mut words = text.split_whitespace();
    match (words.next(), words.next(), words.next()) {
        (Some(k), Some(m), None) if k.eq_ignore_ascii_case("model") => Some(m),
        _ => None,
    }
}

/// @BRAKE <worker> | <reason> from its leader pauses the worker; '@BRAKE <worker> | resume' resumes its host session. Its session, trust, worktree and branch stay. Call inside state_lock.
pub fn swarm_pause(me: &str, name: &str, text: &str, behind_ok: bool) {
    if let Some(m) = model_order(text) {
        return swarm_model_switch(me, name, m, behind_ok);
    }
    let mut roster = obj(load_json(Path::new(&swarm_path()), json!({})));
    if text.trim().to_lowercase() == "resume" {
        if roster[name]["state"] != "paused" {
            println!("  [NOT RESUMED] {name} is not paused (it is {})", py_str(vget(&roster[name], "state")));
            return;
        }
        if let Some(l) = super::split::wake_held(name, "not resumed, it stays paused", behind_ok) {
            println!("{l}");
            return;
        }
        roster[name]["state"] = json!("running");
        roster[name]["paused"] = Value::Null;
        let _ = save_json(Path::new(&swarm_path()), &roster);
        let prompt = "Your swarm leader {leader} paused you and now resumes you. Send a harness script as session {name} (for example @LIST_DIR /) to read any messages in its footer, then go on with your task where you stopped and report back with @MESSAGE {leader} | ... | wait none.";
        if !swarm_wake(me, name, Some(prompt), true) {
            let mut roster = obj(load_json(Path::new(&swarm_path()), json!({})));
            roster[name]["state"] = json!("paused");
            let _ = save_json(Path::new(&swarm_path()), &roster);
            println!("  [WORKER STILL PAUSED] {name} could not be resumed (see above); @SESSION_END {name} closes it");
        }
        return;
    }
    let pid = py_int(vget(&roster[name], "pid"));
    let was = pid_alive(pid);
    if was {
        pid_stop(pid);
    }
    roster[name]["state"] = json!("paused");
    roster[name]["paused"] = json!({"time": now(), "reason": text});
    let _ = save_json(Path::new(&swarm_path()), &roster);
    println!("  [WORKER PAUSED] {name}: {}; messages to it wait until '@BRAKE {name} | resume', which resumes its host session; @SESSION_END {name} closes it", if was { "its run was stopped" } else { "its run had already ended" });
}

fn rest3(l: &str) -> String {
    l.chars().skip(3).collect::<String>().trim().trim_matches('"').to_string()
}

/// For a closed worker: its worktree and branch are removed when they hold nothing beyond this checkout; otherwise they stay for the merge. -> the words for the close message.
pub fn swarm_tidy(w: &mut Value, discard: bool) -> String {
    let (path, br) = (vtext(vget(w, "worktree")), vtext(vget(w, "branch")));
    if br.is_empty() || run_git(&["rev-parse", "--verify", "--quiet", &format!("refs/heads/{br}")]).0 != 0 {
        run_git(&["worktree", "prune"]);
        return "its branch and worktree are already gone".into();
    }
    let ahead = run_git(&["rev-list", "--count", &format!("HEAD..{br}")]).1.trim().to_string();
    let mut dirty: Vec<String> = vec![];
    if isdir(&path) {
        let mut c = std::process::Command::new("git");
        c.args(["-C", &path, "status", "--porcelain"]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        let st = run_timeout(&mut c, 60.0).map(|(_, o)| String::from_utf8_lossy(&o).into_owned()).unwrap_or_default();
        // Comment (decision): the worker's harness keeps its own memory (.llm_harness, token counts) in the worktree; that is not work for the merge
        dirty = splitlines(&st).into_iter().filter(|l| !l.trim().is_empty() && !crate::storage::in_memory_dir(&rest3(l)) && rest3(l) != ".claude/settings.local.json").map(String::from).collect();
    }
    let mut why: Vec<String> = vec![];
    if ahead != "0" {
        why.push(format!("{ahead} commit(s) not in this checkout"));
    }
    if !dirty.is_empty() {
        why.push(format!("{} changed file(s)", dirty.len()));
    }
    let wname = { let n = vtext(vget(w, "name")); if n.is_empty() { None } else { Some(n) } };
    if !why.is_empty() && !discard {
        return format!("its branch {br} and worktree {path} hold {}, so they stay for the merge (@GIT_MERGE {br}), or '@SESSION_END {} | discard' drops them", why.join(" and "), wname.clone().unwrap_or_else(|| "<worker>".into()));
    }
    let tip = run_git(&["rev-parse", "--short", &br]).1.trim().to_string();
    // Comment (decision): the owner asked why the leftovers of finished workers were theirs to delete (2026-12-09); the harness made this branch and worktree itself (swarm_worktree), and one that holds nothing new loses nothing when it goes, while work on a branch still waits for a merge or the user
    // Comment (decision): the owner wants a finished worker's record kept (2026-12-09), and its run records live in the worktree's git folder, which goes with the worktree
    let hist = join(&[&g(&SHARED_DIR), "swarm", &format!("{}.history.txt", wname.unwrap_or_else(|| "worker".into()))]);
    if let Ok(mut fh) = std::fs::File::create(&hist) {
        let _ = fh.write_all(swarm_history_text(w).as_bytes());
    }
    swarm_worktree_remove(&json!({"path": path, "branch": br}));
    let _ = std::fs::remove_dir(dirname(&path));
    w["tidied"] = json!(now());
    if !why.is_empty() {
        // Comment (decision): dropping a worker's work is the leader's explicit choice ('| discard', the owner agreed for a test worker, 2026-12-09); the last commit is named so git branch can bring it back until git prunes it
        return format!("discarded what it held ({}): its worktree and branch {br} were removed (last commit {tip}; git branch {br} {tip} brings it back until git prunes it)", why.join(" and "));
    }
    format!("it left nothing beyond this checkout, so its worktree and branch {br} were removed")
}

/// @SESSION_END <worker> from its leader: stop the worker's run, free its scope and end its session here; its worktree and branch go when they hold nothing new (swarm_tidy). A worker closed before is only tidied. Call inside state_lock.
/// The leader's records of its live workers' files (their sessions and its DELEGATED entries), brought up to the scope each worker now holds in its own worktree. -> whether anything changed
// Comment (decision): PM-133 (2026-12-23): a worker that gave files up with @SCOPE in its worktree was still shown in its leader's footer with the files it was handed, since each folder keeps its own registry; the leader reads the worker's and writes only its own
pub fn sync_worker_scopes(reg: &mut Value, me: &str, roster: &Value, read: &dyn Fn(&Value) -> Value) -> bool {
    let mut changed = false;
    let Some(o) = roster.as_object() else { return false };
    for (name, w) in o {
        if w["leader"] != me || !(w["state"] == "running" || w["state"] == "paused") || !truthy(vget(w, "git_dir")) {
            continue;
        }
        let own = read(w);
        let rec = vget(&own, name);
        if !truthy(rec) {
            continue;
        }
        let paths = json!(strs(vget(vget(rec, "scope"), "paths")));
        if reg.get(name).is_some_and(|r| truthy(vget(r, "scope"))) && reg[name.as_str()]["scope"]["paths"] != paths {
            reg[name.as_str()]["scope"]["paths"] = paths.clone();
            changed = true;
        }
        if let Some(ds) = reg.get_mut(me).and_then(|r| r.get_mut("delegated")).and_then(Value::as_array_mut) {
            for d in ds.iter_mut().filter(|d| d["to"] == name.as_str()) {
                if d["paths"] != paths {
                    d["paths"] = paths.clone();
                    changed = true;
                }
            }
        }
    }
    changed
}

/// Session <me>'s hand-outs without those to a session that is over: it has no record in this folder, and no running or paused worker of that name has a live run or a record in its own worktree. -> whether anything changed
// Comment (decision): found 2026-12-28: a leader's footer went on naming three workers whose sessions had been released, since only @SESSION_END by the leader took them off its list; @DELEGATE and @SPLIT give a file only to a session on record here, so one without a record has ended, whichever way it did
pub fn drop_ended_handouts(reg: &mut Value, me: &str, roster: &Value, read: &dyn Fn(&Value) -> Value) -> bool {
    let Some(ds) = vget(vget(reg, me), "delegated").as_array().cloned() else { return false };
    let open = |d: &Value| {
        let to = vtext(vget(d, "to"));
        let w = vget(roster, &to);
        reg.get(&to).is_some() || ((w["state"] == "running" || w["state"] == "paused") && (pid_alive(py_int(vget(w, "pid"))) || truthy(vget(&read(w), &to))))
    };
    let kept: Vec<Value> = ds.iter().filter(|d| open(d)).cloned().collect();
    if kept.len() == ds.len() {
        return false;
    }
    reg[me]["delegated"] = json!(kept);
    true
}

/// drop_ended_handouts for any session, and sync_worker_scopes for a leader with workers, on this folder's registry.
pub fn refresh_worker_scopes(me: &str) {
    if me.is_empty() || g(&HARNESS_DIR).is_empty() {
        return;
    }
    let roster = load_json(Path::new(&swarm_path()), json!({}));
    let leads = roster.as_object().is_some_and(|o| o.values().any(|w| w["leader"] == me));
    if !leads && !truthy(vget(vget(&load_json(Path::new(&sessions_path()), json!({})), me), "delegated")) {
        return;
    }
    let Ok(_lock) = state_lock("refresh_worker_scopes") else { return };
    let mut reg = load_json(Path::new(&sessions_path()), json!({}));
    let read = |w: &Value| load_json(Path::new(&crate::storage::state_file(&vtext(vget(w, "git_dir")), &["sessions.json"])), json!({}));
    let ended = drop_ended_handouts(&mut reg, me, &roster, &read);
    if sync_worker_scopes(&mut reg, me, &roster, &read) || ended {
        let _ = save_json(Path::new(&sessions_path()), &reg);
    }
}

#[cfg(test)]
mod worker_scope_tests {
    use super::*;

    #[test]
    fn a_hand_out_goes_once_its_receiver_is_over() {
        let roster = json!({
            "away": {"leader": "lead", "state": "paused", "git_dir": "/g/away"},
            "released": {"leader": "old-name", "state": "running", "git_dir": "/g/released"},
            "closed": {"leader": "lead", "state": "closed", "git_dir": "/g/away"}
        });
        let to = |n: &str| json!({"to": n, "paths": ["a.rs"]});
        let mut reg = json!({"lead": {"delegated": [to("here"), to("away"), to("released"), to("closed"), to("never")]}, "here": {"scope": null}});
        let read = |w: &Value| if w["git_dir"] == "/g/away" { json!({"away": {"scope": null}, "closed": {"scope": null}}) } else { json!({"other": {}}) };
        assert!(drop_ended_handouts(&mut reg, "lead", &roster, &read));
        assert_eq!(reg["lead"]["delegated"], json!([to("here"), to("away")]), "on record here, or in the worktree of a paused worker");
        assert!(!drop_ended_handouts(&mut reg, "lead", &roster, &read), "nothing changes the second time");
        assert!(!drop_ended_handouts(&mut reg, "here", &roster, &read), "a session that handed out nothing");
    }

    #[test]
    fn the_leader_shows_the_files_a_worker_now_holds_not_the_ones_it_was_handed() {
        let roster = json!({
            "dev": {"leader": "lead", "state": "running", "git_dir": "/g/dev"},
            "new": {"leader": "lead", "state": "running", "git_dir": "/g/new"},
            "gone": {"leader": "lead", "state": "closed", "git_dir": "/g/gone"},
            "theirs": {"leader": "other", "state": "running", "git_dir": "/g/theirs"}
        });
        let mut reg = json!({
            "lead": {"delegated": [{"to": "dev", "paths": ["a.rs", "web.rs"]}, {"to": "gone", "paths": ["g.rs"]}, {"to": "theirs", "paths": ["t.rs"]}]},
            "dev": {"scope": {"aim": "x", "paths": ["a.rs", "web.rs"]}},
            "new": {"scope": {"aim": "y", "paths": ["n.rs"]}}
        });
        let read = |w: &Value| match w["git_dir"].as_str() {
            Some("/g/dev") => json!({"dev": {"scope": {"paths": ["a.rs", "b.rs"]}}}),
            Some("/g/gone") => json!({"gone": {"scope": null}}),
            Some("/g/theirs") => json!({"theirs": {"scope": null}}),
            _ => json!({}),
        };
        assert!(sync_worker_scopes(&mut reg, "lead", &roster, &read));
        assert_eq!(reg["lead"]["delegated"][0]["paths"], json!(["a.rs", "b.rs"]), "web.rs given up, b.rs added");
        assert_eq!(reg["dev"]["scope"]["paths"], json!(["a.rs", "b.rs"]));
        assert_eq!(reg["lead"]["delegated"][1]["paths"], json!(["g.rs"]), "a closed worker is left as it was");
        assert_eq!(reg["lead"]["delegated"][2]["paths"], json!(["t.rs"]), "another leader's worker is not this leader's");
        assert_eq!(reg["new"]["scope"]["paths"], json!(["n.rs"]), "a worker that has not claimed its session yet keeps its brief's files");
        assert!(!sync_worker_scopes(&mut reg, "lead", &roster, &read), "nothing changes the second time");
    }
}

pub fn swarm_close(reg: &mut Value, me: &str, name: &str, discard: bool) {
    let mut roster = obj(load_json(Path::new(&swarm_path()), json!({})));
    let mut w = roster[name].clone();
    w["name"] = json!(name);
    if w["state"] == "closed" {
        let tidy = swarm_tidy(&mut w, discard);
        roster[name] = w;
        let _ = save_json(Path::new(&swarm_path()), &roster);
        println!("  [WORKER ALREADY CLOSED] {name}: {tidy}");
        return;
    }
    let pid = py_int(vget(&w, "pid"));
    let was = pid_alive(pid);
    if was {
        pid_stop(pid);
    }
    w["state"] = json!("closed");
    w["closed"] = json!(now());
    if truthy(vget(&w, "worktree")) {
        let wkey = norm_real_path(&vtext(&w["worktree"]));
        let tr = vget(&load_json(Path::new(&trust_path()), json!({})), &wkey).clone();
        let sid = Some(vtext(vget(&tr, "host_session_id"))).filter(|s| !s.is_empty()).unwrap_or_else(|| closed_worker_chat(name, &w));
        if !sid.is_empty() {
            w["host_session_id"] = json!(sid);
        }
        let c = vtext(vget(vget(&tr, "sandbox"), "container"));
        save_trust(&wkey, None);
        if !c.is_empty() && c != sandbox_name() && docker_installed() {
            docker_run(&["rm", "-f", &c], 60.0);
            docker_run(&["network", "rm", &format!("{c}-net")], 60.0);
        }
    }
    let tidy = swarm_tidy(&mut w, discard);
    roster[name] = w;
    let _ = save_json(Path::new(&swarm_path()), &roster);
    let freed = strs(vget(vget(vget(reg, name), "scope"), "paths"));
    if let Some(m) = reg.as_object_mut() {
        m.remove(name);
    }
    if reg.get(me).is_some() {
        let kept: Vec<Value> = vget(&reg[me], "delegated").as_array().cloned().unwrap_or_default().into_iter().filter(|d| vget(d, "to").as_str() != Some(name)).collect();
        reg[me]["delegated"] = json!(kept);
    }
    wake_waiters(reg, name, &freed);
    let _ = save_json(Path::new(&sessions_path()), reg);
    let paths: Vec<String> = freed.iter().map(|p| format!("/{p}")).collect();
    println!("  [WORKER CLOSED] {name}: {}; its scope ({}) is free; {tidy}", if was { "its run was stopped" } else { "its run had already ended" }, if paths.is_empty() { "none".to_string() } else { paths.join(", ") });
}

// Comment (constraint): the resume forms are from the hosts' docs as relayed by the user (ChatGPT search, 2026-12-12: codex exec resume <id>, opencode run --session <id>, agy -p <prompt> --conversation <id>, where -p takes the prompt as its value), not yet run on this machine; like the conformance table, a wrong flag is a one-entry fix, and LLM_HARNESS_SWARM_RESUME_CMD replaces it, for tests
pub static SWARM_RESUME: LazyLock<HashMap<&'static str, Vec<&'static str>>> = LazyLock::new(|| {
    HashMap::from([
        ("claude-code", vec!["claude", "-p", "--resume", "{session}", "{prompt}"]),
        ("codex", vec!["codex", "-c", "sandbox_mode=workspace-write", "-c", "approval_policy=never", "exec", "resume", "{session}", "{prompt}"]),
        ("opencode", vec!["opencode", "run", "--auto", "--session", "{session}", "{prompt}"]),
        ("antigravity", vec!["agy", "-p", "{prompt}", "--conversation", "{session}"]),
    ])
});
pub const SWARM_RESUME_PROMPT: &str = "New messages from your swarm leader {leader} are waiting. Send a harness script as session {name} (for example @LIST_DIR /) to read them in its footer, then go on with your task and report back with @MESSAGE {leader} | ... | wait none.";

/// The spans (byte offsets) COMPACT_L1_RE matches: a line starting "=== L1 CONTRACT (standing rules", ended by a newline, and every following line that does not start with "===".
// Comment (decision): the owner, 2026-12-13: rules reprinted on every harness run pile up in a worker's history long before the host's own compaction comes, so before a wake the harness cuts the old prints out of a copy and resumes that; the newest run prints the rules again at the end, where the cache is cold anyway (docs/context-surgery.md, experiment 3)
// Comment (workaround): regex crate has no lookaround; was r"^=== L1 CONTRACT \(standing rules[^\n]*\n(?:(?!===)[^\n]*(?:\n|$))*" with re.M
#[allow(non_snake_case)]
pub fn COMPACT_L1_RE(s: &str) -> Vec<(usize, usize)> {
    let mut spans = vec![];
    let mut starts = vec![0usize];
    starts.extend(s.match_indices('\n').map(|(i, _)| i + 1));
    let line_end = |a: usize| s[a..].find('\n').map(|i| a + i + 1);
    let mut k = 0;
    while k < starts.len() {
        let a = starts[k];
        if a > s.len() || !s[a..].starts_with("=== L1 CONTRACT (standing rules") {
            k += 1;
            continue;
        }
        let Some(mut end) = line_end(a) else { break };
        k += 1;
        while k < starts.len() && starts[k] <= s.len() && !s[starts[k]..].starts_with("===") {
            end = line_end(starts[k]).unwrap_or(s.len());
            k += 1;
            if end == s.len() {
                break;
            }
        }
        spans.push((a, end));
    }
    spans
}
pub const COMPACT_MARK: &str = "(standing rules cut here by the harness's compactor; the newest harness run prints them)\n";
pub const COMPACT_MIN_CHARS: i64 = 20000;
pub const COMPACT_COLD_S: f64 = 300.0;

/// The session file Claude Code keeps for a session id, or None.
pub fn claude_session_file(sid: &str) -> Option<String> {
    let root = std::env::var("CLAUDE_CONFIG_DIR").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| join(&[&expand_home(), ".claude"]));
    py_glob(&join(&[&root, "projects", "*", &format!("{sid}.jsonl")])).into_iter().next()
}

/// Cut every match of rx out of the user side of a Claude Code history (typed prompts and tool results, where harness output lands), leaving mark in its place; the AI's own turns stay whole (their thinking is signed); every sessionId becomes new_id. -> (lines, blocks cut, characters cut); Err for a line that is not JSON (Python's ValueError).
pub fn compact_strip(lines: &[String], rx: &dyn Fn(&str) -> Vec<(usize, usize)>, mark: &str, new_id: &str) -> Result<(Vec<String>, usize, i64), String> {
    let (mut n, mut chars) = (0usize, 0i64);
    let mut cut = |s: &str| -> String {
        let mut out = String::new();
        let mut last = 0;
        for (a, b) in rx(s) {
            out.push_str(&s[last..a]);
            out.push_str(mark);
            n += 1;
            chars += clen(&s[a..b]) as i64 - clen(mark) as i64;
            last = b;
        }
        out.push_str(&s[last..]);
        out
    };
    let mut out = vec![];
    for l in lines {
        if l.trim().is_empty() {
            continue;
        }
        let mut e: Value = serde_json::from_str(l).map_err(|x| x.to_string())?;
        if e.get("type").and_then(|t| t.as_str()) == Some("user") {
            if let Some(msg) = e.get_mut("message").filter(|m| m.is_object()) {
                match msg.get_mut("content") {
                    Some(Value::String(c)) => *c = cut(c),
                    Some(Value::Array(c)) => {
                        for b in c.iter_mut().filter(|b| b.is_object()) {
                            let ty = vtext(vget(b, "type"));
                            if ty == "text" {
                                b["text"] = json!(cut(&vtext(vget(b, "text"))));
                            } else if ty == "tool_result" {
                                match b.get_mut("content") {
                                    Some(Value::String(tc)) => *tc = cut(tc),
                                    Some(Value::Array(tc)) => {
                                        for x in tc.iter_mut().filter(|x| x.is_object() && x["type"] == "text") {
                                            x["text"] = json!(cut(&vtext(vget(x, "text"))));
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if e.get("sessionId").is_some() {
            e["sessionId"] = json!(new_id);
        }
        out.push(dumps_noascii(&e, None));
    }
    Ok((out, n, chars))
}

pub const SURGERY_MODES: [&str; 3] = ["off", "shadow", "on"];

pub fn session_surgery_path() -> String {
    join(&[&home_dir(), "session_surgery.json"])
}

pub fn session_surgery_log_path() -> String {
    join(&[&home_dir(), "session_surgery_log.jsonl"])
}

/// The swarm compactor's switch, per machine (--session-surgery off|shadow|on); shadow is the default. LLM_HARNESS_SESSION_SURGERY overrides it (tests).
pub fn session_surgery() -> String {
    // Comment (decision): owner 2026-12-13: editing a worker's context is the one experimental part a test cannot judge, and watching it with a second model is too costly, so it first only measures during normal swarm use
    let e = std::env::var("LLM_HARNESS_SESSION_SURGERY").unwrap_or_default().to_lowercase();
    if SURGERY_MODES.contains(&e.as_str()) {
        return e;
    }
    let mode = vtext(vget(&load_json(Path::new(&session_surgery_path()), json!({})), "mode"));
    if SURGERY_MODES.contains(&mode.as_str()) { mode } else { "shadow".into() }
}

/// The context the host last sent for a Claude Code session, in tokens, from the last assistant message's usage (input, cache read and cache write), or None.
pub fn session_context_tokens(lines: &[String]) -> Option<i64> {
    for l in lines.iter().rev() {
        if l.trim().is_empty() {
            continue;
        }
        let Ok(e) = serde_json::from_str::<Value>(l) else { continue };
        if !e.is_object() {
            continue;
        }
        let m = vget(&e, "message");
        if truthy(m) && !m.is_object() {
            continue;
        }
        let u = vget(m, "usage");
        if truthy(u) && !u.is_object() {
            continue;
        }
        if truthy(u) {
            return Some(["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"].iter().map(|k| { let v = vget(u, k); if truthy(v) { py_int(v) } else { 0 } }).sum());
        }
    }
    None
}

fn or_q(v: &Value) -> String {
    if truthy(v) { py_str(v) } else { "?".into() }
}

/// What the shadow and real compactions measured so far: wakes, how many a compaction would have paid on, characters cut, and their share of the history.
pub fn session_surgery_report(path: Option<&str>) -> String {
    let path = path.map(String::from).unwrap_or_else(session_surgery_log_path);
    let recs: Vec<Value> = std::fs::read_to_string(&path).ok().and_then(|t| t.lines().filter(|l| !l.trim().is_empty()).map(serde_json::from_str::<Value>).collect::<Result<Vec<_>, _>>().ok()).unwrap_or_default();
    if recs.is_empty() {
        return format!("SESSION SURGERY LOG: empty; each claude-code swarm worker's wake adds a line (mode now {})", session_surgery());
    }
    let kind = |r: &Value| { let k = vtext(vget(r, "kind")); if r.get("kind").is_none() { "worker".to_string() } else { k } };
    let wakes: Vec<&Value> = recs.iter().filter(|r| kind(r) == "worker").collect();
    let chats: Vec<&Value> = recs.iter().filter(|r| kind(r) == "chat").collect();
    let who = |g: &[&Value]| g.iter().map(|r| or_q(vget(r, "worker"))).collect::<std::collections::HashSet<_>>().len();
    let mut out = vec![format!("SESSION SURGERY LOG ({path}, mode now {}): {} swarm worker wake(s) of {} worker(s), {} ordinary chat prompt(s) of {} chat(s); {} in shadow, {} trimmed for real",
        session_surgery(), wakes.len(), who(&wakes), chats.len(), who(&chats), recs.iter().filter(|r| r["mode"] == "shadow").count(), recs.iter().filter(|r| truthy(vget(r, "done"))).count())];
    let num = |r: &Value, k: &str| { let v = vget(r, k); if truthy(v) { py_int(v) } else { 0 } };
    for (label, group) in [("swarm workers", &wakes), ("ordinary chats", &chats)] {
        if group.is_empty() {
            continue;
        }
        let worth: Vec<&&Value> = group.iter().filter(|r| truthy(vget(r, "worth"))).collect();
        let cut: i64 = worth.iter().map(|r| num(r, "chars")).sum();
        let hist: i64 = worth.iter().map(|r| num(r, "history_chars")).sum();
        out.push(format!("  {label}: a compaction would have paid on {} of {}: {cut} characters of old rule prints cut (about {} tokens), {} of those histories",
            worth.len(), group.len(), cut.div_euclid(4), if hist != 0 { format!("{:.0}%", 100.0 * cut as f64 / hist as f64) } else { "an unknown share".into() }));
    }
    for r in &recs[recs.len().saturating_sub(10)..] {
        let at = vget(r, "at");
        let ct = vget(r, "context_tokens");
        out.push(format!("  {} {} {} {}: {} print(s), {} characters of {}, context {} tokens, idle {}s{}",
            strftime("%m-%d %H:%M", &localtime(if truthy(at) { py_float(at) } else { 0.0 })), py_str(vget(r, "mode")), if r.get("kind").is_none() { "worker".to_string() } else { py_str(&r["kind"]) },
            or_q(vget(r, "worker")), num(r, "blocks"), num(r, "chars"), or_q(vget(r, "history_chars")), if ct.is_null() { "?".to_string() } else { py_str(ct) },
            { let v = vget(r, "idle"); if truthy(v) { py_float(v).trunc() as i64 } else { 0 } }, if truthy(vget(r, "worth")) { " (would pay)" } else { "" }));
    }
    out.join("\n")
}

pub fn session_surgery_log(rec: &Value) {
    makedirs(&home_dir());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(session_surgery_log_path()) {
        let _ = writeln!(f, "{}", dumps(rec, None, false));
    }
}

fn read_lines(p: &str) -> Option<Vec<String>> {
    std::fs::read_to_string(p).ok().map(|t| t.lines().map(String::from).collect())
}

fn mtime(p: &str) -> f64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// At each prompt of an ordinary Claude Code auto-shell chat (the --new-turn hook): measure, read-only, what a cut of old standing-rule prints would remove from its session and log it (kind chat). Silent; never raises.
pub fn session_surgery_chat(hid: &str, name: Option<&str>, now_t: Option<f64>) -> Option<Value> {
    // Comment (decision): owner 2026-12-13: shadow data should come from everyday solo chats too, not only from swarm worker wakes
    let mode = session_surgery();
    if mode == "off" || hid.is_empty() || std::env::var("LLM_HARNESS_AGENT").unwrap_or_default() != "claude-code" || std::env::var("LLM_HARNESS_NO_COMPACT").map(|v| !v.is_empty()).unwrap_or(false) {
        return None;
    }
    let src = claude_session_file(hid)?;
    let lines = read_lines(&src)?;
    let (_out, n, chars) = compact_strip(&lines, &COMPACT_L1_RE, COMPACT_MARK, hid).ok()?;
    let idle = now_t.unwrap_or_else(now) - mtime(&src);
    let rec = json!({"at": now(), "mode": mode, "kind": "chat", "worker": name.map(String::from).unwrap_or_else(|| format!("chat {}", cprefix(hid, 8))), "session": hid, "blocks": n, "chars": chars,
        "history_chars": lines.iter().map(|l| clen(l)).sum::<usize>(), "context_tokens": session_context_tokens(&lines), "idle": idle.round() as i64,
        "worth": n > 0 && (chars >= COMPACT_MIN_CHARS || idle >= COMPACT_COLD_S), "done": false});
    session_surgery_log(&rec);
    Some(rec)
}

/// User-only command: harness.py --session-surgery [off | shadow | on | report].
pub fn session_surgery_cli() {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let i = args.iter().position(|a| a == "--session-surgery").unwrap_or(0);
    let word = args.get(i + 1).filter(|a| !a.starts_with("--")).map(|a| a.to_lowercase()).unwrap_or_default();
    if word == "report" {
        println!("{}", session_surgery_report(None));
        return;
    }
    if !word.is_empty() && !SURGERY_MODES.contains(&word.as_str()) {
        println!("usage: harness.py --session-surgery [off | shadow | on | report]");
        return;
    }
    if !word.is_empty() {
        makedirs(&home_dir());
        let _ = save_json(Path::new(&session_surgery_path()), &json!({"mode": word, "at": now()}));
    }
    let mode = session_surgery();
    let what = match mode.as_str() {
        "off" => "a woken swarm worker resumes its own session and nothing is measured",
        "shadow" => "each claude-code worker wake measures what a compaction would cut and logs it (--session-surgery report), but resumes the original session",
        _ => "a woken claude-code worker resumes on a copy of its session with old standing-rule prints cut, the original kept for a rollback",
    };
    println!("SESSION SURGERY IS {} on this machine: {what}", mode.to_uppercase());
}

/// Before a claude-code worker is resumed, by the session-surgery switch: shadow measures and logs, on resumes a trimmed copy when that pays, off does nothing. The original stays for a rollback. -> (the session id to resume, a note or None).
pub fn swarm_compact(w: &mut Value, sid: &str, now_t: Option<f64>, name: Option<&str>) -> (String, Option<String>) {
    let mode = session_surgery();
    if w["host"] != "claude-code" || std::env::var("LLM_HARNESS_NO_COMPACT").map(|v| !v.is_empty()).unwrap_or(false) || mode == "off" {
        return (sid.into(), None);
    }
    let Some(src) = claude_session_file(sid) else { return (sid.into(), None) };
    let new = uuid4();
    let lines = match std::fs::read_to_string(&src) {
        Ok(t) => t.lines().map(String::from).collect::<Vec<_>>(),
        Err(e) => return (sid.into(), Some(format!("not compacted: {}", py_oserror(&e, &src)))),
    };
    let (out, n, chars) = match compact_strip(&lines, &COMPACT_L1_RE, COMPACT_MARK, &new) {
        Ok(r) => r,
        Err(e) => return (sid.into(), Some(format!("not compacted: {e}"))),
    };
    let idle = now_t.unwrap_or_else(now) - mtime(&src);
    // Comment (decision): each cut makes the host process the history after the first cut again, once (experiment 3: 8,411 tokens written against 110), so it waits for a batch worth that, unless the cache has expired anyway
    let worth = n > 0 && (chars >= COMPACT_MIN_CHARS || idle >= COMPACT_COLD_S);
    let history_chars: usize = lines.iter().map(|l| clen(l)).sum();
    let wname = name.map(|s| json!(s)).unwrap_or_else(|| vget(w, "name").clone());
    let rec = json!({"at": now(), "mode": mode, "kind": "worker", "worker": wname, "session": sid, "blocks": n, "chars": chars, "history_chars": history_chars,
        "context_tokens": session_context_tokens(&lines), "idle": idle.round() as i64, "worth": worth, "done": worth && mode == "on"});
    session_surgery_log(&rec);
    if mode == "shadow" {
        let note = (n > 0).then(|| format!("shadow: a compaction would cut {n} standing-rule print(s), {chars} of {history_chars} characters{}; resumed on the original (--session-surgery report sums them up)", if worth { "" } else { ", too little to pay yet" }));
        return (sid.into(), note);
    }
    if !worth {
        return (sid.into(), None);
    }
    let dst = join(&[&dirname(&src), &format!("{new}.jsonl")]);
    if let Ok(mut f) = std::fs::File::create(&dst) {
        let _ = f.write_all(format!("{}\n", out.join("\n")).as_bytes());
    }
    if !w.get("compactions").map(|c| c.is_array()).unwrap_or(false) {
        w["compactions"] = json!([]);
    }
    w["compactions"].as_array_mut().unwrap().push(json!({"from": sid, "to": new, "at": now(), "blocks": n, "chars": chars}));
    (new.clone(), Some(format!("compacted: {n} standing-rule print(s) cut ({chars} characters) into a copy, session {new}; the original {sid} is kept")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compactor_pieces() {
        let s = "a\n=== L1 CONTRACT (standing rules; x) ===\nrule 1\nrule 2\n=== NEXT ===\nb";
        let sp = COMPACT_L1_RE(s);
        assert_eq!(sp.len(), 1);
        assert_eq!(&s[sp[0].0..sp[0].1], "=== L1 CONTRACT (standing rules; x) ===\nrule 1\nrule 2\n");
        assert_eq!(COMPACT_L1_RE("=== L1 CONTRACT (standing rules\nr\nlast"), vec![(0, 38)]);
        assert!(COMPACT_L1_RE("=== L1 CONTRACT (standing rules no newline").is_empty());
        let lines = vec![
            json!({"type": "user", "sessionId": "old", "message": {"content": [{"type": "tool_result", "content": s}]}}).to_string(),
            json!({"type": "assistant", "sessionId": "old", "message": {"content": s, "usage": {"input_tokens": 3, "cache_read_input_tokens": 4}}}).to_string(),
        ];
        let (out, n, chars) = compact_strip(&lines, &COMPACT_L1_RE, "M\n", "new").unwrap();
        assert_eq!(n, 1);
        assert_eq!(chars, 54 - 2);
        assert!(out[0].contains("a\\nM\\n=== NEXT"));
        assert!(out[1].contains("rule 1") && out[1].contains("\"sessionId\": \"new\""));
        assert_eq!(session_context_tokens(&lines), Some(7));
        assert!(compact_strip(&["{bad".to_string()], &COMPACT_L1_RE, "M", "n").is_err());
        assert_eq!(SWARM_RESUME["codex"][6], "resume");
    }
}
