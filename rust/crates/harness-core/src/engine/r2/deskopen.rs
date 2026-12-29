// /llm_harness/rust/crates/harness-core/src/engine/r2/deskopen.rs
// harness.py 10167-10385: the queued --trust review, a desk tab's crash file, opening a chat's desk tab, sending a script there, a harness command's rows, and stopping, recording and spawning a desk run.

use super::desk::*;
use super::deskact::*;
use super::deskalert::*;
use super::deskguard::*;
use super::deskproxy::*;
use super::deskreview::*;
use super::deskwin::*;
use super::pyutil::*;
use super::scopes::*;
use super::state::*;
use super::stubs::*;
use super::swarm::*;
use super::CURRENT_SESSION;
use crate::engine::common::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::LazyLock;

#[cfg(unix)]
extern "C" {
    fn setsid() -> i32;
}

fn obj(v: Value) -> Value {
    if truthy(&v) { v } else { json!({}) }
}

fn cwd() -> String {
    std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

fn env_is(k: &str, v: &str) -> bool {
    std::env::var(k).map(|x| x == v).unwrap_or(false)
}


static REVIEW_DUE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static REVIEW_ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static COMMIT_SENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// This script committed or merged trusted work: its review is queued by desk_review_flush, once the script has made its last commit.
pub fn desk_review_due() {
    REVIEW_DUE.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// This script recommended an answer: its review opens whatever it holds, once there is something in it.
pub fn desk_review_asked() {
    REVIEW_ASKED.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// This script holds a @GIT_COMMIT or @GIT_MERGE: when none of them lands, its recommendation alone opens no review.
pub fn desk_review_commit_sent() {
    COMMIT_SENT.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// The owner answered a review of this checkpoint during this script: what the script asked for until now is answered, so the flush opens nothing for it.
// Comment (decision): owner 2026-12-29, "Recommendation slipped again": '@DESK --recommend p' beside '@DESK --trust review' marked a review as due, the second line opened one and waited for p, and the script then opened the marked one, empty, with no recommendation
pub fn desk_review_answered() {
    REVIEW_ASKED.store(false, std::sync::atomic::Ordering::SeqCst);
    REVIEW_DUE.store(false, std::sync::atomic::Ordering::SeqCst);
}

#[derive(Debug, PartialEq)]
pub enum FlushAction {
    Nothing,
    CommitMissed,
    Empty,
    DocsOnly,
    Open,
}

/// What the flush does: nothing asked, a commit that did not land, an empty checkpoint, docs alone, or open the review. The git checks run only when needed.
pub fn review_flush_action(asked: bool, committed: bool, commit_sent: bool, empty: impl FnOnce() -> bool, docs: impl FnOnce() -> bool) -> FlushAction {
    if !asked && !committed {
        return FlushAction::Nothing;
    }
    // Comment (invariant): a refused or held @GIT_COMMIT puts nothing new on the checkpoint, so the script's recommendation, meant for that commit, opens no review of older work
    if commit_sent && !committed {
        return FlushAction::CommitMissed;
    }
    if empty() {
        return FlushAction::Empty;
    }
    if !asked && docs() {
        return FlushAction::DocsOnly;
    }
    FlushAction::Open
}

/// Queue the review this script's commits asked for, if any; one that holds only docs or memory waits for the next one, unless the chat recommended an answer; a checkpoint with no commit opens none.
// Comment (decision): 2026-12-23: the owner had to answer a review, and wait for the keep, for a mock-up and notes alone; that work stays listed as not reviewed and is part of the next review
pub fn desk_review_flush() {
    let asked = REVIEW_ASKED.swap(false, std::sync::atomic::Ordering::SeqCst);
    let committed = REVIEW_DUE.swap(false, std::sync::atomic::Ordering::SeqCst);
    let sent = COMMIT_SENT.swap(false, std::sync::atomic::Ordering::SeqCst);
    // Comment (order): a review key sent with a commit waits for that commit (COMMIT_RECOMMEND) and marks nothing until it lands; it still counts as asked here, so a commit that never lands is reported
    // Comment (order): main() flushes again after the run; the stash is taken here, so that second flush does not read a refused commit's recommendation as a new request and open a review of older work
    let stashed = crate::engine::r1::stubs::COMMIT_RECOMMEND.lock().unwrap().take().is_some();
    match review_flush_action(asked || stashed, committed, sent, review_empty, review_docs_only) {
        FlushAction::Nothing => {}
        FlushAction::CommitMissed => print("  [NOT RECOMMENDED] this script's commit did not land, so no review was opened and its '@DESK --recommend' was not saved; recommend again with the commit that lands"),
        FlushAction::Empty => print("  [DESK] no review was opened: the checkpoint holds no commit since it started (a review the user answered already covered this work)"),
        FlushAction::DocsOnly => print("  [DESK] only docs or project memory wait for review, so none was opened: they are part of the next one ('@DESK --recommend <key> | <why>' opens it now)"),
        FlushAction::Open => {
            desk_queue_review();
        }
    }
}

/// Whether the checkpoint has no commit since its start; false when there is no checkpoint or git cannot say.
fn review_empty() -> bool {
    let cp = vget(vget(&load_json(Path::new(&trust_path()), json!({})), &trust_key()), "checkpoint").clone();
    let (base, branch) = (vtext(vget(&cp, "base_sha")), vtext(vget(&cp, "branch")));
    if base.is_empty() || branch.is_empty() || branch_head(&branch).is_empty() {
        return false;
    }
    let (rc, out, _) = crate::engine::r1::git::run_git(&["rev-list", "--count", &format!("{base}..refs/heads/{branch}")]);
    rc == 0 && out.trim() == "0"
}

/// Whether everything the checkpoint holds is docs or project memory; false when git cannot say.
fn review_docs_only() -> bool {
    let cp = vget(vget(&load_json(Path::new(&trust_path()), json!({})), &trust_key()), "checkpoint").clone();
    let (base, branch) = (vtext(vget(&cp, "base_sha")), vtext(vget(&cp, "branch")));
    if base.is_empty() || branch.is_empty() {
        return false;
    }
    let (rc, out, _) = crate::engine::r1::git::run_git(&["diff", "--name-only", "--no-renames", &base, &branch]);
    rc == 0 && docs_only(&out)
}

/// Whether a list of changed paths, one a line, names only docs or project memory; an empty list does not.
fn docs_only(paths: &str) -> bool {
    let mut names = paths.lines().map(str::trim).filter(|l| !l.is_empty()).peekable();
    names.peek().is_some() && names.all(|p| p.starts_with("docs/") || crate::storage::in_memory_dir(p))
}

/// After a trusted chat's commit: '--trust review' waits in its desk tab, queued once, with no wait.
pub fn desk_queue_review() -> Option<Value> {
    // Comment (decision): trusted chats asked the owner before each commit, as the git rule says for every chat, and the owner wanted them to commit and leave a review for later (2026-12-11); the harness queues it, so no chat has to remember
    let session = CURRENT_SESSION.lock().unwrap().clone().filter(|s| !s.is_empty())?;
    if !desk_available() {
        return None;
    }
    let ws = cwd();
    // Comment (decision): 2026-12-29: a merge landed 3 s after the owner pressed c, and found that review, still running, as the one waiting, so no review of its own was opened; a review whose answer runs no longer counts as waiting
    let waiting = desk_pending(&session).into_iter().find(|it| vget(it, "script").as_str() == Some("@DESK --trust review") && !review_being_answered(it));
    let item = match waiting {
        Some(i) => i,
        None => {
            let i = desk_cmd_item(&session, &ws, &json!(["--trust", "review"]), "--trust review");
            print(&format!("  [DESK] a '--trust review' of this checkpoint now waits in the tab 'chat {session}'; it shows every commit made until the user answers it, so never send one yourself and do NOT stop to wait for the review — keep going with the next slice in this same turn; the '@DESK --recommend' of this script shows under its keys"));
            i
        }
    };
    desk_open(&session, &ws);
    Some(item)
}

/// Whether the owner's answer to a review runs now: its runner holds a live claim, or a key was pressed on it in the last 30 s and the runner is still starting.
// Comment (order): the tab writes 'answered' into the item at the key (desk_mark_answer) and the spawned runner writes its claim about 1 s later (desk_act); a commit in that gap found the review as waiting, so the 30 s window covers the start, and a runner that never started lets the review wait again after it
pub fn review_being_answered(item: &Value) -> bool {
    if desk_claim_live(item, None) {
        return true;
    }
    let fresh = std::fs::metadata(desk_item_path(item)).and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok()).map(|d| d.as_secs_f64() < 30.0).unwrap_or(false);
    truthy(vget(item, "answered")) && fresh
}

pub fn desk_crash_path(session: &str) -> String {
    join(&[&desk_dir(), &format!("_crash_{}.txt", desk_name(session))])
}

/// A desk tab that fails: its error goes to a file the chat's next run reports, and stays on screen until the user presses Enter.
pub fn desk_crash_show(session: &str, text: &str, wait: bool) {
    // Comment (decision): another project's tab ended with '[process exited with code 1]' and no error to read (2026-12-10): a restarted tab's error was drawn on the full-screen view, which the exit wiped
    makedirs(&desk_dir());
    let _ = std::fs::write(desk_crash_path(session), text);
    write_out("\x1b[?25h\x1b[?1049l");
    let lines = splitlines(text.trim_end());
    print(&lines[lines.len().saturating_sub(25)..].join("\n"));
    print(&format!("this error is saved for the chat in {}", desk_crash_path(session)));
    if wait {
        write_out("press Enter to close this tab ");
        let mut s = String::new();
        let _ = std::io::stdin().read_line(&mut s);
    }
}

pub fn desk_crash_since(session: &str, t: f64) -> bool {
    std::fs::metadata(desk_crash_path(session)).and_then(|m| m.modified()).ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64() >= t).unwrap_or(false)
}

/// The error of this chat's desk tab that failed, told once to the chat's next run. -> the line to print, or None.
pub fn desk_crash_note(session: &str) -> Option<String> {
    let p = desk_crash_path(session);
    let text = std::fs::read_to_string(&p).ok()?;
    let told = format!("{p}.told");
    let _ = std::fs::remove_file(&told);
    std::fs::rename(&p, &told).ok()?;
    let last: Vec<String> = splitlines(&text).iter().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    Some(format!("  [DESK] the desk tab of chat {} failed: {} (the whole error: {}); the tab opens again now", session, last.last().map(|s| s.as_str()).unwrap_or("no message"), told))
}

fn launch_value(l: Launch) -> Value {
    match l {
        Launch::Wt => json!("wt"),
        Launch::Explorer => json!("explorer"),
        Launch::Pid(p) => json!(p),
    }
}

/// Describe the item currently running in this chat's desk tab, if any.
pub fn desk_running_label(session: &str) -> Option<String> {
    for item in super::desk::desk_pending(session) {
        if Path::new(&desk_live_path(&item)).exists() && super::deskproxy::desk_claim_live(&item, None) {
            let id = vtext(vget(&item, "id"));
            let summary = super::deskreview::desk_item_summary(&item);
            return Some(if id.is_empty() { summary } else { format!("{id} ({summary})") });
        }
    }
    None
}

/// Clear diagnostic when a live desk tab stays on an older harness stamp after waiting.
pub fn stale_desk_message(session: &str, old_code: &str, new_code: &str, busy_label: Option<&str>) -> String {
    if let Some(label) = busy_label {
        return format!("  [DESK] the desk tab of chat {session} runs an older harness and is busy with {label}, so it will restart when that ends (close it only if stuck)");
    }
    format!("  [DESK] the desk tab of chat {session} runs an older harness (stamp {old_code} != {new_code}) and has not answered yet, so it is probably busy with a run in its own window: it renews itself when that ends. Go on with other work and send this again later; never ask the user to close the tab")
}

fn desk_close_path(session: &str) -> String {
    join(&[&desk_dir(), &format!("_close_{}", desk_name(session))])
}

/// The tab's side: whether the harness asked this very process to close, so that a new tab can take its place.
pub fn desk_close_asked(session: &str) -> bool {
    let p = desk_close_path(session);
    let mine = std::fs::read_to_string(&p).map(|s| s.trim() == std::process::id().to_string()).unwrap_or(false);
    if mine {
        let _ = std::fs::remove_file(&p);
    }
    mine
}

/// Ask the tab with this process id to close, and wait until it has. -> False when it did not answer.
// Comment (invariant): the tab closes itself between two keys and is never stopped from outside: a run at its own console (ssh, a review) has no claim the harness could see, and stopping the tab would cut it off
fn desk_ask_close(session: &str, pid: i64, wait: f64) -> bool {
    let p = desk_close_path(session);
    if std::fs::write(&p, pid.to_string()).is_err() {
        return false;
    }
    let end = now() + wait;
    while now() < end {
        if !pid_alive(pid) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let _ = std::fs::remove_file(&p);
    !pid_alive(pid)
}

#[cfg(test)]
pub static TEST_DESK_OPEN: std::sync::Mutex<Option<Vec<(String, String)>>> = std::sync::Mutex::new(None);

/// Open the chat's desk tab, or find it open. -> a true value when one runs or started, else None.
pub fn desk_open(session: &str, ws: &str) -> Option<Value> {
    #[cfg(test)]
    if let Some(opened) = TEST_DESK_OPEN.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        opened.push((session.to_string(), ws.to_string()));
        return Some(json!(1));
    }
    if let Some(note) = desk_crash_note(session) {
        print(&note);
    }
    let tab = desk_tab_path(session);
    let rec = obj(load_json(Path::new(&tab), json!({})));
    if desk_tab_alive(&rec) {
        let want = desk_code_stamp();
        if vget(&rec, "code") == &want || env_is("LLM_HARNESS_DESK_TEST_TAB", "1") {
            return Some(rec["pid"].clone());
        }
        // Comment (decision): a tab this same program opened as the replacement runs this program whatever stamp it computed; without this, a stamp that never matches refused every script and had the owner close tabs for nothing (2026-12-22)
        let renewed_path = join(&[&desk_dir(), &format!("_renewed_{}.json", desk_name(session))]);
        let renewed = obj(load_json(Path::new(&renewed_path), json!({})));
        if vget(&renewed, "code") == &want && py_float(vget(&rec, "at")) >= py_float(vget(&renewed, "at")) {
            return Some(rec["pid"].clone());
        }
        // Comment (decision): a tab opened before the user's keep installed new code ran the old desk, which took a '@DESK --trust' it did not know as an empty script and reported it run (seen 2026-12-10); an idle tab now restarts itself when the harness changes, and a tab that does not (older, or busy with a run) is never handed a script
        let wait = std::env::var("LLM_HARNESS_DESK_RESTART_WAIT").ok().filter(|v| !v.is_empty()).and_then(|v| v.parse::<f64>().ok()).unwrap_or(10.0);
        let end = now() + wait;
        let mut last_code = vtext(vget(&rec, "code"));
        while now() < end {
            std::thread::sleep(std::time::Duration::from_millis(250));
            let rec = obj(load_json(Path::new(&tab), json!({})));
            last_code = vtext(vget(&rec, "code"));
            // Comment (decision): use desk_tab_alive instead of pid_alive so Antigravity's Windows sandbox recognizes a restarted host tab by its fresh heartbeat (deskproxy.rs)
            if desk_tab_alive(&rec) && vget(&rec, "code") == &want {
                return Some(rec["pid"].clone());
            }
        }
        let busy = desk_running_label(session);
        let rec = obj(load_json(Path::new(&tab), json!({})));
        let can_open = !no_real_tabs() && !env_is("LLM_HARNESS_AGENT", "antigravity");
        if busy.is_some() || !can_open || !desk_ask_close(session, py_int(vget(&rec, "pid")), wait.min(5.0)) {
            println!("{}", stale_desk_message(session, &last_code, &vtext(&want), busy.as_deref()));
            return None;
        }
        let _ = save_json(Path::new(&renewed_path), &json!({"code": want, "at": now()}));
        println!("  [DESK] the desk tab of chat {session} ran an older harness, so it closed and a new one opens in its place");
    }
    if env_is("LLM_HARNESS_DESK_TEST_TAB", "1") {
        return Some(json!("test"));
    }
    // Comment (decision): a test run on the owner's Windows machine (sent from the desk) opened real tabs again and again (2026-12-10); the suite runner sets LLM_HARNESS_NO_REAL_TABS, and no tab or window opens under it
    if no_real_tabs() {
        return None;
    }
    // Comment (decision): inside Antigravity's Windows sandbox, Explorer COM and wt fail and CREATE_BREAKAWAY_FROM_JOB is denied, so spawning a console here flashes and dies when harness.py exits (2026-12-16); the outside-sandbox PreInvocation hook (--new-turn / --hook-turn) opens the desk tab instead
    if env_is("LLM_HARNESS_AGENT", "antigravity") && !crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).any(|a| a == "--new-turn" || a == "--hook-turn") {
        return None;
    }
    // Comment (workaround): Python runs [sys.executable, harness.py, ...]; the Rust harness is its own executable
    let cmd = [engine_cmd(), vec!["--workspace".to_string(), ws.to_string(), "--desk".to_string(), session.to_string()]].concat();
    let env: HashMap<String, String> = std::env::vars().filter(|(k, _)| !DESK_AGENT_ENV.contains(&k.as_str())).collect();
    let wait_tab = |timeout: f64, proc: Option<&mut Child>| -> Option<u32> {
        // Comment (order): wt returns before the tab runs, so the tab counts as open only once its process has written its record; this wait also keeps a second 'wt -w <name>' from opening a second window before the first has taken the name
        let end = now() + timeout;
        let mut proc = proc;
        while now() < end {
            let rec = obj(load_json(Path::new(&tab), json!({})));
            if desk_tab_alive(&rec) {
                return Some(py_int(vget(&rec, "pid")) as u32);
            }
            if let Some(p) = proc.as_mut() {
                if let Ok(Some(st)) = p.try_wait() {
                    if !st.success() {
                        break;
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        None
    };
    let split = desk_join_mode() == "split" && desk_other_tab_alive(session);
    let log = |msg: &str| desk_exit_log(session, msg);
    win_launch_tab(&desk_window_group(ws), session, &cmd, ws, Some(env), !env_is("LLM_HARNESS_DESK_WT", "0"), Some(&wait_tab), Some(&log), split).map(launch_value)
}

/// Untrusted auto-shell on Windows: a script that changes files or git goes to the chat's desk tab; the run waits a while for their answer. -> True when it went there.
pub fn desk_send(p: &mut Value, raw_txt: &str) -> bool {
    let session = vtext(vget(p, "session"));
    if session.is_empty() || !desk_available() {
        return false;
    }
    // Comment (decision): an untrusted chat's own edits come here by themselves, one script after another, and the script is its own explanation; what a chat asks for with @DESK, or a trusted one sends here at all, is a question and says its answer
    if (truthy(vget(p, "desk")) || crate::engine::r1::stubs::trusted()) && desk_unrecommended(p, "this script", false) {
        return true;
    }
    // Comment (order): the footer of this run shows the desk's result only to this session, so the session is named before the run ends here
    name_session(p);
    let ws = cwd();
    // Comment (order): verify/open the desk tab BEFORE writing a fresh queue item; queuing first let an older-stamp tab grab and execute the script during desk_open()'s restart wait, after which desk_open() timed out and desk_send() returned false (emitting a false '[REFUSED] ... Nothing was run')
    let opened = desk_open(&session, &ws).map(|v| truthy(&v)).unwrap_or(false);
    let rec = load_json(Path::new(&desk_tab_path(&session)), json!({}));
    if !opened && desk_tab_alive(if rec.is_object() { &rec } else { &Value::Null }) {
        return false;
    }
    let existing = desk_queued_same(&session, &desk_script(raw_txt, &ws, &session));
    let mut item = match existing {
        Some(i) => {
            print(&desk_same_note(&i));
            i
        }
        None => {
            let mut i = desk_queue(&session, raw_txt, &ws);
            // Comment (decision): another project's chat sent a script whose @RUN was ssh (2026-12-11); only @DESK --run checked for a console program, so it ran in the background with no keyboard, ssh read empty passwords and quit with 255
            if desk_script_console(p) {
                i["console"] = json!(true);
                let _ = save_json(Path::new(&desk_item_path(&i)), &i);
            }
            i
        }
    };
    let mut item = item;
    keep_recommendation(&mut item, p, "");
    if !opened && vget(&item, "unseen").as_bool() != Some(true) {
        item["unseen"] = json!(true);
        let _ = save_json(Path::new(&desk_item_path(&item)), &item);
    }
    if crate::engine::r2::deskguard::desk_waits_unseen(&item, &session, &ws, "this script") {
        return true;
    }
    print(&format!("  [DESK] {}: this script went to the tab 'chat {}' of this project's desk window, which shows it in colour against the files as they are now and asks the user y to run it as them or n to cancel. Nothing ran here.", if truthy(vget(p, "desk")) { "you asked to see this script first (@DESK)" } else { "auto-shell applies file and git changes only as the user" }, session));
    // Comment (decision): owner 2026-12-22: 90s timed out before slow answers or Docker builds finished and dropped auto-wakeup; default to 900s (15 min), still overridable via LLM_HARNESS_DESK_WAIT
    let wait = std::env::var("LLM_HARNESS_DESK_WAIT").ok().filter(|v| !v.is_empty()).and_then(|v| v.parse::<f64>().ok()).unwrap_or(900.0);
    match desk_wait(&item, wait, Some(&ws)) {
        None => print("  -> for the AI: the user has not answered yet; the output (or the cancel) reaches you in a later harness run's footer as THE USER RAN AT THEIR TERMINAL. Go on with reads and plans meanwhile, never send this script again, and never hand the user a script to paste."),
        Some(r) if vget(&r, "state").as_str() == Some("ran") => print(&format!("  [DESK] the user ran it with y (exit {}); {}", py_str(vget(&r, "exit")), if desk_run_recorded(&item) { "its output is in this footer under THE USER RAN AT THEIR TERMINAL" } else { "its output was not recorded: ask the user what it showed" })),
        Some(_) => print("  [DESK] the user cancelled it with n: nothing from this script ran. Ask them what to change."),
    }
    true
}

/// True for a harness command that lets the chat do more on its own (trust, a grant, the allowlist, a skill approval), which the desk marks in red.
pub fn desk_widens(argv: &[String]) -> bool {
    !argv.is_empty() && ((argv[0] == "--trust" && argv.len() > 1 && argv[1] != "review" && argv[1] != "off") || argv[0] == "--grant" || argv[0] == "--agent-allow" || (argv.len() >= 2 && argv[0] == "--skills" && argv[1] == "approve"))
}

/// The desk's view of a harness command: the whole command line, and a red warning when it widens what the chat may do.
pub fn desk_cmd_rows(item: &Value) -> Vec<String> {
    let argv = strs(vget(item, "argv"));
    let mut rows = vec![
        paint("  RUNS THE HARNESS AS YOU, at this console (its own questions are yours to answer):", "1;33"),
        paint(&format!("  {} --workspace '{}' {}", harness_call(if cfg!(windows) { "powershell" } else { "sh" }), py_str(vget(item, "ws")), argv.join(" ")), "1;35"),
    ];
    if desk_widens(&argv) {
        rows.push(paint("  this widens what the chat may do on its own", "1;31"));
    }
    rows
}

/// The file a run started from the desk tab writes its output to as it comes, which the tab follows.
pub fn desk_live_path(item: &Value) -> String {
    format!("{}.live", desk_result_path(item))
}

/// Stop a run the user started with y (the e key in its tab). -> a line for the tab.
pub fn desk_stop_run(item: &Value) -> String {
    // Comment (decision): owner 2026-12-15: a desk run could not be stopped from the tab (y and n waited until it ended); a stopped run is recorded as run with exit "stopped", so the chat hears of it and the script is never offered again for a second y
    let id = py_str(vget(item, "id"));
    let claim = format!("{}.claim", desk_result_path(item));
    if truthy(vget(&obj(load_json(Path::new(&desk_result_path(item)), json!({}))), "state")) {
        return format!("{id} already ended; nothing to stop");
    }
    let pid = std::fs::read_to_string(&claim).map(|s| s.trim().to_string()).unwrap_or_default();
    // Comment (order): a run still starting has no claim yet; writing a result then would let the runner start anyway and overwrite it, so nothing is stopped until the claim names a live process
    let n: i64 = if !pid.is_empty() && pid.chars().all(|c| c.is_ascii_digit()) { pid.parse().unwrap_or(0) } else { -1 };
    if !(n >= 0 && n != std::process::id() as i64 && pid_alive(n)) {
        return format!("{id} is still starting (or ran in this tab's own console); press e again in a moment");
    }
    pid_stop(n);
    desk_record_halt(item, "stopped", "[STOPPED] the user stopped this run with e in the desk tab; below is what it printed before, and a change it was making may be half done");
    format!("stopped {id}; the chat is told at its next harness run")
}

/// Record a run that ended before its runner could as run with exit <word>, its output so far under head, and drop its claim.
pub fn desk_record_halt(item: &Value, word: &str, head: &str) {
    let mut got: Vec<String> = std::fs::read(desk_live_path(item)).map(|b| String::from_utf8_lossy(&b).replace("\r\n", "\n").split('\n').filter(|l| !l.trim().is_empty()).map(|l| l.trim_end_matches(['\r', '\n']).to_string()).collect()).unwrap_or_default();
    got.insert(0, head.to_string());
    let ws = vget(item, "ws");
    let ws = if truthy(ws) { py_str(ws) } else { cwd() };
    let label = format!("{}{}", desk_answer_label(item), if word == "stopped" { ", then stopped by the user" } else { ", then cut off before it ended" });
    let _ = desk_ensure_user_run(item, &ws, &got, &label);
    let out: Vec<String> = got.iter().map(|l| cprefix(l, 300).to_string()).collect();
    let out = out[out.len().saturating_sub(400)..].to_vec();
    let _ = save_json(Path::new(&desk_result_path(item)), &json!({"state": "ran", "exit": word, "at": now(), "output": out}));
    let _ = std::fs::remove_file(format!("{}.claim", desk_result_path(item)));
}

/// Start a queued item's run as a process of its own (--desk-run), detached from the tab. -> True when it started.
pub fn desk_spawn_run(item: &Value, choice: Option<&str>) -> bool {
    // Comment (decision): the owner wanted a run's output appended under its script while the tab stays usable, and a run that a closed tab does not cut off (2026-12-10); the tab only follows the live file
    // Comment (decision): a fully detached runner (DETACHED_PROCESS) has no console, so every console program it started (the harness, git, docker) opened an empty black window of its own (seen 2026-12-10); CREATE_NO_WINDOW gives it a hidden console of its own, which its programs share and which a closed tab does not end
    let mut cmd = [engine_cmd(), vec!["--desk-run".to_string(), abspath(&desk_item_path(item))]].concat();
    cmd.extend(choice.filter(|c| !c.is_empty()).map(String::from));
    let ws = vget(item, "ws");
    let mut c = Command::new(&cmd[0]);
    c.args(&cmd[1..]).env("LLM_HARNESS_NO_RECORD", "1").env("LLM_HARNESS_NO_COPY", "1").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).current_dir(if truthy(ws) { py_str(ws) } else { cwd() });
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000 | 0x00000200);
    }
    #[cfg(unix)]
    unsafe {
        use std::os::unix::process::CommandExt;
        c.pre_exec(|| {
            setsid();
            Ok(())
        });
    }
    c.spawn().is_ok()
}

/// --desk-run <item file> [choice]: run one queued item as the user, its output written line by line to its live file, its result recorded for the chat (desk_act).
pub fn desk_run_cli(path: &str, choice: Option<&str>) {
    let item = load_json(Path::new(path), Value::Null);
    if !item.is_object() || !truthy(vget(&item, "id")) {
        return;
    }
    // Comment (constraint): the desk's folder is found from the project, so the runner enters the item's project before it writes anything
    let ws = vget(&item, "ws");
    if !enter_workspace(Some(if truthy(ws) { py_str(ws) } else { cwd() }.as_str())).is_empty() {
        return;
    }
    let Ok(mut fh) = std::fs::OpenOptions::new().create(true).append(true).open(desk_live_path(&item)) else { return };
    let mut progress = |line: &str| {
        let _ = writeln!(fh, "{line}");
        let _ = fh.flush();
    };
    desk_act(&item, "y", true, choice.filter(|c| !c.is_empty()), Some(&mut progress));
}

// Comment (decision): a refused trust command's '[REFUSED] the sandbox did not start' grayed it as if its hunks had not applied (seen 2026-12-10); only a scorecard line, which names its file's scope, counts
pub static DESK_NOT_APPLIED_RE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^\s*\[(REFUSED|MISMATCH|MALFORMED)\b.*\| Scope: ").unwrap());

/// Whether y runs an item as a process of its own whose output is appended under it in the view; only a whole review opened with y takes the console.
pub fn desk_runs_in_view(item: &Value) -> bool {
    // Comment (decision): --trust from the desk left the full screen and asked for Enter afterwards while a review ran live under its entry (2026-12-10); every script and harness command runs the same way, and a review's choices are its one keys
    !(truthy(vget(item, "console")) || (truthy(vget(item, "argv")) && desk_is_review(item)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_docs_and_memory_wait_for_the_next_review() {
        assert!(docs_only("docs/prototypes/a.html\n.llm_harness/notes.md\n.terminal-only/notes.md\n"));
        for other in ["", "docs/a.md\nrun.cmd\n", "src/docs/a.rs\n", "README.md\n"] {
            assert!(!docs_only(other), "{other:?} opens a review");
        }
    }

    #[test]
    fn rows_and_flags() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert!(desk_widens(&s(&["--trust", "me"])));
        assert!(!desk_widens(&s(&["--trust", "review"])));
        assert!(desk_widens(&s(&["--skills", "approve", "x"])));
        assert!(!desk_widens(&[]));
        let rows = desk_cmd_rows(&json!({"ws": "/p", "argv": ["--grant", "x"]}));
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1], format!("\x1b[1;35m  {} --workspace '/p' --grant x\x1b[0m", harness_call(if cfg!(windows) { "powershell" } else { "sh" })));
        assert!(!rows[1].contains("harness.py --workspace"), "the row names the installed program, not a source file");
    }

    #[test]
    fn flush_opens_a_review_only_for_work_in_it() {
        let yes = || true;
        let no = || false;
        assert_eq!(review_flush_action(false, false, false, yes, yes), FlushAction::Nothing);
        assert_eq!(review_flush_action(true, false, false, yes, no), FlushAction::Empty, "a recommendation for a checkpoint with no commit opens nothing");
        assert_eq!(review_flush_action(false, true, true, yes, no), FlushAction::Empty);
        assert_eq!(review_flush_action(true, false, true, no, no), FlushAction::CommitMissed, "a refused or held commit opens no review of older work");
        assert_eq!(review_flush_action(false, true, false, no, yes), FlushAction::DocsOnly);
        assert_eq!(review_flush_action(true, false, false, no, yes), FlushAction::Open, "a recommendation opens a docs-only review");
        assert_eq!(review_flush_action(false, true, true, no, no), FlushAction::Open);
        let mut checked = false;
        assert_eq!(review_flush_action(false, false, true, || { checked = true; true }, no), FlushAction::Nothing);
        assert!(!checked, "git is not asked when nothing is due");
    }

    #[test]
    fn an_answered_review_clears_what_the_script_asked() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        desk_review_asked();
        desk_review_due();
        desk_review_answered();
        assert!(!REVIEW_ASKED.load(std::sync::atomic::Ordering::SeqCst) && !REVIEW_DUE.load(std::sync::atomic::Ordering::SeqCst));
        desk_review_due();
        assert!(REVIEW_DUE.swap(false, std::sync::atomic::Ordering::SeqCst), "a commit after the answer is due again");
    }

    #[test]
    fn not_applied_lines_and_view() {
        assert!(DESK_NOT_APPLIED_RE.is_match("  [MISMATCH] /a.rs | Scope: TOP | x"));
        assert!(!DESK_NOT_APPLIED_RE.is_match("  [REFUSED] the sandbox did not start"));
        assert!(!desk_runs_in_view(&json!({"console": true})));
        assert!(desk_runs_in_view(&json!({})));
    }

    #[cfg(unix)]
    #[test]
    fn a_tab_closes_itself_when_asked_and_is_never_stopped() {
        // Comment (constraint): the desk suites move the shared folder for a while, so without their lock the tab and the request used different folders
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        makedirs(&desk_dir());
        let p = desk_close_path("closer");
        let mut tab = Command::new("sh").args(["-c", "while [ \"$(cat \"$0\" 2>/dev/null)\" != \"$$\" ]; do sleep 0.05; done", &p]).spawn().unwrap();
        let pid = tab.id() as i64;
        let reap = std::thread::spawn(move || tab.wait().unwrap());
        assert!(desk_ask_close("closer", pid, 10.0));
        assert!(reap.join().unwrap().success());
        let mut busy = Command::new("sleep").arg("30").spawn().unwrap();
        assert!(!desk_ask_close("closer", busy.id() as i64, 0.5), "a tab that does not answer is reported");
        assert!(busy.try_wait().unwrap().is_none() && !Path::new(&p).exists(), "and left running, with the request withdrawn");
        busy.kill().unwrap();
        let _ = busy.wait();
        std::fs::write(&p, "1").unwrap();
        assert!(!desk_close_asked("closer") && Path::new(&p).exists(), "a request to another process is not this tab's");
        std::fs::write(&p, std::process::id().to_string()).unwrap();
        assert!(desk_close_asked("closer") && !desk_close_asked("closer"));
    }

    #[test]
    fn stale_desk_message_distinguishes_busy_and_stamp_mismatch() {
        let busy = stale_desk_message("s1", "old", "new", Some("item-1 (run)"));
        assert!(busy.contains("older harness") && busy.contains("busy with item-1 (run)"));
        let stuck = stale_desk_message("s1", "old-stamp", "new-stamp", None);
        assert!(stuck.contains("older harness") && stuck.contains("old-stamp != new-stamp") && stuck.contains("never ask the user to close"));
    }

    #[test]
    fn desk_send_opens_tab_before_queuing() {
        let src = include_str!("deskopen.rs");
        let body = src.split("pub fn desk_send(").nth(1).expect("desk_send defined");
        let open_pos = body.find("desk_open(&session, &ws)").expect("desk_open call");
        let queue_pos = body.find("desk_queue(&session, raw_txt, &ws)").expect("desk_queue call");
        assert!(open_pos < queue_pos, "desk_open must run before desk_queue so an older tab cannot pick up a refused item");
    }
}
