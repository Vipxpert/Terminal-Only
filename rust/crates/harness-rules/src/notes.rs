// /llm_harness/rust/crates/harness-rules/src/notes.rs
//! Workspace `notes.md` (in the project's memory folder, named by harness_core::storage) parser and mutator (`@NOTE_ADD`, `@NOTE_REMOVE`, `@NOTE_LIST`).

use harness_core::hunk::write_atomic;
use harness_core::storage::project_dir_name;
use regex::Regex;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub id: String,
    pub owner: String,
    pub body: String,
}

/// Parse `notes.md` entries (`- [N001] (owner) body` or `- N001: body`).
pub fn parse_notes(text: &str) -> Vec<Note> {
    let re = Regex::new(r"^-\s+\[(N\d+)\]\s*(?:\(([^)]*)\)\s*)?(.*)$").unwrap();
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if let Some(c) = re.captures(line) {
            out.push(Note {
                id: c[1].to_string(),
                owner: c.get(2).map(|m| m.as_str().trim().to_string()).unwrap_or_default(),
                body: c[3].trim().to_string(),
            });
        }
    }
    out
}

pub fn format_notes(notes: &[Note]) -> String {
    let mut out = String::from("# Workspace Notes\n\n");
    for n in notes {
        if n.owner.is_empty() {
            out.push_str(&format!("- [{}] {}\n", n.id, n.body));
        } else {
            out.push_str(&format!("- [{}] ({}) {}\n", n.id, n.owner, n.body));
        }
    }
    out
}

pub fn next_note_id(notes: &[Note]) -> String {
    let max_num = notes
        .iter()
        .filter_map(|n| n.id.strip_prefix('N')?.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    format!("N{:03}", max_num + 1)
}

pub fn add_note(workspace: &Path, owner: &str, body: &str) -> Result<Note, String> {
    let path = workspace.join(project_dir_name(workspace)).join("notes.md");
    let existing = fs::read_to_string(&path).unwrap_or_default();
    let mut notes = parse_notes(&existing);
    let note = Note {
        id: next_note_id(&notes),
        owner: owner.trim().to_string(),
        body: body.trim().to_string(),
    };
    notes.push(note.clone());
    write_atomic(&path, format_notes(&notes).as_bytes())?;
    Ok(note)
}

pub fn remove_note(workspace: &Path, id: &str) -> Result<bool, String> {
    let path = workspace.join(project_dir_name(workspace)).join("notes.md");
    let existing = fs::read_to_string(&path).unwrap_or_default();
    let mut notes = parse_notes(&existing);
    let before = notes.len();
    notes.retain(|n| !n.id.eq_ignore_ascii_case(id.trim()));
    if notes.len() == before {
        return Ok(false);
    }
    write_atomic(&path, format_notes(&notes).as_bytes())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_parses_and_removes_workspace_notes() {
        let dir = std::env::temp_dir().join(format!("harness-notes-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let n1 = add_note(&dir, "user", "Keep Rust zero-warning").unwrap();
        assert_eq!(n1.id, "N001");
        let n2 = add_note(&dir, "own", "Todo: finish M2b").unwrap();
        assert_eq!(n2.id, "N002");

        let raw = fs::read_to_string(dir.join(project_dir_name(&dir)).join("notes.md")).unwrap();
        let parsed = parse_notes(&raw);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[1].owner, "own");

        assert!(remove_note(&dir, "N001").unwrap());
        assert!(!remove_note(&dir, "N999").unwrap());
        let after = parse_notes(&fs::read_to_string(dir.join(project_dir_name(&dir)).join("notes.md")).unwrap());
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].id, "N002");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_project_already_on_the_new_name_keeps_its_notes_there() {
        use harness_core::storage::{NEW_DIR, OLD_DIR};
        let dir = std::env::temp_dir().join(format!("harness-notes-new-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(NEW_DIR)).unwrap();
        fs::write(dir.join(NEW_DIR).join("notes.md"), "<!-- llm_harness_notes_next_id: 1 -->\n").unwrap();
        add_note(&dir, "user", "on the new name").unwrap();
        assert!(fs::read_to_string(dir.join(NEW_DIR).join("notes.md")).unwrap().contains("on the new name"));
        assert!(!dir.join(OLD_DIR).exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
