// /llm_harness/rust/crates/harness-core/src/engine/r1/git_ops.rs
//! harness.py L3921 on: the project's git policy (git.json), conventional commit messages and run_git_ops (@GIT_COMMIT, @GIT_FOLD).

use super::consts::*;
use super::git::{git_blockers, is_memory_file, run_git, COMMIT_TYPES};
use super::io::{load_json, safe_rel};
use super::payload::truthy;
use super::pyos::{os_path_isfile, os_path_join, py_splitlines};
use super::stubs::{agent_mode, chat_link, checkpoint_commit_refusal, commit_check_problem, desk_proxy_call, desk_proxy_ready, desk_recommend, foreign_uncommitted, print, session_branch_mismatch, sessions_path, trusted, COMMIT_RECOMMEND, CURRENT_SESSION};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::LazyLock;

/// The project's optional branch and commit policy, .llm_harness/git.json ({} when absent). A harness safety rule, not a security boundary: GitHub branch protection is the real enforcement.
pub fn git_policy() -> Value {
    let path = os_path_join(&[&gv(&WORKSPACE_NOTES_DIR), "git.json"]);
    if !os_path_isfile(&path) {
        return json!({});
    }
    let pol = load_json(&path, Value::Null);
    let v1 = pol.get("version").map_or(false, |v| v.as_f64() == Some(1.0) || *v == Value::Bool(true));
    if !pol.is_object() || !v1 {
        print(&format!("  [GIT POLICY] {}/git.json is not valid JSON with \"version\": 1, so it is ignored.", gv(&WORKSPACE_NOTES_DIR)));
        return json!({});
    }
    pol
}

static CONVENTIONAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\w+)(\([^()]+\))?(!)?: (\S.*)$").unwrap());

/// Why a commit message breaks the conventional-commit form type(scope): subject, or '' when it is fine; commitlint, where a project installs it, stays authoritative.
pub fn commit_message_problem(msg: &str, policy: &Value) -> String {
    let types: Vec<String> = match policy.get("commit_types").and_then(Value::as_array).filter(|a| !a.is_empty()) {
        Some(a) => a.iter().map(|x| x.as_str().map_or_else(|| x.to_string(), String::from)).collect(),
        None => COMMIT_TYPES.iter().map(|s| s.to_string()).collect(),
    };
    let head = msg.trim();
    let Some(m) = CONVENTIONAL.captures(head) else { return "it needs the form type(scope): subject, e.g. fix(api): handle empty payloads".to_string() };
    if !types.iter().any(|t| t == &m[1]) {
        return format!("type '{}' is not one of: {}", &m[1], types.join(", "));
    }
    if let Some(limit) = policy.get("header_max").and_then(Value::as_i64) {
        let n = head.chars().count() as i64;
        if n > limit {
            return format!("it is {} characters long; this project allows at most {}", n, limit);
        }
    }
    String::new()
}

/// MEMORY_FILES.get(p.strip().replace("\\", "/").lstrip("/")) or safe_rel(p): the harness's own memory files by name, else the path inside the project.
fn commit_rel(p: &str) -> Option<String> {
    let key = p.trim().replace('\\', "/");
    let key = key.trim_start_matches('/');
    if is_memory_file(key) {
        return Some(key.to_string());
    }
    safe_rel(p, false)
}

fn first_chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

fn op_paths(op: &Value) -> Vec<String> {
    op["paths"].as_array().map_or(Vec::new(), |a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect())
}

fn foreign_text(foreign: &[(String, Vec<String>)]) -> String {
    foreign.iter().map(|(p, s)| format!("{}: {}", p, s.iter().map(|n| format!("{}{}", n, chat_link(n))).collect::<Vec<_>>().join(", "))).collect::<Vec<_>>().join("; ")
}

static KIND: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(feat|fix|perf)\b").unwrap());

/// Pre-flight guard, optional fold of unpushed commits, path-scoped commits; any failure restores the original HEAD.
pub fn run_git_ops(ops: &[Value]) -> bool {
    print("\n=== GIT ACTIONS ===");
    let blockers = git_blockers();
    if !blockers.is_empty() {
        print(&format!("  [ABORTED] in-progress git operation ({}). Nothing was committed. -> the user must finish or abort it first.", blockers.join(", ")));
        return false;
    }
    let branch = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1;
    let (rc, orig, _) = run_git(&["rev-parse", "--verify", "-q", "HEAD"]);
    let orig = if rc == 0 { Some(orig).filter(|o| !o.is_empty()) } else { None };
    if orig.is_some() && branch == "HEAD" {
        print("  [ABORTED] detached HEAD. Check out a branch first. Nothing was committed.");
        return false;
    }
    let policy = git_policy();
    let commits: Vec<&Value> = ops.iter().filter(|op| op["kind"].as_str() == Some("commit")).collect();
    let msg_of = |op: &Value| op["msg"].as_str().unwrap_or("").to_string();
    for op in &commits {
        let why = commit_message_problem(&msg_of(op), &policy);
        if !why.is_empty() {
            print(&format!("  [COMMIT REFUSED] '{}': {}. Nothing was committed. -> resend the commit with a fixed message", first_chars(&msg_of(op), 80), why));
            return false;
        }
    }
    if !commits.is_empty() {
        let bm = session_branch_mismatch(&branch);
        if !bm.is_empty() {
            print(&format!("  [BRANCH MISMATCH] {}. Nothing was committed -> switch back, use @GIT_WORKTREE add <branch>, or re-claim @SCOPE on '{}' if intentional.", bm, branch));
            return false;
        }
    }
    if !commits.is_empty() && policy.get("protected").and_then(Value::as_array).map_or(false, |a| a.iter().any(|x| x.as_str() == Some(branch.as_str()))) {
        print(&format!("  [COMMIT REFUSED] {} is a protected branch in the project's git.json: commit on a feature branch; it reaches {} through a pull request. Nothing was committed.", branch, branch));
        return false;
    }
    // Comment (decision): the chat's recommended answer was only asked for in a line after the commit, so it was skipped or arrived after the owner had answered (2026-12-14); the owner asked for it to be required: a trusted chat's commit script carries it, and it is saved right after the commit
    if !commits.is_empty() && trusted() && agent_mode() && COMMIT_RECOMMEND.lock().unwrap().is_none() {
        print("  [COMMIT REFUSED] a trusted chat's commit queues a --trust review, so the same script says which answer fits: add the line '@DESK --recommend <k|c|p|d> | <why>' (k keep, c keep and go on trusting, p keep and push, d discard) and send the commit again. Nothing was committed.");
        return false;
    }
    if !commits.is_empty() && policy.get("require_check").map_or(false, truthy) {
        let all: Vec<String> = commits.iter().flat_map(|op| op_paths(op)).collect();
        let why = commit_check_problem(&policy["require_check"], &all, &policy);
        if !why.is_empty() {
            print(&format!("  [COMMIT REFUSED] {}. Nothing was committed.", why));
            return false;
        }
    }
    if let Some(pat) = policy.get("branches").and_then(Value::as_str).filter(|p| !p.is_empty()) {
        // Comment (workaround): re.match anchors only at the start, so the pattern runs as ^(?:pattern); one the regex crate cannot compile counts as not matching
        if !commits.is_empty() && !Regex::new(&format!("^(?:{})", pat)).map_or(false, |r| r.is_match(&branch)) {
            print(&format!("  [BRANCH NAME] {} does not match this project's branch pattern {}; the commit goes ahead, but rename the branch before pushing", branch, pat));
        }
    }

    // Comment (order): every @GIT_COMMIT path is checked before the first commit, so a later block naming an ignored, untracked file cannot leave an earlier block committed and then fail; a tracked file that matches an ignore rule is still allowed
    for op in &commits {
        for p in op_paths(op) {
            if let Some(rel) = commit_rel(&p) {
                if std::path::Path::new(&rel).exists() && run_git(&["check-ignore", "-q", "--", &rel]).0 == 0 && run_git(&["ls-files", "--error-unmatch", "--", &rel]).0 != 0 {
                    print(&format!("  [COMMIT REFUSED] /{} is ignored by .gitignore and not tracked, so '{}' could not commit it. Nothing was committed. -> add a '!' line to .gitignore or drop the path, then resend", rel, first_chars(&msg_of(op), 80)));
                    return false;
                }
            }
        }
    }
    let cs = CURRENT_SESSION.lock().unwrap().clone().filter(|c| !c.is_empty());
    // Comment (order): check cross-session uncommitted edits across every @GIT_COMMIT before the first commit or @GIT_FOLD runs, so a later blocked block cannot create and roll back an earlier clean commit
    if cs.is_some() && !commits.is_empty() {
        let mut foreign: Vec<(String, Vec<String>)> = Vec::new();
        let mut seen_foreign: HashSet<String> = HashSet::new();
        for op in &commits {
            for p in op_paths(op) {
                let Some(rel) = commit_rel(&p) else { continue };
                if seen_foreign.contains(&rel) {
                    continue;
                }
                let who = foreign_uncommitted(&rel);
                if !who.is_empty() {
                    seen_foreign.insert(rel.clone());
                    foreign.push((rel, who));
                }
            }
        }
        if !foreign.is_empty() {
            let items: Vec<(String, String)> = foreign.iter().flat_map(|(rel, who)| who.iter().map(move |o| (rel.clone(), o.clone()))).collect();
            crate::engine::r2::scopechange::note_uncommitted(cs.as_deref().unwrap_or(""), &items);
            print(&format!("  [COMMIT REFUSED] these paths hold uncommitted changes from other active sessions, and committing them would take that work along: {} (they commit theirs, hand it over, or the user runs --release). Nothing was committed.", foreign_text(&foreign)));
            return false;
        }
    }

    let fail = |msg: &str| -> bool {
        print(&format!("  [FAILED] {}", msg));
        if let Some(o) = &orig {
            run_git(&["reset", "--soft", o]);
            run_git(&["reset", "-q"]);
            print(&format!("  [RESTORED] HEAD is back at {}; working tree untouched; nothing is staged. -> fix the cause above and resend under the next script number.", first_chars(o, 10)));
        }
        false
    };

    let why = if ops.iter().any(|op| matches!(op["kind"].as_str(), Some("commit") | Some("fold"))) { checkpoint_commit_refusal(cs.as_deref().unwrap_or("")) } else { None };
    if let Some(w) = why.filter(|w| !w.is_empty()) {
        print(&format!("  [COMMIT REFUSED] {}", w));
        return false;
    }
    let (mut folded, mut committed) = (false, false);
    let mut fold_paths: Vec<String> = Vec::new();
    for op in ops {
        if op["kind"].as_str() == Some("fold") {
            let n = op["n"].as_i64().unwrap_or(0);
            let busy: Vec<String> = load_json(&sessions_path(), json!({})).as_object().map_or(Vec::new(), |m| m.iter().filter(|(nm, rec)| Some(nm.as_str()) != cs.as_deref() && rec.get("scope").map_or(false, truthy)).map(|(nm, _)| nm.clone()).collect());
            if !busy.is_empty() {
                return fail(&format!("@GIT_FOLD is blocked while other sessions hold scopes ({}): folding would rewrite their commits too", busy.join(", ")));
            }
            if folded || committed {
                return fail("@GIT_FOLD must be the first and only fold in the script");
            }
            if orig.is_none() || n < 1 {
                return fail("@GIT_FOLD needs a positive commit count and existing history");
            }
            if run_git(&["diff", "--cached", "--quiet"]).0 != 0 {
                return fail("the index has staged changes; unstage them before folding");
            }
            for k in 0..n {
                let (rc, out, _) = run_git(&["rev-list", "--parents", "-n", "1", &format!("HEAD~{}", k)]);
                if rc != 0 || out.split_whitespace().count() != 2 {
                    return fail(&format!("HEAD~{} is a root or merge commit: cannot fold {} commit(s)", k, n));
                }
            }
            let (rc, refs, _) = run_git(&["for-each-ref", "--contains", &format!("HEAD~{}", n - 1), "refs/remotes"]);
            if rc != 0 || !refs.trim().is_empty() {
                return fail(&format!("the last {} commit(s) reach pushed history, which is immutable", n));
            }
            let names = run_git(&["diff", "--name-only", "--no-renames", "-z", &format!("HEAD~{}", n), "HEAD"]).1;
            fold_paths = names.split('\0').filter(|p| !p.is_empty()).map(String::from).collect();
            let (rc, _, err) = run_git(&["reset", "-q", &format!("HEAD~{}", n)]);
            if rc != 0 {
                return fail(&format!("git reset: {}", err));
            }
            folded = true;
            print(&format!("  [FOLDED] last {} unpushed commit(s) reset; their changes are back in the working tree for re-slicing", n));
            continue;
        }
        let msg = msg_of(op);
        let rels: Vec<Option<String>> = op_paths(op).iter().map(|p| commit_rel(p)).collect();
        if msg.is_empty() || rels.is_empty() || rels.iter().any(Option::is_none) {
            return fail(&format!("@GIT_COMMIT needs a subject and repo-relative paths: '{}'", msg));
        }
        let paths: Vec<String> = rels.into_iter().flatten().collect();
        if cs.is_some() {
            let foreign: Vec<(String, Vec<String>)> = paths.iter().map(|p| (p.clone(), foreign_uncommitted(p))).filter(|(_, s)| !s.is_empty()).collect();
            if !foreign.is_empty() {
                return fail(&format!("these paths hold uncommitted changes from other active sessions, and committing them would take that work along: {} (they commit theirs, hand it over, or the user runs --release)", foreign_text(&foreign)));
            }
        }
        let last_or = |err: &str, out: &str| -> String {
            let said = if err.is_empty() { out } else { err };
            py_splitlines(said.trim()).last().map(|l| l.to_string()).unwrap_or_else(|| "error".to_string())
        };
        let msg = match crate::engine::r2::githolder::commit_op_message(op, &msg, &paths) {
            Ok(m) => m,
            Err(why) => return fail(&why),
        };
        let sha = if desk_proxy_ready(cs.as_deref()) {
            let res = desk_proxy_call(cs.as_deref(), &json!({"kind": "git_commit", "msg": msg, "paths": paths, "add_all": true}), 60.0);
            if !res.as_ref().map_or(false, |r| r.get("ok").map_or(false, truthy)) {
                let e = res.as_ref().and_then(|r| r.get("err")).and_then(Value::as_str).filter(|e| !e.is_empty()).unwrap_or("desk tab did not answer").to_string();
                return fail(&format!("git commit proxy: {}", e));
            }
            let r = res.unwrap_or_default();
            let rc = r.get("rc").and_then(Value::as_i64).unwrap_or(0);
            let (out, err) = (r.get("out").and_then(Value::as_str).unwrap_or(""), r.get("err").and_then(Value::as_str).unwrap_or(""));
            if rc != 0 {
                return fail(&format!("git commit '{}': {}", msg, last_or(err, out)));
            }
            r.get("sha").and_then(Value::as_str).filter(|s| !s.is_empty()).map_or_else(|| run_git(&["rev-parse", "--short", "HEAD"]).1, String::from)
        } else {
            let mut a = vec!["add", "-A", "--"];
            a.extend(paths.iter().map(String::as_str));
            let (rc, _, err) = run_git(&a);
            if rc != 0 {
                return fail(&format!("git add: {}", err));
            }
            let mut c = vec!["commit", "-m", msg.as_str(), "--"];
            c.extend(paths.iter().map(String::as_str));
            let (rc, out, err) = run_git(&c);
            if rc != 0 {
                return fail(&format!("git commit '{}': {}", msg, last_or(&err, &out)));
            }
            run_git(&["rev-parse", "--short", "HEAD"]).1
        };
        committed = true;
        print(&format!("  [COMMITTED] {} {} ({} path(s))", sha, msg.lines().next().unwrap_or(""), paths.len()));
        if trusted() && agent_mode() {
            // Comment (order): owner 2026-12-21: the review showed up in the desk tab before its recommendation and the key guide filled in later; the recommendation is saved first, so the review opens with it already under its keys
            if let Some((p, a)) = COMMIT_RECOMMEND.lock().unwrap().clone() {
                desk_recommend(&p, &a);
            }
            crate::engine::r2::deskopen::desk_review_due();
        }
        if let Some(k) = KIND.captures(&msg) {
            let all_tests = paths.iter().all(|p| {
                let q = p.replace('\\', "/");
                let q = q.trim_start_matches('/');
                q.starts_with("tests/") || q.starts_with("test/")
            });
            if os_path_isfile("CHANGELOG.md") && !paths.iter().any(|p| p == "CHANGELOG.md") && !all_tests {
                if let Some(t) = crate::engine::r2::githolder::changelog_reminder(op, &k[1]) {
                    print(&t);
                }
            }
        }
    }
    if folded && !fold_paths.is_empty() {
        let mut a = vec!["status", "--porcelain", "--"];
        a.extend(fold_paths.iter().map(String::as_str));
        let left = run_git(&a).1;
        if !left.trim().is_empty() {
            return fail(&format!("the fold left these paths out of the re-sliced commits: {}", py_splitlines(&left).iter().map(|x| x.chars().skip(3).collect::<String>()).collect::<Vec<_>>().join(", ")));
        }
    }
    committed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    #[test]
    fn commit_messages_match_python() {
        let cases = json!([
            ["feat(engine): port x", {}], ["fix: y", {}], ["bad message", {}], ["wip(x): y", {}], ["feat!: break", {}],
            ["chore(a): b", {"commit_types": ["chore"]}], ["feat(a): b", {"commit_types": ["chore"]}],
            ["feat(a): a long subject", {"header_max": 10}], ["feat(a): ok", {"header_max": 50}], ["  feat(a): trimmed  ", {}], ["feat(a):  x", {}]
        ]);
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let code = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\nprint(json.dumps([h.commit_message_problem(m, p) for m, p in json.load(sys.stdin)]))", root);
        let Ok(mut child) = Command::new("python3").arg("-c").arg(&code).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else { return };
        child.stdin.take().unwrap().write_all(cases.to_string().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let got: Vec<String> = cases.as_array().unwrap().iter().map(|c| commit_message_problem(c[0].as_str().unwrap(), &c[1])).collect();
        assert_eq!(json!(got), want);
        assert!(!run_git_ops(&[]));
        assert!(!run_git_ops(&[json!({"kind": "commit", "msg": "bad message", "paths": ["x"]})]));
        assert_eq!(commit_rel("/.llm_harness/notes.md").as_deref(), Some(".llm_harness/notes.md"));
    }
}
