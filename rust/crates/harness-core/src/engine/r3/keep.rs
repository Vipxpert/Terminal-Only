// /llm_harness/rust/crates/harness-core/src/engine/r3/keep.rs
// harness.py 18422-18618: returning to the checkpoint branch, the review's actions (keep with its merge check, discard, rollback).

use super::stubs::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// How long a keep waits for another git command's index.lock before it gives up.
const KEEP_LOCK_WAIT_S: f64 = 4.0;

/// The lock file a failed git command names ("Unable to create '<path>/index.lock': File exists."), if any.
fn index_lock_in(text: &str) -> Option<String> {
    let end = text.find("index.lock")? + "index.lock".len();
    let start = text[..end].rfind(['\'', '"', ' ']).map_or(0, |i| i + 1);
    Some(text[start..end].to_string())
}

/// A git command of the review's actions that writes the index: while another git command holds index.lock it waits a few seconds and tries again, then gives up with a line naming the lock.
// Comment (decision): owner 2026-12-23: a keep that met an index.lock held by another command (an editor's git, a chat's commit) failed at once and left the review half done; it now waits for a short, bounded time, and never deletes the lock, which may belong to a command still running
fn git_change(args: &[&str]) -> (i32, String, String) {
    let start = std::time::Instant::now();
    loop {
        let r = run_git(args);
        let lock = if r.0 != 0 { index_lock_in(&format!("{}\n{}", r.2, r.1)) } else { None };
        match lock {
            Some(_) if start.elapsed().as_secs_f64() < KEEP_LOCK_WAIT_S => std::thread::sleep(std::time::Duration::from_millis(250)),
            Some(p) => {
                println!("  [INDEX LOCKED] {p} is held by another git command; waited {KEEP_LOCK_WAIT_S} s and left it in place: let that command finish (or delete the file once you are sure none runs), then answer the review again");
                return r;
            }
            None => return r,
        }
    }
}

fn tail300(err: &str, out: &str) -> String {
    let s = if !err.is_empty() { err } else { out };
    let c: Vec<char> = s.chars().collect();
    c[c.len().saturating_sub(300)..].iter().collect()
}

fn ppath(l: &str) -> String {
    l.chars().skip(3).collect::<String>()
}

fn norm_wt_path(p: &str) -> String {
    let s = p.trim().replace('\\', "/");
    let s = s.trim_end_matches('/');
    let b = s.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        s.to_lowercase()
    } else {
        s.to_string()
    }
}

/// Parse `git worktree list --porcelain` and return the path of another worktree holding `branch`, if any.
pub fn worktree_holding_branch(porcelain: &str, branch: &str, self_dir: &str) -> Option<String> {
    let want = format!("refs/heads/{branch}");
    let me = norm_wt_path(self_dir);
    if me.is_empty() {
        return None;
    }
    let mut cur_path: Option<&str> = None;
    for raw in porcelain.lines() {
        let line = raw.trim_end();
        if let Some(p) = line.strip_prefix("worktree ") {
            cur_path = Some(p.trim());
        } else if let Some(b) = line.strip_prefix("branch ") {
            if b.trim() == want {
                if let Some(p) = cur_path {
                    if norm_wt_path(p) != me {
                        return Some(p.to_string());
                    }
                }
            }
        } else if line.is_empty() {
            cur_path = None;
        }
    }
    None
}

/// The project is on cur, not on the checkpoint branch br: switch to br when no uncommitted change would come along. -> True when the project is now on br.
pub fn checkpoint_return(cur: &str, br: &str) -> bool {
    // Comment (decision): in the owner's pwm project the folder was on another chat's checkpoint, so '--trust review' only said 'switch back to it first' and the chat handed the owner raw git to type (2026-12-14); the answer at the review is the user's own, so it switches here when that carries nothing along
    let excl = format!(":(exclude){}", g(&WORKSPACE_NOTES_DIR));
    let loose = |modes: bool| -> Vec<String> {
        let mut a: Vec<&str> = if modes { vec![] } else { vec!["-c", "core.fileMode=false"] };
        a.extend(["status", "--porcelain", "--", ".", excl.as_str()]);
        run_git(&a).1.lines().filter(|l| !l.trim().is_empty()).map(String::from).collect()
    };
    let mut left = loose(true);
    // Comment (workaround): an sshfs drive reports every file 100644, so with core.fileMode on, git saw scripts/catch_zeros.py as changed, 'git checkout --' could not clear it and the merge aborted (pwm, 2026-12-14); on a network drive whose only changes are file modes, the modes are not tracked from then on
    let cwd = std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    if !left.is_empty() && loose(false).is_empty() && path_on_network(&cwd) {
        run_git(&["config", "core.fileMode", "false"]);
        println!("  [FILE MODES] this project is on a network drive that does not keep file modes, and its only uncommitted changes were modes, so git no longer tracks them here (core.fileMode false)");
        left = loose(true);
    }
    if !left.is_empty() {
        println!("  [REFUSED] the project is on {cur}, not on the checkpoint branch {br}, and its uncommitted changes would come along: {}{}. Commit or remove them, then answer again. Nothing changed.", left.iter().take(5).map(|l| ppath(l)).collect::<Vec<_>>().join(", "), if left.len() > 5 { format!(" and {} more", left.len() - 5) } else { String::new() });
        return false;
    }
    let parked = park_tokens(&run_git(&["diff", "--name-only", "HEAD", br]).1.lines().map(String::from).collect::<Vec<_>>());
    let (code, out, err) = run_git(&["checkout", br]);
    if truthy(&parked) {
        unpark_tokens(&parked, code == 0);
    }
    if code != 0 {
        println!("  [REFUSED] could not switch from {cur} to {br}: {}. Nothing changed.", tail300(&err, &out));
        return false;
    }
    println!("  [SWITCHED] the project was on {cur}; it is now on the checkpoint branch {br}, and {cur} stays as it was");
    true
}

/// --trust review opens checkpoint_review; keep, discard and rollback <commit> are its actions.
pub fn checkpoint_cli(data: &mut Value, key: &str, word: &str, args: &[String]) {
    if word == "review" {
        return checkpoint_review(data.clone(), key);
    }
    checkpoint_act(data, key, word, args)
}

/// Integration proof for a keep, run while the project is still on the checkpoint branch. -> True when the keep may go on.
pub fn keep_check(br: &str, base: &str) -> bool {
    if merge_check(base, Some("  the merged result fails the check: keep it anyway? (y/N): "), false) {
        return true;
    }
    println!("  [REFUSED] the merged result fails the project's check, so {base} stays as it was and trust stays on: have the chat fix it on {br}, then keep again. Nothing changed.");
    false
}

/// Run the user's check commands for the file types either side changed on what the current branch would hold after merging other, and leave the branch as it was. -> True when the merge may go on.
pub fn merge_check(other: &str, ask: Option<&str>, as_is: bool) -> bool {
    let checks = project_checks();
    let mut cmds: Vec<String> = vec![];
    let mut changed: Vec<String> = run_git(&["diff", "--name-only", &format!("{other}...HEAD")]).1.lines().map(String::from).collect();
    changed.extend(run_git(&["diff", "--name-only", &format!("HEAD...{other}")]).1.lines().map(String::from));
    for rel in &changed {
        if let Some(cmd) = checks.get(&splitext_ext(rel).to_lowercase()) {
            if !cmds.contains(cmd) {
                cmds.push(cmd.clone());
            }
        }
    }
    if cmds.is_empty() {
        println!("  (no check command is set for the file types this merge changes, so the merged result was not tested: --check .<ext> <command> sets one)");
        return true;
    }
    let here = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1.trim().to_string();
    // Comment (decision): each side can pass its checks alone while the merge breaks (one side renamed what the other calls), so when other has commits this branch lacks the checks run on a trial merge, which is undone afterwards; a trial that conflicts is undone too and left to the merge's own conflict report
    let trial = !as_is && run_git(&["merge-base", "--is-ancestor", other, "HEAD"]).0 != 0;
    let mut parked = Value::Null;
    if trial {
        parked = park_tokens(&run_git(&["diff", "--name-only", "HEAD", other]).1.lines().map(String::from).collect::<Vec<_>>());
        if git_change(&["merge", "--no-commit", "--no-ff", other]).0 != 0 {
            git_change(&["merge", "--abort"]);
            if truthy(&parked) {
                unpark_tokens(&parked, false);
            }
            return true;
        }
    }
    let results: Vec<(String, CheckRc, String)> = cmds.iter().map(|c| { let (rc, out) = run_check_command(c); (c.clone(), rc, out) }).collect();
    if trial {
        git_change(&["merge", "--abort"]);
        if truthy(&parked) {
            unpark_tokens(&parked, false);
        }
    }
    let what = if trial { format!("{here} merged with {other}") } else { here.clone() };
    let mut failed = false;
    for (cmd, rc, out) in &results {
        match rc {
            CheckRc::Code(0) => println!("  [CHECK PASSED] {cmd} on {what}"),
            CheckRc::Timeout => println!("  [CHECK TIMED OUT] {cmd} ran past 300 s on {what}; it does not hold up the keep"),
            CheckRc::NoStart => println!("  [CHECK UNCHECKED] {cmd} could not start ({}); it does not hold up the keep", cprefix(out, 100)),
            CheckRc::Code(c) => {
                failed = true;
                let lines: Vec<&str> = out.lines().collect();
                println!("\n=== MERGED RESULT FAILS THE CHECK: {cmd} (exit {c}) on {what} ===\n{}\n", lines[lines.len().saturating_sub(40)..].join("\n"));
            }
        }
    }
    if !failed {
        return true;
    }
    if let Some(q) = ask {
        if !env("LLM_HARNESS_NO_PROMPT").map(|v| !v.is_empty()).unwrap_or(false) {
            if let Some(a) = ask_line(q) {
                if ["y", "yes"].contains(&a.to_lowercase().as_str()) {
                    return true;
                }
            }
        }
    }
    false
}

/// keep, discard and rollback switch trust off themselves, once nothing refuses the action.
fn trust_off(data: &mut Value, key: &str, t: &Value, cp: &Value, word: &str) -> bool {
    let on = truthy(vget(t, "session")) && (vget(t, "until").is_null() || py_float(&t["until"]) > now());
    if on {
        if truthy(vget(t, "sandbox")) {
            // Comment (decision): avoid killing an in-flight @RUN with SIGKILL (exit 137) when --trust review answers k/c/p/d/r
            let still = wait_for_sandbox_idle(&sandbox_name(), sandbox_wait_secs());
            if let Some(still) = &still {
                println!("  [SANDBOX STOPPED] stopped after waiting while '{still}' was still running");
            }
            // Comment (decision): owner 2026-12-23 (via cli-redesign): every c and p removed the container and made it again, losing its /tmp builds, though trust came straight back for the same chat and image; a running @RUN is still waited for above, and one that outlasts the wait still stops the container, so nothing writes into the project while the branch is merged
            let (sess, img) = (py_str(vget(t, "session")), py_str(vget(vget(t, "sandbox"), "image")));
            if still.is_none() && crate::engine::r3::sandbox::sandbox_kept_for(&sess, &img) {
                println!("  [SANDBOX KEPT] the sandbox keeps running, since trust goes straight back on for {sess}; its /tmp and builds stay");
            } else {
                sandbox_stop();
            }
        }
        data[key] = json!({"checkpoint": cp});
        save_trust(key, Some(data[key].clone()));
        println!("  [TRUST OFF] {word} switched trust off first, so the chat stops changing the branch (to trust it again: --trust <session>)");
    }
    on
}

/// A keep that could not finish puts back the trust it switched off, so the owner keeps it and can answer the review again.
fn trust_back(data: &mut Value, key: &str, t: &Value) {
    data[key] = t.clone();
    save_trust(key, Some(t.clone()));
    println!("  [TRUST ON] the keep did not finish, so the trust from before it is on again and the review can be answered again");
}

fn remove_key(data: &mut Value, key: &str) {
    if let Some(o) = data.as_object_mut() {
        o.remove(key);
    }
    save_trust(key, None);
}

/// The user's verdict on a trusted chat's work: keep merges it into the branch it started from, discard goes back there and leaves the work on its branch, rollback <commit> drops the commits after one onto a backup branch.
pub fn checkpoint_act(data: &mut Value, key: &str, word: &str, args: &[String]) {
    let t = vget(data, key).clone();
    let cp = vget(&t, "checkpoint").clone();
    if !truthy(&cp) {
        println!("  no checkpoint in this project: one starts when you switch trust on in a git project");
        return;
    }
    let (br, base, base_sha) = (vtext(&cp["branch"]), vtext(&cp["base_branch"]), vtext(&cp["base_sha"]));
    let cur = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1;
    // Comment (decision): keep, discard and rollback are the user's verdict and change the branch the trusted chat commits to, so they switch trust off themselves instead of refusing and sending the user to --trust off; they do it only once nothing refuses the action, since a refused keep that had already switched trust off left the chat stopped for nothing
    if cur != br && !checkpoint_return(&cur, &br) {
        return;
    }
    let dirty = git_dirty();
    let wnd = g(&WORKSPACE_NOTES_DIR);
    if word == "rollback" {
        let target = args.first().map(|a| a.trim().to_string()).unwrap_or_default();
        let (code, sha, _) = if target.is_empty() { (1, String::new(), String::new()) } else { run_git(&["rev-parse", "--verify", "--quiet", &format!("{target}^{{commit}}")]) };
        let inside = code == 0 && run_git(&["merge-base", "--is-ancestor", &base_sha, &sha]).0 == 0 && run_git(&["merge-base", "--is-ancestor", &sha, &br]).0 == 0;
        if !inside {
            println!("  [REFUSED] give a commit that --trust review lists, or the checkpoint {} itself. Nothing changed.", cprefix(&base_sha, 7));
            return;
        }
        if !dirty.is_empty() {
            println!("  [REFUSED] there are uncommitted changes (--trust review lists them): commit or remove them first. Nothing changed.");
            return;
        }
        trust_off(data, key, &t, &cp, word);
        let backup = format!("{br}-before-rollback-{}", strftime("%H%M%S", &localtime(now())));
        git_change(&["branch", &backup, &br]);
        let (code, out, err) = git_change(&["reset", "--hard", &sha]);
        println!("{}", if code == 0 { format!("ROLLED BACK {br} to {}; the dropped commits stay on branch {backup}", cprefix(&sha, 7)) } else { format!("  [FAILED] {}", tail300(&err, &out)) });
        return;
    }
    // Comment (order): both discard and keep switch to base after trust_off; refuse while another worktree holds base so trust stays on and nothing is committed or stopped
    let (wt_code, wt_out, _) = run_git(&["worktree", "list", "--porcelain"]);
    if wt_code == 0 {
        let (tl_code, tl_out, _) = run_git(&["rev-parse", "--show-toplevel"]);
        let self_dir = if tl_code == 0 {
            tl_out.trim().to_string()
        } else {
            std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
        };
        if let Some(other) = worktree_holding_branch(&wt_out, &base, &self_dir) {
            println!("  [REFUSED] {base} is already checked out in worktree '{other}': switch that worktree off {base} (or remove it), then answer again. Nothing changed.");
            return;
        }
    }
    let excl = format!(":(exclude){wnd}");
    if word == "discard" {
        trust_off(data, key, &t, &cp, word);
        let left = if dirty.is_empty() { vec![] } else { checkpoint_leftovers(&cp) };
        if !dirty.is_empty() {
            let mut a: Vec<String> = vec!["add".into(), "-A".into(), "--".into(), ".".into(), excl.clone()];
            a.extend(left.iter().map(|p| format!(":(top,exclude){p}")));
            git_change(&a.iter().map(|s| s.as_str()).collect::<Vec<_>>());
            if run_git(&["diff", "--cached", "--quiet"]).0 != 0 {
                git_change(&["commit", "-m", "wip: uncommitted trusted work, kept on its branch when the user discarded the checkpoint"]);
            }
        }
        if !left.is_empty() {
            println!("  (left in place, the user's own and not part of the discarded work: {}{})", left.iter().take(8).cloned().collect::<Vec<_>>().join(", "), if left.len() > 8 { format!(" and {} more", left.len() - 8) } else { String::new() });
        }
        auto_commit_memory(&json!({"notes": true, "goal": false, "verdicts": false, "campaigns": false}));
        let mut files: Vec<String> = run_git(&["diff", "--name-only", &br, &base]).1.lines().map(String::from).collect();
        files.push(format!("{wnd}/tokens.json"));
        let parked = park_tokens(&files);
        let (code, out, err) = git_change(&["switch", &base]);
        if code != 0 {
            if truthy(&parked) {
                unpark_tokens(&parked, false);
            }
            println!("  [FAILED] could not switch back to {base}: {}", tail300(&err, &out));
            return;
        }
        if truthy(&parked) {
            println!("  (this checkout's token counts were set aside for the switch and {})", unpark_tokens(&parked, true));
        }
        remove_key(data, key);
        println!("DISCARDED: back on {base} as it was; the trusted work stays on branch {br} (delete that branch with git once you are sure)");
        return;
    }
    // Comment (decision): a leftover untracked file (a run's output) refused the keep although git merges past it; only changes to tracked files, which would ride into the merge unreviewed, and untracked files the merge would overwrite refuse it, and the rest stay in place
    let loose: Vec<String> = dirty.iter().filter(|l| l.starts_with("??")).map(|l| ppath(l).trim().trim_matches('"').to_string()).collect();
    // Comment (decision): another project's keep was refused for two files the owner had changed by hand before the chat began (2026-12-11); a change to a file the checkpoint's commits do not touch stays as it is through the switch and the merge, and only a change to a file they touch refuses
    let touched: BTreeSet<String> = run_git(&["diff", "--name-only", &format!("{base}...{br}")]).1.lines().map(String::from).collect();
    let tracked: Vec<&String> = dirty.iter().filter(|l| !l.starts_with("??") && touched.contains(ppath(l).trim().trim_matches('"').split(" -> ").last().unwrap_or(""))).collect();
    let aside: Vec<String> = dirty.iter().filter(|l| !l.starts_with("??") && !tracked.contains(l)).map(|l| ppath(l).trim().to_string()).collect();
    if !aside.is_empty() {
        println!("  (left as they are, not part of the keep: uncommitted changes to {}, which the checkpoint does not touch)", aside.join(", "));
    }
    if !tracked.is_empty() {
        println!("  [REFUSED] there are uncommitted changes to tracked files on {br} (--trust review lists them): commit them in the chat or remove them first, so only reviewed commits are merged. Nothing changed.");
        return;
    }
    let base_files: BTreeSet<String> = run_git(&["ls-tree", "-r", "--name-only", &base]).1.lines().map(String::from).collect();
    let hit: Vec<String> = loose.iter().filter(|l| base_files.contains(*l)).cloned().collect::<BTreeSet<_>>().into_iter().collect();
    if !hit.is_empty() {
        println!("  [REFUSED] these untracked files would be overwritten by files of the same name on {base}: {}; move or delete them first. Nothing changed.", hit.iter().take(8).cloned().collect::<Vec<_>>().join(", "));
        return;
    }
    if !loose.is_empty() {
        println!("  (left in place, untracked and not part of the keep: {})", loose.iter().take(8).cloned().collect::<Vec<_>>().join(", "));
    }
    // Comment (order): the check runs while still on the checkpoint branch and before trust_off, so a failing merged result leaves the base branch where it was and the chat still trusted to fix it
    if !keep_check(&br, &base) {
        return;
    }
    let was_on = trust_off(data, key, &t, &cp, word);
    // Comment (decision): a sandboxed Antigravity chat cannot lock .git/index.lock, leaving .llm_harness/notes.md dirty on the trust branch so git switch back to base failed (2026-12-16); commit dirty project memory here at the user's terminal before switching branches
    auto_commit_memory(&json!({"notes": true, "goal": false, "verdicts": false, "campaigns": false}));
    // Comment (decision): the harness's memory commits change .llm_harness/tokens.json on the trust branch while this checkout's own copy keeps counting, so git refused the switch back ('local changes would be overwritten', 2026-12-06); the local counts are set aside for the switch and merged back by the tokens rule, as a pull does
    let parked = park_tokens(&run_git(&["diff", "--name-only", &br, &base]).1.lines().map(String::from).collect::<Vec<_>>());
    let (code, out, err) = git_change(&["switch", &base]);
    if code != 0 {
        if truthy(&parked) {
            unpark_tokens(&parked, false);
        }
        println!("  [FAILED] could not switch back to {base}: {}", tail300(&err, &out));
        if was_on {
            trust_back(data, key, &t);
        }
        return;
    }
    let (code, out, err) = git_change(&["merge", "--no-edit", &br]);
    if code != 0 {
        // Comment (decision): owner 2026-12-23: a keep whose merge failed left trust off and the folder mid-merge on the base branch, so the owner lost trust and could not answer the review again; the merge is undone, the checkpoint branch checked out again and the trust from before the keep put back
        let undone = git_change(&["merge", "--abort"]).0 == 0 || run_git(&["rev-parse", "-q", "--verify", "MERGE_HEAD"]).0 != 0;
        let back = undone && git_change(&["switch", &br]).0 == 0;
        if back {
            if truthy(&parked) {
                unpark_tokens(&parked, false);
            }
            println!("  [MERGE FAILED] {br} did not merge into {base}, so nothing was merged and the folder is back on {br}: have the chat fix it there (for a conflict, merge {base} into {br}), then keep again. {}", tail300(&err, &out));
        } else {
            if truthy(&parked) {
                let side = format!("{wnd}/tokens.local.json");
                let _ = std::fs::write(&side, vtext(&parked[0]));
                println!("  (this checkout's token counts are saved in {side}; put them back once the merge is settled)");
            }
            println!("  [MERGE CONFLICT] {br} did not merge cleanly into {base} and could not be undone: resolve it, or run git merge --abort; the branch {br} is untouched. {}", tail300(&err, &out));
        }
        if was_on {
            trust_back(data, key, &t);
        }
        return;
    }
    if truthy(&parked) {
        println!("  (this checkout's token counts were set aside for the switch and {})", unpark_tokens(&parked, true));
    }
    git_change(&["branch", "-d", &br]);
    remove_key(data, key);
    println!("KEPT: {br} merged into {base}, and its branch deleted");
    if let Some(line) = super::address::ready_for_main(&base, &vtext(vget(&t, "session"))) {
        println!("  {line}");
    }
    install_after_keep();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keep_bits() {
        assert_eq!(ppath("?? a.txt"), "a.txt");
        assert_eq!(tail300("", ""), "");
        let mut d = json!({});
        push_capture();
        checkpoint_act(&mut d, "k", "keep", &[]);
        let out = pop_capture();
        assert!(out.contains("no checkpoint in this project"));
        assert_eq!(index_lock_in("fatal: Unable to create '/r/.git/index.lock': File exists.").as_deref(), Some("/r/.git/index.lock"));
        assert_eq!(index_lock_in("error: pathspec 'x' did not match"), None);
    }

    fn git_in(dir: &std::path::Path, args: &[&str]) -> String {
        let o = std::process::Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
        assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }

    fn repo(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("keep-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        crate::storage::make_dirs(&d).unwrap();
        git_in(&d, &["init", "-q", "-b", "main"]);
        git_in(&d, &["config", "user.email", "t@example.invalid"]);
        git_in(&d, &["config", "user.name", "t"]);
        std::fs::write(d.join("a.txt"), "1\n").unwrap();
        git_in(&d, &["add", "a.txt"]);
        git_in(&d, &["commit", "-q", "-m", "one"]);
        d
    }

    #[test]
    fn trust_off_keeps_the_sandbox_only_for_the_trust_that_comes_back() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        use crate::engine::r3::sandbox::{KEEP_SANDBOX, TEST_DOCKER_RUN};
        let home = std::env::temp_dir().join(format!("keep-sb-home-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        crate::storage::make_dirs(&home).unwrap();
        let old_home = std::env::var("LLM_HARNESS_HOME").ok();
        #[allow(unused_unsafe)]
        unsafe {
            std::env::set_var("LLM_HARNESS_HOME", &home);
        }
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let c = calls.clone();
        *TEST_DOCKER_RUN.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(move |args, _t| {
            c.lock().unwrap().push(args.join(" "));
            (Some(0), String::new())
        }));
        let t = json!({"session": "w", "until": null, "sandbox": {"image": "py:3", "container": "x"}});
        let mut removed = vec![];
        for kept in [Some(("w", "py:3")), None, Some(("other", "py:3"))] {
            *KEEP_SANDBOX.lock().unwrap() = kept.map(|(s, i)| (s.to_string(), i.to_string()));
            calls.lock().unwrap().clear();
            let mut data = json!({"k": t.clone()});
            push_capture();
            let on = trust_off(&mut data, "k", &t, &json!({"branch": "trust/w"}), "c");
            let out = pop_capture();
            removed.push((on, calls.lock().unwrap().iter().any(|l| l.starts_with("rm -f")), out.contains("[SANDBOX KEPT]")));
        }
        // a @RUN that is still running when the wait ends stops the sandbox even for the trust that comes back
        let old_wait = std::env::var("LLM_HARNESS_SANDBOX_WAIT").ok();
        #[allow(unused_unsafe)]
        unsafe {
            std::env::set_var("LLM_HARNESS_SANDBOX_WAIT", "0");
        }
        {
            let _busy = crate::engine::r3::sandbox::SandboxBusyGuard::enter(&sandbox_name(), "cargo build");
            *KEEP_SANDBOX.lock().unwrap() = Some(("w".into(), "py:3".into()));
            calls.lock().unwrap().clear();
            let mut data = json!({"k": t.clone()});
            push_capture();
            let on = trust_off(&mut data, "k", &t, &json!({"branch": "trust/w"}), "c");
            let out = pop_capture();
            removed.push((on, calls.lock().unwrap().iter().any(|l| l.starts_with("rm -f")), out.contains("[SANDBOX KEPT]")));
        }
        #[allow(unused_unsafe)]
        unsafe {
            match &old_wait {
                Some(w) => std::env::set_var("LLM_HARNESS_SANDBOX_WAIT", w),
                None => std::env::remove_var("LLM_HARNESS_SANDBOX_WAIT"),
            }
        }
        *KEEP_SANDBOX.lock().unwrap() = None;
        *TEST_DOCKER_RUN.lock().unwrap_or_else(|e| e.into_inner()) = None;
        #[allow(unused_unsafe)]
        unsafe {
            match &old_home {
                Some(h) => std::env::set_var("LLM_HARNESS_HOME", h),
                None => std::env::remove_var("LLM_HARNESS_HOME"),
            }
        }
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!(removed, vec![(true, false, true), (true, true, false), (true, true, false), (true, true, false)], "c/p for the same chat keeps it; k, d, r (no keep mark), another chat's mark and a @RUN outlasting the wait remove it");
    }

    #[test]
    fn a_keep_waits_for_another_commands_index_lock_and_never_deletes_it() {
        // Comment (constraint): run_git shares the process's git cache with git_cache_and_constants and the suite ports, which hold SERIAL
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let d = repo("lock");
        let dir = d.to_string_lossy().to_string();
        let lock = d.join(".git/index.lock");
        std::fs::write(&lock, "").unwrap();
        let held = lock.clone();
        let freer = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(1200));
            std::fs::remove_file(held).unwrap();
        });
        let t0 = std::time::Instant::now();
        let first = git_change(&["-C", &dir, "commit", "--allow-empty", "-q", "-m", "two"]);
        let waited = t0.elapsed().as_secs_f64();
        freer.join().unwrap();
        std::fs::write(&lock, "").unwrap();
        push_capture();
        let t1 = std::time::Instant::now();
        let second = git_change(&["-C", &dir, "commit", "--allow-empty", "-q", "-m", "three"]);
        let gave_up = t1.elapsed().as_secs_f64();
        let out = pop_capture();
        assert_eq!(first.0, 0, "the commit went through once the lock was free: {first:?}");
        assert!(waited >= 1.0, "it waited for the lock ({waited}s)");
        assert_ne!(second.0, 0);
        assert!((KEEP_LOCK_WAIT_S..KEEP_LOCK_WAIT_S + 4.0).contains(&gave_up), "a bounded wait ({gave_up}s)");
        assert!(out.contains("[INDEX LOCKED]") && out.contains("index.lock"), "{out}");
        assert!(lock.exists(), "the lock is never deleted");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_keep_whose_merge_fails_gives_the_trust_back_and_can_be_answered_again() {
        // Comment (constraint): checkpoint_act works in the cwd and keeps trust in the harness home, both process-wide; changed inside this process they broke 6 tests running alongside, so the keep runs in a child copy of this test binary with its own folder and home
        let home = std::env::temp_dir().join(format!("keep-home-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        crate::storage::make_dirs(&home).unwrap();
        let d = repo("merge");
        let base_sha = git_in(&d, &["rev-parse", "HEAD"]);
        git_in(&d, &["switch", "-q", "-c", "trust/w"]);
        std::fs::write(d.join("a.txt"), "2\n").unwrap();
        git_in(&d, &["commit", "-q", "-am", "chat"]);
        git_in(&d, &["switch", "-q", "main"]);
        std::fs::write(d.join("a.txt"), "3\n").unwrap();
        git_in(&d, &["commit", "-q", "-am", "owner"]);
        git_in(&d, &["switch", "-q", "trust/w"]);
        let o = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "engine::r3::keep::tests::failed_merge_keep_in_this_folder", "--nocapture", "--test-threads=1"])
            .current_dir(&d)
            .env("LLM_HARNESS_HOME", &home)
            .env("KEEP_TEST_BASE", &base_sha)
            .output()
            .unwrap();
        let shown = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&home);
        assert!(o.status.success() && shown.contains("1 passed"), "{shown}");
    }

    #[test]
    #[ignore = "run by a_keep_whose_merge_fails_gives_the_trust_back_and_can_be_answered_again, in its own folder and home"]
    fn failed_merge_keep_in_this_folder() {
        let Ok(base_sha) = std::env::var("KEEP_TEST_BASE") else { return };
        let d = std::env::current_dir().unwrap();
        let t = json!({"session": "w", "until": null, "checkpoint": {"branch": "trust/w", "base_branch": "main", "base_sha": base_sha}});
        let mut data = json!({"k": t.clone()});
        push_capture();
        checkpoint_act(&mut data, "k", "keep", &[]);
        let out1 = pop_capture();
        let branch = git_in(&d, &["rev-parse", "--abbrev-ref", "HEAD"]);
        let status = git_in(&d, &["status", "--porcelain"]);
        let saved = load_json(std::path::Path::new(&trust_path()), json!({}));
        push_capture();
        checkpoint_act(&mut data, "k", "keep", &[]);
        let out2 = pop_capture();
        assert!(out1.contains("[TRUST OFF]") && out1.contains("[MERGE FAILED]") && out1.contains("[TRUST ON]"), "{out1}");
        assert_eq!(data["k"], t, "the trust from before the keep");
        assert_eq!(saved["k"], t, "and in trust.json");
        assert_eq!(branch, "trust/w", "back on the checkpoint branch");
        assert_eq!(status, "", "no merge left behind");
        assert!(out2.contains("[MERGE FAILED]") && out2.contains("[TRUST ON]"), "the review can be answered again: {out2}");
    }

    #[test]
    fn worktree_holding_branch_cases() {
        let porcelain = "\
worktree D:/Work/Web/project/llm_harness
HEAD 90adc19
branch refs/heads/trust/rust-infra

worktree D:/Work/Web/project/llm_harness.tree-sync-fixes
HEAD 807af03
branch refs/heads/main

worktree D:/Work/Web/project/llm_harness.detached
HEAD abcdef0
detached

worktree D:/Work/Web/project/llm_harness.prefix
HEAD 1234567
branch refs/heads/main-wip
";
        assert_eq!(
            worktree_holding_branch(porcelain, "main", r"d:\Work\Web\project\llm_harness\"),
            Some("D:/Work/Web/project/llm_harness.tree-sync-fixes".to_string())
        );
        assert_eq!(
            worktree_holding_branch(porcelain, "main", "D:/Work/Web/project/llm_harness.tree-sync-fixes"),
            None
        );
        assert_eq!(
            worktree_holding_branch(porcelain, "other", "D:/Work/Web/project/llm_harness"),
            None
        );
        assert_eq!(
            worktree_holding_branch(porcelain, "main", ""),
            None
        );
        let prefix_only = "\
worktree /repo
HEAD 1
branch refs/heads/trust

worktree /repo.wip
HEAD 2
branch refs/heads/main-wip
";
        assert_eq!(worktree_holding_branch(prefix_only, "main", "/repo"), None);
    }
}
