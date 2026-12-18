// /llm_harness/rust/crates/harness-git/src/git.rs
//! Subprocess git wrapper with pre-flight path validation for `@GIT_STATUS` and `@GIT_COMMIT`.

use std::path::Path;
use std::process::Command;

fn run_git(ws: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(ws)
        .output()
        .map_err(|e| format!("failed to launch git: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    if out.status.success() {
        Ok(stdout)
    } else {
        Err(format!("git {} failed: {}", args.join(" "), stderr.trim()))
    }
}

pub fn git_current_branch(ws: &Path) -> Result<String, String> {
    Ok(run_git(ws, &["rev-parse", "--abbrev-ref", "HEAD"])?.trim().to_string())
}

pub fn git_head_sha(ws: &Path) -> Result<String, String> {
    Ok(run_git(ws, &["rev-parse", "--short", "HEAD"])?.trim().to_string())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusEntry {
    pub xy: String,
    pub path: String,
}

pub fn git_status_porcelain(ws: &Path) -> Result<Vec<StatusEntry>, String> {
    let raw = run_git(ws, &["status", "--porcelain"])?;
    let mut out = Vec::new();
    for line in raw.lines() {
        if line.len() < 4 {
            continue;
        }
        let xy = line[..2].to_string();
        let path = line[3..].trim().trim_matches('"').replace('\\', "/");
        out.push(StatusEntry { xy, path });
    }
    Ok(out)
}

/// Stage only the explicitly listed `paths` and create a commit, returning the new short SHA.
pub fn git_commit_paths(ws: &Path, message: &str, paths: &[String]) -> Result<String, String> {
    if paths.is_empty() {
        return Err("@GIT_COMMIT requires at least one path".to_string());
    }
    let clean: Vec<String> = paths
        .iter()
        .map(|p| p.trim().trim_start_matches('/').replace('\\', "/"))
        .filter(|p| !p.is_empty())
        .collect();
    if clean.is_empty() {
        return Err("@GIT_COMMIT path list is empty".to_string());
    }
    let mut add_args = vec!["add", "--"];
    let refs: Vec<&str> = clean.iter().map(|s| s.as_str()).collect();
    add_args.extend(refs.iter().copied());
    run_git(ws, &add_args)?;

    let mut commit_args = vec!["commit", "-m", message, "--"];
    commit_args.extend(refs.iter().copied());
    run_git(ws, &commit_args)?;
    git_head_sha(ws)
}

/// Return `git diff --stat` (optionally scoped to `path`).
pub fn git_diff_stat(ws: &Path, path: Option<&str>) -> Result<String, String> {
    let mut args = vec!["diff", "--stat"];
    if let Some(p) = path.filter(|s| !s.trim().is_empty()) {
        args.push("--");
        args.push(p.trim().trim_start_matches('/'));
    }
    run_git(ws, &args)
}

pub fn git_log_oneline(ws: &Path, count: usize) -> Result<Vec<String>, String> {
    let n = format!("-n{}", count.max(1));
    let raw = run_git(ws, &["log", &n, "--oneline"])?;
    Ok(raw.lines().map(|l| l.to_string()).collect())
}

pub fn git_create_branch(ws: &Path, name: &str) -> Result<(), String> {
    run_git(ws, &["checkout", "-b", name.trim()])?;
    Ok(())
}

pub fn git_pull_ff(ws: &Path) -> Result<String, String> {
    run_git(ws, &["pull", "--ff-only"])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn status_and_commit_paths_in_temp_repo() {
        let dir = std::env::temp_dir().join(format!("harness-git-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        run_git(&dir, &["init"]).unwrap();
        run_git(&dir, &["config", "user.email", "test@example.com"]).unwrap();
        run_git(&dir, &["config", "user.name", "Test"]).unwrap();
        fs::write(dir.join("a.txt"), "hello\n").unwrap();

        let st = git_status_porcelain(&dir).unwrap();
        assert_eq!(st.len(), 1);
        assert_eq!(st[0].path, "a.txt");

        let sha = git_commit_paths(&dir, "feat: add a", &["/a.txt".into()]).unwrap();
        assert!(!sha.is_empty());
        assert!(git_status_porcelain(&dir).unwrap().is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
