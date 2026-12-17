// /llm_harness/rust/crates/harness-git/src/worktree.rs
//! Worktree-isolated `--trust` checkpoints so starting trust for one session never
//! switches the shared root checkout's branch while sibling sessions hold files.

use crate::scope::SessionRegistry;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Returns `true` when another session besides `me` currently holds a write scope,
/// meaning `--trust` should isolate its checkpoint branch in a dedicated worktree.
pub fn should_isolate_trust_worktree(reg: &SessionRegistry, me: &str) -> bool {
    reg.sessions
        .iter()
        .any(|(name, rec)| name != me && rec.scope.as_ref().map(|s| !s.paths.is_empty()).unwrap_or(false))
}

/// Create a dedicated git worktree for a trust checkpoint branch under `.git/llm_harness/worktrees/<branch_slug>`.
pub fn create_trust_worktree(
    repo_root: &Path,
    branch_name: &str,
) -> Result<PathBuf, String> {
    let slug = branch_name.replace('/', "-");
    let wt_path = repo_root
        .join(".git")
        .join("llm_harness")
        .join("worktrees")
        .join(slug);
    if let Some(parent) = wt_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("create worktrees parent failed: {e}"))?;
    }
    let out = Command::new("git")
        .args(["worktree", "add", "-b", branch_name])
        .arg(&wt_path)
        .current_dir(repo_root)
        .output()
        .map_err(|e| format!("failed to launch git worktree add: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git worktree add failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(wt_path)
}

/// Remove a previously created trust worktree cleanly.
pub fn remove_trust_worktree(repo_root: &Path, wt_path: &Path) -> Result<(), String> {
    let out = Command::new("git")
        .args(["worktree", "remove", "--force"])
        .arg(wt_path)
        .current_dir(repo_root)
        .output()
        .map_err(|e| format!("failed to launch git worktree remove: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git worktree remove failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn isolates_trust_worktree_when_sibling_holds_scope() {
        let mut reg = SessionRegistry::default();
        reg.claim_scope("ui-advisor", "prototypes", &["/docs/prototypes/app_preview.html".into()])
            .unwrap();
        assert!(should_isolate_trust_worktree(&reg, "readme-roles"));
        assert!(!should_isolate_trust_worktree(&reg, "ui-advisor"));

        let dir = std::env::temp_dir().join(format!("harness-wt-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for args in [
            vec!["init"],
            vec!["config", "user.email", "t@example.com"],
            vec!["config", "user.name", "Test"],
        ] {
            Command::new("git").args(&args).current_dir(&dir).output().unwrap();
        }
        fs::write(dir.join("a.txt"), "1\n").unwrap();
        Command::new("git").args(["add", "a.txt"]).current_dir(&dir).output().unwrap();
        Command::new("git").args(["commit", "-m", "init"]).current_dir(&dir).output().unwrap();

        let wt = create_trust_worktree(&dir, "trust/readme-roles-test").unwrap();
        assert!(wt.join("a.txt").is_file());
        remove_trust_worktree(&dir, &wt).unwrap();
        assert!(!wt.exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
