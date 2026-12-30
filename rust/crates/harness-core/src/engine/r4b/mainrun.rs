// /llm_harness/rust/crates/harness-core/src/engine/r4b/mainrun.rs
// harness.py 25845-26514: main (the command-line dispatch and one script's run), footer_profile_text, process_started, run_timing_log, and the __main__ block as entry().

use super::stubs::*;
#[allow(unused_imports)]
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use crate::engine::r3::*;
use regex::Regex;
use serde_json::{json, Value};
use std::io::{IsTerminal, Read};
use std::path::Path;

/// The script's @SESSION name, '' when it has none (Python's P["session"] is None there and reads false).
// Comment (invariant): py_str turns a missing session into the text 'None', which registered a session named None and refused the next chat's @GIT_PULL with 'other chats are active (None)'
fn session_of(p: &Value) -> String {
    vget(p, "session").as_str().unwrap_or("").to_string()
}
use std::sync::Mutex;

// Comment: harness.py sets TRUSTED through globals() in main (L26048) and reads it with globals().get, so it starts unset (Null)
pub static TRUSTED: std::sync::LazyLock<Mutex<Value>> = std::sync::LazyLock::new(|| Mutex::new(Value::Null));

/// RUN_WORKSPACE: the project folder this run entered (set through globals() in Python).
pub static RUN_WORKSPACE: Mutex<String> = Mutex::new(String::new());
/// CURRENT_RUN: '<script id>@<time>' of the running script.
// Comment (invariant): one global for the whole engine, owned by r1::refs: a second static of the same name here was the one main set, so the read log saw no run at all, and [REVISIT], [STALE READ] and the whole-read and verdict hints never fired
pub use crate::engine::r1::refs::CURRENT_RUN;
/// A trusted chat's @GIT_MERGE <branch>: git can merge it into HEAD with no conflict (a trial in git's object store, the work tree untouched). --continue and --abort, and a git too old for merge-tree --write-tree, wait for the user.
fn trusted_merge_clean(op: &Value) -> bool {
    let arg = vget(op, "arg").as_str().unwrap_or("").trim().to_string();
    !arg.is_empty() && !arg.starts_with('-') && crate::engine::r1::git::run_git(&["merge-tree", "--write-tree", "HEAD", &arg]).0 == 0
}

/// COMMIT_RECOMMEND: a desk recommendation that waits for this script's commit (run_git_ops sends it).
pub static COMMIT_RECOMMEND: Mutex<Option<(Value, String)>> = Mutex::new(None);
/// HANG_WATCH: set once start_hang_watch ran for this process.
pub static HANG_WATCH: Mutex<bool> = Mutex::new(false);

fn has(argv: &[String], flag: &str) -> bool {
    argv.iter().skip(1).any(|a| a == flag)
}

fn t(p: &Value, k: &str) -> bool {
    truthy(vget(p, k))
}

fn arr(p: &Value, k: &str) -> Vec<Value> {
    vget(p, k).as_array().cloned().unwrap_or_default()
}

fn opt_str(p: &Value, k: &str) -> Option<String> {
    vget(p, k).as_str().filter(|s| !s.is_empty()).map(|s| s.to_string())
}

fn seen(p: &Value) -> Vec<String> {
    strs(vget(p, "seen"))
}

/// Python's print_footer(state) as a statement; its value is not used here.
fn footer(state: &Value) -> Result<i32, String> {
    print_footer(state)?;
    Ok(0)
}

/// The command-line program: dispatches the user's terminal commands, else runs one script from stdin. Returns the exit code.
// Comment (workaround): Python's sys.exit(n) calls and uncaught exceptions become the returned code; an error a Rust helper reports (a state lock it could not take) is printed and gives exit 1, as Python's traceback did
pub fn main() -> i32 {
    use std::sync::atomic::Ordering::SeqCst;
    DESK_ASKED.store(0, SeqCst);
    crate::engine::r2::deskguard::IN_TAB.store(0, SeqCst);
    crate::engine::r1::run::RUN_CUT.store(false, SeqCst);
    let done = main_run();
    // Comment (order): a run that stopped on an error after its commit still owes the user the review
    crate::engine::r2::deskopen::desk_review_flush();
    match done {
        // Comment (decision): a merge refused after the user's y was reported as 'ran, exit 0' (2026-12-22); a chat's own run keeps exit 0, since its host would take another code for a broken tool, but an approved one reports the failed step
        Ok(0) if env("LLM_HARNESS_DESK_APPROVED").map_or(false, |v| !v.is_empty()) && !FAIL_KINDS.lock().unwrap().is_empty() => 1,
        // Comment (decision): the one exception to that exit 0. Owner 2026-12-28: "there was nothing for me to press": a refused request ended as 'completed (exit code 0)' in the background, so its chat never read the refusal and named a key that nothing waited for
        // Comment (decision): owner 2026-12-29 (round two): a @RUN stopped at its time limit has failed, so the script's exit code is not 0 either; a run that fails with its own code keeps the exit 0 above, as its output already judges it
        Ok(0) => match desk_missed(DESK_ASKED.load(SeqCst), crate::engine::r2::deskguard::IN_TAB.load(SeqCst)) {
            Some(line) => {
                println!("{line}");
                3
            }
            None if crate::engine::r1::run::RUN_CUT.load(SeqCst) => crate::engine::r1::run::RUN_CUT_EXIT,
            None => 0,
        },
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// How many requests this chat's script asked the user in the desk tab.
static DESK_ASKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The requests a chat's script puts to the user itself: the script as a whole (@DESK, or a session operation), each harness command and each --run; a recommendation asks nothing, and an edit the harness routes to the desk by itself was not asked for.
fn desk_asks(p: &Value) -> usize {
    usize::from(t(p, "desk") || t(p, "desk_ops")) + strs(vget(p, "desk_cmds")).iter().filter(|a| !a.starts_with("--recommend")).count() + strs(vget(p, "desk_runs")).len()
}

fn desk_missed(asked: usize, reached: usize) -> Option<String> {
    (asked > reached).then(|| format!("=== [NOT IN THE DESK TAB] {} of this script's {asked} request(s) to the user did not get there; the reason stands above. Nothing waits for a key from it, so never tell the user to press one: settle the reason first ===", asked - reached))
}

/// --install-step <step> [args]: what run.cmd and run.sh used to call inside harness.py, so an install needs only the engine: refusal <src> (prints why and exits 3 while trusted work waits), changes <src> <target> (exits 1 when the install differs), merge-tokens <base> <local> <target>, setup-extras, ensure-git.
pub fn install_step_cli(rest: &[String]) -> i32 {
    let arg = |i: usize| rest.get(i).cloned().unwrap_or_default();
    let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
    match arg(0).as_str() {
        "refusal" => match crate::engine::r4b::install::install_refusal(&arg(1)) {
            Some(w) => {
                println!("{w}");
                3
            }
            None => 0,
        },
        "changes" => i32::from(!crate::engine::r4b::install::install_changes(&arg(1), &arg(2)).is_empty()),
        "record" => {
            for l in crate::engine::r4b::install::install_record(&arg(1), &crate::engine::r4b::install::installed_from_path()) {
                println!("{l}");
            }
            0
        }
        "same-source" => i32::from(!crate::engine::r4b::install::install_same_source(&arg(1), &crate::engine::r4b::install::installed_from_path())),
        "merge-tokens" => match crate::engine::r4b::merges::merge_tokens_text(&read(&arg(1)), &read(&arg(2)), &read(&arg(3))) {
            Ok(out) => i32::from(std::fs::write(arg(3), out).is_err()),
            Err(_) => 1,
        },
        "setup-extras" => {
            crate::engine::r3::extras::setup_extras();
            0
        }
        "ensure-git" => {
            if let Some(w) = crate::engine::r3::trustgit::ensure_git() {
                println!("WARNING: {w} (trusted chats need git for their checkpoints)");
            }
            0
        }
        other => {
            println!("usage: --install-step refusal <src> | changes <src> <target> | record <src> | same-source <src> | merge-tokens <base> <local> <target> | setup-extras | ensure-git (got '{other}')");
            2
        }
    }
}

fn main_run() -> Result<i32, String> {
    // Comment (workaround): Python switched stdout and stderr to UTF-8 with replacement; Rust writes UTF-8 already
    let argv = sys_argv();
    let shell = arg_value("--shell").unwrap_or_else(|| if cfg!(windows) { "powershell".into() } else { "bash".into() }).to_lowercase();
    // Comment (order): before the capture below, since the page's server reads this output as JSON
    if let Some(i) = argv.iter().position(|a| a == "--desk-web") {
        return Ok(crate::engine::r2::deskweb::desk_web_cli(&arg_value("--workspace").unwrap_or_default(), &argv[i + 1..]));
    }
    let stdin_tty = std::io::stdin().is_terminal();
    // Comment (decision): every command that works on a project (a script on stdin, --workspace, --shell) is captured once here, so offer_copy at the end copies its output the same way for all of them (--trust, --agent-allow, --steward, the handshake, a script); the menu and the launcher run many things over a long time and stay uncaptured
    if !(has(&argv, "--menu") || has(&argv, "--launch")) && (has(&argv, "--workspace") || has(&argv, "--shell") || !stdin_tty) {
        tee_install();
        // Comment (decision): PM-454 (owner via the leader, 2026-12-24): the host's limit does not depend on our mode: in the plain mode a lone @L1_REFRESH wrote one 75 KB output to Claude Code, which kept a 2 KB preview; the output is held and paged for every host whose limit is known (OUTPUT_BUDGET is Claude Code's), and the experimental switch still holds it for the others, as before; a person at a terminal is no host
        let limit_known = crate::engine::r3::agentrun::host_name() == "claude-code";
        if agent_mode() && (limit_known || experimental_context()) && env("LLM_HARNESS_DESK_SESSION").map_or(true, |s| s.is_empty()) && env("LLM_HARNESS_NO_PAGE").map_or(true, |s| s.is_empty()) {
            tee_hold();
        }
    }
    let after = |flag: &str| -> Vec<String> { argv.iter().position(|a| a == flag).map(|i| argv[i + 1..].to_vec()).unwrap_or_default() };
    if has(&argv, "--version") {
        println!("llm_harness v{VERSION}");
        return Ok(0);
    }
    if has(&argv, "--install-step") { return Ok(install_step_cli(&after("--install-step"))); }
    if has(&argv, "--launch") { return sys_exit(launch_cli()); }
    if has(&argv, "--merge-memory") { return sys_exit(merge_memory_cli(&after("--merge-memory"))); }
    if has(&argv, "--check") { check_cli()?; return Ok(0); }
    if has(&argv, "--steward") { steward_cli(); return Ok(0); }
    if has(&argv, "--pace") { pace_cli(); return Ok(0); }
    if has(&argv, "--step") { step_cli(); return Ok(0); }
    if has(&argv, "--work-mode") { solo_cli(); return Ok(0); }
    if has(&argv, "--session-role") { session_role_cli()?; return Ok(0); }
    if has(&argv, "--session-name") { crate::engine::r3::roledirs::session_name_cli()?; return Ok(0); }
    if has(&argv, "--git-holder") { crate::engine::r2::githolder::git_holder_cli()?; return Ok(0); }
    if has(&argv, "--contract-close") { contract_close_cli()?; return Ok(0); }
    if has(&argv, "--group") { crate::engine::r3::groups::group_cli()?; return Ok(0); }
    if has(&argv, "--swarm-hosts") { swarm_hosts_cli(); return Ok(0); }
    if has(&argv, "--auto") { auto_cli(); return Ok(0); }
    if has(&argv, "--compact") { compact_cli(); return Ok(0); }
    if has(&argv, "--experimental-context") { experimental_context_cli(); return Ok(0); }
    if has(&argv, "--session-surgery") { session_surgery_cli(); return Ok(0); }
    if has(&argv, "--unsend") { unsend_cli()?; return Ok(0); }
    if has(&argv, "--compacted") { compacted_cli()?; return Ok(0); }
    if has(&argv, "--conformance") { conformance_cli(); return Ok(0); }
    if has(&argv, "--new-turn") { new_turn_cli(); return Ok(0); }
    if has(&argv, "--turn-end") { turn_end_cli(); return Ok(0); }
    if has(&argv, "--pipeline-adapter") { pipeline_adapter_cli(); return Ok(0); }
    if has(&argv, "--push-kept") { return sys_exit(push_kept_cli()); }
    if has(&argv, "--swarm-watch") { swarm_watch_cli(); return Ok(0); }
    if has(&argv, "--swarm-run") { swarm_run_cli(); return Ok(0); }
    if has(&argv, "--desk-run") {
        let rest = after("--desk-run");
        if let Some(path) = rest.first() {
            desk_run_cli(path, rest.get(1).map(|s| s.as_str()));
        }
        return sys_exit(0);
    }
    if has(&argv, "--desk-follow") {
        let err = enter_workspace(arg_value("--workspace").as_deref());
        if !err.is_empty() {
            println!("usage: harness.py --workspace <project folder> --desk-follow on|off|show | {err}");
            return Ok(0);
        }
        desk_follow_cli(&arg_value("--desk-follow").filter(|s| !s.is_empty()).unwrap_or_else(|| "show".into()))?;
        return Ok(0);
    }
    if has(&argv, "--desk") {
        // Comment (decision): the desk tab is no run of the user's to record or copy to the clipboard
        desk_cli();
        return sys_exit(0);
    }
    if has(&argv, "--agent-allow") { agent_allow_cli(); return Ok(0); }
    if has(&argv, "--rules") { rules_cli(); return Ok(0); }
    if has(&argv, "--trust") { trust_cli(); return Ok(0); }
    if has(&argv, "--role") { role_cli(); return Ok(0); }
    // Comment (constraint): main's return value never reaches the exit code (the __main__ block ignores it), and the launchers and push_after_keep read these two commands' exit codes
    if has(&argv, "--context-export") { return Ok(context_export_cli()); }
    if has(&argv, "--context-import") { return Ok(context_import_cli()); }
    if has(&argv, "--update-guard") { return Ok(update_guard_cli()); }
    if has(&argv, "--skills") { return Ok(skills_cli()); }
    if has(&argv, "--inspect") { inspect_cli(); return Ok(0); }
    if has(&argv, "--link") { link_cli()?; return Ok(0); }
    if has(&argv, "--pick") { return Ok(if pick_cli() { 0 } else { 1 }); }
    if has(&argv, "--tell") { tell_cli(); return Ok(0); }
    if has(&argv, "--unfinished") { unfinished_cli(); return Ok(0); }
    if has(&argv, "--context-view") { return Ok(crate::engine::r3::ctxview::context_view_cli()); }
    if has(&argv, "--peer") { peer_cli(); return Ok(0); }
    if has(&argv, "--merge") { merge_session_cli()?; return Ok(0); }
    for flag in ["--release", "--unbrake"] {
        if has(&argv, flag) {
            session_cli(flag)?;
            return Ok(0);
        }
    }
    if has(&argv, "--grant") || has(&argv, "--revoke") { grant_cli()?; return Ok(0); }
    if has(&argv, "--allow-parked") { return crate::engine::r1::footer_more::allow_parked_branch_cli(); }
    if has(&argv, "--backup") { return crate::maintenance::backup_cli(); }
    if has(&argv, "--restore") { return crate::maintenance::restore_cli(); }
    if has(&argv, "--reset-project") { return crate::maintenance::reset_project_cli(); }
    if has(&argv, "--reset-harness") { return crate::maintenance::reset_harness_cli(); }
    if has(&argv, "--uninstall") { return crate::maintenance::uninstall_cli(); }
    if has(&argv, "--confirm-verdict") { confirm_verdict_cli(); return Ok(0); }
    // Comment (decision): a bare call at a terminal opens the menu; any flag, a piped script and --workspace keep their exact behaviour, since chats and host apps rely on that output; --menu asks for the menu explicitly, for a launcher or a test
    if has(&argv, "--menu") || (argv.len() == 1 && stdin_tty) {
        return Ok(menu_cli());
    }
    // Comment (decision): every other option was dispatched above, so --help, -h or an option the harness does not know prints the user's terminal commands instead of the start-up screen, and a chat or user guessing a flag (such as --trusted) learns the real one
    let unknown: Vec<String> = argv.iter().skip(1).filter(|a| a.starts_with('-') && !["--workspace", "--shell", "--menu"].contains(&a.as_str())).cloned().collect();
    if !unknown.is_empty() {
        print_cli_help(&shell, &unknown);
        return Ok(0);
    }
    if argv.len() > 1 || stdin_tty {
        handshake(&arg_value("--workspace").unwrap_or_default(), &shell);
        return Ok(0);
    }
    let mut raw = vec![];
    let _ = std::io::stdin().read_to_end(&mut raw);
    let raw_txt = decode_payload(&raw);
    // Comment (decision): a PowerShell here-string pasted into Git Bash never reaches python, so the harness got nothing and ran in whatever folder the terminal was in; an empty script now stops at once and shows the form that works in the user's shell
    if raw_txt.trim().is_empty() {
        empty_script_help();
        return Ok(0);
    }
    // Comment (decision): a low-tier model in Antigravity piped raw Python into the harness (2026-12-07), which ran as a nameless numbered script with only a stray-lines warning; input with no directive line is never a script, so it stops here and says what to send
    if !splitlines(&raw_txt).iter().any(|l| l.trim_start().starts_with('@')) {
        not_a_script_help(&raw_txt);
        return Ok(0);
    }
    start_tty_focus(false);
    let mut p = Value::Object(parse_payload(&raw_txt));
    mark_wait_only(&p);
    if agent_mode() {
        // Comment (decision): @SESSIONS only lists, and the footer itself tells chats to use it, yet a read-only script holding it went to the desk for y or n (Gemini, 2026-12-12); N011 blocks managing sessions, not reading them
        let blocked = ["@SPLIT", "@BORROW", "@RECLAIM", "@UNCLAIM", "@TAKEOVER", "@CHAT_LINK", "@DELEGATE", "@SCOPE_REQUEST", "@MESSAGE", "@RETURN", "@BRAKE", "@BRAKE_ACK", "@SIDE"];
        let mut hit: Vec<String> = seen(&p).into_iter().filter(|d| blocked.contains(&d.as_str())).collect();
        // Comment (decision): the user asked that auto-shell chats never manage sessions (N011, S-431), and the swarm needs a leader that opens workers (decision 8 of docs/plan.md), so only '@SPLIT ... | run <host>' passes here; create_session's swarm_gate then refuses it unless this chat is trusted, is no worker itself, the host passed conformance and the cap allows
        let run_tail = Regex::new(r"(?i)\|\s*(run\s+\S+|reopen)\s*$").unwrap();
        if hit.iter().any(|h| h == "@SPLIT") && splitlines(&raw_txt).iter().filter(|l| l.trim().starts_with("@SPLIT")).all(|l| run_tail.is_match(l)) {
            hit.retain(|h| h != "@SPLIT");
        }
        // Comment (decision): a worker reports to its leader and the leader answers it with @MESSAGE (decision 5 of docs/plan.md); the target is known only after the workspace is entered, so @MESSAGE passes here and send_messages refuses every message that is not between a swarm leader and its own running worker
        // Comment (decision): a leader pauses and resumes its own worker with @BRAKE (decision 8 of docs/plan.md, no new command), checked against the roster in send_messages the same way, so @BRAKE passes here too while @BRAKE_ACK stays refused
        if hit.iter().any(|h| h == "@MESSAGE" || h == "@BRAKE") {
            hit.retain(|h| h != "@MESSAGE" && h != "@BRAKE");
            p["swarm_messages_only"] = json!(true);
        }
        // Comment (decision): a worker has no desk tab, so its own hand-over was refused and only a note written by hand could carry its brief home (2026-12-22); it gives away nothing but its own session
        if crate::engine::r2::carry::is_worker() {
            hit.retain(|h| h != "@UNCLAIM");
        }
        // Comment (decision): PM-210 (2026-12-23): a worker handing its files back to the leader that delegated them was refused in auto-shell, so the leader kept DELEGATED lines for work long done; only a running worker's @RETURN to its own leader (LLM_HARNESS_SWARM_WORKER is '<leader>/<worker>') passes, a @RETURN to any other session stays refused
        if hit.iter().any(|h| h == "@RETURN") && returns_to_own_leader(&raw_txt, &env("LLM_HARNESS_SWARM_WORKER").unwrap_or_default()) {
            hit.retain(|h| h != "@RETURN");
        }
        hit.sort();
        // Comment (decision): the owner wanted no paste scripts at all once the desk exists (2026-12-10): with a desk, a script with session operations goes there after the project is known (nothing of it runs before), and only without one is it refused here
        // Comment (decision): @SIDE is never needed in auto-shell, so sending it to the desk asked the user to approve a line that does nothing for them (agent_advisor_test failed on Windows, where the desk exists); it is refused with the hint wherever the desk is
        if hit.iter().any(|h| h == "@SIDE") {
            println!("  [REFUSED] @SIDE is not used in auto-shell (Terminal-Only) mode. Nothing was run, not even the other lines of this script. Auto-shell scripts need no @SIDE: send the same script without it (reads, searches and allowed @RUN run at once; changes go to the user's desk tab).");
            return Ok(0);
        }
        if !hit.is_empty() && desk_available() && (t(&p, "session") || !host_session_id().is_empty()) {
            p["desk_ops"] = json!(hit);
        } else if !hit.is_empty() {
            println!("  [REFUSED] session operation {} is not allowed in auto-shell (Terminal-Only) mode. Nothing was run, not even the other lines of this script. Auto-shell scripts need no @SIDE: send a plain harness script (reads, searches and allowed @RUN).", hit.join(", "));
            let hand: Vec<String> = splitlines(&raw_txt).iter().map(|l| l.trim()).filter(|l| hit.iter().any(|h| l.split(' ').next() == Some(h.as_str()))).map(|l| l.to_string()).collect();
            println!("  -> only the user can run these, at their own terminal: give them a ready-to-paste script with your @SESSION and @WORKSPACE lines and: {}", hand.join(" ; "));
            return Ok(0);
        }
    }
    let me_due = vtext(vget(&p, "session"));
    let rc = script_run(p, raw_txt, shell);
    // Comment (order): an approved rename moves the session's record, so it is taken only after the whole run, never while later steps still read the record under the old name
    if !me_due.is_empty() {
        crate::engine::r3::roledirs::rename_when_due(&me_due);
    }
    rc
}

/// The branch HEAD names, read from the repository's HEAD file as 'git rev-parse --abbrev-ref HEAD' prints it ("HEAD" when detached); None when there is no readable HEAD file.
pub(crate) fn head_file_branch(root: &Path) -> Option<String> {
    let dot = root.join(".git");
    let git_dir = if dot.is_dir() {
        dot
    } else {
        let line = std::fs::read_to_string(&dot).ok()?;
        let d = std::path::PathBuf::from(line.trim().strip_prefix("gitdir:")?.trim());
        if d.is_absolute() { d } else { root.join(d) }
    };
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let head = head.trim();
    match head.strip_prefix("ref:") {
        Some(r) => Some(r.trim().strip_prefix("refs/heads/").unwrap_or(r.trim()).to_string()),
        None if !head.is_empty() => Some("HEAD".to_string()),
        None => None,
    }
}

#[cfg(test)]
mod head_file_tests {
    use super::*;

    #[test]
    fn the_head_file_names_the_branch_as_git_does() {
        let base = std::env::temp_dir().join(format!("head-file-{}", std::process::id()));
        let (main, wt) = (base.join("main"), base.join("wt"));
        crate::storage::make_dirs(main.join(".git")).unwrap();
        crate::storage::make_dirs(base.join("gd")).unwrap();
        crate::storage::make_dirs(&wt).unwrap();
        std::fs::write(main.join(".git/HEAD"), "ref: refs/heads/swarm/lead/w1\n").unwrap();
        assert_eq!(head_file_branch(&main).as_deref(), Some("swarm/lead/w1"));
        std::fs::write(main.join(".git/HEAD"), "0123456789abcdef0123456789abcdef01234567\n").unwrap();
        assert_eq!(head_file_branch(&main).as_deref(), Some("HEAD"), "detached");
        std::fs::write(wt.join(".git"), "gitdir: ../gd\n").unwrap();
        std::fs::write(base.join("gd/HEAD"), "ref: refs/heads/feature\n").unwrap();
        assert_eq!(head_file_branch(&wt).as_deref(), Some("feature"), "a worktree's .git file");
        assert_eq!(head_file_branch(&base).as_deref(), None, "no repository");
        let _ = std::fs::remove_dir_all(&base);
    }
}

/// Whether every @RETURN line of the script names the leader of this swarm worker ('<leader>/<worker>'); false outside a worker.
fn returns_to_own_leader(raw: &str, worker: &str) -> bool {
    let Some((leader, _)) = worker.trim().rsplit_once('/') else { return false };
    let leader = leader.trim();
    let targets: Vec<String> = splitlines(raw).iter().map(|l| l.trim()).filter(|l| l.split_whitespace().next() == Some("@RETURN")).map(|l| l["@RETURN".len()..].split('|').next().unwrap_or("").trim().to_string()).collect();
    !leader.is_empty() && !targets.is_empty() && targets.iter().all(|t| t.eq_ignore_ascii_case(leader))
}

#[cfg(test)]
mod return_guard_tests {
    use super::*;

    #[test]
    fn a_worker_returns_only_to_its_own_leader_in_auto_shell() {
        assert!(returns_to_own_leader("@SESSION w | x\n@RETURN lead | done\n", "lead/w"));
        assert!(returns_to_own_leader("@RETURN Lead | done", "lead/w"));
        assert!(!returns_to_own_leader("@RETURN other | done", "lead/w"), "another session");
        assert!(!returns_to_own_leader("@RETURN lead | a\n@RETURN other | b", "lead/w"), "one line to another session");
        assert!(!returns_to_own_leader("@RETURN lead | done", ""), "not a worker");
        assert!(!returns_to_own_leader("@RETURN lead | done", "w"), "no leader in the variable");
        assert!(!returns_to_own_leader("@RETURN | done", "lead/w"), "no target");
    }
}

fn local_hms(ts: f64) -> String {
    let tm = localtime(ts);
    format!("{:02}:{:02}:{:02}", tm.hour, tm.min, tm.sec)
}

fn mark(k: &str, v: Value) {
    RUN_MARKS.lock().unwrap().insert(k.to_string(), v);
}

/// The part of main that runs one parsed script, from the output capture to the script's number.
fn script_run(mut p: Value, mut raw_txt: String, shell: String) -> Result<i32, String> {
    if agent_mode() {
        DESK_ASKED.store(desk_asks(&p), std::sync::atomic::Ordering::SeqCst);
    }
    tee_install();
    let t_start = now();
    mark("run", json!(t_start));
    mark("id", json!(py_str(vget(&p, "id"))));
    println!("=== llm_harness v{VERSION} | EXECUTING [{}: {}] ===", opt_str(&p, "id").unwrap_or_else(|| "UNKNOWN".into()), py_str(vget(&p, "title")));
    let mut place = opt_str(&p, "workspace");
    // Comment (decision): a new chat's first script was refused for a missing @WORKSPACE though its host already runs it inside the project (backlog, 2026-12-04); an auto-shell run takes the nearest folder up from where it runs that holds .llm_harness or .git
    if place.is_none() && agent_mode() && !host_session_id().is_empty() {
        let mut d = abspath(".");
        while !d.is_empty() && !(isdir(&join(&[&d, crate::storage::project_dir_name(Path::new(&d))])) || Path::new(&join(&[&d, ".git"])).exists()) {
            d = if dirname(&d) != d { dirname(&d) } else { String::new() };
        }
        if !d.is_empty() && !is_install_home(&d) {
            place = Some(d);
            println!("  (no @WORKSPACE line: using the project this chat runs in)");
        }
    // Comment (decision): the user pasted a script a chat handed them, inside the project, and it was refused for the missing @WORKSPACE line (2026-12-08); at the user's terminal the same folder is taken only when its session registry already holds the script's @SESSION, so a script pasted into another project still stops
    } else if place.is_none() && t(&p, "session") {
        let s = py_str(vget(&p, "session"));
        if let Some(d) = registered_project(&abspath("."), &s) {
            println!("  (no @WORKSPACE line: session {s} is registered in {d}, so it runs there)");
            place = Some(d);
        }
    } else if place.is_none() {
        if let Some(cap) = REDO_NUM.captures(&raw_txt) {
            if let Ok(num) = cap[1].parse::<i64>() {
                let mut d = abspath(".");
                while !d.is_empty() && !(isdir(&join(&[&d, crate::storage::project_dir_name(Path::new(&d))])) || Path::new(&join(&[&d, ".git"])).exists()) {
                    d = if dirname(&d) != d { dirname(&d) } else { String::new() };
                }
                if !d.is_empty() && !is_install_home(&d) {
                    let pat = format!("{num:06}_*.json");
                    let run_dirs = [
                        crate::storage::state_file(&join(&[&d, ".git"]), &["runs"]),
                        join(&[&d, crate::storage::project_dir_name(Path::new(&d)), "runs"]),
                    ];
                    if run_dirs.iter().any(|rd| !crate::engine::mainrun::py_glob(&join(&[rd, &pat])).is_empty()) {
                        println!("  (no @WORKSPACE line: script {num} is saved in {d}, so @REDO runs there)");
                        place = Some(d);
                    }
                }
            }
        }
    }
    let err = enter_workspace(place.as_deref());
    if !err.is_empty() {
        println!("  [REFUSED] {err} Nothing was run.");
        // Comment (decision): with no workspace there is no session and no state, so the footer would print every standing rule and note again on each refusal; the refusal and one pointer are enough, and a run with a workspace prints the rules as usual
        println!("  -> add '@WORKSPACE <project folder>' as line 2 of the payload (see the SYNTAX CARD, or @HELP REDO); the standing rules print on the next run that has one.");
        return Ok(0);
    }
    println!("  Workspace: {} | {}", abspath("."), mode_label());
    *RUN_WORKSPACE.lock().unwrap() = abspath(".");
    // Comment (decision): owner 2026-12-29, "why does sending prompt password script needs any of those git actions anyways": a script the user answers in the desk tab was checked against GitHub when its chat sent it, and asking again held the password prompt back
    if g(&MODE) == "git" && !crate::engine::r2::treepage::from_desk() {
        if let Some(st) = crate::engine::r1::footer_git::upstream_early() {
            println!("{}", crate::engine::r1::footer_git::new_commits_line(&st));
        }
    }
    resolve_auto_tree_ops_with(&mut p, &|s| crate::engine::r1::tree::tree_find_sync_target(s));
    // Comment (decision): a low-tier model in Antigravity often leaves out @SESSION after its first script (2026-12-07), and a session-less run reprinted every standing rule since the once-per-prompt briefing is kept per session; an auto-shell script with no @SESSION now continues the session its own host chat last used, and only while that session is still bound to this host id, so a new chat never takes over another chat's session unseen
    if agent_mode() && !t(&p, "session") && !t(&p, "side") {
        let hid = host_session_id();
        let known = if hid.is_empty() { None } else { opt_str(vget(vget(&load_json(Path::new(&agent_turn_path()), json!({})), "hosts"), &hid), "session") };
        if let Some(k) = known {
            if vget(vget(&load_json(Path::new(&sessions_path()), json!({})), &k), "host_session_id").as_str() == Some(hid.as_str()) {
                p["session"] = json!(k);
                println!("  (no @SESSION line: continuing this chat's session {k})");
            }
        }
    }
    let inspect = g(&INSPECT_DIR);
    if !inspect.is_empty() {
        println!("  INSPECT MODE: nothing is written in this project; the harness keeps its state in {inspect}");
        if ["ops", "runs", "git", "undo", "git_init", "picks"].iter().any(|k| t(&p, k)) {
            println!("  [REFUSED] inspect mode allows only reads and searches: file edits, @RUN, git changes and undo are refused here. Nothing was run.");
            return footer(&Value::Null);
        }
    }
    let mut state = load_state();
    // Comment (invariant): the wait comes before trust is read; called after the number was assigned, it waited out the owner's p (12s, 2026-12-12) and then ran with the NOT TRUSTED it had read before the wait, so its @RUN went to the desk
    let needs_trust = ["ops", "runs", "git", "undo", "git_init", "picks", "desk", "desk_cmds", "desk_runs", "desk_ops", "msgs", "team", "group", "scope_end", "session_end"].iter().any(|k| t(&p, k)) || !vget(&p, "scope").is_null() || REDO_NUM.is_match(&raw_txt);
    if !review_wait(needs_trust) {
        return footer(&state);
    }
    // Comment (invariant): the start and the end of a run read the branch the same way; git answers "HEAD" on a branch with no commit yet while the HEAD file names it, so asking git here told every run in a new repository that its checkout had moved (2026-12-24)
    *START_BRANCH.lock().unwrap() = if g(&MODE) == "git" { head_file_branch(Path::new(".")).unwrap_or_else(|| run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1) } else { String::new() };
    let session = session_of(&p);
    let trusted = trust_for(&session);
    *TRUSTED.lock().unwrap() = trusted.clone();
    // Comment (decision): in agent mode the AI may inspect and plan but never apply code changes; the user pastes the script in their own terminal, where it runs as the user and applies; the one exception is the chat the user trusted at their terminal (--trust), so they can drive it from another device
    // Comment (decision): the owner found the pasted hand-over scripts hard to read with no colour (2026-12-10); on Windows an untrusted script that changes files or git goes to the chat's desk tab instead, before it takes a number (so the user's run there is no replay), and a session trusted under another host id still leads with the --trust offer below
    // Comment (decision): owner 2026-12-14: the work mode is the user's own choice, and a chat the user runs by hand must set it too; a script the user runs at their own terminal is that choice, while a chat's script sends it to the desk, where the user's y is
    let wm = opt_str(&p, "work_mode");
    let step = wm.as_deref().and_then(crate::session::WorkMode::from_word);
    let wm_ok = step.is_some();
    if let Some(w) = wm.as_deref().filter(|_| !wm_ok) {
        println!("  [WORK MODE REFUSED] @WORK_MODE takes {}, not '{w}'", crate::session::WorkMode::WORDS);
    }
    let dup: Vec<String> = strs(vget(&p, "desk_cmds")).into_iter().filter(|a| matches!(a.split_whitespace().next(), Some("--work-mode") | Some("--solo"))).collect();
    if let Some(d0) = dup.first() {
        println!("  [DESK REFUSED] the work mode is set with the script line '@WORK_MODE one-machine', '@WORK_MODE solo' or '@WORK_MODE collab' (in a chat's own script it asks the user in the desk), not with '@DESK {d0}'");
        p["desk_cmds"] = json!(strs(vget(&p, "desk_cmds")).into_iter().filter(|a| !dup.contains(a)).collect::<Vec<_>>());
    }
    if wm_ok && agent_mode() {
        let mut cmds = strs(vget(&p, "desk_cmds"));
        cmds.insert(0, format!("--work-mode {}", wm.clone().unwrap()));
        p["desk_cmds"] = json!(cmds);
    } else if let Some(mode) = step.filter(|_| g(&MODE) == "git" && !g(&HARNESS_DIR).is_empty()) {
        let _ = crate::session::write_work_mode(Path::new("."), mode);
        println!("  [WORK MODE] {} for this project (its git.json), set by this script you ran", if mode == crate::session::WorkMode::Collab { "collaboration" } else { mode.word() });
    }
    for pk in arr(&p, "picks") {
        git_pick_directive(&mut p, &pk);
    }
    // Comment (invariant): expand @REDO before role_hold, desk_cmds/COMMIT_RECOMMEND, WORK MODE, tree-prune, desk_send, and untrusted-edit guards so a @REDO targeting a @GIT_COMMIT + @DESK --recommend, edit, tree_sync, or desk_ops script sees its expanded directives and cannot bypass guards
    name_session(&p);
    if REDO_NUM.is_match(&raw_txt) {
        let (txt, redo_err) = expand_redo(&raw_txt);
        if let Some(e) = redo_err {
            println!("  [REFUSED] {e}. Nothing was run.");
            return footer(&state);
        }
        let prev_session = opt_str(&p, "session");
        raw_txt = txt;
        p = Value::Object(parse_payload(&raw_txt));
        if !t(&p, "session") {
            if let Some(s) = prev_session {
                p["session"] = json!(s);
            }
        }
        if agent_mode() {
            DESK_ASKED.store(desk_asks(&p), std::sync::atomic::Ordering::SeqCst);
        }
        mark_wait_only(&p);
        resolve_auto_tree_ops_with(&mut p, &|s| crate::engine::r1::tree::tree_find_sync_target(s));
        name_session(&p);
        println!("  [REDO] runs the saved text of an earlier script, with its corrections");
    }
    free_reads(&p);
    // Comment (decision): PM-335 (rename-qa, 2026-12-24): the desk path ran before the role gate, so the owner was asked to approve the work of a session with no role; before a role is picked only the owner's answer about the role itself reaches the desk
    if agent_mode() && !t(&p, "role") && !t(&p, "side") {
        if let Some(line) = crate::engine::r3::messages::carry_role(&vtext(vget(&p, "session"))) {
            println!("{line}");
        }
    }
    let role_hold = agent_mode() && crate::engine::r3::duty::desk_role_hold(&p);
    if role_hold {
        let (keep, drop): (Vec<String>, Vec<String>) = strs(vget(&p, "desk_cmds")).into_iter().partition(|a| a.starts_with("--session-role") || a.starts_with("--recommend"));
        let runs = strs(vget(&p, "desk_runs"));
        if !drop.is_empty() || !runs.is_empty() {
            let what: Vec<String> = drop.iter().chain(runs.iter()).cloned().collect();
            println!("  [REFUSED] ROLE NOT PICKED: '@DESK {}' did not go to the desk tab, since this session has no role yet: pick one first with '@ROLE <name>' (@ROLE list describes them); only the owner's answer about the role itself (--session-role) reaches the desk before that. Nothing was queued.", what.join("', '@DESK "));
        }
        p["desk_cmds"] = json!(keep);
        p["desk_runs"] = json!([]);
    }
    if arr(&p, "git").iter().any(|g| matches!(vget(g, "kind").as_str(), Some("commit" | "merge"))) {
        crate::engine::r2::deskopen::desk_review_commit_sent();
    }
    if agent_mode() && (t(&p, "desk_cmds") || t(&p, "desk_runs") || t(&p, "desk_takebacks")) {
        for tb in strs(vget(&p, "desk_takebacks")) {
            desk_take_back(&p, &tb);
        }
        for args in strs(vget(&p, "desk_cmds")) {
            // Comment (order): a recommendation sent before the commit saved the old head, so the review hid it as given for other work; with a commit in the script it waits for that commit (run_git_ops)
            // Comment (decision): only a review's key (k, c, p, d) waits for the commit; a y or n belongs to another request of the script ('@DESK --trust <session>'), and saved as the review's it was refused with the review's key list (2026-12-29)
            if truthy(&trusted) && args.split_whitespace().next() == Some("--recommend") && crate::engine::r2::deskreview::parse_recommend(&args).is_some() && arr(&p, "git").iter().any(|g| matches!(vget(g, "kind").as_str(), Some("commit" | "merge"))) {
                *COMMIT_RECOMMEND.lock().unwrap() = Some((p.clone(), args));
                continue;
            }
            desk_send_cmd(&mut p, &args);
        }
        for cmd in strs(vget(&p, "desk_runs")) {
            desk_run_cmd(&mut p, &cmd);
        }
        // Comment (decision): owner 2026-12-29: '@SESSION_NAME' and '@GIT_HOLDER take' beside '@DESK --recommend' did nothing and said nothing, since the run ended here for a script with no other work on this list; every directive the run handles further down is on it
        let busy = ["ops", "runs", "probes", "xrefs", "greps", "finds", "list_dir", "list_rec", "notes", "helps", "git", "git_status", "git_compare", "git_conflicts", "git_init", "scope_end", "session_end", "msgs", "team", "group", "desk", "desk_ops", "session_name", "git_holder", "git_release_lines", "saids", "role", "peer", "kb_adds"].iter().any(|k| t(&p, k)) || !vget(&p, "scope").is_null();
        if !busy {
            if let Some(line) = crate::engine::r2::deskreview::unused_recommendation_note(&p) {
                println!("{line}");
            }
            return footer(&state);
        }
    }
    // Comment (decision): owner 2026-12-14: a project with no work mode chosen blocks the harness, not only shows a footer line, for a chat run by hand as much as for one that runs its own scripts; reads, searches and @RUN still work, so the chat can ask the user and send @WORK_MODE
    let solo_has_on = solo_state().get("on").is_some();
    if g(&MODE) == "git" && !g(&HARNESS_DIR).is_empty() && !solo_has_on && (t(&p, "ops") || t(&p, "git")) {
        println!("  [REFUSED] WORK MODE NOT SET: its git.json does not say who works on this project, so no edit or git change in this script was applied (reads, searches and @RUN still work) -> ask the user which of three fits, then put it in the next script: '@WORK_MODE one-machine' (just them, on this computer only), '@WORK_MODE solo' (just them, on several computers) or '@WORK_MODE collab' (other people too); the run.cmd menu asks it too");
        return footer(&state);
    }
    if !confirm_tree_prune(&mut p, &raw_txt) {
        return footer(&state);
    }
    // Comment (decision): the owner wanted a trusted chat to show a script in the desk tab too when they ask for it (2026-12-10); @DESK in the script sends it there whatever the trust, and without a desk nothing of it runs, since the user asked to see it first
    // Comment (decision): a trusted chat's integration branch (checkpoint base_branch) may be checked out nowhere, so '@GIT_PUSH <base_branch>' routes to the desk for user confirmation instead of being refused
    let trusted_base_push = truthy(&trusted)
        && arr(&p, "git").iter().any(|op| {
            vget(op, "kind").as_str() == Some("push")
                && crate::engine::r1::repo_ops::is_checkpoint_base_push(vget(op, "what").as_str().unwrap_or(""))
        });
    if role_hold {
        let me = vtext(vget(&p, "session"));
        let reg = load_json(Path::new(&sessions_path()), json!({}));
        let defs = crate::engine::r3::duty::l1_duties(None);
        let aim = vtext(vget(vget(&reg, &me), "aim"));
        let ops = strs(vget(&p, "desk_ops"));
        if !ops.is_empty() {
            let held = format!("session operations {}", ops.join(", "));
            println!("{}", crate::engine::r3::duty::role_not_picked(&me, &aim, &[held.as_str()], &defs));
            println!("  -> nothing of this script ran and nothing went to the desk tab, since its session operations wait for the owner there; send them again once a role is picked");
            return footer(&state);
        }
        let had_desk = t(&p, "desk");
        let gated = crate::engine::r3::duty::role_gate(&mut p, &me, &reg, &defs);
        if had_desk {
            p["desk"] = json!(false);
            if !gated {
                println!("{}", crate::engine::r3::duty::role_not_picked(&me, &aim, &["the @DESK line (this script ran here, not in the desk tab)"], &defs));
            }
        }
    }
    let team_approve = crate::engine::r2::team::team_has_approve(&p);
    let for_desk = agent_mode() && !role_hold && (t(&p, "desk_ops") || t(&p, "desk") || trusted_base_push || team_approve || crate::engine::r3::groups::group_needs_user(&p) || (!truthy(&trusted) && desk_wanted(&p) && !desk_trust_elsewhere(&p)));
    if for_desk && t(&p, "git") {
        name_session(&p);
        let gits = arr(&p, "git");
        let settles = t(&p, "ops") || gits.iter().any(|op| vget(op, "kind").as_str() == Some("commit"));
        let why = crate::engine::r1::git_accounts::doomed_repo_op(&gits, settles);
        if !why.is_empty() {
            println!("  [REFUSED] {why}. The user was not asked, since this would be refused after their y too, and nothing of this script ran.");
            return footer(&state);
        }
    }
    let desk_txt = if team_approve { crate::engine::r2::team::with_team_layout(&raw_txt) } else { raw_txt.clone() };
    if for_desk && desk_send(&mut p, &desk_txt) {
        return footer(&state);
    }
    if agent_mode() && t(&p, "desk") {
        println!("  [REFUSED] @DESK: no desk tab could open here (it needs Windows), so nothing of this script ran. Drop the @DESK line to run it as usual.");
        return footer(&state);
    }
    if t(&p, "desk_ops") {
        let ops = strs(vget(&p, "desk_ops"));
        println!("  [REFUSED] session operation {} is not allowed in auto-shell (Terminal-Only) mode, and no desk tab could open for it. Nothing was run, not even the other lines of this script.", ops.join(", "));
        let hand: Vec<&str> = splitlines(&raw_txt).into_iter().map(|l| l.trim()).filter(|l| ops.iter().any(|o| l.split(' ').next() == Some(o.as_str()))).collect();
        println!("  -> only the user can run these, at their own terminal: give them a ready-to-paste script with your @SESSION and @WORKSPACE lines and: {}", hand.join(" ; "));
        return footer(&state);
    }
    let edits = ["@FILE", "@NEW_FILE", "@DELETE_FILE", "@RENAME", "@TEXT_REPLACE"];
    if agent_mode() && !role_hold && !truthy(&trusted) && (seen(&p).iter().any(|d| edits.contains(&d.as_str())) || arr(&p, "ops").iter().any(|op| vget(op, "type").as_str() == Some("tree_sync"))) {
        println!("  [REFUSED] auto-shell: code changes are applied only when you run this script yourself in your terminal; paste it there. Nothing was run.");
        // Comment (decision): a chat that lost trust to a new host id handed the user a script, which the user had to paste and fix, when the user only wanted to trust it again (2026-12-08); while the session holds trust under another host id the refusal leads with the --trust command, and every handed script carries the @WORKSPACE line
        let tr = vget(&load_json(Path::new(&trust_path()), json!({})), &trust_key()).clone();
        let hid = host_session_id();
        let cwd = std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        let other = !vget(&tr, "host_session_id").is_null() && vget(&tr, "host_session_id").as_str() != Some(hid.as_str());
        if !hid.is_empty() && !session.is_empty() && vget(&tr, "session").as_str() == Some(session.as_str()) && other {
            println!("  -> the user trusted session {session} in an earlier chat: ask them to trust this chat first with {}, and send this script again once they have; only if they decline, hand them this script to paste in their terminal, with '@WORKSPACE {cwd}' as its second line", trust_offer(&session));
        } else {
            println!("  -> hand the user this script to paste in their terminal, with '@WORKSPACE {cwd}' as its second line; or, so this chat applies its own edits and commits on a checkpoint branch they review later, use {}", trust_offer(&session));
        }
        return footer(&state);
    }
    script_number(p, raw_txt, shell, state, trusted, t_start)
}

fn print_replay_output(prior: &Value, session: &str) {
    *AUTO_COPY.lock().unwrap() = true;
    println!("{}", py_str(vget(prior, "output")).trim_end_matches('\n'));
    replay_wait_note(session);
}

const REPLAY_AI: &str = "already ran and this paste is identical, so nothing was run again (the same paste arrived twice, usually a duplicated copy). For the AI: if you already answered this script, reply in one or two lines and remind what is pending; if this output is new to you, read it as that script's result and continue. Its saved output:";

/// The part of main that decides a script's number: replay, undo or run again of an identical paste, a fresh number, or a refusal.
fn script_number(mut p: Value, raw_txt: String, shell: String, mut state: Value, trusted: Value, t_start: f64) -> Result<i32, String> {
    let start = tee_text().map(|s| s.len()).unwrap_or(0);
    let (mut rerun, mut assigned) = (false, false);
    let session = session_of(&p);
    let sess_opt = if session.is_empty() { None } else { Some(session.as_str()) };
    if t(&p, "repeatable") && (!vget(&p, "num").is_null() || !side_allowed(&p)) {
        println!("  [REFUSED] a @REPEATABLE script has no number and may only read, search and @RUN, so running it again can never change files twice. Nothing was run.");
        return footer(&state);
    }
    // Comment (decision): the session is named before any replay, undo or refusal can end the run, so the footer of every such run describes this chat as it is now; the registration (touch_session) and the one-time deliveries stay below and happen only for a run that executes
    *CURRENT_SESSION.lock().unwrap() = sess_opt.map(|s| s.to_string());
    *CURRENT_PART.lock().unwrap() = crate::engine::r1::refs::part_text(vget(&p, "part"));
    if t(&p, "repeatable") {
        println!("  [REPEATABLE] runs on every paste, also an identical one; edit its values and paste it again as often as needed");
    }
    // Comment (decision): [REPLAY] protects manual clipboard pastes from accidental double-pastes, never desk-approved runs where the user explicitly pressed y on a fresh queued item (e.g. a second @DESK --run ssh restart, 2026-12-11)
    // Comment (decision): @MORE is sent word for word again for each next part, so it is never answered with the saved output of the last one
    // Comment (decision): owner 2026-12-21: the replay guard is for manual chat only; a host in auto-shell sends each script on purpose (it never double-pastes), so a resent script runs again instead of answering with the saved output, which made chats reword scripts just to run them
    let no_replay = agent_mode() || t(&p, "repeatable") || t(&p, "more") || t(&p, "unsends") || env("LLM_HARNESS_DESK_SESSION").is_some_and(|s| !s.is_empty());
    let id = py_str(vget(&p, "id"));
    if t(&p, "side") {
        if !side_allowed(&p) {
            println!("  [REFUSED] a @SIDE script may only read, search and @RUN; file changes, notes, goal, git and undo belong to the numbered scripts of the chat that drives this project. Nothing was run.");
            return footer(&state);
        }
        let prior = if no_replay { Value::Null } else {
            let pr = load_json(Path::new(&side_run_path(&raw_txt)), Value::Null);
            if prior_was_refused(&pr) { Value::Null } else { pr }
        };
        if truthy(&prior) {
            println!("  [REPLAY] this @SIDE script {REPLAY_AI}");
            print_replay_output(&prior, &session);
            return footer(&state);
        }
        println!("  [SIDE] runs outside the numbering: no script number used, nothing journaled");
    } else if vget(&p, "num").is_null() {
        // Comment (decision): owner 2026-12-15: a chat re-sent a status check and got the saved output of the first one, so it read an old git status as now and told the user to press y on a script that had already run; replay guards against a duplicated human paste, and a host chat's read-only script is no paste, so it runs fresh
        let fresh_read = agent_mode() && read_only(&p);
        // Comment (decision): a script the harness refused with nothing applied must run again when resent word for word after the user lifts the cause, instead of replaying the stale refusal
        let mut prior = if no_replay || fresh_read { None } else { find_run_by_key(&payload_key(&raw_txt)).filter(|pr| !prior_was_refused(pr)) };
        let choice = match &prior { Some(pr) => repaste_choice(&py_str(vget(pr, "id")), sess_opt), None => "R".into() };
        if let Some(pr) = prior.as_ref().filter(|_| choice == "U") {
            if let Some(c) = Regex::new(r"-(\d+)$").unwrap().captures(&py_str(vget(pr, "id"))) {
                undo_from(c[1].parse().unwrap_or(0), sess_opt, &mut state);
            }
            return footer(&state);
        }
        if let Some(pr) = prior.as_ref().filter(|_| choice == "E") {
            println!("  [EXECUTE AGAIN] [{}] runs again under a new number", py_str(vget(pr, "id")));
            prior = None;
            p["again"] = json!(true);
        }
        if let Some(pr) = prior {
            println!("  [REPLAY] [{}] {REPLAY_AI}", py_str(vget(&pr, "id")));
            print_replay_output(&pr, &session);
            println!("\n  -> to run it again on purpose, change its title; at a terminal the user is asked instead: replay, undo, or execute again.");
            return footer(&state);
        }
        // Comment (invariant): only a finished run is saved for replay, so an identical paste that arrives while the first one is still running would find nothing and run everything a second time; the claim makes it halt, and it is released when this process exits
        let held = if no_replay || fresh_read { None } else { claim_inflight(&payload_key(&raw_txt), Some(&raw_txt))? };
        if let Some(h) = held {
            println!("  [DUPLICATE PASTE: STILL RUNNING] this identical script has been running since {} (process {}), so this paste was not run. Pasting it again after the first run has finished replays that run's saved output.", local_hms(py_float(vget(&h, "started"))), py_int(vget(&h, "pid")));
            println!("  -> for the AI: this is not a result; the script is still running, so wait for the user to paste its output.");
            return footer(&state);
        }
        assign_number(&mut p, &mut state)?;
        assigned = true;
        println!("  [ASSIGNED] {}", py_str(vget(&p, "id")));
        crate::engine::r1::tee::set_run_id(&py_str(vget(&p, "id")));
    } else if py_int(vget(&p, "num")) <= py_int(vget(&state, "last_num")) {
        let num = py_int(vget(&p, "num"));
        let prior = find_run(num);
        let same = prior.as_ref().is_some_and(|pr| vget(pr, "key").as_str() == Some(payload_key(&raw_txt).as_str()));
        let choice = if same { repaste_choice(&id, sess_opt) } else { "R".into() };
        if same && choice == "U" {
            undo_from(num, sess_opt, &mut state);
            return footer(&state);
        }
        if same && choice == "E" {
            println!("  [EXECUTE AGAIN] [{id}] runs again under a new number");
            p["id"] = json!(Regex::new(r"-\d+$").unwrap().replace(&id, "").to_string());
            p["again"] = json!(true);
            assign_number(&mut p, &mut state)?;
            assigned = true;
            println!("  [ASSIGNED] {}", py_str(vget(&p, "id")));
            crate::engine::r1::tee::set_run_id(&py_str(vget(&p, "id")));
        } else if same {
            println!("  [REPLAY] [{id}] {REPLAY_AI}");
            print_replay_output(prior.as_ref().unwrap(), &session);
            return footer(&state);
        } else if agent_mode() {
            // Comment (decision): owner 2026-12-28: an Antigravity chat sent 2609, the number its last footer offered, after a script the user approved in the desk had taken it; it was refused three times while the user waited at an empty tab. A chat that runs its own scripts sends each once and in order, so another script under a used number is new work, not an old paste
            println!("  [RENUMBERED] [{id}] was already used by another script, so this one takes the next free number");
            p["id"] = json!(Regex::new(r"-\d+$").unwrap().replace(&id, "").to_string());
            assign_number(&mut p, &mut state)?;
            assigned = true;
            println!("  [ASSIGNED] {}", py_str(vget(&p, "id")));
            crate::engine::r1::tee::set_run_id(&py_str(vget(&p, "id")));
        } else if prior.is_some() || !read_only(&p) {
            println!("  [STALE OR DUPLICATE SCRIPT] [{id}] is not newer than the last executed script [{}]. Nothing was run.", py_str(vget(&state, "last_id")));
            println!("  -> Use the next script number printed below; do not reuse an executed number.");
            return footer(&state);
        } else {
            rerun = true;
            println!("  [RE-RUN] [{id}] is older than [{}] but only reads and has no saved output, so it runs again; the numbering is unchanged.", py_str(vget(&state, "last_id")));
        }
    }
    let mut warns = PAYLOAD_WARNINGS.lock().unwrap().clone();
    warns.extend(strs(vget(&p, "warnings")));
    for w in warns {
        println!("  [WARNING] {w}");
    }
    if !rerun && !t(&p, "side") && !assigned && !claim_number(&p, &mut state)? {
        println!("  [STALE OR DUPLICATE SCRIPT] [{}] was taken by another session a moment ago. Nothing was run.", py_str(vget(&p, "id")));
        println!("  -> write @SCRIPT [<ACT>: <title>] without a number and the harness assigns a free one.");
        return footer(&state);
    }
    script_body(p, raw_txt, shell, state, trusted, t_start, start)
}

/// The part of main that runs a numbered (or side) script's directives, edits, git work, runs and reads, then prints the footer.
fn script_body(mut p: Value, raw_txt: String, shell: String, mut state: Value, trusted: Value, t_start: f64, start: usize) -> Result<i32, String> {
    let session = session_of(&p);
    let sess_opt = if session.is_empty() { None } else { Some(session.as_str()) };
    if !session.is_empty() {
        let known: Vec<&str> = DIRECTIVES.split_whitespace().collect();
        let mut used: Vec<String> = seen(&p).into_iter().filter(|d| known.contains(&d.as_str())).collect();
        used.sort();
        used.dedup();
        p["used"] = json!(used);
        touch_session(&mut p)?;
        record_host(&p)?;
        check_waiting(&session, !(t(&p, "side") || t(&p, "repeatable")))?;
        if !vget(&p, "chat_link").is_null() {
            set_chat_link(&session, vget(&p, "chat_link").as_str().map(|s| s.to_string()))?;
        }
        if !t(&p, "again") {
            ask_chat_link(&session)?;
        }
    } else if !vget(&p, "chat_link").is_null() {
        println!("  [CHAT LINK REFUSED] @CHAT_LINK needs an @SESSION line. Nothing changed.");
    }
    *CURRENT_SESSION.lock().unwrap() = sess_opt.map(|s| s.to_string());
    let id = py_str(vget(&p, "id"));
    *CURRENT_SCRIPT.lock().unwrap() = Some(id.clone());
    *CURRENT_RUN.lock().unwrap() = Some(format!("{id}@{}", fmt_f(now(), 6)));
    *CURRENT_PART.lock().unwrap() = crate::engine::r1::refs::part_text(vget(&p, "part"));
    *L1_REFRESH.lock().unwrap() = t(&p, "l1_refresh");
    crate::engine::r4::footer_body::REFRESHING.store(false, std::sync::atomic::Ordering::Relaxed);
    *crate::engine::r3::glossary::L1_REFRESH_WHY.lock().unwrap() = vget(&p, "l1_refresh").as_str().unwrap_or("").to_string();
    *PROOF_TITLE.lock().unwrap() = Some(py_str(vget(&p, "title")));
    CONTEXT_WANTED.store(t(&p, "context"), std::sync::atomic::Ordering::SeqCst);
    let busy = ["ops", "runs", "probes", "xrefs", "greps", "finds", "list_dir", "list_rec", "notes", "helps", "git", "git_status", "git_compare", "git_conflicts", "msgs", "msg_acks", "wait_msgs"].iter().any(|k| t(&p, k));
    *PING_ONLY.lock().unwrap() = t(&p, "ping") && !busy;
    // Comment (order): the auto-shell guards above read every message, so the waiting ones leave the list only here
    let waiting_msgs = super::steps::take_waiting_messages(&mut p);
    let mut reached = super::steps::Reached { ok: arr(&p, "warnings").is_empty(), ..Default::default() };
    // Comment (order): PM-285: @ROLE runs before messages, @SPLIT and @SCOPE, so a role picked anywhere in this script counts for the role gate right after it
    // Comment (order): beside @SCOPE_END the pick waits only when files are held, which a change to a read-only role needs released first; a session that holds none picks here too: its first script with @ROLE, @SCOPE, edits and '@SCOPE_END | if ok' was refused for having no role
    let holds = truthy(vget(vget(&load_json(Path::new(&sessions_path()), json!({})), &vtext(vget(&p, "session"))), "scope"));
    let role_early = t(&p, "role") && !(holds && t(&p, "scope_end"));
    if role_early { role_directive(&p)?; }
    if t(&p, "session_name") { crate::engine::r3::roledirs::session_name_directive(&p)?; }
    {
        let me = vtext(vget(&p, "session"));
        let reg = load_json(Path::new(&sessions_path()), json!({}));
        crate::engine::r3::duty::role_gate(&mut p, &me, &reg, &crate::engine::r3::duty::l1_duties(None));
    }
    for w in strs(vget(&p, "saids")) {
        print!("{}", crate::engine::r3::said::said_command(&w));
    }
    if vget(&p, "git_release_lines").as_bool() == Some(true) {
        print!("{}", crate::engine::r2::githolder::release_lines_directive());
    }
    for a in strs(vget(&p, "git_holder")) {
        print!("{}", crate::engine::r2::githolder::holder_directive(&a, &vtext(vget(&p, "session"))));
    }
    unsend_messages(&mut p)?;
    msg_redirect(&mut p)?;
    enforce_session_wait(&mut p)?;
    enforce_brake(&mut p)?;
    if t(&p, "peer") {
        peer_directive(&p);
    }
    // Comment (order): apply @ATTACH before expand_copy_from_ops so a single script with @ATTACH + @NEW_FILE ... from resolves the new attachment in one turn
    if t(&p, "attach") {
        attach_directive(&p);
    }
    // Comment (order): PM-504 (2026-12-24): @SPLIT and @DELEGATE (send_messages) hand over files from this chat's scope, so an @SCOPE in the same script is claimed first; it ran after them, and '@SCOPE a | /x.txt' + '@SPLIT w1 | ... | /x.txt | ...' said the files could not move
    // Comment (order): @ROLE ran above, before @SCOPE, so a manual-chat script with '@ROLE ba' + '@SCOPE ... | docs/...' confirms [y/N] first and claims scope in the same run
    if !vget(&p, "scope").is_null() {
        let mut q = p.clone();
        q["scope_end"] = json!(false);
        q["session_end"] = json!(false);
        apply_scope_change(&mut q)?;
        if t(&q, "scope_refused") {
            p["scope_refused"] = json!(true);
        }
    }
    send_messages(&mut p)?;
    crate::engine::r3::passreads::pass(&p)?;
    apply_msg_acks(&p)?;
    crate::engine::r3::passreads::take(&mut p)?;
    print_ping(&p);
    expand_rename_ops(&mut p);
    expand_copy_from_ops(&mut p);
    guard_attached_ops(&mut p);
    expand_text_ops(&mut p);
    expand_delete_ops(&mut p);
    guard_ops(&mut p)?;
    if t(&p, "goal") {
        let goal = py_str(vget(&p, "goal"));
        state["goal"] = json!(goal);
        write_goal(&goal);
        println!("  [GOAL SET] {goal}");
    }
    if t(&p, "steward") { steward_directive(&p); }
    if t(&p, "takeover") { takeover_directive(&p)?; }
    if t(&p, "release") { release_directive(&p)?; }
    if t(&p, "borrow") || t(&p, "reclaim") { borrow_directive(&p)?; }
    if !vget(&p, "unclaim").is_null() { unclaim_directive(&mut p)?; }
    if t(&p, "team") { crate::engine::r2::team::team_directive(&p)?; }
    if t(&p, "group") { crate::engine::r3::groups::group_directive(&p)?; }
    if t(&p, "contracts") { contract_directive(&p)?; }
    if t(&p, "inspect") { inspect_directive(&p); }
    if t(&p, "agent_allow") { agent_allow_directive(&p); }
    if !vget(&p, "milestone").is_null() { milestone_directive(&p)?; }
    if t(&p, "git_init") && !agent_mode() {
        git_init(vget(&p, "git_init").as_str());
    }
    commit_order_warning(&mut p);
    if !agent_mode() && !arr(&p, "git").is_empty() {
        let added_lines: usize = arr(&p, "ops")
            .iter()
            .map(|o| vtext(vget(o, "replace")).lines().count())
            .sum();
        if added_lines > 250 {
            println!("  [WARN] large manual-chat slice ({added_lines} new lines) with same-script @GIT_COMMIT -- consider reviewing test output before locking git history (or use @CONFIRM).");
        }
    }
    let mut git_ok = false;
    let gits = arr(&p, "git");
    let kind = |op: &Value| py_str(vget(op, "kind"));
    let argl = |op: &Value| vget(op, "arg").as_str().unwrap_or("").to_lowercase();
    let is_git = g(&MODE) == "git";
    if t(&p, "undo") && (t(&p, "ops") || t(&p, "git")) {
        println!("  [REFUSED] @UNDO must be in its own script (probes, searches, notes and @RUN may ride along). No changes were made.");
        println!("  -> resend the undo and the other changes as separate scripts with consecutive numbers.");
    // Comment (decision): a trusted chat sat on a checkpoint branch with no upstream and could not bring in the user's own GitHub edits, so the user had to switch trust off, pull and trust again; a plain @GIT_PULL is a fast-forward of the user's own upstream, which trusted_pull allows
    // Comment (decision): owner 2026-12-21: a leader merging its worker's finished branch had to send the merge to the desk for a y, though the merged commits land on the checkpoint and show in --trust review like the chat's own; a @GIT_MERGE <branch> that git can merge with no conflict runs, a conflicting one still waits for the user
    } else if (t(&p, "git") || t(&p, "git_init")) && agent_mode() && truthy(&trusted) && (t(&p, "git_init") || gits.iter().any(|op| !TRUST_GIT_KINDS.contains(&kind(op).as_str()) && !(kind(op) == "pull" && ["", "merge"].contains(&argl(op).as_str())) && !(kind(op) == "merge" && trusted_merge_clean(op)))) {
        println!("  [REFUSED] trusted auto-shell: only commits, folds and @GIT_PULL (a fast-forward, or a clean merge) run from this chat, and a @GIT_MERGE <branch> that merges with no conflict; push, a rebase pull, a conflicting merge, branches, tags, accounts, remotes and @GIT_INIT wait for the user at their terminal, so nothing in git changed and no file change in this script was applied. @GIT_STATUS still works.");
        println!("  -> resend the commit and the edits without those lines, and tell the user what waits for them.");
    } else if (t(&p, "git") || t(&p, "git_init")) && agent_mode() && !truthy(&trusted) {
        println!("  [REFUSED] auto-shell: git changes (commit, fold, push, pull, branch, tag, account, remote, init) need an approval the user gives in the conversation, which the harness cannot receive yet; @GIT_STATUS still works. No changes were made.");
        println!("  -> finish the work, then tell the user what to commit; they send that commit from the chat-browser flow or their own terminal, or let this chat commit itself with {}", trust_offer(&session));
    } else if t(&p, "git") && !is_git {
        println!("  [REFUSED] git directives in a no-git workspace. No changes were made.");
        println!("  -> drop the @GIT_* lines, or start the script with @GIT_INIT to make this folder a git repository, and resend.");
    } else {
        git_ok = true;
        if t(&p, "git") {
            let is_repo = |op: &Value| REPO_KINDS.contains(&kind(op).as_str()) || kind(op) == "remote";
            let mut repo_ops: Vec<Value> = gits.iter().filter(|op| is_repo(op)).cloned().collect();
            // Comment (decision): a commit always ran before the script's edits, so a chat needed one script for the edits and checks and another just to commit; a @GIT_COMMIT written after an @RUN now waits for the edits and the runs and commits only when all of them passed
            // Comment (order): a @GIT_FOLD ran at once while the @GIT_COMMIT blocks re-slicing it waited for the runs, so the fold found its paths missing and was undone (2026-12-07); when any commit waits, the fold and every commit wait with it, in script order
            let mut gits = gits.clone();
            let has_deferred_nonrepo = gits.iter().any(|op| !is_repo(op) && t(op, "after_run"));
            if gits.iter().any(|op| kind(op) == "fold") && has_deferred_nonrepo {
                for op in gits.iter_mut() {
                    if ["fold", "commit"].contains(&kind(op).as_str()) {
                        op["after_run"] = json!(true);
                    }
                }
                p["git"] = json!(gits.clone());
            }
            let deferred: Vec<Value> = gits.iter().filter(|op| !is_repo(op) && t(op, "after_run")).cloned().collect();
            // Comment (order): a @GIT_PULL / @GIT_MERGE placed after a deferred @GIT_COMMIT waits for that commit (and runs before @GIT_PUSH), while one placed after edits without a deferred commit waits for the edits in finish_git.
            let late_repo: Vec<Value> = if deferred.is_empty() { vec![] } else { repo_ops.iter().filter(|op| ["pull", "merge"].contains(&kind(op).as_str()) && (t(op, "after_run") || t(op, "after_commit"))).cloned().collect() };
            repo_ops.retain(|op| !late_repo.contains(op));
            // Comment (order): repository actions ran before the script's edits, so a conflict could not be resolved with @HUNK and continued in one script: the continue was refused for the markers the same script's hunks were about to remove, and the hunks were skipped with it (2026-12-07); a --continue or edit-following pull/merge now waits for the edits
            let finish: Vec<Value> = if t(&p, "ops") { repo_ops.iter().filter(|op| ["pull", "merge"].contains(&kind(op).as_str()) && (argl(op).trim() == "--continue" || t(op, "after_edit"))).cloned().collect() } else { vec![] };
            repo_ops.retain(|op| !finish.contains(op));
            p["finish_git"] = json!(finish);
            // Comment (order): owner 2026-12-15: a @GIT_PUSH after a @GIT_COMMIT that waits for the runs pushed first ('nothing to push') and the commit stayed local; the push now waits for that commit
            let late_push: Vec<Value> = if deferred.is_empty() { vec![] } else { repo_ops.iter().filter(|op| kind(op) == "push").cloned().collect() };
            repo_ops.retain(|op| !late_push.contains(op));
            p["deferred_git"] = json!(deferred);
            p["late_repo"] = json!(late_repo);
            p["late_push"] = json!(late_push);
            let git_rest: Vec<Value> = gits.iter().filter(|op| !is_repo(op) && !t(op, "after_run")).cloned().collect();
            git_ok = if git_rest.is_empty() { true } else { run_git_ops(&git_rest) };
            reached.committed = git_ok && gits.iter().any(|op| kind(op) == "commit");
            if git_ok && !git_rest.is_empty() {
                let num = py_int(vget(&p, "num"));
                state["committed_through"] = json!(if t(&p, "ops") { num - 1 } else { num });
            }
            if git_ok && !repo_ops.is_empty() {
                // Comment (constraint): a trusted chat's repo ops are only pulls and clean @GIT_MERGE <branch>es (the gate above); only a pull goes through trusted_pull, which moves the checkpoint's base, while a merged branch stays in the review as the chat's work
                git_ok = if truthy(&trusted) && agent_mode() && kind(&repo_ops[0]) == "pull" { let mut tr = trusted.clone(); trusted_pull(&mut tr, &argl(&repo_ops[0])) } else { run_repo_ops(&repo_ops) };
                reached.pushed = git_ok && repo_ops.iter().any(|op| kind(op) == "push");
            }
        }
        if t(&p, "undo") {
            for spec in strs(vget(&p, "undo")) {
                undo_attached(&spec, &mut state);
            }
        } else if t(&p, "ops") && !git_ok {
            println!("\n  [SKIPPED] file changes in this script, because the commit before them failed. -> fix the commit, then resend.");
        } else if t(&p, "ops") {
            let (hunk_log, files_log) = execute_ops(&mut arr(&p, "ops"));
            if !files_log.is_empty() {
                save_history(p.as_object().unwrap_or(&serde_json::Map::new()), &raw_txt, hunk_log.clone(), files_log.clone());
            }
            let finish_ops = arr(&p, "finish_git");
            if !finish_ops.is_empty() && RUN_FAILED.load(std::sync::atomic::Ordering::SeqCst) {
                println!("\n  [SKIPPED] the pull/merge/--continue in this script, because an edit before it did not apply -> fix the edit, then send it again.");
                git_ok = false;
            } else if !finish_ops.is_empty() {
                git_ok = if truthy(&trusted) && agent_mode() && finish_ops.len() == 1 && kind(&finish_ops[0]) == "pull" {
                    let mut tr = trusted.clone();
                    trusted_pull(&mut tr, &argl(&finish_ops[0]))
                } else {
                    run_repo_ops(&finish_ops)
                };
            }
        }
    }
    if (t(&p, "git") || t(&p, "git_init")) && !git_ok {
        FAIL_KINDS.lock().unwrap().insert("git".into());
    }
    if t(&p, "attached_ops") && git_ok && !t(&p, "undo") && !agent_mode() {
        run_attached_edits(&p, &raw_txt);
    }
    if t(&p, "notes") {
        execute_note_ops(&arr(&p, "notes"));
    }
    translate_shell_read_runs(&mut p);
    let run_shell = opt_str(&state, "shell").unwrap_or_else(|| shell.clone());
    let prior_failed = (t(&p, "git") && !git_ok) || (t(&p, "ops") && RUN_FAILED.load(std::sync::atomic::Ordering::SeqCst));
    let watched = if t(&p, "runs") { watch_other_scopes(sess_opt) } else { None };
    let mut runs_ok = true;
    // Comment (decision): a run that wrote its output into the project (suite_result.txt) left an untracked file that later stood in the way of the user's review; files a script's runs create and leave untracked are named right away, so the chat removes them or writes such output outside the project
    let has_runs = t(&p, "runs");
    let untracked = move || -> std::collections::BTreeSet<String> { if is_git && has_runs { run_git(&["ls-files", "--others", "--exclude-standard"]).1.lines().map(|s| s.to_string()).collect() } else { Default::default() } };
    // Comment (constraint): listed beside the command, never before it: on an SSHFS drive the list held an ssh password prompt back by a second. A file the command makes before the list is done stands in it, and is told apart by the time it was created
    let runs_began = std::time::SystemTime::now() - std::time::Duration::from_millis(50);
    let listing = std::thread::spawn(untracked);
    for r in arr(&p, "runs") {
        let cmd = py_str(vget(&r, "cmd"));
        if prior_failed && !t(&r, "always") {
            let first = cprefix(cmd.lines().next().unwrap_or(""), 80).to_string();
            println!("\n=== RUN: {first} ===\n  [SKIPPED] earlier @GIT_COMMIT or @FILE failed in this script (use @RUN_ALWAYS to run anyway)");
            runs_ok = false;
            continue;
        }
        let explicit = vget(&r, "explicit").as_bool().unwrap_or(true);
        runs_ok = matches!(run_command(&cmd, vget(&r, "timeout").as_f64().map(|t| t as u64), &run_shell, explicit), Some(crate::engine::r1::run::RunCode::Exit(0))) && runs_ok;
    }
    let touched: Vec<String> = arr(&p, "ops").iter().flat_map(|op| [vget(op, "file"), vget(op, "to")].into_iter().filter_map(|n| n.as_str().filter(|s| !s.is_empty()).map(|s| s.trim_start_matches('/').to_string()))).collect();
    let loose_before = listing.join().unwrap_or_default();
    // Comment (constraint): each look is a round trip on a network drive, so a project with a great many untracked files goes without this check
    let few = loose_before.len() <= 50;
    let made_by_runs = |x: &String| few && std::fs::metadata(x).and_then(|m| m.created()).is_ok_and(|t| t >= runs_began);
    let left: Vec<String> = untracked().into_iter().filter(|x| (!loose_before.contains(x) || made_by_runs(x)) && !touched.contains(x)).collect();
    if let Some(line) = left_behind_line(&left, watched.as_ref().map_or(&[][..], |w| &w.pats[..])) {
        println!("{line}");
    }
    let late = arr(&p, "deferred_git");
    let late_repo = arr(&p, "late_repo");
    let run_failed = RUN_FAILED.load(std::sync::atomic::Ordering::SeqCst);
    if !late.is_empty() && git_ok && runs_ok && !run_failed {
        if run_git_ops(&late) {
            state["committed_through"] = json!(py_int(vget(&p, "num")));
            let mut repo_ok = true;
            if !late_repo.is_empty() {
                repo_ok = if truthy(&trusted) && agent_mode() && late_repo.len() == 1 && kind(&late_repo[0]) == "pull" {
                    let mut tr = trusted.clone();
                    trusted_pull(&mut tr, &argl(&late_repo[0]))
                } else {
                    run_repo_ops(&late_repo)
                };
            }
            if !repo_ok {
                FAIL_KINDS.lock().unwrap().insert("git".into());
                if t(&p, "late_push") {
                    println!("\n  [PUSH HELD] the @GIT_PUSH waits for the pull/merge before it, which did not finish, so nothing was pushed");
                }
            } else if t(&p, "late_push") {
                reached.pushed = run_repo_ops(&arr(&p, "late_push"));
                if !reached.pushed {
                    FAIL_KINDS.lock().unwrap().insert("git".into());
                }
            }
        } else {
            reached.committed = false;
            FAIL_KINDS.lock().unwrap().insert("git".into());
        }
    } else if !late.is_empty() {
        reached.committed = false;
        if !late_repo.is_empty() {
            println!("\n  [REPO HELD] the @GIT_PULL/@GIT_MERGE waits for the @GIT_COMMIT before it, which did not commit, so nothing ran");
        }
        if t(&p, "late_push") {
            println!("\n  [PUSH HELD] the @GIT_PUSH waits for the @GIT_COMMIT before it, which did not commit, so nothing was pushed");
        }
        println!("\n  [COMMIT HELD] the @GIT_COMMIT after the @RUN lines commits only when every edit applied and every run passed, and {}, so nothing was committed -> fix it and send the commit again with the fix.", if !git_ok { "an earlier commit failed" } else if !runs_ok { "a run failed or was skipped" } else { "an edit did not apply" });
    }
    // Comment (order): the confirmed blocks run first, so a step inside one that failed also holds back the messages and releases that ask '| if ok'
    if t(&p, "confirms") {
        let prior_ok = !prior_failed && runs_ok && git_ok && !RUN_FAILED.load(std::sync::atomic::Ordering::SeqCst);
        run_confirm_blocks(&arr(&p, "confirms"), &p, &run_shell, &mut state, is_git, prior_ok)?;
        if !agent_mode() && confirm_shows_nothing(&seen(&p)) {
            println!("  [CONFIRM NOT NEEDED] this script showed nothing to judge before it asked. For the AI: when the user already asked for the action or agreed to it, send it bare; otherwise put the check whose output they should read in the same script.");
        }
    }
    reached.ok = reached.ok && git_ok && runs_ok && !t(&p, "scope_refused") && !RUN_FAILED.load(std::sync::atomic::Ordering::SeqCst) && FAIL_KINDS.lock().unwrap().is_empty();
    let send_now = super::steps::settle_steps(&mut p, waiting_msgs, &reached);
    if !send_now.is_empty() {
        let mut sent = arr(&p, "msgs");
        p["msgs"] = json!(send_now);
        send_messages(&mut p)?;
        sent.extend(send_now);
        p["msgs"] = json!(sent);
    }
    // Comment (order): @SCOPE_END and @SESSION_END check for uncommitted work, so they must run after deferred_git (commits moved after edits or placed after @RUN); running them earlier refused release even when the same script committed the file right afterward
    if t(&p, "scope_end") || t(&p, "session_end") {
        _DIRTY.lock().unwrap().clear();
        let mut q = p.clone();
        q["scope"] = Value::Null;
        apply_scope_change(&mut q)?;
    }
    // Comment (order): owner 2026-12-16: when a script has both @SCOPE_END and @ROLE, run @ROLE after @SCOPE_END so releasing held files and switching roles works in one script
    if t(&p, "role") && !role_early {
        role_directive(&p)?;
    }
    // Comment (order): @DUTY checks for uncommitted work, so it runs after this script's own commits, as @SCOPE_END does
    if t(&p, "duty") {
        crate::engine::r3::duty_directive(&p)?;
    }
    if let Some(w) = &watched {
        report_scope_changes(w);
    }
    if t(&p, "git_status") {
        git_status_report();
    }
    for cmp_arg in strs(vget(&p, "git_compare")) {
        crate::engine::r1::git::git_compare_report(&cmp_arg);
    }
    if t(&p, "git_conflicts") {
        crate::engine::r1::git::git_conflicts_report();
    }
    script_reads(p, raw_txt, shell, state, t_start, start)
}

/// '@REDO <n>' as a line of its own; the number may come as footers and @MORE print it, S-<n> or s-<n> (as expand_redo takes it).
static REDO_NUM: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"(?m)^@REDO\s+(?:[Ss]-)?(\d+)\s*$").unwrap());

/// Reads of a script that briefs another chat or works a merge are never held (docs/specs/duty-split.md, decision 3); set once the script's lines are final, after @REDO expansion and before any read.
fn free_reads(p: &Value) {
    crate::engine::r3::duty::READS_FREE.store(crate::engine::r3::duty::script_frees_reads(p), std::sync::atomic::Ordering::Relaxed);
}

/// The [LEFT BEHIND] line for the untracked files a script's @RUN lines left; a file inside another session's scope (`others`: session, pattern) is that session's work and is never named. None: nothing to name.
// Comment (decision): leader, PM-854 (P0-1): the line told chats to @DELETE_FILE what they found, and a file another session was writing was removed; a chat names its own leftovers to commit or to tell the user, and never deletes on this line's word
fn left_behind_line(left: &[String], others: &[(String, String)]) -> Option<String> {
    let held = |x: &String| others.iter().any(|(_, gp)| crate::engine::r2::scopes::scope_path_covers(x, gp.trim_start_matches('/')));
    let mine: Vec<&String> = left.iter().filter(|x| !held(x)).collect();
    if mine.is_empty() {
        return None;
    }
    let named: Vec<String> = mine.iter().take(8).map(|x| format!("/{x}")).collect();
    Some(format!("\n  [LEFT BEHIND] this script's @RUN lines left new untracked files in the project: {}{} -> commit them, or tell the user (and write run output under /tmp next time)", named.join(", "), if mine.len() > 8 { format!(" and {} more", mine.len() - 8) } else { String::new() }))
}

/// The end of main: the reads (or the pure leader's refusal), waits, help, memory, the run record and the footer.
fn script_reads(p: Value, raw_txt: String, shell: String, state: Value, t_start: f64, start: usize) -> Result<i32, String> {
    let cs = CURRENT_SESSION.lock().unwrap().clone();
    let read_reg = if cs.is_some() { load_json(Path::new(&sessions_path()), json!({})) } else { json!({}) };
    let can_read = match &cs { Some(c) => session_can_read(vget(&read_reg, c), Some(&read_reg), Some(c)), None => true };
    let reads = ["list_dir", "list_rec", "finds", "greps", "xrefs", "probes"].iter().any(|k| t(&p, k));
    if !can_read && reads {
        println!("\n  [REFUSED] pure leader cannot read project files (it only watches session states, routes @MESSAGE, and spawns/gates workers; add advisor via '@DESK --session-role {} leader+advisor' if read-only code inspection is needed)", cs.clone().unwrap_or_default());
        apply_campaigns(&p);
        record_verdicts(&p);
    } else {
        for d in strs(vget(&p, "list_dir")) {
            timed(&|| attached_read(&|a| run_list(a, false), &d));
        }
        for d in strs(vget(&p, "list_rec")) {
            timed(&|| attached_read(&|a| run_list(a, true), &d));
        }
        for f in strs(vget(&p, "finds")) {
            timed(&|| attached_read(&|a| run_find(a), &f));
        }
        for gr in strs(vget(&p, "greps")) {
            timed(&|| attached_read(&|a| run_grep(a), &gr));
        }
        for s in strs(vget(&p, "xrefs")) {
            timed(&|| run_xref(&s));
        }
        apply_campaigns(&p);
        record_verdicts(&p);
        for pr in strs(vget(&p, "probes")) {
            timed(&|| attached_read(&|a| run_probe(a), &pr));
        }
    }
    crate::engine::r3::passreads::run_taken(can_read);
    // Comment (order): the review opened at the first commit, and the user's keep was refused because the script had not committed its shared files yet (2026-12-22): all of its commits come first, then the review, then any wait
    ensure_merge_drivers();
    auto_commit_memory(&p);
    auto_commit_shared(&p, FAIL_KINDS.lock().unwrap().is_empty());
    crate::engine::r2::deskopen::desk_review_flush();
    if agent_mode() {
        if let Some(line) = crate::engine::r2::deskreview::unused_recommendation_note(&p) {
            println!("{line}");
        }
    }
    // Comment (order): the message wait runs after the script's edits, commits and @RUN, so a message in the same script can never hold back the work (a notice plus a commit used to wait before the commit ran)
    wait_for_messages(&p)?;
    for a in arr(&p, "kb_adds") {
        kb_add(Some(&py_str(vget(&a, "tech"))), &py_str(vget(&a, "text")));
    }
    crate::engine::r3::swarmlife::refresh_worker_scopes(&session_of(&p));
    if t(&p, "more") {
        match vget(&p, "more").as_str() {
            Some(which) => crate::engine::r3::opsexpand::print_saved_run(which, &session_of(&p)),
            None => print_more(),
        }
    }
    let st_shell = opt_str(&state, "shell").unwrap_or_else(|| shell.clone());
    if let Some(what) = vget(&p, "context_held").as_str() {
        crate::engine::r3::ctxview::print_held(what, &session_of(&p));
    }
    for h in strs(vget(&p, "helps")) {
        print_help(&h, &machine_shell(Some(&st_shell)));
    }
    for a in arr(&p, "verdict_lists") {
        list_verdicts(&py_str(&a));
    }
    let sb = START_BRANCH.lock().unwrap().clone();
    let self_switched = arr(&p, "git").iter().any(|op| matches!(vget(op, "kind").as_str(), Some("branch" | "worktree")));
    if g(&MODE) == "git" && !sb.is_empty() && !self_switched {
        // Comment (workaround): PM-188 (2026-12-23): this check asked git for the branch a second time in every run (tests/footer_git_calls_test.py), about 0.65 s on an SSHFS drive; the HEAD file answers the same question without a git process, and git is asked only when that file cannot be read
        let eb = head_file_branch(Path::new(".")).unwrap_or_else(|| run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1);
        if !eb.is_empty() && eb != sb {
            println!("\n  [CHECKPOINT UPDATED] checkout moved from {sb} to {eb} during this run (for example, a --trust review completed concurrently)");
        }
    }
    save_state(&state)?;
    let body = tee_text().map(|s| s.get(start..).unwrap_or("").to_string()).unwrap_or_default();
    save_run(&p, &raw_txt, &body);
    crate::engine::r3::fallback::note_run(&p, &raw_txt);
    let _ = desk_feed_add(&p, &raw_txt, &body);
    desk_track(&p);
    let others = ["ops", "runs", "probes", "xrefs", "greps", "finds", "list_dir", "list_rec", "notes", "helps", "scope_end", "session_end", "msgs"].iter().any(|k| t(&p, k)) || !vget(&p, "scope").is_null();
    if t(&p, "git") && !others {
        println!("\n  -> this script only did git work: put the next known change, test or probe in the same script as the commit, so no turn is spent on git alone.");
    }
    let session = session_of(&p);
    announce_scope_changes(&session, !(t(&p, "side") || t(&p, "repeatable")))?;
    print_sessions(if session.is_empty() { None } else { Some(&session) }, false);
    let body = tee_text().map(|s| s.get(start..).unwrap_or("").to_string()).unwrap_or_default();
    auto_verdict(&p, &body)?;
    // Comment (decision): @HANDSHAKE is the first script of a chat started from a split's output, which never saw the handshake: this run prints what the handshake would have (the card for this machine's shell and the whole workflow and rules); a chat that began from the handshake never sends it, so nothing prints twice
    if t(&p, "handshake") {
        println!();
        print_card(&machine_shell(vget(&state, "shell").as_str()), &abspath("."));
        print_rules_file();
    }
    let named = strs(vget(&p, "handshake_of"));
    if !named.is_empty() {
        let reg = load_json(Path::new(&sessions_path()), json!({}));
        for of in &named {
            println!("{}", crate::engine::r3::split::handshake_card(&reg, of, &machine_shell(vget(&state, "shell").as_str()), &abspath(".")));
        }
    }
    println!("\n=== RUN TIME: {}s ===", fmt_f(now() - t_start, 1));
    mark("footer", json!(now()));
    let rid = opt_str(&p, "id").or_else(|| RUN_MARKS.lock().unwrap().get("id").and_then(|v| v.as_str().map(|s| s.to_string()))).unwrap_or_default();
    mark("id", json!(rid));
    // Comment (decision): desk-approved child runs discard everything from === THIS SESSION / === L1 CONTRACT onward when recording for the chat, and print_footer's git status stalled SSH returns for 10-30s on SSHFS while spamming L1 rules into the desk view (2026-12-11); skip it under LLM_HARNESS_DESK_SESSION
    if env("LLM_HARNESS_DESK_SESSION").map_or(true, |s| s.is_empty()) {
        // Comment (workaround): swarm_smoke_w13 (2026-12-14): inside agy's sandbox a worker's footer took 20-55 s while its run took 5-7 s, and the same footer run from a console took under a second, so a worker's footer is profiled and a slow one names what it waited on in the timing log
        // Comment (workaround): Rust has no cProfile; a worker's slow footer is logged with its git times only (footer_profile stays empty)
        let worker = env("LLM_HARNESS_SWARM_WORKER").is_some_and(|s| !s.is_empty());
        if worker {
            mark("git_times", json!([]));
        }
        let place = crate::engine::r1::footer_more::hang_place("the footer");
        let r = print_footer(&state);
        drop(place);
        if worker {
            let slow = now() - py_float(RUN_MARKS.lock().unwrap().get("footer").unwrap_or(&Value::Null)) > 5.0;
            mark("footer_profile", json!(if slow { footer_profile_text(&[], None) } else { String::new() }));
        }
        r?;
    } else {
        crate::engine::r2::treepage::finish_session_tree();
    }
    mark("footer_done", json!(now()));
    Ok(0)
}

/// The harness functions and outside calls a slow footer spent its time in, slowest first, one per line; rows are (cumulative seconds, label, calls).
pub fn footer_profile_text(rows: &[(f64, String, i64)], top: Option<usize>) -> String {
    let mut rows = rows.to_vec();
    rows.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    rows.iter().take(top.unwrap_or(14)).map(|(ct, label, nc)| format!("    {:>6}s {:>5} call(s)  {}\n", fmt_f(*ct, 1), nc, label)).collect()
}

/// When this process was created (Windows: its creation time), or None.
#[cfg(windows)]
pub fn process_started() -> Option<f64> {
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        lo: u32,
        hi: u32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn GetProcessTimes(h: isize, c: *mut FileTime, e: *mut FileTime, k: *mut FileTime, u: *mut FileTime) -> i32;
    }
    let (mut c, mut e, mut k, mut u) = (FileTime::default(), FileTime::default(), FileTime::default(), FileTime::default());
    // Comment (workaround): ctypes' call into kernel32 becomes a direct FFI call (std only, no crate)
    let ok = unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) };
    if ok == 0 {
        return None;
    }
    Some(((((c.hi as u64) << 32) + c.lo as u64) as f64 - 116444736000000000.0) / 1e7)
}

#[cfg(not(windows))]
pub fn process_started() -> Option<f64> {
    None
}

/// The timing line for these marks at time n: each phase from one mark to the next, never below zero.
fn timing_line(marks: &serde_json::Map<String, Value>, n: f64) -> String {
    let get = |k: &str| marks.get(k).and_then(|v| v.as_f64()).filter(|x| *x != 0.0);
    // Comment (invariant): each mark is taken no earlier than the one before it, so a mark read out of order (or a clock step) shows as a 0.0s phase, never a negative one
    let born = get("process").or_else(|| get("import")).unwrap_or(n).min(n);
    let imp = get("import").unwrap_or(born).clamp(born, n);
    let run = get("run").unwrap_or(n).clamp(imp, n);
    let foot = get("footer").unwrap_or(n).clamp(run, n);
    let done = get("footer_done").unwrap_or(foot).clamp(foot, n);
    let id = marks.get("id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or("-");
    let f1 = |x: f64| fmt_f(x, 1);
    format!("{} {}: python start {}s, before the run {}s, run {}s, footer {}s, after it {}s, total {}s\n", local_hms(born), id, f1(imp - born), f1(run - imp), f1(foot - run), f1(done - foot), f1(n - done), f1(n - born))
}

#[cfg(test)]
mod timing_line_tests {
    use super::*;

    #[test]
    fn no_phase_of_the_timing_line_is_negative() {
        let m = |pairs: &[(&str, f64)]| pairs.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<serde_json::Map<String, Value>>();
        let ordered = timing_line(&m(&[("import", 100.0), ("run", 101.0), ("footer", 103.5), ("footer_done", 104.0), ("id", 0.0)]), 105.0);
        assert!(ordered.contains("before the run 1.0s, run 2.5s, footer 0.5s, after it 1.0s, total 5.0s"), "{ordered}");
        let late_import = timing_line(&m(&[("import", 101.04), ("run", 101.0), ("footer", 102.0)]), 102.5);
        assert!(!late_import.contains('-') || late_import.find(": ").map_or(true, |i| !late_import[i..].contains('-')), "{late_import}");
        assert!(late_import.contains("before the run 0.0s"), "{late_import}");
    }
}

/// A swarm worker's run (or any run with LLM_HARNESS_TIMING=1) appends one line on where its time went. -> the line, or None.
pub fn run_timing_log(marks: Option<&serde_json::Map<String, Value>>, now_t: Option<f64>) -> Option<String> {
    // Comment (workaround): antigravity trial 2026-12-13 (swarm_smoke_w12): a worker's harness runs printed RUN TIME 12-16 s while agy reported 45-60 s for each command; RUN TIME leaves out the footer and everything before the run, so each phase is logged where the leader and the owner can read it
    let own = RUN_MARKS.lock().unwrap().clone();
    let marks = marks.cloned().unwrap_or(own);
    let worker = env("LLM_HARNESS_SWARM_WORKER").unwrap_or_default().rsplit('/').next().unwrap_or("").to_string();
    if worker.is_empty() && env("LLM_HARNESS_TIMING").as_deref() != Some("1") {
        return None;
    }
    let n = now_t.unwrap_or_else(now);
    let line = timing_line(&marks, n);
    let path = if worker.is_empty() { join(&[&home_dir(), "timing.log"]) } else { join(&[&g(&SHARED_DIR), "swarm", &format!("{worker}.timing.log")]) };
    makedirs(&dirname(&path));
    let profile = marks.get("footer_profile").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let mut slow: Vec<(f64, String, String)> = marks.get("git_times").and_then(|v| v.as_array()).map(|a| a.iter().map(|x| (py_float(&x[0]), py_str(&x[1]), py_str(&x[2]))).collect()).unwrap_or_default();
    slow.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    let gits: String = if profile.is_empty() { String::new() } else { slow.iter().take(8).filter(|x| x.0 >= 0.5).map(|(dt, a, rc)| format!("    git {:>5}s (exit {rc})  git {a}\n", fmt_f(*dt, 1))).collect() };
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(format!("{line}{profile}{gits}").as_bytes());
    }
    Some(line)
}

/// The __main__ block: the hang watch, main, the user-run record and the clipboard offer, then the output released, focus restored and the timing logged. Returns the exit code.
pub fn entry() -> i32 {
    // Comment (order): PM-222 (2026-12-23): RUN_MARKS sets its 'import' mark when it is first used, and that was mark("run", t_start) with t_start read just before, so 'before the run' came out as -0.0s; touching it here puts 'import' at the process's start, before every other mark
    drop(RUN_MARKS.lock());
    start_hang_watch(None);
    *HANG_WATCH.lock().unwrap() = true;
    let code = main();
    // Comment (workaround): Python's sys.exit and an uncaught exception skipped record_user_run and offer_copy; SYS_EXIT says main ended that way
    if !SYS_EXIT.load(std::sync::atomic::Ordering::SeqCst) {
        let _ = std::panic::catch_unwind(record_user_run);
        offer_copy(None);
    }
    tee_release();
    stop_tty_focus(false);
    mark("process", process_started().map(|x| json!(x)).unwrap_or(Value::Null));
    run_timing_log(None, None);
    code
}

/// Whether a script with @CONFIRM did nothing before it whose output the user could judge.
// Comment (decision): owner 2026-12-23: a chat asked in words, got a yes, and then wrapped the same push in @CONFIRM, so the user confirmed twice. Said, not skipped: the prompt may be the only time the user was asked
fn confirm_shows_nothing(directives: &[String]) -> bool {
    let setup = ["@SCRIPT", "@SESSION", "@WORKSPACE", "@SCOPE", "@PART", "@REPEATABLE", "@CONFIRM", "@END_CONFIRM"];
    directives.iter().all(|d| setup.contains(&d.as_str()))
}

/// Manual-chat-only confirmation gate for appended `@CONFIRM <reason> ... @END_CONFIRM` blocks.
fn run_confirm_blocks_with(
    blocks: &[Value],
    is_agent: bool,
    prior_ok: bool,
    ask: &mut dyn FnMut(&str) -> Option<String>,
    exec: &mut dyn FnMut(&str) -> Result<(), String>,
) -> Result<(), String> {
    if is_agent {
        println!("\n  [CONFIRM SKIPPED] @CONFIRM is for manual chat only (auto-shell confirms actions via @DESK / desk tab).");
        return Ok(());
    }
    for blk in blocks {
        let reason = py_str(vget(blk, "reason"));
        let body = py_str(vget(blk, "body"));
        if !prior_ok {
            println!("\n  [CONFIRM SKIPPED] '{reason}' -- skipped because an earlier edit, @RUN, or git step in this script failed.");
            continue;
        }
        println!("\n=== CONFIRMATION ===");
        println!("  Reason: {reason}");
        println!("  Will run:");
        for ln in body.lines() {
            println!("    {ln}");
        }
        match ask("  Proceed? [y/N]: ") {
            None => println!("  [CONFIRM SKIPPED] non-interactive terminal; '{reason}' was not run."),
            Some(ans) if !matches!(ans.trim().to_ascii_lowercase().as_str(), "y" | "yes") => println!("  [CONFIRM DECLINED] you answered no to '{reason}'; nothing inside @CONFIRM ran."),
            Some(_) => {
                println!("  [CONFIRMED] running '{reason}'...");
                exec(&body)?;
            }
        }
    }
    Ok(())
}

fn run_confirm_blocks(
    blocks: &[Value],
    parent: &Value,
    run_shell: &str,
    state: &mut Value,
    is_git: bool,
    prior_ok: bool,
) -> Result<(), String> {
    let mut ask = |prompt: &str| crate::engine::ask_console(prompt, false);
    let mut exec = |body: &str| -> Result<(), String> {
        let mut sub = Value::Object(parse_payload(body));
        if vget(&sub, "session").is_null() {
            sub["session"] = vget(parent, "session").clone();
        }
        if t(&sub, "confirms") {
            println!("  [CONFIRM SKIPPED] nested @CONFIRM blocks are not supported.");
        }
        if t(&sub, "scope") {
            apply_scope_change(&mut sub)?;
        }
        let mut ok = true;
        if t(&sub, "ops") {
            let (hlog, flog) = execute_ops(&mut arr(&sub, "ops"));
            if !flog.is_empty() {
                save_history(sub.as_object().unwrap_or(&serde_json::Map::new()), body, hlog, flog);
            }
            if RUN_FAILED.load(std::sync::atomic::Ordering::SeqCst) {
                ok = false;
            }
        }
        if t(&sub, "notes") {
            execute_note_ops(&arr(&sub, "notes"));
        }
        for r in arr(&sub, "runs") {
            let cmd = py_str(vget(&r, "cmd"));
            if !ok && !t(&r, "always") {
                println!("  [SKIPPED] @RUN inside @CONFIRM because an earlier edit failed");
                continue;
            }
            let explicit = vget(&r, "explicit").as_bool().unwrap_or(true);
            ok = matches!(run_command(&cmd, vget(&r, "timeout").as_f64().map(|t| t as u64), run_shell, explicit), Some(crate::engine::r1::run::RunCode::Exit(0))) && ok;
        }
        if is_git && t(&sub, "git") {
            let gits = arr(&sub, "git");
            let is_repo = |op: &Value| matches!(vget(op, "kind").as_str().unwrap_or(""), "branch" | "worktree" | "pull" | "push" | "merge");
            let git_ops: Vec<Value> = gits.iter().filter(|op| !is_repo(op)).cloned().collect();
            let repo_ops: Vec<Value> = gits.iter().filter(|op| is_repo(op)).cloned().collect();
            if ok && !git_ops.is_empty() {
                ok = run_git_ops(&git_ops);
                if ok {
                    let num = py_int(vget(parent, "num"));
                    state["committed_through"] = json!(num);
                }
            }
            if ok && !repo_ops.is_empty() {
                ok = run_repo_ops(&repo_ops);
            }
            if !ok {
                FAIL_KINDS.lock().unwrap().insert("git".into());
            }
        }
        if ok && (t(&sub, "scope_end") || t(&sub, "session_end")) {
            _DIRTY.lock().unwrap().clear();
            let mut q = sub.clone();
            q["scope"] = Value::Null;
            apply_scope_change(&mut q)?;
        }
        if ok && t(&sub, "role") {
            role_directive(&sub)?;
        }
        Ok(())
    };
    run_confirm_blocks_with(blocks, agent_mode(), prior_ok, &mut ask, &mut exec)
}

// Comment (order): @REDO re-parses the saved script after the initial auto_tree pass, so run the same resolver again after expand_redo to fill op["file"] instead of refusing empty paths as '/'.
fn resolve_auto_tree_ops_with(p: &mut Value, find: &dyn Fn(&str) -> Option<String>) {
    if let Some(ops) = p.get_mut("ops").and_then(Value::as_array_mut) {
        for op in ops.iter_mut() {
            if vget(op, "type").as_str() == Some("tree_sync") && truthy(vget(op, "auto_tree")) && !truthy(vget(op, "file")) {
                op["file"] = json!(find(&py_str(vget(op, "src"))).filter(|s| !s.is_empty()).unwrap_or_else(|| "docs/trees/tree_master.txt".into()));
            }
        }
    }
}

fn collect_tree_prune_hits_with(
    p: &Value,
    exists: &dyn Fn(&str) -> bool,
    read: &dyn Fn(&str) -> String,
    sync: &dyn Fn(&[String], &str, &[String]) -> Option<Vec<String>>,
) -> Vec<String> {
    let mut prune_hits: Vec<String> = vec![];
    for op in arr(p, "ops") {
        if vget(&op, "type").as_str() == Some("tree_sync") && t(&op, "prune") {
            let (tf, src) = (safe_rel(&py_str(vget(&op, "file")), false), safe_rel(&py_str(vget(&op, "src")), false));
            if let (Some(tf), Some(src)) = (tf, src) {
                if exists(&tf) && exists(&src) {
                    let tl: Vec<String> = read(&tf).split('\n').map(|s| s.to_string()).collect();
                    let cl: Vec<String> = read(&src).split('\n').map(|s| s.to_string()).collect();
                    if let Some(unm) = sync(&tl, &src, &cl) {
                        if !unm.is_empty() {
                            prune_hits.extend(unm);
                        }
                    }
                }
            }
        }
    }
    prune_hits
}

// Comment (order): @REDO re-parses the saved script after the initial prune check, so run the same confirmation gate after expand_redo, resolve_auto_tree_ops_with and name_session so @REDO cannot bypass @TREE sync | prune confirmation.
fn confirm_tree_prune(p: &mut Value, raw_txt: &str) -> bool {
    let prune_hits = collect_tree_prune_hits_with(
        p,
        &|rel| isfile(rel),
        &|rel| read_text(rel).unwrap_or_default(),
        &|tl, src, cl| {
            let (_, _, _, unm, e) = tree_sync_branch(tl, src, cl, true, None);
            if e.is_none() { Some(unm) } else { None }
        },
    );
    if !prune_hits.is_empty() {
        println!("\n=== TREE PRUNE CONFIRMATION ({} node(s) to delete) ===", prune_hits.len());
        for u in &prune_hits {
            println!("  {u}");
        }
        if agent_mode() {
            if desk_send(p, raw_txt) {
                return false;
            }
            println!("  [REFUSED] @TREE sync | prune deletes {} unmatched tree node(s) and requires user confirmation at the desk tab or terminal. Nothing was run.", prune_hits.len());
            return false;
        } else if std::io::stdin().is_terminal() && env("LLM_HARNESS_DESK_SESSION").map_or(true, |s| s.is_empty()) {
            let ans = ask_line(&format!("Delete these {} unmatched tree node(s)? [y/N]: ", prune_hits.len())).unwrap_or_default();
            if !["y", "yes"].contains(&ans.trim().to_lowercase().as_str()) {
                println!("  [CANCELLED] tree prune cancelled; nothing was deleted.");
                return false;
            }
        }
    }
    true
}

/// Branch checked out when the script started (after review_wait), used to report concurrent review rollovers.
static START_BRANCH: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Set when main ended through Python's sys.exit (or an error), so entry() skips the user-run record and the clipboard offer.
pub static SYS_EXIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A run whose script only waits (@WAIT_MSG, with nothing read or changed): the output pager gives it none of what waits for the chat.
pub static WAIT_ONLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// Comment (decision): PM-461 (owner via the leader, 2026-12-24): a listener run (@WAIT_MSG inbox, often in the host's background) between a refresh and the chat's next run took about 12,000 characters of waiting rules and notes into an output the chat never reads; a run that only waits takes none of the held-back text, cut results or unread notices, and they stay for the chat's next ordinary run, word for word and in order
fn mark_wait_only(p: &Value) {
    WAIT_ONLY.store(wait_only_script(p), std::sync::atomic::Ordering::SeqCst);
}

// Comment (constraint): PM-500 (leader, 2026-12-24): idle_script is being changed to count a script of only @WAIT_MSG, @PING or @MORE as not idle (page-ui-dev 6d92c66), so the mark looks at the script's own directives and depends on nothing else
/// True for a script whose directives are @WAIT_MSG and, besides it, only @SESSION, @WORKSPACE or @SCRIPT.
fn wait_only_script(p: &Value) -> bool {
    let d: Vec<String> = seen(p).into_iter().collect();
    d.iter().any(|x| x == "@WAIT_MSG") && d.iter().all(|x| ["@WAIT_MSG", "@SESSION", "@WORKSPACE", "@SCRIPT"].contains(&x.as_str()))
}

#[cfg(test)]
mod wait_only_tests {
    use super::*;

    #[test]
    fn only_a_script_that_just_waits_is_marked() {
        let of = |s: &str| wait_only_script(&Value::Object(parse_payload(s)));
        assert!(of("@SCRIPT [P: x]\n@WORKSPACE /w\n@SESSION a | b\n@WAIT_MSG inbox | 2\n"));
        assert!(of("@SESSION a | b\n@WAIT_MSG inbox\n"));
        assert!(!of("@SESSION a | b\n@WAIT_MSG inbox\n@MORE\n"));
        assert!(!of("@SESSION a | b\n@WAIT_MSG inbox\n@L1_REFRESH x | High\n"));
        assert!(!of("@SESSION a | b\n@WAIT_MSG inbox\n@PROBE /a.txt | Lines | 1-2\n"));
        assert!(!of("@SESSION a | b\n@LIST_DIR /\n"));
        assert!(!of("@SESSION a | b\n"));
    }
}

fn sys_exit(code: i32) -> Result<i32, String> {
    SYS_EXIT.store(true, std::sync::atomic::Ordering::SeqCst);
    Ok(code)
}

/// True when a saved run ended in a refusal with no applied edits or git mutations, so resending it word for word runs fresh.
pub(crate) fn prior_was_refused(pr: &Value) -> bool {
    let out = vtext(vget(pr, "output"));
    if out.is_empty() {
        return false;
    }
    let refused = ["[REFUSED]", "[SCOPE_REFUSED]", "[COMMIT REFUSED]", "[PULL REFUSED]", "[PUSH REJECTED]"]
        .iter()
        .any(|tag| out.contains(tag));
    if !refused {
        return false;
    }
    let applied = ["[COMMITTED]", "[OK]", "[CREATED]", "[DELETED]", "[RENAMED]", "[PUSHED]", "[MERGED]"]
        .iter()
        .any(|tag| out.contains(tag));
    !applied
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PM-854 (P0-1): a file inside another session's scope is never named, and the rest are to be committed or told, never deleted.
    #[test]
    fn left_behind_names_only_this_chats_files_and_never_says_delete() {
        let others = vec![("qa".to_string(), "/tests/qa_out.txt".to_string()), ("dev".to_string(), "src/b.rs".to_string())];
        let left = vec!["tests/qa_out.txt".to_string(), "src/b.rs".to_string(), "result.txt".to_string()];
        let line = left_behind_line(&left, &others).unwrap_or_default();
        assert!(line.contains("/result.txt") && !line.contains("qa_out") && !line.contains("b.rs"), "{line}");
        assert!(line.contains("commit them, or tell the user") && !line.contains("DELETE_FILE"), "{line}");
        assert!(left_behind_line(&left[..2], &others).is_none(), "only other sessions' files: nothing to name");
    }

    /// PM-854: '@REDO S-<n>' and '@REDO s-<n>' are '@REDO <n>' to the runner too, as c96c5bb made them to expand_redo.
    #[test]
    fn redo_number_takes_the_s_form() {
        for l in ["@REDO 12", "@REDO S-12", "@REDO s-12"] {
            assert_eq!(REDO_NUM.captures(l).map(|c| c[1].to_string()), Some("12".to_string()), "{l}");
        }
        assert!(!REDO_NUM.is_match("@REDO X-12"));
    }

    /// PM-854: a script that briefs another chat or merges frees its reads; one that does neither does not.
    #[test]
    fn a_briefing_script_frees_its_reads() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        use std::sync::atomic::Ordering::Relaxed;
        let free = &crate::engine::r3::duty::READS_FREE;
        free_reads(&json!({"msgs": [["message", "lead", "hi"]]}));
        let briefs = free.load(Relaxed);
        free_reads(&json!({"probes": ["/a.rs"]}));
        let reads = free.load(Relaxed);
        free.store(false, Relaxed);
        assert!(briefs && !reads, "briefs {briefs}, plain reads {reads}");
    }

    #[test]
    fn prior_was_refused_skips_replay_for_pure_refusals_only() {
        assert!(prior_was_refused(&json!({"output": "  [REFUSED] ROLE NOT PICKED. Nothing was run."})));
        assert!(prior_was_refused(&json!({"output": "  [SCOPE_REFUSED] another session holds /a.rs"})));
        assert!(prior_was_refused(&json!({"output": "  [COMMIT REFUSED] missing recommendation"})));
        assert!(!prior_was_refused(&json!({"output": "  [OK] /a.rs | edit\n  [COMMIT REFUSED] missing recommendation"})));
        assert!(!prior_was_refused(&json!({"output": "  [COMMITTED] abc1234 feat: ok"})));
        assert!(!prior_was_refused(&json!({"output": ""})));
    }

    #[test]
    fn a_confirmation_with_nothing_to_read_is_told_so() {
        let of = |s: &str| confirm_shows_nothing(&seen(&Value::Object(parse_payload(s))));
        let ask = "@CONFIRM Push it\n@GIT_PUSH\n@END_CONFIRM\n";
        assert!(of(&format!("@SCRIPT [G: push]\n@WORKSPACE /x\n@SESSION a | b\n{ask}")));
        assert!(!of(&format!("@SESSION a | b\n@RUN cargo test\n{ask}")) && !of(&format!("@SESSION a | b\n@GIT_STATUS\n{ask}")));
    }

    #[test]
    fn confirm_blocks_respect_manual_only_prior_ok_and_user_choice() {
        let blocks = vec![json!({"reason": "Push verified fix", "body": "@GIT_PUSH"})];
        let ran = std::cell::Cell::new(0usize);
        let mut exec = |_body: &str| -> Result<(), String> {
            ran.set(ran.get() + 1);
            Ok(())
        };
        // Auto-shell skips @CONFIRM without prompting.
        run_confirm_blocks_with(&blocks, true, true, &mut |_| Some("y".into()), &mut exec).unwrap();
        assert_eq!(ran.get(), 0);
        // Prior failure skips @CONFIRM without prompting.
        run_confirm_blocks_with(&blocks, false, false, &mut |_| Some("y".into()), &mut exec).unwrap();
        assert_eq!(ran.get(), 0);
        // Declining (n or empty default) does not run inner directives.
        run_confirm_blocks_with(&blocks, false, true, &mut |_| Some("n".into()), &mut exec).unwrap();
        run_confirm_blocks_with(&blocks, false, true, &mut |_| Some(String::new()), &mut exec).unwrap();
        assert_eq!(ran.get(), 0);
        // Non-interactive stdin (None) skips safely.
        run_confirm_blocks_with(&blocks, false, true, &mut |_| None, &mut exec).unwrap();
        assert_eq!(ran.get(), 0);
        // Manual chat + prior_ok + user 'y' executes the block.
        run_confirm_blocks_with(&blocks, false, true, &mut |_| Some("y".into()), &mut exec).unwrap();
        assert_eq!(ran.get(), 1);
    }

    #[test]
    fn main_bits() {
        assert_eq!(footer_profile_text(&[(0.5, "a".into(), 2), (3.25, "b".into(), 1)], None), "       3.2s     1 call(s)  b\n       0.5s     2 call(s)  a\n");
        let mut m = serde_json::Map::new();
        for (k, v) in [("import", 100.0), ("run", 101.0), ("footer", 103.5), ("footer_done", 104.0)] {
            m.insert(k.into(), json!(v));
        }
        m.insert("id".into(), json!("S-1"));
        if env("LLM_HARNESS_SWARM_WORKER").is_none() && env("LLM_HARNESS_TIMING").is_none() {
            assert_eq!(run_timing_log(Some(&m), Some(105.0)), None);
        }
        assert!(has(&["x".to_string(), "--menu".into()], "--menu") && !has(&["--menu".to_string()], "--menu"));
        let mut p1 = json!({"ops": [{"type": "tree_sync", "auto_tree": true, "file": "", "src": "a.rs"}]});
        resolve_auto_tree_ops_with(&mut p1, &|_| None);
        assert_eq!(p1["ops"][0]["file"], "docs/trees/tree_master.txt");
        let mut p2 = json!({"ops": [{"type": "tree_sync", "auto_tree": true, "file": "", "src": "a.rs"}]});
        resolve_auto_tree_ops_with(&mut p2, &|_| Some(String::new()));
        assert_eq!(p2["ops"][0]["file"], "docs/trees/tree_master.txt");
        let mut p3 = json!({"ops": [{"type": "tree_sync", "auto_tree": true, "file": "", "src": "a.rs"}]});
        resolve_auto_tree_ops_with(&mut p3, &|_| Some("docs/trees/custom.txt".into()));
        assert_eq!(p3["ops"][0]["file"], "docs/trees/custom.txt");
        let mut p4 = json!({"ops": [{"type": "tree_sync", "auto_tree": true, "file": "docs/trees/keep.txt", "src": "a.rs"}]});
        resolve_auto_tree_ops_with(&mut p4, &|_| Some("docs/trees/custom.txt".into()));
        assert_eq!(p4["ops"][0]["file"], "docs/trees/keep.txt");
        let mut p5 = json!({});
        resolve_auto_tree_ops_with(&mut p5, &|_| None);
        assert!(p5.get("ops").is_none());
        let p_prune = json!({
            "ops": [
                {"type": "tree_sync", "prune": true, "file": "docs/trees/tree_master.txt", "src": "a.rs"},
                {"type": "tree_sync", "prune": false, "file": "docs/trees/tree_master.txt", "src": "b.rs"},
                {"type": "tree_sync", "prune": true, "file": "", "src": "c.rs"}
            ]
        });
        let hits = collect_tree_prune_hits_with(
            &p_prune,
            &|_| true,
            &|_| String::new(),
            &|_, src, _| if src == "a.rs" { Some(vec!["stale_fn".into()]) } else { Some(vec!["should_skip".into()]) },
        );
        assert_eq!(hits, vec!["stale_fn".to_string()]);
        let hits_err = collect_tree_prune_hits_with(&p_prune, &|_| true, &|_| String::new(), &|_, _, _| None);
        assert!(hits_err.is_empty());
    }
}
