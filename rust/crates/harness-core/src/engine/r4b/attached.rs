// /llm_harness/rust/crates/harness-core/src/engine/r4b/attached.rs
// harness.py 25305-25515: attached folders (reads, the edit context with its journal outside the folder, undo, routed edits and the guard that routes or refuses them) and timed.

use super::stubs::*;
#[allow(unused_imports)]
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use crate::engine::r3::*;
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{LazyLock, Mutex};

pub static ATTACH_REF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)^\s*([A-Za-z0-9_.-]+)::\s*(.*)$").unwrap());

fn attached_folders() -> Value {
    vget(&load_json(Path::new(&folders_path()), json!({"folders": {}})), "folders").clone()
}

fn folder_key(folders: &Value, name: &str) -> Option<String> {
    folders.as_object()?.keys().find(|k| k.to_lowercase() == name.to_lowercase()).cloned()
}

/// The state folder outside an attached folder: peer_dir()/inspect/<name>-<hash>.
fn attached_state_dir(target: &str) -> String {
    static NON: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^A-Za-z0-9_.-]+").unwrap());
    let base = NON.replace_all(basename(target), "-").to_string();
    let d = join(&[&peer_dir(), "inspect", &format!("{}-{}", cprefix(&base, 30), &sha1_hex(normcase(target).as_bytes())[..10])]);
    let _ = crate::storage::make_dirs(&d);
    d
}

type Glob = &'static crate::engine::r1::consts::Global;

/// Puts the saved globals and the working folder back when dropped (Python's finally).
struct Restore {
    saved: Vec<(Glob, String)>,
    cwd: std::path::PathBuf,
    git_locks: Option<Option<String>>,
}

impl Drop for Restore {
    fn drop(&mut self) {
        let _ = std::env::set_current_dir(&self.cwd);
        for (gl, v) in &self.saved {
            crate::engine::r1::consts::gset(gl, v);
        }
        match &self.git_locks {
            Some(None) => std::env::remove_var("GIT_OPTIONAL_LOCKS"),
            Some(Some(v)) => std::env::set_var("GIT_OPTIONAL_LOCKS", v),
            None => {}
        }
    }
}

fn set(gl: Glob, v: &str) {
    crate::engine::r1::consts::gset(gl, v);
}

fn mode_here() -> &'static str {
    if isfile(&join(&[".git", "HEAD"])) || isfile(".git") { "git" } else { "nogit" }
}

/// Run one read directive inside an attached folder when its argument starts with 'name::'; any other argument runs as before.
// Comment (workaround): Python passed the directive function and its extra arguments; here f takes the argument and carries the rest itself
pub fn attached_read(f: &dyn Fn(&str), arg: &str) {
    let Some(m) = ATTACH_REF.captures(arg) else { return f(arg) };
    let (name, rest) = (m[1].to_string(), m[2].to_string());
    let folders = attached_folders();
    let key = folder_key(&folders, &name);
    let ok = key.as_ref().map(|k| isdir(vget(vget(&folders, k), "path").as_str().unwrap_or(""))).unwrap_or(false);
    // Comment (decision): PM-133 (2026-12-23): a leader reviewing a worker's change had to ask the worker to print its files, since the worker's worktree is outside the leader's folder; its own workers' worktrees read as '<worker>::/path' without an attach, read-only like an inspect folder
    let me = CURRENT_SESSION.lock().unwrap().clone().unwrap_or_default();
    let worker = if ok { None } else { worker_tree(&load_json(Path::new(&swarm_path()), json!({})), &me, &name).filter(|(_, t)| isdir(t)) };
    if !ok && worker.is_none() {
        println!("\n=== ATTACHED FOLDER: {name} (REFUSED) ===");
        println!("  [ATTACH REFUSED] no attached folder named '{name}', nor a swarm worker of this session (see @ATTACH list; only the user's answer at the terminal attaches one)");
        return;
    }
    let (key, target, mode) = match worker {
        Some((k, t)) => (k, abspath(&t), "this leader's worker, read-only".to_string()),
        None => {
            let k = key.unwrap();
            let t = abspath(vget(vget(&folders, &k), "path").as_str().unwrap_or(""));
            let md = py_str(vget(vget(&folders, &k), "mode"));
            (k, t, md)
        }
    };
    let names: [Glob; 11] = [&MODE, &HARNESS_DIR, &SHARED_DIR, &HISTORY_DIR, &STATE_PATH, &CONFIG_PATH, &GRAPH_PATH, &WORKSPACE_NOTES_DIR, &WORKSPACE_NOTES_PATH, &GOAL_PATH, &INSPECT_DIR];
    let saved: Vec<(Glob, String)> = names.iter().map(|gl| (*gl, g(gl))).collect();
    // Comment (constraint): harness state paths are relative to the current folder, so reading inside an attached folder must first point every state path at a folder outside it, or the inspection log and the lock would create .git/llm_harness there
    let d = attached_state_dir(&target);
    let _restore = Restore { saved, cwd: std::env::current_dir().unwrap_or_default(), git_locks: Some(env("GIT_OPTIONAL_LOCKS")) };
    if std::env::set_current_dir(&target).is_err() {
        return;
    }
    set(&MODE, mode_here());
    for gl in [&INSPECT_DIR, &HARNESS_DIR, &SHARED_DIR, &WORKSPACE_NOTES_DIR] {
        set(gl, &d);
    }
    set(&HISTORY_DIR, &join(&[&d, "history"]));
    set(&STATE_PATH, &join(&[&d, "state.json"]));
    set(&CONFIG_PATH, &join(&[&d, "config.json"]));
    set(&GRAPH_PATH, &join(&[&d, "graph.json"]));
    set(&WORKSPACE_NOTES_PATH, &join(&[&d, "notes.md"]));
    set(&GOAL_PATH, &join(&[&d, "goal.md"]));
    std::env::set_var("GIT_OPTIONAL_LOCKS", "0");
    println!("\n=== ATTACHED FOLDER: {} ({}) -> {} ===", key, mode, target);
    f(&rest);
}

/// The swarm worker of `me` named `name` (any case): its roster name and worktree, while it is not closed.
fn worker_tree(roster: &Value, me: &str, name: &str) -> Option<(String, String)> {
    let (k, w) = roster.as_object()?.iter().find(|(k, _)| k.eq_ignore_ascii_case(name))?;
    if me.is_empty() || w["leader"] != me || w["state"] == "closed" {
        return None;
    }
    let t = vtext(vget(w, "worktree"));
    (!t.is_empty()).then(|| (k.clone(), t))
}

#[cfg(test)]
mod worker_read_tests {
    use super::*;

    #[test]
    fn a_leader_reads_only_its_own_open_workers_worktrees() {
        let r = json!({"Dev": {"leader": "lead", "state": "running", "worktree": "/w/dev"}, "old": {"leader": "lead", "state": "closed", "worktree": "/w/old"}, "x": {"leader": "other", "state": "running", "worktree": "/w/x"}, "nowt": {"leader": "lead", "state": "running"}});
        assert_eq!(worker_tree(&r, "lead", "dev"), Some(("Dev".to_string(), "/w/dev".to_string())));
        assert_eq!(worker_tree(&r, "lead", "old"), None, "a closed worker");
        assert_eq!(worker_tree(&r, "lead", "x"), None, "another leader's worker");
        assert_eq!(worker_tree(&r, "", "dev"), None, "no session");
        assert_eq!(worker_tree(&r, "lead", "nowt"), None, "no worktree");
        assert_eq!(worker_tree(&r, "lead", "none"), None);
    }
}

/// Run edits inside an attached folder: change into it and point the undo journal and the other state paths at a folder outside it, then restore everything.
// Comment (workaround): Python's context manager becomes a call that runs body inside it; WORKSPACE_NOTES_DIR stays as it is, so safe_rel keeps refusing the folder's own .llm_harness
pub fn attached_context(target: &str, body: &mut dyn FnMut(&str)) {
    let names: [Glob; 7] = [&MODE, &HARNESS_DIR, &SHARED_DIR, &HISTORY_DIR, &STATE_PATH, &CONFIG_PATH, &GRAPH_PATH];
    let saved: Vec<(Glob, String)> = names.iter().map(|gl| (*gl, g(gl))).collect();
    // Comment (constraint): the journal and state paths are relative to the current folder, so they must be redirected before the switch or .git/llm_harness would be created in the attached folder
    let d = attached_state_dir(target);
    let _restore = Restore { saved, cwd: std::env::current_dir().unwrap_or_default(), git_locks: None };
    if std::env::set_current_dir(target).is_err() {
        return;
    }
    set(&MODE, mode_here());
    set(&HARNESS_DIR, &d);
    set(&SHARED_DIR, &d);
    set(&HISTORY_DIR, &join(&[&d, "history"]));
    set(&STATE_PATH, &join(&[&d, "state.json"]));
    set(&CONFIG_PATH, &join(&[&d, "config.json"]));
    set(&GRAPH_PATH, &join(&[&d, "graph.json"]));
    body(&d);
}

/// @UNDO <n> | name:: [/path]: undo a script's edits in an attached normal folder; any other spec runs as before.
pub fn undo_attached(spec: &str, state: &mut Value) {
    static RX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*([0-9.\s]+?)\s*\|\s*([A-Za-z0-9_.-]+)::\s*(.*)$").unwrap());
    let Some(m) = RX.captures(spec) else { return run_undo(spec, state) };
    let folders = attached_folders();
    let key = folder_key(&folders, &m[2]);
    let ok = key.as_ref().map(|k| isdir(vget(vget(&folders, k), "path").as_str().unwrap_or(""))).unwrap_or(false);
    if !ok {
        println!("\n=== ATTACHED FOLDER UNDO: {} (REFUSED) ===\n  [ATTACH REFUSED] no attached folder named '{}' (see @ATTACH list)", &m[2], &m[2]);
        return;
    }
    let key = key.unwrap();
    if vget(vget(&folders, &key), "mode").as_str() == Some("inspect") {
        println!("\n=== ATTACHED FOLDER UNDO: {key} (REFUSED) ===\n  [ATTACH REFUSED] folder '{key}' is attached as inspect: nothing was edited there, so there is nothing to undo");
        return;
    }
    let rest = m[3].trim().to_string();
    let n = m[1].trim().to_string();
    attached_context(&abspath(vget(vget(&folders, &key), "path").as_str().unwrap_or("")), &mut |_| {
        println!("\n=== ATTACHED FOLDER UNDO: {key} ===");
        run_undo(&format!("{n}{}", if rest.is_empty() { String::new() } else { format!(" | {rest}") }), state);
    });
}

/// Run the edits the guard routed to normal attached folders, one group per folder, each inside attached_context.
pub fn run_attached_edits(p: &Value, raw_txt: &str) {
    let mut groups: Vec<(String, Vec<Value>)> = vec![];
    for op in vget(p, "attached_ops").as_array().cloned().unwrap_or_default() {
        let k = py_str(vget(&op, "folder_key"));
        match groups.iter_mut().find(|(g, _)| *g == k) {
            Some(e) => e.1.push(op),
            None => groups.push((k, vec![op])),
        }
    }
    let folders = attached_folders();
    for (key, gops) in groups {
        let target = abspath(vget(vget(&folders, &key), "path").as_str().unwrap_or(""));
        if !isdir(&target) {
            println!("\n=== ATTACHED FOLDER EDITS: {key} (REFUSED) ===\n  [ATTACH REFUSED] the folder is gone: {target}");
            continue;
        }
        attached_context(&target, &mut |_| {
            println!("\n=== ATTACHED FOLDER EDITS: {key} -> {target} ===");
            let (hunk_log, files_log) = execute_ops(&mut gops.clone());
            if !files_log.is_empty() {
                save_history(p.as_object().unwrap_or(&serde_json::Map::new()), raw_txt, hunk_log.clone(), files_log.clone());
            }
        });
    }
}

/// Route or refuse every edit whose path starts with 'name::' (an attached folder).
pub fn guard_attached_ops(p: &mut Value) {
    let folders = attached_folders();
    let me = vget(p, "session").as_str().unwrap_or("").to_string();
    let mut ops = vget(p, "ops").as_array().cloned().unwrap_or_default();
    let mut routed: Vec<Value> = vec![];
    for op in ops.iter_mut() {
        if truthy(vget(op, "malformed")) || truthy(vget(op, "blocked")) {
            continue;
        }
        for (idx, field) in ["file", "to"].iter().enumerate() {
            let path = vget(op, field).as_str().unwrap_or("").to_string();
            let Some(m) = ATTACH_REF.captures(&path) else { continue };
            let key = folder_key(&folders, &m[1]);
            let typ = vget(op, "type").as_str().unwrap_or("").to_string();
            let blocked = match &key {
                None => Some(format!("no attached folder named '{}' (see @ATTACH list; only the user's answer at the terminal attaches one)", &m[1])),
                Some(k) if vget(vget(&folders, k), "mode").as_str() == Some("inspect") => Some(format!("folder '{k}' is attached as inspect: it is read-only, so no edit is made in it")),
                Some(_) if !(typ == "hunk" || typ == "new_file") || idx != 0 => Some("in a normal attached folder only @FILE with @HUNK and @NEW_FILE are supported so far (not delete, rename or text replace); nothing was changed".to_string()),
                Some(k) => {
                    let rel = m[2].trim().replace('\\', "/").trim_start_matches('/').to_string();
                    let parts: Vec<&str> = rel.split('/').collect();
                    let canon = format!("{k}::/{rel}");
                    let owner = if rel.is_empty() { None } else { scope_owner(&canon, if me.is_empty() { None } else { Some(me.as_str()) }, Some(op)).0 };
                    if rel.is_empty() || parts.contains(&"..") || parts[0] == ".git" || parts[0] == g(&WORKSPACE_NOTES_DIR) {
                        Some(format!("path '{rel}' leaves the attached folder '{k}' or targets git or harness internals; nothing was changed"))
                    } else if let Some(o) = owner {
                        Some(format!("{canon} is inside session {o}'s scope; tell the user, who can coordinate or --grant it"))
                    } else if !me.is_empty() && !own_scope_covers(&me, &canon) {
                        Some(format!("outside this session's write scope for the attached folder '{k}': claim it first with @SCOPE <aim> | {canon} (no space after the colons) and resend"))
                    } else {
                        op["file"] = json!(rel);
                        op["folder_key"] = json!(k);
                        op["_routed"] = json!(true);
                        routed.push(op.clone());
                        None
                    }
                }
            };
            if let Some(b) = blocked {
                op["blocked"] = json!(b);
            }
            break;
        }
    }
    p["ops"] = Value::Array(ops.into_iter().filter(|o| !truthy(vget(o, "_routed"))).collect());
    p["attached_ops"] = Value::Array(routed);
}

/// Run one read-only directive and print how long it took.
pub fn timed(f: &dyn Fn()) {
    let t = now();
    f();
    println!("  ({}s)", fmt_f(now() - t, 1));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attach_ref() {
        let c = ATTACH_REF.captures("  lib:: /src/a.rs").unwrap();
        assert_eq!((&c[1], &c[2]), ("lib", "/src/a.rs"));
        assert!(ATTACH_REF.captures("/src/a.rs").is_none());
    }
}
