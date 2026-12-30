// /llm_harness/rust/crates/harness-core/src/engine/r1/run.rs
//! harness.py L4549-4830 (Stage: Running commands): the git-write guard, stopping a command's process tree, the run banner, the source-write guard and run_command.

use super::consts::*;
use super::execute::{FAIL_KINDS, RUN_FAILED};
use super::footer_more::exit_code;
use super::io::norm_nl;
use super::journal::record_run;
use super::payload::truthy;
use super::pyos::{os_path_join, py_splitlines};
use super::stubs::{agent_mode, agent_run_args, dependency_command, desk_proxy_call, desk_proxy_ready, desk_send_run, docker_run, harness_call, print, ps_quote_problem, run_console_input, run_console_output, sandbox_args, sandbox_network, trusted_sandbox, unwrap_powershell, CURRENT_SESSION};
use crate::engine::common::which;
use regex::{Captures, Regex};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::Ordering;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

// Comment (decision): 'git tag' alone, 'git tag --list' and the other listing forms, and 'git stash list' or 'show' only read; the same words with a name, -d, -a or -f still write, so they stay refused; git's global options (-C <path>, -c <key=value>, --git-dir, --work-tree, --no-pager and the like) and a path to git itself are skipped before the subcommand, since 'git -C . reset --hard' or '/usr/bin/git push' slipped past the guard when it expected the subcommand right after 'git'
// Comment (workaround): regex crate has no lookaround/backreferences; the subcommand is matched plainly and git_write_follow checks what Python's (?!...) / (?=...) after stash, tag, worktree and symbolic-ref checked
static GIT_WRITE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(concat!(
    r#"(?i)(^|[;&|(]\s*)(?:"[^"]*[/\\]|[^\s"';&|()]*[/\\])?git(\.exe)?"?(?:\s+(?:-c\s+(?:"[^"]*"|'[^']*'|\S+)|--(?:git-dir|work-tree|namespace|exec-path|config-env)(?:=|\s+)(?:"[^"]*"|'[^']*'|\S+)|--?[a-z][\w-]*))*\s+"#,
    r"(commit|push|pull|reset|rebase|merge|cherry-pick|revert|checkout|switch|stash|clean|restore|am|apply|tag|branch\s+-[dDmM]|worktree|update-ref|symbolic-ref|filter-branch)\b"
)).unwrap());
static STASH_READ: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s+(?:list|show)\b").unwrap());
static TAG_READ: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*(?:$|[;&|)]|-l\b|--list\b|-n\d*\b|--contains\b|--points-at\b|--merged\b|--no-merged\b|--sort\b)").unwrap());
static WORKTREE_READ: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s+list\b").unwrap());
static SYMREF_WRITE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s+\S+\s+\S").unwrap());
// Comment (decision): regex \b treats '-' as a boundary, so 'merge\b' wrongly blocked read-only merge-base and merge-tree (dry-run object-store trial).
static MERGE_READ: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^-(?:base|tree)\b").unwrap());

fn git_write_follow(c: &Captures, cmd: &str) -> bool {
    let sub = c.get(3).unwrap();
    let rest = &cmd[sub.end()..];
    match sub.as_str().to_lowercase().as_str() {
        "stash" => !STASH_READ.is_match(rest),
        "tag" => !TAG_READ.is_match(rest),
        "worktree" => !WORKTREE_READ.is_match(rest),
        "symbolic-ref" => SYMREF_WRITE.is_match(rest),
        "merge" => !MERGE_READ.is_match(rest),
        _ => true,
    }
}

/// GIT_WRITE_RE.search(cmd): a git command that changes history or the working tree.
pub fn git_write_search(cmd: &str) -> bool {
    git_write_hit(cmd).is_some()
}

/// The first git command in cmd that changes history or the working tree, as written up to its subcommand.
pub fn git_write_hit(cmd: &str) -> Option<String> {
    GIT_WRITE_RE.captures_iter(cmd).find(|c| git_write_follow(c, cmd)).map(|c| {
        let all = c.get(0).unwrap();
        let start = c.get(1).map_or(all.start(), |m| m.end());
        cmd[start..c.get(3).unwrap().end()].trim().to_string()
    })
}

// Comment (decision): PM-133 (2026-12-23): git in a /tmp scratch repository stays refused: the sandbox mounts the project writable at /work in one long-lived container, and a text check cannot prove a command stays in /tmp (-c core.worktree=/work, a 'git config core.worktree' set in an earlier run, or a /tmp symlink to /work all pass one); allowing it needs a run with the project mounted read-only
#[cfg(test)]
mod git_hit_tests {
    use super::*;

    #[test]
    fn a_refused_run_names_the_git_command_it_matched() {
        assert_eq!(git_write_hit("cd /tmp/x && git -c user.name=t commit -m x").as_deref(), Some("git -c user.name=t commit"));
        assert_eq!(git_write_hit("ls; /usr/bin/git push origin").as_deref(), Some("/usr/bin/git push"));
        assert_eq!(git_write_hit("cd /tmp/x && git -c core.worktree=/work checkout -f HEAD").as_deref(), Some("git -c core.worktree=/work checkout"));
        assert_eq!(git_write_hit("git status && git log"), None);
    }
}

/// Stop a command and every process it started.
pub fn kill_tree(proc: &mut Child) {
    if cfg!(windows) {
        let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &proc.id().to_string()]).stdout(Stdio::piped()).stderr(Stdio::piped()).output();
    } else {
        #[cfg(unix)]
        {
            // Comment (workaround): os.killpg from the C runtime, as no allowed crate offers it; the command runs in its own process group (start_new_session)
            extern "C" {
                fn killpg(pgrp: i32, sig: i32) -> i32;
            }
            unsafe {
                killpg(proc.id() as i32, 9);
            }
        }
    }
    let _ = proc.kill();
}

// Comment (decision): a manual chat has no default run limit, since its user can stop a command at the terminal; auto-shell keeps RUN_TIMEOUT because a hung command there would block the host's tool call, and only an explicit --timeout overrides it
/// One-line summary for the === RUN: ... === header: keep short single-line commands intact, and collapse multi-line @RUN_BLOCK commands to their first non-empty line (max 80 chars) + (+N lines) so output never echoes the whole script.
pub fn _run_banner(cmd: &str) -> String {
    let joined = cmd.replace('\r', "");
    let lines: Vec<String> = py_splitlines(&joined).iter().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    let Some(first) = lines.first() else { return String::new() };
    let mut head = first.clone();
    let n = head.chars().count();
    if lines.len() == 1 {
        return if n <= 120 { head } else { format!("{}...", head.chars().take(117).collect::<String>()) };
    }
    if n > 80 {
        head = format!("{}...", head.chars().take(77).collect::<String>());
    }
    format!("{} (+{} lines)", head, lines.len() - 1)
}

/// Header line for one @RUN / @RUN_BLOCK; sandbox runs name POSIX `sh` so bash-only syntax is not assumed.
pub fn run_header(cmd: &str, in_sandbox: bool) -> String {
    let b = _run_banner(cmd);
    if in_sandbox {
        format!("=== RUN: {} [sandbox sh] ===", b)
    } else {
        format!("=== RUN: {} ===", b)
    }
}

/// Strip single-quoted segments (and optionally double-quoted segments) to spaces, preserving newlines, so bash-only syntax detection ignores quoted literals.
fn strip_shell_quotes(cmd: &str, strip_double: bool) -> String {
    let mut out = String::with_capacity(cmd.len());
    let mut chars = cmd.chars().peekable();
    let (mut in_sq, mut in_dq) = (false, false);
    while let Some(c) = chars.next() {
        if in_sq {
            if c == '\'' {
                in_sq = false;
            }
            out.push(if c == '\n' { '\n' } else { ' ' });
            continue;
        }
        if in_dq {
            if c == '\\' {
                if let Some(n) = chars.next() {
                    if strip_double {
                        out.push(if n == '\n' { '\n' } else { ' ' });
                    } else {
                        out.push('\\');
                        out.push(n);
                    }
                }
                continue;
            }
            if c == '"' {
                in_dq = false;
                out.push(if strip_double { ' ' } else { c });
                continue;
            }
            out.push(if strip_double { if c == '\n' { '\n' } else { ' ' } } else { c });
            continue;
        }
        match c {
            '\'' => {
                in_sq = true;
                out.push(' ');
            }
            '"' => {
                in_dq = true;
                out.push(if strip_double { ' ' } else { c });
            }
            '\\' => {
                if let Some(n) = chars.next() {
                    out.push(c);
                    out.push(n);
                }
            }
            _ => out.push(c),
        }
    }
    out
}

static BASH_PIPESTATUS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\$\{?PIPESTATUS\b").unwrap());
static BASH_ARRAY_EXP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\$\{#?[A-Za-z_][A-Za-z0-9_]*\[").unwrap());
static BASH_PIPEFAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)(?:^|[;&|(])\s*set\s+(?:-[A-Za-z0-9]+\s+)*-[A-Za-z]*o\s+pipefail\b").unwrap());
static BASH_DOUBLE_BRACKET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)(?:^|[;&|(!]|\b(?:if|elif|while|until|then|do|else)\b)\s*\[\[\s").unwrap());
static BASH_HERESTRING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<<<").unwrap());
static BASH_PROCSUB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|[\s;|&(])[<>]\(").unwrap());
static BASH_BUILTIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)(?:^|[;&|(])\s*(source|shopt|declare)\s").unwrap());

/// First bash-only syntax form found in `cmd` that fails under POSIX `sh`, or None.
// Comment (decision): 2026-12-30 (docs/backlog.md): sandbox @RUN_BLOCK runs under sh, so '${PIPESTATUS[0]}' failed with 'Bad substitution' after a 150 s build; naming sh in the header and warning before the run catches bashisms up front without blocking valid commands or changing sandbox.rs
pub fn sandbox_bashism_hit(cmd: &str) -> Option<&'static str> {
    let no_sq = strip_shell_quotes(cmd, false);
    if BASH_PIPESTATUS.is_match(&no_sq) {
        return Some("PIPESTATUS");
    }
    if BASH_ARRAY_EXP.is_match(&no_sq) {
        return Some("${var[...]}");
    }
    let unquoted = strip_shell_quotes(cmd, true);
    if BASH_PIPEFAIL.is_match(&unquoted) {
        return Some("set -o pipefail");
    }
    if BASH_DOUBLE_BRACKET.is_match(&unquoted) {
        return Some("[[ ... ]]");
    }
    if BASH_HERESTRING.is_match(&unquoted) {
        return Some("<<<");
    }
    if BASH_PROCSUB.is_match(&unquoted) {
        return Some("<(...) / >(...)");
    }
    if let Some(c) = BASH_BUILTIN.captures(&unquoted) {
        return match c.get(1).map(|m| m.as_str()) {
            Some("source") => Some("source"),
            Some("shopt") => Some("shopt"),
            Some("declare") => Some("declare"),
            _ => None,
        };
    }
    None
}

pub const RUN_WRITE_EXT: &str = r"\.(?:cs|py|pyi|ts|tsx|js|jsx|mjs|cjs|vue|svelte|go|rs|java|kt|kts|cpp|cc|cxx|c|h|hpp|swift|dart|php|rb|lua|sh|ps1|gd|html|htm|css|scss|sql)";

// Comment (workaround): regex crate has no lookaround/backreferences; was r"[\"']?([^\s\"'<>|;&()]+" + RUN_WRITE_EXT + r")[\"']?(?![\w.])": the character after is matched as (?:$|[^\w.]) and the search goes on from before it
fn path_pat() -> String {
    format!(r#"["']?([^\s"'<>|;&()]+{})(?P<q>["']?)(?:$|[^\w.])"#, RUN_WRITE_EXT)
}

fn lit_pat() -> String {
    format!(r#"[rRbBfF]{{0,2}}["']([^"'\n]+{})["']"#, RUN_WRITE_EXT)
}

static REDIRECT: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r">{{1,2}}\s*{}", path_pat())).unwrap());
static NOT_BEFORE_REDIRECT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[<>=&\d-]$").unwrap());
static OPEN_W: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r#"\bopen\(\s*{}\s*,\s*(?:mode\s*=\s*)?[rRbBfF]{{0,2}}["'][^"']*[wax]"#, lit_pat())).unwrap());
static PATH_W: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"\bPath\(\s*{}\s*\)\s*\.write_(?:text|bytes)\(", lit_pat())).unwrap());
static PS_W: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"(?i)\b(?:Set-Content|Add-Content|Out-File)\b[^|;\n]*?\s(?:-(?:Literal)?Path\s+|-FilePath\s+)?{}", path_pat())).unwrap());
static SED_W: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r#"\bsed\s+(?:-\w*\s+)*-i\S*\s+(?:'[^']*'|"[^"]*"|\S+)\s+{}"#, path_pat())).unwrap());
static TEE_W: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"\btee\s+(?:-a\s+)?{}", path_pat())).unwrap());
static TEMP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:/tmp/|/var/tmp/|\$env:te?mp|%te?mp%|\$\{?tmpdir)").unwrap());

/// re.findall for a pattern built on path_pat(): each match's path, the search going on right after the path and its closing quote, as Python's lookahead consumes nothing; with guard_before, a match whose preceding character is one of [<>=&\d-] is skipped (Python's (?<![<>=&\d-])).
fn find_paths(rx: &Regex, cmd: &str, guard_before: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = 0;
    while at <= cmd.len() {
        let Some(c) = rx.captures_at(cmd, at) else { break };
        let m0 = c.get(0).unwrap();
        if guard_before {
            if let Some(prev) = cmd[..m0.start()].chars().next_back() {
                if NOT_BEFORE_REDIRECT.is_match(&prev.to_string()) {
                    at = m0.start() + cmd[m0.start()..].chars().next().map_or(1, char::len_utf8);
                    continue;
                }
            }
        }
        let p = c.get(1).unwrap();
        out.push(p.as_str().to_string());
        at = c.name("q").map_or(p.end(), |q| q.end()).max(m0.start() + 1);
    }
    out
}

/// Source files a @RUN command writes by itself (a shell redirect, an inline open(..., 'w') or Path(...).write_text, Set-Content, Add-Content or Out-File, sed -i, tee), leaving out temp folders.
pub fn run_source_writes(cmd: &str) -> Vec<String> {
    // Comment (decision): a chat patched and created a Unity project's C# files through python -c inside @RUN_BLOCK (2026-12-18), so nothing was journaled, scoped or undoable and a long block hit Windows' command-line limit; [L1-Script] forbade it only in words
    let mut hits = find_paths(&REDIRECT, cmd, true);
    hits.extend(OPEN_W.captures_iter(cmd).map(|c| c[1].to_string()));
    hits.extend(PATH_W.captures_iter(cmd).map(|c| c[1].to_string()));
    hits.extend(find_paths(&PS_W, cmd, false));
    hits.extend(find_paths(&SED_W, cmd, false));
    hits.extend(find_paths(&TEE_W, cmd, false));
    hits.into_iter().filter(|h| !TEMP.is_match(h)).collect::<BTreeSet<_>>().into_iter().collect()
}

/// What run_command returns when it ran something: the exit code, or "TIMEOUT".
#[derive(Debug, Clone, PartialEq)]
pub enum RunCode {
    Exit(i32),
    Timeout,
}

impl RunCode {
    pub fn shown(&self) -> String {
        match self {
            RunCode::Exit(c) => c.to_string(),
            RunCode::Timeout => "TIMEOUT".into(),
        }
    }
}

/// Whether a sandbox run's exit is the sandbox's own `timeout` stopping it: code 124 once its limit has passed. A command that exits 124 by itself before the limit keeps its code.
// Comment (decision): owner 2026-12-29 (round two): a trusted chat's @RUN is limited inside the container by 'timeout <s> sh -c', which exits 124, so a run cut at its limit read as 'exited with code 124' and never as cut off
pub fn sandbox_cut(code: i32, elapsed: f64, limit: f64) -> bool {
    code == 124 && elapsed + 0.5 >= limit
}

/// Set when a @RUN of this script was stopped at its time limit; the script then exits with RUN_CUT_EXIT.
pub static RUN_CUT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The script's exit code when a run was cut off: 124, as the timeout command gives.
pub const RUN_CUT_EXIT: i32 = 124;

/// The line that ends the output of a run stopped at its limit, saying it was cut off and after how many seconds.
pub fn cut_off_line(limit: u64) -> String {
    format!("  [CUT OFF] this run was stopped at its {limit}s limit and has failed; what it printed before is above")
}

/// The installed program as a ready command in the user's shell: bin/llm_harness beside the install, called with --engine.
// Comment (decision): harness.py is frozen and archived (N035, backlog 2026-12-29), so a ready command names the installed program, as @SPLIT's first script does
pub fn installed_call() -> String {
    let exe = crate::engine::r2::delegate::program_path(&crate::engine::r2::delegate::installed_harness());
    if cfg!(windows) { format!("& '{}' --engine", exe.replace('/', "\\")) } else { format!("'{}' --engine", exe) }
}

static NESTED_SH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\b(?:ba|da|z)?sh\s+-c\s+"[^"]*\$"#).unwrap());
static USER_FLAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)harness\.py\b.*--(grant|revoke|release|unbrake|merge|check|link|steward|step|work-mode|session-role|git-holder|session-name|swarm-hosts|peer|auto|agent-allow|inspect|trust|rules|confirm-verdict|pick)\b").unwrap());
#[cfg(test)]
mod run_limit_tests {
    use super::*;

    #[test]
    fn a_sandbox_exit_124_is_a_cut_only_at_the_limit() {
        assert!(sandbox_cut(124, 2.0, 2.0));
        assert!(sandbox_cut(124, 1.7, 2.0));
        assert!(!sandbox_cut(124, 0.2, 2.0), "a command that exits 124 by itself early keeps its code");
        assert!(!sandbox_cut(3, 9.0, 2.0), "a command failing with its own code keeps it");
        assert!(!sandbox_cut(0, 9.0, 2.0));
    }

    #[test]
    fn the_cut_off_line_says_it_failed_and_after_how_long() {
        let l = cut_off_line(2);
        assert!(l.contains("[CUT OFF]") && l.contains("2s") && l.contains("failed"), "{l}");
    }

    #[test]
    fn the_ready_command_names_the_installed_program() {
        let c = installed_call();
        assert!(c.contains("llm_harness") && c.ends_with("--engine") && !c.contains("harness.py"), "{c}");
    }
}

#[cfg(test)]
mod git_holder_flag_tests {
    #[test]
    fn a_chat_cannot_run_git_holder_itself() {
        // Comment: leader PM-403: who holds the project's git duty is the owner's choice (N058), so the command is the user's own, like --session-role
        assert!(super::USER_FLAGS.is_match("python harness.py --workspace D:/p --git-holder dev-1"));
        assert!(super::USER_FLAGS.is_match("python harness.py --session-role dev-1 developer"));
        assert!(!super::USER_FLAGS.is_match("python harness.py --workspace D:/p --list"));
    }
}

static OFFLINE_CRATES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"no matching package named|attempting to make an HTTP request, but --offline was specified|failed to download .* offline").unwrap());

fn last_chars(s: &str, n: usize) -> String {
    let c: Vec<char> = s.chars().collect();
    c[c.len().saturating_sub(n)..].iter().collect()
}

fn wait_for(proc: &mut Child, timeout: Option<u64>) -> Option<ExitStatus> {
    let start = Instant::now();
    loop {
        if let Ok(Some(st)) = proc.try_wait() {
            return Some(st);
        }
        if timeout.map_or(false, |t| start.elapsed() >= Duration::from_secs(t)) {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

static SSH_LOGIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)(?:^|[\s;&|"'\\/])(?:ssh|scp|sftp)(?:\.exe)?(?:["'\s]|$)"#).unwrap());
/// sshd's usual LoginGraceTime.
const LOGIN_LIMIT: Duration = Duration::from_secs(120);

/// Tell the user at the console that an ssh login has probably run out, once it has been silent for the server's usual limit.
// Comment (constraint): ssh reads the password from the console and notices a closed connection only after Enter, so a prompt the server gave up on after 2 minutes stood for 36 (owner, 2026-12-28); ssh prints its prompt past our pipes, so empty streams mean the login, or a remote command that prints nothing
fn late_login_notice(limit: Duration, ended: &std::sync::atomic::AtomicBool, silent: &dyn Fn() -> bool, say: &mut dyn FnMut(&str)) {
    let start = Instant::now();
    while start.elapsed() < limit {
        std::thread::sleep(Duration::from_millis(100).min(limit));
        if ended.load(Ordering::SeqCst) || !silent() {
            return;
        }
    }
    say("\r\n  [LOGIN] nothing came back for 2 minutes: if the password was not entered yet, the server has probably closed this login. Press Enter, then r for a new prompt. If you did enter it, the command is just still working.\r\n");
}

#[cfg(test)]
mod login_tests {
    use super::*;

    #[test]
    fn a_silent_ssh_login_is_told_its_time_is_up_and_nothing_else_is() {
        let said = |ended: bool, silent: bool| {
            let mut got = String::new();
            late_login_notice(Duration::from_millis(30), &std::sync::atomic::AtomicBool::new(ended), &|| silent, &mut |l| got.push_str(l));
            got
        };
        assert!(said(false, true).contains("then r for a new prompt"));
        assert_eq!(said(true, true), "", "the run ended in time");
        assert_eq!(said(false, false), "", "the command printed something, so the login went through");
        for c in ["ssh -t pi@10.0.0.5 sudo ls", "C:\\Windows\\ssh.exe pi@host", "cd x; scp a b:c"] {
            assert!(SSH_LOGIN.is_match(c), "{c}");
        }
        for c in ["cat ~/.ssh/config", "sudo ls", "cargo build"] {
            assert!(!SSH_LOGIN.is_match(c), "{c}");
        }
    }
}

/// One stream of a console run, read in 4 KiB chunks into buf and mirrored live to the console; done says when the stream closed.
fn drain_stream<R: Read + Send + 'static>(stream: Option<R>, buf: Arc<Mutex<Vec<u8>>>, mirror: Option<Arc<Mutex<std::fs::File>>>) -> std::sync::mpsc::Receiver<()> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        if let Some(mut s) = stream {
            let mut chunk = [0u8; 4096];
            loop {
                match s.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        buf.lock().unwrap().extend_from_slice(&chunk[..n]);
                        if let Some(m) = &mirror {
                            let mut f = m.lock().unwrap();
                            let _ = f.write_all(String::from_utf8_lossy(&chunk[..n]).as_bytes());
                            let _ = f.flush();
                        }
                    }
                }
            }
        }
        let _ = tx.send(());
    });
    rx
}

/// Run one shell command in the workspace with no stdin; print head and tail of its combined output, exit code and time.
pub fn run_command(cmd: &str, timeout: Option<u64>, shell: &str, explicit: bool) -> Option<RunCode> {
    // Comment (decision): trust (--trust) never widens @RUN on this machine: a command run outside a sandbox has the user's full rights, so a trusted chat runs either inside the Docker sandbox the user started with its trust, or only the allowlist; a sandbox that cannot run refuses, never falls back to this machine
    let sandbox = if agent_mode() { trusted_sandbox().filter(truthy) } else { None };
    print(&format!("\n{}", run_header(cmd, sandbox.is_some())));
    let _place = super::footer_more::hang_place(format!("@RUN {}", _run_banner(cmd)));
    // Comment (workaround): @RUN already runs through a shell, so a nested sh -c "...; e=$?; ...; exit $e" had $? and $e expanded by the outer shell before the inner one ran: e became 0 and exit took the last command's status, which let a failing test pass and its commit land
    if NESTED_SH.is_match(cmd) {
        print("  [QUOTING] this command already runs through a shell, so the $ inside the double-quoted sh -c \"...\" is expanded by that outer shell first ($? and variables set inside become 0 or empty, so an exit $e exits with the wrong status): drop the sh -c wrapper, or put its command in single quotes");
    }
    // Comment (decision): PM-133 (2026-12-23): a refused @RUN named no command and the script still ended as passed, so a commit after it landed and the chat guessed which line was meant; the refusal names what it matched and fails the run
    if let Some(hit) = git_write_hit(cmd) {
        print(&format!("  [REFUSED] '{hit}': git commands that change history or the working tree go through @GIT_COMMIT / @GIT_FOLD, and publishing goes through @GIT_PUSH; nothing was run, also not in a scratch repository under /tmp (the project is writable from there)"));
        RUN_FAILED.store(true, Ordering::SeqCst);
        return None;
    }
    // Comment (decision): 2026-12-27: builds went on under the LOW DISK SPACE line until Docker lost its data disk; an auto-shell run is refused, while at the user's own terminal (@DESK --run, a manual chat) it is only said, since they can judge it
    if let Some(why) = crate::engine::r3::extras::build_refusal(cmd, &crate::engine::r3::extras::drives_free(), &std::env::current_dir().unwrap_or_default()) {
        if agent_mode() {
            print(&format!("  [REFUSED] no build starts now: {why}. Nothing was run -> free space first (look into a folder before clearing it), or, when it must run anyway, '@DESK --run <command>' lets the user decide."));
            RUN_FAILED.store(true, Ordering::SeqCst);
            return None;
        }
        print(&format!("  [LOW DISK SPACE] {why}."));
    }
    let wrote = run_source_writes(cmd);
    if !wrote.is_empty() {
        print(&format!("  [REFUSED] this @RUN writes source files itself ({}), which no journal, undo, scope or tree covers; nothing was run -> change them with @FILE /<path> and @HUNK, or @NEW_FILE /<path>; a file in a folder outside this workspace: open that folder as its own workspace (@WORKSPACE <its path>), or have the user attach it with '@ATTACH <name> normal <path>' and edit <name>::/<path> the same way; output a run needs goes to a temp folder (/tmp, $env:TEMP)", wrote.iter().take(5).cloned().collect::<Vec<_>>().join(", ")));
        RUN_FAILED.store(true, Ordering::SeqCst);
        return None;
    }
    // Comment (workaround): a desk run of ssh -t host "... \$(basename \$f) ..." ran basename in PowerShell on the owner's computer, sent the remote shell a broken loop and still built for 7 minutes (2026-12-14)
    // Comment (constraint): only a run that really goes through PowerShell mangles \$; this project's runs go through Git Bash (shell bash), where \$ is right, and a chat's own @RUN runs in the sandbox's sh or with no shell (2026-12-14)
    let mut run_extra: Vec<(String, String)> = Vec::new();
    let ps_bad = if cfg!(windows) && !agent_mode() && (shell == "powershell" || run_bash().is_none()) { ps_quote_problem(cmd) } else { None };
    if let Some(b) = ps_bad.filter(|b| !b.is_empty()) {
        print(&format!("  [REFUSED] {}", b));
        RUN_FAILED.store(true, Ordering::SeqCst);
        return None;
    }
    if USER_FLAGS.is_match(cmd) {
        print("  [REFUSED] --grant, --revoke, --release, --unbrake, --merge, --check, --link, --steward, --pace, --step, --session-role, --git-holder, --session-name, --peer, --auto, --agent-allow, --inspect, --trust, --rules and --confirm-verdict are the user's own commands, typed in their terminal; a script never runs them, never inside @RUN; use in-script @PEER instead of --peer.");
        RUN_FAILED.store(true, Ordering::SeqCst);
        return None;
    }
    if sandbox.is_some() {
        if let Some(hit) = sandbox_bashism_hit(cmd) {
            print(&format!("  [SHELL] sandbox @RUN runs under POSIX sh, not bash (found '{}'): bash-only syntax fails in sh (e.g. 'Bad substitution'); rewrite for POSIX sh or wrap in 'bash -c ...' when bash is installed", hit));
        }
    }
    let mut online = false;
    let cs = CURRENT_SESSION.lock().unwrap().clone();
    if sandbox.is_some() && desk_proxy_ready(cs.as_deref()) {
        // Comment (decision): inside Antigravity's Windows sandbox, docker cannot reach Docker Desktop (2026-12-16); proxy the sandbox_run strictly into the container via the live outside-sandbox desk tab
        let t0 = Instant::now();
        let Some(res) = desk_proxy_call(cs.as_deref(), &json!({"kind": "sandbox_run", "cmd": cmd, "timeout": timeout}), (timeout.unwrap_or(0) + 60) as f64) else {
            print("  [REFUSED] trusted desk proxy timed out waiting for the live desk tab to run this sandbox command.");
            return None;
        };
        if !res.get("ok").map_or(false, truthy) {
            let err = res.get("err").filter(|e| truthy(e)).map_or_else(|| "desk proxy refused".to_string(), |e| e.as_str().map_or_else(|| e.to_string(), String::from));
            print(&format!("  [REFUSED] this trusted chat's @RUN runs only inside its sandbox, and {}, so nothing was run; it waits for the user (start Docker Desktop, or switch trust on again).", err));
            return None;
        }
        let out = res.get("out").and_then(Value::as_str).unwrap_or("").replace("\r\n", "\n");
        for ln in py_splitlines(&out) {
            print(&format!("  {}", ln));
        }
        let rc = res.get("rc").map_or(0, |r| r.as_i64().or_else(|| r.as_str().and_then(|s| s.trim().parse().ok())).unwrap_or(0)) as i32;
        let limit = timeout.filter(|t| *t != 0).unwrap_or(3600);
        if sandbox_cut(rc, t0.elapsed().as_secs_f64(), limit as f64) {
            print(&format!("  [exit TIMEOUT | {:.1}s]", t0.elapsed().as_secs_f64()));
            print(&cut_off_line(limit));
            RUN_CUT.store(true, Ordering::SeqCst);
            record_run(cmd, None);
            RUN_FAILED.store(true, Ordering::SeqCst);
            FAIL_KINDS.lock().unwrap().insert("code".into());
            return Some(RunCode::Timeout);
        }
        print(&format!("  [exit {} | {:.1}s]", rc, t0.elapsed().as_secs_f64()));
        crate::engine::r2::deviceline::print_device_notes(&out, rc != 0);
        record_run(cmd, Some(rc));
        if rc != 0 {
            RUN_FAILED.store(true, Ordering::SeqCst);
            FAIL_KINDS.lock().unwrap().insert("code".into());
            print(&format!("  -> exited with code {}: judge it from the output above (some tools use non-zero codes for 'nothing found').", rc));
        }
        return Some(RunCode::Exit(rc));
    }
    let mut cmd = cmd.to_string();
    let mut ps_tmp: Option<std::path::PathBuf> = None;
    let args: Vec<String> = if let Some(sb) = &sandbox {
        let (a, why) = sandbox_args(sb, &cmd, timeout.map(|t| t as f64));
        let Some(a) = a else {
            print(&format!("  [REFUSED] this trusted chat's @RUN runs only inside its sandbox, and {}, so nothing was run; it waits for the user (start Docker Desktop, or switch trust on again).", why));
            return None;
        };
        if dependency_command(&cmd) {
            let (on, why) = sandbox_network(sb, true);
            online = on;
            print(&if online { "  (dependency install: the sandbox has the network for this command only)".to_string() } else { format!("  (dependency install, but the sandbox could not join the network ({}), so it runs offline; a sandbox started before network installs existed needs trust switched off and on again)", last_chars(&why, 200)) });
        }
        a
    } else if agent_mode() {
        // Comment (decision): host permissions are not a sandbox, so in agent mode the harness itself is the gate: only an allowlisted program, named without a path, with arguments matching its pattern in full, run directly with no shell (so no operators, no cd, no second command)
        let (a, why) = agent_run_args(&cmd);
        let Some(a) = a else {
            print(&format!("  [REFUSED] auto-shell runs only commands on this project's allowlist, as a program and its arguments with no shell: {}. Nothing was run.", why));
            if desk_send_run(&cmd) {
                return None;
            }
            let toks: Vec<&str> = cmd.split_whitespace().collect();
            let cwd = std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            print(&format!("  -> to allow it here, hand the user the ready command: {} --workspace '{}' --agent-allow {}{} ; for a one-off command, hand them a harness script with this @RUN instead (it runs at their terminal, without this restriction), never the bare command", installed_call(), cwd, toks.first().copied().unwrap_or("<program>"), if toks.len() > 1 { format!(" \"{} *\"", toks[1]) } else { String::new() }));
            return None;
        };
        a
    } else if shell != "powershell" && run_bash().is_some() {
        let (a, extra) = bash_run_args(&cmd);
        run_extra = extra;
        a
    } else {
        if shell != "powershell" {
            print("  (no Git Bash on this machine, and WSL's bash would not find its Windows programs by their usual names: this runs in PowerShell)");
        }
        let prefix = "$OutputEncoding = [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); ";
        // Comment (decision): this @RUN already runs in PowerShell, so a nested 'powershell -Command "..."' had its $_ and $i filled in (empty) by the outer PowerShell's double quotes before the inner one saw them (R-575, 2026-12-06); the quoted text runs directly instead
        if let Some(inner) = unwrap_powershell(&cmd) {
            print("  (ran the -Command text directly: this @RUN already runs in PowerShell, whose double quotes would have emptied its $ words)");
            cmd = inner;
        }
        // Comment (workaround): Windows PowerShell 5.1 rejects top-level && and || (seen on @DESK --run, 2026-12-21); prefer pwsh when present for chained commands, and otherwise rewrite top-level unquoted && / || into PowerShell 5.1 status checks.
        let chained = has_unquoted_chain_op(&cmd);
        let ps = if chained {
            which("pwsh").or_else(|| which("powershell")).unwrap_or_else(|| "powershell".into())
        } else {
            which("powershell").or_else(|| which("pwsh")).unwrap_or_else(|| "powershell".into())
        };
        let is_pwsh = std::path::Path::new(&ps)
            .file_stem()
            .map_or(false, |s| s.to_string_lossy().eq_ignore_ascii_case("pwsh"));
        let body = if chained && !is_pwsh { ps5_chain_rewrite(&cmd) } else { cmd.clone() };
        // Comment (constraint): long or multiline @RUN_BLOCK commands passed via PowerShell -Command can exceed Windows' command-line limit (WinError 206, backlog 2026-12-19); run them from a temp UTF-8-BOM .ps1 file instead
        if should_use_ps_script_file(&body, prefix.len()) {
            let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
            let ps_path = std::env::temp_dir().join(format!("llm_harness_run_{}_{}.ps1", std::process::id(), nonce));
            match std::fs::write(&ps_path, build_ps_script_bytes(prefix, &body)) {
                Ok(()) => {
                    ps_tmp = Some(ps_path.clone());
                    vec![ps, "-NoProfile".into(), "-NonInteractive".into(), "-ExecutionPolicy".into(), "Bypass".into(), "-File".into(), ps_path.to_string_lossy().into_owned()]
                }
                Err(_) => vec![ps, "-NoProfile".into(), "-NonInteractive".into(), "-Command".into(), format!("{}{}", prefix, body)],
            }
        } else {
            vec![ps, "-NoProfile".into(), "-NonInteractive".into(), "-Command".into(), format!("{}{}", prefix, body)]
        }
    };
    let _sb_busy = sandbox.as_ref().map(|sb| {
        crate::engine::r3::sandbox::SandboxBusyGuard::enter(sb.get("container").and_then(Value::as_str).unwrap_or(""), &cmd)
    });
    let start = Instant::now();
    // Comment (order): in the sandbox, 'timeout' inside the container stops the command and its children at the limit; the docker client outside waits a little longer, since killing only the client would leave the command running in the container
    let outer_wait = if sandbox.is_some() { timeout.map(|t| t + 15) } else { timeout };
    // Comment (constraint): a Python child writing to a pipe uses the Windows code page (cp1252), which cannot print Vietnamese or other non-Latin text, while this output is read as UTF-8; say so to Python children (only the standard streams; open() defaults are left alone)
    // Comment (decision): a chat's ssh restart of a service on the owner's board, run from the desk, failed with 'stdin is not a terminal' and three empty passwords (2026-12-10), and redirecting stderr directly to CONOUT$ lost all ssh/remote stderr output from the chat's footer (2026-12-11): console runs read CONIN$ and tee stderr live to CONOUT$ (so password prompts show immediately) while capturing both stdout and stderr for the chat
    let console = std::env::var("LLM_HARNESS_CONSOLE_RUN").ok().as_deref() == Some("1");
    let cin = if console { run_console_input() } else { None };
    let cout = if console { run_console_output() } else { None };
    let mut env = run_env();
    env.extend(run_extra);
    let mut c = Command::new(&args[0]);
    c.args(&args[1..]).env_clear().envs(env).stdin(cin.map_or_else(Stdio::null, Stdio::from));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    let failed = |e: std::io::Error| {
        if let Some(p) = ps_tmp.as_ref() {
            let _ = std::fs::remove_file(p);
        }
        print(&format!("  [FAILED] could not start the shell: {}", e));
    };
    let (code, raw): (RunCode, Vec<u8>) = if console {
        c.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut proc = match c.spawn() {
            Ok(p) => p,
            Err(e) => return { failed(e); None },
        };
        // Comment (decision): ssh -t forwards remote PTY prompts like '[sudo] password for ...:' over stdout, not stderr (2026-12-11); mirroring stdout live to CONOUT$ shows them immediately instead of hanging silently while desk_tui appears frozen
        let mirror = cout.map(|f| Arc::new(Mutex::new(f)));
        let (ob, eb) = (Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(Vec::new())));
        let ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
        if let (Some(m), true) = (mirror.clone(), SSH_LOGIN.is_match(&cmd)) {
            let (o, e, d) = (ob.clone(), eb.clone(), ended.clone());
            std::thread::spawn(move || late_login_notice(LOGIN_LIMIT, &d, &|| o.lock().unwrap().is_empty() && e.lock().unwrap().is_empty(), &mut |l| {
                let _ = m.lock().unwrap().write_all(l.as_bytes());
            }));
        }
        let t_out = drain_stream(proc.stdout.take(), ob.clone(), mirror.clone());
        let t_err = drain_stream(proc.stderr.take(), eb.clone(), mirror);
        let code = match wait_for(&mut proc, outer_wait) {
            Some(st) => RunCode::Exit(exit_code(st)),
            None => {
                kill_tree(&mut proc);
                wait_for(&mut proc, Some(5));
                RunCode::Timeout
            }
        };
        ended.store(true, Ordering::SeqCst);
        let _ = t_out.recv_timeout(Duration::from_secs(2));
        let _ = t_err.recv_timeout(Duration::from_secs(2));
        let (raw_out, raw_err) = (ob.lock().unwrap().clone(), eb.lock().unwrap().clone());
        let raw = if raw_err.is_empty() { raw_out } else { [raw_out.clone(), if raw_out.is_empty() || raw_out.ends_with(b"\n") { vec![] } else { b"\n".to_vec() }, raw_err].concat() };
        (code, raw)
    } else {
        // Comment (workaround): stdout and stderr share one temporary file, as Python's stderr=STDOUT shares one pipe, since std::process cannot join the two streams
        let tmp = std::env::temp_dir().join(format!("llm_harness_run_{}_{}.out", std::process::id(), start.elapsed().as_nanos() ^ std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos())));
        let file = match std::fs::File::create(&tmp).and_then(|f| f.try_clone().map(|g| (f, g))) {
            Ok(p) => p,
            Err(e) => return { failed(e); None },
        };
        c.stdout(file.0).stderr(file.1);
        let mut proc = match c.spawn() {
            Ok(p) => p,
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return { failed(e); None };
            }
        };
        let code = match wait_for(&mut proc, outer_wait) {
            Some(st) => RunCode::Exit(exit_code(st)),
            None => {
                kill_tree(&mut proc);
                wait_for(&mut proc, Some(5));
                RunCode::Timeout
            }
        };
        drop(c);
        let raw = std::fs::read(&tmp).unwrap_or_default();
        let _ = std::fs::remove_file(&tmp);
        (code, raw)
    };
    if let Some(p) = ps_tmp.take() {
        let _ = std::fs::remove_file(p);
    }
    if online {
        let sb = sandbox.as_ref().unwrap();
        let (left, why) = sandbox_network(sb, false);
        if !left {
            let container = sb.get("container").and_then(Value::as_str).unwrap_or("").to_string();
            docker_run(&["rm", "-f", &container], 60.0);
            print(&format!("  [SANDBOX REMOVED] the container could not leave the network after the install ({}), so it was removed; @RUN waits until the user switches trust on again", last_chars(&why, 200)));
        }
    }
    let out = String::from_utf8_lossy(&raw).into_owned();
    let mut lines: Vec<String> = if out.trim().is_empty() { Vec::new() } else { norm_nl(&out).trim_end_matches('\n').split('\n').map(String::from).collect() };
    let all = lines.len();
    lines.retain(|l| !EOL_WARNING.is_match(l));
    if lines.len() < all {
        lines.push(format!("({} git line-ending warning(s) left out)", all - lines.len()));
    }
    let shown: Vec<String> = if lines.len() > RUN_HEAD + RUN_TAIL {
        let mut s = lines[..RUN_HEAD].to_vec();
        s.push(format!("  ... {} lines omitted (to read them, send the command again with its output in a project file and @PROBE that file) ...", lines.len() - RUN_HEAD - RUN_TAIL));
        s.extend_from_slice(&lines[lines.len() - RUN_TAIL..]);
        s
    } else {
        lines
    };
    // Comment (decision): a line cut at 400 characters lost its end with no sign (seen 2026-12-13: a backlog line read with sed looked whole), so a cut line says how much it lost
    for l in &shown {
        let n = l.chars().count();
        print(&format!("  {}{}", l.chars().take(400).collect::<String>(), if n > 400 { format!(" ...[{} more characters on this line; @PROBE the file, or cut the line in the command]", n - 400) } else { String::new() }));
    }
    let limit = timeout.filter(|t| *t != 0).unwrap_or(3600);
    let code = match code {
        RunCode::Exit(c) if sandbox.is_some() && sandbox_cut(c, start.elapsed().as_secs_f64(), limit as f64) => RunCode::Timeout,
        c => c,
    };
    print(&format!("  [exit {} | {:.1}s]", code.shown(), start.elapsed().as_secs_f64()));
    crate::engine::r2::deviceline::print_device_notes(&out, code != RunCode::Exit(0));
    record_run(&cmd, match code { RunCode::Exit(c) => Some(c), RunCode::Timeout => None });
    if let Some(lan_hint) = super::lan::handle_run_lan_hook(&cmd, code == RunCode::Exit(0), &out, None) {
        print(&lan_hint);
    }
    if code != RunCode::Exit(0) {
        RUN_FAILED.store(true, Ordering::SeqCst);
        FAIL_KINDS.lock().unwrap().insert("code".into());
    }
    match code {
        RunCode::Timeout => {
            let t = timeout.unwrap_or(limit);
            if explicit {
                print(&format!("  -> the command hit the {}s limit set with --timeout and was stopped.", t));
            } else {
                print(&format!("  -> the command hit auto-shell's default {}s limit and was stopped; a job that is only long: '@RUN --timeout <seconds> <command>'; a test suite that long usually holds a hung test or runs more than the change needs: run only the tests covering the change (a runner that takes name filters) first, and raise the limit last.", t));
            }
            print(&cut_off_line(t));
            RUN_CUT.store(true, Ordering::SeqCst);
        }
        RunCode::Exit(c) if c != 0 => print(&format!("  -> exited with code {}: judge it from the output above (some tools use non-zero codes for 'nothing found').", c)),
        _ => {}
    }
    // Comment (decision): a chat's 'cargo test --offline' in a fresh rust sandbox failed on 'no matching package named regex' and it had to work out that a separate cargo fetch was the one networked command allowed (2026-12-19); checked on the output, since a command piped through grep exits 0
    if sandbox.is_some() && OFFLINE_CRATES.is_match(&out) {
        print("  -> the sandbox's Cargo cache lacks this project's crates and has no network: send '@RUN cargo fetch --manifest-path <its Cargo.toml>' alone (a dependency install gets the network for that one command), then this command again");
    }
    Some(code)
}

// Comment (decision): these describe one harness run (the desk's colour, the chat it ran for, its label, a review's key), not the user's setup; a test suite started by a @RUN from the desk inherited them, printed in colour and took itself for a desk run, so five checks failed that pass at a plain terminal (2026-12-15)
pub const RUN_OWN_ENV: &[&str] = &["LLM_HARNESS_COLOR", "LLM_HARNESS_DESK_SESSION", "LLM_HARNESS_RUN_LABEL", "LLM_HARNESS_CONSOLE_RUN", "LLM_HARNESS_DESK_HOST", "LLM_HARNESS_REVIEW_CHOICE", "LLM_HARNESS_NO_COPY", "LLM_HARNESS_DESK_PARENT", "LLM_HARNESS_NO_RECORD", "LLM_HARNESS_DESK_APPROVED"];

// Comment (decision): git prints one such line per file on a Windows checkout, and they pushed the real output of a diff or a test past the cut (2026-12-22)
static EOL_WARNING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^warning: in the working copy of '.*', (?:CRLF|LF) will be replaced by (?:CRLF|LF) the next time Git touches it$").unwrap());

// Comment: harness.py L7313 (r2); bash runs find the cargo a user installed with rustup
pub const RUN_PATH_PREFIX: &str = "PATH=\"$HOME/.cargo/bin:$PATH\"; ";

/// The environment of an @RUN: this one, with Python children told to write UTF-8, and on Windows Git Bash told to pass arguments as written.
pub fn run_env() -> Vec<(String, String)> {
    let mut env: BTreeMap<String, String> = std::env::vars_os().map(|(k, v)| (k.to_string_lossy().into_owned(), v.to_string_lossy().into_owned())).filter(|(k, _)| !RUN_OWN_ENV.contains(&k.as_str())).collect();
    env.insert("PYTHONIOENCODING".into(), "utf-8".into());
    // Comment (constraint): Git Bash rewrites arguments that look like Unix paths for Windows programs, so 'cmd.exe /c setup.cmd' started an interactive cmd in C:\ and 'dotnet build /p:X' got a path; chats write Windows-style arguments, so they go through unchanged
    if cfg!(windows) {
        env.insert("MSYS_NO_PATHCONV".into(), "1".into());
        env.insert("MSYS2_ARG_CONV_EXCL".into(), "*".into());
    }
    env.into_iter().collect()
}

const PS_SCRIPT_FILE_LIMIT: usize = 4000;

/// True when a PowerShell command is multiline or long enough to risk Windows' command-line limit (WinError 206).
pub fn should_use_ps_script_file(body: &str, prefix_len: usize) -> bool {
    body.contains('\n') || prefix_len + body.len() > PS_SCRIPT_FILE_LIMIT
}

/// Build UTF-8-with-BOM bytes for a temporary PowerShell `.ps1` file (PS 5.1 defaults to ANSI without a BOM).
pub fn build_ps_script_bytes(prefix: &str, body: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(3 + prefix.len() + body.len() + 1);
    out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    out.extend_from_slice(prefix.as_bytes());
    out.extend_from_slice(body.as_bytes());
    out.push(b'\n');
    out
}

/// True for WSL's bash launchers on Windows (in System32, or the WindowsApps alias).
pub fn wsl_launcher(path: Option<&str>) -> bool {
    let p = path.unwrap_or("").replace('/', "\\").to_lowercase();
    p.contains("\\system32\\") || p.contains("\\windowsapps\\")
}

static WIN_PATH_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"((?:\.{1,2}|[A-Za-z]:)\\[^\s"'|&;<>]*)"#).unwrap());
static NOT_BEFORE_WIN_PATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^[\w"'\\$/]$"#).unwrap());

/// A command for Git Bash on Windows with its unquoted Windows paths (.\x, ..\x, C:\x) kept whole: bash reads a lone backslash as an escape, so each one in such a word is doubled; a word that already holds a doubled backslash is left as it is.
pub fn bash_keep_win_paths(cmd: &str) -> String {
    // Comment (decision): owner 2026-12-15: '@RUN cmd.exe /c .\run.cmd --install-only', the install line the rules name, ran in Git Bash as '.run.cmd' and failed
    // Comment (workaround): regex crate has no lookaround/backreferences; was r"(?<![\w\"'\\$/])(...)": a match whose preceding character is one of those is skipped and the search goes on one character later
    let (mut out, mut last, mut at) = (String::new(), 0, 0);
    while let Some(m) = WIN_PATH_WORD.find_at(cmd, at) {
        if let Some(prev) = cmd[..m.start()].chars().next_back() {
            if NOT_BEFORE_WIN_PATH.is_match(&prev.to_string()) {
                at = m.start() + cmd[m.start()..].chars().next().map_or(1, char::len_utf8);
                continue;
            }
        }
        let w = m.as_str();
        out.push_str(&cmd[last..m.start()]);
        out.push_str(&if w.contains("\\\\") { w.to_string() } else { w.replace('\\', "\\\\") });
        last = m.end();
        at = m.end();
    }
    out.push_str(&cmd[last..]);
    out
}

/// The Git Bash call for an @RUN and the environment it adds: the command reaches bash through LLM_HARNESS_RUN_CMD, so bash alone reads its backslashes.
pub fn bash_run_args(cmd: &str) -> (Vec<String>, Vec<(String, String)>) {
    // Comment (constraint): a command passed as bash's -c argument on Windows lost a level of backslashes in the argument parsing before bash read it (a doubled .\\run.cmd still ran as .run.cmd, seen 2026-12-15); the environment passes it untouched
    let body = if cfg!(windows) { bash_keep_win_paths(cmd) } else { cmd.to_string() };
    (vec![run_bash().unwrap_or_default(), "-c".into(), "eval \"$LLM_HARNESS_RUN_CMD\"".into()], vec![("LLM_HARNESS_RUN_CMD".into(), format!("{}{}", RUN_PATH_PREFIX, body))])
}

/// Split cmd on top-level unquoted, unnested `&&` and `||` operators (only on single-line commands without newlines).
fn split_top_chain_ops(cmd: &str) -> Option<(Vec<String>, Vec<&'static str>)> {
    if cmd.contains('\n') {
        return None;
    }
    let bytes = cmd.as_bytes();
    let (mut segs, mut ops): (Vec<String>, Vec<&'static str>) = (Vec::new(), Vec::new());
    let (mut in_sq, mut in_dq) = (false, false);
    let mut depth: usize = 0;
    let (mut last, mut i) = (0usize, 0usize);
    while i < bytes.len() {
        let b = bytes[i];
        if in_sq {
            if b == b'\'' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                    i += 2;
                    continue;
                }
                in_sq = false;
            }
            i += 1;
            continue;
        }
        if in_dq {
            if b == b'`' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_dq = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'\'' => in_sq = true,
            b'"' => in_dq = true,
            b'`' if i + 1 < bytes.len() => {
                i += 2;
                continue;
            }
            b'(' | b'{' | b'[' => depth += 1,
            b')' | b'}' | b']' => depth = depth.saturating_sub(1),
            b'&' if depth == 0 && i + 1 < bytes.len() && bytes[i + 1] == b'&' => {
                let seg = cmd[last..i].trim();
                if seg.is_empty() {
                    return None;
                }
                segs.push(seg.to_string());
                ops.push("&&");
                i += 2;
                last = i;
                continue;
            }
            b'|' if depth == 0 && i + 1 < bytes.len() && bytes[i + 1] == b'|' => {
                let seg = cmd[last..i].trim();
                if seg.is_empty() {
                    return None;
                }
                segs.push(seg.to_string());
                ops.push("||");
                i += 2;
                last = i;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    if ops.is_empty() || in_sq || in_dq || depth != 0 {
        return None;
    }
    let tail = cmd[last..].trim();
    if tail.is_empty() {
        return None;
    }
    segs.push(tail.to_string());
    Some((segs, ops))
}

pub fn has_unquoted_chain_op(cmd: &str) -> bool {
    split_top_chain_ops(cmd).is_some()
}

/// Rewrite top-level `a && b` / `a || b` into Windows PowerShell 5.1-compatible sequential checks preserving both `$?` and `$LASTEXITCODE`.
pub fn ps5_chain_rewrite(cmd: &str) -> String {
    let Some((segs, ops)) = split_top_chain_ops(cmd) else {
        return cmd.to_string();
    };
    let mut out = format!("$global:LASTEXITCODE = 0; {}", segs[0]);
    for (op, seg) in ops.into_iter().zip(segs.into_iter().skip(1)) {
        let ok_expr = "($? -and ($null -eq $LASTEXITCODE -or $LASTEXITCODE -eq 0))";
        let cond = if op == "&&" { ok_expr.to_string() } else { format!("-not {ok_expr}") };
        out = format!("{out}; if ({cond}) {{ $global:LASTEXITCODE = 0; {seg} }}");
    }
    out
}

fn dirname(p: &str) -> String {
    std::path::Path::new(p).parent().map_or(String::new(), |d| d.to_string_lossy().into_owned())
}

/// The bash a bash-shell @RUN uses: bash on PATH elsewhere; on Windows Git Bash, or None when there is none.
pub fn run_bash() -> Option<String> {
    if !cfg!(windows) {
        return Some(which("bash").unwrap_or_else(|| "/bin/sh".into()));
    }
    // Comment (constraint): on Windows the bash on PATH is often WSL's launcher (System32\bash.exe or the WindowsApps alias), a Linux machine where this machine's Windows programs answer only to their .exe names (plain python is not found), so a bash @RUN uses Git Bash, found next to git.exe or in the usual install folders
    let mut cands: Vec<Option<String>> = vec![which("bash")];
    if let Some(git) = which("git") {
        let real = std::fs::canonicalize(&git).map(|p| p.to_string_lossy().trim_start_matches(r"\\?\").to_string()).unwrap_or(git);
        let d = dirname(&real);
        for root in [dirname(&d), dirname(&dirname(&d))] {
            cands.push(Some(os_path_join(&[&root, "bin", "bash.exe"])));
            cands.push(Some(os_path_join(&[&root, "usr", "bin", "bash.exe"])));
        }
    }
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    for base in [env("ProgramFiles"), env("ProgramW6432"), env("LOCALAPPDATA").map(|l| os_path_join(&[&l, "Programs"]))].into_iter().flatten() {
        cands.push(Some(os_path_join(&[&base, "Git", "bin", "bash.exe"])));
    }
    cands.into_iter().flatten().find(|c| !wsl_launcher(Some(c)) && std::path::Path::new(c).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PY: &str = r#"
d = json.load(sys.stdin)
print(json.dumps({"git": [bool(h.GIT_WRITE_RE.search(c)) for c in d["git"]], "writes": [h.run_source_writes(c) for c in d["writes"]], "banner": [h._run_banner(c) for c in d["banner"]], "win": [h.bash_keep_win_paths(c) for c in d["win"]], "wsl": [h.wsl_launcher(c) for c in d["win"]]}))
"#;

    #[test]
    fn guards_match_python() {
        let d = json!({
            "git": ["git status", "git commit -m x", "git stash list", "git stash", "git stash show -p", "git tag", "git tag --list", "git tag v1", "git tag -n5", "git tag -d v1",
                    "git worktree list", "git worktree add x", "git symbolic-ref HEAD", "git symbolic-ref HEAD refs/heads/x", "git -C . reset --hard", "/usr/bin/git push",
                    "echo hi; git push origin", "git log && git stash list; git stash drop", "git branch -D x", "git branch x", "GIT PUSH", "git --no-pager log", "\"C:/Program Files/Git/bin/git.exe\" checkout x", "git tag; ls", "git -c a=b commit"],
            "writes": ["echo x > a.py", "echo x >> 'b.rs' && cat c.py", "cmd 2> err.py", "a => b.py", "echo > a.pyi", "echo > a.pyc", "echo > a.py.bak", "echo > /tmp/x.py",
                       "python -c \"open('x.py', 'w').write(1)\"", "python -c \"open(r'y.cs', mode='a')\"", "python -c \"open('z.py').read()\"", "Path('k.ts').write_text('')",
                       "Set-Content -Path c.cs -Value x", "x | Out-File out.html", "sed -i 's/a/b/' f.go", "sed -n 's/a/b/' f.go", "echo | tee -a log.sh", "echo>a.py>b.py", "echo > $env:TEMP/a.py", "echo > \"q.vue\"x"],
            "banner": ["", "  ls  ", "a\n\n  b  \nc", "x".repeat(130), format!("{}\nmore", "y".repeat(90)), "one\r\ntwo"],
            "win": [r"cmd.exe /c .\run.cmd --install-only", r"a ..\x\y b", r"C:\a\b c", r"'C:\a'", r"x\.\y", r"echo $.\a", r"C:\\a\b", r"/c:\x", r"ab..\x", r"\..\x", r"C:\Windows\System32\bash.exe", "C:/Users/x/AppData/Local/Microsoft/WindowsApps/bash.exe"]
        });
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let code = format!("import sys, json, re; sys.path.insert(0, {:?} + '/archive'); import harness as h\n{}", root, PY);
        let Ok(mut child) = Command::new("python3").arg("-c").arg(&code).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else { return };
        child.stdin.take().unwrap().write_all(d.to_string().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let s = |k: &str| d[k].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect::<Vec<_>>();
        let got = json!({
            "git": s("git").iter().map(|c| git_write_search(c)).collect::<Vec<_>>(),
            "writes": s("writes").iter().map(|c| run_source_writes(c)).collect::<Vec<_>>(),
            "banner": s("banner").iter().map(|c| _run_banner(c)).collect::<Vec<_>>(),
            "win": s("win").iter().map(|c| bash_keep_win_paths(c)).collect::<Vec<_>>(),
            "wsl": s("win").iter().map(|c| wsl_launcher(Some(c))).collect::<Vec<_>>()
        });
        assert!(run_env().iter().any(|(k, v)| k == "PYTHONIOENCODING" && v == "utf-8"));
        let (a, extra) = bash_run_args("ls");
        assert_eq!((a[1].as_str(), extra[0].1.as_str()), ("-c", "PATH=\"$HOME/.cargo/bin:$PATH\"; ls"));
        assert_eq!(got, want);
    }

    #[test]
    fn ps5_chain_rewrite_handles_and_or_and_quotes() {
        assert!(has_unquoted_chain_op("cargo check && cargo test"));
        assert!(has_unquoted_chain_op("cmd1 || cmd2"));
        assert!(!has_unquoted_chain_op(r#"ssh pi@h "make && echo done""#));
        assert!(!has_unquoted_chain_op("ssh pi@h 'make && echo done'"));
        assert!(!has_unquoted_chain_op("echo ok\ncmd1 && cmd2"));

        let rw = ps5_chain_rewrite("echo a && echo b || echo c");
        assert!(rw.contains("echo a; if (($? -and ($null -eq $LASTEXITCODE -or $LASTEXITCODE -eq 0)))"), "got: {rw}");
        assert!(rw.contains("echo b }; if (-not ($? -and ($null -eq $LASTEXITCODE -or $LASTEXITCODE -eq 0))) { $global:LASTEXITCODE = 0; echo c }"), "got: {rw}");

        let quoted = r#"cmd.exe /c "echo a && echo b""#;
        assert_eq!(ps5_chain_rewrite(quoted), quoted);
    }

    #[test]
    fn ps_script_file_threshold_and_bom() {
        assert!(!should_use_ps_script_file("echo hi", 80));
        assert!(should_use_ps_script_file("echo a\necho b", 80));
        assert!(should_use_ps_script_file(&"x".repeat(4000), 80));
        let bytes = build_ps_script_bytes("PREFIX; ", "Write-Host ok");
        assert!(bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
        assert_eq!(&bytes[3..], b"PREFIX; Write-Host ok\n");
    }

    #[test]
    fn sandbox_header_and_bashism_warning() {
        assert_eq!(run_header("echo hi", false), "=== RUN: echo hi ===");
        assert_eq!(run_header("echo hi", true), "=== RUN: echo hi [sandbox sh] ===");
        assert_eq!(run_header("echo a\necho b", true), "=== RUN: echo a (+1 lines) [sandbox sh] ===");

        assert_eq!(sandbox_bashism_hit("cargo build 2>&1 | tee /tmp/b.log\nexit ${PIPESTATUS[0]}"), Some("PIPESTATUS"));
        assert_eq!(sandbox_bashism_hit("echo \"${PIPESTATUS[0]}\""), Some("PIPESTATUS"));
        assert_eq!(sandbox_bashism_hit("echo ${arr[0]}"), Some("${var[...]}"));
        assert_eq!(sandbox_bashism_hit("set -euo pipefail\ncargo test"), Some("set -o pipefail"));
        assert_eq!(sandbox_bashism_hit("if [[ -f a ]]; then echo ok; fi"), Some("[[ ... ]]"));
        assert_eq!(sandbox_bashism_hit("if ! [[ -f a ]]; then echo ok; fi"), Some("[[ ... ]]"));
        assert_eq!(sandbox_bashism_hit("grep x <<< \"$y\""), Some("<<<"));
        assert_eq!(sandbox_bashism_hit("diff <(ls a) <(ls b)"), Some("<(...) / >(...)"));
        assert_eq!(sandbox_bashism_hit("source .venv/bin/activate"), Some("source"));
        assert_eq!(sandbox_bashism_hit("shopt -s globstar"), Some("shopt"));
        assert_eq!(sandbox_bashism_hit("declare -a xs"), Some("declare"));

        assert_eq!(sandbox_bashism_hit("echo '${PIPESTATUS[0]}'"), None);
        assert_eq!(sandbox_bashism_hit("python3 -c 'x = [[1, 2]]'"), None);
        assert_eq!(sandbox_bashism_hit("echo \"${foo:-[bar]}\""), None);
        assert_eq!(sandbox_bashism_hit("echo \"<<< not a herestring\""), None);
        assert_eq!(sandbox_bashism_hit("if [ -f a ]; then echo source ok; fi"), None);
        assert_eq!(sandbox_bashism_hit(". .venv/bin/activate && cargo test"), None);
    }
}
