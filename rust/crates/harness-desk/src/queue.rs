// /llm_harness/rust/crates/harness-desk/src/queue.rs
//! Disk-backed desk queue (`.git/llm_harness/desk/queue/*.json`) for `@DESK` items.

use harness_core::hunk::write_atomic;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskItem {
    pub id: String,
    pub session: String,
    pub command: String,
    pub is_script: bool,
    pub created_ms: u128,
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// A checkout's own harness state (its chats): <git folder>/llm_harness.
// Comment (constraint): in a worktree .git is a file naming the real folder, so a path joined onto it never exists and the page showed no chats and no requests there
pub fn own_state_dir(workspace: &Path) -> PathBuf {
    git_folder(workspace).join("llm_harness")
}

/// The state every checkout of a repository shares (the desk): <common git folder>/llm_harness.
pub fn shared_state_dir(workspace: &Path) -> PathBuf {
    let own = git_folder(workspace);
    match fs::read_to_string(own.join("commondir")) {
        Ok(rel) => own.join(rel.trim()).join("llm_harness"),
        Err(_) => own.join("llm_harness"),
    }
}

/// The other checkouts of this repository, each with its state folder: the main folder first, then the worktrees whose folder still exists.
pub fn sibling_checkouts(workspace: &Path) -> Vec<(PathBuf, PathBuf)> {
    let shared = shared_state_dir(workspace);
    let Some(common) = shared.parent().and_then(|c| c.canonicalize().ok()) else { return Vec::new() };
    let own = own_state_dir(workspace).parent().and_then(|c| c.canonicalize().ok());
    // Comment (constraint): canonicalize gives Windows paths a \\?\ prefix, which git and the page should not see
    let plain = |p: &Path| PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\"));
    let mut all: Vec<(PathBuf, PathBuf)> = common.parent().map(|main| (plain(main), common.clone())).into_iter().collect();
    let mut trees: Vec<PathBuf> = fs::read_dir(common.join("worktrees")).into_iter().flatten().flatten().map(|e| e.path()).collect();
    trees.sort();
    for t in trees {
        let Ok(dot) = fs::read_to_string(t.join("gitdir")) else { continue };
        let dot = t.join(dot.trim());
        if let Some(folder) = dot.parent().filter(|_| dot.exists()) {
            all.push((folder.to_path_buf(), t));
        }
    }
    all.into_iter().filter(|(_, git)| git.canonicalize().ok() != own).map(|(folder, git)| (folder, git.join("llm_harness"))).collect()
}

fn git_folder(workspace: &Path) -> PathBuf {
    let dot = workspace.join(".git");
    let named = if dot.is_file() { fs::read_to_string(&dot).ok() } else { None };
    match named.as_deref().and_then(|t| t.trim().strip_prefix("gitdir:")) {
        Some(p) => workspace.join(p.trim()),
        None => dot,
    }
}

pub fn queue_dir(workspace: &Path) -> PathBuf {
    shared_state_dir(workspace).join("desk").join("queue")
}

/// Enqueue a `@DESK` item on disk and return the saved `DeskItem`.
pub fn enqueue_item(
    workspace: &Path,
    session: &str,
    command: &str,
    is_script: bool,
) -> Result<DeskItem, String> {
    let dir = queue_dir(workspace);
    fs::create_dir_all(&dir).map_err(|e| format!("create desk queue dir failed: {e}"))?;
    let ts = now_ms();
    let id = format!("{ts}-{}", std::process::id());
    let item = DeskItem {
        id: id.clone(),
        session: session.to_string(),
        command: command.trim().to_string(),
        is_script,
        created_ms: ts,
    };
    let path = dir.join(format!("{id}.json"));
    let json = serde_json::to_string_pretty(&item)
        .map_err(|e| format!("serialize desk item failed: {e}"))?;
    write_atomic(&path, json.as_bytes())?;
    Ok(item)
}

/// List pending desk items sorted by creation time across both `desk/queue/*.json`
/// and live `.git/llm_harness/desk/<session>.<id>.json` files without `.done.json`.
pub fn list_pending(workspace: &Path) -> Vec<DeskItem> {
    let mut items = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    if let Ok(rd) = fs::read_dir(queue_dir(workspace)) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Ok(raw) = fs::read_to_string(&p) {
                if let Ok(item) = serde_json::from_str::<DeskItem>(&raw) {
                    seen.insert(item.id.clone());
                    items.push(item);
                }
            }
        }
    }
    let desk_dir = shared_state_dir(workspace).join("desk");
    if let Ok(rd) = fs::read_dir(&desk_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let Some(fname) = p.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !fname.ends_with(".json") || fname.ends_with(".done.json") {
                continue;
            }
            let stem = fname.trim_end_matches(".json");
            if desk_dir.join(format!("{stem}.done.json")).exists() {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&p) else {
                continue;
            };
            let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
                continue;
            };
            let id = val
                .get("id")
                .and_then(|x| x.as_str())
                .unwrap_or(stem)
                .to_string();
            if !seen.insert(id.clone()) {
                continue;
            }
            let session = val
                .get("session")
                .and_then(|x| x.as_str())
                .unwrap_or("session")
                .to_string();
            let script = val.get("script").and_then(|x| x.as_str()).filter(|s| !s.trim().is_empty());
            // Comment (decision): a queued harness command (@DESK --trust <session>) is kept as argv, which the menu and the page skipped, so the user could answer it only in the desk tab (2026-12-22)
            let argv = live_argv(&val).join(" ");
            let command = script
                .or_else(|| val.get("command").and_then(|x| x.as_str()))
                .unwrap_or(&argv)
                .trim()
                .to_string();
            if command.is_empty() {
                continue;
            }
            let at_raw = val.get("at").and_then(|x| x.as_f64()).unwrap_or(0.0);
            let created_ms = if at_raw > 10_000_000_000.0 {
                at_raw as u128
            } else if at_raw > 0.0 {
                (at_raw * 1000.0) as u128
            } else {
                0
            };
            items.push(DeskItem {
                id,
                session,
                command,
                is_script: script.is_some(),
                created_ms,
            });
        }
    }
    items.sort_by_key(|i| i.created_ms);
    items
}

/// The harness options a chat queued with @DESK, [] for a script.
pub fn live_argv(item: &serde_json::Value) -> Vec<String> {
    item.get("argv").and_then(|a| a.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

/// The harness options of the waiting item with this id, [] when it is a script or gone.
pub fn queued_argv(workspace: &Path, session: &str, id: &str) -> Vec<String> {
    let dir = shared_state_dir(workspace).join("desk");
    [format!("{session}.{id}.json"), format!("{id}.json")].iter().find_map(|n| serde_json::from_str::<serde_json::Value>(&fs::read_to_string(dir.join(n)).ok()?).ok()).map(|v| live_argv(&v)).unwrap_or_default()
}

fn mark_live_desk_done(workspace: &Path, id: &str, approved: bool, exit_code: i32) {
    let desk_dir = shared_state_dir(workspace).join("desk");
    let Ok(rd) = fs::read_dir(&desk_dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        let Some(fname) = p.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !fname.ends_with(".json") || fname.ends_with(".done.json") {
            continue;
        }
        let stem = fname.trim_end_matches(".json");
        if stem == id || stem.ends_with(&format!(".{id}")) {
            let done_path = desk_dir.join(format!("{stem}.done.json"));
            if !done_path.exists() {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs_f64())
                    .unwrap_or(0.0);
                let done_json = serde_json::json!({
                    "state": if approved { "ran" } else { "denied" },
                    "exit": exit_code,
                    "at": now,
                    "output": [if approved { "Approved in --desk-watch" } else { "Denied in --desk-watch" }],
                });
                let _ = write_atomic(&done_path, done_json.to_string().as_bytes());
            }
            break;
        }
    }
}

/// Remove every queued `--trust review`, once the checkpoint they all ask about has been answered.
pub fn clear_review_items(workspace: &Path, approved: bool) {
    for item in list_pending(workspace) {
        if !item.command.starts_with("--trust review") {
            continue;
        }
        let qfile = queue_dir(workspace).join(format!("{}.json", item.id));
        if qfile.is_file() {
            let _ = fs::remove_file(&qfile);
        } else {
            mark_live_desk_done(workspace, &item.id, approved, 0);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeskWaitOutcome {
    Completed,
    /// Timed out waiting inline; caller should auto-arm a background `@WAIT_MSG inbox` wakeup.
    TimedOutArmWakeup,
}

/// Check whether `item_id` has been consumed by the desk tab; if still pending after timeout,
/// returns `TimedOutArmWakeup` so the chat automatically arms a background completion listener.
pub fn check_wait_outcome(workspace: &Path, item_id: &str) -> DeskWaitOutcome {
    let pending = list_pending(workspace);
    if pending.iter().any(|i| i.id == item_id) {
        DeskWaitOutcome::TimedOutArmWakeup
    } else {
        DeskWaitOutcome::Completed
    }
}

/// Decide whether a recorded user terminal/desk run should wake `session`'s `@WAIT_MSG inbox`.
/// Fixes the legacy Python bug where `--trust review` (recorded without `--trust <me>`) never woke the listener.
pub fn inbox_should_wake(me: &str, run_session: Option<&str>, run_label: &str) -> bool {
    if let Some(s) = run_session {
        if s == me {
            return true;
        }
    }
    let trust_me = format!("--trust {me}");
    let role_me = format!("--session-role {me}");
    run_label.contains(&trust_me)
        || run_label.contains("--trust review")
        || run_label.contains(&role_me)
        || run_label.contains("--grant")
        || run_label.contains("--release")
        || run_label.contains("--unbrake")
}

/// Poll `.git/llm_harness/desk_done.jsonl` for up to `timeout` waiting for a new completed
/// desk/user run that satisfies `inbox_should_wake(session, ...)` (such as `--trust review`).
pub fn wait_for_inbox(
    workspace: &Path,
    session: &str,
    timeout: std::time::Duration,
) -> Option<String> {
    let done_path = shared_state_dir(workspace).join("desk_done.jsonl");
    let baseline = fs::read_to_string(&done_path)
        .map(|s| s.lines().count())
        .unwrap_or(0);
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if let Ok(raw) = fs::read_to_string(&done_path) {
            for line in raw.lines().skip(baseline) {
                let t = line.trim();
                if t.is_empty() {
                    continue;
                }
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(t) {
                    let r_sess = v.get("session").and_then(|x| x.as_str());
                    let label = v
                        .get("label")
                        .or_else(|| v.get("command"))
                        .and_then(|x| x.as_str())
                        .unwrap_or(t);
                    if inbox_should_wake(session, r_sess, label) {
                        return Some(label.to_string());
                    }
                } else if inbox_should_wake(session, None, t) {
                    return Some(t.to_string());
                }
            }
        }
        if std::time::Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(80));
    }
}

/// Best-effort trigger for a Windows Terminal desk watcher tab when an auto-shell chat
/// queues a desk item. No-op in headless/non-Windows environments or when `LLM_HARNESS_NO_DESK_SPAWN=1`.
pub fn try_launch_desk_tab(workspace: &Path, session: &str) -> bool {
    if std::env::var("LLM_HARNESS_NO_DESK_SPAWN").ok().as_deref() == Some("1") {
        return false;
    }
    #[cfg(windows)]
    {
        let exe = std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "llm_harness".to_string());
        let title = format!("chat {session}");
        let ws = workspace.display().to_string();
        return std::process::Command::new("wt.exe")
            .args([
                "-w",
                "llm_harness",
                "nt",
                "--title",
                &title,
                &exe,
                "--workspace",
                &ws,
                "--desk-watch",
            ])
            .spawn()
            .is_ok();
    }
    #[cfg(not(windows))]
    {
        let _ = (workspace, session);
        false
    }
}

/// Append a completed desk/user action to `.git/llm_harness/desk_done.jsonl` so any
/// `@WAIT_MSG inbox` listener wakes up immediately via `inbox_should_wake()`.
pub fn append_desk_done(
    workspace: &Path,
    session: Option<&str>,
    item_id: &str,
    label: &str,
    approved: bool,
    exit_code: i32,
) -> Result<(), String> {
    use std::io::Write;
    let dir = shared_state_dir(workspace);
    fs::create_dir_all(&dir).map_err(|e| format!("create desk_done dir failed: {e}"))?;
    let path = dir.join("desk_done.jsonl");
    let rec = serde_json::json!({
        "session": session,
        "id": item_id,
        "label": label,
        "approved": approved,
        "exit": exit_code,
        "at": SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    });
    let mut fh = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| format!("open desk_done.jsonl failed: {e}"))?;
    writeln!(fh, "{rec}").map_err(|e| format!("write desk_done.jsonl failed: {e}"))
}

/// Process all currently pending desk queue items interactively (`y` approve / `n` deny / `q` quit),
/// removing handled items and recording completions to `desk_done.jsonl` to wake inbox listeners.
pub fn process_pending_desk_with_io<R, W, F>(
    workspace: &Path,
    input: &mut R,
    out: &mut W,
    mut on_approve: F,
) -> Result<usize, String>
where
    R: std::io::BufRead,
    W: std::io::Write,
    F: FnMut(&DeskItem) -> Result<i32, String>,
{
    let items = list_pending(workspace);
    if items.is_empty() {
        writeln!(out, "  nothing waits for your answer").map_err(|e| e.to_string())?;
        return Ok(0);
    }
    let mut handled = 0usize;
    let qdir = queue_dir(workspace);
    for item in items {
        let review = item.command.starts_with("--trust review");
        // Comment (invariant): settling one review clears every queued review of that checkpoint, so a later one in this snapshot must not ask again (after keep-and-continue it would ask about the new, empty checkpoint)
        if review && !list_pending(workspace).iter().any(|i| i.id == item.id) {
            continue;
        }
        writeln!(
            out,
            "\n=== DESK WAITS FOR YOU ({}) [session: {}] ===\n  {}",
            item.id, item.session, item.command
        )
        .map_err(|e| e.to_string())?;
        if review {
            // Comment (decision): 2026-12-22: y on a queued review used to answer it with k, merging trusted work nobody had been shown; the review now lists its commits and takes the user's own k/c/d/r, and only a real answer clears it
            match crate::trust::run_trust_review_with_io(workspace, input, out) {
                Ok(msg) if msg.starts_with("no active") => {
                    clear_review_items(workspace, false);
                    append_desk_done(workspace, Some(&item.session), &item.id, "--trust review (nothing left to review)", false, 0)?;
                    writeln!(out, "  [DESK DONE] {} (nothing left to review)", item.id).map_err(|e| e.to_string())?;
                    handled += 1;
                }
                Ok(_) if list_pending(workspace).iter().any(|i| i.id == item.id) => {
                    writeln!(out, "  [DESK] the review still waits for your answer").map_err(|e| e.to_string())?;
                }
                Ok(_) => {
                    writeln!(out, "  [DESK DONE] {} (exit 0)", item.id).map_err(|e| e.to_string())?;
                    handled += 1;
                }
                Err(e) => {
                    writeln!(out, "  [DESK] {e}; the review still waits for your answer").map_err(|e| e.to_string())?;
                }
            }
            continue;
        }
        write!(out, "approve? (y/n/q): ").map_err(|e| e.to_string())?;
        out.flush().map_err(|e| e.to_string())?;
        let mut line = String::new();
        let n = input.read_line(&mut line).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        let ans = line.trim().to_ascii_lowercase();
        if ans == "q" || ans == "quit" {
            break;
        }
        if ans == "y" || ans == "yes" {
            let code = match on_approve(&item) {
                Ok(c) => c,
                Err(e) => {
                    writeln!(out, "  [DESK RUN ERROR] {e}").map_err(|e| e.to_string())?;
                    1
                }
            };
            let qfile = qdir.join(format!("{}.json", item.id));
            if qfile.is_file() {
                let _ = fs::remove_file(&qfile);
            } else {
                mark_live_desk_done(workspace, &item.id, true, code);
            }
            append_desk_done(
                workspace,
                Some(&item.session),
                &item.id,
                &item.command,
                true,
                code,
            )?;
            writeln!(out, "  [DESK DONE] {} (exit {code})", item.id).map_err(|e| e.to_string())?;
            handled += 1;
        } else if ans == "n" || ans == "no" {
            let qfile = qdir.join(format!("{}.json", item.id));
            if qfile.is_file() {
                let _ = fs::remove_file(&qfile);
            } else {
                mark_live_desk_done(workspace, &item.id, false, 1);
            }
            append_desk_done(
                workspace,
                Some(&item.session),
                &item.id,
                &item.command,
                false,
                1,
            )?;
            writeln!(out, "  [DESK DENIED] {}", item.id).map_err(|e| e.to_string())?;
            handled += 1;
        }
    }
    Ok(handled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enqueues_and_lists_desk_items() {
        let dir = std::env::temp_dir().join(format!("harness-desk-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let item = enqueue_item(&dir, "s1", "--trust review", false).unwrap();
        let pending = list_pending(&dir);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].id, item.id);
        assert_eq!(pending[0].command, "--trust review");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn inbox_wakes_on_trust_review_and_session_runs() {
        assert!(inbox_should_wake("rust-infra", None, "the chat's script (--trust review), answered with p"));
        assert!(inbox_should_wake("rust-infra", None, "--trust rust-infra --sandbox rust:1"));
        assert!(inbox_should_wake("rust-infra", Some("rust-infra"), "manual script"));
        assert!(!inbox_should_wake("rust-infra", Some("other"), "manual script"));
    }

    #[test]
    fn wait_for_inbox_wakes_immediately_on_trust_review_completion() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("lh_inbox_wake_{nanos}"));
        let done_dir = dir.join(".git").join("llm_harness");
        fs::create_dir_all(&done_dir).unwrap();
        let done_file = done_dir.join("desk_done.jsonl");
        fs::write(&done_file, "").unwrap();

        let writer_path = done_file.clone();
        let handle = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(120));
            let line = "{\"session\":null,\"label\":\"--trust review answered with p\"}\n";
            let _ = fs::write(&writer_path, line);
        });

        let started = std::time::Instant::now();
        let woke = wait_for_inbox(&dir, "rust-infra", std::time::Duration::from_secs(3));
        handle.join().unwrap();
        assert_eq!(woke.as_deref(), Some("--trust review answered with p"));
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn desk_watcher_approves_item_clears_queue_and_records_done() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("lh_desk_watch_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        enqueue_item(&dir, "rust-infra", "--run echo hi", false).unwrap();
        assert_eq!(list_pending(&dir).len(), 1);

        let mut input = std::io::Cursor::new(b"y\n".to_vec());
        let mut out = Vec::new();
        let mut ran_cmd = String::new();
        let count = process_pending_desk_with_io(&dir, &mut input, &mut out, |item| {
            ran_cmd = item.command.clone();
            Ok(0)
        })
        .unwrap();
        assert_eq!(count, 1);
        assert_eq!(ran_cmd, "--run echo hi");
        assert!(list_pending(&dir).is_empty());
        let done = fs::read_to_string(dir.join(".git").join("llm_harness").join("desk_done.jsonl")).unwrap();
        assert!(done.contains("--run echo hi") && done.contains("\"approved\":true"));
        let _ = fs::remove_dir_all(&dir);
    }
}
