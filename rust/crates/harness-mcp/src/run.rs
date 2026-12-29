// /llm_harness/rust/crates/harness-mcp/src/run.rs
//! Per-run workspace identity and path-containment guard.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const MAX_SYMLINK_HOPS: usize = 40;
static TMP_FILE_SEQ: AtomicU64 = AtomicU64::new(0);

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
    /// Stack identifier for this run (matched against stack packs and knowledge).
    #[serde(default)]
    pub stack: Option<String>,
    /// Whether this run has a game repository mounted.
    #[serde(default)]
    pub repo: bool,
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

/// Exclusive per-run lock backed by an OS file lock at `run.state/<name>.lock`.
///
/// Released when dropped and automatically by the operating system if the
/// process terminates. Holds no process-wide static state.
#[derive(Debug)]
pub struct RunLock {
    file: File,
}

impl Drop for RunLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

impl Run {
    /// Load this run's server-owned configuration from `self.state/run.json`.
    pub fn load_config(&self) -> Result<RunConfig, String> {
        RunConfig::load(self)
    }

    fn open_lock_file(&self, name: &str) -> Result<(PathBuf, File), String> {
        validate_lock_name(name)?;
        fs::create_dir_all(&self.state).map_err(|e| {
            format!("cannot create run state dir '{}': {e}", self.state.display())
        })?;
        let path = self.state.join(format!("{name}.lock"));
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(&path)
            .map_err(|e| format!("cannot open lock file '{}': {e}", path.display()))?;
        Ok((path, file))
    }

    /// Acquire an exclusive per-run OS file lock at `self.state/<name>.lock`
    /// (for example `run.lock("edits")` or `run.lock("jobs")`).
    ///
    /// Blocks until acquired. Released on drop and by the OS if the process dies.
    pub fn lock(&self, name: &str) -> Result<RunLock, String> {
        let (path, file) = self.open_lock_file(name)?;
        file.lock()
            .map_err(|e| format!("cannot lock '{}': {e}", path.display()))?;
        Ok(RunLock { file })
    }

    /// Non-blocking variant of [`Run::lock`]. Returns `Ok(None)` if already held.
    pub fn try_lock(&self, name: &str) -> Result<Option<RunLock>, String> {
        let (path, file) = self.open_lock_file(name)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(RunLock { file })),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(fs::TryLockError::Error(e)) => {
                Err(format!("cannot try_lock '{}': {e}", path.display()))
            }
        }
    }

    /// Acquire an exclusive lock at `self.state/<name>.lock`, giving up with a
    /// clear error if not acquired within `wait`.
    pub fn lock_within(&self, name: &str, wait: Duration) -> Result<RunLock, String> {
        let (path, file) = self.open_lock_file(name)?;
        let deadline = Instant::now() + wait;
        let mut sleep_ms = 5u64;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(RunLock { file }),
                Err(fs::TryLockError::WouldBlock) => {
                    let now = Instant::now();
                    if now >= deadline {
                        return Err(format!(
                            "timed out after {}ms waiting for run '{}' lock '{}' ('{}')",
                            wait.as_millis(),
                            self.id,
                            name,
                            path.display()
                        ));
                    }
                    let rem = deadline.saturating_duration_since(now);
                    std::thread::sleep(rem.min(Duration::from_millis(sleep_ms)));
                    sleep_ms = (sleep_ms * 2).min(50);
                }
                Err(fs::TryLockError::Error(e)) => {
                    return Err(format!("cannot lock '{}': {e}", path.display()));
                }
            }
        }
    }

    /// Safely read a file inside `self.root` without following symlinks on open
    /// and verifying containment before a byte is read. Returns `Ok(None)` if missing.
    pub fn read_file(&self, rel: &str) -> Result<Option<Vec<u8>>, String> {
        let canon_root = fs::canonicalize(&self.root)
            .map_err(|e| format!("cannot canonicalize run root '{}': {e}", self.root.display()))?;
        let target = self.resolve(rel)?;
        read_resolved_no_follow(&canon_root, &target, rel, None)
    }

    /// Safely read a file inside `self.root` up to `max` bytes without following
    /// symlinks. Returns an error naming the size if the opened file exceeds `max`,
    /// and never reads more than `max` bytes into memory. Returns `Ok(None)` if missing.
    pub fn read_file_max(&self, rel: &str, max: usize) -> Result<Option<Vec<u8>>, String> {
        let canon_root = fs::canonicalize(&self.root)
            .map_err(|e| format!("cannot canonicalize run root '{}': {e}", self.root.display()))?;
        let target = self.resolve(rel)?;
        read_resolved_no_follow(&canon_root, &target, rel, Some(max))
    }

    /// Atomically write a file inside `self.root` via a sibling temp file +
    /// fsync + rename without following symlinks, verifying containment before writing.
    pub fn write_file(&self, rel: &str, data: &[u8]) -> Result<(), String> {
        let canon_root = fs::canonicalize(&self.root)
            .map_err(|e| format!("cannot canonicalize run root '{}': {e}", self.root.display()))?;
        let target = self.resolve(rel)?;
        write_resolved_no_follow(&canon_root, &target, rel, data)
    }

    /// Remove one regular file inside `self.root` without following any link and
    /// refusing directories. Returns `Ok(true)` if removed, `Ok(false)` if absent.
    pub fn remove_file(&self, rel: &str) -> Result<bool, String> {
        let canon_root = fs::canonicalize(&self.root)
            .map_err(|e| format!("cannot canonicalize run root '{}': {e}", self.root.display()))?;
        if !canon_root.is_dir() {
            return Err(format!(
                "run root is not a directory: '{}'",
                canon_root.display()
            ));
        }
        let mut parts = parse_rel_segments(rel)?;
        let leaf = parts
            .pop()
            .ok_or_else(|| format!("path refers to run root directory, not a file: {rel}"))?;
        remove_segments_no_follow(&canon_root, &parts, leaf, rel)
    }

    /// Resolve a workspace-relative path inside `self.root`.
    ///
    /// Refuses absolute or prefixed paths, any `..` component, NUL bytes,
    /// colons, trailing dots or spaces, Windows reserved device names (on every
    /// OS), and any symlink (including dangling symlinks and intermediate
    /// directory symlinks) whose target leads outside `self.root`. Works for
    /// paths that do not exist yet.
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
                Component::Normal(seg) => {
                    let s = seg
                        .to_str()
                        .ok_or_else(|| format!("non-UTF-8 path segment in '{rel}'"))?;
                    validate_component(s, rel)?;
                    segments.push(seg);
                }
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

fn is_windows_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn validate_component(seg: &str, full_rel: &str) -> Result<(), String> {
    if seg.contains(':') {
        return Err(format!("path segment contains ':': {full_rel}"));
    }
    if seg.ends_with('.') || seg.ends_with(' ') {
        return Err(format!(
            "path segment ends with '.' or space: {full_rel}"
        ));
    }
    if is_windows_device_name(seg) {
        return Err(format!(
            "path segment uses reserved Windows device name: {full_rel}"
        ));
    }
    Ok(())
}

fn validate_lock_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        || is_windows_device_name(name)
    {
        return Err(format!("invalid lock name: '{name}'"));
    }
    Ok(())
}

fn parse_rel_segments(rel: &str) -> Result<Vec<&std::ffi::OsStr>, String> {
    if rel.contains('\0') {
        return Err("path contains NUL byte".to_string());
    }
    if rel.starts_with('/') || rel.starts_with('\\') {
        return Err(format!("absolute path is not allowed: {rel}"));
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
            Component::Normal(seg) => {
                let s = seg
                    .to_str()
                    .ok_or_else(|| format!("non-UTF-8 path segment in '{rel}'"))?;
                validate_component(s, rel)?;
                segments.push(seg);
            }
        }
    }
    Ok(segments)
}

fn read_open_file_bounded(
    file: &mut File,
    meta: &fs::Metadata,
    max: Option<usize>,
    rel_label: &str,
) -> Result<Vec<u8>, String> {
    if let Some(limit) = max {
        let size = meta.len();
        if size > limit as u64 {
            return Err(format!(
                "file '{rel_label}' is {size} bytes, exceeding limit of {limit} bytes"
            ));
        }
        let mut buf = Vec::new();
        let cap = (limit as u64).saturating_add(1);
        file.take(cap)
            .read_to_end(&mut buf)
            .map_err(|e| format!("cannot read '{rel_label}': {e}"))?;
        if buf.len() > limit {
            return Err(format!(
                "file '{rel_label}' exceeds limit of {limit} bytes (read {}+ bytes)",
                buf.len()
            ));
        }
        Ok(buf)
    } else {
        let mut buf = Vec::new();
        file.read_to_end(&mut buf)
            .map_err(|e| format!("cannot read '{rel_label}': {e}"))?;
        Ok(buf)
    }
}

fn split_relative_segments<'a>(
    canon_root: &Path,
    target: &'a Path,
    rel_label: &str,
) -> Result<(Vec<&'a std::ffi::OsStr>, &'a std::ffi::OsStr), String> {
    let rel_canon = target
        .strip_prefix(canon_root)
        .map_err(|_| format!("path escapes run root: {rel_label}"))?;
    let mut parts: Vec<&std::ffi::OsStr> = Vec::new();
    for comp in rel_canon.components() {
        match comp {
            Component::Normal(seg) => parts.push(seg),
            _ => return Err(format!("invalid resolved path: {rel_label}")),
        }
    }
    let leaf = parts
        .pop()
        .ok_or_else(|| format!("path refers to run root directory, not a file: {rel_label}"))?;
    Ok((parts, leaf))
}

#[cfg(unix)]
fn open_dir_chain_unix(
    canon_root: &Path,
    parent_segments: &[&std::ffi::OsStr],
    create_missing: bool,
) -> Result<Option<std::os::unix::io::OwnedFd>, String> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::io::{AsRawFd, FromRawFd, OwnedFd};

    let c_root = CString::new(canon_root.as_os_str().as_bytes())
        .map_err(|_| "run root contains NUL byte".to_string())?;
    let root_raw = unsafe {
        libc::open(
            c_root.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
        )
    };
    if root_raw < 0 {
        return Err(format!(
            "cannot open run root '{}': {}",
            canon_root.display(),
            io::Error::last_os_error()
        ));
    }
    let mut cur_fd = unsafe { OwnedFd::from_raw_fd(root_raw) };

    for seg in parent_segments {
        let c_seg = CString::new(seg.as_bytes())
            .map_err(|_| "path contains NUL byte".to_string())?;
        if create_missing {
            let rc = unsafe { libc::mkdirat(cur_fd.as_raw_fd(), c_seg.as_ptr(), 0o755) };
            if rc < 0 {
                let err = io::Error::last_os_error();
                if err.kind() != io::ErrorKind::AlreadyExists {
                    return Err(format!("cannot create directory '{}': {err}", seg.to_string_lossy()));
                }
            }
        }
        // Comment (invariant): O_NOFOLLOW + O_DIRECTORY on every segment defeats parent symlink swaps.
        let next_raw = unsafe {
            libc::openat(
                cur_fd.as_raw_fd(),
                c_seg.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if next_raw < 0 {
            let err = io::Error::last_os_error();
            if !create_missing && err.kind() == io::ErrorKind::NotFound {
                return Ok(None);
            }
            return Err(format!("cannot open directory '{}': {err}", seg.to_string_lossy()));
        }
        cur_fd = unsafe { OwnedFd::from_raw_fd(next_raw) };
    }
    Ok(Some(cur_fd))
}

#[cfg(unix)]
fn verify_fd_in_root_unix(file: &File, canon_root: &Path, rel_label: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::io::AsRawFd;
        match fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())) {
            Ok(fd_path) if !fd_path.starts_with(canon_root) => {
                return Err(format!("opened file descriptor lies outside run root: {rel_label}"));
            }
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("cannot verify opened descriptor for '{rel_label}': {e}")),
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (file, canon_root, rel_label);
    Ok(())
}

#[cfg(unix)]
fn check_leaf_not_link_or_dir_unix(
    dir_fd: std::os::unix::io::RawFd,
    c_leaf: &std::ffi::CString,
    rel_label: &str,
) -> Result<bool, String> {
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::fstatat(dir_fd, c_leaf.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) };
    if rc < 0 {
        let err = io::Error::last_os_error();
        if err.kind() == io::ErrorKind::NotFound {
            return Ok(false);
        }
        return Err(format!("cannot inspect '{rel_label}': {err}"));
    }
    let kind = st.st_mode & libc::S_IFMT;
    if kind == libc::S_IFLNK {
        return Err(format!("refusing to follow or replace symlink: {rel_label}"));
    }
    if kind == libc::S_IFDIR {
        return Err(format!("path is a directory, not a regular file: {rel_label}"));
    }
    if kind != libc::S_IFREG {
        return Err(format!("path is not a regular file: {rel_label}"));
    }
    Ok(true)
}

#[cfg(unix)]
fn read_resolved_no_follow(
    canon_root: &Path,
    target: &Path,
    rel_label: &str,
    max: Option<usize>,
) -> Result<Option<Vec<u8>>, String> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::io::{AsRawFd, FromRawFd, OwnedFd};

    let (parents, leaf) = split_relative_segments(canon_root, target, rel_label)?;
    let Some(dir_fd) = open_dir_chain_unix(canon_root, &parents, false)? else {
        return Ok(None);
    };
    let c_leaf = CString::new(leaf.as_bytes()).map_err(|_| "path contains NUL byte".to_string())?;
    let leaf_raw = unsafe {
        libc::openat(dir_fd.as_raw_fd(), c_leaf.as_ptr(), libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
    };
    if leaf_raw < 0 {
        let err = io::Error::last_os_error();
        if err.kind() == io::ErrorKind::NotFound {
            return Ok(None);
        }
        return Err(format!("cannot open '{rel_label}' for reading: {err}"));
    }
    let mut file = File::from(unsafe { OwnedFd::from_raw_fd(leaf_raw) });
    let meta = file.metadata().map_err(|e| format!("cannot inspect '{rel_label}': {e}"))?;
    if !meta.is_file() {
        return Err(format!("path is not a regular file: {rel_label}"));
    }
    verify_fd_in_root_unix(&file, canon_root, rel_label)?;
    let buf = read_open_file_bounded(&mut file, &meta, max, rel_label)?;
    Ok(Some(buf))
}

#[cfg(unix)]
fn write_resolved_no_follow(canon_root: &Path, target: &Path, rel_label: &str, data: &[u8]) -> Result<(), String> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::io::{AsRawFd, FromRawFd, OwnedFd};

    let (parents, leaf) = split_relative_segments(canon_root, target, rel_label)?;
    let dir_fd = open_dir_chain_unix(canon_root, &parents, true)?
        .ok_or_else(|| format!("cannot open parent directory for '{rel_label}'"))?;
    let c_leaf = CString::new(leaf.as_bytes()).map_err(|_| "path contains NUL byte".to_string())?;
    check_leaf_not_link_or_dir_unix(dir_fd.as_raw_fd(), &c_leaf, rel_label)?;

    let seq = TMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(".harness-mcp.tmp.{}.{seq}", std::process::id());
    let c_tmp = CString::new(tmp_name.as_bytes()).map_err(|_| "temp file name contains NUL byte".to_string())?;
    // Comment (invariant): atomic sibling temp file (O_CREAT|O_EXCL|O_NOFOLLOW) + fsync + renameat on dir_fd.
    let tmp_raw = unsafe {
        libc::openat(
            dir_fd.as_raw_fd(),
            c_tmp.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o644 as libc::c_uint,
        )
    };
    if tmp_raw < 0 {
        return Err(format!("cannot create temp file for '{rel_label}': {}", io::Error::last_os_error()));
    }
    let mut file = File::from(unsafe { OwnedFd::from_raw_fd(tmp_raw) });
    let write_res = (|| -> Result<(), String> {
        verify_fd_in_root_unix(&file, canon_root, rel_label)?;
        file.write_all(data).map_err(|e| format!("cannot write '{rel_label}': {e}"))?;
        file.sync_all().map_err(|e| format!("cannot fsync '{rel_label}': {e}"))?;
        Ok(())
    })();
    drop(file);
    if let Err(e) = write_res {
        unsafe { libc::unlinkat(dir_fd.as_raw_fd(), c_tmp.as_ptr(), 0); }
        return Err(e);
    }
    if let Err(e) = check_leaf_not_link_or_dir_unix(dir_fd.as_raw_fd(), &c_leaf, rel_label) {
        unsafe { libc::unlinkat(dir_fd.as_raw_fd(), c_tmp.as_ptr(), 0); }
        return Err(e);
    }
    let rc = unsafe { libc::renameat(dir_fd.as_raw_fd(), c_tmp.as_ptr(), dir_fd.as_raw_fd(), c_leaf.as_ptr()) };
    if rc < 0 {
        let err = io::Error::last_os_error();
        unsafe { libc::unlinkat(dir_fd.as_raw_fd(), c_tmp.as_ptr(), 0); }
        return Err(format!("cannot rename temp file into '{rel_label}': {err}"));
    }
    Ok(())
}

#[cfg(unix)]
fn remove_segments_no_follow(
    canon_root: &Path,
    parents: &[&std::ffi::OsStr],
    leaf: &std::ffi::OsStr,
    rel_label: &str,
) -> Result<bool, String> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::io::AsRawFd;

    let Some(dir_fd) = open_dir_chain_unix(canon_root, parents, false)? else {
        return Ok(false);
    };
    let c_leaf = CString::new(leaf.as_bytes()).map_err(|_| "path contains NUL byte".to_string())?;
    if !check_leaf_not_link_or_dir_unix(dir_fd.as_raw_fd(), &c_leaf, rel_label)? {
        return Ok(false);
    }
    let rc = unsafe { libc::unlinkat(dir_fd.as_raw_fd(), c_leaf.as_ptr(), 0) };
    if rc < 0 {
        let err = io::Error::last_os_error();
        if err.kind() == io::ErrorKind::NotFound {
            return Ok(false);
        }
        return Err(format!("cannot remove '{rel_label}': {err}"));
    }
    Ok(true)
}

#[cfg(windows)]
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

#[cfg(windows)]
fn ensure_dirs_no_reparse_windows(
    canon_root: &Path,
    parent_segments: &[&std::ffi::OsStr],
    create_missing: bool,
    rel_label: &str,
) -> Result<Option<PathBuf>, String> {
    use std::os::windows::fs::MetadataExt;
    let mut cur = canon_root.to_path_buf();
    for seg in parent_segments {
        cur.push(seg);
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 || meta.file_type().is_symlink() {
                    return Err(format!("directory segment is a symlink or reparse point: {rel_label}"));
                }
                if !meta.is_dir() {
                    return Err(format!("path segment is not a directory: {rel_label}"));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if create_missing {
                    fs::create_dir(&cur).map_err(|ce| format!("cannot create directory for '{rel_label}': {ce}"))?;
                } else {
                    return Ok(None);
                }
            }
            Err(e) => return Err(format!("cannot inspect directory for '{rel_label}': {e}")),
        }
    }
    Ok(Some(cur))
}

#[cfg(windows)]
fn read_resolved_no_follow(
    canon_root: &Path,
    target: &Path,
    rel_label: &str,
    max: Option<usize>,
) -> Result<Option<Vec<u8>>, String> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    let (parents, leaf) = split_relative_segments(canon_root, target, rel_label)?;
    let Some(parent_dir) = ensure_dirs_no_reparse_windows(canon_root, &parents, false, rel_label)? else {
        return Ok(None);
    };
    let full = parent_dir.join(leaf);
    let mut file = match OpenOptions::new().read(true).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(&full) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("cannot open '{rel_label}' for reading: {e}")),
    };
    let meta = file.metadata().map_err(|e| format!("cannot inspect '{rel_label}': {e}"))?;
    if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 || meta.file_type().is_symlink() {
        return Err(format!("refusing to follow link: {rel_label}"));
    }
    if !meta.is_file() {
        return Err(format!("path is not a regular file: {rel_label}"));
    }
    if !fs::canonicalize(&full).map_err(|e| format!("cannot canonicalize '{rel_label}': {e}"))?.starts_with(canon_root) {
        return Err(format!("opened path lies outside run root: {rel_label}"));
    }
    let buf = read_open_file_bounded(&mut file, &meta, max, rel_label)?;
    Ok(Some(buf))
}

#[cfg(windows)]
fn write_resolved_no_follow(canon_root: &Path, target: &Path, rel_label: &str, data: &[u8]) -> Result<(), String> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    let (parents, leaf) = split_relative_segments(canon_root, target, rel_label)?;
    let parent_dir = ensure_dirs_no_reparse_windows(canon_root, &parents, true, rel_label)?
        .ok_or_else(|| format!("cannot open parent directory for '{rel_label}'"))?;
    let full = parent_dir.join(leaf);
    if let Ok(meta) = fs::symlink_metadata(&full) {
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 || meta.file_type().is_symlink() {
            return Err(format!("refusing to follow or replace link: {rel_label}"));
        }
        if !meta.is_file() {
            return Err(format!("path is not a regular file: {rel_label}"));
        }
    }
    let seq = TMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = parent_dir.join(format!(".harness-mcp.tmp.{}.{seq}", std::process::id()));
    let mut file = OpenOptions::new().write(true).create_new(true).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&tmp_path).map_err(|e| format!("cannot create temp file for '{rel_label}': {e}"))?;
    let write_res = (|| -> Result<(), String> {
        if !fs::canonicalize(&tmp_path).map_err(|e| format!("cannot canonicalize temp file: {e}"))?.starts_with(canon_root) {
            return Err(format!("temp file lies outside run root: {rel_label}"));
        }
        file.write_all(data).map_err(|e| format!("cannot write '{rel_label}': {e}"))?;
        file.sync_all().map_err(|e| format!("cannot sync '{rel_label}': {e}"))?;
        Ok(())
    })();
    drop(file);
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    fs::rename(&tmp_path, &full).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("cannot rename temp file into '{rel_label}': {e}")
    })?;
    Ok(())
}

#[cfg(windows)]
fn remove_segments_no_follow(
    canon_root: &Path,
    parents: &[&std::ffi::OsStr],
    leaf: &std::ffi::OsStr,
    rel_label: &str,
) -> Result<bool, String> {
    use std::os::windows::fs::MetadataExt;
    let Some(parent_dir) = ensure_dirs_no_reparse_windows(canon_root, parents, false, rel_label)? else {
        return Ok(false);
    };
    let full = parent_dir.join(leaf);
    match fs::symlink_metadata(&full) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("cannot inspect '{rel_label}': {e}")),
        Ok(meta) => {
            if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 || meta.file_type().is_symlink() {
                return Err(format!("refusing to remove or follow link: {rel_label}"));
            }
            if meta.is_dir() {
                return Err(format!("path is a directory, not a regular file: {rel_label}"));
            }
            if !meta.is_file() {
                return Err(format!("path is not a regular file: {rel_label}"));
            }
        }
    }
    if !fs::canonicalize(&full).map_err(|e| format!("cannot canonicalize '{rel_label}': {e}"))?.starts_with(canon_root) {
        return Err(format!("path lies outside run root: {rel_label}"));
    }
    match fs::remove_file(&full) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("cannot remove '{rel_label}': {e}")),
    }
}

#[cfg(windows)]
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

#[cfg(windows)]
fn ensure_dirs_no_reparse_windows(
    canon_root: &Path,
    parent_segments: &[&std::ffi::OsStr],
    create_missing: bool,
    rel_label: &str,
) -> Result<PathBuf, String> {
    use std::os::windows::fs::MetadataExt;

    let mut cur = canon_root.to_path_buf();
    for seg in parent_segments {
        cur.push(seg);
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
                    || meta.file_type().is_symlink()
                {
                    return Err(format!(
                        "directory segment is a symlink or reparse point: {rel_label}"
                    ));
                }
                if !meta.is_dir() {
                    return Err(format!(
                        "path segment is not a directory: {rel_label}"
                    ));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound && create_missing => {
                fs::create_dir(&cur).map_err(|ce| {
                    format!("cannot create directory for '{rel_label}': {ce}")
                })?;
            }
            Err(e) => {
                return Err(format!("cannot inspect directory for '{rel_label}': {e}"));
            }
        }
    }
    Ok(cur)
}

#[cfg(windows)]
fn read_resolved_no_follow(
    canon_root: &Path,
    target: &Path,
    rel_label: &str,
) -> Result<Vec<u8>, String> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};

    let (parents, leaf) = split_relative_segments(canon_root, target, rel_label)?;
    let parent_dir = ensure_dirs_no_reparse_windows(canon_root, &parents, false, rel_label)?;
    let full = parent_dir.join(leaf);
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&full)
        .map_err(|e| format!("cannot open '{rel_label}' for reading: {e}"))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("cannot inspect '{rel_label}': {e}"))?;
    if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
        || meta.file_type().is_symlink()
    {
        return Err(format!("refusing to follow link: {rel_label}"));
    }
    if !meta.is_file() {
        return Err(format!("path is not a regular file: {rel_label}"));
    }
    let canon_now = fs::canonicalize(&full)
        .map_err(|e| format!("cannot canonicalize '{rel_label}': {e}"))?;
    if !canon_now.starts_with(canon_root) {
        return Err(format!("opened path lies outside run root: {rel_label}"));
    }
    let mut buf = Vec::new();
    file.read_to_end(&mut buf)
        .map_err(|e| format!("cannot read '{rel_label}': {e}"))?;
    Ok(buf)
}

#[cfg(windows)]
fn write_resolved_no_follow(
    canon_root: &Path,
    target: &Path,
    rel_label: &str,
    data: &[u8],
) -> Result<(), String> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};

    let (parents, leaf) = split_relative_segments(canon_root, target, rel_label)?;
    let parent_dir = ensure_dirs_no_reparse_windows(canon_root, &parents, true, rel_label)?;
    let full = parent_dir.join(leaf);
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&full)
        .map_err(|e| format!("cannot open '{rel_label}' for writing: {e}"))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("cannot inspect '{rel_label}': {e}"))?;
    if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
        || meta.file_type().is_symlink()
    {
        return Err(format!("refusing to follow link: {rel_label}"));
    }
    if !meta.is_file() {
        return Err(format!("path is not a regular file: {rel_label}"));
    }
    let canon_now = fs::canonicalize(&full)
        .map_err(|e| format!("cannot canonicalize '{rel_label}': {e}"))?;
    if !canon_now.starts_with(canon_root) {
        return Err(format!("opened path lies outside run root: {rel_label}"));
    }
    file.set_len(0)
        .map_err(|e| format!("cannot truncate '{rel_label}': {e}"))?;
    file.write_all(data)
        .map_err(|e| format!("cannot write '{rel_label}': {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
            stack: Some("phaser".to_string()),
            repo: true,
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

    #[test]
    fn lock_excludes_concurrent_holders_and_releases_on_drop() {
        let tmp = TempDir::new("lock");
        let run = make_run(&tmp.0, "run-lock-1");

        let guard = run.lock("edits").unwrap();
        assert!(run.state.join("edits.lock").is_file());
        assert!(run.try_lock("edits").unwrap().is_none());

        // Distinct lock name on the same run is independent.
        let jobs_guard = run.try_lock("jobs").unwrap();
        assert!(jobs_guard.is_some());
        drop(jobs_guard);

        drop(guard);
        let reacquired = run.try_lock("edits").unwrap();
        assert!(reacquired.is_some());
        drop(reacquired);

        // lock_within times out with a clear error while held, then succeeds once dropped.
        let held_timeout = run.lock("edits").unwrap();
        let err = run
            .lock_within("edits", Duration::from_millis(35))
            .unwrap_err();
        assert!(err.contains("timed out"), "unexpected error: {err}");
        drop(held_timeout);
        let acquired = run
            .lock_within("edits", Duration::from_millis(200))
            .unwrap();
        drop(acquired);

        // Cross-thread blocking test.
        let run_clone = run.clone();
        let held = run.lock("edits").unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            let _g = run_clone.lock("edits").unwrap();
            tx.send(()).unwrap();
        });
        assert!(rx.recv_timeout(Duration::from_millis(60)).is_err());
        drop(held);
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        handle.join().unwrap();

        // Invalid lock names refused.
        assert!(run.lock("").is_err());
        assert!(run.lock("../escape").is_err());
        assert!(run.lock("a/b").is_err());
        assert!(run.lock("con").is_err());
        assert!(run.lock("a:b").is_err());
    }

    #[test]
    fn resolve_refuses_colon_trailing_dot_space_and_windows_devices() {
        let tmp = TempDir::new("win-names");
        let run = make_run(&tmp.0, "run-names-1");

        for bad in [
            "file:stream",
            "sub/file:data",
            "C:relative",
            "trailing.",
            "dir./file.txt",
            "trailing ",
            "dir /file.txt",
            "...",
            "CON",
            "con",
            "con.txt",
            "PRN.html",
            "aux.tar.gz",
            "NUL",
            "sub/nul.js",
            "COM1",
            "com9.log",
            "LPT1",
            "lpt9.txt",
        ] {
            assert!(run.resolve(bad).is_err(), "expected refusal for '{bad}'");
        }

        for good in ["config.json", "com10.txt", "my_nul.txt", ".hidden", "sub/.env"] {
            assert!(run.resolve(good).is_ok(), "expected acceptance for '{good}'");
        }
    }

    #[test]
    fn read_file_and_write_file_roundtrip_and_refuse_escapes() {
        let tmp = TempDir::new("safe-io");
        let run = make_run(&tmp.0, "run-io-1");

        assert_eq!(run.read_file("missing.html").unwrap(), None);
        assert_eq!(run.read_file("no_dir/missing.html").unwrap(), None);
        assert!(!run.remove_file("missing.html").unwrap());
        assert!(!run.remove_file("no_dir/missing.html").unwrap());

        run.write_file("nested/page.html", b"<html>hello world</html>")
            .unwrap();
        assert_eq!(
            run.read_file("nested/page.html").unwrap().as_deref(),
            Some(b"<html>hello world</html>".as_slice())
        );

        // Atomic overwrite with shorter content must replace cleanly and leave no temp files.
        run.write_file("nested/page.html", b"short").unwrap();
        assert_eq!(
            run.read_file("nested/page.html").unwrap().as_deref(),
            Some(b"short".as_slice())
        );
        let nested_entries: Vec<_> = fs::read_dir(run.root.join("nested"))
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert_eq!(nested_entries.len(), 1);

        // remove_file refuses directories and removes regular files.
        assert!(run.remove_file("nested").is_err());
        assert!(run.remove_file("nested/page.html").unwrap());
        assert_eq!(run.read_file("nested/page.html").unwrap(), None);
        assert!(!run.remove_file("nested/page.html").unwrap());

        assert!(run.read_file("../state/run.json").is_err());
        assert!(run.write_file("../state/pwn.txt", b"x").is_err());
        assert!(run.remove_file("../state/run.json").is_err());
        assert!(run.write_file("con.txt", b"x").is_err());
        assert!(run.read_file(".").is_err());
        assert!(run.write_file("", b"x").is_err());
        assert!(run.remove_file("").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn read_and_write_file_defeat_toctou_symlink_swap() {
        use std::os::unix::fs::symlink;

        let tmp = TempDir::new("toctou");
        let run = make_run(&tmp.0, "run-toctou-1");
        let canon_root = fs::canonicalize(&run.root).unwrap();

        let outside = tmp.0.join("outside");
        fs::create_dir_all(&outside).unwrap();
        let secret = outside.join("secret.txt");
        fs::write(&secret, b"keep-me").unwrap();

        // Leaf swapped to symlink after resolve().
        fs::write(run.root.join("victim.txt"), b"orig").unwrap();
        let target = run.resolve("victim.txt").unwrap();
        fs::remove_file(run.root.join("victim.txt")).unwrap();
        symlink(&secret, run.root.join("victim.txt")).unwrap();

        assert!(read_resolved_no_follow(&canon_root, &target, "victim.txt", None).is_err());
        assert!(write_resolved_no_follow(&canon_root, &target, "victim.txt", b"pwned").is_err());
        assert_eq!(fs::read(&secret).unwrap(), b"keep-me");

        // Parent directory swapped to symlink after resolve().
        fs::create_dir_all(run.root.join("sub")).unwrap();
        fs::write(run.root.join("sub/item.txt"), b"orig").unwrap();
        let target2 = run.resolve("sub/item.txt").unwrap();
        fs::remove_dir_all(run.root.join("sub")).unwrap();
        symlink(&outside, run.root.join("sub")).unwrap();

        assert!(read_resolved_no_follow(&canon_root, &target2, "sub/item.txt", None).is_err());
        assert!(write_resolved_no_follow(&canon_root, &target2, "sub/item.txt", b"pwned").is_err());
        assert!(!outside.join("item.txt").exists());

        // remove_file never follows or deletes a symlink or its target.
        fs::write(run.root.join("real.txt"), b"keep").unwrap();
        symlink("real.txt", run.root.join("sym_to_real")).unwrap();
        assert!(run.remove_file("sym_to_real").is_err());
        assert!(run.root.join("real.txt").is_file());
    }

    #[test]
    fn read_file_max_enforces_byte_limit_and_reports_size() {
        let tmp = TempDir::new("read-max");
        let run = make_run(&tmp.0, "run-max-1");

        assert_eq!(run.read_file_max("missing.txt", 16).unwrap(), None);

        run.write_file("exact.txt", b"12345").unwrap();
        assert_eq!(
            run.read_file_max("exact.txt", 5).unwrap().as_deref(),
            Some(b"12345".as_slice())
        );

        let err = run.read_file_max("exact.txt", 4).unwrap_err();
        assert!(err.contains('5') && err.contains('4'), "error should name size and limit: {err}");
    }
}
