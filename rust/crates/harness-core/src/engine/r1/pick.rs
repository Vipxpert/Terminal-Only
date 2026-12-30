// /llm_harness/rust/crates/harness-core/src/engine/r1/pick.rs
//! harness.py L3787-3920: @GIT_PICK, commits copied onto another branch in a temporary worktree, checked, then pushed.

use super::ci::ci_wait;
use super::footer_more::run_git_network;
use super::git::run_git;
use super::git_accounts::{announce_account, offer_account_pin};
use super::git_ops::git_policy;
use super::pyos::{getcwd, os_path_splitext, py_splitlines};
use super::stubs::{agent_mode, arg_value, desk_send_cmd, enter_workspace, print, project_checks, run_check_command};
use crate::engine::r2::checks::{rc_text, CheckRc};
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

fn lines(s: &str) -> Vec<String> {
    py_splitlines(s).into_iter().map(|l| l.to_string()).collect()
}

fn last_line(err: &str, out: &str) -> Option<String> {
    let said = if err.is_empty() { out } else { err };
    if said.is_empty() { None } else { lines(said).pop() }
}

fn short(s: &str) -> String {
    s.chars().take(7).collect()
}

/// Whether a pick onto branch is the user's to confirm: main, master, or a branch .llm_harness/git.json protects.
pub fn pick_protected(branch: &str) -> bool {
    branch == "main" || branch == "master" || git_policy().get("protected").and_then(Value::as_array).map_or(false, |a| a.iter().any(|x| x.as_str() == Some(branch)))
}

static REF_OK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9A-Za-z._/~^-]+$").unwrap());

fn bad_ref(s: &str) -> bool {
    !REF_OK.is_match(s) || s.starts_with('-') || s.contains("..")
}

#[cfg(test)]
pub type DeskSendCmdHook = Box<dyn FnMut(&Value, &str) -> bool + Send>;
#[cfg(test)]
pub type PickOntoHook = Box<dyn FnMut(&str, &[String], bool) -> bool + Send>;
#[cfg(test)]
pub static TEST_DESK_SEND_CMD: std::sync::Mutex<Option<DeskSendCmdHook>> = std::sync::Mutex::new(None);
#[cfg(test)]
pub static TEST_PICK_ONTO: std::sync::Mutex<Option<PickOntoHook>> = std::sync::Mutex::new(None);

/// @GIT_PICK <commit> [<commit> ...] onto <branch>: commits copied onto another branch without leaving this one. In auto-shell, or onto a protected branch, it goes to the chat's desk tab as the user's --pick; otherwise it runs here.
pub fn git_pick_directive(p: &Value, pk: &Value) -> bool {
    // Comment (decision): a Gemini chat wanted one commit on main while another session's files sat uncommitted in the checkout, and wrote raw git (a worktree in %TEMP%, cherry-pick, push) that the run guard refuses (2026-12-10); the owner chose a directive that picks in a temporary worktree, and onto a protected branch picks and pushes on one key in the desk
    let commits: Vec<String> = pk.get("commits").and_then(Value::as_array).map_or(Vec::new(), |a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect());
    let branch = pk.get("branch").and_then(Value::as_str).unwrap_or("").to_string();
    if commits.is_empty() || bad_ref(&branch) || commits.iter().any(|c| bad_ref(c)) {
        print("  [PICK REFUSED] expected '@GIT_PICK <commit> [<commit> ...] onto <branch>'. Nothing changed.");
        return false;
    }
    if agent_mode() || pick_protected(&branch) {
        let cmd = format!("--pick {} {}", branch, commits.join(" "));
        #[cfg(test)]
        if let Some(f) = TEST_DESK_SEND_CMD.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            return f(p, &cmd);
        }
        return desk_send_cmd(&mut p.clone(), &cmd);
    }
    #[cfg(test)]
    if let Some(f) = TEST_PICK_ONTO.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        return f(&branch, &commits, true);
    }
    pick_onto(&branch, &commits, true)
}

/// User's command, which the desk runs on y: harness.py --workspace <folder> --pick <branch> <commit> [<commit> ...].
/// -> True when the branch has the commits; the command ends with exit 1 otherwise (PM-854, P0-3: a refused, conflicting, failing or unpushed pick looked done to the desk).
pub fn pick_cli() -> bool {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let i = args.iter().position(|a| a == "--pick").unwrap_or_else(|| panic!("ValueError: '--pick' is not in list"));
    let rest: Vec<String> = args[i + 1..].iter().take_while(|a| !a.starts_with("--")).cloned().collect();
    let err = enter_workspace(arg_value("--workspace").as_deref());
    pick_cli_in(&err, &rest)
}

/// pick_cli once the workspace is entered (`err`: why it could not be); `rest`: the branch and the commits.
fn pick_cli_in(err: &str, rest: &[String]) -> bool {
    if !err.is_empty() || rest.len() < 2 {
        print(&format!("usage: harness.py --workspace <project folder> --pick <branch> <commit> [<commit> ...]{}", if err.is_empty() { String::new() } else { format!(" | {}", err) }));
        return false;
    }
    #[cfg(test)]
    if let Some(f) = TEST_PICK_ONTO.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        return f(&rest[0], &rest[1..], true);
    }
    pick_onto(&rest[0], &rest[1..], true)
}

fn mkdtemp(prefix: &str) -> String {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let path = std::env::temp_dir().join(format!("{}{}-{}", prefix, std::process::id(), nanos));
    crate::storage::make_dirs(&path).unwrap_or_else(|e| panic!("OSError: {}", e));
    path.to_string_lossy().into_owned()
}

/// Copy commits onto branch in a temporary worktree of it (up to date with its remote), so this checkout, its branch and its uncommitted files stay as they are; the project's checks run on the result, then the branch moves and is pushed. A conflict or a failing check changes nothing. -> True when the branch has the commits.
pub fn pick_onto(branch: &str, commits: &[String], push: bool) -> bool {
    print(&format!("\n=== PICK: {} onto {} ===", commits.join(", "), branch));
    let mut shas: Vec<String> = Vec::new();
    for c in commits {
        let (rc, sha, _) = run_git(&["rev-parse", "--verify", "-q", &format!("{}^{{commit}}", c)]);
        if rc != 0 {
            print(&format!("  [PICK REFUSED] there is no commit {} here. Nothing changed.", c));
            return false;
        }
        shas.push(sha.trim().to_string());
    }
    let remotes: Vec<String> = run_git(&["remote"]).1.split_whitespace().map(String::from).collect();
    let remote = if remotes.iter().any(|r| r == "origin") { "origin".to_string() } else if remotes.len() == 1 { remotes[0].clone() } else { String::new() };
    let mut rref = String::new();
    if !remote.is_empty() {
        offer_account_pin();
        announce_account();
        run_git_network(&["fetch", "--quiet", &remote, branch], 60, false);
        let r = format!("refs/remotes/{}/{}", remote, branch);
        if run_git(&["rev-parse", "--verify", "-q", &r]).0 == 0 {
            rref = r;
        }
    }
    let (rc, local, _) = run_git(&["rev-parse", "--verify", "-q", &format!("refs/heads/{}", branch)]);
    let local = if rc == 0 { local.trim().to_string() } else { String::new() };
    if local.is_empty() && rref.is_empty() {
        print(&format!("  [PICK REFUSED] there is no branch {} here or on the remote. Nothing changed.", branch));
        return false;
    }
    if !local.is_empty() && !rref.is_empty() && run_git(&["merge-base", "--is-ancestor", &local, &rref]).0 != 0 {
        print(&format!("  [PICK REFUSED] the local {} has commits {} lacks, which a push would publish with the pick: push or drop them first. Nothing changed.", branch, &rref["refs/remotes/".len()..]));
        return false;
    }
    // Comment (decision): another project's chat had commits stranded on a trust branch while its folder was back on main, and the pick onto main was refused as checked out (2026-12-10): the branch checked out in this very folder is picked onto in a temporary worktree as usual, and this folder then fast-forwards to the result
    let in_here = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1.trim() == branch;
    if !in_here && lines(&run_git(&["worktree", "list", "--porcelain"]).1).contains(&format!("branch refs/heads/{}", branch)) {
        print(&format!("  [PICK REFUSED] {} is checked out in a folder (git worktree list), whose files a pick would leave behind: commit there instead. Nothing changed.", branch));
        return false;
    }
    let base = if rref.is_empty() { local.clone() } else { rref.clone() };
    // Comment (invariant): a picked commit is a copy with a new id, so a commit counts as on the branch when it is an ancestor or git cherry finds the same change there (a line starting with '-')
    let todo: Vec<String> = shas.iter().filter(|s| run_git(&["merge-base", "--is-ancestor", s, &base]).0 != 0 && !run_git(&["cherry", &base, s, &format!("{}^", s)]).1.starts_with('-')).cloned().collect();
    if todo.is_empty() {
        print(&format!("  [PICK] {} already has {}", branch, shas.iter().map(|s| short(s)).collect::<Vec<_>>().join(", ")));
        return true;
    }
    let path = mkdtemp("llm-harness-pick-");
    let done = pick_in(&path, branch, &todo, &base, &local, &remote, &rref, in_here, push);
    run_git(&["worktree", "remove", "--force", &path]);
    let _ = std::fs::remove_dir_all(&path);
    run_git(&["worktree", "prune"]);
    done
}

/// pick_onto's work inside the temporary worktree (Python's try block; pick_onto removes the worktree after it).
#[allow(clippy::too_many_arguments)]
fn pick_in(path: &str, branch: &str, todo: &[String], base: &str, local: &str, remote: &str, rref: &str, in_here: bool, push: bool) -> bool {
    let (rc, out, err) = run_git(&["worktree", "add", "--detach", path, base]);
    if rc != 0 {
        print(&format!("  [PICK FAILED] could not make a temporary worktree: {}. Nothing changed.", last_line(&err, &out).unwrap_or_else(|| rc.to_string())));
        return false;
    }
    let mut cp = vec!["-C", path, "cherry-pick", "-x"];
    cp.extend(todo.iter().map(String::as_str));
    let (rc, out, err) = run_git(&cp);
    let shorts = todo.iter().map(|s| short(s)).collect::<Vec<_>>().join(", ");
    if rc != 0 {
        let conflicts: Vec<String> = lines(&run_git(&["-C", path, "diff", "--name-only", "--diff-filter=U"]).1).into_iter().filter(|p| !p.trim().is_empty()).collect();
        run_git(&["-C", path, "cherry-pick", "--abort"]);
        let what = if conflicts.is_empty() { format!("failed: {}", last_line(&err, &out).unwrap_or_else(|| rc.to_string())) } else { format!("conflicts in: {}", conflicts[..conflicts.len().min(8)].join(", ")) };
        print(&format!("  [PICK REFUSED] {} onto {} {}. Nothing changed: bring {} up to date with {} on a branch of its own, then pick again.", shorts, branch, what, branch, "it"));
        return false;
    }
    let head = run_git(&["-C", path, "rev-parse", "HEAD"]).1.trim().to_string();
    let checks = project_checks();
    let mut cmds: Vec<String> = Vec::new();
    for rel in lines(&run_git(&["-C", path, "diff", "--name-only", base, &head]).1) {
        if let Some(cmd) = checks.get(os_path_splitext(&rel).1.to_lowercase().as_str()).map(String::as_str).filter(|c| !c.is_empty()) {
            if !cmds.iter().any(|c| c == cmd) {
                cmds.push(cmd.to_string());
            }
        }
    }
    if cmds.is_empty() {
        print("  (no check command is set for the file types the pick changes, so the result was not tested: --check .<ext> <command> sets one)");
    }
    let here = getcwd();
    let mut failed = false;
    for cmd in &cmds {
        std::env::set_current_dir(path).unwrap_or_else(|e| panic!("OSError: {}", e));
        let (crc, cout) = run_check_command(cmd);
        std::env::set_current_dir(&here).unwrap_or_else(|e| panic!("OSError: {}", e));
        let zero = crc == CheckRc::Code(0);
        if zero || crc == CheckRc::NoStart || crc == CheckRc::Timeout {
            print(&format!("  [CHECK {}] {} on {} with the pick", if zero { "PASSED" } else { "UNCHECKED" }, cmd, branch));
        } else {
            failed = true;
            let tail = lines(&cout);
            print(&format!("\n=== PICKED RESULT FAILS THE CHECK: {} (exit {}) ===\n{}\n", cmd, rc_text(&crc), tail[tail.len().saturating_sub(40)..].join("\n")));
        }
    }
    if failed {
        print(&format!("  [PICK REFUSED] {} with the pick fails the project's check. Nothing changed.", branch));
        return false;
    }
    if in_here {
        let (rc, out, err) = run_git(&["merge", "--ff-only", "-q", &head]);
        if rc != 0 {
            let said = if err.is_empty() { out } else { err };
            let why = lines(said.trim()).pop().unwrap_or_else(|| "git refused".to_string());
            print(&format!("  [PICK REFUSED] {} is checked out here and could not move to the pick: {}. Nothing changed: commit or set aside the uncommitted changes to the picked files, then pick again.", branch, why));
            return false;
        }
    } else if !local.is_empty() {
        run_git(&["update-ref", &format!("refs/heads/{}", branch), &head, local]);
    }
    print(&format!("  [PICKED] {} commit(s) onto {}: {}", todo.len(), branch, shorts));
    crate::engine::r2::serves::after_pick(path, branch, base, &head);
    if push && !remote.is_empty() && !rref.is_empty() {
        // Comment (invariant): the harness builds the refspec from the picked commit and the branch it was fetched from, so the push only fast-forwards; a rejection is reported, never forced
        let (rc, out, err) = run_git_network(&["push", remote, &format!("{}:refs/heads/{}", head, branch)], 120, false);
        let text = [out.as_str(), err.as_str()].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join("\n");
        if rc != 0 {
            if Regex::new(r"rejected|non-fast-forward|fetch first").unwrap().is_match(&text) {
                print(&format!("  [PUSH REJECTED] someone pushed to {} meanwhile; nothing was forced: pick again.", branch));
            } else {
                print(&format!("  [PUSH FAILED] {}", if text.is_empty() { format!("exit code {}", rc) } else { lines(&text).pop().unwrap_or_default() }));
            }
            return false;
        }
        print(&format!("  [PUSHED] {} -> {}/{}", short(&head), remote, branch));
        print("  -> published; take it back with a revert commit, never a forced push");
        ci_wait(remote, &head);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PM-854 (P0-3): the pick command answers what pick_onto answered, and a usage error is no pick.
    #[test]
    fn the_pick_command_answers_what_the_pick_did() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let mut got = vec![];
        for ok in [false, true] {
            *TEST_PICK_ONTO.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(move |_, _, _| ok));
            got.push(pick_cli_in("", &["main".to_string(), "abc1234".to_string()]));
        }
        *TEST_PICK_ONTO.lock().unwrap_or_else(|e| e.into_inner()) = None;
        assert_eq!(got, vec![false, true]);
        assert!(!pick_cli_in("", &["main".to_string()]) && !pick_cli_in("no such folder", &["main".to_string(), "abc".to_string()]));
    }
}
