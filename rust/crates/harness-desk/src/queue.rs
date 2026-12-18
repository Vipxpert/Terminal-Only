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

pub fn queue_dir(workspace: &Path) -> PathBuf {
    workspace
        .join(".git")
        .join("llm_harness")
        .join("desk")
        .join("queue")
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

/// List pending desk items sorted by creation time.
pub fn list_pending(workspace: &Path) -> Vec<DeskItem> {
    let dir = queue_dir(workspace);
    let Ok(rd) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Ok(raw) = fs::read_to_string(&p) {
            if let Ok(item) = serde_json::from_str::<DeskItem>(&raw) {
                items.push(item);
            }
        }
    }
    items.sort_by_key(|i| i.created_ms);
    items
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
}
