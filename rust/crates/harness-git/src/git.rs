// /llm_harness/rust/crates/harness-git/src/git.rs
//! The branch and the changed files of a project, asked of git for the web page.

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


#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn status_in_temp_repo() {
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

        run_git(&dir, &["add", "a.txt"]).unwrap();
        run_git(&dir, &["commit", "-m", "feat: add a"]).unwrap();
        assert!(!git_current_branch(&dir).unwrap().is_empty());
        assert!(git_status_porcelain(&dir).unwrap().is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
