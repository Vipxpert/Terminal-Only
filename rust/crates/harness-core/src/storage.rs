// /llm_harness/rust/crates/harness-core/src/storage.rs
//! Safe, fingerprinted project-memory directory resolution and migration
//! from legacy `.llm_harness` to `.terminal-only`.
//!
//! Comment (invariant): `.llm_harness` is a generic name that other tools may
//! also use. Never rename or mutate a `.llm_harness/` directory unless it
//! passes strict Terminal-Only content fingerprinting.

use std::fs;
use std::path::{Path, PathBuf};

pub const LEGACY_PROJECT_DIR: &str = ".llm_harness";
pub const PROJECT_DIR: &str = ".terminal-only";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MigrationStatus {
    /// Legacy `.llm_harness` passed Terminal-Only fingerprinting and was migrated (or would be in dry-run).
    Migrated,
    /// `.terminal-only` already exists; legacy directory (if any) was left untouched.
    AlreadyMigrated,
    /// No legacy `.llm_harness` directory exists in the workspace.
    NoLegacyDir,
    /// `.llm_harness` exists but is empty; skipped to avoid hijacking an empty foreign directory.
    EmptySkipped,
    /// `.llm_harness` exists but lacks any verified Terminal-Only marker; skipped untouched.
    ForeignSkipped(Vec<String>),
}

/// Inspect `dir` and return `(is_terminal_only, entries_seen)`.
///
/// A directory is recognized as Terminal-Only only when at least one known
/// Terminal-Only artifact passes content/structure validation:
/// - `git.json`: JSON object containing at least one Terminal-Only policy key
///   (`work_mode`, `protected`, `shared_files`, `portable_sessions`, `version`, `branch`).
/// - `tokens.json`: JSON object containing `sessions`, `buckets`, or `total`.
/// - `verdicts.json`: JSON object containing `verdicts`, `campaigns`, or `version`.
/// - `team.json` / `contracts.json`: valid JSON object/array.
/// - `goal.txt` / `notes.md`: valid UTF-8 text file (non-empty).
/// - `sessions/`: directory containing at least one `.json` session file.
pub fn is_terminal_only_fingerprint(dir: &Path) -> Result<(bool, Vec<String>), String> {
    if !dir.is_dir() {
        return Ok((false, Vec::new()));
    }
    let rd = fs::read_dir(dir).map_err(|e| format!("read_dir {} failed: {e}", dir.display()))?;
    let mut entries = Vec::new();
    let mut matched = false;

    for ent in rd.flatten() {
        let name = ent.file_name().to_string_lossy().to_string();
        let path = ent.path();
        entries.push(name.clone());

        match name.as_str() {
            "git.json" if path.is_file() => {
                if let Ok(raw) = fs::read_to_string(&path) {
                    if let Ok(serde_json::Value::Object(map)) = serde_json::from_str(&raw) {
                        if map.contains_key("work_mode")
                            || map.contains_key("protected")
                            || map.contains_key("shared_files")
                            || map.contains_key("portable_sessions")
                            || map.contains_key("version")
                            || map.contains_key("branch")
                        {
                            matched = true;
                        }
                    }
                }
            }
            "tokens.json" if path.is_file() => {
                if let Ok(raw) = fs::read_to_string(&path) {
                    if let Ok(serde_json::Value::Object(map)) = serde_json::from_str(&raw) {
                        if map.contains_key("sessions")
                            || map.contains_key("buckets")
                            || map.contains_key("total")
                        {
                            matched = true;
                        }
                    }
                }
            }
            "verdicts.json" if path.is_file() => {
                if let Ok(raw) = fs::read_to_string(&path) {
                    if let Ok(serde_json::Value::Object(map)) = serde_json::from_str(&raw) {
                        if map.contains_key("verdicts")
                            || map.contains_key("campaigns")
                            || map.contains_key("version")
                        {
                            matched = true;
                        }
                    }
                }
            }
            "team.json" | "contracts.json" if path.is_file() => {
                if let Ok(raw) = fs::read_to_string(&path) {
                    if serde_json::from_str::<serde_json::Value>(&raw).is_ok() {
                        matched = true;
                    }
                }
            }
            "goal.txt" | "notes.md" if path.is_file() => {
                if let Ok(raw) = fs::read_to_string(&path) {
                    if !raw.trim().is_empty() {
                        matched = true;
                    }
                }
            }
            "sessions" if path.is_dir() => {
                if let Ok(srd) = fs::read_dir(&path) {
                    let has_json = srd.flatten().any(|se| {
                        se.path().is_file()
                            && se.file_name().to_string_lossy().ends_with(".json")
                    });
                    if has_json {
                        matched = true;
                    }
                }
            }
            _ => {}
        }
    }
    entries.sort();
    Ok((matched, entries))
}

/// Resolve the active project-memory directory for `workspace`:
/// 1. Prefer `.terminal-only` when it already exists.
/// 2. Fall back to `.llm_harness` ONLY when it passes `is_terminal_only_fingerprint`.
/// 3. Default to `.terminal-only` for new workspaces (never colliding with a foreign `.llm_harness`).
pub fn resolve_project_dir(workspace: &Path) -> PathBuf {
    let modern = workspace.join(PROJECT_DIR);
    if modern.is_dir() {
        return modern;
    }
    let legacy = workspace.join(LEGACY_PROJECT_DIR);
    if legacy.is_dir() {
        if let Ok((true, _)) = is_terminal_only_fingerprint(&legacy) {
            return legacy;
        }
    }
    modern
}

/// Safely migrate a verified Terminal-Only `.llm_harness/` directory to `.terminal-only/`.
/// Foreign or empty `.llm_harness/` directories are never touched.
pub fn migrate_legacy_project_dir(workspace: &Path, dry_run: bool) -> Result<MigrationStatus, String> {
    let target = workspace.join(PROJECT_DIR);
    if target.exists() {
        return Ok(MigrationStatus::AlreadyMigrated);
    }
    let legacy = workspace.join(LEGACY_PROJECT_DIR);
    if !legacy.is_dir() {
        return Ok(MigrationStatus::NoLegacyDir);
    }
    let (is_ours, entries) = is_terminal_only_fingerprint(&legacy)?;
    if entries.is_empty() {
        return Ok(MigrationStatus::EmptySkipped);
    }
    if !is_ours {
        return Ok(MigrationStatus::ForeignSkipped(entries));
    }
    if !dry_run {
        fs::rename(&legacy, &target).map_err(|e| {
            format!(
                "migrate {} -> {} failed: {e}",
                legacy.display(),
                target.display()
            )
        })?;
    }
    Ok(MigrationStatus::Migrated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp_ws(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("to_storage_{tag}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn migrates_verified_terminal_only_dir() {
        let ws = tmp_ws("valid");
        let legacy = ws.join(LEGACY_PROJECT_DIR);
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("git.json"), r#"{"version": 1, "work_mode": "solo"}"#).unwrap();
        fs::write(legacy.join("goal.txt"), "Ship safely\n").unwrap();

        assert_eq!(resolve_project_dir(&ws), legacy);
        assert_eq!(migrate_legacy_project_dir(&ws, true).unwrap(), MigrationStatus::Migrated);
        assert!(legacy.is_dir(), "dry_run must not move legacy dir");

        assert_eq!(migrate_legacy_project_dir(&ws, false).unwrap(), MigrationStatus::Migrated);
        let modern = ws.join(PROJECT_DIR);
        assert!(!legacy.exists());
        assert!(modern.join("git.json").is_file());
        assert!(modern.join("goal.txt").is_file());
        assert_eq!(resolve_project_dir(&ws), modern);

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn skips_foreign_llm_harness_dir_untouched() {
        let ws = tmp_ws("foreign");
        let legacy = ws.join(LEGACY_PROJECT_DIR);
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("config.yaml"), "model: gpt-4\n").unwrap();
        fs::write(legacy.join("git.json"), r#"{"unrelated_tool": true}"#).unwrap();

        // New workspaces must not hijack or read a foreign .llm_harness directory
        assert_eq!(resolve_project_dir(&ws), ws.join(PROJECT_DIR));
        match migrate_legacy_project_dir(&ws, false).unwrap() {
            MigrationStatus::ForeignSkipped(entries) => {
                assert!(entries.contains(&"config.yaml".to_string()));
            }
            other => panic!("expected ForeignSkipped, got {other:?}"),
        }
        assert!(legacy.join("config.yaml").is_file());
        assert!(!ws.join(PROJECT_DIR).exists());

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn skips_empty_and_respects_existing_terminal_only_dir() {
        let ws = tmp_ws("empty_and_existing");
        let legacy = ws.join(LEGACY_PROJECT_DIR);
        fs::create_dir_all(&legacy).unwrap();
        assert_eq!(migrate_legacy_project_dir(&ws, false).unwrap(), MigrationStatus::EmptySkipped);
        assert!(legacy.is_dir());

        let modern = ws.join(PROJECT_DIR);
        fs::create_dir_all(&modern).unwrap();
        fs::write(legacy.join("goal.txt"), "Old goal\n").unwrap();
        assert_eq!(migrate_legacy_project_dir(&ws, false).unwrap(), MigrationStatus::AlreadyMigrated);
        assert!(legacy.join("goal.txt").is_file());
        assert_eq!(resolve_project_dir(&ws), modern);

        let _ = fs::remove_dir_all(&ws);
    }
}
