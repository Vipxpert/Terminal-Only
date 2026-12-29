// /llm_harness/rust/crates/harness-core/src/session.rs
//! User-owned portable session manifests (`.llm_harness/sessions/<name>.json`)
//! with two-level `portable_sessions` privacy config (`on` [default] | `redact` | `off`)
//! and portable `work_mode` (`solo` | `collab`) project default + per-machine override.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

fn write_atomic_bytes(path: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PortableSessionMode {
    On,
    Redact,
    Off,
}

impl Default for PortableSessionMode {
    fn default() -> Self {
        Self::On
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkMode {
    #[serde(rename = "one-machine")]
    OneMachine,
    Solo,
    Collab,
}

// Comment (decision): owner 2026-12-29: "I think I need solo / multi dev and solo / multi machine 2 separated preferences in the backend. It's 2 levels of precaution." and, on the fourth combination, "does one machine several people even make sense somehow at all?": so one setting with three steps, each adding checks to the one before
impl WorkMode {
    pub const ALL: [WorkMode; 3] = [WorkMode::OneMachine, WorkMode::Solo, WorkMode::Collab];
    /// The words as a refusal or a usage line names them.
    pub const WORDS: &'static str = "one-machine (just you, on this computer only), solo (just you, on several computers) or collab (other people too)";

    /// The word it is set and saved with.
    pub fn word(self) -> &'static str {
        match self {
            WorkMode::OneMachine => "one-machine",
            WorkMode::Solo => "solo",
            WorkMode::Collab => "collab",
        }
    }

    pub fn from_word(word: &str) -> Option<WorkMode> {
        let word = word.trim().to_ascii_lowercase();
        WorkMode::ALL.into_iter().find(|m| m.word() == word)
    }

    /// The step after this one, for a menu that goes through them.
    pub fn next(self) -> WorkMode {
        let at = WorkMode::ALL.iter().position(|m| *m == self).unwrap_or(0);
        WorkMode::ALL[(at + 1) % WorkMode::ALL.len()]
    }
}

/// Subset of `.llm_harness/git.json` (git-tracked project defaults).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectPolicy {
    #[serde(default)]
    pub account: Option<String>,
    #[serde(default)]
    pub portable_sessions: Option<PortableSessionMode>,
    #[serde(default)]
    pub work_mode: Option<WorkMode>,
}

/// Subset of machine-local `.git/llm_harness/state.json` overrides.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalOverrides {
    #[serde(default)]
    pub portable_sessions: Option<PortableSessionMode>,
    #[serde(default)]
    pub work_mode: Option<WorkMode>,
}

/// Resolve effective portable-session mode:
/// per-machine override > project policy > default (`On`).
pub fn resolve_portable_mode(project: &ProjectPolicy, local: &LocalOverrides) -> PortableSessionMode {
    local
        .portable_sessions
        .or(project.portable_sessions)
        .unwrap_or(PortableSessionMode::On)
}

/// Path to the git-tracked project policy file (`.llm_harness/git.json`).
pub fn git_policy_path(workspace: &Path) -> PathBuf {
    workspace.join(crate::storage::project_dir_name(workspace)).join("git.json")
}

/// Read-modify-write `.llm_harness/git.json`, keeping `"version": 1` and all
/// unrelated policy keys (protected branches, commit rules, require_check, etc.).
pub fn update_git_policy_json<F>(workspace: &Path, mutate: F) -> io::Result<serde_json::Value>
where
    F: FnOnce(&mut serde_json::Map<String, serde_json::Value>),
{
    let path = git_policy_path(workspace);
    if let Some(parent) = path.parent() {
        crate::storage::make_dirs(parent)?;
    }
    let mut doc = fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .filter(|v| v.is_object())
        .unwrap_or_else(|| serde_json::json!({}));
    if let Some(map) = doc.as_object_mut() {
        if !map.contains_key("version") {
            map.insert("version".to_string(), serde_json::json!(1));
        }
        mutate(map);
    }
    let mut text = serde_json::to_string_pretty(&doc)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    text.push('\n');
    write_atomic_bytes(&path, text.as_bytes())?;
    Ok(doc)
}

/// Read `work_mode` from `.llm_harness/git.json` (single project-wide source of truth).
pub fn read_work_mode(workspace: &Path) -> Option<WorkMode> {
    let proj: ProjectPolicy = fs::read_to_string(git_policy_path(workspace))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    proj.work_mode
}

/// Persist `work_mode` to `.llm_harness/git.json`, preserving `"version": 1` and all other keys.
pub fn write_work_mode(workspace: &Path, mode: WorkMode) -> io::Result<()> {
    update_git_policy_json(workspace, |map| {
        map.insert("work_mode".to_string(), serde_json::json!(mode.word()));
    })?;
    Ok(())
}

/// Resolve effective work-mode (`solo` | `collab`):
/// single-state project policy in `.llm_harness/git.json` (local override ignored).
pub fn resolve_work_mode(project: &ProjectPolicy, _local: &LocalOverrides) -> Option<WorkMode> {
    project.work_mode
}

/// True when a session belongs to the current user (case-insensitive),
/// or has no owner recorded yet (legacy compatibility).
pub fn session_owned_by_me(record_owner: &str, me_owner: &str) -> bool {
    let o = record_owner.trim();
    let m = me_owner.trim();
    o.is_empty() || m.is_empty() || o.eq_ignore_ascii_case(m)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortableSessionManifest {
    pub name: String,
    #[serde(default)]
    pub owner: String,
    #[serde(default)]
    pub machine: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub aim: String,
    #[serde(default)]
    pub brief: String,
    #[serde(default)]
    pub created_by: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub roles: Vec<String>,
    #[serde(default)]
    pub lens: String,
    #[serde(default)]
    pub link: String,
    #[serde(default)]
    pub head: String,
    #[serde(default)]
    pub branch: String,
    #[serde(default)]
    pub dirty_files: usize,
    #[serde(default)]
    pub updated_at: f64,
}

pub fn portable_sessions_dir(workspace: &Path) -> PathBuf {
    workspace.join(crate::storage::project_dir_name(workspace)).join("sessions")
}

pub fn safe_session_filename(name: &str) -> String {
    let safe: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{safe}.json")
}

pub fn portable_session_path(workspace: &Path, name: &str) -> PathBuf {
    portable_sessions_dir(workspace).join(safe_session_filename(name))
}

/// Write a portable session manifest respecting `PortableSessionMode`:
/// - `Off`: writes nothing and returns `Ok(false)`.
/// - `Redact`: strips `machine`, `link`, and `brief` before writing.
/// - `On`: writes the full portable manifest.
pub fn write_portable_session(
    workspace: &Path,
    manifest: &PortableSessionManifest,
    mode: PortableSessionMode,
) -> io::Result<bool> {
    if mode == PortableSessionMode::Off || manifest.name.trim().is_empty() {
        return Ok(false);
    }
    let mut out = manifest.clone();
    if mode == PortableSessionMode::Redact {
        out.machine.clear();
        out.link.clear();
        out.brief.clear();
    }
    let dir = portable_sessions_dir(workspace);
    crate::storage::make_dirs(&dir)?;
    let path = portable_session_path(workspace, &out.name);
    let mut text = serde_json::to_string_pretty(&out)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    text.push('\n');
    write_atomic_bytes(&path, text.as_bytes())?;
    Ok(true)
}

pub fn remove_portable_session(workspace: &Path, name: &str) -> io::Result<bool> {
    let path = portable_session_path(workspace, name);
    if path.is_file() {
        fs::remove_file(&path)?;
        return Ok(true);
    }
    Ok(false)
}

/// Load all portable session manifests from `.llm_harness/sessions/*.json`.
pub fn load_portable_sessions(workspace: &Path) -> io::Result<BTreeMap<String, PortableSessionManifest>> {
    let mut out = BTreeMap::new();
    let dir = portable_sessions_dir(workspace);
    if !dir.is_dir() {
        return Ok(out);
    }
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        if let Ok(m) = serde_json::from_str::<PortableSessionManifest>(&raw) {
            if !m.name.trim().is_empty() {
                out.insert(m.name.clone(), m);
            }
        }
    }
    Ok(out)
}

/// Return names of `unclaimed` portable sessions owned by `me_owner`.
pub fn unclaimed_for_user(
    manifests: &BTreeMap<String, PortableSessionManifest>,
    me_owner: &str,
) -> Vec<String> {
    manifests
        .values()
        .filter(|m| m.status == "unclaimed" && session_owned_by_me(&m.owner, me_owner))
        .map(|m| m.name.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_manifest() -> PortableSessionManifest {
        PortableSessionManifest {
            name: "feat-ui".to_string(),
            owner: "Vipxpert".to_string(),
            machine: "work-pc".to_string(),
            status: "unclaimed".to_string(),
            aim: "build home view".to_string(),
            brief: "Decisions: cards. Left: layout.".to_string(),
            created_by: "feat-ui".to_string(),
            role: "worker".to_string(),
            roles: vec!["worker".to_string()],
            lens: String::new(),
            link: "https://chat.example/123".to_string(),
            head: "abc1234".to_string(),
            branch: "main".to_string(),
            dirty_files: 1,
            updated_at: 100.0,
        }
    }

    #[test]
    fn portable_mode_defaults_to_on_and_respects_overrides() {
        let def = ProjectPolicy::default();
        let loc = LocalOverrides::default();
        assert_eq!(resolve_portable_mode(&def, &loc), PortableSessionMode::On);

        let proj_off = ProjectPolicy {
            portable_sessions: Some(PortableSessionMode::Off),
            ..Default::default()
        };
        assert_eq!(resolve_portable_mode(&proj_off, &loc), PortableSessionMode::Off);

        let loc_redact = LocalOverrides {
            portable_sessions: Some(PortableSessionMode::Redact),
            ..Default::default()
        };
        assert_eq!(resolve_portable_mode(&proj_off, &loc_redact), PortableSessionMode::Redact);
    }

    #[test]
    fn work_mode_is_single_state_project_policy() {
        let proj = ProjectPolicy {
            work_mode: Some(WorkMode::Solo),
            ..Default::default()
        };
        assert_eq!(resolve_work_mode(&proj, &LocalOverrides::default()), Some(WorkMode::Solo));
        let loc = LocalOverrides {
            work_mode: Some(WorkMode::Collab),
            ..Default::default()
        };
        assert_eq!(resolve_work_mode(&proj, &loc), Some(WorkMode::Solo));

        let tmp = std::env::temp_dir().join(format!("harness-wm-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let gp = git_policy_path(&tmp);
        crate::storage::make_dirs(std::path::Path::new(&gp).parent().unwrap()).unwrap();
        fs::write(&gp, r#"{"version":1,"protected":["main"],"header_max":72}"#).unwrap();
        write_work_mode(&tmp, WorkMode::Solo).unwrap();
        let doc: serde_json::Value = serde_json::from_str(&fs::read_to_string(&gp).unwrap()).unwrap();
        assert_eq!(doc["version"], serde_json::json!(1));
        assert_eq!(doc["protected"], serde_json::json!(["main"]));
        assert_eq!(doc["header_max"], serde_json::json!(72));
        assert_eq!(doc["work_mode"], serde_json::json!("solo"));
        assert_eq!(read_work_mode(&tmp), Some(WorkMode::Solo));
        for m in WorkMode::ALL {
            write_work_mode(&tmp, m).unwrap();
            assert_eq!((read_work_mode(&tmp), WorkMode::from_word(m.word())), (Some(m), Some(m)), "what is written is read back");
        }
        assert_eq!(WorkMode::ALL.map(WorkMode::next), [WorkMode::Solo, WorkMode::Collab, WorkMode::OneMachine]);
        assert_eq!(WorkMode::from_word("alone"), None);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn write_load_redact_off_and_owner_filter() {
        let tmp = std::env::temp_dir().join(format!("harness-sess-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        crate::storage::make_dirs(&tmp).unwrap();

        let m = sample_manifest();
        // Off writes nothing
        assert!(!write_portable_session(&tmp, &m, PortableSessionMode::Off).unwrap());
        assert!(!portable_session_path(&tmp, "feat-ui").exists());

        // Redact strips machine, link, brief
        assert!(write_portable_session(&tmp, &m, PortableSessionMode::Redact).unwrap());
        let loaded = load_portable_sessions(&tmp).unwrap();
        let r = loaded.get("feat-ui").unwrap();
        assert_eq!(r.owner, "Vipxpert");
        assert!(r.machine.is_empty());
        assert!(r.link.is_empty());
        assert!(r.brief.is_empty());

        // On writes full manifest and owner filter isolates users
        assert!(write_portable_session(&tmp, &m, PortableSessionMode::On).unwrap());
        let loaded = load_portable_sessions(&tmp).unwrap();
        assert_eq!(loaded.get("feat-ui").unwrap().machine, "work-pc");
        assert_eq!(unclaimed_for_user(&loaded, "vipxpert"), vec!["feat-ui"]);
        assert!(unclaimed_for_user(&loaded, "bob").is_empty());

        assert!(remove_portable_session(&tmp, "feat-ui").unwrap());
        assert!(load_portable_sessions(&tmp).unwrap().is_empty());
        let _ = fs::remove_dir_all(&tmp);
    }
}
