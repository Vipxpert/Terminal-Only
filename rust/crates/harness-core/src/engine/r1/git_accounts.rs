// /llm_harness/rust/crates/harness-core/src/engine/r1/git_accounts.rs
//! harness.py L2416-2600 (Stage: Git, guards and accounts): repo_guard, branch bases and names, and the signed-in git
//! accounts (Git Credential Manager, the Windows credential list, the GitHub CLI) for pinning one per project.

use super::checks::run_tool;
use super::consts::*;
use super::footer_git::checkpoint_upstream;
use super::git::{git_blockers, run_git, upstream_ref, ACTIVE_S};
use super::io::{load_json, save_json};
use super::payload::truthy;
use super::pyos::{os_path_join, py_splitlines};
use super::stubs::{ask_key, print, sessions_path, CURRENT_SESSION};
use crate::engine::common::{now, which};
use regex::Regex;
use serde_json::{json, Value};
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

fn rx(s: &str) -> Regex {
    Regex::new(s).unwrap()
}

fn lines(s: &str) -> Vec<String> {
    py_splitlines(s).into_iter().map(|l| l.to_string()).collect()
}

/// list(dict.fromkeys(...)): first occurrence of each, in order.
fn dedup(v: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for x in v {
        if !out.contains(&x) {
            out.push(x);
        }
    }
    out
}

/// Why a script's pull or merge is refused whoever runs it, checked before the user is asked for a y; '' when it may go. settles: the script itself changes or commits files, so the clean check waits for its run.
// Comment (decision): the user pressed y twice for a merge and a pull that could only be refused (2026-12-22); what the harness knows before the question is said to the chat instead
pub fn doomed_repo_op(git: &[Value], settles: bool) -> String {
    for op in git {
        let kind = op.get("kind").and_then(Value::as_str).unwrap_or("");
        let arg = op.get("arg").and_then(Value::as_str).unwrap_or("").trim();
        if kind == "push" {
            let why = super::repo_ops::push_target_problem(op.get("what").and_then(Value::as_str).unwrap_or(""));
            if !why.is_empty() {
                return why;
            }
        }
        if !["pull", "merge"].contains(&kind) || arg.starts_with("--") {
            continue;
        }
        let why = repo_guard(if kind == "merge" { "merging" } else { "pulling" }, !settles, true);
        if !why.is_empty() {
            return why;
        }
        if kind == "pull" {
            if let (Some(_), Some(up)) = checkpoint_upstream() {
                if run_git(&["merge-tree", "--write-tree", "HEAD", &up]).0 == 1 {
                    return format!("{} conflicts with this branch, and a pull on a trust checkpoint never leaves a conflict to resolve; send @DESK with '@GIT_MERGE {}' instead, which stops at the conflict so you can fix it with @HUNK and finish with '@GIT_MERGE --continue'", up, up);
                }
            }
        }
    }
    String::new()
}

/// Whether a session on this checkout's list works in a folder of its own: a leader's list keeps its workers and the files they hold, though they change them in their own worktrees.
fn works_elsewhere(rec: &Value, here: &std::path::Path) -> bool {
    let real = |p: &std::path::Path| p.canonicalize().ok();
    rec.get("swarm").and_then(|s| s.get("worktree")).and_then(Value::as_str).and_then(|w| real(std::path::Path::new(w))).is_some_and(|w| Some(w) != real(here))
}

#[cfg(test)]
mod works_elsewhere_tests {
    use super::*;

    #[test]
    fn only_a_worker_with_another_folder_works_elsewhere() {
        let (here, there) = (std::env::temp_dir(), std::env::current_dir().unwrap());
        assert!(works_elsewhere(&json!({"swarm": {"worktree": there.to_str()}}), &here));
        assert!(!works_elsewhere(&json!({"swarm": {"worktree": here.to_str()}}), &here));
        assert!(!works_elsewhere(&json!({"swarm": {"worktree": "/no/such/folder"}}), &here), "an unknown folder still counts as this one");
        assert!(!works_elsewhere(&json!({"swarm": {"leader": "lead"}, "scope": {"paths": ["a"]}}), &here));
        assert!(!works_elsewhere(&json!({"scope": {"paths": ["a"]}}), &here));
    }
}

/// The paths a 'git status --porcelain' names that are not the harness's own memory (a path under one of mem_dirs).
fn dirty_outside_memory(status: &str, mem_dirs: &[String]) -> Vec<String> {
    let mem: Vec<String> = mem_dirs.iter().map(|p| format!("{}/", p.replace('\\', "/").trim_end_matches('/'))).collect();
    lines(status)
        .into_iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.chars().skip(3).collect::<String>().trim_matches('"').to_string())
        .filter(|p| !mem.iter().any(|m| p.starts_with(m.as_str())))
        .collect()
}

#[cfg(test)]
mod memory_tests {
    use super::*;

    // Comment (decision): PM-223 (4), PM-224 (2026-12-23): the token counts change on every paste, so a changed tokens.json in either memory folder must never hold back @GIT_TAG, @GIT_BRANCH or a pull
    #[test]
    fn a_changed_tokens_json_blocks_no_tag_but_a_file_of_the_users_does() {
        let mem = vec![crate::storage::NEW_DIR.to_string(), crate::storage::OLD_DIR.to_string(), "notes\\home\\".to_string()];
        let ours = format!(" M {n}/tokens.json\n M {o}/tokens.json\n?? {n}/notes.md\n?? notes/home/x.json\n", n = crate::storage::NEW_DIR, o = crate::storage::OLD_DIR);
        assert_eq!(dirty_outside_memory(&ours, &mem), Vec::<String>::new());
        assert_eq!(dirty_outside_memory(&format!("{ours} M src/a.rs\n?? \"b c.txt\"\n"), &mem), vec!["src/a.rs", "b c.txt"]);
        assert_eq!(dirty_outside_memory(&format!(" M {}-old/x\n", crate::storage::NEW_DIR), &mem).len(), 1, "a folder whose name only starts the same is the user's");
    }
}

/// The shared safety checks for operations that affect a whole checkout: no unfinished git operation, no local changes, no other active chat in this folder. '' when it is safe.
pub fn repo_guard(what: &str, clean: bool, alone: bool) -> String {
    let blockers = git_blockers();
    if !blockers.is_empty() {
        return format!("an unfinished git operation ({}) must be finished or aborted first", blockers.join(", "));
    }
    if clean {
        let st = run_git(&["status", "--porcelain"]).1;
        // Comment (decision): the harness's own project memory (.llm_harness/: notes, verdicts, git.json) changes outside commits; git itself refuses a switch that would overwrite it
        // Comment (decision): in a user's clone of the harness WORKSPACE_NOTES_DIR is a folder in the harness home, so the checkout's own tracked .llm_harness (tokens.json) blocked @GIT_BRANCH from the owner's desk (2026-12-13); both count as the harness's memory
        let mut mem_dirs = vec![gv(&WORKSPACE_NOTES_DIR), crate::storage::OLD_DIR.to_string(), crate::storage::NEW_DIR.to_string()];
        mem_dirs.dedup();
        let dirty = dirty_outside_memory(&st, &mem_dirs);
        if !dirty.is_empty() {
            let more = if dirty.len() > 4 { format!(" +{} more", dirty.len() - 4) } else { String::new() };
            return format!("this checkout has uncommitted or untracked changes ({}{}); commit them (or ask the user) first", dirty[..dirty.len().min(4)].join(", "), more);
        }
    }
    if alone {
        let t = now();
        let cs = CURRENT_SESSION.lock().unwrap().clone();
        // Comment (decision): a session lent to the current chat is paused while borrowed, so it must not block the borrower's repo ops (pull/merge/branch)
        // Comment (decision): a merge the user had approved was refused for 15 minutes after the other chat had committed, pushed and released its files (2026-12-22): a pull or merge only waits for a chat that holds files (the clean check above covers uncommitted ones), while a branch switch still waits for one that only reads
        let reading_counts = what.starts_with("switching");
        // Comment (decision): owner 2026-12-28 ("the last interaction with agy was wrap it up and that should not have left you with frictions like that"): a chat that had wrapped up still held one committed file, and its claim alone refused a pull on a clean checkout. A pull or merge changes nothing uncommitted (the clean check above), so it waits only for a chat at work now: one whose turn runs, or, where the host marks no end of a turn, one active in the last minutes
        let bringing_in = what.starts_with("pulling") || what.starts_with("merging");
        let idle = |nm: &str, rec: &Value| match crate::engine::r2::deskalert::desk_chat_state(nm) {
            Some((kind, _)) if kind == "done" => true,
            Some((kind, _)) if kind == "working" => false,
            _ => t - rec.get("last_active").and_then(Value::as_f64).unwrap_or(0.0) >= ACTIVE_S as f64,
        };
        let reg = load_json(&sessions_path(), json!({}));
        let mut busy: Vec<(String, String)> = reg.as_object().map_or(Vec::new(), |m| {
            m.iter()
                .filter(|(nm, rec)| {
                    Some(nm.as_str()) != cs.as_deref()
                        && !works_elsewhere(rec, std::path::Path::new("."))
                        && rec.get("lent").filter(|l| truthy(l)).and_then(|l| l.get("to")).and_then(Value::as_str) != cs.as_deref()
                        && !(bringing_in && idle(nm, rec))
                        && (rec.get("scope").map_or(false, truthy) || (reading_counts && t - rec.get("last_active").and_then(Value::as_f64).unwrap_or(0.0) < ACTIVE_S as f64))
                })
                .map(|(nm, rec)| {
                    let held: Vec<&str> = rec.get("scope").and_then(|s| s.get("paths")).and_then(Value::as_array).map_or(Vec::new(), |a| a.iter().filter_map(Value::as_str).collect());
                    let files = match held.len() {
                        0 => "holds no files".to_string(),
                        1 | 2 => format!("holds {}", held.join(", ")),
                        n => format!("holds {} +{} more", held[..2].join(", "), n - 2),
                    };
                    let mins = ((t - rec.get("last_active").and_then(Value::as_f64).unwrap_or(0.0)) / 60.0).max(0.0);
                    let age = if mins < 60.0 { format!("{}m", mins as i64) } else if mins < 2880.0 { format!("{}h", (mins / 60.0) as i64) } else { format!("{}d", (mins / 1440.0) as i64) };
                    (nm.clone(), format!("{nm} {files}, last active {age} ago"))
                })
                .collect()
        });
        busy.sort();
        if !busy.is_empty() {
            let (names, held): (Vec<String>, Vec<String>) = busy.into_iter().unzip();
            return format!("other chats are active in this checkout ({}), and {} would change the files under them ({}); give each branch its own folder with @GIT_WORKTREE add instead", names.join(", "), what, held.join("; "));
        }
    }
    String::new()
}

/// Git does not record where a branch was cut from, so the harness keeps it (shared by all worktrees).
pub fn remember_base(branch: &str, base: Value) {
    let path = os_path_join(&[&gv(&SHARED_DIR), "branches.json"]);
    let mut data = load_json(&path, json!({}));
    if let Some(m) = data.as_object_mut() {
        m.insert(branch.to_string(), base);
    }
    save_json(&path, &data);
}

static BRANCH_OK: LazyLock<Regex> = LazyLock::new(|| rx(r"^[\w.\-/]+$"));

pub fn new_branch_problem(name: &str, policy: &Value) -> String {
    if !BRANCH_OK.is_match(name) || name.starts_with('-') {
        return format!("'{}' is not a usable branch name", name);
    }
    if let Some(pattern) = policy.get("branches").and_then(Value::as_str).filter(|p| !p.is_empty()) {
        let protected = policy.get("protected").and_then(Value::as_array).map_or(false, |a| a.iter().any(|x| x.as_str() == Some(name)));
        // Comment (workaround): re.match anchors only at the start, so the pattern is wrapped as ^(?:...); a pattern the regex crate cannot compile counts as not matching
        if !protected && !Regex::new(&format!("^(?:{})", pattern)).map_or(false, |r| r.is_match(name)) {
            return format!("{} does not match this project's branch pattern {}", name, pattern);
        }
    }
    String::new()
}

/// Account names from 'cmdkey /list' output: Git Credential Manager keeps one entry per account as git:https://<account>@<host>. Reading the name from the target keeps this independent of the Windows display language.
pub fn parse_cmdkey_accounts(text: &str, host: &str) -> Vec<String> {
    let re = rx(&format!(r"(?i)git:https?://([^@/\s]+)@{}\b", regex::escape(host)));
    dedup(re.captures_iter(text).map(|c| c[1].to_string()))
}

pub struct LoginInfo {
    pub url: String,
    pub scheme: Option<String>,
    pub host: String,
}

static URL_RE: LazyLock<Regex> = LazyLock::new(|| rx(r"^(https?)://(?:[^@/]+@)?([^/:]+)"));
static URL_USER: LazyLock<Regex> = LazyLock::new(|| rx(r"^https?://[^@/]+@"));

/// The remote this branch pushes to (its upstream's, else origin) as {url, scheme, host}; scheme is None for SSH and other non-http remotes; None when there is no remote.
pub fn remote_login_info() -> Option<LoginInfo> {
    let (rc, up, _) = upstream_ref();
    let remote = if rc == 0 { up.split('/').next().unwrap_or("").to_string() } else { "origin".to_string() };
    let (rc2, url, _) = run_git(&["remote", "get-url", &remote]);
    if rc2 != 0 || url.trim().is_empty() {
        return None;
    }
    let url = url.trim().to_string();
    let m = URL_RE.captures(&url);
    Some(LoginInfo { scheme: m.as_ref().map(|c| c[1].to_string()), host: m.as_ref().map_or(String::new(), |c| c[2].to_string()), url })
}

pub const GH_SOURCE: &str = "GitHub CLI (gh)";

/// (logins, active) from 'gh auth status --json hosts': only accounts whose state is success count, because that command exits 0 even when a login is broken; garbage gives ([], None).
pub fn parse_gh_accounts(text: &str, host: &str) -> (Vec<String>, Option<String>) {
    let Ok(data) = serde_json::from_str::<Value>(text) else { return (Vec::new(), None) };
    let rows = data.get("hosts").and_then(|h| h.get(host)).and_then(Value::as_array).cloned().unwrap_or_default();
    let ok: Vec<&Value> = rows.iter().filter(|r| r.is_object() && r.get("state").and_then(Value::as_str) == Some("success") && r.get("login").map_or(false, truthy)).collect();
    let login = |r: &Value| r["login"].as_str().map_or_else(|| r["login"].to_string(), String::from);
    (dedup(ok.iter().map(|r| login(r))), ok.iter().find(|r| r.get("active").map_or(false, truthy)).map(|r| login(r)))
}

/// subprocess.run(argv, stdin=DEVNULL, timeout=secs): Ok(None) on timeout (the child is killed), the output captured only when asked.
fn run_timed(argv: &[String], secs: u64, capture: bool) -> std::io::Result<Option<(i32, Vec<u8>, Vec<u8>)>> {
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..]).stdin(Stdio::null());
    if capture {
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    }
    let mut child = cmd.spawn()?;
    let out_h = child.stdout.take().map(|mut s| std::thread::spawn(move || { let mut b = Vec::new(); let _ = s.read_to_end(&mut b); b }));
    let err_h = child.stderr.take().map(|mut s| std::thread::spawn(move || { let mut b = Vec::new(); let _ = s.read_to_end(&mut b); b }));
    let start = Instant::now();
    loop {
        if let Some(st) = child.try_wait()? {
            let o = out_h.map(|h| h.join().unwrap_or_default()).unwrap_or_default();
            let e = err_h.map(|h| h.join().unwrap_or_default()).unwrap_or_default();
            return Ok(Some((st.code().unwrap_or(-1), o, e)));
        }
        if start.elapsed() >= Duration::from_secs(secs) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Run the gh CLI: (exit code, stdout, stderr); 127 when it is not installed or hangs.
pub fn run_gh(args: &[&str]) -> (i32, String, String) {
    // Comment (constraint): on Windows a bare 'gh' finds only gh.exe, so a gh.cmd or gh.bat shim on PATH was taken for no gh at all; shutil.which looks through PATHEXT as the shell does
    let mut argv = vec![which("gh").unwrap_or_else(|| "gh".to_string())];
    argv.extend(args.iter().map(|s| s.to_string()));
    match run_timed(&argv, 20, true) {
        Ok(Some((rc, o, e))) => (rc, String::from_utf8_lossy(&o).into_owned(), String::from_utf8_lossy(&e).into_owned()),
        _ => (127, String::new(), "gh is not available".to_string()),
    }
}

static GH_HELPER: LazyLock<Regex> = LazyLock::new(|| rx(r#"gh(\.exe)?"?\s+auth\s+git-credential"#));

/// After pinning an account that came from gh: switch gh's active account to it and say whether git uses gh as its credential helper. The harness never runs 'gh auth setup-git' itself, since that edits the user's git config.
pub fn gh_after_pin(host: &str, login: &str, source: &str) {
    if source != GH_SOURCE {
        return;
    }
    let (rc, out, err) = run_gh(&["auth", "switch", "--hostname", host, "--user", login]);
    let said = if err.is_empty() { &out } else { &err };
    let last = lines(said.trim()).pop().unwrap_or_else(|| format!("exit code {}", rc));
    print(&format!("  [GH] {}", if rc == 0 { format!("gh's active account for {} is now {}", host, login) } else { format!("gh auth switch failed: {}", last) }));
    let helpers = format!("{}\n{}", run_git(&["config", "--get-all", "credential.helper"]).1, run_git(&["config", "--get-all", &format!("credential.https://{}.helper", host)]).1);
    if !GH_HELPER.is_match(&helpers) {
        print(&format!("  -> git does not use gh as its credential helper here, so https pushes will not use this account yet; set it up once with: gh auth setup-git --hostname {}", host));
    }
}

/// (accounts, source): the signed-in accounts for a host. GitHub is asked through Git Credential Manager ('github list'); failing that, on Windows, the git entries of the credential list.
pub fn known_accounts(host: &str) -> (Vec<String>, String) {
    if host == "github.com" {
        let (rc, out, _) = run_git(&["credential-manager", "github", "list"]);
        if rc == 0 {
            let found: Vec<String> = lines(&out).iter().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
            if !found.is_empty() {
                return (dedup(found), "Git Credential Manager".to_string());
            }
        }
    }
    if cfg!(windows) {
        let (rc, out, _) = run_tool(&["cmdkey", "/list"], None);
        if rc == Some(0) {
            let found = parse_cmdkey_accounts(&out, host);
            if !found.is_empty() {
                return (found, "the Windows credential list".to_string());
            }
        }
    }
    // Comment (decision): the GitHub CLI is the last source, for machines (a headless Linux server, say) that have gh but no Git Credential Manager; it lists only accounts that are signed in and healthy
    if host == "github.com" {
        let (rc, out, _) = run_gh(&["auth", "status", "--hostname", host, "--json", "hosts", "--no-refresh"]);
        if rc == 0 {
            let (found, _active) = parse_gh_accounts(&out, host);
            if !found.is_empty() {
                return (found, GH_SOURCE.to_string());
            }
        }
    }
    (Vec::new(), String::new())
}

/// Before a push or pull the user asked for: when several accounts are signed in for the remote's host and this project has none pinned, ask once (at a terminal, one key) which one it uses and pin it in this clone's git config, so Git Credential Manager never has to show its chooser for this project on this machine. Silent when the remote is not https, the URL names the user, an account is pinned (in any git config), fewer than two accounts exist, or nobody is at a terminal.
pub fn offer_account_pin() {
    let Some(info) = remote_login_info() else { return };
    let Some(scheme) = info.scheme.clone() else { return };
    if URL_USER.is_match(&info.url) {
        return;
    }
    let key = format!("credential.{}://{}.username", scheme, info.host);
    if !run_git(&["config", "--get", &key]).1.trim().is_empty() {
        return;
    }
    let (mut accounts, _) = known_accounts(&info.host);
    if accounts.len() < 2 {
        return;
    }
    loop {
        let shown: Vec<String> = accounts.iter().take(9).cloned().collect();
        let listing = shown.iter().enumerate().map(|(i, a)| format!("    {}. {}", i + 1, a)).collect::<Vec<_>>().join("\n");
        let keys = (1..=shown.len()).map(|i| i.to_string()).collect::<String>() + "ax";
        let pressed = ask_key(&format!("\nSeveral accounts are signed in for {}. Which one does this project use?\n{}\nPress 1-{} (asked once for this project on this machine), A to add another account, X to decide later: ", info.host, listing, shown.len()), &keys, &[]);
        if pressed.as_deref() == Some("a") {
            accounts = add_account(&info.host).0;
            continue;
        }
        if let Some(p) = pressed.filter(|p| !p.is_empty() && p != "x") {
            let pick = &shown[p.parse::<usize>().unwrap_or(1) - 1];
            run_git(&["config", "--local", &key, pick]);
            print(&format!("  [PINNED] {} -> {} (this project on this machine)", info.host, pick));
        }
        return;
    }
}

/// The picker's A key: run Git Credential Manager's own sign-in to add another account (GitHub only), then return the refreshed (accounts, source). The browser page does not say which account it is for, so the user is told to check first.
pub fn add_account(host: &str) -> (Vec<String>, String) {
    if host != "github.com" {
        print("  adding an account from here works for github.com only; sign in with your git host's own tool");
        return known_accounts(host);
    }
    print("  Git Credential Manager will open its sign-in. Before you authorize, make sure the browser is signed in to the account you want to add.");
    let argv: Vec<String> = ["git", "credential-manager", "github", "login"].iter().map(|s| s.to_string()).collect();
    match run_timed(&argv, 600, false) {
        Ok(Some((rc, _, _))) => print(&format!("  sign-in {}", if rc == 0 { "finished".to_string() } else { format!("ended with code {}", rc) })),
        Ok(None) => {
            print("  the sign-in could not run: Command '['git', 'credential-manager', 'github', 'login']' timed out after 600 seconds");
            return known_accounts(host);
        }
        Err(e) => {
            print(&format!("  the sign-in could not run: {}", e));
            return known_accounts(host);
        }
    }
    known_accounts(host)
}

/// Before a push or pull the user asked for: say which account is pinned (and warn if it is no longer signed in), so a sign-in window that opens can be answered with the right one.
pub fn announce_account() {
    let Some(info) = remote_login_info() else { return };
    let Some(scheme) = info.scheme.clone() else { return };
    let pinned = run_git(&["config", "--get", &format!("credential.{}://{}.username", scheme, info.host)]).1.trim().to_string();
    if !pinned.is_empty() {
        let (accounts, source) = known_accounts(&info.host);
        if !accounts.is_empty() && !accounts.iter().any(|a| a.to_lowercase() == pinned.to_lowercase()) {
            print(&format!("  [ACCOUNT WARNING] pinned account {} for {} is no longer signed in ({} has: {}); run @GIT_ACCOUNT to switch or sign {} back in", pinned, info.host, source, accounts.join(", "), pinned));
        } else {
            print(&format!("  [ACCOUNT] signing in to {} as {} (pinned for this project); if a sign-in window opens, authorize {} in the browser", info.host, pinned, pinned));
        }
    }
}

/// account_problem's answer: Python's ("gone", pinned, host, source, accounts) and ("signin", host) tuples.
#[derive(Debug, PartialEq)]
pub enum AccountProblem {
    Gone { pinned: String, host: String, source: String, accounts: Vec<String> },
    Signin { host: String },
}

/// What is wrong with this project's git sign-in (signal git-account, footer GIT ACCOUNT): Gone when the pinned account is no longer signed in, Signin when the automatic fetch could not sign in and no account is pinned, None otherwise; the signed-in accounts are looked up at most once per fetch interval and cached in fetch.json.
pub fn account_problem() -> Option<AccountProblem> {
    if gv(&MODE) != "git" {
        return None;
    }
    let info = remote_login_info()?;
    let scheme = info.scheme.clone()?;
    let pinned = run_git(&["config", "--get", &format!("credential.{}://{}.username", scheme, info.host)]).1.trim().to_string();
    let stamp = os_path_join(&[&gv(&SHARED_DIR), "fetch.json"]);
    if !pinned.is_empty() {
        let setting = std::env::var("LLM_HARNESS_FETCH").unwrap_or_else(|_| "60".into()).trim().to_lowercase();
        if setting == "off" {
            return None;
        }
        let every: f64 = if !setting.is_empty() && setting.chars().all(|c| c.is_ascii_digit()) { setting.parse().unwrap_or(60.0) } else { 60.0 };
        let mut seen = load_json(&stamp, json!({}));
        if !seen.is_object() || !truthy(&seen) {
            seen = json!({});
        }
        let ckey = format!("acct:{}", info.host);
        let cached = seen.get(&ckey).filter(|c| c.is_object()).cloned().unwrap_or(json!({}));
        let (accounts, source): (Vec<String>, String) = if now() - cached.get("t").and_then(Value::as_f64).unwrap_or(0.0) >= every {
            let (a, s) = known_accounts(&info.host);
            seen[ckey.as_str()] = json!({"t": now(), "accounts": a, "source": s});
            save_json(&stamp, &seen);
            (a, s)
        } else {
            (cached.get("accounts").and_then(Value::as_array).map_or(Vec::new(), |a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()), cached.get("source").and_then(Value::as_str).unwrap_or("").to_string())
        };
        if !accounts.is_empty() && !accounts.iter().any(|a| a.to_lowercase() == pinned.to_lowercase()) {
            return Some(AccountProblem::Gone { pinned, host: info.host, source, accounts });
        }
        return None;
    }
    if !load_json(&stamp, json!({})).get("_signin").map_or(false, truthy) {
        return None;
    }
    Some(AccountProblem::Signin { host: info.host })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn parsers_match_python() {
        let cmdkey = "Target: LegacyGeneric:target=git:https://alice@github.com\nTarget: git:https://Bob@GitHub.com\nTarget: git:https://alice@github.com\nTarget: git:https://carol@github.company.com\n";
        let gh = r#"{"hosts": {"github.com": [{"state": "success", "login": "alice", "active": false}, {"state": "error", "login": "bob"}, {"state": "success", "login": "dave", "active": true}, "x"]}}"#;
        let branches = ["feat/x", "-bad", "a b", "release/1.2", "hotfix", "main"];
        let policy = json!({"branches": "(feat|release)/", "protected": ["hotfix"]});
        let input = json!({"c": cmdkey, "g": gh, "b": branches, "p": policy}).to_string();
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let code = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\nd = json.load(sys.stdin)\nprint(json.dumps([h.parse_cmdkey_accounts(d['c'], 'github.com'), h.parse_gh_accounts(d['g'], 'github.com'), h.parse_gh_accounts('nope', 'github.com'), [h.new_branch_problem(b, d['p']) for b in d['b']]]))", root);
        let Ok(mut child) = Command::new("python3").arg("-c").arg(&code).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else { return };
        child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let g = parse_gh_accounts(gh, "github.com");
        let bad = parse_gh_accounts("nope", "github.com");
        let got = json!([parse_cmdkey_accounts(cmdkey, "github.com"), [g.0, g.1], [bad.0, bad.1], branches.iter().map(|b| new_branch_problem(b, &policy)).collect::<Vec<_>>()]);
        assert_eq!(got, want);
    }
}
