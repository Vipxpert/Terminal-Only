// /llm_harness/rust/crates/harness-core/src/engine/r4/mode.rs
//! harness.py L21995-22168: inspect mode, where harness state lives (set_mode, a worktree's .git file), and how a checkout of the harness's own repository is treated (clone role).

use super::stubs::{home_dir, print};
use super::workspace::{expanduser, user_home};
use crate::engine::common::{normcase, sha1_hex};
use crate::engine::r1::pyos::{os_path_abspath, os_path_basename, os_path_isabs, os_path_isfile, os_path_join, os_path_normpath, os_path_realpath};
use crate::engine::r1::stubs::home_lock;

// Comment: harness.py L21986 INSPECT_DIR = "", set by --inspect; '' when not inspecting
pub static INSPECT_DIR: crate::engine::r1::consts::Global = std::sync::LazyLock::new(|| std::sync::RwLock::new(String::new()));
use crate::engine::r1::{gset, gv, load_json, run_git, save_json, CONFIG_PATH, GIT_DIR, GOAL_PATH, GRAPH_PATH, HARNESS_DIR, HISTORY_DIR, MODE, SHARED_DIR, STATE_PATH, TREE_HASHES_PATH, WORKSPACE_NOTES_DIR, WORKSPACE_NOTES_PATH};
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Mutex;

pub fn inspect_registry_path() -> String {
    os_path_join(&[&user_home(), ".llm_harness", "inspect.json"])
}

/// '<folder name, 30 safe characters>-<10 hex of sha1(full)>', the per-folder state folder name of inspect mode and user clones.
fn folder_key(full: &str) -> String {
    let safe: String = Regex::new(r"[^A-Za-z0-9_.-]+").unwrap().replace_all(&os_path_basename(full), "-").chars().take(30).collect();
    format!("{}-{}", safe, &sha1_hex(full.as_bytes())[..10])
}

fn set_env(k: &str, v: &str) {
    #[allow(unused_unsafe)]
    unsafe {
        std::env::set_var(k, v)
    }
}

/// In a folder the user put in inspect mode (--inspect on <folder>), every piece of harness state lives under ~/.llm_harness/inspect/<name>-<id>/ and nothing is written in the project.
pub fn apply_inspect() {
    crate::engine::r1::consts::gset(&INSPECT_DIR, "");
    let full = normcase(&os_path_abspath("."));
    if !load_json(&inspect_registry_path(), json!({})).get(&full).map_or(false, crate::engine::r1::truthy) {
        return;
    }
    let d = os_path_join(&[&user_home(), ".llm_harness", "inspect", &folder_key(&full)]);
    let _ = std::fs::create_dir_all(&d);
    crate::engine::r1::consts::gset(&INSPECT_DIR, &d);
    for g in [&HARNESS_DIR, &SHARED_DIR, &WORKSPACE_NOTES_DIR] {
        gset(g, &d);
    }
    gset(&HISTORY_DIR, &os_path_join(&[&d, "history"]));
    gset(&STATE_PATH, &os_path_join(&[&d, "state.json"]));
    gset(&CONFIG_PATH, &os_path_join(&[&d, "config.json"]));
    gset(&GRAPH_PATH, &os_path_join(&[&d, "graph.json"]));
    gset(&WORKSPACE_NOTES_PATH, &os_path_join(&[&d, "notes.md"]));
    gset(&GOAL_PATH, &os_path_join(&[&d, "goal.md"]));
    // Comment (constraint): the automatic upstream fetch writes into .git, and git status may refresh .git/index unless optional locks are off; inspect mode must touch neither
    set_env("LLM_HARNESS_FETCH", "off");
    set_env("GIT_OPTIONAL_LOCKS", "0");
}

/// --inspect on|off <folder>: the user's own switch, kept on this machine outside every project; no directive reaches it.
pub fn inspect_cli() {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).filter(|a| a != "--inspect").collect();
    if args.len() != 2 || !["on", "off"].contains(&args[0].to_lowercase().as_str()) || !Path::new(&expanduser(&args[1])).is_dir() {
        print("usage: harness.py --inspect on|off <existing project folder>");
        return;
    }
    let full = normcase(&os_path_abspath(&expanduser(&args[1])));
    let mut reg = load_json(&inspect_registry_path(), json!({}));
    if !reg.is_object() {
        reg = json!({});
    }
    let on = args[0].to_lowercase() == "on";
    if on {
        reg[full.as_str()] = json!(true);
    } else if let Some(o) = reg.as_object_mut() {
        o.remove(&full);
    }
    let _ = std::fs::create_dir_all(crate::engine::r1::pyos::os_path_dirname(&inspect_registry_path()));
    save_json(&inspect_registry_path(), &reg);
    print(&format!("inspect mode {} for {}: {}", args[0].to_lowercase(), full, if on { "the harness keeps all its state under ~/.llm_harness/inspect and refuses edits, @RUN, git changes and undo there" } else { "the harness writes its usual state in the project again" }));
}

fn first_line(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|t| t.split('\n').next().unwrap_or("").trim().to_string())
}

/// (git folder, common git folder) of a worktree, read from its .git file ('gitdir: <path>') and that folder's commondir file, without running git; None when root/.git is not such a file.
pub fn gitfile_dirs(root: &str) -> Option<(String, String)> {
    let line = first_line(&os_path_join(&[root, ".git"]))?;
    let gd = line.strip_prefix("gitdir:")?.trim().to_string();
    let gd = if os_path_isabs(&gd) { gd } else { os_path_normpath(&os_path_join(&[root, &gd])) };
    let mut common = gd.clone();
    if let Some(c) = first_line(&os_path_join(&[&gd, "commondir"])).filter(|c| !c.is_empty()) {
        common = if os_path_isabs(&c) { c } else { os_path_normpath(&os_path_join(&[&gd, &c])) };
    }
    Some((gd, common))
}

/// git mode keeps harness state in the checkout's git folder (llm_harness/), no-git mode in .llm_harness next to the notes. In a git worktree the numbering and its lock live in the repository's common git folder, shared by every worktree; sessions, scopes, the undo journal and saved runs stay with each worktree, because each has its own files.
pub fn set_mode(mode: &str) {
    gset(&MODE, mode);
    let (mut git_dir, mut common) = (".git".to_string(), ".git".to_string());
    if mode == "git" {
        let mut err = String::new();
        match std::process::Command::new("git").args(["rev-parse", "--git-dir", "--git-common-dir"]).output() {
            Ok(r) => {
                // Comment (invariant): git prints one path per line and a path may hold spaces, so split on lines, never on whitespace
                let out: Vec<String> = String::from_utf8_lossy(&r.stdout).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
                if out.len() == 2 {
                    (git_dir, common) = (out[0].clone(), out[1].clone());
                } else {
                    err = String::from_utf8_lossy(&r.stderr).trim().to_string();
                }
            }
            Err(e) => err = e.to_string(),
        }
        // Comment (workaround): in a worktree .git is a file, so the ".git" fallback put state at .git/llm_harness, which cannot be made (an antigravity swarm worker on an SSHFS drive died on it with WinError 5 when git rev-parse failed there); read the worktree's gitdir pointer without git instead
        if git_dir == ".git" && os_path_isfile(".git") {
            if let Some(found) = gitfile_dirs(".") {
                (git_dir, common) = found;
                let first: String = err.lines().next().unwrap_or("no output").chars().take(200).collect();
                print(&format!("[GIT] git rev-parse failed in this worktree ({}), so the harness read its .git file instead: git folder {}", first, git_dir));
            }
        }
    }
    gset(&GIT_DIR, &git_dir);
    let notes = gv(&WORKSPACE_NOTES_DIR);
    let harness = if mode == "git" { os_path_join(&[&git_dir, "llm_harness"]) } else { notes.clone() };
    let shared = if mode == "git" { os_path_join(&[&common, "llm_harness"]) } else { notes };
    gset(&HARNESS_DIR, &harness);
    gset(&SHARED_DIR, &shared);
    gset(&HISTORY_DIR, &os_path_join(&[&harness, "history"]));
    gset(&STATE_PATH, &os_path_join(&[&shared, "state.json"]));
    gset(&CONFIG_PATH, &os_path_join(&[&harness, "config.json"]));
    gset(&GRAPH_PATH, &os_path_join(&[&harness, "graph.json"]));
    apply_inspect();
    apply_clone_role();
}

/// CLONE_ROLE: contributor, user, or '' outside a checkout of the harness's repository.
pub static CLONE_ROLE: Mutex<String> = Mutex::new(String::new());

pub fn roles_path() -> String {
    os_path_join(&[&home_dir(), "roles.json"])
}

/// Whether root is a checkout of the harness's own repository (the folder an install comes from).
pub fn is_harness_clone(root: &str) -> bool {
    ["harness.py", "workflow_commands.txt", "run.cmd", "run.sh"].iter().all(|f| os_path_isfile(&os_path_join(&[root, f]))) && Path::new(&os_path_join(&[root, "knowledge"])).is_dir()
}

/// contributor or user, for a checkout of the harness's repository on this machine: the role set with --role, else contributor when origin is on GitHub under the account pinned here, or when the upstream already holds harness memory this machine's git identity committed (a contributor's pushed memory); else user.
pub fn clone_role(root: &str) -> String {
    let full = normcase(&os_path_realpath(root));
    if let Some(c) = load_json(&roles_path(), json!({})).get(&full).and_then(Value::as_str).filter(|c| *c == "contributor" || *c == "user") {
        return c.to_string();
    }
    let origin = run_git(&["remote", "get-url", "origin"]).1;
    let m = Regex::new(r"github\.com[:/]+([^/\s]+)/").unwrap().captures(&origin).map(|c| c[1].to_string());
    let pinned = run_git(&["config", "--get", "credential.https://github.com.username"]).1.trim().to_string();
    if let Some(owner) = m.filter(|_| !pinned.is_empty()) {
        if owner.to_lowercase() == pinned.to_lowercase() {
            return "contributor".into();
        }
    }
    // Comment (constraint): git var gives the identity commits really get, GIT_AUTHOR_EMAIL included (the trust sandbox sets it), which user.email alone misses
    let ident = run_git(&["var", "GIT_AUTHOR_IDENT"]).1;
    let email = Regex::new(r"<([^>]*)>").unwrap().captures(&ident).map_or(String::new(), |c| c[1].trim().to_string());
    // Comment (decision): only memory the upstream already has counts, so a user whose harness committed memory locally (the failure this fixes) is not taken for a contributor
    // Comment (workaround): checked against @{u} alone, a contributor on a branch with no upstream (every trust checkpoint branch) was taken for a user from 2026-12-12 to 12-13, so the chats there silently lost the committed notes and tree hashes; any remote-tracking branch counts
    if !email.is_empty() && !run_git(&["log", "-1", "--format=%H", &format!("--author=<{}>", email), "--remotes", "--", crate::storage::NEW_DIR, crate::storage::OLD_DIR]).1.trim().is_empty() {
        return "contributor".into();
    }
    "user".into()
}

fn notes_in(d: &str) {
    gset(&WORKSPACE_NOTES_DIR, d);
    gset(&WORKSPACE_NOTES_PATH, &os_path_join(&[d, "notes.md"]));
    gset(&GOAL_PATH, &os_path_join(&[d, "goal.md"]));
    gset(&TREE_HASHES_PATH, &os_path_join(&[d, "tree_hashes.json"]));
}

/// In a user's checkout of the harness's repository (clone_role), the project memory lives in the harness home, so it is never committed there and the owner's tracked goal and notes are never shown as this user's; a contributor's checkout keeps .llm_harness as any project does (docs/plan-isolation.md).
pub fn apply_clone_role() {
    if *CLONE_ROLE.lock().unwrap() == "user" {
        notes_in(crate::storage::project_dir_name(Path::new(".")));
    }
    CLONE_ROLE.lock().unwrap().clear();
    if !crate::engine::r1::consts::gv(&INSPECT_DIR).is_empty() || gv(&MODE) != "git" || !is_harness_clone(".") {
        return;
    }
    // Comment (decision): a user's harness committed memory onto main in their clone of the harness, so the update's pull --ff-only failed and setup suggested git reset --hard (owner, 2026-12-09)
    let role = clone_role(".");
    *CLONE_ROLE.lock().unwrap() = role.clone();
    if role != "user" {
        return;
    }
    let full = normcase(&os_path_realpath("."));
    let d = os_path_join(&[&home_dir(), "clones", &folder_key(&full)]);
    let _ = std::fs::create_dir_all(&d);
    notes_in(&d);
}

/// --role contributor|user|auto <harness folder>: the user's own switch for how the harness treats a checkout of its repository on this machine (clone_role); auto goes back to detection.
pub fn role_cli() -> i32 {
    // Comment (workaround): sent from a chat as '@DESK --role contributor <folder>' (2026-12-13), the desk added its own options to the command line, so taking every other word gave a usage error; the two words after --role are its arguments
    let argv: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().collect();
    let i = argv.iter().position(|a| a == "--role").unwrap_or(argv.len());
    let args: Vec<String> = argv.iter().skip(i + 1).take(2).cloned().collect();
    if args.len() != 2 || !["contributor", "user", "auto"].contains(&args[0].to_lowercase().as_str()) || !Path::new(&expanduser(&args[1])).is_dir() {
        print("usage: harness.py --role contributor|user|auto <harness folder>");
        return 1;
    }
    let (role, full) = (args[0].to_lowercase(), normcase(&os_path_realpath(&expanduser(&args[1]))));
    {
        let _lock = home_lock("role_cli");
        let mut reg = load_json(&roles_path(), json!({}));
        if !reg.is_object() {
            reg = json!({});
        }
        if role == "auto" {
            reg.as_object_mut().unwrap().remove(&full);
        } else {
            reg[full.as_str()] = json!(role);
        }
        let _ = std::fs::create_dir_all(home_dir());
        save_json(&roles_path(), &reg);
    }
    let what = match role.as_str() {
        "auto" => "detected again on each run (contributor when origin is under the GitHub account pinned there, or its upstream holds memory you committed)",
        "user" => "user: the harness keeps its memory for this folder in your harness home and never commits it there",
        _ => "contributor: the harness keeps and commits its memory in .llm_harness there, as in any project",
    };
    print(&format!("role for {}: {}", full, what));
    0
}

/// Return the local default branch name for this harness checkout (from origin/HEAD, else local main/master), or '' if unknown.
pub fn _harness_default_branch() -> String {
    let (code, out, _) = run_git(&["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"]);
    if code == 0 && !out.trim().is_empty() {
        let o = out.trim();
        let cand = o.split_once('/').map_or(o, |x| x.1);
        if !cand.is_empty() && run_git(&["show-ref", "--verify", "--quiet", &format!("refs/heads/{}", cand)]).0 == 0 {
            return cand.to_string();
        }
    }
    for cand in ["main", "master"] {
        if run_git(&["show-ref", "--verify", "--quiet", &format!("refs/heads/{}", cand)]).0 == 0 {
            return cand.to_string();
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn gitfile_clone_and_key_match_python() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let base = std::env::temp_dir().join("r4_gitfile");
        let _ = std::fs::remove_dir_all(&base);
        let wt = base.join("wt");
        let gd = base.join("main").join(".git").join("worktrees").join("wt");
        std::fs::create_dir_all(&wt).unwrap();
        std::fs::create_dir_all(&gd).unwrap();
        std::fs::write(wt.join(".git"), "gitdir: ../main/.git/worktrees/wt\r\n").unwrap();
        std::fs::write(gd.join("commondir"), "../..\n").unwrap();
        let other = base.join("plain");
        std::fs::create_dir_all(other.join(".git")).unwrap();
        let dirs = [wt.to_string_lossy().to_string(), other.to_string_lossy().to_string(), base.join("none").to_string_lossy().to_string()];
        let py = format!("import sys, json, re, hashlib, os; sys.path.insert(0, {:?}); import harness as h\nds = json.loads({:?})\nfull = 'C:/x/My Folder (2)/\u{e9}t\u{e9}'\nprint(json.dumps([[h.gitfile_dirs(d) for d in ds], h.is_harness_clone({:?}), h.is_harness_clone(ds[0]), re.sub(r'[^A-Za-z0-9_.-]+', '-', os.path.basename(full))[:30] + '-' + hashlib.sha1(full.encode('utf-8')).hexdigest()[:10]]))", root, json!(dirs).to_string(), root);
        let Ok(out) = Command::new("python3").arg("-c").arg(&py).output() else { return };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let got: Vec<Value> = dirs.iter().map(|d| json!(gitfile_dirs(d))).collect();
        assert_eq!(json!(got), want[0], "gitfile_dirs");
        assert_eq!(json!(is_harness_clone(root)), want[1]);
        assert_eq!(json!(is_harness_clone(&dirs[0])), want[2]);
        assert_eq!(json!(folder_key("C:/x/My Folder (2)/\u{e9}t\u{e9}")), want[3], "folder_key");
    }
}
