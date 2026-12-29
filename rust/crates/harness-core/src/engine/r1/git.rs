// /llm_harness/rust/crates/harness-core/src/engine/r1/git.rs
//! harness.py L2211-2405 (Stage: Git, first part): run_git with the footer's read cache, @GIT_INIT, @GIT_STATUS, and
//! setting tokens.json aside around a fast-forward.

use super::checks::run_tool;
use super::consts::*;
use super::payload::truthy;
use super::pyos::{os_path_dirname, os_path_isfile, os_path_join, py_splitlines};
use super::footer_git::checkpoint_upstream;
use super::stubs::{merge_tokens_text, print, set_mode};
use crate::engine::common::now;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, LazyLock, Mutex};

pub const GIT_READS: &[&str] = &["rev-parse", "rev-list", "status", "for-each-ref", "remote", "config", "symbolic-ref", "worktree", "log", "diff", "ls-files", "check-ignore", "merge-base", "merge-tree", "show-ref"];

pub const UPSTREAM: &str = "@{u}";

/// _FOOTER_GIT[0]: None, or while the footer prints a cache of git reads (key "git" + NUL-joined args) and of the upstream lookup (key "up").
pub static _FOOTER_GIT: Mutex<Option<HashMap<String, (i32, String, String)>>> = Mutex::new(None);

fn pystr(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        Value::Bool(b) => (if *b { "True" } else { "False" }).into(),
        other => other.to_string(),
    }
}

static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());
static ON_THE_WAY: Mutex<Option<HashSet<String>>> = Mutex::new(None);
static ARRIVED: Condvar = Condvar::new();
static GIT_WRITES: AtomicU64 = AtomicU64::new(0);
static SET_OUT: AtomicU64 = AtomicU64::new(0);
/// Every branch with its commit and upstream, as this footer found them, and the reads asked after that.
static BRANCHES: Mutex<Option<(String, HashSet<String>)>> = Mutex::new(None);

fn asked_path() -> std::path::PathBuf {
    let what = if super::footer_more::footer_lean() { "footer-git-worker" } else { "footer-git" };
    crate::engine::r2::filecache::cache_path(what, &std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default())
}

/// Whether a read's answer changes only when a branch, a tag or an upstream does: nothing about the files on disk, the settings or the time of day.
fn only_branches(key: &str) -> bool {
    let words: Vec<&str> = key.split('\u{0}').skip(1).collect();
    let kind = match words.first().copied().unwrap_or("") {
        "for-each-ref" | "rev-list" | "log" | "describe" | "merge-base" => true,
        "rev-parse" => !key.contains("--git-path"),
        "diff" => words.iter().any(|w| w.contains("...")),
        _ => false,
    };
    kind && !key.contains("%ar") && !key.contains("%cr")
}

/// Asks where every branch stands; None on a detached HEAD, whose commit the listing does not name.
fn branches_now() -> Option<String> {
    let (rc, out, _) = run_tool(&["git", "for-each-ref", "--format=%(HEAD)%(refname) %(objectname) %(upstream)"], None);
    (rc == Some(0) && out.lines().any(|l| l.starts_with('*'))).then_some(out)
}

/// Whether the next footer may ask this at its start: not what names a commit (it is over by then), nor the state of the harness's own files, which the footer itself still writes.
fn asked_ahead(key: &str) -> bool {
    static SHA: LazyLock<Regex> = LazyLock::new(|| Regex::new("[0-9a-f]{40}").unwrap());
    key.starts_with("git\u{0}") && !SHA.is_match(key) && !key.contains("--since=") && !key.contains(".llm_harness") && !key.contains(".terminal-only")
}

/// Turns the footer's git reads on, and asks at once, side by side, what the last footer of this folder asked.
// Comment (constraint): the footer's 15 to 20 reads took 0.2 to 2.6 s each on an SSHFS drive, one after the other, though they only wait for the network (2026-12-29). A git command that writes counts GIT_WRITES up, and an answer that set out before it is dropped, so the footer never prints a state from before its own commit
pub fn footer_reads_on() {
    *_FOOTER_GIT.lock().unwrap() = Some(HashMap::new());
    ASKED.lock().unwrap().clear();
    if cfg!(test) {
        return;
    }
    let set_out = GIT_WRITES.fetch_add(1, Ordering::SeqCst) + 1;
    SET_OUT.store(set_out, Ordering::SeqCst);
    *BRANCHES.lock().unwrap() = None;
    let last = crate::engine::common::load_json(&asked_path(), json!({}));
    let keys: Vec<String> = last["asked"].as_array().into_iter().flatten().filter_map(|k| k.as_str()).filter(|k| asked_ahead(k)).map(String::from).collect();
    *ON_THE_WAY.lock().unwrap() = Some(keys.iter().cloned().collect());
    let (of_branches, others): (Vec<String>, Vec<String>) = keys.into_iter().partition(|k| only_branches(k));
    ask_beside(others.into(), 4, set_out);
    // Comment (decision): owner 2026-12-29, "the microcontroller project is solo dev and single machine and it still do all that?": a dozen questions about branches, GitHub's copy and who committed have the same answer until a branch moves, so one question (where does every branch stand) replaces them, in solo and in collaboration alike
    std::thread::spawn(move || {
        let now = branches_now();
        let mut left = VecDeque::new();
        for key in of_branches {
            let kept = &last["answers"][&key];
            if let (true, Some(out)) = (now.is_some() && last["branches"].as_str() == now.as_deref(), kept.as_str()) {
                arrive(&key, Some((0, out.to_string(), String::new())), set_out);
            } else {
                left.push_back(key);
            }
        }
        if let Some(n) = now {
            *BRANCHES.lock().unwrap() = Some((n, HashSet::new()));
        }
        ask_beside(left, 8, set_out);
    });
}

/// Puts one answer where the footer looks for it, unless a git command wrote since the reads set out, and says it is here.
fn arrive(key: &str, answer: Option<(i32, String, String)>, set_out: u64) {
    {
        let mut cache = _FOOTER_GIT.lock().unwrap();
        if let (Some(a), Some(c), true) = (answer, cache.as_mut(), GIT_WRITES.load(Ordering::SeqCst) == set_out) {
            c.entry(key.to_string()).or_insert(a);
        }
    }
    if let Some(w) = ON_THE_WAY.lock().unwrap().as_mut() {
        w.remove(key);
    }
    ARRIVED.notify_all();
}

/// Asks git these reads from up to `most` threads.
fn ask_beside(keys: VecDeque<String>, most: usize, set_out: u64) {
    let workers = keys.len().min(most);
    let queue = std::sync::Arc::new(Mutex::new(keys));
    for _ in 0..workers {
        let queue = queue.clone();
        std::thread::spawn(move || loop {
            let next = queue.lock().unwrap().pop_front();
            let Some(key) = next else { return };
            let mut answer = None;
            if GIT_WRITES.load(Ordering::SeqCst) == set_out {
                note_after_branches(&key);
                // Comment (constraint): 'git status' may lock the index to refresh it, which would make a commit beside it fail
                let mut argv = vec!["git", "--no-optional-locks"];
                argv.extend(key.split('\u{0}').skip(1));
                let (rc, out, err) = run_tool(&argv, None);
                answer = rc.map(|rc| (rc, out.trim_matches('\n').to_string(), err.trim().to_string()));
            }
            arrive(&key, answer, set_out);
        });
    }
}

/// Notes that this read sets out after the branches were looked at.
// Comment (invariant): only such an answer is kept beside them: one that set out before could be older than the branches it is kept with, and would then be believed until a branch moves again
fn note_after_branches(key: &str) {
    if let Some((_, after)) = BRANCHES.lock().unwrap().as_mut().filter(|_| only_branches(key)) {
        after.insert(key.to_string());
    }
}

/// Turns the footer's git reads off; what was asked, and each answer that holds until a branch moves, is kept for the next one.
pub fn footer_reads_off() {
    let cache = _FOOTER_GIT.lock().unwrap().take().unwrap_or_default();
    let unwritten = GIT_WRITES.fetch_add(1, Ordering::SeqCst) == SET_OUT.load(Ordering::SeqCst);
    let asked = std::mem::take(&mut *ASKED.lock().unwrap());
    if cfg!(test) {
        return;
    }
    let last = crate::engine::common::load_json(&asked_path(), json!({}));
    let mut next = json!({"asked": asked, "branches": Value::Null, "answers": {}});
    if let Some((now, after)) = BRANCHES.lock().unwrap().take().filter(|_| unwritten) {
        let same = last["branches"].as_str() == Some(now.as_str());
        for k in &asked {
            if let Some((0, out, _)) = cache.get(k).filter(|a| a.1.len() < 200_000 && (after.contains(k) || same && last["answers"][k].as_str() == Some(a.1.as_str()))) {
                next["answers"][k] = json!(out);
            }
        }
        next["branches"] = json!(now);
    }
    if last != next {
        let _ = crate::engine::common::save_json_raw(&asked_path(), &next);
    }
}

/// The answer to a read that is on its way, once it is here; None when it was not asked ahead or its answer was dropped.
fn asked_already(key: &str) -> Option<(i32, String, String)> {
    let mut way = ON_THE_WAY.lock().unwrap();
    if !way.as_ref().is_some_and(|w| w.contains(key)) {
        return None;
    }
    let _place = crate::engine::r1::footer_more::hang_place(key.replace('\u{0}', " "));
    while way.as_ref().is_some_and(|w| w.contains(key)) {
        way = ARRIVED.wait(way).unwrap();
    }
    drop(way);
    _FOOTER_GIT.lock().unwrap().as_ref().and_then(|c| c.get(key).cloned())
}

pub fn run_git(args: &[&str]) -> (i32, String, String) {
    // Comment (workaround): swarm_smoke_w14 (2026-12-14): a worker's footer on an SSHFS drive asked git 29 times, about 0.65 s each, the same question up to 4 times; while the footer prints, a read is answered once and any other git command (a commit, a fetch) drops what was kept
    let mut key = Some(format!("git\u{0}{}", args.join("\u{0}")));
    let mut ahead = false;
    {
        let mut cache = _FOOTER_GIT.lock().unwrap();
        if let Some(c) = cache.as_mut() {
            let a0 = args.first().copied();
            // Comment (decision): GIT_READS is held equal to harness.py's by a test, which lacks these four; the footer's 'describe' counted as a write and dropped every answer kept so far (2026-12-29)
            let read = a0.map_or(false, |a| GIT_READS.contains(&a) || ["describe", "show", "ls-tree", "cat-file"].contains(&a)) && !(a0 == Some("config") && !args.contains(&"--get")) && !(a0 == Some("remote") && !args.contains(&"get-url")) && !(a0 == Some("worktree") && !args.contains(&"list"));
            if read {
                ahead = true;
                let mut asked = ASKED.lock().unwrap();
                if !asked.contains(key.as_ref().unwrap()) {
                    asked.push(key.clone().unwrap());
                }
                drop(asked);
                if let Some(r) = c.get(key.as_deref().unwrap()) {
                    return r.clone();
                }
            } else {
                c.clear();
                GIT_WRITES.fetch_add(1, Ordering::SeqCst);
                key = None;
            }
        }
    }
    if let Some(r) = key.as_deref().filter(|_| ahead).and_then(asked_already) {
        return r;
    }
    if let Some(k) = key.as_deref().filter(|_| ahead) {
        note_after_branches(k);
    }
    let t0 = now();
    let mut argv = vec!["git"];
    argv.extend_from_slice(args);
    let place = crate::engine::r1::footer_more::hang_place(format!("git {}", args.join(" ")));
    let (rc, out, err) = run_tool(&argv, None);
    drop(place);
    let res = (rc.unwrap_or(127), out.trim_matches('\n').to_string(), if rc.is_some() { err.trim().to_string() } else { "git not found".to_string() });
    // Comment (workaround): swarm_smoke_w15 (2026-12-14): after the footer stopped repeating git reads, 12 calls still took 20-24 s inside agy's sandbox, about 1.7 s each on average, so a worker's log names which calls were slow
    if let Some(Value::Array(t)) = RUN_MARKS.lock().unwrap().get_mut("git_times") {
        t.push(json!([now() - t0, args.join(" ").chars().take(90).collect::<String>(), rc]));
    }
    if let Some(k) = key {
        if let Some(c) = _FOOTER_GIT.lock().unwrap().as_mut() {
            c.insert(k, res.clone());
        }
    }
    res
}

pub fn git_blockers() -> Vec<String> {
    let names = ["MERGE_HEAD", "rebase-merge", "rebase-apply", "CHERRY_PICK_HEAD", "REVERT_HEAD", "BISECT_LOG", "index.lock"];
    names.iter().filter(|x| Path::new(&os_path_join(&[&gv(&GIT_DIR), x])).exists()).map(|x| x.to_string()).collect()
}

pub const GITATTRIBUTES_DEFAULT: &str = "# The harness merges its own committed memory (notes by id, verdicts by key, tokens additively) so two devices adding notes do not leave conflict markers.
.llm_harness/notes.md merge=llm-harness-notes
.llm_harness/verdicts.json merge=llm-harness-verdicts
.llm_harness/tokens.json merge=llm-harness-tokens
.llm_harness/tree_hashes.json merge=llm-harness-treehashes
";

pub const GITIGNORE_DEFAULT: &str = "# Machine-local harness state (numbering, undo journal, saved runs, graph stamp).
# goal.md and notes.md are project memory and stay tracked.
.llm_harness/*
!.llm_harness/goal.md
!.llm_harness/notes.md
!.llm_harness/verdicts.json
!.llm_harness/tokens.json
!.llm_harness/tree_hashes.json
!.llm_harness/git.json
!.llm_harness/contracts.json
!.llm_harness/sessions/
!.llm_harness/sessions/*.json
__pycache__/
";

/// shutil.copytree(src, dst, dirs_exist_ok=True)
fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    crate::storage::make_dirs(dst)?;
    for e in std::fs::read_dir(src)? {
        let e = e?;
        let to = dst.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_tree(&e.path(), &to)?;
        } else {
            std::fs::copy(e.path(), &to)?;
        }
    }
    Ok(())
}

/// Copy machine-local history (journal, saved runs, and optionally the numbering) from src into the current state folder.
pub fn carry_state(src: &str, with_state: bool) {
    for sub in ["history", "runs"] {
        let s = os_path_join(&[src, sub]);
        if Path::new(&s).is_dir() {
            copy_tree(Path::new(&s), Path::new(&os_path_join(&[&gv(&HARNESS_DIR), sub]))).unwrap_or_else(|e| panic!("OSError: {}", e));
        }
    }
    let st = os_path_join(&[src, "state.json"]);
    if with_state && os_path_isfile(&st) {
        let _ = crate::storage::make_dirs(gv(&HARNESS_DIR));
        std::fs::copy(&st, gv(&STATE_PATH)).unwrap_or_else(|e| panic!("OSError: {}", e));
    }
}

static IDENT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(.+?)\s*<([^<>@\s]+@[^<>\s]+)>$").unwrap());

/// @GIT_INIT [Name <email>]: create the repository on main, add the default .gitignore, set this repository's identity when given, switch this run to git mode carrying numbering and undo history, and show the commit identity. ident is None where Python passes True (no text).
pub fn git_init(ident: Option<&str>) {
    print("\n=== GIT INIT ===");
    if gv(&MODE) == "git" {
        print("  already a git repository; nothing to do.");
        return;
    }
    let (mut rc, mut out, mut err) = run_git(&["init", "-b", "main"]);
    if rc != 0 {
        (rc, out, err) = run_git(&["init"]);
        if rc == 0 {
            run_git(&["symbolic-ref", "HEAD", "refs/heads/main"]);
        }
    }
    if rc != 0 {
        print(&format!("  [FAILED] git init: {}", if err.is_empty() { &out } else { &err }));
        return;
    }
    print(&format!("  {}", out.trim()));
    if !Path::new(".gitignore").exists() {
        std::fs::write(".gitignore", GITIGNORE_DEFAULT.replace(crate::storage::OLD_DIR, crate::storage::project_dir_name(std::path::Path::new(".")))).unwrap_or_else(|e| panic!("OSError: {}", e));
        print("  wrote .gitignore (machine state ignored; goal.md and notes.md tracked)");
    }
    if !Path::new(".gitattributes").exists() {
        std::fs::write(".gitattributes", GITATTRIBUTES_DEFAULT.replace(crate::storage::OLD_DIR, crate::storage::project_dir_name(std::path::Path::new(".")))).unwrap_or_else(|e| panic!("OSError: {}", e));
        print("  wrote .gitattributes (the harness's merge rules for notes and verdicts); commit it with .gitignore in the first commit");
    }
    let old = gv(&HARNESS_DIR);
    set_mode("git");
    carry_state(&old, false);
    print("  this run is now in git mode; numbering and undo history carried over");
    if let Some(id) = ident {
        match IDENT_RE.captures(id) {
            Some(m) => {
                run_git(&["config", "user.name", m[1].trim()]);
                run_git(&["config", "user.email", &m[2]]);
            }
            None => print("  [WARNING] identity not understood: expected '@GIT_INIT Name <email>'; nothing was set"),
        }
    }
    let (name, email) = (run_git(&["config", "user.name"]).1.trim().to_string(), run_git(&["config", "user.email"]).1.trim().to_string());
    print(&format!("  commits will be authored as: {} <{}>", if name.is_empty() { "(no name set)" } else { &name }, if email.is_empty() { "(no email set)" } else { &email }));
    if name.is_empty() || email.is_empty() {
        print("  -> commits will fail until a name and email are set: the user runs git config user.name / user.email in this folder.");
    } else if (name.clone(), email.clone()) == (run_git(&["config", "--global", "user.name"]).1.trim().to_string(), run_git(&["config", "--global", "user.email"]).1.trim().to_string()) {
        print("  -> that is the global identity; if this repository needs another, use '@GIT_INIT Name <email>' or set it here with git config user.name / user.email (no --global) before committing.");
    }
}

/// This branch's upstream as run_git returns it for rev-parse --abbrev-ref --symbolic-full-name @{u}; while the footer prints it is looked up once.
pub fn upstream_ref() -> (i32, String, String) {
    // Comment (invariant): the footer runs after every directive of the script and no footer step pushes, switches a branch or sets an upstream (a fetch only moves remote-tracking refs), so its several upstream lookups would all return the same answer; outside the footer every call asks git again
    if let Some(r) = _FOOTER_GIT.lock().unwrap().as_ref().and_then(|c| c.get("up").cloned()) {
        return r;
    }
    // Comment (decision): PM-392: while the footer prints, the answer the run asked before any directive stands, so the footer asks git no second time
    let early = if _FOOTER_GIT.lock().unwrap().is_some() { super::footer_git::upstream_ref_early() } else { None };
    let res = early.unwrap_or_else(|| run_git(&["rev-parse", "--abbrev-ref", "--symbolic-full-name", UPSTREAM]));
    if let Some(c) = _FOOTER_GIT.lock().unwrap().as_mut() {
        c.insert("up".into(), res.clone());
    }
    res
}

fn mtime(p: &str) -> Option<f64> {
    std::fs::metadata(p).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs_f64())
}

/// @GIT_COMPARE [<refA> [<refB>]]: read-only comparison of two refs (merge base, ahead/behind, overlapping files, --stat, and merge-tree trial).
pub fn git_compare_report(arg: &str) {
    print("\n=== GIT COMPARE ===");
    if gv(&MODE) != "git" {
        print("  no-git workspace: there is no repository to compare.");
        return;
    }
    let toks: Vec<&str> = arg.split_whitespace().collect();
    let (left, right) = match toks.as_slice() {
        [] => {
            let (rc, up, _) = upstream_ref();
            if rc != 0 {
                print("  [COMPARE REFUSED] no refs given and this branch has no upstream.");
                return;
            }
            ("HEAD".to_string(), up.trim().to_string())
        }
        [r] => ("HEAD".to_string(), (*r).to_string()),
        [a, b] => ((*a).to_string(), (*b).to_string()),
        _ => {
            print("  [COMPARE REFUSED] expected '@GIT_COMPARE [<refA> [<refB>]]'.");
            return;
        }
    };
    for r in [&left, &right] {
        if run_git(&["rev-parse", "--verify", "-q", &format!("{r}^{{commit}}")]).0 != 0 {
            print(&format!("  [COMPARE REFUSED] unknown commit or ref: {r}"));
            return;
        }
    }
    print(&format!("  Refs: {left} vs {right}"));
    let (cnt_rc, cnt_out, _) = run_git(&["rev-list", "--left-right", "--count", &format!("{left}...{right}")]);
    let parts: Vec<&str> = cnt_out.split_whitespace().collect();
    if cnt_rc == 0 && parts.len() == 2 {
        print(&format!("  Commits: {left} ahead {}, {right} ahead {}", parts[0], parts[1]));
    }
    let (mb_rc, mb_out, _) = run_git(&["merge-base", &left, &right]);
    let mb = mb_out.trim().to_string();
    if mb_rc == 0 && !mb.is_empty() {
        let mb_short = run_git(&["rev-parse", "--short", &mb]).1.trim().to_string();
        print(&format!("  Merge base: {}", if mb_short.is_empty() { &mb } else { &mb_short }));
        let l_files: std::collections::BTreeSet<String> = py_splitlines(&run_git(&["diff", "--name-only", &mb, &left]).1)
            .into_iter()
            .filter(|s| !s.trim().is_empty())
            .map(String::from)
            .collect();
        let r_files: std::collections::BTreeSet<String> = py_splitlines(&run_git(&["diff", "--name-only", &mb, &right]).1)
            .into_iter()
            .filter(|s| !s.trim().is_empty())
            .map(String::from)
            .collect();
        let overlap: Vec<String> = l_files.intersection(&r_files).cloned().collect();
        print(&format!("  Changed files: {left} = {}, {right} = {}, overlap = {}", l_files.len(), r_files.len(), overlap.len()));
        if !overlap.is_empty() {
            let shown: Vec<&str> = overlap.iter().take(40).map(String::as_str).collect();
            let more = if overlap.len() > 40 { format!(" (+{} more)", overlap.len() - 40) } else { String::new() };
            print(&format!("  Overlapping: {}{more}", shown.join(", ")));
            for side in [left.as_str(), right.as_str()] {
                let mut cmd: Vec<&str> = vec!["diff", "--stat", &mb, side, "--"];
                cmd.extend(shown.iter().copied());
                let (_, stat, _) = run_git(&cmd);
                let slines = py_splitlines(&stat);
                if !slines.is_empty() {
                    print(&format!("  --- diff --stat {mb_short}..{side} (overlap) ---"));
                    for l in slines.iter().take(45) {
                        print(&format!("    {l}"));
                    }
                }
            }
        }
    } else {
        print("  Merge base: none (unrelated histories)");
    }
    let (mt_rc, mt_out, mt_err) = run_git(&["merge-tree", "--write-tree", "--name-only", &left, &right]);
    if mt_rc == 0 {
        print("  Trial merge: clean (0 conflicts)");
    } else {
        let mlines = py_splitlines(&mt_out);
        let first_is_oid = mlines.first().map_or(false, |s| s.len() >= 7 && s.chars().all(|c| c.is_ascii_hexdigit()));
        if first_is_oid {
            let conflicts: Vec<&str> = mlines.iter().skip(1).take_while(|l| !l.trim().is_empty()).map(String::as_str).collect();
            if conflicts.is_empty() {
                print("  Trial merge: conflicts reported (check merge-tree output)");
            } else {
                print(&format!("  Trial merge: CONFLICTS in {} file(s): {}", conflicts.len(), conflicts.join(", ")));
            }
        } else {
            let msg = if mt_err.trim().is_empty() { mt_out.trim() } else { mt_err.trim() };
            let last = msg.lines().last().unwrap_or("merge-tree failed");
            print(&format!("  Trial merge: unavailable ({last})"));
        }
    }
}

/// @GIT_CONFLICTS: read-only printout of unmerged files and conflict blocks with 2 lines of context.
pub fn git_conflicts_report() {
    print("\n=== GIT CONFLICTS ===");
    if gv(&MODE) != "git" {
        print("  no-git workspace: there is no repository to inspect.");
        return;
    }
    let unmerged: Vec<String> = py_splitlines(&run_git(&["diff", "--name-only", "--diff-filter=U"]).1)
        .into_iter()
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
        .collect();
    if unmerged.is_empty() {
        print("  No unmerged files.");
        return;
    }
    print(&format!("  Unmerged files ({}): {}", unmerged.len(), unmerged.join(", ")));
    for path in unmerged {
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                print(&format!("  --- {path}: unreadable ({e}) ---"));
                continue;
            }
        };
        let text = String::from_utf8_lossy(&bytes);
        let lines: Vec<String> = py_splitlines(&text);
        let mut ranges: Vec<(usize, usize)> = vec![];
        let mut open: Option<usize> = None;
        for (idx, ln) in lines.iter().enumerate() {
            if ln.starts_with("<<<<<<<") {
                open = Some(idx);
            } else if ln.starts_with(">>>>>>>") {
                if let Some(s) = open.take() {
                    ranges.push((s.saturating_sub(2), (idx + 2).min(lines.len().saturating_sub(1))));
                }
            }
        }
        if let Some(s) = open {
            ranges.push((s.saturating_sub(2), lines.len().saturating_sub(1)));
        }
        let mut merged: Vec<(usize, usize)> = vec![];
        for (s, e) in ranges {
            if let Some(last) = merged.last_mut().filter(|(_, pe)| s <= *pe + 1) {
                if e > last.1 {
                    last.1 = e;
                }
            } else {
                merged.push((s, e));
            }
        }
        print(&format!("\n  --- {path} ({} conflict block(s)) ---", merged.len()));
        if merged.is_empty() {
            print("    (no conflict markers found; file may be a delete/modify or binary conflict)");
            continue;
        }
        let mut printed = 0usize;
        for (s, e) in merged {
            for (idx, ln) in lines.iter().enumerate().take(e + 1).skip(s) {
                if printed >= 240 {
                    print(&format!("    ... (truncated at 240 lines; @PROBE /{path})"));
                    break;
                }
                print(&format!("    {:>5}: {}", idx + 1, ln));
                printed += 1;
            }
            if printed >= 240 {
                break;
            }
            print("    ---");
        }
    }
}

pub fn git_status_report() {
    print("\n=== GIT STATUS ===");
    if gv(&MODE) != "git" {
        print("  no-git workspace: there is no repository to report on.");
        return;
    }
    let (_, mut branch, _) = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]);
    if run_git(&["rev-parse", "-q", "--verify", "HEAD"]).0 != 0 {
        let b = run_git(&["symbolic-ref", "--short", "HEAD"]).1;
        branch = format!("{} (no commits yet)", if b.is_empty() { "main".to_string() } else { b });
    }
    let (mut rc, mut up, _) = upstream_ref();
    let (mut cp, mut reference): (Option<Value>, String) = (None, "@{u}".to_string());
    if rc != 0 {
        let (c, cup) = checkpoint_upstream();
        cp = c.filter(truthy);
        if let Some(cup) = cup.filter(|c| !c.is_empty()) {
            rc = 0;
            up = cup.clone();
            reference = cup;
        }
    }
    let base = cp.as_ref().map(|c| pystr(&c["base_branch"]));
    let up_desc = if rc != 0 { "none".to_string() } else if let Some(b) = &base { format!("{} (the upstream of {}, which this trust checkpoint started from)", up, b) } else { up.clone() };
    let mut line = format!("  Branch: {} | Upstream: {}", if branch.is_empty() { "(no commits yet)" } else { &branch }, up_desc);
    if rc == 0 {
        let (rc2, cnt, _) = run_git(&["rev-list", "--left-right", "--count", &format!("{}...HEAD", reference)]);
        let parts: Vec<&str> = cnt.split_whitespace().collect();
        if rc2 == 0 && parts.len() == 2 {
            line += &format!(" | ahead {}, behind {}", parts[1], parts[0]);
            if let (Some(b), true) = (&base, parts[0] != "0") {
                line += &format!(" (@GIT_PULL brings this checkout and {} up to date while the checkpoint has no commits of its own)", b);
            }
        }
    }
    print(&line);
    let me = crate::engine::CURRENT_SESSION.lock().unwrap().clone().unwrap_or_default();
    if let Some(l) = crate::engine::r3::address::ready_for_main(base.as_deref().unwrap_or(&branch), &me) {
        print(&format!("  {l}"));
    }
    if rc == 0 {
        let fh = run_git(&["rev-parse", "--git-path", "FETCH_HEAD"]).1;
        let age = if !fh.is_empty() && os_path_isfile(&fh) { mtime(&fh).map(|m| now() - m) } else { None };
        let when = match age {
            None => "never".to_string(),
            Some(a) if a < 120.0 => format!("{}s ago", a as i64),
            Some(a) if a < 7200.0 => format!("{}m ago", (a / 60.0) as i64),
            Some(a) if a < 172800.0 => format!("{}h ago", (a / 3600.0) as i64),
            Some(a) => format!("{}d ago", (a / 86400.0) as i64),
        };
        print(&format!("  Remote last fetched: {} (ahead and behind compare with that copy)", when));
    }
    let tags: Vec<String> = run_git(&["tag", "--points-at", "HEAD"]).1.split_whitespace().map(String::from).collect();
    if !tags.is_empty() {
        print(&format!("  Tags on HEAD: {}", tags.join(", ")));
    }
    let bl = git_blockers();
    print(&format!("  In-progress operations: {}", if bl.is_empty() { "none".to_string() } else { bl.join(", ") }));
    let (_, log, _) = run_git(&["log", "--oneline", "-n", "20", "HEAD", "--not", "--remotes"]);
    print(&format!("  Unpushed commits (foldable, newest first):{}", if log.is_empty() { " none" } else { "" }));
    for l in py_splitlines(&log) {
        print(&format!("    {}", l));
    }
    let (_, st, _) = run_git(&["status", "--short"]);
    let rows: Vec<String> = py_splitlines(&st).into_iter().map(|s| s.to_string()).collect();
    print(&format!("  Working tree:{}", if rows.is_empty() { " clean" } else { "" }));
    for l in rows.iter().take(60) {
        print(&format!("    {}", l));
    }
    if rows.len() > 60 {
        print(&format!("    ... +{} more", rows.len() - 60));
    }
}

/// Whether a path is one of the harness's own memory files, under either name of the memory folder.
pub fn is_memory_file(key: &str) -> bool {
    let old = key.strip_prefix(crate::storage::NEW_DIR).filter(|r| r.starts_with('/')).map(|r| format!("{}{r}", crate::storage::OLD_DIR));
    MEMORY_FILES.contains(&old.as_deref().unwrap_or(key))
}

/// MEMORY_FILES: Python builds it at import from WORKSPACE_NOTES_DIR's first value, so it keeps that value; is_memory_file covers the new name.
pub const MEMORY_FILES: &[&str] = &[".llm_harness/goal.md", ".llm_harness/notes.md", ".llm_harness/verdicts.json", ".llm_harness/tree_hashes.json", ".llm_harness/tokens.json", ".llm_harness/git.json", ".llm_harness/contracts.json", ".gitignore"];

pub const COMMIT_TYPES: &[&str] = &["build", "chore", "ci", "docs", "feat", "fix", "perf", "refactor", "revert", "style", "test"];
pub const REPO_KINDS: &[&str] = &["branch", "worktree", "tag", "push", "pull", "merge", "account"];
pub const ACTIVE_S: i64 = 15 * 60;

/// open(path, encoding="utf-8").read(): universal newlines turn \r\n and \r into \n.
fn read_text_mode(p: &str) -> std::io::Result<String> {
    Ok(std::fs::read_to_string(p)?.replace("\r\n", "\n").replace('\r', "\n"))
}

/// Set aside this checkout's own tokens.json when it is modified (or untracked) and the incoming commits change it too, because git would refuse the fast-forward: returns (local text, committed text) or None. The harness never commits the file alone, so it is dirty on every machine that has copied output.
pub fn park_tokens(incoming: &[String]) -> Option<(String, String)> {
    let rel = format!("{}/tokens.json", gv(&WORKSPACE_NOTES_DIR));
    // Comment (constraint): git diff --name-only lists a renamed file under its new name alone, so a pull bringing the memory folder's rename did not count as touching this file and git aborted it (2026-12-23)
    if !incoming.contains(&rel) && !crate::storage::MEMORY_DIRS.iter().any(|d| incoming.contains(&format!("{d}/tokens.json"))) {
        return None;
    }
    let status = run_git(&["status", "--porcelain", "--", &rel]).1;
    if status.trim().is_empty() {
        return None;
    }
    let local = read_text_mode(&rel).ok()?;
    let (rc, base, _) = run_git(&["show", &format!("HEAD:{}", rel)]);
    if status.trim_start().starts_with("??") || rc != 0 {
        if rc != 0 {
            run_git(&["rm", "-f", "--cached", &rel]);
        }
        if Path::new(&rel).exists() {
            std::fs::remove_file(&rel).unwrap_or_else(|e| panic!("OSError: {}", e));
        }
    } else {
        // Comment (decision): git checkout -- only restores the worktree from the index, leaving a staged tokens.json dirty and aborting --trust review's switch to main (2026-12-11); checkout HEAD resets both index and worktree
        run_git(&["checkout", "HEAD", "--", &rel]);
    }
    Some((local, if rc == 0 { base } else { String::new() }))
}

/// Put the set-aside counts back after the move: merged with the incoming file by the tokens merge rule (the committed text is the base), or unchanged when the move failed or the files cannot be merged. Returns what happened, for the report.
pub fn unpark_tokens(parked: &(String, String), moved: bool) -> String {
    let mut rel = format!("{}/tokens.json", gv(&WORKSPACE_NOTES_DIR));
    if moved && !Path::new(&rel).exists() {
        if let Some(there) = crate::storage::MEMORY_DIRS.iter().map(|d| format!("{d}/tokens.json")).find(|p| Path::new(p).exists()) {
            rel = there;
        }
    }
    let (local, base) = parked;
    let (mut text, mut note) = (local.clone(), "kept as they were");
    if moved {
        match read_text_mode(&rel).map_err(|e| e.to_string()).and_then(|theirs| merge_tokens_text(base, local, &theirs)) {
            Ok(t) => {
                text = t;
                note = "merged with the incoming counts";
            }
            Err(_) => note = "could not be merged with the incoming file, so they were kept as they were",
        }
    }
    let _ = crate::storage::make_dirs(os_path_dirname(&rel));
    std::fs::write(&rel, text).unwrap_or_else(|e| panic!("OSError: {}", e));
    note.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    #[test]
    fn git_cache_and_constants() {
        // Comment (constraint): _FOOTER_GIT is one cache for the whole process: while this test has it on, the suite ports' git calls get cached answers and theirs land in it, which failed 6 of them about one run in five
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let code = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\nprint(json.dumps([h.GITIGNORE_DEFAULT, h.GITATTRIBUTES_DEFAULT, list(h.MEMORY_FILES), list(h.GIT_READS), list(h.COMMIT_TYPES), list(h.REPO_KINDS), h.ACTIVE_S, h.UPSTREAM]))", root);
        if let Ok(mut child) = Command::new("python3").arg("-c").arg(&code).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
            child.stdin.take().unwrap().write_all(b"").unwrap();
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            let want: Value = serde_json::from_slice(&out.stdout).unwrap();
            let want_arr = want.as_array().unwrap();
            // Comment (decision): harness.py is frozen (N035); assert Rust-only !.llm_harness/git.json (single-state work_mode) and merge-tree (GIT_COMPARE) explicitly, then normalize them before comparing against Python.
            assert!(GITIGNORE_DEFAULT.contains("!.llm_harness/git.json\n"));
            assert!(GIT_READS.contains(&"merge-tree"));
            let want_gi = want_arr[0].as_str().unwrap_or("");
            let got_gi = if want_gi.contains("!.llm_harness/git.json") {
                GITIGNORE_DEFAULT.to_string()
            } else {
                GITIGNORE_DEFAULT.replace("!.llm_harness/git.json\n", "")
            };
            let want_has_mt = want_arr[3].as_array().map_or(false, |a| a.iter().any(|x| x.as_str() == Some("merge-tree")));
            let got_reads: Vec<&str> = if want_has_mt {
                GIT_READS.to_vec()
            } else {
                GIT_READS.iter().copied().filter(|x| *x != "merge-tree").collect()
            };
            let got = json!([got_gi, GITATTRIBUTES_DEFAULT, MEMORY_FILES, got_reads, COMMIT_TYPES, REPO_KINDS, ACTIVE_S, UPSTREAM]);
            let got_arr = got.as_array().unwrap();
            assert_eq!(got_arr.len(), want_arr.len());
            for i in 0..want_arr.len() {
                assert_eq!(got_arr[i], want_arr[i], "constant slot {i} mismatch:\n  got:  {}\n  want: {}", got_arr[i], want_arr[i]);
            }
        }
        let v = run_git(&["--version"]);
        if v.0 == 127 {
            return;
        }
        assert!(v.1.starts_with("git version"), "{:?}", v);
        // Comment (constraint): a failed check here once left the cache on for the rest of the process, and every later suite got cached git answers; the guard turns it off however the test ends, and the check looks only at this test's own key, since other tests' git calls may land in the cache meanwhile
        struct CacheOff;
        impl Drop for CacheOff {
            fn drop(&mut self) {
                *_FOOTER_GIT.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
        }
        let _off = CacheOff;
        *_FOOTER_GIT.lock().unwrap() = Some(HashMap::new());
        _FOOTER_GIT.lock().unwrap().as_mut().unwrap().insert("git\u{0}rev-parse\u{0}--fake".into(), (5, "x".into(), "y".into()));
        assert_eq!(run_git(&["rev-parse", "--fake"]), (5, "x".to_string(), "y".to_string()));
        run_git(&["--version"]);
        let gone = !_FOOTER_GIT.lock().unwrap().as_ref().is_some_and(|c| c.contains_key("git\u{0}rev-parse\u{0}--fake"));
        assert!(gone, "a git call clears the cached answers");
    }
}
