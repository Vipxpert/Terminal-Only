// /llm_harness/rust/crates/harness-fs/src/edit.rs
//! File mutation & undo-journal primitives (`@DELETE_FILE`, `@RENAME`,
//! `@NEW_FILE /dst from /src | start | stop`, and pre-edit `@UNDO` snapshots).

use harness_core::hunk::write_atomic;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

fn clean_rel(rel: &str) -> Result<PathBuf, String> {
    let trimmed = rel.trim().trim_start_matches('/');
    if trimmed.is_empty() || trimmed.contains("..") {
        return Err(format!("unsafe relative path: {rel}"));
    }
    Ok(PathBuf::from(trimmed))
}

/// Move a deleted file into the recycle bin (`trash_dir`) rather than hard-deleting it.
pub fn apply_file_delete(workspace: &Path, rel: &str, trash_dir: &Path) -> Result<PathBuf, String> {
    let r = clean_rel(rel)?;
    let src = workspace.join(&r);
    if !src.is_file() {
        return Err(format!("@DELETE_FILE target does not exist: {rel}"));
    }
    let dst = trash_dir.join(&r);
    if let Some(p) = dst.parent() {
        fs::create_dir_all(p).map_err(|e| format!("create trash dir failed: {e}"))?;
    }
    fs::rename(&src, &dst).or_else(|_| {
        fs::copy(&src, &dst)
            .and_then(|_| fs::remove_file(&src))
            .map_err(|e| format!("move to trash failed: {e}"))
    })?;
    Ok(dst)
}

/// Rename/move a file within `workspace`, refusing to overwrite an existing target.
pub fn apply_file_rename(workspace: &Path, from_rel: &str, to_rel: &str) -> Result<(), String> {
    let src = workspace.join(clean_rel(from_rel)?);
    let dst = workspace.join(clean_rel(to_rel)?);
    if !src.exists() {
        return Err(format!("@RENAME source does not exist: {from_rel}"));
    }
    if dst.exists() {
        return Err(format!("@RENAME target already exists: {to_rel}"));
    }
    if let Some(p) = dst.parent() {
        fs::create_dir_all(p).map_err(|e| format!("create parent dir failed: {e}"))?;
    }
    fs::rename(&src, &dst).map_err(|e| format!("rename failed: {e}"))
}

/// `@NEW_FILE /dst from /src | start | stop`: copy a whole file or a 1-based line range.
pub fn apply_new_file_from(
    workspace: &Path,
    dst_rel: &str,
    src_rel: &str,
    start: &str,
    stop: &str,
) -> Result<usize, String> {
    let src = workspace.join(clean_rel(src_rel)?);
    let dst = workspace.join(clean_rel(dst_rel)?);
    if dst.exists() {
        return Err(format!("@NEW_FILE target already exists: {dst_rel}"));
    }
    let raw = fs::read_to_string(&src).map_err(|e| format!("read source failed: {e}"))?;
    let eol = if raw.contains("\r\n") { "\r\n" } else { "\n" };
    let lines: Vec<&str> = raw.lines().collect();
    let (lo, hi) = if start.is_empty() && stop.is_empty() {
        (1usize, lines.len())
    } else {
        let s: usize = start
            .parse()
            .map_err(|_| format!("invalid start line: {start}"))?;
        let e: usize = if stop.is_empty() {
            lines.len()
        } else {
            stop.parse()
                .map_err(|_| format!("invalid stop line: {stop}"))?
        };
        if s == 0 || e < s || e > lines.len() {
            return Err(format!("line range {s}..={e} out of bounds 1..={}", lines.len()));
        }
        (s, e)
    };
    let slice = &lines[lo - 1..hi];
    let mut out = slice.join(eol);
    if !out.is_empty() {
        out.push_str(eol);
    }
    write_atomic(&dst, out.as_bytes())?;
    Ok(slice.len())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UndoSnapshot {
    pub script_num: u64,
    /// Map of relative path -> `Some(previous_content)` or `None` if file did not exist before.
    pub files: BTreeMap<String, Option<String>>,
}

pub fn save_undo_snapshot(history_dir: &Path, snap: &UndoSnapshot) -> Result<PathBuf, String> {
    fs::create_dir_all(history_dir).map_err(|e| format!("create history dir failed: {e}"))?;
    let path = history_dir.join(format!("{}.json", snap.script_num));
    let text = serde_json::to_string_pretty(snap).map_err(|e| format!("serialize failed: {e}"))?;
    write_atomic(&path, text.as_bytes())?;
    Ok(path)
}

pub fn restore_undo_snapshot(workspace: &Path, snap: &UndoSnapshot) -> Result<usize, String> {
    let mut restored = 0;
    for (rel, prev) in &snap.files {
        let target = workspace.join(clean_rel(rel)?);
        match prev {
            Some(content) => write_atomic(&target, content.as_bytes())?,
            None => {
                if target.is_file() {
                    fs::remove_file(&target).map_err(|e| format!("remove created file failed: {e}"))?;
                }
            }
        }
        restored += 1;
    }
    Ok(restored)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delete_rename_new_file_from_and_undo_snapshot() {
        let tmp = std::env::temp_dir().join(format!("harness-edit-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let trash = tmp.join(".llm_harness").join("trash");
        let hist = tmp.join(".llm_harness").join("history");

        fs::write(tmp.join("orig.txt"), "l1\nl2\nl3\nl4\n").unwrap();

        // @NEW_FILE from range
        let n = apply_new_file_from(&tmp, "/copy.txt", "/orig.txt", "2", "3").unwrap();
        assert_eq!(n, 2);
        assert_eq!(fs::read_to_string(tmp.join("copy.txt")).unwrap(), "l2\nl3\n");

        // @RENAME
        apply_file_rename(&tmp, "/copy.txt", "/sub/moved.txt").unwrap();
        assert!(!tmp.join("copy.txt").exists());
        assert_eq!(fs::read_to_string(tmp.join("sub/moved.txt")).unwrap(), "l2\nl3\n");

        // @DELETE_FILE -> recycle bin
        let trashed = apply_file_delete(&tmp, "/sub/moved.txt", &trash).unwrap();
        assert!(!tmp.join("sub/moved.txt").exists());
        assert!(trashed.is_file());

        // @UNDO snapshot save & restore
        let mut files = BTreeMap::new();
        files.insert("orig.txt".to_string(), Some("l1\nl2\nl3\nl4\n".to_string()));
        files.insert("added.txt".to_string(), None);
        let snap = UndoSnapshot { script_num: 99, files };
        save_undo_snapshot(&hist, &snap).unwrap();
        fs::write(tmp.join("orig.txt"), "CHANGED\n").unwrap();
        fs::write(tmp.join("added.txt"), "NEW\n").unwrap();
        assert_eq!(restore_undo_snapshot(&tmp, &snap).unwrap(), 2);
        assert_eq!(fs::read_to_string(tmp.join("orig.txt")).unwrap(), "l1\nl2\nl3\nl4\n");
        assert!(!tmp.join("added.txt").exists());

        let _ = fs::remove_dir_all(&tmp);
    }
}
