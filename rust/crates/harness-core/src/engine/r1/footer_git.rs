// /llm_harness/rust/crates/harness-core/src/engine/r1/footer_git.rs
//! harness.py L2602-2780: what the upstream has that this checkout lacks, the trust checkpoint's upstream, the footer
//! rule registry (FOOTER_RULES, foot_memo, footer_rule, footer_rules_print) with the git footer rules, and messages the
//! user types at the terminal for a chat (tell_chat, tell_cli).

use super::consts::*;
use super::git::{run_git, upstream_ref};
use super::git_accounts::{account_problem, AccountProblem};
use super::io::{load_json, save_json};
use super::payload::truthy;
use super::pyos::{os_path_join, py_splitlines};
use super::footer_more::{run_git_network, _foot_parked, _foot_solo_others, _foot_upstream, _foot_work_mode_unset};
use super::stubs::{arg_value, ctx, enter_workspace, gloss_due, glossary, home_dir, home_lock, install_blocked, layer_brief_reason, print, sessions_path, solo_on, trust_key, trust_path, SOLO_FETCH_EVERY};
use crate::engine::common::now;
use regex::Regex;
use serde_json::{json, Value};
use std::any::Any;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

/// (commits only on the left, commits only on the right) for a 'A...B' range; (0, 0) when git cannot say.
pub fn count_pair(spec: &str) -> (i64, i64) {
    let out = run_git(&["rev-list", "--left-right", "--count", spec]).1;
    let parts: Vec<&str> = out.split_whitespace().collect();
    match parts.as_slice() {
        [l, r] => match (l.parse::<i64>(), r.parse::<i64>()) {
            (Ok(l), Ok(r)) => (l, r),
            _ => (0, 0),
        },
        _ => (0, 0),
    }
}

static SIGNIN_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)terminal prompts disabled|could not read username|authentication failed|invalid username or password").unwrap());

// Comment (decision): PM-265 (owner, 2026-12-24: 'Why does "I'm back" lead to an assumption of nothing change?'): a chat woke its workers in its first run after a night away, since the upstream was asked only for the footer, after every directive had acted; the run now asks before any directive, and the footer reads that answer instead of asking again
static UPSTREAM_SEEN: Mutex<Option<Option<Value>>> = Mutex::new(None);
// Comment (decision): PM-392: rename-qa's footer_git_calls found rev-parse @{u} asked twice in every run, once by upstream_early before any directive and again by the footer's unpushed_age through upstream_ref, whose cache opens only with the footer; the early answer now stands for the footer too, until upstream_forget
static UPSTREAM_REF_SEEN: Mutex<Option<(i32, String, String)>> = Mutex::new(None);

/// The upstream_ref answer of this script's early look, while no pull or merge came since; git::upstream_ref gives it to the footer's callers.
pub fn upstream_ref_early() -> Option<(i32, String, String)> {
    UPSTREAM_REF_SEEN.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The upstream_ref answer of this script's early look, or a new one when there was none (or a pull or merge came since).
fn upstream_ref_seen() -> (i32, String, String) {
    upstream_ref_early().unwrap_or_else(upstream_ref)
}

/// upstream_status asked before any directive acts; the answer stands for the rest of the script until a pull or merge (upstream_forget).
pub fn upstream_early() -> Option<Value> {
    if crate::engine::r3::switches::one_machine() {
        *UPSTREAM_SEEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(None);
        return None;
    }
    if gv(&MODE) == "git" {
        *UPSTREAM_REF_SEEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(upstream_ref());
    }
    let v = upstream_fresh();
    *UPSTREAM_SEEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(v.clone());
    v
}

/// Whether this very run started a pull or a merge: what came in was not read or told yet.
static PULLED_NOW: AtomicBool = AtomicBool::new(false);

/// See PULLED_NOW.
pub fn pulled_now() -> bool {
    PULLED_NOW.load(Ordering::SeqCst)
}

/// Keep in this session's record when it last pulled or merged (None drops it again, after one that failed).
// Comment (decision): kept here, where every pull and merge passes, so one the user ran from the desk tab counts for the chat as well
pub fn note_pull(at: Option<f64>) {
    let Some(me) = crate::engine::r2::CURRENT_SESSION.lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|c| !c.is_empty()) else { return };
    let Ok(_lock) = crate::engine::r2::state::state_lock("note_pull") else { return };
    let path = sessions_path();
    let mut reg = super::load_json(&path, json!({}));
    if let Some(rec) = reg.get_mut(&me).and_then(Value::as_object_mut) {
        match at {
            Some(t) => { rec.insert("pulled_at".into(), json!(t)); }
            None => { rec.remove("pulled_at"); }
        }
        super::save_json(&path, &reg);
    }
}

/// Drop the answer upstream_early kept, after a pull or merge changed what this checkout has.
pub fn upstream_forget() {
    if !cfg!(test) {
        PULLED_NOW.store(true, Ordering::SeqCst);
        note_pull(Some(now()));
    }
    *UPSTREAM_SEEN.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *UPSTREAM_REF_SEEN.lock().unwrap_or_else(|e| e.into_inner()) = None;
    crate::engine::r2::sessions::forget_carried();
}

/// Tests: stand in for upstream_early's answer.
#[cfg(test)]
pub fn upstream_seen_set(v: Option<Value>) {
    *UPSTREAM_SEEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(v);
}

/// The lines under the Workspace line when this checkout lacks commits of its upstream: the full report once per chat and upstream commit, then one line.
pub fn new_commits_line(st: &Value) -> String {
    new_commits_for(st, crate::engine::r3::agentrun::host_session_id())
}

/// new_commits_line for the chat with this host id ('' where the host gives none, such as a manual chat).
fn new_commits_for(st: &Value, chat: String) -> String {
    let up = st["up"].as_str().unwrap_or("the upstream");
    let line = format!("  [NEW COMMITS] {} has {} commit(s) this folder lacks: work was done elsewhere; pull and read them before you plan or hand out work", up, st["behind"]);
    let tip = run_git(&["rev-parse", "-q", "--verify", up]).1.trim().to_string();
    let stamp = os_path_join(&[&gv(&SHARED_DIR), "fetch.json"]);
    let mut seen = load_json(&stamp, json!({}));
    if !chat.is_empty() && !tip.is_empty() && seen["_told"][&chat] == json!(tip) {
        return format!("{line} (listed in full earlier in this chat; @GIT_COMPARE HEAD {up} shows them again)");
    }
    if !chat.is_empty() && !tip.is_empty() && seen.is_object() {
        // Comment (invariant): only the 20 chats told last are kept, so the file of fetch times does not grow with every chat
        let mut told: Vec<(String, Value)> = seen["_told"].as_object().map_or(Vec::new(), |m| m.iter().filter(|(k, _)| **k != chat).map(|(k, v)| (k.clone(), v.clone())).collect());
        told.push((chat, json!(tip)));
        let drop = told.len().saturating_sub(20);
        seen["_told"] = Value::Object(told.into_iter().skip(drop).collect());
        let _ = crate::engine::common::save_json(std::path::Path::new(&stamp), &seen);
    }
    std::iter::once(line).chain(arrival_report(st)).collect::<Vec<_>>().join("\n")
}

/// One side of the split as text: its commits by subject, the harness's own memory commits only counted; a git that fails says so.
fn side_commits(range: &str, n: usize) -> String {
    let (rc, out, _) = run_git(&["log", "--no-merges", "--format=%h %s (%an, %ar)", range]);
    if rc != 0 {
        return "git could not list them".into();
    }
    let all = py_splitlines(&out);
    let work: Vec<String> = all.iter().filter(|l| !l.split_once(' ').is_some_and(|(_, s)| s.starts_with("chore(shared)"))).map(|l| l.to_string()).collect();
    let mut parts: Vec<String> = work.iter().take(n).cloned().collect();
    if work.len() > n {
        parts.push(format!("+{} more", work.len() - n));
    }
    if all.len() > work.len() {
        parts.push(format!("{} update(s) of notes, trees and other shared files", all.len() - work.len()));
    }
    if parts.is_empty() { "only merges".into() } else { parts.join("; ") }
}

// Comment (decision): owner, 2026-12-28: "That was really many turn to just bring the work back and check the contents. Could the turns be reduced with conditional gates and combine many of them all at once?": what a chat asked git for in separate turns comes with the line itself
/// What a chat needs to know before it pulls: what landed, what only this folder has, which uncommitted files here the pull would touch and who holds them, and whether joining the two sides conflicts.
pub fn arrival_report(st: &Value) -> Vec<String> {
    let up = st["up"].as_str().unwrap_or("@{u}");
    let ahead = st["ahead"].as_i64().unwrap_or(0);
    let mut rows = vec![format!("    landed there: {}", side_commits(&format!("HEAD..{up}"), 10))];
    rows.push(if ahead == 0 { "    only here: no commit".into() } else { format!("    only here, {ahead} commit(s): {}", side_commits(&format!("{up}..HEAD"), 5)) });
    let (rc_d, changed, _) = run_git(&["diff", "--name-only", "HEAD"]);
    let (rc_o, untracked, _) = run_git(&["ls-files", "--others", "--exclude-standard"]);
    if rc_d != 0 || rc_o != 0 {
        rows.push("    uncommitted here: git could not say, so check with @GIT_STATUS before pulling".into());
    } else {
        let incoming: Vec<&str> = st["files"].as_array().map_or(Vec::new(), |a| a.iter().filter_map(Value::as_str).collect());
        let reg = load_json(&sessions_path(), json!({}));
        let holder = |f: &str| -> String {
            let names: Vec<String> = reg.as_object().map_or(Vec::new(), |m| m.iter().filter(|(_, r)| r["scope"]["paths"].as_array().is_some_and(|a| a.iter().filter_map(Value::as_str).any(|e| super::stubs::scope_path_covers(f, e)))).map(|(n, _)| n.clone()).collect());
            if names.is_empty() { "no session holds it".into() } else { format!("held by {}", names.join(", ")) }
        };
        let clash: Vec<String> = py_splitlines(&changed).iter().chain(py_splitlines(&untracked).iter()).filter(|f| incoming.contains(&f.trim())).map(|f| format!("{} ({})", f.trim(), holder(f.trim()))).collect();
        rows.push(match clash.len() {
            0 => "    uncommitted here: nothing the pull would touch".into(),
            n => format!("    uncommitted here and changed there, so these block the pull until they are committed: {}{}", clash[..n.min(6)].join(", "), if n > 6 { format!(" +{} more", n - 6) } else { String::new() }),
        });
    }
    let (rc, out, _) = if ahead == 0 { (0, String::new(), String::new()) } else { run_git(&["merge-tree", "--write-tree", "--name-only", "HEAD", up]) };
    rows.push(match (ahead, rc) {
        (0, _) => "    joining them: a plain @GIT_PULL is enough".into(),
        (_, 0) => "    joining them: no conflict in the committed work".into(),
        (_, 1) => {
            let names: Vec<String> = py_splitlines(&out).iter().skip(1).take_while(|l| !l.trim().is_empty()).map(|l| l.trim().to_string()).collect();
            format!("    joining them conflicts in: {}{}", names[..names.len().min(8)].join(", "), if names.len() > 8 { format!(" +{} more", names.len() - 8) } else { String::new() })
        }
        _ => "    joining them: this git cannot preview the merge".into(),
    });
    rows
}

/// What upstream_early found in this script, or a fresh look when it did not run (or a pull or merge came since).
pub fn upstream_status() -> Option<Value> {
    if let Some(v) = UPSTREAM_SEEN.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return v;
    }
    upstream_fresh()
}

/// Fetch the upstream at most every LLM_HARNESS_FETCH seconds (default 60; 'off' never; a failure or being offline is silent) and say what it has that this checkout lacks: {"up", "ahead", "behind", "files"}, or None when there is no upstream or nothing is missing. Fetching only moves the remote-tracking refs; no file in the checkout changes.
pub fn upstream_fresh() -> Option<Value> {
    if gv(&MODE) != "git" {
        return None;
    }
    let (rc_up, mut up, _) = upstream_ref_seen();
    let mut cp: Option<Value> = None;
    if rc_up != 0 {
        let (c, u) = checkpoint_upstream();
        cp = c;
        up = u.filter(|u| !u.is_empty())?;
    }
    let setting = std::env::var("LLM_HARNESS_FETCH").unwrap_or_else(|_| "60".into()).trim().to_lowercase();
    if setting != "off" {
        let mut every: f64 = if !setting.is_empty() && setting.chars().all(|c| c.is_ascii_digit()) { setting.parse().unwrap_or(60.0) } else { 60.0 };
        if solo_on() {
            every = every.max(SOLO_FETCH_EVERY as f64);
        }
        let stamp = os_path_join(&[&gv(&SHARED_DIR), "fetch.json"]);
        let mut seen = load_json(&stamp, json!({}));
        if !seen.is_object() || !truthy(&seen) {
            seen = json!({});
        }
        if now() - seen.get(&up).and_then(Value::as_f64).unwrap_or(0.0) >= every {
            // Comment (decision): the time is stored even when the fetch fails, so being offline costs one short wait per interval, not one per script
            // Comment (constraint): with several accounts signed in, Git Credential Manager opens an account chooser on every fetch; a fetch nobody asked for must never do that, so it runs quiet and is simply skipped when it cannot authenticate by itself
            let remote = up.split('/').next().unwrap_or("").to_string();
            let (rc_f, out_f, err_f) = run_git_network(&["fetch", "--quiet", &remote], 8, true);
            seen["_signin"] = json!(rc_f != 0 && SIGNIN_RE.is_match(&format!("{} {}", out_f, err_f)));
            seen[up.as_str()] = json!(now());
            // Comment (decision): owner 2026-12-27: Antigravity's sandbox refused this file and the run ended in a panic before it could say what to allow; it is only the time of the last fetch, so a refused write is let go, and the state lock after it says which folder to allow
            let _ = crate::engine::common::save_json(std::path::Path::new(&stamp), &seen);
        }
    }
    let reference = if cp.is_some() { up.clone() } else { "@{u}".to_string() };
    let (ahead, behind) = count_pair(&format!("HEAD...{}", reference));
    if behind == 0 {
        return None;
    }
    let files: Vec<String> = py_splitlines(&run_git(&["diff", "--name-only", &format!("HEAD...{}", reference)]).1).into_iter().map(|s| s.to_string()).collect();
    Some(json!({"up": up, "ahead": ahead, "behind": behind, "files": files, "checkpoint": cp}))
}

#[cfg(test)]
mod early_tests {
    use super::*;
    use std::process::Command;

    fn git(dir: &std::path::Path, args: &[&str]) {
        let out = Command::new("git").current_dir(dir).args(["-c", "user.name=t", "-c", "user.email=t@x", "-c", "init.defaultBranch=main"]).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    struct Back(std::path::PathBuf, String, String);
    impl Drop for Back {
        fn drop(&mut self) {
            let _ = std::env::set_current_dir(&self.0);
            *MODE.write().unwrap() = self.1.clone();
            *SHARED_DIR.write().unwrap() = self.2.clone();
            upstream_forget();
        }
    }

    #[test]
    fn commits_made_elsewhere_show_before_any_directive_and_a_pull_clears_them() {
        let _s = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("early_up_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("shared")).unwrap();
        let (a, b) = (root.join("a"), root.join("b"));
        git(&root, &["init", "-q", "--bare", "r.git"]);
        git(&root, &["clone", "-q", "r.git", "a"]);
        std::fs::write(a.join("f.txt"), "1\n").unwrap();
        git(&a, &["add", "f.txt"]);
        git(&a, &["commit", "-qm", "one"]);
        git(&a, &["push", "-q", "origin", "HEAD:main"]);
        git(&a, &["branch", "-q", "--set-upstream-to=origin/main"]);
        git(&root, &["clone", "-q", "r.git", "b"]);
        std::fs::write(b.join("f.txt"), "2\n").unwrap();
        git(&b, &["commit", "-qam", "two"]);
        git(&b, &["push", "-q", "origin", "HEAD:main"]);
        let back = Back(std::env::current_dir().unwrap(), gv(&MODE), gv(&SHARED_DIR));
        *MODE.write().unwrap() = "git".into();
        *SHARED_DIR.write().unwrap() = root.join("shared").to_string_lossy().into_owned();
        std::env::set_current_dir(&a).unwrap();
        let st = upstream_early().expect("the commit made in the other clone is seen");
        assert_eq!(st["behind"], json!(1));
        assert!(new_commits_line(&st).starts_with("  [NEW COMMITS] origin/main has 1 commit(s) this folder lacks: work was done elsewhere"), "{}", new_commits_line(&st));
        assert_eq!(upstream_status(), Some(st.clone()), "the footer asks no second time");
        let shown = |chat: &str| new_commits_for(&st, chat.into()).contains("landed there: ");
        assert_eq!([shown("chat-1"), shown("chat-1"), shown("chat-2"), shown(""), shown("")], [true, false, true, true, true], "in full once per chat, and always where the chat is not known");
        let report = arrival_report(&st).join("\n");
        assert!(report.contains("landed there: ") && report.contains(" two (") && report.contains("only here: no commit") && report.contains("nothing the pull would touch") && report.contains("a plain @GIT_PULL is enough"), "{report}");
        std::fs::write(a.join("f.txt"), "mine\n").unwrap();
        let report = arrival_report(&st).join("\n");
        assert!(report.contains("block the pull until they are committed: f.txt (no session holds it)"), "{report}");
        git(&a, &["commit", "-qam", "chore(shared): update f.txt"]);
        std::fs::write(a.join("g.txt"), "g\n").unwrap();
        git(&a, &["add", "g.txt"]);
        git(&a, &["commit", "-qm", "only mine"]);
        upstream_forget();
        let apart = upstream_early().unwrap();
        let report = arrival_report(&apart).join("\n");
        assert!(report.contains("only here, 2 commit(s): ") && report.contains(" only mine (") && report.contains("1 update(s) of notes") && report.contains("joining them conflicts in: f.txt"), "{report}");
        git(&a, &["reset", "-q", "--hard", "HEAD~2"]);
        git(&a, &["pull", "-q", "--ff-only"]);
        upstream_forget();
        assert_eq!(upstream_early(), None, "nothing is lacking once pulled");
        git(&a, &["remote", "set-url", "origin", root.join("gone.git").to_str().unwrap()]);
        let _ = std::fs::remove_file(root.join("shared").join("fetch.json"));
        assert_eq!(upstream_early(), None, "an unreachable remote changes nothing and says nothing");
        let _ = std::fs::remove_file(root.join("shared").join("fetch.json"));
        std::fs::create_dir_all(root.join("shared").join("fetch.json").join("in-the-way")).unwrap();
        upstream_forget();
        assert_eq!(upstream_early(), None, "a fetch time that cannot be written does not end the run");
        drop(back);
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// On the project's trust checkpoint branch, which never has an upstream of its own: (the checkpoint, its base branch's upstream such as origin/main); (None, None) elsewhere or when the base has no upstream.
pub fn checkpoint_upstream() -> (Option<Value>, Option<String>) {
    // Comment (workaround): the owner came back to a machine whose folder sat on another chat's empty checkpoint 62 commits behind origin/main (2026-12-19); with no upstream on the checkpoint, neither the footer nor @GIT_STATUS said so, and the chat spent five desk prompts on raw git to find out
    let trust = load_json(&trust_path(), json!({}));
    let cp = trust.get(trust_key().as_str()).and_then(|t| t.get("checkpoint")).filter(|c| truthy(c)).cloned().unwrap_or(json!({}));
    let branch = cp.get("branch").filter(|b| truthy(b)).and_then(Value::as_str).map(String::from);
    let base = cp.get("base_branch").filter(|b| truthy(b)).and_then(Value::as_str).map(String::from);
    let (Some(branch), Some(base)) = (branch, base) else { return (None, None) };
    if run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1 != branch {
        return (None, None);
    }
    let (rc, up, _) = run_git(&["rev-parse", "--abbrev-ref", "--symbolic-full-name", &format!("{}@{{u}}", base)]);
    if rc == 0 && !up.is_empty() { (Some(cp), Some(up)) } else { (None, None) }
}

// Comment (decision): owner 2026-12-12: a footer line that shows on a condition is a rule like any other, not an if -> print: the signal table decides when (the same signals rules and notes use), the layered engine steps it from waiting to shown, and its function only words it; tests/stray_prints_ratchet_test.py keeps new hand-written conditional footer prints from coming back

/// What a footer rule's function returns: one line ('' stays quiet) or several (a list, printed line by line).
pub enum FootText {
    One(String),
    Many(Vec<String>),
}

pub type FooterRender = fn(&str) -> FootText;

/// A rule's text as its range returns it: r1 returns FootText, the other ranges a JSON string ('' stays quiet) or list of strings.
pub trait IntoFootText {
    fn into_foot(self) -> FootText;
}

impl IntoFootText for FootText {
    fn into_foot(self) -> FootText {
        self
    }
}

impl IntoFootText for serde_json::Value {
    fn into_foot(self) -> FootText {
        match self {
            serde_json::Value::String(s) => FootText::One(s),
            serde_json::Value::Array(a) => FootText::Many(a.into_iter().map(|v| v.as_str().map(String::from).unwrap_or_else(|| v.to_string())).collect()),
            serde_json::Value::Null => FootText::One(String::new()),
            other => FootText::One(other.to_string()),
        }
    }
}

/// A registered rule's render, whichever range wrote it.
pub type RuleFn = std::sync::Arc<dyn Fn(&str) -> FootText + Send + Sync>;

/// FOOTER_RULES: rule id -> (signals, render). Python fills it with @footer_rule at import; here r1's rules are listed at first use and other ranges add theirs with footer_rule.
pub static FOOTER_RULES: LazyLock<Mutex<HashMap<String, (Vec<&'static str>, RuleFn)>>> = LazyLock::new(|| {
    let mut m: HashMap<String, (Vec<&'static str>, FooterRender)> = HashMap::new();
    m.insert("INSTALL STALE".into(), (vec!["install-stale"], _foot_install_stale as FooterRender));
    m.insert("GIT ACCOUNT".into(), (vec!["git-account"], _foot_git_account as FooterRender));
    m.insert("UNPUSHED".into(), (vec!["unpushed-old"], _foot_unpushed as FooterRender));
    m.insert("PARKED".into(), (vec!["parked-work"], _foot_parked as FooterRender));
    m.insert("SHARED PROJECT?".into(), (vec!["solo-others"], _foot_solo_others as FooterRender));
    m.insert("WORK MODE NOT SET".into(), (vec!["work-mode-unset"], _foot_work_mode_unset as FooterRender)); m.insert("CAMPAIGN".into(), (vec!["campaign-running"], super::tree::_foot_campaign as FooterRender));
    m.insert("UPSTREAM".into(), (vec!["upstream-ahead"], _foot_upstream as FooterRender)); m.insert("LINK".into(), (vec!["link-due"], super::verdicts::_foot_link as FooterRender)); m.insert("LISTEN".into(), (vec!["not-listening"], crate::engine::r4::_foot_listen as FooterRender)); m.insert("WOKE".into(), (vec!["listener-woke"], crate::engine::r4::_foot_woke as FooterRender)); m.insert("KNOWLEDGE NEW".into(), (vec!["knowledge-new"], crate::engine::r4::library::_foot_knowledge_new as FooterRender)); m.insert("KNOWLEDGE".into(), (vec!["knowledge-unseen"], crate::engine::r4::library::_foot_knowledge as FooterRender));
    Mutex::new(m.into_iter().map(|(k, (s, f))| (k, (s, std::sync::Arc::new(f) as RuleFn))).collect())
});
static _FOOT_MEMO: LazyLock<Mutex<HashMap<String, Box<dyn Any + Send>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static _FOOT_MEMO_ON: AtomicBool = AtomicBool::new(false);

/// A costly lookup (git log, rev-list, an upstream check) done once while one footer rule is decided and worded, since its signal and its wording both need it; outside footer_rules_print it is simply called.
pub fn foot_memo<T: Clone + Send + 'static>(key: &str, f: impl FnOnce() -> T) -> T {
    if !_FOOT_MEMO_ON.load(Ordering::SeqCst) {
        return f();
    }
    if let Some(v) = _FOOT_MEMO.lock().unwrap().get(key).and_then(|b| b.downcast_ref::<T>()) {
        return v.clone();
    }
    let v = f();
    _FOOT_MEMO.lock().unwrap().insert(key.to_string(), Box::new(v.clone()));
    v
}

/// Register a footer line as a rule shown while one of its signals holds; the function gets the reason and returns the line's text ('' to stay quiet, such as a line that speaks only once per rules window).
pub fn footer_rule<R: IntoFootText, F: Fn(&str) -> R + Send + Sync + 'static>(rid: &str, signals: &[&'static str], render: F) {
    let f: RuleFn = std::sync::Arc::new(move |why: &str| render(why).into_foot());
    FOOTER_RULES.lock().unwrap().insert(rid.to_string(), (signals.to_vec(), f));
}

/// Print these footer rules in order: each is stepped by the layered engine on its signals (layer_brief_reason, a waiting layer and a shown one) and printed only once it stands at shown.
pub fn footer_rules_print(rids: &[&str]) {
    for rid in rids {
        let (sigs, render) = FOOTER_RULES.lock().unwrap().get(*rid).cloned().unwrap_or_else(|| panic!("KeyError: {}", rid));
        _FOOT_MEMO.lock().unwrap().clear();
        _FOOT_MEMO_ON.store(true, Ordering::SeqCst);
        let why = layer_brief_reason(&sigs);
        let text = if why.is_empty() { FootText::One(String::new()) } else { render(&why) };
        _FOOT_MEMO_ON.store(false, Ordering::SeqCst);
        _FOOT_MEMO.lock().unwrap().clear();
        // Comment (decision): a rule may word several lines (one per waiting chat, per borrowed piece); a line starting with two spaces is a list item under the line before and prints as it is
        let (items, shown) = match text {
            FootText::One(t) => (vec![t.clone()], !t.is_empty()),
            FootText::Many(v) => (v.clone(), !v.is_empty()),
        };
        for t in items.iter().filter(|t| !t.is_empty()) {
            print(&if t.starts_with("  ") { t.clone() } else { format!("=== {} ===", t) });
        }
        if shown {
            ctx("rule", rid, "shown", &format!("footer rule: {}", why));
        }
    }
}

/// This workspace holds its own harness.py (the harness project) and it differs from the running, installed one, so a pull or an edit has not been installed yet.
pub fn _foot_install_stale(_why: &str) -> FootText {
    if let Some(held) = install_blocked(".").filter(|h| !h.is_empty()) {
        let g = if gloss_due("INSTALL STALE (held)") { format!(": {}", glossary("INSTALL STALE (held)")) } else { String::new() };
        return FootText::One(format!("INSTALL STALE: this workspace's harness.py differs from the installed one ({}), and it stays uninstalled while {}{}", *SELF_PATH, held, g));
    }
    let g = if gloss_due("INSTALL STALE") { format!(": {}", glossary("INSTALL STALE")) } else { String::new() };
    FootText::One(format!("INSTALL STALE: this workspace's harness.py differs from the installed one ({}), so a pull or an edit here is not installed yet{}", *SELF_PATH, g))
}

/// The pinned account is no longer signed in, or the automatic fetch could not sign in without a pin.
pub fn _foot_git_account(_why: &str) -> FootText {
    FootText::One(match account_problem() {
        None => String::new(),
        Some(AccountProblem::Gone { pinned, host, source, accounts }) => format!("GIT ACCOUNT: pinned account {} for {} is no longer signed in ({} has: {}). Pick another with @GIT_ACCOUNT, or sign {} back in", pinned, host, source, accounts.join(", "), pinned),
        Some(AccountProblem::Signin { host }) => format!("GIT ACCOUNT: the automatic fetch could not sign in to {} and this project has no account pinned; with several accounts signed in that is the usual reason. Pin one once with @GIT_ACCOUNT (kept for this project on this machine only)", host),
    })
}

/// Commits this checkout has and its upstream lacks, once the oldest is more than a day old (LLM_HARNESS_UNPUSHED_HOURS changes the limit), for signal unpushed-old and footer UNPUSHED: (count, upstream, age) or None. It holds when the branch is only ahead too, which UPSTREAM does not cover, and it never fetches.
pub fn unpushed_age() -> Option<(usize, String, String)> {
    if gv(&MODE) != "git" {
        return None;
    }
    let (rc, up, _) = upstream_ref_seen();
    if rc != 0 {
        return None;
    }
    let (rc, out, _) = run_git(&["log", "@{u}..HEAD", "--format=%ct"]);
    let stamps: Vec<i64> = if rc == 0 { out.split_whitespace().filter(|x| x.chars().all(|c| c.is_ascii_digit())).filter_map(|x| x.parse().ok()).collect() } else { Vec::new() };
    let oldest = *stamps.iter().min()?;
    let limit: f64 = std::env::var("LLM_HARNESS_UNPUSHED_HOURS").unwrap_or_else(|_| "24".into()).trim().parse().unwrap_or(24.0);
    let hours = (now() - oldest as f64) / 3600.0;
    if hours < limit {
        return None;
    }
    let age = if hours >= 48.0 { format!("{} day(s)", (hours / 24.0).floor() as i64) } else { format!("{} hour(s)", hours as i64) };
    Some((stamps.len(), up.trim().to_string(), age))
}

pub fn _foot_unpushed(_why: &str) -> FootText {
    // Comment (decision): 2026-12-25: in multi-session checkouts with a git holder, route repo-wide UNPUSHED reminders only to the git holder so feature sessions do not nag the user to push
    if let Some(cur) = crate::engine::CURRENT_SESSION.lock().unwrap().clone().filter(|s| !s.is_empty()) {
        if let Some(holder) = crate::engine::r2::githolder::holder(&crate::engine::r2::githolder::load()) {
            if holder != cur {
                let reg = super::io::load_json(&crate::engine::sessions_path(), serde_json::json!({}));
                if reg.as_object().map_or(0, |o| o.len()) > 1 {
                    return FootText::One(String::new());
                }
            }
        }
    }
    FootText::One(match foot_memo("unpushed", unpushed_age) {
        Some((n, up, age)) => format!("UNPUSHED: this checkout has {} commit(s) that {} lacks, the oldest {} old; they exist only on this machine until pushed (@GIT_PUSH, with the user's go-ahead)", n, up, age),
        None => String::new(),
    })
}

/// Outputs of the runs the user made at their own terminal, per project, kept outside every project like trust.json.
pub fn user_runs_path() -> String {
    os_path_join(&[&home_dir(), "user_runs.json"])
}

/// Messages the user typed at their own terminal for the chats working in a project, per project, kept outside every project like user_runs.json.
pub fn user_messages_path() -> String {
    os_path_join(&[&home_dir(), "user_messages.json"])
}

/// Keep a message the user typed at their terminal for the chat working as session in the current project; it sees it once, at its next harness run. -> True when kept.
pub fn tell_chat(session: &str, text: &str) -> bool {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() || session.is_empty() {
        return false;
    }
    let _lock = home_lock("tell_chat");
    let mut data = load_json(&user_messages_path(), json!({}));
    if !data.is_object() || !truthy(&data) {
        data = json!({});
    }
    let key = trust_key();
    let old: Vec<Value> = data.get(&key).and_then(Value::as_array).map_or(Vec::new(), |a| a.iter().filter(|m| m.is_object()).cloned().collect());
    let mut msgs: Vec<Value> = old[old.len().saturating_sub(9)..].to_vec();
    msgs.push(json!({"at": now(), "session": session, "text": text.chars().take(2000).collect::<String>(), "seen": []}));
    data[key.as_str()] = Value::Array(msgs);
    save_json(&user_messages_path(), &data);
    true
}

/// User-only command: harness.py --workspace <folder> --tell <session> "<message>".
pub fn tell_cli() {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let i = args.iter().position(|a| a == "--tell").unwrap_or_else(|| panic!("ValueError: '--tell' is not in list"));
    let sess = args.get(i + 1).cloned().unwrap_or_default();
    let text = args.get(i + 2).cloned().unwrap_or_default();
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() || sess.is_empty() || text.is_empty() || sess.starts_with("--") || text.starts_with("--") {
        print(&format!("usage: harness.py --workspace <project folder> --tell <session> \"<message for the chat working as that session>\"{}", if err.is_empty() { String::new() } else { format!(" | {}", err) }));
        return;
    }
    let reg = load_json(&sessions_path(), json!({}));
    let mut names: Vec<String> = reg.as_object().map_or(Vec::new(), |m| m.keys().cloned().collect());
    if !names.contains(&sess) {
        names.sort();
        print(&format!("no session named {} in this project; sessions: {}", sess, if names.is_empty() { "none".to_string() } else { names.join(", ") }));
        return;
    }
    tell_chat(&sess, &text);
    print(&format!("TOLD: the chat working as {} sees it at its next step (its next harness run), so it need not stop first", sess));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memo_and_count_pair() {
        let mut calls = 0;
        assert_eq!(foot_memo("k", || { calls += 1; 7 }), 7);
        assert_eq!(foot_memo("k", || { calls += 1; 8 }), 8);
        assert_eq!(calls, 2);
        _FOOT_MEMO_ON.store(true, Ordering::SeqCst);
        assert_eq!(foot_memo("k", || 1), 1);
        assert_eq!(foot_memo("k", || 2), 1);
        _FOOT_MEMO_ON.store(false, Ordering::SeqCst);
        _FOOT_MEMO.lock().unwrap().clear();
        assert_eq!(count_pair("no-such-ref...HEAD"), (0, 0));
        assert!(FOOTER_RULES.lock().unwrap().contains_key("UNPUSHED"));
    }
}
