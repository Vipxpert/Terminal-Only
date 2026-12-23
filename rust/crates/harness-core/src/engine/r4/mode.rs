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

/// Give the project's memory folder its new name once when the move is on (storage::MOVE_ON), say what happened, and point the paths at it.
pub fn move_memory_folder() {
    // Comment (invariant): an inspected folder is never written, and in a user's clone of the harness the folder is the owner's tracked memory, which a move would turn into local changes that block the update's pull
    if !crate::storage::MOVE_ON || !gv(&INSPECT_DIR).is_empty() || *CLONE_ROLE.lock().unwrap() == "user" {
        return;
    }
    // Comment (decision): 2026-12-23: when git refused the move's commit (a pre-commit hook), every later run stopped here because the old folder was gone, and the deletions stayed uncommitted for good (rename-qa); a git project with the new folder and old paths still tracked finishes the commit, at the cost of one git call per run in a moved git project
    if !Path::new(crate::storage::OLD_DIR).is_dir() && !(gv(&MODE) == "git" && move_uncommitted(Path::new("."))) {
        return;
    }
    let (moved, lines) = move_locked(Path::new("."), gv(&MODE) == "git");
    for l in &lines {
        print(l);
    }
    if moved {
        notes_in(crate::storage::NEW_DIR);
        if gv(&MODE) != "git" {
            set_mode("nogit");
        }
    }
}

fn git_in(root: &Path, args: &[&str]) -> (i32, String, String) {
    std::process::Command::new("git").arg("-C").arg(root).args(args).output().map_or((-1, String::new(), String::new()), |o| (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).trim().to_string(), String::from_utf8_lossy(&o.stderr).trim().to_string()))
}

/// Move the memory folder at root under the project's move lock (storage::move_lock_path).
fn move_locked(root: &Path, git: bool) -> (bool, Vec<String>) {
    let lock = crate::storage::move_lock_path(root).unwrap_or_else(|| std::path::PathBuf::from(os_path_join(&[&home_dir(), "memory_move.lock"])));
    // Comment (constraint): the lock is never inside the folder being renamed, since Windows refuses to rename a folder with a file open in it; file_lock cannot make the folder its lock is in, and a first run on a machine without it waited 30s and skipped the move
    if let Some(d) = lock.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    match crate::engine::r2::state::file_lock(&lock.to_string_lossy(), "memory folder move") {
        Ok(_held) => move_memory_folder_in(root, git),
        Err(e) => (false, vec![format!("  [MEMORY FOLDER] {} was not moved: {e}", crate::storage::OLD_DIR)]),
    }
}

/// A move made but not committed: the new folder is here while git still tracks paths of the old one.
fn move_uncommitted(root: &Path) -> bool {
    use crate::storage::{NEW_DIR, OLD_DIR};
    !root.join(OLD_DIR).is_dir() && root.join(NEW_DIR).is_dir() && old_in_head(root)
}

/// Whether the last commit still holds files of the old folder.
// Comment (decision): 2026-12-23: a run killed inside the move's commit leaves the move staged, where the index has no old paths left, so asking the index made no later run finish it (rename-qa, 10 of 10); the last commit still has them until the move is committed
fn old_in_head(root: &Path) -> bool {
    !git_in(root, &["ls-tree", "-r", "--name-only", "HEAD", "--", crate::storage::OLD_DIR]).1.is_empty()
}

/// Move the memory folder at root and, in git, commit the move with the ignore files only the move changed: whether it moved, and the lines to print.
fn move_memory_folder_in(root: &Path, git: bool) -> (bool, Vec<String>) {
    use crate::storage::{Moved, NEW_DIR, OLD_DIR};
    let tracked = git && (!git_in(root, &["ls-files", "--", OLD_DIR]).1.is_empty() || old_in_head(root));
    let retry = tracked && move_uncommitted(root);
    // Comment (decision): an ignore file the user had already changed would carry those changes into the harness's commit, so it is left for the user's own commit; on a retry the move has already changed it, so it goes in only when its one change is the move's own lines
    let clean: Vec<&str> = [".gitignore", ".gitattributes"]
        .into_iter()
        .filter(|f| {
            tracked
                && git_in(root, &["ls-files", "--error-unmatch", "--", f]).0 == 0
                && if retry {
                    let head = git_in(root, &["show", &format!("HEAD:{f}")]);
                    head.0 == 0 && std::fs::read_to_string(root.join(f)).is_ok_and(|now| now.trim_end() == crate::storage::renamed_lines(&head.1).trim_end())
                } else {
                    git_in(root, &["diff", "--quiet", "HEAD", "--", f]).0 == 0
                }
        })
        .collect();
    let mut out = Vec::new();
    if retry {
        out.push(format!("  [MEMORY FOLDER] {OLD_DIR} was moved to {NEW_DIR} earlier but git did not take the commit then: committing it now"));
    } else {
        match crate::storage::move_project_dir(root) {
        Ok(Moved::Moved) => out.push(format!("  [MEMORY FOLDER] this project's {OLD_DIR} is now {NEW_DIR}, and .gitignore, .gitattributes and info/exclude have a {NEW_DIR} line beside each {OLD_DIR} line; a machine with an older install still makes {OLD_DIR}, so update the harness there")),
        Ok(Moved::Both) => {
            out.push(format!("  [MEMORY FOLDER] both {NEW_DIR} and {OLD_DIR} hold this project's memory, so neither was moved and the harness uses {NEW_DIR}; a machine with an older install likely made {OLD_DIR} again: update the harness there, move what you still need from {OLD_DIR} into {NEW_DIR}, then delete {OLD_DIR}"));
            return (false, out);
        }
            Ok(Moved::Nothing) => return (false, out),
            Err(e) => return (false, vec![format!("  [MEMORY FOLDER] {e}")]),
        }
    }
    if !tracked {
        return (true, out);
    }
    let mut paths = vec![OLD_DIR, NEW_DIR];
    paths.extend(&clean);
    let branch = git_in(root, &["rev-parse", "--abbrev-ref", "HEAD"]).1;
    let protected = crate::engine::r1::git_ops::git_policy().get("protected").and_then(Value::as_array).is_some_and(|a| a.iter().any(|b| b.as_str() == Some(branch.as_str())));
    let blockers = crate::engine::r1::git::git_blockers();
    let why = if !blockers.is_empty() {
        format!("an unfinished git operation ({})", blockers.join(", "))
    } else if branch == "HEAD" || branch.is_empty() {
        "HEAD is detached".to_string()
    } else if protected {
        format!("{branch} is a protected branch")
    } else {
        String::new()
    };
    let listed = paths.iter().map(|p| format!("/{p}")).collect::<Vec<_>>().join(", ");
    if why.is_empty() {
        // Comment (constraint): a move a killed run left staged has the old folder in neither the folder nor the index, and git add refuses a path that matches nothing there; the commit still names it, since git commit matches paths against the last commit too
        let mut add = vec!["add", "-A", "--"];
        add.extend(paths.iter().filter(|p| root.join(p).exists() || !git_in(root, &["ls-files", "--", p]).1.is_empty()));
        let mut commit = vec!["commit", "-q", "-m", "chore(harness): move the project memory folder to .terminal-only", "--"];
        commit.extend(&paths);
        let added = git_in(root, &add);
        // Comment (constraint): a refusing pre-commit hook stays in force: the commit is never made with --no-verify, and the next run tries again
        let made = if added.0 == 0 { git_in(root, &commit) } else { added };
        if made.0 == 0 {
            out.push(format!("  [MEMORY FOLDER] committed the move ({listed}) as {}", git_in(root, &["rev-parse", "--short", "HEAD"]).1));
            return (!retry, out);
        }
        let mut reset = vec!["reset", "-q", "--"];
        reset.extend(&paths);
        git_in(root, &reset);
        let said = format!("{}\n{}", made.2, made.1).lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").chars().take(160).collect::<String>();
        out.push(format!("  [MEMORY FOLDER] the move is not committed (git refused the commit{}): it is tried again on each run, or commit {listed} together yourself", if said.is_empty() { String::new() } else { format!(": {said}") }));
        return (!retry, out);
    }
    out.push(format!("  [MEMORY FOLDER] the move is not committed ({why}): commit {listed} together"));
    (!retry, out)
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

    #[test]
    fn a_tracked_memory_folder_moves_in_one_commit_and_only_once() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let r = std::env::temp_dir().join(format!("mode_move_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&r);
        std::fs::create_dir_all(r.join(".llm_harness")).unwrap();
        std::fs::write(r.join(".llm_harness/git.json"), r#"{"version": 1, "work_mode": "solo"}"#).unwrap();
        std::fs::write(r.join(".llm_harness/state.lock"), "").unwrap();
        std::fs::write(r.join(".gitignore"), ".llm_harness/*\n!.llm_harness/git.json\n").unwrap();
        for a in [&["init", "-q"][..], &["config", "user.email", "t@example.com"], &["config", "user.name", "t"], &["add", "-A"], &["commit", "-qm", "init"]] {
            assert_eq!(git_in(&r, a).0, 0, "{a:?}");
        }
        let (moved, lines) = move_memory_folder_in(&r, true);
        assert!(moved, "{lines:?}");
        assert!(lines.iter().any(|l| l.contains("committed the move")), "{lines:?}");
        assert_eq!(git_in(&r, &["status", "--porcelain"]).1, "", "nothing is left uncommitted");
        assert_eq!(git_in(&r, &["ls-files"]).1, ".gitignore\n.terminal-only/git.json");
        assert_eq!(std::fs::read_to_string(r.join(".gitignore")).unwrap(), ".llm_harness/*\n.terminal-only/*\n!.llm_harness/git.json\n!.terminal-only/git.json\n");
        assert_eq!(move_memory_folder_in(&r, true), (false, vec![]), "a second run changes nothing");
        std::fs::create_dir_all(r.join(".llm_harness")).unwrap();
        std::fs::write(r.join(".llm_harness/git.json"), r#"{"version": 1, "work_mode": "solo"}"#).unwrap();
        let (moved, lines) = move_memory_folder_in(&r, true);
        assert!(!moved && lines.len() == 1 && lines[0].contains("older install"), "{lines:?}");
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn locked_runs_at_once_move_one_git_project_once_and_keep_it_ignored() {
        // Comment (constraint): the move reads the process's git folder and notes folder, and file_lock's release can flush the session tree, all of which the suite ports set while they hold SERIAL; run beside them, this test left 27 of them in a deleted working folder about one run in three
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        for round in 0..10 {
            let r = std::env::temp_dir().join(format!("mode_move_race_{round}_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&r);
            std::fs::create_dir_all(r.join(".llm_harness")).unwrap();
            std::fs::write(r.join(".llm_harness/git.json"), r#"{"version": 1, "work_mode": "solo"}"#).unwrap();
            std::fs::write(r.join(".gitignore"), ".llm_harness/\n").unwrap();
            assert_eq!(git_in(&r, &["init", "-q"]).0, 0);
            let start = std::sync::Arc::new(std::sync::Barrier::new(4));
            let runs: Vec<_> = (0..4)
                .map(|_| {
                    let (r, start) = (r.clone(), start.clone());
                    std::thread::spawn(move || {
                        start.wait();
                        move_locked(&r, true)
                    })
                })
                .collect();
            let got: Vec<_> = runs.into_iter().map(|t| t.join().unwrap()).collect();
            assert_eq!(got.iter().filter(|g| g.0).count(), 1, "round {round}: {got:?}");
            assert!(r.join(".git/llm_harness/memory_move.lock").is_file() && !r.join(".terminal-only.move.lock").exists());
            assert_eq!(std::fs::read_to_string(r.join(".gitignore")).unwrap(), ".llm_harness/\n.terminal-only/\n", "round {round}");
            assert_eq!(git_in(&r, &["check-ignore", ".terminal-only/git.json"]).0, 0, "round {round}: the moved folder is ignored");
            let _ = std::fs::remove_dir_all(&r);
        }
    }

    #[test]
    fn a_move_left_staged_by_a_killed_run_is_committed_by_a_later_run() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let r = std::env::temp_dir().join(format!("mode_move_staged_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&r);
        std::fs::create_dir_all(r.join(".llm_harness")).unwrap();
        std::fs::write(r.join(".llm_harness/git.json"), r#"{"version": 1, "work_mode": "solo"}"#).unwrap();
        std::fs::write(r.join(".gitignore"), ".llm_harness/*\n!.llm_harness/git.json\n").unwrap();
        for a in [&["init", "-q"][..], &["config", "user.email", "t@example.com"], &["config", "user.name", "t"], &["add", "-A"], &["commit", "-qm", "init"]] {
            assert_eq!(git_in(&r, a).0, 0, "{a:?}");
        }
        assert_eq!(crate::storage::move_project_dir(&r), Ok(crate::storage::Moved::Moved));
        assert_eq!(git_in(&r, &["add", "-A", "--", ".llm_harness", ".terminal-only", ".gitignore"]).0, 0);
        assert_eq!(git_in(&r, &["ls-files", "--", ".llm_harness"]).1, "", "the killed run's index has no old paths left");
        assert!(move_uncommitted(&r));
        let (again, lines) = move_memory_folder_in(&r, true);
        assert!(!again && lines.iter().any(|l| l.contains("committed the move")), "{lines:?}");
        assert_eq!(git_in(&r, &["status", "--porcelain"]).1, "", "nothing is left uncommitted");
        assert_eq!(git_in(&r, &["ls-files"]).1, ".gitignore\n.terminal-only/git.json");
        assert!(!move_uncommitted(&r));
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn without_git_the_move_lock_stays_out_of_the_project() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let r = std::env::temp_dir().join(format!("mode_move_nogit_{}", std::process::id()));
        let home = std::env::temp_dir().join(format!("mode_move_nogit_home_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&r);
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(r.join(".llm_harness")).unwrap();
        std::fs::write(r.join(".llm_harness/git.json"), r#"{"version": 1, "work_mode": "solo"}"#).unwrap();
        let old_home = std::env::var("LLM_HARNESS_HOME").ok();
        #[allow(unused_unsafe)]
        unsafe {
            std::env::set_var("LLM_HARNESS_HOME", &home);
        }
        let (moved, lines) = move_locked(&r, false);
        let names: Vec<String> = std::fs::read_dir(&r).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        let in_home = home.join("memory_move.lock").is_file();
        #[allow(unused_unsafe)]
        unsafe {
            match &old_home {
                Some(h) => std::env::set_var("LLM_HARNESS_HOME", h),
                None => std::env::remove_var("LLM_HARNESS_HOME"),
            }
        }
        assert!(moved, "{lines:?}");
        assert_eq!(names, vec![".terminal-only".to_string()], "no lock file is left in the project");
        assert!(in_home, "the lock is in the harness home");
        let _ = std::fs::remove_dir_all(&r);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_move_whose_commit_a_hook_refused_is_committed_by_a_later_run() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let r = std::env::temp_dir().join(format!("mode_move_hook_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&r);
        std::fs::create_dir_all(r.join(".llm_harness")).unwrap();
        std::fs::write(r.join(".llm_harness/git.json"), r#"{"version": 1, "work_mode": "solo"}"#).unwrap();
        std::fs::write(r.join(".gitignore"), ".llm_harness/*\n!.llm_harness/git.json\n").unwrap();
        for a in [&["init", "-q"][..], &["config", "user.email", "t@example.com"], &["config", "user.name", "t"], &["add", "-A"], &["commit", "-qm", "init"]] {
            assert_eq!(git_in(&r, a).0, 0, "{a:?}");
        }
        let hook = r.join(".git/hooks/pre-commit");
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        std::fs::write(&hook, "#!/bin/sh\necho 'lint says no' >&2\nexit 1\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let (moved, lines) = move_memory_folder_in(&r, true);
        assert!(moved && lines.iter().any(|l| l.contains("not committed") && l.contains("lint says no") && l.contains("tried again")), "{lines:?}");
        assert!(!r.join(".llm_harness").exists() && move_uncommitted(&r), "moved, not committed");
        let (again, lines) = move_memory_folder_in(&r, true);
        assert!(!again && lines.iter().any(|l| l.contains("tried again")), "the hook still refuses and is never skipped: {lines:?}");
        std::fs::remove_file(&hook).unwrap();
        let (again, lines) = move_memory_folder_in(&r, true);
        assert!(!again && lines.iter().any(|l| l.contains("committed the move")), "{lines:?}");
        assert_eq!(git_in(&r, &["status", "--porcelain"]).1, "", "nothing is left uncommitted");
        assert_eq!(git_in(&r, &["ls-files"]).1, ".gitignore\n.terminal-only/git.json");
        assert!(!move_uncommitted(&r));
        let _ = std::fs::remove_dir_all(&r);
    }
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
