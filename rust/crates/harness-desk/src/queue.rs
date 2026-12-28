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

pub use harness_core::storage::{own_state_dir, shared_state_dir};

/// The other checkouts of this repository, each with its state folder: the main folder first, then the worktrees whose folder still exists.
pub fn sibling_checkouts(workspace: &Path) -> Vec<(PathBuf, PathBuf)> {
    if !workspace.join(".git").exists() {
        return Vec::new();
    }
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
    all.into_iter().filter(|(_, git)| git.canonicalize().ok() != own).map(|(folder, git)| (folder, harness_core::storage::git_state_subdir(&git))).collect()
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
    harness_core::storage::make_dirs(&dir).map_err(|e| format!("create desk queue dir failed: {e}"))?;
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


/// Append a completed desk/user action to `.git/llm_harness/desk_done.jsonl` so any
/// `@WAIT_MSG inbox` listener wakes up.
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
    harness_core::storage::make_dirs(&dir).map_err(|e| format!("create desk_done dir failed: {e}"))?;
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
        let done = fs::read_to_string(shared_state_dir(&dir).join("desk_done.jsonl")).unwrap();
        assert!(done.contains("--run echo hi") && done.contains("\"approved\":true"));
        let _ = fs::remove_dir_all(&dir);
    }
}
