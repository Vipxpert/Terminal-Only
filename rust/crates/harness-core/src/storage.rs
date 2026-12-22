// /llm_harness/rust/crates/harness-core/src/storage.rs
//! The one place that names a project's memory folder, tells ours from another tool's, and moves the old one.
//! Everything that needs the folder asks here; the harness's home (~/.llm_harness) and .git/llm_harness keep their names.

use serde_json::Value;
use std::fs;
use std::path::Path;

pub const OLD_DIR: &str = ".llm_harness";
pub const NEW_DIR: &str = ".terminal-only";
/// Both names, for guards and filters: neither is ever a place for a chat's own edits.
pub const MEMORY_DIRS: [&str; 2] = [NEW_DIR, OLD_DIR];
/// Whether projects are moved to the new name.
// Comment (invariant): false until the menu, the page, the hooks, the guards and the tests all ask project_dir_name; a folder moved before that is a project whose notes the rest of the program cannot find
pub const MOVE_ON: bool = false;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moved {
    /// The old folder now has the new name.
    Moved,
    /// Nothing of ours to move: no old folder, or one another tool made.
    Nothing,
    /// Both folders are ours; nothing was touched, since only the user knows which one counts.
    Both,
}

fn read_object(p: &Path) -> Option<serde_json::Map<String, Value>> {
    match serde_json::from_str(&fs::read_to_string(p).ok()?).ok()? {
        Value::Object(m) => Some(m),
        _ => None,
    }
}

/// Whether some entry of the map holds all these keys.
fn an_entry_has(map: Option<&serde_json::Map<String, Value>>, keys: &[&str]) -> bool {
    map.is_some_and(|m| m.values().any(|v| keys.iter().all(|k| v.get(k).is_some())))
}

/// Whether the harness made this folder, by the shape of a file only the harness writes.
// Comment (invariant): .llm_harness is a name another tool may use too, and a yes here lets the folder be renamed, so a common file name (notes.md, goal.md, team.json) or a common key ("version", "branch") alone proves nothing
pub fn is_ours(dir: &Path) -> bool {
    let file = |n: &str| dir.join(n);
    let inner = |n: &str, k: &str| read_object(&file(n)).and_then(|m| m.get(k).and_then(Value::as_object).cloned());
    if fs::read_to_string(file("notes.md")).is_ok_and(|t| t.trim_start_matches('\u{feff}').starts_with("<!-- llm_harness_notes_next_id:")) {
        return true;
    }
    if read_object(&file("git.json")).is_some_and(|m| m.get("version") == Some(&Value::from(1)) && ["work_mode", "protected", "shared_files", "portable_sessions"].iter().any(|k| m.contains_key(*k))) {
        return true;
    }
    an_entry_has(inner("tokens.json", "buckets").as_ref(), &["tokens", "pastes"])
        || an_entry_has(read_object(&file("contracts.json")).as_ref(), &["by", "paths", "text"])
        || an_entry_has(read_object(&file("sessions.json")).as_ref(), &["last_active", "last_script"])
        || an_entry_has(inner("tree_hashes.json", "nodes").as_ref(), &["hash", "time"])
        || an_entry_has(inner("verdicts.json", "verdicts").as_ref(), &["path", "verdict"])
        || fs::read_dir(file("sessions")).is_ok_and(|d| {
            d.flatten().any(|e| read_object(&e.path()).is_some_and(|m| ["name", "machine", "status", "aim"].iter().all(|k| m.contains_key(*k))))
        })
}

fn name_in(root: &Path, move_on: bool) -> &'static str {
    let (new, old) = (root.join(NEW_DIR), root.join(OLD_DIR));
    if new.is_dir() && is_ours(&new) {
        return NEW_DIR;
    }
    // Comment (constraint): with the move off a project without any folder still gets the old name, as every part that writes the name by hand expects
    if !move_on || (old.is_dir() && is_ours(&old)) {
        return OLD_DIR;
    }
    NEW_DIR
}

/// The name of the memory folder of the project at root.
pub fn project_dir_name(root: &Path) -> &'static str {
    name_in(root, MOVE_ON)
}

/// Whether a path written from the project's root is in its memory folder, under either name.
pub fn in_memory_dir(rel: &str) -> bool {
    let rel = rel.replace('\\', "/");
    let first = rel.trim_start_matches("./").trim_start_matches('/').split('/').next().unwrap_or("");
    MEMORY_DIRS.contains(&first)
}

/// A .gitignore or .gitattributes text with the lines about the old folder naming the new one.
fn renamed_lines(text: &str) -> String {
    text.split('\n')
        .map(|l| {
            let (bang, rest) = l.strip_prefix('!').map_or(("", l), |r| ("!", r));
            let (slash, rest) = rest.strip_prefix('/').map_or(("", rest), |r| ("/", r));
            match rest.strip_prefix(OLD_DIR) {
                Some(tail) if tail.trim_end().is_empty() || tail.starts_with('/') => format!("{bang}{slash}{NEW_DIR}{tail}"),
                _ => l.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Give the project's old folder the new name, once, with the lines of .gitignore and .gitattributes that speak of it.
// Comment (invariant): git files first, folder last: a crash between leaves the old folder in use and a second run finishes, while the other order would leave the renamed notes unignored
pub fn move_project_dir(root: &Path) -> Result<Moved, String> {
    let (new, old) = (root.join(NEW_DIR), root.join(OLD_DIR));
    if !old.is_dir() || !is_ours(&old) {
        return Ok(Moved::Nothing);
    }
    if new.exists() {
        return if is_ours(&new) { Ok(Moved::Both) } else { Err(format!("{NEW_DIR} exists and was not made by the harness, so {OLD_DIR} keeps its name")) };
    }
    let mut undo: Vec<(std::path::PathBuf, String)> = Vec::new();
    for n in [".gitignore", ".gitattributes"] {
        let p = root.join(n);
        let Ok(text) = fs::read_to_string(&p) else { continue };
        let now = renamed_lines(&text);
        if now != text {
            fs::write(&p, now).map_err(|e| format!("{n}: {e}"))?;
            undo.push((p, text));
        }
    }
    fs::rename(&old, &new).map_err(|e| {
        for (p, text) in &undo {
            let _ = fs::write(p, text);
        }
        format!("{OLD_DIR} could not be renamed ({e}); nothing changed")
    })?;
    Ok(Moved::Moved)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(tag: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("storage_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn put(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    const GIT_JSON: &str = r#"{"version": 1, "work_mode": "solo"}"#;

    #[test]
    fn only_files_the_harness_writes_make_a_folder_ours() {
        let r = project("ours");
        for (i, (f, t)) in [
            ("git.json", GIT_JSON),
            ("notes.md", "<!-- llm_harness_notes_next_id: 4 -->\n - [N001] x\n"),
            ("tokens.json", r#"{"buckets": {"a@b": {"tokens": 1, "pastes": 2}}}"#),
            ("contracts.json", r#"{"C001": {"by": "x", "paths": [], "text": "t"}}"#),
            ("sessions/a.json", r#"{"name": "a", "machine": "m", "status": "unclaimed", "aim": "x"}"#),
        ].iter().enumerate() {
            put(&r, &format!("yes{i}/{f}"), t);
            assert!(is_ours(&r.join(format!("yes{i}"))), "{f}");
        }
        for (i, (f, t)) in [
            ("notes.md", "my notes\n"),
            ("goal.md", "win\n"),
            ("git.json", r#"{"version": 2, "branch": "main"}"#),
            ("git.json", r#"{"version": 1, "branch": "main"}"#),
            ("team.json", "[]"),
            ("tokens.json", r#"{"total": 5, "sessions": {}}"#),
            ("sessions/a.json", "{}"),
        ].iter().enumerate() {
            put(&r, &format!("no{i}/{f}"), t);
            assert!(!is_ours(&r.join(format!("no{i}"))), "{f} {t}");
        }
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn the_name_follows_the_folder_that_is_ours() {
        let r = project("name");
        assert_eq!((name_in(&r, false), name_in(&r, true)), (OLD_DIR, NEW_DIR), "a new project");
        put(&r, ".llm_harness/notes.md", "another tool's\n");
        assert_eq!(name_in(&r, true), NEW_DIR, "a foreign folder is not taken over");
        put(&r, ".llm_harness/git.json", GIT_JSON);
        assert_eq!(name_in(&r, true), OLD_DIR, "ours, not moved yet");
        put(&r, ".terminal-only/git.json", GIT_JSON);
        assert_eq!((name_in(&r, false), name_in(&r, true)), (NEW_DIR, NEW_DIR));
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn our_folder_moves_once_with_its_git_lines() {
        let r = project("move");
        put(&r, ".llm_harness/git.json", GIT_JSON);
        put(&r, ".gitignore", "target\r\n.llm_harness/*\n!.llm_harness/notes.md\n/.llm_harness\n.llm_harness-backup\n~/.llm_harness/x\n");
        assert_eq!(move_project_dir(&r), Ok(Moved::Moved));
        assert_eq!(fs::read_to_string(r.join(".gitignore")).unwrap(), "target\r\n.terminal-only/*\n!.terminal-only/notes.md\n/.terminal-only\n.llm_harness-backup\n~/.llm_harness/x\n");
        assert!(r.join(".terminal-only/git.json").is_file() && !r.join(OLD_DIR).exists());
        assert_eq!(move_project_dir(&r), Ok(Moved::Nothing), "a second run changes nothing");
        put(&r, ".llm_harness/git.json", GIT_JSON);
        assert_eq!(move_project_dir(&r), Ok(Moved::Both));
        assert!(r.join(".llm_harness/git.json").is_file(), "with both present neither is touched");
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn a_foreign_folder_is_never_touched() {
        let r = project("foreign");
        put(&r, ".llm_harness/config.toml", "x = 1\n");
        put(&r, ".gitignore", ".llm_harness/*\n");
        assert_eq!(move_project_dir(&r), Ok(Moved::Nothing));
        assert_eq!(fs::read_to_string(r.join(".gitignore")).unwrap(), ".llm_harness/*\n");
        put(&r, ".llm_harness/git.json", GIT_JSON);
        put(&r, ".terminal-only/mine.txt", "x");
        assert!(move_project_dir(&r).is_err(), "a foreign folder under the new name blocks the move");
        assert!(r.join(".llm_harness/git.json").is_file());
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn both_names_are_memory_and_lookalikes_are_not() {
        for p in [".llm_harness/notes.md", "/.terminal-only/git.json", "./.llm_harness", ".terminal-only\\x"] {
            assert!(in_memory_dir(p), "{p}");
        }
        for p in [".llm_harness-backup/x", "src/.llm_harness/x", "docs/terminal-only.md", ""] {
            assert!(!in_memory_dir(p), "{p}");
        }
    }
}
