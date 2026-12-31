// /llm_harness/rust/crates/harness-core/src/engine/r1/footer_more.rs
//! harness.py L2795-3060: the footer rules for work elsewhere (PARKED, SHARED PROJECT?, WORK MODE NOT SET, UPSTREAM),
//! git over the network with a time limit that holds for a whole process tree (run_git_network, run_capped), the
//! hang note at a terminal (start_hang_watch) and GitHub's timestamps (_iso_time).

use super::consts::*;
use super::footer_git::{foot_memo, upstream_status, FootText};
use super::git::run_git;
use super::io::{load_json, save_json};
use super::payload::truthy;
use super::pyos::py_splitlines;
use super::run::kill_tree;
use super::stubs::{foot_session, has_merge_rules, scope_path_covers, sessions_path, solo_foreign_commits, solo_path, solo_state};
use crate::engine::common::now;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashSet};
use std::io::{IsTerminal, Read, Seek, SeekFrom, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

fn env_set(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn few(items: &[String], n: usize) -> String {
    items[..items.len().min(n)].join(", ") + &if items.len() > n { format!(" +{} more", items.len() - n) } else { String::new() }
}

/// True in a swarm worker's run: its footer leaves out what only its leader and the user act on (parked branches from another machine, other workers' branches), since inside agy's sandbox on an SSHFS drive every git call cost 1-4 s (swarm_smoke_w16, 2026-12-14).
pub fn footer_lean() -> bool {
    env_set("LLM_HARNESS_SWARM_WORKER").is_some()
}

/// The rows of signal parked-work and footer PARKED: the parked remote branches, and once per new set of commits the row of main's commits this branch lacks (MAIN AHEAD), which a swarm worker gets too, since it is read from a cache.
pub fn parked_rows() -> Vec<String> {
    if gv(&MODE) != "git" {
        return Vec::new();
    }
    let mut rows = remote_parked_rows();
    rows.extend(main_ahead_row());
    rows
}

/// Branches on the remote whose commits no branch in this checkout has (the current upstream aside, which UPSTREAM covers), as of the last fetch: one text per branch; it never fetches, switches or pulls.
fn remote_parked_rows() -> Vec<String> {
    if gv(&MODE) != "git" || footer_lean() {
        return Vec::new();
    }
    // Comment (decision): on a trust checkpoint branch, which has no upstream, new commits on origin/main showed as PARKED work from another machine although they were main's own (2026-12-07); the upstream of any local branch is that branch's news, not parked work
    let tracked: HashSet<String> = py_splitlines(&run_git(&["for-each-ref", "--format=%(upstream:short)", "refs/heads"]).1).iter().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    let mut rows = Vec::new();
    let listing = run_git(&["for-each-ref", "--sort=-committerdate", "--format=%(refname:short)\t%(committerdate:unix)\t%(authorname)", "refs/remotes"]).1;
    for line in py_splitlines(&listing).iter().take(20) {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() != 3 || tracked.contains(parts[0]) || parts[0].ends_with("/HEAD") || !parts[0].contains('/') {
            continue;
        }
        let n = run_git(&["rev-list", "--count", parts[0], "--not", "--branches"]).1.trim().to_string();
        if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) && n.parse::<u64>().unwrap_or(0) != 0 {
            let hours = ((now() - parts[1].parse::<i64>().unwrap_or(0) as f64) / 3600.0).max(0.0);
            let age = if hours >= 48.0 { format!("{} day(s)", (hours / 24.0).floor() as i64) } else if hours >= 1.0 { format!("{} hour(s)", hours as i64) } else { "under an hour".to_string() };
            rows.push(format!("{} ({} commit(s), last {} ago by {})", parts[0], n, age, parts[2]));
        }
    }
    rows
}

/// Local-only allowlist of parked branches the user explicitly chose to edit alongside (`--allow-parked <branch>`).
pub fn parked_allow_path() -> String {
    let sp = sessions_path();
    if let Some(dir) = std::path::Path::new(&sp).parent() {
        if !dir.as_os_str().is_empty() {
            return dir.join("parked_allow.json").to_string_lossy().into_owned();
        }
    }
    ".git/terminal-only/parked_allow.json".to_string()
}

pub fn parked_allowed() -> HashSet<String> {
    let p = parked_allow_path();
    load_json(&p, json!({}))
        .get("allowed")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

pub fn save_parked_allow(branch: &str) -> Result<(), String> {
    let b = branch.trim();
    if b.is_empty() {
        return Err("--allow-parked requires a branch name (e.g. origin/trust/...)".to_string());
    }
    let p = parked_allow_path();
    let mut allowed: BTreeSet<String> = parked_allowed().into_iter().collect();
    allowed.insert(b.to_string());
    let list: Vec<Value> = allowed.into_iter().map(Value::String).collect();
    save_json(&p, &json!({ "allowed": list }));
    Ok(())
}

/// User-only CLI handler: `--allow-parked <branch>` records a local override for a parked remote branch.
pub fn allow_parked_branch_cli() -> Result<i32, String> {
    let argv: Vec<String> = crate::engine::r2::pyutil::sys_argv();
    let branch = argv
        .iter()
        .position(|a| a == "--allow-parked")
        .and_then(|i| argv.get(i + 1))
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    if branch.is_empty() {
        println!("Usage: --allow-parked <remote/branch>");
        return Ok(1);
    }
    // Comment (invariant): this option runs before the harness picked its state folder, so it asks for this checkout's own: the default '.git/llm_harness' crashed in a worktree, where .git is a file, and elsewhere wrote a list no run reads
    super::gset(&HARNESS_DIR, &crate::storage::own_state_dir(std::path::Path::new(".")).to_string_lossy());
    save_parked_allow(&branch)?;
    println!("  [PARKED ALLOWED] edits overlapping {branch} are now allowed in this checkout");
    Ok(0)
}

/// Return `(branch, commit_count, changed_files)` for each parked remote branch not in `parked_allowed()`.
/// Local-only (zero network): compares `HEAD...<remote_ref>` and ignores `.llm_harness/` / `.terminal-only/` memory files.
pub fn parked_branch_files() -> Vec<(String, u64, Vec<String>)> {
    if gv(&MODE) != "git" || footer_lean() {
        return Vec::new();
    }
    let allowed = parked_allowed();
    let tracked: HashSet<String> = py_splitlines(&run_git(&["for-each-ref", "--format=%(upstream:short)", "refs/heads"]).1)
        .iter()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    let listing = run_git(&["for-each-ref", "--sort=-committerdate", "--format=%(refname:short)", "refs/remotes"]).1;
    let mut out = Vec::new();
    for line in py_splitlines(&listing).iter().take(20) {
        let r = line.trim();
        if r.is_empty() || tracked.contains(r) || r.ends_with("/HEAD") || !r.contains('/') || allowed.contains(r) {
            continue;
        }
        let n_str = run_git(&["rev-list", "--count", r, "--not", "--branches"]).1.trim().to_string();
        let cnt = n_str.parse::<u64>().unwrap_or(0);
        if cnt == 0 {
            continue;
        }
        let diff_out = run_git(&["diff", "--name-only", &format!("HEAD...{r}")]).1;
        let files: Vec<String> = py_splitlines(&diff_out)
            .into_iter()
            .map(|f| f.trim().trim_start_matches('/').replace('\\', "/"))
            .filter(|f| {
                !f.is_empty()
                    && !f.starts_with(".llm_harness/")
                    && !f.starts_with(".terminal-only/")
            })
            .collect();
        if !files.is_empty() {
            out.push((r.to_string(), cnt, files));
        }
    }
    out
}

/// Return `(branch, commit_count, changed_files)` for each local unmerged branch (excluding `HEAD`,
/// `main`, `master`, `trust/*` checkpoints, and branches in `allowed`) that has commits not in `HEAD`.
/// Catches wrapped-up branches whose `@SCOPE` was already released before merging.
pub(crate) fn local_unmerged_branch_files_in(repo: &str, allowed: &HashSet<String>) -> Vec<(String, u64, Vec<String>)> {
    let git = |args: &[&str]| -> String {
        std::process::Command::new("git")
            .args(["-C", repo])
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    };
    let head = git(&["rev-parse", "--abbrev-ref", "HEAD"]).trim().to_string();
    // Comment (invariant): mid-merge, commits reachable from MERGE_HEAD (including shared ancestors on sibling branches) are already being merged here, so exclude them when computing each parked branch's exclusive files
    let merge_head = git(&["rev-parse", "-q", "--verify", "MERGE_HEAD"]).trim().to_string();
    let listing = git(&["for-each-ref", "--sort=-committerdate", "--format=%(refname:short)", "refs/heads"]);
    let mut out = Vec::new();
    for line in py_splitlines(&listing).iter().take(20) {
        let b = line.trim();
        if b.is_empty()
            || b == head
            || b == "main"
            || b == "master"
            || b.starts_with("trust/")
            || allowed.contains(b)
        {
            continue;
        }
        let cnt = if merge_head.is_empty() {
            git(&["rev-list", "--count", &format!("HEAD..{b}")]).trim().parse::<u64>().unwrap_or(0)
        } else {
            git(&["rev-list", "--count", b, "--not", "HEAD", "MERGE_HEAD"]).trim().parse::<u64>().unwrap_or(0)
        };
        if cnt == 0 {
            continue;
        }
        let diff_out = if merge_head.is_empty() {
            git(&["diff", "--name-only", &format!("HEAD...{b}")])
        } else {
            git(&["log", "--format=", "--name-only", b, "--not", "HEAD", "MERGE_HEAD"])
        };
        let mut seen = HashSet::new();
        let files: Vec<String> = py_splitlines(&diff_out)
            .into_iter()
            .map(|f| f.trim().trim_start_matches('/').replace('\\', "/"))
            .filter(|f| {
                !f.is_empty()
                    && !f.starts_with(".llm_harness/")
                    && !f.starts_with(".terminal-only/")
                    && seen.insert(f.clone())
            })
            .collect();
        if !files.is_empty() {
            out.push((b.to_string(), cnt, files));
        }
    }
    out
}

pub fn local_unmerged_branch_files() -> Vec<(String, u64, Vec<String>)> {
    if gv(&MODE) != "git" || footer_lean() {
        return Vec::new();
    }
    local_unmerged_branch_files_in(".", &parked_allowed())
}

/// Map normalized file path -> `(unmerged_branch, commit_count)` for O(1) edit-guard lookups,
/// covering both remote parked branches and local unmerged branches (whose `@SCOPE` was released on wrap-up).
pub fn parked_file_owners() -> std::collections::BTreeMap<String, (String, u64)> {
    let mut map = std::collections::BTreeMap::new();
    for (branch, cnt, files) in parked_branch_files() {
        for f in files {
            map.entry(f).or_insert_with(|| (branch.clone(), cnt));
        }
    }
    for (branch, cnt, files) in local_unmerged_branch_files() {
        for f in files {
            map.entry(f).or_insert_with(|| (branch.clone(), cnt));
        }
    }
    map
}

/// For sessions on a non-main branch, map files modified by newer commits on `main`/`origin/main`
/// (or `master`/`origin/master`) -> `(base_ref, ahead_count)` so edits that would conflict on merge
/// are caught early. Skips during active merge/rebase/cherry-pick, on `main`/`master`/detached HEAD,
/// ignores `.llm_harness/` and `.terminal-only/` memory files, and respects `--allow-parked <ref>`.
pub fn main_drift_file_owners() -> std::collections::BTreeMap<String, (String, u64)> {
    let mut map = std::collections::BTreeMap::new();
    let allowed = parked_allowed();
    for (base_ref, commits) in main_ahead() {
        if allowed.contains(&base_ref) {
            continue;
        }
        let cnt = commits.len() as u64;
        for c in &commits {
            for f in &c.files {
                map.entry(f.clone()).or_insert_with(|| (base_ref.clone(), cnt));
            }
        }
    }
    map
}

/// One commit of main's that this branch lacks: its short id, subject and the files it changed (project memory left out).
#[derive(Clone, Debug)]
pub struct AheadCommit {
    pub id: String,
    pub subject: String,
    pub files: Vec<String>,
}

const MAIN_AHEAD_MARK: &str = "\u{1}main-ahead\u{1}";

fn main_ahead_path() -> String {
    std::path::Path::new(&gv(&HARNESS_DIR)).join("main_ahead.json").to_string_lossy().into_owned()
}

/// The commits that origin/main and main (else origin/master and master) have and this branch lacks, per base ref, each commit listed once (origin/main first, so main shows only its own unpushed ones). Empty on main or master, a detached HEAD, during a merge, rebase or cherry-pick, and without such a ref. Never fetches.
// Comment (decision): owner 2026-12-31: "Can we have a mechanism to avoid touching the unpushed commit part? Just like the branch?" (origin/main was two commits ahead of cli-redesign). The parked-branch check leaves out every remote branch a local branch tracks, origin/main among them, since 2026-12-07 (main's own news showed as PARKED on a trust checkpoint), so this extends main's drift instead. It costs two local git calls per run: the commit lists are kept in main_ahead.json under the ids of HEAD and of the base tips, as the parked refs are compared, and computed again only when one of them moves
pub fn main_ahead() -> Vec<(String, Vec<AheadCommit>)> {
    if gv(&MODE) != "git" {
        return Vec::new();
    }
    let Some((head, cur, gdir, tips)) = head_and_main_tips() else { return Vec::new() };
    let (head, cur, gdir) = (head.as_str(), cur.as_str(), gdir.as_path());
    if cur.is_empty() || cur == "HEAD" || cur == "main" || cur == "master" {
        return Vec::new();
    }
    // Comment (invariant): never block edits while resolving an in-progress merge, rebase, or cherry-pick; a merge or pull that brings main's commits in is a git step, which this never refuses
    if ["MERGE_HEAD", "CHERRY_PICK_HEAD"].iter().any(|f| gdir.join(f).is_file()) || ["rebase-merge", "rebase-apply"].iter().any(|d| gdir.join(d).is_dir()) {
        return Vec::new();
    }
    let rank = |r: &str| ["origin/main", "main", "origin/master", "master"].iter().position(|x| *x == r).unwrap_or(9);
    let mut refs: Vec<(String, String)> = tips.into_iter().filter(|(a, _)| rank(a) < 9).collect();
    refs.sort_by_key(|(a, _)| rank(a));
    if refs.iter().any(|(a, _)| rank(a) < 2) {
        refs.retain(|(a, _)| rank(a) < 2);
    }
    if refs.is_empty() {
        return Vec::new();
    }
    let key = format!("{head} {}", refs.iter().map(|(a, b)| format!("{a}={b}")).collect::<Vec<_>>().join(" "));
    let path = main_ahead_path();
    let mut st = load_json(&path, json!({}));
    let parse = |v: &Value| -> Vec<(String, Vec<AheadCommit>)> {
        v.as_array().map_or(Vec::new(), |a| {
            a.iter()
                .map(|e| {
                    let commits = e["commits"].as_array().map_or(Vec::new(), |cs| {
                        cs.iter().map(|c| AheadCommit { id: c["id"].as_str().unwrap_or("").to_string(), subject: c["subject"].as_str().unwrap_or("").to_string(), files: c["files"].as_array().map_or(Vec::new(), |f| f.iter().filter_map(|x| x.as_str().map(String::from)).collect()) }).collect()
                    });
                    (e["ref"].as_str().unwrap_or("").to_string(), commits)
                })
                .filter(|(r, c)| !r.is_empty() && !c.is_empty())
                .collect()
        })
    };
    if st["key"].as_str() == Some(key.as_str()) {
        return parse(&st["refs"]);
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut found: Vec<Value> = Vec::new();
    for (r, _) in &refs {
        let log = run_git(&["log", "-n", "50", "--format=%x01%h %s", "--name-only", &format!("HEAD..{r}")]).1;
        let mut commits: Vec<Value> = Vec::new();
        for chunk in log.split('\u{1}').map(str::trim).filter(|c| !c.is_empty()) {
            let mut lines = chunk.lines();
            let first = lines.next().unwrap_or("");
            let (id, subject) = first.split_once(' ').unwrap_or((first, ""));
            if id.is_empty() || !seen.insert(id.to_string()) {
                continue;
            }
            let files: Vec<String> = lines.map(|f| f.trim().trim_start_matches('/').replace('\\', "/")).filter(|f| !f.is_empty() && !f.starts_with(".llm_harness/") && !f.starts_with(".terminal-only/")).collect();
            commits.push(json!({"id": id, "subject": subject, "files": files}));
        }
        if !commits.is_empty() {
            found.push(json!({"ref": r, "commits": commits}));
        }
    }
    st["key"] = json!(key);
    st["refs"] = json!(found);
    if let Some(dir) = std::path::Path::new(&path).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = save_json(&path, &st);
    parse(&st["refs"])
}

const MAIN_TIPS: [(&str, &str); 4] = [("origin/main", "refs/remotes/origin/main"), ("main", "refs/heads/main"), ("origin/master", "refs/remotes/origin/master"), ("master", "refs/heads/master")];

/// (HEAD's id, the current branch or "HEAD" when detached, this checkout's git folder, the main and master tips that exist), read from git's files: .git or the worktree's gitdir, its HEAD, loose refs and packed-refs. Falls back to two git calls when a file can not be read.
// Comment (decision): the footer asks this on every run; two git processes cost 200-440 ms in the sandbox on 2026-12-31, reading the few files costs about a millisecond
fn head_and_main_tips() -> Option<(String, String, std::path::PathBuf, Vec<(String, String)>)> {
    use std::path::{Path, PathBuf};
    let from_files = || -> Option<(String, String, PathBuf, Vec<(String, String)>)> {
        let dot = Path::new(".git");
        let gdir = if dot.is_dir() { dot.to_path_buf() } else { PathBuf::from(std::fs::read_to_string(dot).ok()?.trim().strip_prefix("gitdir:")?.trim()) };
        let common = match std::fs::read_to_string(gdir.join("commondir")) {
            Ok(c) => {
                let c = PathBuf::from(c.trim());
                if c.is_absolute() { c } else { gdir.join(c) }
            }
            Err(_) => gdir.clone(),
        };
        let packed = std::fs::read_to_string(common.join("packed-refs")).unwrap_or_default();
        let sha = |name: &str| -> Option<String> {
            for d in [&gdir, &common] {
                if let Ok(s) = std::fs::read_to_string(d.join(name)) {
                    let s = s.trim();
                    if s.len() >= 40 && s.chars().all(|c| c.is_ascii_hexdigit()) {
                        return Some(s.to_string());
                    }
                }
            }
            packed.lines().filter(|l| !l.starts_with('#') && !l.starts_with('^')).find_map(|l| l.split_once(' ').filter(|(_, r)| r.trim() == name).map(|(s, _)| s.to_string()))
        };
        let head_text = std::fs::read_to_string(gdir.join("HEAD")).ok()?;
        let head_text = head_text.trim();
        let (head, cur) = match head_text.strip_prefix("ref:") {
            Some(r) => {
                let r = r.trim();
                (sha(r)?, r.strip_prefix("refs/heads/").unwrap_or(r).to_string())
            }
            None => (head_text.to_string(), "HEAD".to_string()),
        };
        let tips = MAIN_TIPS.iter().filter_map(|(short, full)| sha(full).map(|s| (short.to_string(), s))).collect();
        Some((head, cur, gdir, tips))
    };
    if let Some(found) = from_files() {
        return Some(found);
    }
    let (rc, out, _) = run_git(&["rev-parse", "HEAD", "--abbrev-ref", "HEAD", "--git-dir"]);
    let l: Vec<&str> = out.lines().map(str::trim).collect();
    if rc != 0 || l.len() < 3 {
        return None;
    }
    let fulls: Vec<&str> = MAIN_TIPS.iter().map(|(_, f)| *f).collect();
    let mut args = vec!["for-each-ref", "--format=%(refname:short) %(objectname)"];
    args.extend(fulls);
    let tips = run_git(&args).1.lines().filter_map(|x| x.trim().split_once(' ').map(|(a, b)| (a.to_string(), b.to_string()))).collect();
    Some((l[0].to_string(), l[1].to_string(), PathBuf::from(l[2]), tips))
}

/// The commits of main's this branch lacks that changed `file`, as "<id> <subject>" for a refusal.
pub fn main_ahead_commits_for(file: &str) -> Vec<String> {
    main_ahead().into_iter().flat_map(|(_, cs)| cs).filter(|c| c.files.iter().any(|f| f == file)).map(|c| format!("{} {}", c.id, c.subject.chars().take(60).collect::<String>())).collect()
}

/// The MAIN AHEAD row while its set of commits was not shown yet: the marker, the commit ids, then the line's text.
fn main_ahead_row() -> Option<String> {
    let allowed = parked_allowed();
    let ahead: Vec<(String, Vec<AheadCommit>)> = main_ahead().into_iter().filter(|(r, _)| !allowed.contains(r)).collect();
    if ahead.is_empty() {
        return None;
    }
    let ids = ahead.iter().flat_map(|(_, cs)| cs.iter().map(|c| c.id.clone())).collect::<Vec<_>>().join(",");
    if load_json(&main_ahead_path(), json!({}))["shown"].as_str() == Some(ids.as_str()) {
        return None;
    }
    let parts: Vec<String> = ahead
        .iter()
        .map(|(r, cs)| {
            let listed: Vec<String> = cs.iter().take(4).map(|c| format!("{} {} ({})", c.id, c.subject.chars().take(50).collect::<String>(), few(&c.files, 3))).collect();
            format!("{r} has {} commit(s) this branch lacks: {}{}", cs.len(), listed.join("; "), if cs.len() > 4 { format!(" +{} more", cs.len() - 4) } else { String::new() })
        })
        .collect();
    let first = &ahead[0].0;
    Some(format!("{MAIN_AHEAD_MARK}{ids}{MAIN_AHEAD_MARK}MAIN AHEAD: {} | edits to those files are refused until the commits are brought in (@GIT_MERGE {first}) or the owner allows them ('--allow-parked {first}', auto-shell: '@DESK --allow-parked {first}'); nothing was fetched, and this line shows again only when these commits change", parts.join(" | ")))
}

// Comment (decision): the owner works on two machines and wanted unfinished work parked on a branch to be noticed on the other one instead of forgotten (2026-12-07); git does not record which machine pushed, so a remote branch with commits no local branch holds stands in for "pushed from elsewhere", and what to do with it stays the user's call
pub fn _foot_parked(_why: &str) -> FootText {
    let all = foot_memo("parked", parked_rows);
    let (ahead, rows): (Vec<String>, Vec<String>) = all.into_iter().partition(|r| r.starts_with(MAIN_AHEAD_MARK));
    let mut lines: Vec<String> = Vec::new();
    if let Some((ids, text)) = ahead.first().and_then(|r| r[MAIN_AHEAD_MARK.len()..].split_once(MAIN_AHEAD_MARK)) {
        let path = main_ahead_path();
        let mut st = load_json(&path, json!({}));
        st["shown"] = json!(ids);
        let _ = save_json(&path, &st);
        lines.push(text.to_string());
    }
    if rows.is_empty() {
        return FootText::Many(lines);
    }
    let mut scope_hits: Vec<String> = Vec::new();
    if let Some(sess) = foot_session() {
        let sp = sessions_path();
        let reg = load_json(&sp, json!({}));
        let owned = reg.get("sessions").and_then(|s| s.get(&sess)).and_then(|r| r.get("scope")).and_then(|sc| sc.get("paths"));
        if let Some(paths) = owned.and_then(Value::as_array) {
            let pat_list: Vec<String> = paths.iter().filter_map(|v| v.as_str().map(String::from)).collect();
            if !pat_list.is_empty() {
                for (f, (br, _)) in parked_file_owners() {
                    if pat_list.iter().any(|pat| scope_path_covers(pat, &f)) {
                        scope_hits.push(format!("{f} ({br})"));
                    }
                }
            }
        }
    }
    let scope_note = if scope_hits.is_empty() {
        String::new()
    } else {
        format!(" | INSIDE YOUR SCOPE: {}", few(&scope_hits, 4))
    };
    lines.push(format!("PARKED: {} {} commits no branch in this checkout has, likely unfinished work pushed from another machine{} | nothing was fetched or switched: tell the user, who decides whether to pick it up", rows[..rows.len().min(4)].join("; ") + &if rows.len() > 4 { format!(" +{} more", rows.len() - 4) } else { String::new() }, if rows.len() == 1 { "holds" } else { "hold" }, scope_note));
    FootText::Many(lines)
}

/// Said on the run that finds new commits by someone else; they are then marked seen, so the line hides again until the next ones arrive.
pub fn _foot_solo_others(_why: &str) -> FootText {
    let new = foot_memo("solo-others", solo_foreign_commits);
    if new.is_empty() {
        return FootText::One(String::new());
    }
    let mut st = solo_state();
    if let Some(m) = st.as_object_mut() {
        m.remove("on");
        m.remove("at");
    }
    let mut seen: Vec<Value> = st.get("seen_commits").filter(|s| truthy(s)).and_then(Value::as_array).cloned().unwrap_or_default();
    seen.extend(new.iter().map(|c| c["sha"].clone()));
    st["seen_commits"] = Value::Array(seen[seen.len().saturating_sub(1000)..].to_vec());
    save_json(&solo_path(), &st);
    let whos: Vec<String> = new.iter().map(|c| c["who"].as_str().map_or_else(|| c["who"].to_string(), String::from)).collect::<BTreeSet<_>>().into_iter().collect();
    let mut named: Vec<String> = whos.iter().take(4).cloned().collect();
    if whos.len() > 4 {
        named.push(format!("+{} more", whos.len() - 4));
    }
    FootText::One(format!("SHARED PROJECT?: solo mode is on, but while this machine held unpushed commits the upstream got {} commit(s) made elsewhere (committed as {}) | work happened in two places at once: ask the user whether someone else works on this project -> offer '@WORK_MODE collab' (collaboration mode); if it was the user on another machine, nothing changes; the choice is theirs, and this line hides until the next such commits", new.len(), named.join(", ")))
}

pub fn _foot_work_mode_unset(_why: &str) -> FootText {
    FootText::One("WORK MODE NOT SET: the project's git.json does not say who works on it, so edits and git changes are refused | ask the user which of three fits, then put it in the next script: '@WORK_MODE one-machine' (just them, on this computer only), '@WORK_MODE solo' (just them, on several computers) or '@WORK_MODE collab' (other people too) (a script run by hand sets it; a chat's own script asks the user in the desk); the run.cmd menu asks it too".to_string())
}

/// The incoming files sorted into 'inside your scope', project memory and other files. Nothing is pulled.
pub fn _foot_upstream(_why: &str) -> FootText {
    let st = foot_memo("upstream", upstream_status);
    let me = foot_session();
    let Some(st) = st else { return FootText::One(String::new()) };
    let mine: Vec<String> = match me.as_deref().filter(|m| !m.is_empty()) {
        Some(m) => load_json(&sessions_path(), json!({})).get(m).and_then(|r| r.get("scope")).and_then(|s| s.get("paths")).and_then(Value::as_array).map_or(Vec::new(), |a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()),
        None => Vec::new(),
    };
    let files: Vec<String> = st["files"].as_array().map_or(Vec::new(), |a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect());
    let inside: Vec<String> = files.iter().filter(|f| mine.iter().any(|e| scope_path_covers(f, e))).cloned().collect();
    let memory: Vec<String> = files.iter().filter(|f| crate::storage::in_memory_dir(f) && !inside.contains(f)).cloned().collect();
    let other: Vec<String> = files.iter().filter(|f| !inside.contains(f) && !memory.contains(f)).cloned().collect();
    let mut parts: Vec<String> = Vec::new();
    if !inside.is_empty() {
        parts.push(format!("INSIDE YOUR SCOPE: {}", few(&inside, 6)));
    }
    if !memory.is_empty() {
        parts.push(format!("project memory: {}", few(&memory, 6)));
    }
    if !other.is_empty() {
        parts.push(format!("other files: {}", few(&other, 6)));
    }
    if !memory.is_empty() && !has_merge_rules() {
        parts.push("the harness's merge rules for notes and verdicts are not in .gitattributes yet (README: Several chats), so merging that memory may leave conflict markers".to_string());
    }
    let incoming = if parts.is_empty() { "none in files".to_string() } else { parts.join("; ") };
    let up = st["up"].as_str().unwrap_or("").to_string();
    let behind = st["behind"].as_i64().unwrap_or(0);
    let ahead = st["ahead"].as_i64().unwrap_or(0);
    if let Some(cp) = st.get("checkpoint").filter(|c| truthy(c)) {
        let own = match cp.get("base_sha").filter(|b| truthy(b)).and_then(Value::as_str) {
            Some(b) => run_git(&["log", "--format=%h", &format!("{}..HEAD", b)]).1.split_whitespace().count(),
            None => 0,
        };
        let base_branch = cp["base_branch"].as_str().unwrap_or("");
        let todo = if own == 0 { format!("@GIT_PULL fast-forwards this empty checkpoint and {} together (in a chat that is not trusted it goes to the user's desk tab for one y); never switch branches or run raw git for it", base_branch) } else { format!("it holds {} commit(s) of its own, so the user keeps it in --trust review first (p keeps and pushes), then @GIT_PULL", own) };
        return FootText::One(format!("UPSTREAM: {} has {} commit(s) this checkout lacks; this folder is on the trust checkpoint {}, started from {} | incoming changes: {} | nothing was pulled; {}", up, behind, cp["branch"].as_str().unwrap_or(""), base_branch, incoming, todo));
    }
    FootText::One(format!("UPSTREAM: {} has {} commit(s) this checkout lacks{} | incoming changes: {} | nothing was pulled; {}", up, behind, if ahead != 0 { format!(" and this checkout has {} the upstream lacks (diverged)", ahead) } else { String::new() }, incoming, if ahead == 0 { "if INSIDE YOUR SCOPE is listed stop changing those files and tell the user, otherwise bring them in with @GIT_PULL once your work is committed (fast-forward only)" } else { "a fast-forward is impossible: tell the user, and @GIT_PULL will name any conflict" }))
}

/// git commands that reach the network: no terminal prompt (a missing credential fails at once instead of hanging the run), a time limit, and never a forced update. quiet=True is for work nobody asked for (the automatic fetch): it also asks Git Credential Manager not to open its sign-in or account window (GCM_INTERACTIVE=never), so a background fetch is skipped instead of interrupting the user. -> (returncode, stdout, stderr)
pub fn run_git_network(args: &[&str], timeout: u64, quiet: bool) -> (i32, String, String) {
    let mut argv = vec!["git".to_string()];
    argv.extend(args.iter().map(|s| s.to_string()));
    let mut env = vec![("GIT_TERMINAL_PROMPT", "0")];
    if quiet {
        env.push(("GCM_INTERACTIVE", "never"));
    }
    match run_capped(&argv, timeout, Some(&env)) {
        Err(_) => (127, String::new(), "git not found".to_string()),
        Ok((None, _, _)) => (124, String::new(), format!("timed out after {} s (a credential prompt, or a slow connection)", timeout)),
        Ok((Some(rc), out, err)) => (rc, out.trim_matches('\n').to_string(), err.trim().to_string()),
    }
}

/// A process's exit code as Python's returncode: minus the signal number when a signal ended it.
pub fn exit_code(st: std::process::ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(s) = st.signal() {
            return -s;
        }
    }
    st.code().unwrap_or(-1)
}

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// tempfile.TemporaryFile(): a new file in the temp folder, removed once read.
fn temp_file() -> std::io::Result<(std::fs::File, std::path::PathBuf)> {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let path = std::env::temp_dir().join(format!("llmh-{}-{}-{}.tmp", std::process::id(), nanos, TEMP_SEQ.fetch_add(1, Ordering::SeqCst)));
    let f = std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(&path)?;
    Ok((f, path))
}

fn read_back(mut f: std::fs::File, path: &std::path::Path) -> String {
    let mut b = Vec::new();
    let _ = f.seek(SeekFrom::Start(0)).and_then(|_| f.read_to_end(&mut b));
    drop(f);
    let _ = std::fs::remove_file(path);
    String::from_utf8_lossy(&b).into_owned()
}

/// (returncode, stdout, stderr) of a command whose time limit holds even when it starts children; returncode None when it was stopped at the limit. env holds the variables set on top of this process's own.
pub fn run_capped(args: &[String], timeout: u64, env: Option<&[(&str, &str)]>) -> std::io::Result<(Option<i32>, String, String)> {
    // Comment (workaround): subprocess.run(capture_output, timeout) on Windows kills only the command at the limit and then waits for its pipes, which a child it started (git's https helper, Git Credential Manager) keeps open, so the run never ends; a terminal run in another project stood still for good after its footer's CAMPAIGN line (2026-12-18, a likely cause, not reproduced): output goes to files, and the whole tree is stopped
    let (fo, po) = temp_file()?;
    let (fe, pe) = temp_file()?;
    let mut cmd = Command::new(&args[0]);
    cmd.args(&args[1..]).stdin(Stdio::null()).stdout(Stdio::from(fo.try_clone()?)).stderr(Stdio::from(fe.try_clone()?));
    for (k, v) in env.unwrap_or(&[]) {
        cmd.env(k, v);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut proc = match cmd.spawn() {
        Ok(p) => p,
        Err(e) => {
            read_back(fo, &po);
            read_back(fe, &pe);
            return Err(e);
        }
    };
    let start = Instant::now();
    let mut rc: Option<i32> = None;
    loop {
        if let Some(st) = proc.try_wait()? {
            rc = Some(exit_code(st));
            break;
        }
        if start.elapsed() >= Duration::from_secs(timeout) {
            kill_tree(&mut proc);
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(5) && proc.try_wait().ok().flatten().is_none() {
                std::thread::sleep(Duration::from_millis(20));
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok((rc, read_back(fo, &po), read_back(fe, &pe)))
}

/// start_hang_watch's timer: cancel() keeps the note from showing.
pub struct HangWatch {
    stop: Arc<AtomicBool>,
}

impl HangWatch {
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

// Comment (workaround): PM-188 (2026-12-23): Rust cannot read another thread's stack, so the note always said 'an unknown place' and a stuck run named nothing; the steps that can wait (a change, an @RUN command, a git call, the footer) say what they are while they run, and the note names the innermost ones
// Comment (invariant): each entry carries its own number, so a step that ends on one thread never removes another thread's step (tests run in parallel)
static HANG_PLACES: std::sync::Mutex<Vec<(u64, std::thread::ThreadId, String)>> = std::sync::Mutex::new(Vec::new());
static HANG_NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// While alive, the hang note names this step; dropping it takes the step off again.
pub struct HangPlace(u64);

impl Drop for HangPlace {
    fn drop(&mut self) {
        let mut v = HANG_PLACES.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = v.iter().rposition(|(n, _, _)| *n == self.0) {
            v.remove(i);
        }
    }
}

/// Name the step that is running now, for the hang note: one line, at most 120 characters.
pub fn hang_place(what: impl Into<String>) -> HangPlace {
    let n = HANG_NEXT.fetch_add(1, Ordering::SeqCst);
    let w: String = what.into().split(['\n', '\r']).next().unwrap_or("").chars().take(120).collect();
    HANG_PLACES.lock().unwrap_or_else(|e| e.into_inner()).push((n, std::thread::current().id(), w));
    HangPlace(n)
}

/// Where thread `of` is now: its steps that are running, outermost first, or the harness's own code between them.
pub fn hang_where(of: std::thread::ThreadId) -> String {
    let v = HANG_PLACES.lock().unwrap_or_else(|e| e.into_inner());
    let mine: Vec<&str> = v.iter().filter(|(_, t, _)| *t == of).map(|(_, _, s)| s.as_str()).collect();
    if mine.is_empty() {
        return "the harness's own code, between steps (no change, @RUN command, git call or question is running)".into();
    }
    mine[mine.len().saturating_sub(3)..].join(" > ")
}

/// The hang note's name for a question waiting at the terminal: its first line that says something.
pub fn question_place(prompt: &str) -> String {
    let first = prompt.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    format!("a question at the terminal, waiting for the user's answer: {first}")
}

/// The line the hang watch prints after secs seconds, for the steps of thread `of` (the run's own thread).
pub fn hang_note(secs: i64, of: std::thread::ThreadId) -> String {
    format!("\n[STILL RUNNING after {}s] the harness is waiting in {}; if it never ends, press Ctrl+C and give the chat this line, which names where the run stopped\n", secs, hang_where(of))
}

/// At a terminal, a run still going after LLM_HARNESS_HANG_NOTE seconds (default 60, 0 off) says once on the console where it is waiting, so a stuck run can be told from a slow one and reported; None elsewhere.
pub fn start_hang_watch(after: Option<i64>) -> Option<HangWatch> {
    // Comment (decision): the owner asked whether a run that stood still after its footer was a harness bug (2026-12-19); nothing on screen said where it waited, so neither the user nor the chat could tell
    if env_set("LLM_HARNESS_NO_PROMPT").is_some() || !std::io::stdout().is_terminal() {
        return None;
    }
    let setting = std::env::var("LLM_HARNESS_HANG_NOTE").unwrap_or_else(|_| "60".into()).trim().to_string();
    let secs = after.unwrap_or_else(|| if !setting.is_empty() && setting.chars().all(|c| c.is_ascii_digit()) { setting.parse().unwrap_or(60) } else { 60 });
    if secs <= 0 {
        return None;
    }
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let run_thread = std::thread::current().id();
    std::thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(secs as u64);
        while Instant::now() < end {
            if flag.load(Ordering::SeqCst) {
                return;
            }
            std::thread::park_timeout((end - Instant::now()).min(Duration::from_millis(200)));
        }
        if flag.load(Ordering::SeqCst) {
            return;
        }
        let mut e = std::io::stderr();
        let _ = write!(e, "{}", hang_note(secs, run_thread));
        let _ = e.flush();
    });
    Some(HangWatch { stop })
}

// Comment (workaround): time.strptime's own patterns for %Y-%m-%dT%H:%M:%S (matched without regard to case, like strptime)
static ISO_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(\d\d\d\d)-(1[0-2]|0[1-9]|[1-9])-(3[01]|[12]\d|0[1-9]|[1-9]| [1-9])t(2[0-3]|[0-1]\d|\d):([0-5]\d|\d):(6[0-1]|[0-5]\d|\d)$").unwrap());

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Seconds since the epoch for GitHub's '2026-12-09T10:00:00Z', 0 when missing or unreadable.
pub fn _iso_time(s: Option<&str>) -> i64 {
    let head: String = s.unwrap_or("").chars().take(19).collect();
    let Some(c) = ISO_RE.captures(&head) else { return 0 };
    let n = |i: usize| c[i].trim().parse::<i64>().unwrap_or(0);
    let (y, mo, d) = (n(1), n(2), n(3));
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let last = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][(mo - 1) as usize];
    if y < 1 || d > last {
        return 0;
    }
    days_from_civil(y, mo, d) * 86400 + n(4) * 3600 + n(5) * 60 + n(6)
}

pub const CI_PENDING: [&str; 5] = ["queued", "in_progress", "waiting", "requested", "pending"];
pub const CI_BAD: [&str; 6] = ["failure", "cancelled", "timed_out", "action_required", "startup_failure", "error"];

#[cfg(test)]
mod hang_place_tests {
    use super::*;

    #[test]
    fn the_hang_note_names_the_step_that_is_running() {
        let me = std::thread::current().id();
        assert!(hang_note(5, me).contains("waiting in the harness's own code, between steps"));
        {
            let _a = hang_place("the footer");
            let _b = hang_place("git status --porcelain\nsecond line");
            let n = hang_note(60, me);
            assert!(n.starts_with("\n[STILL RUNNING after 60s] the harness is waiting in the footer > git status --porcelain;"), "{n}");
            let other = std::thread::spawn(|| std::thread::current().id()).join().unwrap();
            assert!(hang_note(60, other).contains("between steps"), "another thread's steps are not this run's");
        }
        let _c = hang_place("@RUN sleep 100");
        assert!(hang_note(1, me).contains("waiting in @RUN sleep 100;"));
        drop(_c);
        let _d = hang_place(question_place("\nThis chat (session lead) needs its URL.\n  What this is: ..."));
        assert!(hang_note(1, me).contains("waiting in a question at the terminal, waiting for the user's answer: This chat (session lead) needs its URL.;"), "{}", hang_note(1, me));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;

    #[test]
    fn iso_time_and_capped_runs() {
        // Comment (constraint): the suites change the whole process's working folder and remove it afterwards, and sh started in a removed one prints a getcwd error of its own
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let samples = json!(["2026-12-09T10:00:00Z", "", null, "garbage", "2026-02-31T00:00:00", "2024-02-29T23:59:60Z", "1969-12-31t23:59:59", "2026-1-5T1:2:3", "0000-01-01T00:00:00"]);
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let code = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\nprint(json.dumps([h._iso_time(s) for s in json.load(sys.stdin)]))", root);
        if let Ok(mut child) = Command::new("python3").arg("-c").arg(&code).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
            child.stdin.take().unwrap().write_all(samples.to_string().as_bytes()).unwrap();
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            let want: Value = serde_json::from_slice(&out.stdout).unwrap();
            let got: Vec<i64> = samples.as_array().unwrap().iter().map(|s| _iso_time(s.as_str())).collect();
            assert_eq!(json!(got), want);
        }
        if cfg!(unix) {
            let argv: Vec<String> = ["sh", "-c", "echo out; echo err 1>&2; exit 3"].iter().map(|s| s.to_string()).collect();
            let (rc, out, err) = run_capped(&argv, 10, Some(&[("X_TEST", "1")])).unwrap();
            assert_eq!((rc, out.as_str(), err.as_str()), (Some(3), "out\n", "err\n"));
            assert!(run_capped(&["no-such-program-xyz".to_string()], 5, None).is_err());
        }
        assert_eq!(few(&["a".into(), "b".into(), "c".into()], 2), "a, b +1 more");
    }

    #[test]
    fn parked_overlap_blocks_shared_file_and_respects_allow() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("parked_guard_{nanos}"));
        let remote = base.join("remote.git");
        let work = base.join("work");
        std::fs::create_dir_all(&remote).unwrap();
        std::fs::create_dir_all(&work).unwrap();

        let git = |dir: &std::path::Path, args: &[&str]| {
            let o = Command::new("git").args(args).current_dir(dir).output().unwrap();
            assert!(o.status.success(), "git {:?} failed: {}", args, String::from_utf8_lossy(&o.stderr));
        };

        git(&remote, &["init", "--bare"]);
        git(&work, &["init", "-b", "main"]);
        git(&work, &["config", "user.email", "t@example.com"]);
        git(&work, &["config", "user.name", "Test"]);
        std::fs::create_dir_all(work.join("src")).unwrap();
        std::fs::write(work.join("src/a.rs"), "fn a() {}\n").unwrap();
        std::fs::write(work.join("src/b.rs"), "fn b() {}\n").unwrap();
        git(&work, &["add", "."]);
        git(&work, &["commit", "-m", "init"]);
        git(&work, &["remote", "add", "origin", &remote.to_string_lossy()]);
        git(&work, &["push", "-u", "origin", "main"]);

        // Create a parked branch from another machine modifying src/a.rs and .terminal-only/notes.md
        git(&work, &["checkout", "-b", "trust/other-box"]);
        std::fs::write(work.join("src/a.rs"), "fn a() { /* parked */ }\n").unwrap();
        std::fs::create_dir_all(work.join(".terminal-only")).unwrap();
        std::fs::write(work.join(".terminal-only/notes.md"), "note\n").unwrap();
        git(&work, &["add", "."]);
        git(&work, &["commit", "-m", "parked work"]);
        git(&work, &["push", "origin", "trust/other-box"]);
        git(&work, &["checkout", "main"]);
        git(&work, &["branch", "-D", "trust/other-box"]);

        let old_cwd = std::env::current_dir().unwrap();
        let old_mode = gv(&MODE);
        let old_hdir = gv(&HARNESS_DIR);
        let old_sdir = gv(&SHARED_DIR);
        std::env::set_current_dir(&work).unwrap();
        gset(&MODE, "git");
        let hdir = work.join(".git").join("llm_harness").to_string_lossy().into_owned();
        gset(&HARNESS_DIR, &hdir);
        gset(&SHARED_DIR, &hdir);

        let owners = parked_file_owners();
        assert_eq!(owners.get("src/a.rs"), Some(&("origin/trust/other-box".to_string(), 1)));
        assert!(!owners.contains_key("src/b.rs"), "unrelated file must remain editable");
        assert!(!owners.contains_key(".terminal-only/notes.md"), "project memory must be ignored");

        // User approves override -> overlap clears
        save_parked_allow("origin/trust/other-box").unwrap();
        assert!(parked_file_owners().is_empty());

        std::env::set_current_dir(&old_cwd).unwrap();
        gset(&MODE, &old_mode);
        gset(&HARNESS_DIR, &old_hdir);
        gset(&SHARED_DIR, &old_sdir);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn main_drift_blocks_modified_main_files_and_handles_edge_cases() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("main_drift_{nanos}"));
        std::fs::create_dir_all(&base).unwrap();

        let git = |args: &[&str]| {
            let o = Command::new("git").args(args).current_dir(&base).output().unwrap();
            assert!(o.status.success(), "git {:?} failed: {}", args, String::from_utf8_lossy(&o.stderr));
        };

        git(&["init", "-b", "main"]);
        git(&["config", "user.email", "t@example.com"]);
        git(&["config", "user.name", "Test"]);
        std::fs::create_dir_all(base.join("src")).unwrap();
        std::fs::write(base.join("src/a.rs"), "fn a() {}\n").unwrap();
        std::fs::write(base.join("src/b.rs"), "fn b() {}\n").unwrap();
        git(&["add", "."]);
        git(&["commit", "-m", "init"]);

        // Branch feat/x modifies src/b.rs only
        git(&["checkout", "-b", "feat/x"]);
        std::fs::write(base.join("src/b.rs"), "fn b() { /* feat */ }\n").unwrap();
        git(&["add", "src/b.rs"]);
        git(&["commit", "-m", "feat change"]);

        // Meanwhile main advances with changes to src/a.rs and .terminal-only/notes.md
        git(&["checkout", "main"]);
        std::fs::write(base.join("src/a.rs"), "fn a() { /* main */ }\n").unwrap();
        std::fs::create_dir_all(base.join(".terminal-only")).unwrap();
        std::fs::write(base.join(".terminal-only/notes.md"), "n\n").unwrap();
        git(&["add", "."]);
        git(&["commit", "-m", "main change"]);

        let old_cwd = std::env::current_dir().unwrap();
        let old_mode = gv(&MODE);
        let old_gdir = gv(&GIT_DIR);
        let old_hdir = gv(&HARNESS_DIR);
        let old_sdir = gv(&SHARED_DIR);
        std::env::set_current_dir(&base).unwrap();
        gset(&MODE, "git");
        gset(&GIT_DIR, &base.join(".git").to_string_lossy());
        let hdir = base.join(".git").join("llm_harness").to_string_lossy().into_owned();
        gset(&HARNESS_DIR, &hdir);
        gset(&SHARED_DIR, &hdir);

        // Edge case 1: on main itself -> empty
        assert!(main_drift_file_owners().is_empty());

        // On feat/x: src/a.rs is flagged, src/b.rs (branch-only) and .terminal-only/notes.md are NOT
        git(&["checkout", "feat/x"]);
        let owners = main_drift_file_owners();
        assert_eq!(owners.get("src/a.rs"), Some(&("main".to_string(), 1)));
        assert!(!owners.contains_key("src/b.rs"), "branch-only file must stay editable");
        assert!(!owners.contains_key(".terminal-only/notes.md"), "project memory must be ignored");

        // Edge case 2: during an active merge (MERGE_HEAD present) -> empty so conflict resolution works
        let head_sha = String::from_utf8_lossy(
            &Command::new("git").args(["rev-parse", "main"]).current_dir(&base).output().unwrap().stdout
        ).trim().to_string();
        let merge_head = base.join(".git").join("MERGE_HEAD");
        std::fs::write(&merge_head, format!("{head_sha}\n")).unwrap();
        assert!(main_drift_file_owners().is_empty(), "must not block during conflict resolution");
        let _ = std::fs::remove_file(&merge_head);

        // Edge case 3: explicit --allow-parked main override clears the block
        save_parked_allow("main").unwrap();
        assert!(main_drift_file_owners().is_empty());

        std::env::set_current_dir(&old_cwd).unwrap();
        gset(&MODE, &old_mode);
        gset(&GIT_DIR, &old_gdir);
        gset(&HARNESS_DIR, &old_hdir);
        gset(&SHARED_DIR, &old_sdir);
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod local_branch_guard_tests {
    use super::*;

    #[test]
    fn local_unmerged_branch_files_catches_wrapped_up_branch_and_respects_allowlist() {
        let base = std::env::temp_dir().join(format!("local-branch-guard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let root = base.to_string_lossy().to_string();
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .args(["-C", &root])
                .args(args)
                .output()
                .unwrap()
        };
        assert!(git(&["init", "-b", "main"]).status.success());
        assert!(git(&["config", "user.email", "t@example.com"]).status.success());
        assert!(git(&["config", "user.name", "Test"]).status.success());
        std::fs::write(base.join("app.rs"), "fn main() {}\n").unwrap();
        assert!(git(&["add", "app.rs"]).status.success());
        assert!(git(&["commit", "-m", "init"]).status.success());

        // Create a feature/swarm branch that edits app.rs and commits (simulating wrap-up releasing @SCOPE).
        assert!(git(&["checkout", "-b", "swarm/lead/worker1"]).status.success());
        std::fs::write(base.join("app.rs"), "fn main() { println!(\"hi\"); }\n").unwrap();
        assert!(git(&["add", "app.rs"]).status.success());
        assert!(git(&["commit", "-m", "worker edit"]).status.success());
        assert!(git(&["checkout", "main"]).status.success());

        let found = local_unmerged_branch_files_in(&root, &HashSet::new());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, "swarm/lead/worker1");
        assert_eq!(found[0].1, 1);
        assert_eq!(found[0].2, vec!["app.rs".to_string()]);

        let mut allow = HashSet::new();
        allow.insert("swarm/lead/worker1".to_string());
        assert!(local_unmerged_branch_files_in(&root, &allow).is_empty(), "allowlisted branch must be skipped");

        let _ = std::fs::remove_dir_all(&base);
    }
}
