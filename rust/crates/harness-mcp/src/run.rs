// /llm_harness/rust/crates/harness-mcp/src/run.rs
//! Per-run workspace identity and path-containment guard.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

const MAX_SYMLINK_HOPS: usize = 40;

/// Identity and directory layout for one isolated worker run.
///
/// `root` is the run's workspace folder; `state` sits beside it, outside the
/// worker's reachable tree.
pub const RUN_CONFIG_FILE: &str = "run.json";

/// Identity and directory layout for one isolated worker run.
///
/// `root` is the run's workspace folder; `state` sits beside it, outside the
/// worker's reachable tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub id: String,
    pub root: PathBuf,
    pub state: PathBuf,
}

/// Server-owned per-run configuration stored at `run.state/run.json`.
///
/// Written at run creation time (never editable by the worker).
/// `edits` reads `checks`; `layers` reads `goal`, `edit_scope`,
/// `adjustment_prompt`, and `layers_dir`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunConfig {
    /// Goal for the run, returned by `brief`.
    #[serde(default)]
    pub goal: Option<String>,
    /// Edit scope for page-revision runs (`level_data_only` or `full_html`).
    #[serde(default)]
    pub edit_scope: Option<String>,
    /// Adjustment prompt for page-revision runs, returned by `brief`.
    #[serde(default)]
    pub adjustment_prompt: Option<String>,
    /// Read-only folder of external layer/rule stores (`--layers <dir>`).
    #[serde(default)]
    pub layers_dir: Option<PathBuf>,
    /// Server-set checks per lowercase file extension without leading dot
    /// (e.g. `"html" => ["node", "/opt/check.js"]`: element 0 is program, rest are args).
    #[serde(default)]
    pub checks: BTreeMap<String, Vec<String>>,
}

impl RunConfig {
    /// Path to `run.json` inside `run.state`.
    pub fn path(run: &Run) -> PathBuf {
        run.state.join(RUN_CONFIG_FILE)
    }

    /// Load `run.state/run.json`. Returns `RunConfig::default()` if absent.
    pub fn load(run: &Run) -> Result<Self, String> {
        let path = Self::path(run);
        match fs::read_to_string(&path) {
            Ok(raw) => serde_json::from_str(&raw)
                .map_err(|e| format!("invalid run config '{}': {e}", path.display())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("cannot read run config '{}': {e}", path.display())),
        }
    }

    /// Persist this configuration to `run.state/run.json`.
    pub fn save(&self, run: &Run) -> Result<(), String> {
        fs::create_dir_all(&run.state)
            .map_err(|e| format!("cannot create run state dir '{}': {e}", run.state.display()))?;
        let path = Self::path(run);
        let body = serde_json::to_string_pretty(self)
            .map_err(|e| format!("cannot serialize run config: {e}"))?;
        fs::write(&path, body)
            .map_err(|e| format!("cannot write run config '{}': {e}", path.display()))
    }
}

impl Run {
    /// Load this run's server-owned configuration from `self.state/run.json`.
    pub fn load_config(&self) -> Result<RunConfig, String> {
        RunConfig::load(self)
    }

    /// Resolve a workspace-relative path inside `self.root`.
    ///
    /// Refuses absolute or prefixed paths, any `..` component, NUL bytes, and
    /// any symlink (including dangling symlinks and intermediate directory
    /// symlinks) whose target leads outside `self.root`. Works for paths that
    /// do not exist yet.
    pub fn resolve(&self, rel: &str) -> Result<PathBuf, String> {
        if rel.contains('\0') {
            return Err("path contains NUL byte".to_string());
        }
        if rel.starts_with('/') || rel.starts_with('\\') {
            return Err(format!("absolute path is not allowed: {rel}"));
        }

        let canon_root = fs::canonicalize(&self.root)
            .map_err(|e| format!("cannot canonicalize run root '{}': {e}", self.root.display()))?;
        if !canon_root.is_dir() {
            return Err(format!(
                "run root is not a directory: '{}'",
                canon_root.display()
            ));
        }

        let rel_path = Path::new(rel);
        if rel_path.is_absolute() {
            return Err(format!("absolute path is not allowed: {rel}"));
        }

        let mut segments = Vec::new();
        for comp in rel_path.components() {
            match comp {
                Component::Prefix(_) | Component::RootDir => {
                    return Err(format!("absolute path is not allowed: {rel}"));
                }
                Component::ParentDir => {
                    return Err(format!("parent traversal '..' is not allowed: {rel}"));
                }
                Component::CurDir => {}
                Component::Normal(seg) => segments.push(seg),
            }
        }

        let mut cur = canon_root.clone();
        let mut existing = true;
        let mut hops = 0usize;

        for seg in segments {
            let next = cur.join(seg);
            if !existing {
                cur = next;
                continue;
            }
            match fs::canonicalize(&next) {
                Ok(canon) => {
                    if !canon.starts_with(&canon_root) {
                        return Err(format!("path escapes run root: {rel}"));
                    }
                    cur = canon;
                }
                Err(canon_err) => match fs::symlink_metadata(&next) {
                    Ok(_) => {
                        if let Ok(target) = fs::read_link(&next) {
                            hops += 1;
                            if hops > MAX_SYMLINK_HOPS {
                                return Err(format!("too many symlink levels: {rel}"));
                            }
                            let resolved = resolve_link_target(cur, &target, &mut hops)?;
                            if !resolved.starts_with(&canon_root) {
                                return Err(format!("symlink escapes run root: {rel}"));
                            }
                            existing = fs::symlink_metadata(&resolved).is_ok();
                            cur = resolved;
                        } else {
                            return Err(format!("cannot resolve path '{rel}': {canon_err}"));
                        }
                    }
                    Err(meta_err) if meta_err.kind() == io::ErrorKind::NotFound => {
                        cur = next;
                        existing = false;
                    }
                    Err(meta_err) => {
                        return Err(format!("cannot inspect path '{rel}': {meta_err}"));
                    }
                },
            }
        }

        if !cur.starts_with(&canon_root) {
            return Err(format!("path escapes run root: {rel}"));
        }
        Ok(cur)
    }
}

fn resolve_link_target(
    base_dir: PathBuf,
    target: &Path,
    hops: &mut usize,
) -> Result<PathBuf, String> {
    let mut cur = base_dir;
    let mut existing = true;

    for comp in target.components() {
        match comp {
            Component::Prefix(p) => {
                cur = PathBuf::from(p.as_os_str());
                existing = true;
            }
            Component::RootDir => {
                cur.push(comp.as_os_str());
                existing = true;
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if !cur.pop() {
                    return Err("symlink traverses above filesystem root".to_string());
                }
                match fs::canonicalize(&cur) {
                    Ok(canon) => {
                        cur = canon;
                        existing = true;
                    }
                    Err(_) => {
                        existing = false;
                    }
                }
            }
            Component::Normal(seg) => {
                let next = cur.join(seg);
                if !existing {
                    cur = next;
                    continue;
                }
                match fs::canonicalize(&next) {
                    Ok(canon) => {
                        cur = canon;
                    }
                    Err(canon_err) => match fs::symlink_metadata(&next) {
                        Ok(_) => {
                            if let Ok(inner_target) = fs::read_link(&next) {
                                *hops += 1;
                                if *hops > MAX_SYMLINK_HOPS {
                                    return Err("too many symlink levels".to_string());
                                }
                                cur = resolve_link_target(cur, &inner_target, hops)?;
                                existing = fs::symlink_metadata(&cur).is_ok();
                            } else {
                                return Err(format!("cannot resolve symlink target: {canon_err}"));
                            }
                        }
                        Err(meta_err) if meta_err.kind() == io::ErrorKind::NotFound => {
                            cur = next;
                            existing = false;
                        }
                        Err(meta_err) => {
                            return Err(format!("cannot inspect symlink target: {meta_err}"));
                        }
                    },
                }
            }
        }
    }

    Ok(cur)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "harness-mcp-run-{label}-{}-{n}",
                std::process::id()
            ));
            fs::create_dir_all(&dir).expect("create temp dir");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn make_run(base: &Path, id: &str) -> Run {
        let root = base.join(id).join("workspace");
        let state = base.join(id).join("state");
        fs::create_dir_all(&root).expect("create workspace");
        fs::create_dir_all(&state).expect("create state");
        Run {
            id: id.to_string(),
            root,
            state,
        }
    }

    #[test]
    fn resolve_existing_and_nonexistent_inside_root() {
        let tmp = TempDir::new("basic");
        let run = make_run(&tmp.0, "run-1");
        let canon_root = fs::canonicalize(&run.root).unwrap();
        fs::write(run.root.join("existing.txt"), "hello").unwrap();

        assert_eq!(run.resolve("existing.txt").unwrap(), canon_root.join("existing.txt"));
        assert_eq!(run.resolve("./existing.txt").unwrap(), canon_root.join("existing.txt"));
        assert_eq!(run.resolve(".").unwrap(), canon_root);
        assert_eq!(run.resolve("").unwrap(), canon_root);
        assert_eq!(
            run.resolve("new_dir/deep/file.html").unwrap(),
            canon_root.join("new_dir").join("deep").join("file.html")
        );
    }

    #[test]
    fn resolve_refuses_absolute_parent_and_nul() {
        let tmp = TempDir::new("refuse");
        let run = make_run(&tmp.0, "run-1");

        assert!(run.resolve("/etc/passwd").is_err());
        assert!(run.resolve("\\etc\\passwd").is_err());
        assert!(run.resolve("..").is_err());
        assert!(run.resolve("../state").is_err());
        assert!(run.resolve("a/../b").is_err());
        assert!(run.resolve("a/b/..").is_err());
        assert!(run.resolve("bad\0name").is_err());
    }

    #[test]
    fn two_runs_are_isolated_with_no_global_state() {
        let tmp = TempDir::new("two");
        let run_a = make_run(&tmp.0, "run-a");
        let run_b = make_run(&tmp.0, "run-b");

        let a_file = run_a.resolve("index.html").unwrap();
        let b_file = run_b.resolve("index.html").unwrap();
        assert_ne!(a_file, b_file);
        assert!(a_file.starts_with(fs::canonicalize(&run_a.root).unwrap()));
        assert!(b_file.starts_with(fs::canonicalize(&run_b.root).unwrap()));
        assert!(run_a.resolve("../run-b/workspace/index.html").is_err());
        assert!(run_a.resolve("../state/meta.json").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn resolve_symlinks_and_dangling_escapes() {
        use std::os::unix::fs::symlink;

        let tmp = TempDir::new("symlinks");
        let run = make_run(&tmp.0, "run-1");
        let canon_root = fs::canonicalize(&run.root).unwrap();

        let outside = tmp.0.join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("secret.txt"), "top secret").unwrap();
        fs::write(run.root.join("inside.txt"), "ok").unwrap();

        symlink("inside.txt", run.root.join("link_in")).unwrap();
        assert_eq!(run.resolve("link_in").unwrap(), canon_root.join("inside.txt"));

        symlink(outside.join("secret.txt"), run.root.join("link_out_file")).unwrap();
        assert!(run.resolve("link_out_file").is_err());

        symlink(&outside, run.root.join("link_out_dir")).unwrap();
        assert!(run.resolve("link_out_dir/future.txt").is_err());

        symlink("../state/future.txt", run.root.join("dangling_state")).unwrap();
        assert!(run.resolve("dangling_state").is_err());

        symlink("../../outside/future.txt", run.root.join("dangling_rel_out")).unwrap();
        assert!(run.resolve("dangling_rel_out").is_err());

        symlink(outside.join("future.txt"), run.root.join("dangling_abs_out")).unwrap();
        assert!(run.resolve("dangling_abs_out").is_err());

        symlink("future_dir/future.txt", run.root.join("dangling_in")).unwrap();
        assert_eq!(
            run.resolve("dangling_in").unwrap(),
            canon_root.join("future_dir").join("future.txt")
        );

        symlink("loop_b", run.root.join("loop_a")).unwrap();
        symlink("loop_a", run.root.join("loop_b")).unwrap();
        assert!(run.resolve("loop_a").is_err());
    }

    #[test]
    fn run_config_missing_returns_default() {
        let tmp = TempDir::new("cfg-missing");
        let run = make_run(&tmp.0, "run-cfg-1");
        assert_eq!(RunConfig::load(&run).unwrap(), RunConfig::default());
        assert_eq!(run.load_config().unwrap(), RunConfig::default());
    }

    #[test]
    fn run_config_save_and_load_roundtrip() {
        let tmp = TempDir::new("cfg-roundtrip");
        let run = make_run(&tmp.0, "run-cfg-2");
        let mut checks = BTreeMap::new();
        checks.insert(
            "html".to_string(),
            vec!["node".to_string(), "/opt/check.js".to_string()],
        );
        let cfg = RunConfig {
            goal: Some("revise level 3".to_string()),
            edit_scope: Some("level_data_only".to_string()),
            adjustment_prompt: Some("make jumps easier".to_string()),
            layers_dir: Some(PathBuf::from("/opt/layers")),
            checks,
        };
        cfg.save(&run).unwrap();
        assert!(run.state.join(RUN_CONFIG_FILE).is_file());
        assert!(!run.root.join(RUN_CONFIG_FILE).exists());
        assert_eq!(RunConfig::load(&run).unwrap(), cfg);
    }

    #[test]
    fn run_config_invalid_json_returns_err() {
        let tmp = TempDir::new("cfg-invalid");
        let run = make_run(&tmp.0, "run-cfg-3");
        fs::write(run.state.join(RUN_CONFIG_FILE), "{not valid json").unwrap();
        assert!(RunConfig::load(&run).is_err());
    }
}
