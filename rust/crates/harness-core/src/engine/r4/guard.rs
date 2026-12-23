// /llm_harness/rust/crates/harness-core/src/engine/r4/guard.rs
//! harness.py L22172-22270: the update guard run before an update's pull, and the workspace line's mode label.

use super::mode::{_harness_default_branch, clone_role, is_harness_clone, CLONE_ROLE};
use super::stubs::{ask_line, kb_inbox_dir, print};
use crate::engine::common::{localtime, normcase, now, strftime};
use crate::engine::r1::pyos::{os_path_abspath, os_path_basename, os_path_isfile, os_path_join};
use crate::engine::r1::{gv, run_git, HARNESS_DIR, MODE, SHARED_DIR, WORKSPACE_NOTES_DIR};
use std::collections::BTreeSet;
use std::io::IsTerminal;

fn tail200(s: &str) -> String {
    let t: Vec<char> = s.trim().chars().collect();
    t[t.len().saturating_sub(200)..].iter().collect()
}

fn err_or_out(err: &str, out: &str) -> String {
    tail200(if err.is_empty() { out } else { err })
}

fn dirty_files() -> Vec<String> {
    run_git(&["status", "--porcelain", "-uno"]).1.lines().filter(|l| !l.trim().is_empty() && !l.trim_end().ends_with("tokens.json")).map(|l| l.chars().skip(3).collect::<String>().trim().trim_matches('"').to_string()).collect()
}

fn answer(prompt: &str) -> String {
    match std::env::var("LLM_HARNESS_UPDATE_ANSWER") {
        Ok(a) => a,
        Err(_) => if std::io::stdin().is_terminal() { ask_line(prompt).unwrap_or_default() } else { String::new() },
    }
}

fn yes(a: &str) -> bool {
    ["y", "yes"].contains(&a.trim().to_lowercase().as_str())
}

/// --update-guard <harness folder>: run by run.cmd and run.sh right before an update's pull. First checks whether the checkout was left on a non-default branch (an empty/merged leftover branch is switched back to the default branch automatically; one with unmerged commits asks before switching and one with uncommitted changes skips the update instead of pulling the wrong branch). Then, in a user's clone of the harness (clone_role) with commits or changes to tracked files of its own, lists them and asks whether to set them aside on a backup branch (knowledge files copied to the knowledge inbox first, so they stay searchable) and take the update. Exit 0 to pull, 3 to skip the update.
pub fn update_guard_cli() -> i32 {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).filter(|a| a != "--update-guard").collect();
    if args.len() != 1 || !std::path::Path::new(&args[0]).is_dir() {
        return 0;
    }
    if std::env::set_current_dir(&args[0]).is_err() {
        panic!("OSError: cannot chdir to {}", args[0]);
    }
    if !is_harness_clone(".") {
        return 0;
    }
    #[allow(unused_unsafe)]
    unsafe {
        std::env::set_var("GIT_TERMINAL_PROMPT", "0")
    };
    // Comment (decision): an old session's empty leftover branch must not make menu u pull the wrong branch or silently skip pulling when it has no upstream
    let cur = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1.trim().to_string();
    let default = _harness_default_branch();
    if !default.is_empty() && !cur.is_empty() && cur != default {
        let dirty_br = dirty_files();
        let (c_cnt, out_cnt, _) = run_git(&["rev-list", "--count", &format!("{}..HEAD", default)]);
        let oc = out_cnt.trim();
        let ahead_default: i64 = if c_cnt == 0 && !oc.is_empty() && oc.chars().all(|c| c.is_ascii_digit()) { oc.parse().unwrap_or(1) } else { 1 };
        if dirty_br.is_empty() && ahead_default == 0 {
            let (code, out, err) = run_git(&["switch", "--quiet", &default]);
            if code != 0 {
                print(&format!("  [NOT UPDATED] on branch '{}', not '{}', and could not switch ({})", cur, default, err_or_out(&err, &out)));
                return 3;
            }
            print(&format!("  [BRANCH] switched from empty branch '{}' back to '{}' before pulling", cur, default));
        } else if !dirty_br.is_empty() {
            print(&format!("  [BRANCH] this harness copy is on branch '{}', not '{}', with uncommitted changes:", cur, default));
            for f in dirty_br.iter().take(10) {
                print(&format!("    changed {}", f));
            }
            if dirty_br.len() > 10 {
                print("    and more");
            }
            print(&format!("  [NOT UPDATED] finish or commit your work on '{}' and switch to '{}' before updating", cur, default));
            return 3;
        } else {
            print(&format!("  [BRANCH] this harness copy is on branch '{}', not '{}' ({} commit(s) not on '{}')", cur, default, ahead_default, default));
            if !yes(&answer(&format!("  Switch to '{}' and pull it? (y/N) ", default))) {
                print(&format!("  [NOT UPDATED] staying on '{}'; switch to '{}' to update from it", cur, default));
                return 3;
            }
            let (code, out, err) = run_git(&["switch", "--quiet", &default]);
            if code != 0 {
                print(&format!("  [NOT UPDATED] could not switch to '{}' ({})", default, err_or_out(&err, &out)));
                return 3;
            }
            print(&format!("  [BRANCH] switched to '{}' (your branch '{}' is kept as is); taking the update", default, cur));
        }
    }
    if clone_role(".") != "user" {
        return 0;
    }
    run_git(&["fetch", "--quiet"]);
    if run_git(&["rev-parse", "--verify", "--quiet", "@{u}"]).0 != 0 {
        return 0;
    }
    let ahead: Vec<String> = run_git(&["log", "--format=%h %s", "@{u}..HEAD"]).1.lines().filter(|l| !l.trim().is_empty()).map(String::from).collect();
    // Comment (decision): the launcher parks tokens.json before the pull and merges it back afterward, so its counts are not the user's changes
    let dirty = dirty_files();
    if ahead.is_empty() && dirty.is_empty() {
        return 0;
    }
    print("  This copy of the harness has changes of its own that the update would collide with:");
    for l in ahead.iter().take(10) {
        print(&format!("    commit {}", l));
    }
    for f in dirty.iter().take(10) {
        print(&format!("    changed {}", f));
    }
    if ahead.len() + dirty.len() > 20 {
        print("    and more");
    }
    // Comment (decision): the owner wants a user's own changes in the shared harness files offered for revert when an update comes, never thrown away; setup used to suggest git reset --hard (2026-12-09)
    if !yes(&answer("  Set them aside on a backup branch and take the update? (y/N) ")) {
        print("  [NOT UPDATED] your changes stay as they are and this update is skipped; run the update again and answer y to take it (your changes then wait on a backup branch)");
        return 3;
    }
    let mut files: BTreeSet<String> = dirty.iter().cloned().collect();
    files.extend(run_git(&["diff", "--name-only", "@{u}...HEAD"]).1.lines().filter(|f| !f.trim().is_empty()).map(String::from));
    let stamp = strftime("%Y%m%d-%H%M%S", &localtime(now()));
    let mut kept: Vec<String> = Vec::new();
    for f in &files {
        if f.starts_with("knowledge/") && f.ends_with(".txt") && os_path_isfile(f) {
            let _ = crate::storage::make_dirs(kb_inbox_dir());
            let base = os_path_basename(f);
            let dst = os_path_join(&[&kb_inbox_dir(), &format!("{}-kept-{}.txt", &base[..base.len() - 4], stamp)]);
            if let Err(e) = std::fs::copy(f, &dst) {
                panic!("OSError: {}", e);
            }
            kept.push(dst);
        }
    }
    let branch = format!("harness-local-{}", stamp);
    let cur = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1.trim().to_string();
    run_git(&["branch", &branch]);
    if !dirty.is_empty() {
        let mut cmd: Vec<&str> = if run_git(&["var", "GIT_AUTHOR_IDENT"]).0 == 0 { vec![] } else { vec!["-c", "user.name=llm_harness", "-c", "user.email=llm-harness@localhost"] };
        run_git(&["switch", "--quiet", &branch]);
        run_git(&["add", "-u"]);
        cmd.extend(["commit", "--quiet", "-m", "local changes set aside before a harness update"]);
        run_git(&cmd);
        run_git(&["switch", "--quiet", &cur]);
    }
    let (code, out, err) = run_git(&["reset", "--hard", "--quiet", "@{u}"]);
    if code != 0 {
        print(&format!("  [NOT UPDATED] could not take the update ({}); your changes are on branch {}", err_or_out(&err, &out), branch));
        return 3;
    }
    let kb = if kept.is_empty() { String::new() } else { format!("; your knowledge entries stay searchable from {}", kept.join(", ")) };
    print(&format!("  [SET ASIDE] your changes are on branch {} (git log {} shows them){}; taking the update", branch, branch, kb));
    0
}

pub fn mode_label() -> String {
    if gv(&MODE) != "git" {
        return "no-git mode (state in the memory folder, git directives off)".into();
    }
    if *CLONE_ROLE.lock().unwrap() == "user" {
        return format!("git mode, your own copy of the harness's repository: the harness keeps its memory for it in {} and never commits it here (--role contributor <this folder> if you develop the harness)", gv(&WORKSPACE_NOTES_DIR));
    }
    if normcase(&os_path_abspath(&gv(&HARNESS_DIR))) != normcase(&os_path_abspath(&gv(&SHARED_DIR))) {
        return "git mode, worktree (script numbers shared with the main checkout; sessions, scopes and undo are this folder's own)".into();
    }
    "git mode".into()
}
