// /llm_harness/rust/crates/harness-core/src/engine/r1/repo_ops.rs
//! harness.py run_repo_ops (L3345 on): @GIT_BRANCH, @GIT_WORKTREE, @GIT_TAG, @GIT_PUSH, @GIT_PULL, @GIT_MERGE and the
//! other repository actions, each through repo_guard. Python's one long function is split into one function per
//! action kind; each returns false where Python returns False (the script's later git steps do not run).

use super::ci::ci_wait;
use super::consts::*;
use super::footer_git::count_pair;
use super::footer_more::run_git_network;
use super::git::{park_tokens, run_git, unpark_tokens, upstream_ref};
use super::git_accounts::{add_account, announce_account, gh_after_pin, known_accounts, new_branch_problem, offer_account_pin, remember_base, remote_login_info, repo_guard};
use super::io::{load_json, read_text};
use super::payload::truthy;
use super::pyos::{os_path_abspath, os_path_basename, os_path_join, py_splitlines};
use super::git_ops::git_policy;
use super::stubs::{ask_key, merge_check, print, scope_path_covers, session_branch_mismatch, sessions_path, state_lock, trust_key, trust_path, trusted_pull, CURRENT_SESSION};
use crate::engine::common::{localtime, normcase, now, strftime};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::LazyLock;

fn lines(s: &str) -> Vec<String> {
    py_splitlines(s).into_iter().map(|l| l.to_string()).collect()
}

fn op_str(op: &Value, key: &str) -> String {
    op.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

/// (err or out).splitlines()[-1] if (err or out) else "exit code %d" % rc
fn last_or_code(err: &str, out: &str, rc: i32) -> String {
    let said = if err.is_empty() { out } else { err };
    if said.is_empty() { format!("exit code {}", rc) } else { lines(said).pop().unwrap_or_default() }
}

fn exists_ref(r: &str) -> bool {
    run_git(&["rev-parse", "--verify", "-q", r]).0 == 0
}

/// The files git lists as unmerged.
fn unmerged_paths() -> Vec<String> {
    lines(&run_git(&["diff", "--name-only", "--diff-filter=U"]).1).into_iter().filter(|p| !p.trim().is_empty()).collect()
}

static MARKERS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^(<{7}|>{7})( |$)").unwrap());

/// The unmerged files that still hold conflict markers (or cannot be read).
fn still_marked(paths: &[String]) -> Vec<String> {
    paths.iter().filter(|p| std::fs::read(p.as_str()).map_or(true, |b| MARKERS.is_match(&String::from_utf8_lossy(&b)))).cloned().collect()
}

fn backup_ref() -> String {
    format!("refs/llm_harness/backup/{}", strftime("%Y%m%d-%H%M%S", &localtime(now())))
}

fn tokens_path() -> String {
    format!("{}/tokens.json", gv(&WORKSPACE_NOTES_DIR))
}

/// @GIT_BRANCH <name> [from <base>]: switch to a branch, creating it when it does not exist.
pub fn repo_op_branch(op: &Value, policy: &Value, here: &str) -> bool {
    let name = op_str(op, "name");
    let base = op.get("base").and_then(Value::as_str).filter(|b| !b.is_empty()).map(String::from);
    let exists = !name.is_empty() && exists_ref(&format!("refs/heads/{}", name));
    let mut why = if exists { String::new() } else { new_branch_problem(&name, policy) };
    if why.is_empty() {
        why = repo_guard("switching branches", true, true);
    }
    if !why.is_empty() {
        print(&format!("  [BRANCH REFUSED] {}. Nothing changed.", why));
        return false;
    }
    // Comment (decision): the local token counts (never committed alone, changed by every paste) are set aside around a switch to an existing branch and merged back, exactly as for a pull; git refuses the switch when that branch commits a different tokens.json
    let parked = if exists { park_tokens(&lines(&run_git(&["diff", "--name-only", "HEAD", &name, "--"]).1)) } else { None };
    let (rc, out, err) = {
        let _lock = state_lock("repo_op_branch");
        let mut args = if exists { vec!["switch", name.as_str()] } else { vec!["switch", "-c", name.as_str()] };
        if !exists {
            if let Some(b) = &base {
                args.push(b);
            }
        }
        run_git(&args)
    };
    let tokens_note = parked.as_ref().map_or(String::new(), |p| unpark_tokens(p, rc == 0));
    if rc != 0 {
        print(&format!("  [BRANCH FAILED] {}. Nothing changed.", if err.is_empty() { &out } else { &err }));
        return false;
    }
    let from = base.unwrap_or_else(|| here.to_string());
    if !exists {
        remember_base(&name, json!(from));
    }
    print(&format!("  [BRANCH] now on {}{}", name, if exists { String::new() } else { format!(" (new, from {})", from) }));
    if !tokens_note.is_empty() {
        print(&format!("  -> tokens.json: the local token counts were set aside for the switch and {} (still uncommitted)", tokens_note));
    }
    true
}

static WT_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\w.\-]+").unwrap());

/// Return porcelain status lines from a worktree that are NOT solely the auto-updated tokens.json file.
pub fn worktree_dirty_non_tokens(porcelain: &str, notes_dir: &str) -> Vec<String> {
    let mut tok_paths: Vec<String> = crate::storage::MEMORY_DIRS.iter().map(|d| format!("{d}/tokens.json")).collect();
    let nd = notes_dir.replace('\\', "/").trim_end_matches('/').to_string();
    if !nd.is_empty() && !crate::storage::MEMORY_DIRS.contains(&nd.as_str()) {
        tok_paths.push(format!("{nd}/tokens.json"));
    }
    lines(porcelain)
        .into_iter()
        .filter(|l| !l.trim().is_empty())
        .filter(|l| {
            let path = l.chars().skip(3).collect::<String>().trim_matches('"').replace('\\', "/");
            !tok_paths.iter().any(|tp| path == *tp)
        })
        .collect()
}

/// @GIT_WORKTREE add <branch> [from <base>] | list | remove <branch or path>.
pub fn repo_op_worktree(op: &Value, policy: &Value, here: &str) -> bool {
    let args: Vec<String> = op.get("args").and_then(Value::as_array).map_or(Vec::new(), |a| a.iter().map(|x| x.as_str().map_or_else(|| x.to_string(), String::from)).collect());
    let first = args.first().map(String::as_str);
    if first == Some("list") {
        print(&format!("  {}", run_git(&["worktree", "list"]).1.replace('\n', "\n  ")));
        return true;
    }
    if first == Some("add") && (args.len() == 2 || args.len() == 4) && (args.len() == 2 || args[2] == "from") {
        let name = &args[1];
        let base = if args.len() == 4 { Some(args[3].clone()) } else { None };
        let exists = exists_ref(&format!("refs/heads/{}", name));
        let mut why = if exists { String::new() } else { new_branch_problem(name, policy) };
        if why.is_empty() {
            why = repo_guard("adding a worktree", false, false);
        }
        if !why.is_empty() {
            print(&format!("  [WORKTREE REFUSED] {}. Nothing changed.", why));
            return false;
        }
        let path = os_path_abspath(&os_path_join(&["..", &format!("{}.{}", os_path_basename(&os_path_abspath(".")), WT_NAME.replace_all(name, "-"))]));
        let mut gargs: Vec<&str> = if exists { vec!["worktree", "add", &path, name] } else { vec!["worktree", "add", "-b", name, &path] };
        if !exists {
            if let Some(b) = base.as_deref().filter(|b| !b.is_empty()) {
                gargs.push(b);
            }
        }
        let (rc, out, err) = run_git(&gargs);
        if rc != 0 {
            print(&format!("  [WORKTREE FAILED] {}. Nothing changed.", if err.is_empty() { &out } else { &err }));
            return false;
        }
        let from = base.filter(|b| !b.is_empty()).unwrap_or_else(|| here.to_string());
        if !exists {
            remember_base(name, json!(from));
        }
        print(&format!("  [WORKTREE] {} on branch {}{}\n  -> continue that work with '@WORKSPACE {}'; script numbers stay shared, claims and undo are that folder's own", path, name, if exists { String::new() } else { format!(" (new, from {})", from) }, path));
        return true;
    }
    if first == Some("remove") && args.len() == 2 {
        let listing = run_git(&["worktree", "list", "--porcelain"]).1;
        let mut target: Option<String> = None;
        let want = normcase(&os_path_abspath(&args[1]));
        for block in listing.split("\n\n") {
            let wt: HashMap<String, String> = lines(block).iter().filter_map(|l| l.split_once(' ')).map(|(k, v)| (k.to_string(), v.to_string())).collect();
            if wt.get("branch").map(String::as_str) == Some(format!("refs/heads/{}", args[1]).as_str()) || normcase(&os_path_abspath(wt.get("worktree").map_or("", String::as_str))) == want {
                target = wt.get("worktree").cloned();
            }
        }
        let here_n = normcase(&os_path_abspath("."));
        let t = match target.filter(|t| !t.is_empty()) {
            None => {
                print(&format!("  [WORKTREE REFUSED] no other worktree is on {}. Nothing changed.", args[1]));
                return false;
            }
            Some(t) if normcase(&os_path_abspath(&t)) == here_n => {
                print("  [WORKTREE REFUSED] this is the checkout the script runs in. Nothing changed.");
                return false;
            }
            Some(t) => t,
        };
        // Comment (decision): harness auto-updates tokens.json on every paste/run, so only non-tokens dirty files should block removing a finished worktree
        let wt_st = run_git(&["-C", &t, "status", "--porcelain"]).1;
        let non_tok = worktree_dirty_non_tokens(&wt_st, &gv(&WORKSPACE_NOTES_DIR));
        if !non_tok.is_empty() {
            print(&format!("  [WORKTREE REFUSED] {} has uncommitted or untracked changes; commit them there first. Nothing changed.", t));
            return false;
        }
        let force_tokens = !wt_st.trim().is_empty();
        if force_tokens {
            print(&format!("  (ignoring auto-updated tokens.json in {})", t));
        }
        let mut rm_args = vec!["worktree", "remove"];
        if force_tokens {
            rm_args.push("--force");
        }
        rm_args.push(&t);
        let (rc, out, err) = run_git(&rm_args);
        if rc != 0 {
            print(&format!("  [WORKTREE FAILED] {}. Nothing changed.", if err.is_empty() { &out } else { &err }));
            return false;
        }
        print(&format!("  [WORKTREE] removed {} (its branch stays; its undo journal went with the folder)", t));
        return true;
    }
    print("  [WORKTREE REFUSED] use '@GIT_WORKTREE add <branch> [from <base>]', '@GIT_WORKTREE list' or '@GIT_WORKTREE remove <branch or path>'. Nothing changed.");
    false
}


static TAG_OK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^v?\d+\.\d+(?:\.\d+)?(?:[-+.][\w.\-]+)?$").unwrap());

/// @GIT_TAG <version> [message]: an annotated release tag on HEAD; a refused tag changes nothing and lets the script's other git steps run.
pub fn repo_op_tag(op: &Value, policy: &Value) -> bool {
    let name = op_str(op, "name");
    let mut why = String::new();
    if !TAG_OK.is_match(&name) {
        why = format!("'{}' is not a version tag like v1.4.0 or v3.17", name);
    } else if exists_ref(&format!("refs/tags/{}", name)) {
        why = format!("tag {} already exists", name);
    }
    let src = policy.get("tags_from").filter(|s| truthy(s)).and_then(Value::as_str).map(String::from);
    if why.is_empty() {
        why = repo_guard("tagging", true, false);
        if why.is_empty() {
            why = crate::engine::r2::githolder::guard_here(&crate::engine::r2::githolder::Shared::Tag);
        }
    }
    if why.is_empty() {
        if let Some(src) = &src {
            if run_git(&["merge-base", "--is-ancestor", "HEAD", src]).0 != 0 {
                why = format!("this commit is not part of {}'s history; this project tags only commits on {}", src, src);
            }
        }
    }
    if why.is_empty() && policy.get("tag_changelog").map_or(false, truthy) {
        let log = read_text("CHANGELOG.md").unwrap_or_default();
        let ver = name.trim_start_matches('v');
        if !Regex::new(&format!(r"(?m)^##\s+v?{}\b", regex::escape(ver))).map_or(false, |r| r.is_match(&log)) {
            why = format!("CHANGELOG.md has no '## {}' section, which this project requires before tagging", ver);
        }
    }
    if !why.is_empty() {
        print(&format!("  [TAG REFUSED] {}. Nothing changed.", why));
        // Comment (decision): a refused tag changes nothing, so the script's other git steps (a branch push) still run
        return true;
    }
    let msg = op.get("msg").and_then(Value::as_str).filter(|m| !m.is_empty()).map_or_else(|| format!("release {}", name), String::from);
    let (rc, out, err) = run_git(&["tag", "-a", &name, "-m", &msg]);
    if rc != 0 {
        print(&format!("  [TAG FAILED] {}. Nothing changed.", if err.is_empty() { &out } else { &err }));
        return false;
    }
    print(&format!("  [TAGGED] {} at {}\n  -> publish it with @GIT_PUSH tag {} once the user says so (a pushed release tag can start a deployment)", name, run_git(&["rev-parse", "--short", "HEAD"]).1, name));
    true
}

static PUSH_REJECTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"rejected|non-fast-forward|fetch first").unwrap());

/// The base branch recorded by this project's active trust checkpoint (e.g. a swarm integration branch), or empty.
pub fn checkpoint_base_branch() -> String {
    load_json(&trust_path(), json!({}))
        .get(trust_key().as_str())
        .and_then(|t| t.get("checkpoint"))
        .and_then(|c| c.get("base_branch"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

fn valid_branch_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && !name.contains(':')
        && !name.contains("..")
        && !name.chars().any(char::is_whitespace)
}

/// True when `what` names this project's checkpoint base branch (used to route trusted `@GIT_PUSH <branch>` to the desk).
pub fn is_checkpoint_base_push(what: &str) -> bool {
    let w = what.trim();
    let base = checkpoint_base_branch();
    !base.is_empty() && valid_branch_name(w) && w == base
}

/// Where a branch that this folder cannot push by name can be pushed from: another checkout of this repository that is on it, or whose trust checkpoint started from it (None when there is none).
pub fn push_folder_hint(branch: &str) -> Option<String> {
    if !valid_branch_name(branch) || branch == checkpoint_base_branch() {
        return None;
    }
    let all = load_json(&trust_path(), json!({}));
    let base = |f: &str| all.get(crate::engine::r2::deskact::norm_real_path(f).as_str()).and_then(|t| t.get("checkpoint")).and_then(|c| c.get("base_branch")).and_then(Value::as_str).unwrap_or("").to_string();
    let on = |f: &str| crate::engine::mainrun::head_file_branch(std::path::Path::new(f)).unwrap_or_default();
    let folder = crate::engine::r3::messages::sibling_checkouts().into_iter().map(|(f, _)| f).find(|f| on(f) == branch || base(f) == branch)?;
    Some(format!("; '{branch}' is pushed from the folder {folder}: send '@GIT_PUSH {branch}' with '@WORKSPACE {folder}'"))
}

/// Why this `@GIT_PUSH` can only be refused, known before the user is asked ('' when it may go).
pub fn push_target_problem(what: &str) -> String {
    let branch = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1;
    match parse_push_target(what, &branch, &checkpoint_base_branch()) {
        Err(msg) => format!("{msg}{}", push_folder_hint(what.trim()).unwrap_or_default()),
        Ok(_) => String::new(),
    }
}

/// Parsed target of `@GIT_PUSH [tag <name> | <branch>]`.
#[derive(Debug, PartialEq, Eq)]
pub enum PushTarget {
    CurrentBranch,
    NamedBranch(String),
    Tag(String),
}

/// Parse `@GIT_PUSH` argument: empty for current branch, `tag <name>`, or the checkpoint's `base_branch`.
pub fn parse_push_target(what: &str, current: &str, base_branch: &str) -> Result<PushTarget, String> {
    let w = what.trim();
    if w.is_empty() {
        return Ok(PushTarget::CurrentBranch);
    }
    if w.to_lowercase().starts_with("tag ") {
        let tag = w.chars().skip(4).collect::<String>().trim().to_string();
        if !tag.is_empty() {
            return Ok(PushTarget::Tag(tag));
        }
    }
    if valid_branch_name(w) && (w == current || (!base_branch.is_empty() && w == base_branch)) {
        return Ok(if w == current { PushTarget::CurrentBranch } else { PushTarget::NamedBranch(w.to_string()) });
    }
    Err("use '@GIT_PUSH' for the current branch, '@GIT_PUSH <branch>' for this chat's checkpoint base branch, or '@GIT_PUSH tag <name>' for one tag".into())
}

/// @GIT_PUSH (the current branch), @GIT_PUSH <checkpoint base_branch>, or @GIT_PUSH tag <name>: never forced, never a protected branch.
pub fn repo_op_push(op: &Value, policy: &Value) -> bool {
    let what = op_str(op, "what").trim().to_string();
    let branch = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1;
    let base_branch = checkpoint_base_branch();
    let parsed = parse_push_target(&what, &branch, &base_branch);
    let (tag, target_branch, is_named) = match &parsed {
        Ok(PushTarget::Tag(t)) => (t.clone(), String::new(), false),
        Ok(PushTarget::NamedBranch(b)) => (String::new(), b.clone(), true),
        Ok(PushTarget::CurrentBranch) => (String::new(), branch.clone(), false),
        Err(_) => (String::new(), String::new(), false),
    };
    let (rc_up, up, _) = if is_named {
        let r = run_git(&["rev-parse", "--abbrev-ref", &format!("{}@{{u}}", target_branch)]);
        (r.0, r.1.trim().to_string(), r.2)
    } else {
        upstream_ref()
    };
    let remotes: Vec<String> = run_git(&["remote"]).1.split_whitespace().map(String::from).collect();
    let remote = if rc_up == 0 { up.split('/').next().unwrap_or("").to_string() } else if remotes.iter().any(|r| r == "origin") { "origin".to_string() } else if remotes.len() == 1 { remotes[0].clone() } else { String::new() };
    let mut why = String::new();
    if let Err(msg) = parsed {
        why = format!("{msg}{}", push_folder_hint(&what).unwrap_or_default());
    } else if remote.is_empty() {
        why = "there is no remote to push to (git remote add origin <url>)".into();
    } else if !tag.is_empty() {
        if !exists_ref(&format!("refs/tags/{}", tag)) {
            why = format!("there is no tag {} here; create it with @GIT_TAG first", tag);
        }
    } else if is_named {
        if !exists_ref(&format!("refs/heads/{}", target_branch)) {
            why = format!("there is no local branch {} here", target_branch);
        } else if policy.get("protected").and_then(Value::as_array).map_or(false, |a| a.iter().any(|x| x.as_str() == Some(target_branch.as_str()))) {
            why = format!("{} is a protected branch (git.json): push a feature branch and merge it by pull request", target_branch);
        }
    } else if branch == "HEAD" {
        why = "HEAD is detached; switch to a branch first".into();
    } else if policy.get("protected").and_then(Value::as_array).map_or(false, |a| a.iter().any(|x| x.as_str() == Some(branch.as_str()))) {
        why = format!("{} is a protected branch (git.json): push a feature branch and merge it by pull request", branch);
    }
    if tag.is_empty() && !is_named && why.is_empty() {
        let bm = session_branch_mismatch(&branch);
        if !bm.is_empty() {
            print(&format!("  [BRANCH MISMATCH] {}. Nothing was pushed -> switch back, use @GIT_WORKTREE add <branch>, or re-claim @SCOPE on '{}' if intentional.", bm, branch));
            return false;
        }
    }
    if why.is_empty() {
        why = repo_guard("pushing", false, false);
    }
    if why.is_empty() {
        use crate::engine::r2::githolder::{guard_here, Shared};
        why = guard_here(&if tag.is_empty() { Shared::Push(target_branch.clone()) } else { Shared::Tag });
    }
    if !why.is_empty() {
        print(&format!("  [PUSH REFUSED] {}. Nothing was pushed.", why));
        return false;
    }
    let mut ahead: Vec<String> = Vec::new();
    let (args, shown): (Vec<String>, String) = if !tag.is_empty() {
        (vec!["push".into(), remote.clone(), format!("refs/tags/{}", tag)], format!("tag {} -> {}", tag, remote))
    } else {
        if rc_up == 0 {
            let range = if is_named { format!("{}..{}", up, target_branch) } else { "@{u}..HEAD".to_string() };
            ahead = lines(&run_git(&["log", "--oneline", &range]).1);
        }
        if rc_up == 0 && ahead.is_empty() {
            print(&format!("  [PUSH] nothing to push: {} is level with {}", target_branch, up));
            return true;
        }
        let mut a = vec!["push".to_string()];
        if rc_up != 0 {
            a.push("-u".into());
        }
        // Comment (invariant): for a named checkpoint base branch checked out nowhere, push the explicit head ref to avoid ambiguity with tags
        let spec = if is_named { format!("refs/heads/{}:refs/heads/{}", target_branch, target_branch) } else { target_branch.clone() };
        a.extend([remote.clone(), spec]);
        (a, format!("{} -> {}/{}", target_branch, remote, target_branch))
    };
    offer_account_pin();
    announce_account();
    // Comment (invariant): a push is never forced and never takes a refspec from the script; a rejected push is reported, not overridden
    let argv: Vec<&str> = args.iter().map(String::as_str).collect();
    let (rc, out, err) = run_git_network(&argv, 120, false);
    let text = [out.as_str(), err.as_str()].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join("\n");
    if rc == 0 {
        print(&format!("  [PUSHED] {}{}", shown, if ahead.is_empty() { String::new() } else { format!(" ({} commit(s): {})", ahead.len(), ahead.iter().take(6).map(|c| c.split_whitespace().next().unwrap_or("")).collect::<Vec<_>>().join(", ")) }));
        print("  -> published; take it back with a revert commit, never a forced push");
        let what_ref = if !tag.is_empty() { format!("refs/tags/{}^{{commit}}", tag) } else if is_named { format!("refs/heads/{}", target_branch) } else { "HEAD".to_string() };
        ci_wait(&remote, run_git(&["rev-parse", &what_ref]).1.trim());
        return true;
    }
    if PUSH_REJECTED.is_match(&text) {
        print("  [PUSH REJECTED] the remote has commits this branch lacks (someone pushed first). Nothing was forced: bring them in first, then push again.");
        return false;
    }
    print(&format!("  [PUSH FAILED] {}", if text.is_empty() { format!("exit code {}", rc) } else { lines(&text).pop().unwrap_or_default() }));
    false
}

/// This session's claimed paths (sessions.json), empty without a session.
fn my_scope_paths() -> Vec<String> {
    let Some(cs) = CURRENT_SESSION.lock().unwrap().clone().filter(|c| !c.is_empty()) else { return Vec::new() };
    load_json(&sessions_path(), json!({})).get(&cs).and_then(|r| r.get("scope")).and_then(|s| s.get("paths")).and_then(Value::as_array).map_or(Vec::new(), |a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
}

/// @GIT_PULL [rebase | merge | --continue | --abort]: a plain pull only fast-forwards a clean checkout.
pub fn repo_op_pull(op: &Value, here: &str) -> bool {
    super::footer_git::upstream_forget();
    let mode = op_str(op, "arg").trim().to_lowercase();
    if !["", "rebase", "merge", "--continue", "--abort"].contains(&mode.as_str()) {
        print("  [PULL REFUSED] expected '@GIT_PULL [rebase | merge | --continue | --abort]'. Nothing changed.");
        return false;
    }
    let in_rebase = run_git(&["rev-parse", "-q", "--verify", "REBASE_HEAD"]).0 == 0;
    let in_merge = run_git(&["rev-parse", "-q", "--verify", "MERGE_HEAD"]).0 == 0;
    if mode == "--abort" || mode == "--continue" {
        if !(in_rebase || in_merge) {
            print("  [PULL REFUSED] no pull rebase or merge is in progress. Nothing changed.");
            return false;
        }
    }
    if mode == "--abort" {
        let (rc, out, err) = run_git(&[if in_rebase { "rebase" } else { "merge" }, "--abort"]);
        if rc != 0 {
            print(&format!("  [PULL FAILED] {}", last_or_code(&err, &out, rc)));
            return false;
        }
        print(&format!("  [PULL ABORTED] restored pre-{} state", if in_rebase { "rebase" } else { "merge" }));
        return true;
    }
    if mode == "--continue" {
        let unmerged = unmerged_paths();
        let still = still_marked(&unmerged);
        if !still.is_empty() {
            print(&format!("  [PULL REFUSED] conflict markers remain in: {}. Resolve them before '@GIT_PULL --continue'.", still.join(", ")));
            return false;
        }
        if !unmerged.is_empty() {
            let mut a = vec!["add", "--"];
            a.extend(unmerged.iter().map(String::as_str));
            run_git(&a);
        }
        if in_rebase {
            // Comment (decision): clipboard pastes between a rebase pause and --continue dirty tokens.json again, and git rebase --continue refuses with a misleading "mark them as resolved" error if any tracked file is unstaged
            let parked = park_tokens(&[tokens_path()]);
            let (rc, out, err) = run_git(&["-c", "core.editor=true", "rebase", "--continue"]);
            let tokens_note = parked.as_ref().map_or(String::new(), |p| unpark_tokens(p, rc == 0));
            if rc == 0 {
                print(&format!("  [PULLED] rebase completed on {}", here));
                if !tokens_note.is_empty() {
                    print(&format!("  -> tokens.json: the local token counts were set aside for the rebase and {} (still uncommitted)", tokens_note));
                }
                return true;
            }
            let conflicts = unmerged_paths();
            if !conflicts.is_empty() {
                print(&format!("  [PULL CONFLICTS] rebase stopped on the next commit with conflicts in {} file(s): {}", conflicts.len(), conflicts.join(", ")));
                print("  -> resolve the conflict markers with @HUNK, then run '@GIT_PULL --continue' (or undo with '@GIT_PULL --abort')");
                return false;
            }
            print(&format!("  [PULL FAILED] {}", last_or_code(&err, &out, rc)));
            return false;
        }
        let (rc, out, err) = run_git(&["commit", "--no-edit"]);
        if rc != 0 {
            print(&format!("  [PULL FAILED] {}", last_or_code(&err, &out, rc)));
            return false;
        }
        print(&format!("  [PULLED] merge commit completed on {}", here));
        return true;
    }
    let (rc_up, up, _) = upstream_ref();
    // Comment (decision): the user's own pull on a trust checkpoint branch was refused with a bare "no upstream" (2026-12-07), since a checkpoint never has one; it now pulls the way a trusted chat's pull does (the user's branch's upstream, into an empty checkpoint) and otherwise says the review returns to the user's branch
    let mut tr = if rc_up != 0 { load_json(&trust_path(), json!({})).get(trust_key().as_str()).filter(|t| truthy(t)).cloned().unwrap_or(json!({})) } else { json!({}) };
    if tr.get("checkpoint").and_then(|c| c.get("branch")).and_then(Value::as_str) == Some(here) {
        if trusted_pull(&mut tr, &mode) {
            return true;
        }
        let bb = tr["checkpoint"]["base_branch"].as_str().unwrap_or("");
        print(&format!("  -> {} is the trust checkpoint branch, which never has an upstream of its own: GitHub's commits belong on {}, so keep or discard the checkpoint in --trust review (either returns to {}), then pull there", here, bb, bb));
        return false;
    }
    let why = if rc_up != 0 { "this branch has no upstream to pull from (the first @GIT_PUSH sets one)".to_string() } else { repo_guard("pulling", true, true) };
    if !why.is_empty() {
        print(&format!("  [PULL REFUSED] {}. Nothing changed.", why));
        return false;
    }
    offer_account_pin();
    announce_account();
    let remote = up.split('/').next().unwrap_or("").to_string();
    let (rc, out, err) = run_git_network(&["fetch", "--quiet", &remote], 60, false);
    if rc != 0 {
        print(&format!("  [PULL FAILED] could not fetch {}: {}. Nothing changed.", up, last_or_code(&err, &out, rc)));
        return false;
    }
    let (ahead, behind) = count_pair("HEAD...@{u}");
    if behind == 0 {
        print(&format!("  [PULL] already up to date with {}", up));
        return true;
    }
    let files = lines(&run_git(&["diff", "--name-only", "HEAD...@{u}"]).1);
    if ahead != 0 && mode.is_empty() {
        let (rc, out, _) = run_git(&["merge-tree", "--write-tree", "--name-only", "HEAD", &up]);
        let verdict = if rc == 1 {
            let names: Vec<String> = lines(&out).into_iter().skip(1).take_while(|l| !l.trim().is_empty()).map(|l| l.trim().to_string()).collect();
            format!("merging them would conflict in: {}", names[..names.len().min(8)].join(", "))
        } else if rc == 0 {
            "merging them would be clean".to_string()
        } else {
            "this git cannot preview the merge".to_string()
        };
        print(&format!("  [PULL REFUSED] this branch is {} ahead and {} behind {}, so a fast-forward is impossible ({}). Nothing changed: tell the user, who decides between a merge and a rebase (apply with '@GIT_PULL rebase' or '@GIT_PULL merge').", ahead, behind, up, verdict));
        return false;
    }
    // Comment (invariant): plain @GIT_PULL only fast-forwards a clean checkout; explicit 'rebase' or 'merge' applies the user's chosen strategy after bookmarking HEAD and parking tokens.json
    let bookmark = backup_ref();
    run_git(&["update-ref", &bookmark, "HEAD"]);
    // Comment (decision): tokens.json changes with every paste on every machine and is never committed alone, so a pull whose incoming commits change it too would be refused by git; the local counts are set aside and merged back with the tokens merge rule
    let mut park_list = files.clone();
    if mode == "rebase" {
        park_list.push(tokens_path());
    }
    let parked = park_tokens(&park_list);
    let (rc, out, err) = match mode.as_str() {
        "rebase" => run_git(&["rebase", &up]),
        "merge" => run_git(&["merge", "--no-edit", &up]),
        _ => run_git(&["merge", "--ff-only", &up]),
    };
    let tokens_note = parked.as_ref().map_or(String::new(), |p| unpark_tokens(p, rc == 0));
    if rc != 0 {
        if mode == "rebase" || mode == "merge" {
            let conflicts = unmerged_paths();
            if !conflicts.is_empty() {
                let doing = if mode == "rebase" { format!("rebasing onto {}", up) } else { format!("merging {}", up) };
                print(&format!("  [PULL CONFLICTS] {} stopped with conflicts in {} file(s): {}", doing, conflicts.len(), conflicts.join(", ")));
                print(&format!("  -> resolve the conflict markers with @HUNK, then finish with '@GIT_PULL --continue' (or undo with '@GIT_PULL --abort'; pre-pull HEAD is bookmarked as {})", bookmark));
                return false;
            }
        }
        print(&format!("  [PULL FAILED] {}. Nothing changed.", last_or_code(&err, &out, rc)));
        return false;
    }
    let verb = match mode.as_str() {
        "rebase" => format!("rebased {} commit(s) onto {} ({} incoming commit(s))", ahead, up, behind),
        "merge" => format!("merged {} commit(s) from {}", behind, up),
        _ => format!("fast-forwarded {} commit(s) from {}", behind, up),
    };
    crate::engine::r2::serves::after_merge(&bookmark);
    let mine = my_scope_paths();
    let hit: Vec<String> = files.iter().filter(|f| mine.iter().any(|e| scope_path_covers(f, e))).cloned().collect();
    let listed = files[..files.len().min(8)].join(", ") + &if files.len() > 8 { format!(" +{} more", files.len() - 8) } else { String::new() };
    print(&format!("  [PULLED] {}; {} file(s) changed: {}{}", verb, files.len(), listed, if hit.is_empty() { String::new() } else { format!("; INSIDE YOUR SCOPE: {}", hit[..hit.len().min(6)].join(", ")) }));
    print(&format!("  -> where this branch was is bookmarked as {}; going back is the user's command (a hard reset), and @UNDO does not cover a pull", bookmark));
    if !tokens_note.is_empty() {
        print(&format!("  -> tokens.json: the local token counts were set aside for the pull and {} (still uncommitted)", tokens_note));
    }
    true
}

/// After a trusted chat's merge: keep its recommendation and open the review.
// Comment (invariant): a merge puts work on the checkpoint just as a commit does, so it opens the review too; a leader that only merged its workers left the user waiting for a review that never came (2026-12-22)
fn review_after_merge() {
    if !(super::stubs::trusted() && super::stubs::agent_mode()) {
        return;
    }
    let rec = super::stubs::COMMIT_RECOMMEND.lock().unwrap().clone();
    if let Some((p, a)) = rec {
        super::stubs::desk_recommend(&p, &a);
    }
    crate::engine::r2::deskopen::desk_review_due();
}

/// @GIT_MERGE [<ref> | --continue | --abort]: another branch in, after the project's check passes on a trial merge.
pub fn repo_op_merge(op: &Value, here: &str) -> bool {
    super::footer_git::upstream_forget();
    let arg = op_str(op, "arg").trim().to_string();
    let in_merge = run_git(&["rev-parse", "-q", "--verify", "MERGE_HEAD"]).0 == 0;
    if (arg == "--abort" || arg == "--continue") && !in_merge {
        print("  [MERGE REFUSED] no merge is in progress. Nothing changed.");
        return false;
    }
    if arg == "--abort" {
        let (rc, out, err) = run_git(&["merge", "--abort"]);
        if rc != 0 {
            print(&format!("  [MERGE FAILED] {}", last_or_code(&err, &out, rc)));
            return false;
        }
        print("  [MERGE ABORTED] restored pre-merge state");
        return true;
    }
    // Comment (invariant): a merge opens the review as a commit does, so it too carries the chat's recommendation, saved before the review opens
    if super::stubs::trusted() && super::stubs::agent_mode() && super::stubs::COMMIT_RECOMMEND.lock().unwrap().is_none() {
        print("  [MERGE REFUSED] a trusted chat's merge opens a --trust review, so the same script says which answer fits: add the line '@DESK --recommend <k|c|p|d> | <why>' (k keep, c keep and go on trusting, p keep and push, d discard) and send the merge again. Nothing changed.");
        return false;
    }
    if arg == "--continue" {
        let unmerged = unmerged_paths();
        let still = still_marked(&unmerged);
        if !still.is_empty() {
            print(&format!("  [MERGE REFUSED] conflict markers remain in: {}. Resolve them before '@GIT_MERGE --continue'.", still.join(", ")));
            return false;
        }
        // Comment (decision): a conflicting trial is left to the merge's own conflict report, so a hand-resolved merge is checked here, on the tree as it stands, before staging and committing (keeping unmerged files unmerged on retry so conflict markers and updated edits are re-checked)
        if !merge_check("MERGE_HEAD", None, true) {
            print("  [MERGE REFUSED] the resolved merge fails the project's check, so it is not committed and stays in progress: fix it with hunks and send '@GIT_MERGE --continue' again, or '@GIT_MERGE --abort'.");
            return false;
        }
        if !unmerged.is_empty() {
            let mut a = vec!["add", "--"];
            a.extend(unmerged.iter().map(String::as_str));
            run_git(&a);
        }
        let (rc, out, err) = run_git(&["commit", "--no-edit"]);
        if rc != 0 {
            print(&format!("  [MERGE FAILED] {}", last_or_code(&err, &out, rc)));
            return false;
        }
        print(&format!("  [MERGED] merge commit completed on {}", here));
        crate::engine::r2::serves::after_merge("ORIG_HEAD");
        review_after_merge();
        return true;
    }
    let mut reference = arg;
    if reference.is_empty() {
        let (rc_up, up, _) = upstream_ref();
        if rc_up != 0 {
            print("  [MERGE REFUSED] no ref given and this branch has no upstream. Nothing changed.");
            return false;
        }
        reference = up;
    }
    let why = repo_guard("merging", true, true);
    if !why.is_empty() {
        print(&format!("  [MERGE REFUSED] {}. Nothing changed.", why));
        return false;
    }
    // Comment (order): check held files (repo_guard) before git-holder so a chat holding files in this checkout is reported first
    let into = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1;
    let gh_why = crate::engine::r2::githolder::guard_here(&crate::engine::r2::githolder::Shared::Merge(into.trim().to_string()));
    if !gh_why.is_empty() {
        print(&format!("  [MERGE REFUSED] {gh_why}. Nothing changed."));
        return false;
    }
    crate::engine::r3::review::merge_wait(&reference);
    if run_git(&["merge-base", "--is-ancestor", &reference, "HEAD"]).0 == 0 {
        print(&format!("  [NOTHING TO MERGE] {} already has every commit of {}", here, reference));
        if let Some((folder, n)) = crate::engine::r3::review::unreviewed_for(&reference) {
            print(&format!("  -> {n} commit(s) for it still wait for the user's --trust review in {folder}: they come along only once that is answered with k, c or p (p for an origin/ branch, which has to be pushed), so send this merge again after that"));
        }
        return true;
    }
    // Comment (decision): a script's stdin is the script itself, so there is no terminal to ask "merge anyway?"; a merge the user wants despite a failing check goes through once the check is cleared with --check .<ext> --clear
    if !merge_check(&reference, None, false) {
        print(&format!("  [MERGE REFUSED] the merged result fails the project's check, so {} stays as it was: fix it on one side and merge again. Nothing changed.", here));
        return false;
    }
    let bookmark = backup_ref();
    run_git(&["update-ref", &bookmark, "HEAD"]);
    let files = lines(&run_git(&["diff", "--name-only", &format!("HEAD...{}", reference)]).1);
    let parked = park_tokens(&files);
    let (rc, out, err) = run_git(&["merge", "--no-edit", &reference]);
    let tokens_note = parked.as_ref().map_or(String::new(), |p| unpark_tokens(p, rc == 0));
    if rc == 0 {
        print(&format!("  [MERGED] merged {} into {}", reference, here));
        print(&format!("  -> pre-merge HEAD is bookmarked as {}", bookmark));
        crate::engine::r2::serves::after_merge(&bookmark);
        review_after_merge();
        if !tokens_note.is_empty() {
            print(&format!("  -> tokens.json: the local token counts were set aside for the merge and {} (still uncommitted)", tokens_note));
        }
        return true;
    }
    let conflicts = unmerged_paths();
    if !conflicts.is_empty() {
        print(&format!("  [MERGE CONFLICTS] merging {} stopped with conflicts in {} file(s): {}", reference, conflicts.len(), conflicts.join(", ")));
        print(&format!("  -> resolve the conflict markers with @HUNK, then finish with '@GIT_MERGE --continue' (or undo with '@GIT_MERGE --abort'; pre-merge HEAD is bookmarked as {})", bookmark));
        return false;
    }
    print(&format!("  [MERGE FAILED] {}. Nothing changed.", last_or_code(&err, &out, rc)));
    false
}

static REMOTE_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]*$").unwrap());
static REMOTE_URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(https://[^\s/@]+/\S+|ssh://[A-Za-z0-9_.-]+@[^\s/@:]+(:\d+)?/\S+|[A-Za-z0-9_.-]+@[^\s:/]+:\S+)$").unwrap());

/// @GIT_REMOTE [<name> [<url>]]: list the remotes, show one, or add one or change its address.
pub fn repo_op_remote(op: &Value) -> bool {
    let mut words: Vec<String> = op.get("args").and_then(Value::as_array).map_or(Vec::new(), |a| a.iter().map(|x| x.as_str().map_or_else(|| x.to_string(), String::from)).collect());
    if words.first().map_or(false, |w| ["add", "set-url"].contains(&w.to_lowercase().as_str())) {
        words.remove(0);
    }
    if words.is_empty() {
        let have = run_git(&["remote", "-v"]).1.trim().to_string();
        print(&format!("  [GIT REMOTE] {}", if have.is_empty() { "this repository has no remote yet; add one with @GIT_REMOTE <name> <url>".to_string() } else { have.replace('\n', "\n    ") }));
        return true;
    }
    let name = words[0].clone();
    let url = words.get(1).cloned().unwrap_or_default();
    if words.len() > 2 || !REMOTE_NAME.is_match(&name) {
        print("  [GIT REMOTE REFUSED] expected @GIT_REMOTE [<name> [<url>]]; a name holds letters, digits, dots, dashes and underscores. Nothing changed.");
        return false;
    }
    let (rc_old, old, _) = run_git(&["remote", "get-url", &name]);
    let old = if rc_old == 0 { old.trim().to_string() } else { String::new() };
    if url.is_empty() {
        print(&format!("  [GIT REMOTE] {} -> {}", name, if old.is_empty() { "no such remote" } else { &old }));
        return true;
    }
    // Comment (invariant): only a network address the owner typed is accepted, with no password or token inside it (it would be kept in plain text in .git/config and echoed here); a remote is added or its address changed, never removed or renamed
    if url.starts_with('-') || !REMOTE_URL.is_match(&url) {
        print(&format!("  [GIT REMOTE REFUSED] '{}' is not an https:// or ssh address without a password or token in it (sign in with @GIT_ACCOUNT instead). Nothing changed.", url));
        return false;
    }
    if old == url {
        print(&format!("  [GIT REMOTE] {} already points at {}; nothing to change", name, url));
        return true;
    }
    let (rc, out, err) = if old.is_empty() { run_git(&["remote", "add", &name, &url]) } else { run_git(&["remote", "set-url", &name, &url]) };
    if rc != 0 {
        print(&format!("  [GIT REMOTE FAILED] {}", last_or_code(&err, &out, rc)));
        return false;
    }
    print(&format!("  [GIT REMOTE] {}", if old.is_empty() { format!("added {} -> {}", name, url) } else { format!("changed {} from {} to {}", name, old, url) }));
    print("  -> @GIT_PUSH publishes the current branch there (it sets the upstream the first time); @GIT_ACCOUNT pins the account git signs in with");
    true
}

/// @GIT_ACCOUNT [<account> | clear]: show the signed-in accounts and pin the one this project uses.
pub fn repo_op_account(op: &Value) -> bool {
    let Some(info) = remote_login_info() else {
        print("  [GIT ACCOUNT] this repository has no remote to sign in to");
        return true;
    };
    let Some(scheme) = info.scheme.clone().filter(|s| !s.is_empty()) else {
        print(&format!("  [GIT ACCOUNT] {} is not an https remote (an SSH key picks the account there), so there is nothing to pin", info.url));
        return true;
    };
    let key = format!("credential.{}://{}.username", scheme, info.host);
    let pinned = run_git(&["config", "--local", "--get", &key]).1.trim().to_string();
    let (mut accounts, mut source) = known_accounts(&info.host);
    let want = op_str(op, "arg").trim().to_string();
    if want.to_lowercase() == "clear" {
        if !pinned.is_empty() {
            run_git(&["config", "--local", "--unset", &key]);
        }
        print(&format!("  [GIT ACCOUNT] {}", if pinned.is_empty() { format!("nothing was pinned for {}", info.host) } else { format!("cleared: this project no longer pins an account for {}", info.host) }));
        return true;
    }
    if !want.is_empty() {
        let found = accounts.iter().find(|a| a.to_lowercase() == want.to_lowercase()).cloned();
        if !accounts.is_empty() && found.is_none() {
            print(&format!("  [GIT ACCOUNT REFUSED] {} is not among the accounts signed in for {} ({}); add it first with: git credential-manager github login. Nothing changed.", want, info.host, accounts.join(", ")));
            return false;
        }
        let pick = found.unwrap_or(want);
        run_git(&["config", "--local", &key, &pick]);
        print(&format!("  [PINNED] {} -> {} (this project on this machine)", info.host, pick));
        gh_after_pin(&info.host, &pick, &source);
        return true;
    }
    loop {
        print(&format!("  [GIT ACCOUNT] {}{}", info.host, if source.is_empty() { String::new() } else { format!("  (accounts from {})", source) }));
        for (i, a) in accounts.iter().enumerate() {
            print(&format!("    {}. {}{}", i + 1, a, if !pinned.is_empty() && a.to_lowercase() == pinned.to_lowercase() { "   <- pinned for this project" } else { "" }));
        }
        if accounts.is_empty() {
            print("    none found");
        }
        if pinned.is_empty() {
            print("  none pinned yet: git may ask which account to use each time");
        }
        let shown: Vec<String> = accounts.iter().take(9).cloned().collect();
        let lead = if shown.len() > 1 { format!("Press 1-{} to pin one for this project, ", shown.len()) } else if !shown.is_empty() { "Press 1 to pin it for this project, ".to_string() } else { "Press ".to_string() };
        let keys = (1..=shown.len()).map(|i| i.to_string()).collect::<String>() + "ax";
        let pressed = ask_key(&format!("\n{}A to add {} account, X to skip: ", lead, if shown.is_empty() { "an" } else { "another" }), &keys, &[]);
        if pressed.as_deref() == Some("a") {
            (accounts, source) = add_account(&info.host);
            continue;
        }
        match pressed {
            Some(p) if !p.is_empty() && p != "x" => {
                let pick = shown[p.parse::<usize>().unwrap_or(1) - 1].clone();
                run_git(&["config", "--local", &key, &pick]);
                print(&format!("  [PINNED] {} -> {} (this project on this machine)", info.host, pick));
                gh_after_pin(&info.host, &pick, &source);
            }
            None => print("  -> pin one with @GIT_ACCOUNT <account>, add one with 'git credential-manager github login', or remove the pin with @GIT_ACCOUNT clear"),
            _ => {}
        }
        return true;
    }
}

/// @GIT_BRANCH, @GIT_WORKTREE and @GIT_TAG, each through repo_guard; merging and pushing stay with the user.
pub fn run_repo_ops(ops: &[Value]) -> bool {
    print("\n=== REPOSITORY ACTIONS ===");
    let policy = git_policy();
    let here = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1;
    for op in ops {
        let go_on = match op["kind"].as_str().unwrap_or("") {
            "branch" => repo_op_branch(op, &policy, &here),
            "worktree" => repo_op_worktree(op, &policy, &here),
            "tag" => repo_op_tag(op, &policy),
            "push" => repo_op_push(op, &policy),
            "pull" => repo_op_pull(op, &here),
            "merge" => repo_op_merge(op, &here),
            "remote" => repo_op_remote(op),
            "account" => repo_op_account(op),
            "restore" => crate::engine::r2::gitrestore::repo_op_restore(op),
            _ => true,
        };
        if !go_on {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_patterns_and_helpers() {
        for ok in ["https://github.com/o/r.git", "ssh://git@host:22/o/r", "git@github.com:o/r.git"] {
            assert!(REMOTE_URL.is_match(ok), "{}", ok);
        }
        for bad in ["https://user:tok@github.com/o/r", "file:///tmp/x", "-u x"] {
            assert!(!REMOTE_URL.is_match(bad), "{}", bad);
        }
        assert!(REMOTE_NAME.is_match("origin") && !REMOTE_NAME.is_match("-x") && !REMOTE_NAME.is_match("a b"));
        assert!(TAG_OK.is_match("v1.4.0") && TAG_OK.is_match("3.17-rc.1") && !TAG_OK.is_match("v1"));
        assert_eq!(last_or_code("", "", 3), "exit code 3");
        assert_eq!(last_or_code("a\nb", "x", 1), "b");
        assert!(MARKERS.is_match("x\n<<<<<<< HEAD\ny") && !MARKERS.is_match("<<<<<<<<"));
    }

    #[test]
    fn parse_push_target_allows_only_current_tag_or_checkpoint_base() {
        assert_eq!(parse_push_target("", "trust/s1", "swarm/lead/integrate"), Ok(PushTarget::CurrentBranch));
        assert_eq!(parse_push_target("tag v1.2.3", "trust/s1", "swarm/lead/integrate"), Ok(PushTarget::Tag("v1.2.3".into())));
        assert_eq!(parse_push_target("trust/s1", "trust/s1", "swarm/lead/integrate"), Ok(PushTarget::CurrentBranch));
        assert_eq!(
            parse_push_target("swarm/lead/integrate", "trust/s1", "swarm/lead/integrate"),
            Ok(PushTarget::NamedBranch("swarm/lead/integrate".into()))
        );
        for bad in ["--force", "other-branch", "swarm/lead/integrate:main", "a..b", "a b", "tag "] {
            let err = parse_push_target(bad, "trust/s1", "swarm/lead/integrate").unwrap_err();
            assert!(err.starts_with("use '@GIT_PUSH'"), "{bad}: {err}");
        }
        assert!(parse_push_target("swarm/lead/integrate", "trust/s1", "").is_err());
    }

    #[test]
    fn worktree_dirty_non_tokens_cases() {
        assert!(worktree_dirty_non_tokens("", ".llm_harness").is_empty());
        assert!(worktree_dirty_non_tokens(" M .llm_harness/tokens.json\n", ".llm_harness").is_empty());
        assert!(worktree_dirty_non_tokens("M  .llm_harness/tokens.json\n", ".llm_harness").is_empty());
        assert!(worktree_dirty_non_tokens(" M .terminal-only/tokens.json\n", ".terminal-only").is_empty());
        assert_eq!(
            worktree_dirty_non_tokens(" M .llm_harness/tokens.json\n M src/lib.rs\n", ".llm_harness"),
            vec![" M src/lib.rs".to_string()]
        );
        assert_eq!(
            worktree_dirty_non_tokens(" M .llm_harness/notes.md\n", ".llm_harness"),
            vec![" M .llm_harness/notes.md".to_string()]
        );
        assert_eq!(
            worktree_dirty_non_tokens("?? extra.txt\n", ".llm_harness"),
            vec!["?? extra.txt".to_string()]
        );
    }
}
