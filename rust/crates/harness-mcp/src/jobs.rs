// /llm_harness/rust/crates/harness-mcp/src/jobs.rs
//! Slice 2 of the remote worker server (`docs/specs/mcp-worker.md`, sections 3.6 and 5):
//! long-running containerized jobs (`job_start`, `job_status`, `job_stop`, `recover_jobs`,
//! `sweep_expired_jobs`) scoped strictly to a `&crate::run::Run`.
//!
//! No HTTP, no process-wide state, and no shell execution:
//! - Jobs come only from a `JobCatalog` loaded and validated when the server starts.
//! - A run names a job and passes relative paths inside `run.root` (verified via
//!   `Run::resolve` and mapped to `/work/...`), never command fragments.
//! - Docker arguments are built in one pure function (`build_docker_run_args`) so tests
//!   can verify all isolation and security invariants without Docker.
//! - Per-run job state and snapshotted logs live under `run.state/jobs/`, enabling
//!   idempotent retries (`request_id`) and recovery across server restarts.

use crate::run::Run;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const DEFAULT_CONTAINER_USER: &str = "1000:1000";
/// Size of each tmpfs a job puts below /repo (`repo_tmpfs`) when its `limits.repo_tmpfs_mb` names none.
pub const DEFAULT_REPO_TMPFS_MB: u64 = 256;
pub const MAX_REPO_TMPFS_DIRS: usize = 8;
pub const DEFAULT_MAX_RUNNING_JOBS: usize = 4;
pub const DEFAULT_OUTPUT_CHUNK_BYTES: usize = 32_768;
pub const MAX_OUTPUT_CHUNK_BYTES: usize = 40_000;
pub const MAX_LOG_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_LOG_SAVE_ATTEMPTS: u32 = 3;
pub const MAX_STATUS_WAIT_MS: u64 = 25_000;
pub const NETWORK_ALLOWED_JOB: &str = "repo_install";

pub const LABEL_MANAGED: &str = "harness.mcp";
pub const LABEL_RUN_ID: &str = "harness.mcp.run_id";
pub const LABEL_JOB_ID: &str = "harness.mcp.job_id";
pub const LABEL_JOB_NAME: &str = "harness.mcp.job_name";
pub const LABEL_REQUEST_ID: &str = "harness.mcp.request_id";
pub const LABEL_REQUEST_FP: &str = "harness.mcp.request_fp";
pub const LABEL_TIMEOUT_SECS: &str = "harness.mcp.timeout_secs";
pub const LABEL_DEADLINE_UNIX_SECS: &str = "harness.mcp.deadline_unix_secs";

const SHELL_NAMES: &[&str] = &[
    "sh",
    "bash",
    "dash",
    "ash",
    "zsh",
    "ksh",
    "csh",
    "tcsh",
    "fish",
    "cmd",
    "powershell",
    "pwsh",
];

fn default_true() -> bool {
    true
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn default_non_root_user() -> Option<String> {
    Some(DEFAULT_CONTAINER_USER.to_string())
}

pub const DEFAULT_WORKDIR: &str = "/work";
pub const MAX_PATH_LIST_ITEMS: usize = 16;
pub const MAX_OPTION_URL_LEN: usize = 512;

fn default_max_running_jobs() -> usize {
    DEFAULT_MAX_RUNNING_JOBS
}

fn default_workdir() -> String {
    DEFAULT_WORKDIR.to_string()
}

fn default_tmpfs_mounts() -> Vec<String> {
    vec!["/tmp".to_string(), "/home/node".to_string()]
}

fn default_max_path_list_items() -> usize {
    MAX_PATH_LIST_ITEMS
}

/// A host folder mounted read-only into a job container.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadOnlyMount {
    pub host_path: PathBuf,
    pub container_path: String,
}

/// Resource and wall-clock limits enforced on a job container.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobLimits {
    pub memory_mb: u64,
    pub cpus: f64,
    pub pids_limit: u32,
    pub timeout_secs: u64,
    #[serde(default)]
    pub shm_size_mb: Option<u64>,
    /// Size in MiB of each `repo_tmpfs` folder (default `DEFAULT_REPO_TMPFS_MB`, at most `memory_mb`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_tmpfs_mb: Option<u64>,
}

/// A named path parameter accepted by a job (always resolved inside `run.root`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathParam {
    pub name: String,
    #[serde(default)]
    pub flag: Option<String>,
    #[serde(default = "default_true")]
    pub required: bool,
    #[serde(default)]
    pub must_exist: bool,
}

/// A named list-of-paths parameter accepted by a job (every entry resolved inside `run.root`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathListParam {
    pub name: String,
    #[serde(default)]
    pub flag: Option<String>,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub must_exist: bool,
    #[serde(default = "default_max_path_list_items")]
    pub max_items: usize,
}

/// Strict value type for a server-declared optional CLI flag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OptionKind {
    Int { min: i64, max: i64 },
    Float { min: f64, max: f64 },
    Bool,
    Enum { values: Vec<String> },
    CsvEnum { values: Vec<String> },
    HttpUrl,
}

/// A server-declared typed option accepted by `job_start` (never arbitrary flags or shell text).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OptionParam {
    pub name: String,
    pub flag: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub default: Option<String>,
    pub kind: OptionKind,
}

/// Definition of one allowed job, loaded when the server starts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobSpec {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub image: String,
    pub command: Vec<String>,
    pub limits: JobLimits,
    #[serde(default)]
    pub network: bool,
    #[serde(default)]
    pub read_only_mounts: Vec<ReadOnlyMount>,
    #[serde(default)]
    pub path_params: Vec<PathParam>,
    #[serde(default = "default_non_root_user")]
    pub user: Option<String>,
    #[serde(default)]
    pub allow_image_default_user: bool,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default = "default_workdir")]
    pub workdir: String,
    #[serde(default = "default_true")]
    pub read_only_rootfs: bool,
    #[serde(default = "default_tmpfs_mounts")]
    pub tmpfs: Vec<String>,
    #[serde(default)]
    pub mount_repo_ro: bool,
    /// Folders below the read-only /repo that become a tmpfs owned by the job's user (catalog only).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repo_tmpfs: Vec<String>,
    #[serde(default)]
    pub path_list_params: Vec<PathListParam>,
    #[serde(default)]
    pub option_params: Vec<OptionParam>,
    #[serde(default)]
    pub check_stdout_json_ok: bool,
}

/// Server-startup catalog of allowed jobs and per-run concurrency cap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobCatalog {
    pub jobs: Vec<JobSpec>,
    #[serde(default = "default_max_running_jobs")]
    pub max_running_jobs: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct JobStartRequest {
    pub request_id: String,
    pub job: String,
    #[serde(default)]
    pub paths: BTreeMap<String, String>,
    #[serde(default)]
    pub path_lists: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub options: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobStatusRequest {
    pub job_id: String,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub max_bytes: Option<usize>,
    #[serde(default)]
    pub wait_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobStopRequest {
    pub job_id: String,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub max_bytes: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Running,
    Succeeded,
    Failed,
    Stopped,
    TimedOut,
    Lost,
}

impl JobState {
    pub fn is_terminal(self) -> bool {
        !matches!(self, JobState::Running)
    }
}

/// Persisted metadata for one job inside `run.state/jobs/records/<job_id>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobRecord {
    pub job_id: String,
    pub run_id: String,
    pub request_id: String,
    pub request_fingerprint: String,
    pub job_name: String,
    pub container_name: String,
    pub container_id: Option<String>,
    pub state: JobState,
    pub exit_code: Option<i32>,
    pub started_at_unix_secs: u64,
    pub finished_at_unix_secs: Option<u64>,
    pub timeout_secs: u64,
    pub deadline_unix_secs: u64,
    pub error: Option<String>,
    #[serde(default)]
    pub output_truncated: bool,
    #[serde(default)]
    pub logs_saved: bool,
    #[serde(default)]
    pub log_save_attempts: u32,
    #[serde(default)]
    pub container_removed: bool,
    #[serde(default)]
    pub starting: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub check_stdout_json_ok: bool,
    /// Bytes of output (stdout + stderr) the server had kept when it last saved the running job's output.
    #[serde(default)]
    pub output_bytes_seen: usize,
    /// When a status call last saw the output grow (accurate to the interval between status calls).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_output_at_unix_secs: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobStartResponse {
    pub job: JobRecord,
    pub deduplicated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobStatus {
    pub job_id: String,
    pub job_name: String,
    pub request_id: String,
    pub state: JobState,
    pub exit_code: Option<i32>,
    pub started_at_unix_secs: u64,
    pub finished_at_unix_secs: Option<u64>,
    pub elapsed_ms: u64,
    pub timeout_secs: u64,
    pub error: Option<String>,
    pub output: String,
    pub stdout: String,
    pub stderr: String,
    pub next_cursor: String,
    pub has_more: bool,
    pub total_bytes: usize,
    pub truncated: bool,
    /// Seconds since a status call last saw the output grow (accurate to the interval between status calls).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_output_secs_ago: Option<u64>,
    /// The last lines of stdout, then of stderr (prefixed "stderr: "), each cut at 300 characters.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub last_lines: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notices: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum JobError {
    InvalidConfig(String),
    UnknownJob(String),
    InvalidRequest(String),
    UnknownPathParam { job: String, param: String },
    MissingPathParam { job: String, param: String },
    InvalidPath { param: String, detail: String },
    UnknownOption { job: String, option: String },
    MissingOption { job: String, option: String },
    InvalidOption { option: String, detail: String },
    IdempotencyConflict { request_id: String },
    TooManyRunningJobs { limit: usize },
    NotFound { job_id: String },
    InvalidCursor(String),
    Docker(String),
    Io(String),
}

impl fmt::Display for JobError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            JobError::InvalidConfig(s) => write!(f, "invalid job config: {s}"),
            JobError::UnknownJob(s) => write!(f, "unknown job: {s}"),
            JobError::InvalidRequest(s) => write!(f, "invalid job request: {s}"),
            JobError::UnknownPathParam { job, param } => {
                write!(f, "job '{job}' does not accept path parameter '{param}'")
            }
            JobError::MissingPathParam { job, param } => {
                write!(f, "job '{job}' requires path parameter '{param}'")
            }
            JobError::InvalidPath { param, detail } => {
                write!(f, "invalid path for '{param}': {detail}")
            }
            JobError::UnknownOption { job, option } => {
                write!(f, "job '{job}' does not accept option '{option}'")
            }
            JobError::MissingOption { job, option } => {
                write!(f, "job '{job}' requires option '{option}'")
            }
            JobError::InvalidOption { option, detail } => {
                write!(f, "invalid option '{option}': {detail}")
            }
            JobError::IdempotencyConflict { request_id } => {
                write!(
                    f,
                    "request_id '{request_id}' was already used with different job parameters"
                )
            }
            JobError::TooManyRunningJobs { limit } => {
                write!(f, "running job limit ({limit}) reached for this run")
            }
            JobError::NotFound { job_id } => write!(f, "job not found: {job_id}"),
            JobError::InvalidCursor(s) => write!(f, "invalid output cursor: {s}"),
            JobError::Docker(s) => write!(f, "docker error: {s}"),
            JobError::Io(s) => write!(f, "i/o error: {s}"),
        }
    }
}

impl std::error::Error for JobError {}

impl From<std::io::Error> for JobError {
    fn from(e: std::io::Error) -> Self {
        JobError::Io(e.to_string())
    }
}

/// Captured output of a single `docker` CLI invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockerOutput {
    pub exit_code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Narrow abstraction over the `docker` CLI so tests run without Docker or global state.
pub trait DockerRunner {
    fn run(&self, args: &[String], timeout_secs: u64) -> Result<DockerOutput, String>;
}

/// Production `DockerRunner` invoking the local `docker` binary.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemDocker;

impl DockerRunner for SystemDocker {
    fn run(&self, args: &[String], timeout_secs: u64) -> Result<DockerOutput, String> {
        let mut child = Command::new("docker")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("failed to spawn docker: {e}"))?;

        let mut so = child.stdout.take();
        let mut se = child.stderr.take();
        let h_out = std::thread::spawn(move || match so.as_mut() {
            Some(r) => read_bounded(r, MAX_LOG_BYTES),
            None => Vec::new(),
        });
        let h_err = std::thread::spawn(move || match se.as_mut() {
            Some(r) => read_bounded(r, MAX_LOG_BYTES),
            None => Vec::new(),
        });

        let started = Instant::now();
        let limit = Duration::from_secs(timeout_secs.max(1));
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let stdout = h_out.join().unwrap_or_default();
                    let stderr = h_err.join().unwrap_or_default();
                    return Ok(DockerOutput {
                        exit_code: status.code(),
                        stdout,
                        stderr,
                    });
                }
                Ok(None) => {
                    if started.elapsed() >= limit {
                        let _ = child.kill();
                        let _ = child.wait();
                        let _ = h_out.join();
                        let _ = h_err.join();
                        return Err(format!("docker command timed out after {timeout_secs}s"));
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("failed waiting on docker: {e}"));
                }
            }
        }
    }
}

impl JobSpec {
    /// Validate all security, resource, command, mount, and user invariants of this job.
    pub fn validate(&self) -> Result<(), JobError> {
        if self.name.is_empty()
            || self.name.len() > 64
            || !self
                .name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
        {
            return Err(JobError::InvalidConfig(format!(
                "job name '{}' must be 1..=64 chars of [a-z0-9_-]",
                self.name
            )));
        }

        if self.image.is_empty()
            || self.image.starts_with('-')
            || self
                .image
                .chars()
                .any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(JobError::InvalidConfig(format!(
                "job '{}' has invalid image '{}'",
                self.name, self.image
            )));
        }

        if self.command.is_empty() {
            return Err(JobError::InvalidConfig(format!(
                "job '{}' command must not be empty",
                self.name
            )));
        }
        for (idx, word) in self.command.iter().enumerate() {
            if word.is_empty() || word.contains('\0') {
                return Err(JobError::InvalidConfig(format!(
                    "job '{}' command[{idx}] must be non-empty without NUL",
                    self.name
                )));
            }
        }
        if is_shell_command(&self.command) {
            return Err(JobError::InvalidConfig(format!(
                "job '{}' must not run through a shell ({})",
                self.name, self.command[0]
            )));
        }
        if self.command[0].starts_with('{') && self.command[0].ends_with('}') {
            return Err(JobError::InvalidConfig(format!(
                "job '{}' command[0] must not be a placeholder",
                self.name
            )));
        }

        if self.limits.memory_mb == 0 {
            return Err(JobError::InvalidConfig(format!(
                "job '{}' memory_mb must be > 0",
                self.name
            )));
        }
        if !self.limits.cpus.is_finite() || self.limits.cpus < 0.01 {
            return Err(JobError::InvalidConfig(format!(
                "job '{}' cpus must be finite and >= 0.01",
                self.name
            )));
        }
        if self.limits.pids_limit == 0 {
            return Err(JobError::InvalidConfig(format!(
                "job '{}' pids_limit must be > 0",
                self.name
            )));
        }
        if self.limits.timeout_secs == 0 {
            return Err(JobError::InvalidConfig(format!(
                "job '{}' timeout_secs must be > 0",
                self.name
            )));
        }

        if self.network && self.name != NETWORK_ALLOWED_JOB {
            return Err(JobError::InvalidConfig(format!(
                "job '{}' may not enable network (only '{}' may)",
                self.name, NETWORK_ALLOWED_JOB
            )));
        }

        match &self.user {
            Some(user) => validate_non_root_user(&self.name, user)?,
            None => {
                if !self.allow_image_default_user {
                    return Err(JobError::InvalidConfig(format!(
                        "job '{}' must set a non-root user unless allow_image_default_user is true",
                        self.name
                    )));
                }
            }
        }

        let mut seen_mounts = BTreeSet::new();
        for m in &self.read_only_mounts {
            validate_ro_mount(&self.name, m, &mut seen_mounts)?;
        }

        let mut seen_params = BTreeSet::new();
        for p in &self.path_params {
            if p.name.is_empty()
                || !p
                    .name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return Err(JobError::InvalidConfig(format!(
                    "job '{}' has invalid path param name '{}'",
                    self.name, p.name
                )));
            }
            if !seen_params.insert(p.name.as_str()) {
                return Err(JobError::InvalidConfig(format!(
                    "job '{}' has duplicate path param '{}'",
                    self.name, p.name
                )));
            }
            if let Some(ref flag) = p.flag {
                if flag.len() < 2
                    || !flag.starts_with('-')
                    || flag.chars().any(|c| c.is_whitespace() || c.is_control())
                {
                    return Err(JobError::InvalidConfig(format!(
                        "job '{}' path param '{}' has invalid flag '{flag}'",
                        self.name, p.name
                    )));
                }
                let placeholder = format!("{{{}}}", p.name);
                if self.command.iter().any(|w| w == &placeholder) {
                    return Err(JobError::InvalidConfig(format!(
                        "job '{}' path param '{}' cannot use both flag and command placeholder",
                        self.name, p.name
                    )));
                }
            }
        }

        if self.limits.shm_size_mb == Some(0) {
            return Err(JobError::InvalidConfig(format!(
                "job '{}' shm_size_mb must be > 0",
                self.name
            )));
        }

        if !self.workdir.starts_with('/')
            || self.workdir.chars().any(|c| c.is_whitespace() || c.is_control())
            || self.workdir.split('/').any(|seg| seg == "..")
        {
            return Err(JobError::InvalidConfig(format!(
                "job '{}' has invalid workdir '{}'",
                self.name, self.workdir
            )));
        }

        let mut seen_tmpfs = BTreeSet::new();
        for t in &self.tmpfs {
            if !t.starts_with('/')
                || t == "/"
                || t == "/work"
                || t.starts_with("/work/")
                || t == "/repo"
                || t.starts_with("/repo/")
                || t.chars().any(|c| c.is_whitespace() || c.is_control())
                || t.split('/').any(|seg| seg == "..")
            {
                return Err(JobError::InvalidConfig(format!(
                    "job '{}' has invalid tmpfs target '{t}'",
                    self.name
                )));
            }
            if !seen_tmpfs.insert(t.as_str()) {
                return Err(JobError::InvalidConfig(format!(
                    "job '{}' has duplicate tmpfs target '{t}'",
                    self.name
                )));
            }
        }

        if self.mount_repo_ro
            && seen_mounts
                .iter()
                .any(|cp| cp == "/repo" || cp.starts_with("/repo/"))
        {
            return Err(JobError::InvalidConfig(format!(
                "job '{}' cannot mount both mount_repo_ro and a read_only_mount under /repo",
                self.name
            )));
        }

        if !self.repo_tmpfs.is_empty() {
            if !self.mount_repo_ro {
                return Err(JobError::InvalidConfig(format!(
                    "job '{}' lists repo_tmpfs but does not mount the repo (mount_repo_ro is false)",
                    self.name
                )));
            }
            if self.repo_tmpfs.len() > MAX_REPO_TMPFS_DIRS {
                return Err(JobError::InvalidConfig(format!(
                    "job '{}' lists more than {MAX_REPO_TMPFS_DIRS} repo_tmpfs folders",
                    self.name
                )));
            }
            if self.user.as_deref().and_then(numeric_user_ids).is_none() {
                return Err(JobError::InvalidConfig(format!(
                    "job '{}' lists repo_tmpfs, which needs a numeric user 'uid:gid' to own the folders",
                    self.name
                )));
            }
            let mut seen_repo_tmpfs = BTreeSet::new();
            for d in &self.repo_tmpfs {
                validate_repo_tmpfs_dir(&self.name, d)?;
                if !seen_repo_tmpfs.insert(d.as_str()) {
                    return Err(JobError::InvalidConfig(format!(
                        "job '{}' has duplicate repo_tmpfs folder '{d}'",
                        self.name
                    )));
                }
            }
        }
        if self.limits.repo_tmpfs_mb.is_some() || !self.repo_tmpfs.is_empty() {
            let mb = self.limits.repo_tmpfs_mb.unwrap_or(DEFAULT_REPO_TMPFS_MB);
            if mb == 0 || mb > self.limits.memory_mb {
                return Err(JobError::InvalidConfig(format!(
                    "job '{}' repo_tmpfs_mb {mb} must be between 1 and memory_mb ({})",
                    self.name, self.limits.memory_mb
                )));
            }
        }

        for pl in &self.path_list_params {
            if pl.name.is_empty()
                || !pl
                    .name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return Err(JobError::InvalidConfig(format!(
                    "job '{}' has invalid path_list param name '{}'",
                    self.name, pl.name
                )));
            }
            if !seen_params.insert(pl.name.as_str()) {
                return Err(JobError::InvalidConfig(format!(
                    "job '{}' has duplicate path param '{}'",
                    self.name, pl.name
                )));
            }
            if pl.max_items == 0 || pl.max_items > 64 {
                return Err(JobError::InvalidConfig(format!(
                    "job '{}' path_list '{}' max_items must be in 1..=64",
                    self.name, pl.name
                )));
            }
            if let Some(ref flag) = pl.flag {
                if flag.len() < 2
                    || !flag.starts_with('-')
                    || flag.chars().any(|c| c.is_whitespace() || c.is_control())
                {
                    return Err(JobError::InvalidConfig(format!(
                        "job '{}' path_list '{}' has invalid flag '{flag}'",
                        self.name, pl.name
                    )));
                }
            }
        }

        let mut seen_opts = BTreeSet::new();
        for o in &self.option_params {
            if o.name.is_empty()
                || !o
                    .name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return Err(JobError::InvalidConfig(format!(
                    "job '{}' has invalid option name '{}'",
                    self.name, o.name
                )));
            }
            if !seen_opts.insert(o.name.as_str()) {
                return Err(JobError::InvalidConfig(format!(
                    "job '{}' has duplicate option '{}'",
                    self.name, o.name
                )));
            }
            if o.flag.len() < 2
                || !o.flag.starts_with('-')
                || o.flag.chars().any(|c| c.is_whitespace() || c.is_control())
            {
                return Err(JobError::InvalidConfig(format!(
                    "job '{}' option '{}' has invalid flag '{}'",
                    self.name, o.name, o.flag
                )));
            }
            match &o.kind {
                OptionKind::Int { min, max } => {
                    if min > max {
                        return Err(JobError::InvalidConfig(format!(
                            "job '{}' option '{}' has invalid int bounds",
                            self.name, o.name
                        )));
                    }
                }
                OptionKind::Float { min, max } => {
                    if !min.is_finite() || !max.is_finite() || min > max {
                        return Err(JobError::InvalidConfig(format!(
                            "job '{}' option '{}' has invalid float bounds",
                            self.name, o.name
                        )));
                    }
                }
                OptionKind::Enum { values } | OptionKind::CsvEnum { values } => {
                    if values.is_empty()
                        || values.iter().any(|v| {
                            v.is_empty()
                                || v.contains(',')
                                || v.chars().any(|c| c.is_whitespace() || c.is_control())
                        })
                    {
                        return Err(JobError::InvalidConfig(format!(
                            "job '{}' option '{}' has invalid enum values",
                            self.name, o.name
                        )));
                    }
                }
                OptionKind::Bool | OptionKind::HttpUrl => {}
            }
        }

        for (k, v) in &self.env {
            if k.is_empty()
                || k.contains('=')
                || k.chars().any(|c| c.is_whitespace() || c.is_control())
                || v.contains('\0')
            {
                return Err(JobError::InvalidConfig(format!(
                    "job '{}' has invalid env entry '{k}'",
                    self.name
                )));
            }
        }

        Ok(())
    }
}

impl JobCatalog {
    /// Parse and validate a job catalog from JSON text.
    pub fn from_json(text: &str) -> Result<Self, JobError> {
        let catalog: JobCatalog = serde_json::from_str(text)
            .map_err(|e| JobError::InvalidConfig(format!("failed to parse job catalog JSON: {e}")))?;
        catalog.validate()?;
        Ok(catalog)
    }

    /// Read, parse, and validate a job catalog file at server startup.
    pub fn from_file(path: &Path) -> Result<Self, JobError> {
        let text = fs::read_to_string(path).map_err(|e| {
            JobError::InvalidConfig(format!("failed to read job catalog '{}': {e}", path.display()))
        })?;
        Self::from_json(&text)
    }

    /// Validate every job in the catalog and ensure names are unique.
    pub fn validate(&self) -> Result<(), JobError> {
        if self.max_running_jobs == 0 {
            return Err(JobError::InvalidConfig(
                "max_running_jobs must be > 0".to_string(),
            ));
        }
        let mut seen = BTreeSet::new();
        for spec in &self.jobs {
            spec.validate()?;
            if !seen.insert(spec.name.as_str()) {
                return Err(JobError::InvalidConfig(format!(
                    "duplicate job name '{}'",
                    spec.name
                )));
            }
        }
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&JobSpec> {
        self.jobs.iter().find(|j| j.name == name)
    }

    /// The six jobs specified in `docs/specs/mcp-worker.md` section 3.6
    /// (`worker_self_test` is intentionally omitted; only `repo_install` has network).
    pub fn default_worker_catalog(image: impl Into<String>, tools_dir: PathBuf) -> Self {
        let image = image.into();
        let tools_mount = vec![ReadOnlyMount {
            host_path: tools_dir,
            container_path: "/tools".to_string(),
        }];
        let make = |name: &str,
                    cmd: Vec<&str>,
                    mem: u64,
                    cpus: f64,
                    pids: u32,
                    timeout: u64,
                    shm: Option<u64>,
                    net: bool,
                    params: Vec<PathParam>| JobSpec {
            name: name.to_string(),
            description: None,
            image: image.clone(),
            command: cmd.into_iter().map(String::from).collect(),
            limits: JobLimits {
                memory_mb: mem,
                cpus,
                pids_limit: pids,
                timeout_secs: timeout,
                shm_size_mb: shm,
                repo_tmpfs_mb: None,
            },
            network: net,
            read_only_mounts: tools_mount.clone(),
            path_params: params,
            user: default_non_root_user(),
            allow_image_default_user: false,
            env: BTreeMap::new(),
            workdir: default_workdir(),
            read_only_rootfs: true,
            tmpfs: default_tmpfs_mounts(),
            mount_repo_ro: false,
            repo_tmpfs: vec![],
            path_list_params: vec![],
            option_params: vec![],
            check_stdout_json_ok: false,
        };
        let jobs = vec![
            make(
                "fingerprint",
                vec!["node", "/tools/fingerprint.mjs"],
                512, 1.0, 128, 20, None, false,
                vec![PathParam { name: "reference_page".into(), flag: None, required: true, must_exist: true }],
            ),
            make(
                "analyze_reference",
                vec!["node", "/tools/analyze_reference.mjs"],
                2048, 2.0, 256, 60, Some(256), false,
                vec![
                    PathParam { name: "reference_page".into(), flag: None, required: true, must_exist: true },
                    PathParam { name: "output_dir".into(), flag: None, required: true, must_exist: false },
                ],
            ),
            make("repo_build", vec!["npm", "run", "build"], 2048, 2.0, 256, 300, None, false, vec![]),
            make("repo_install", vec!["npm", "ci"], 2048, 2.0, 256, 600, None, true, vec![]),
            make(
                "qa_browser",
                vec!["node", "/tools/qa_browser.mjs"],
                2048, 2.0, 256, 60, Some(256), false,
                vec![PathParam { name: "page".into(), flag: None, required: true, must_exist: true }],
            ),
            make("package_networks", vec!["node", "/tools/package_networks.mjs"], 512, 1.0, 128, 30, None, false, vec![]),
        ];
        Self {
            jobs,
            max_running_jobs: DEFAULT_MAX_RUNNING_JOBS,
        }
    }

    /// Offline Trial B catalog for `hala-pla-worker:latest` (`repo_build`, `qa_browser`,
    /// `package_networks`): `--network none`, `--read-only`, `--user 1000:1000`,
    /// `--tmpfs /tmp`, `--tmpfs /home/node`, `WORKDIR /app`, `--shm-size 256m` on `qa_browser`,
    /// and `/repo` read-only mount from `run.state/run.json` `repo_dir` on `repo_build`.
    pub fn hala_pla_catalog(image: impl Into<String>) -> Self {
        let image = image.into();
        let mut env = BTreeMap::new();
        env.insert("HOME".to_string(), "/home/node".to_string());
        let float_opt = |name: &str, flag: &str| OptionParam {
            name: name.to_string(),
            flag: flag.to_string(),
            required: false,
            default: None,
            kind: OptionKind::Float { min: 0.0, max: 240.0 },
        };
        let jobs = vec![
            JobSpec {
                name: "plan_check".to_string(),
                description: Some(
                    "Check the introspection plan against the mounted game repo in about a second (files only), before the long repo_build; stdout is JSON with ok, mode, errors, warnings and checkedPaths."
                        .to_string(),
                ),
                image: image.clone(),
                command: vec![
                    "./node_modules/.bin/tsx".into(),
                    "scripts/plan-check.ts".into(),
                    "--repo".into(),
                    "/repo".into(),
                ],
                limits: JobLimits { memory_mb: 2048, cpus: 2.0, pids_limit: 256, timeout_secs: 60, shm_size_mb: None, repo_tmpfs_mb: None },
                network: false,
                read_only_mounts: vec![],
                path_params: vec![
                    PathParam { name: "plan".into(), flag: Some("--plan".into()), required: true, must_exist: true },
                ],
                user: default_non_root_user(),
                allow_image_default_user: false,
                env: env.clone(),
                workdir: "/app".to_string(),
                read_only_rootfs: true,
                tmpfs: default_tmpfs_mounts(),
                mount_repo_ro: true,
                repo_tmpfs: vec![],
                path_list_params: vec![],
                option_params: vec![],
                check_stdout_json_ok: true,
            },
            JobSpec {
                name: "repo_build".to_string(),
                description: Some(
                    "Build the playable bundle from the mounted game repo into the workspace. Run plan_check on the plan first: it finds a bad plan in about a second instead of after this long build."
                        .to_string(),
                ),
                image: image.clone(),
                command: vec![
                    "./node_modules/.bin/tsx".into(),
                    "scripts/repo-build.ts".into(),
                    "--repo".into(),
                    "/repo".into(),
                    "--cache-dir".into(),
                    "/tmp/vite-cache".into(),
                ],
                limits: JobLimits { memory_mb: 2048, cpus: 2.0, pids_limit: 256, timeout_secs: 300, shm_size_mb: None, repo_tmpfs_mb: None },
                network: false,
                read_only_mounts: vec![],
                path_params: vec![
                    PathParam { name: "plan".into(), flag: Some("--plan".into()), required: true, must_exist: true },
                    PathParam { name: "out_dir".into(), flag: Some("--out-dir".into()), required: true, must_exist: false },
                    PathParam { name: "out_html".into(), flag: Some("--out-html".into()), required: false, must_exist: false },
                    PathParam { name: "manifest".into(), flag: Some("--manifest".into()), required: false, must_exist: false },
                ],
                user: default_non_root_user(),
                allow_image_default_user: false,
                env: env.clone(),
                workdir: "/app".to_string(),
                read_only_rootfs: true,
                tmpfs: default_tmpfs_mounts(),
                mount_repo_ro: true,
                // Comment (decision): pla's game tools write node_modules/.cache, which fails on the read-only repo (PM-899); the folder must exist in the repo
                repo_tmpfs: vec!["node_modules/.cache".into()],
                path_list_params: vec![],
                option_params: vec![],
                check_stdout_json_ok: false,
            },
            JobSpec {
                name: "qa_browser".to_string(),
                description: Some(
                    "Run headless browser QA checks and capture screenshots for built HTML pages."
                        .to_string(),
                ),
                image: image.clone(),
                command: vec![
                    "/opt/venv/bin/python".into(),
                    "src/qa_browser.py".into(),
                    "{page}".into(),
                ],
                limits: JobLimits { memory_mb: 2048, cpus: 2.0, pids_limit: 256, timeout_secs: 180, shm_size_mb: Some(256), repo_tmpfs_mb: None },
                network: false,
                read_only_mounts: vec![],
                path_params: vec![
                    PathParam { name: "page".into(), flag: None, required: true, must_exist: true },
                    PathParam { name: "screenshot_dir".into(), flag: Some("--screenshot-dir".into()), required: true, must_exist: false },
                ],
                user: default_non_root_user(),
                allow_image_default_user: false,
                env: env.clone(),
                workdir: "/app".to_string(),
                read_only_rootfs: true,
                tmpfs: default_tmpfs_mounts(),
                mount_repo_ro: false,
            repo_tmpfs: vec![],
                path_list_params: vec![PathListParam {
                    name: "extra_pages".into(),
                    flag: None,
                    required: false,
                    must_exist: true,
                    max_items: MAX_PATH_LIST_ITEMS,
                }],
                option_params: vec![
                    OptionParam {
                        name: "ready_timeout_ms".into(),
                        flag: "--ready-timeout-ms".into(),
                        required: false,
                        default: Some("20000".into()),
                        kind: OptionKind::Int { min: 1000, max: 60_000 },
                    },
                    OptionParam {
                        name: "bot_timeout_ms".into(),
                        flag: "--bot-timeout-ms".into(),
                        required: false,
                        default: Some("25000".into()),
                        kind: OptionKind::Int { min: 1000, max: 60_000 },
                    },
                    float_opt("min_fps_block", "--min-fps-block"),
                    float_opt("min_fps_warn", "--min-fps-warn"),
                    float_opt("min_fps_block_software", "--min-fps-block-software"),
                    float_opt("min_fps_warn_software", "--min-fps-warn-software"),
                    OptionParam {
                        name: "prefer_gpu".into(),
                        flag: "--prefer-gpu".into(),
                        required: false,
                        default: None,
                        kind: OptionKind::Bool,
                    },
                ],
                check_stdout_json_ok: true,
            },
            JobSpec {
                name: "package_networks".to_string(),
                description: Some(
                    "Package a built playable HTML file into ad-network deliverables.".to_string(),
                ),
                image,
                command: vec!["./node_modules/.bin/tsx".into(), "scripts/package-networks.ts".into()],
                // Comment (decision): pla's live run needed 31 s for package_networks (PM-923)
                limits: JobLimits { memory_mb: 1024, cpus: 1.0, pids_limit: 128, timeout_secs: 90, shm_size_mb: None, repo_tmpfs_mb: None },
                network: false,
                read_only_mounts: vec![],
                path_params: vec![
                    PathParam { name: "input".into(), flag: Some("--input".into()), required: true, must_exist: true },
                    PathParam { name: "out_dir".into(), flag: Some("--out-dir".into()), required: true, must_exist: false },
                ],
                user: default_non_root_user(),
                allow_image_default_user: false,
                env,
                workdir: "/app".to_string(),
                read_only_rootfs: true,
                tmpfs: default_tmpfs_mounts(),
                mount_repo_ro: false,
            repo_tmpfs: vec![],
                path_list_params: vec![],
                option_params: vec![
                    OptionParam {
                        name: "networks".into(),
                        flag: "--networks".into(),
                        required: false,
                        default: Some("meta,mraid,google,mintegral".into()),
                        kind: OptionKind::CsvEnum {
                            values: vec!["meta".into(), "mraid".into(), "google".into(), "mintegral".into()],
                        },
                    },
                    OptionParam {
                        name: "store_url".into(),
                        flag: "--store-url".into(),
                        required: false,
                        default: None,
                        kind: OptionKind::HttpUrl,
                    },
                    OptionParam {
                        name: "orientation".into(),
                        flag: "--orientation".into(),
                        required: false,
                        default: None,
                        kind: OptionKind::Enum {
                            values: vec!["both".into(), "portrait".into(), "landscape".into()],
                        },
                    },
                    OptionParam {
                        name: "strict_recommended".into(),
                        flag: "--strict-recommended".into(),
                        required: false,
                        default: None,
                        kind: OptionKind::Bool,
                    },
                ],
                check_stdout_json_ok: false,
            },
        ];
        Self {
            jobs,
            max_running_jobs: DEFAULT_MAX_RUNNING_JOBS,
        }
    }
}

/// Deterministic job id derived from `(run_id, request_id)`.
pub fn derive_job_id(run_id: &str, request_id: &str) -> String {
    let mut input = Vec::with_capacity(run_id.len() + request_id.len() + 1);
    input.extend_from_slice(run_id.as_bytes());
    input.push(0);
    input.extend_from_slice(request_id.as_bytes());
    let hex = sha256_hex(&input);
    format!("job-{}", &hex[..16])
}

/// Deterministic Docker container name scoped to `(run_id, job_id)`.
pub fn derive_container_name(run_id: &str, job_id: &str) -> String {
    let run_h = sha256_hex(run_id.as_bytes());
    let job_h = sha256_hex(job_id.as_bytes());
    format!("hmcp-{}-{}", &run_h[..10], &job_h[..12])
}

/// Resolve and validate all caller-supplied path arguments against `spec.path_params`
/// and `run.resolve`, translating each host path into its `/work/...` container path.
pub fn resolve_job_paths(
    run: &Run,
    spec: &JobSpec,
    req_paths: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, JobError> {
    let declared: BTreeSet<&str> = spec.path_params.iter().map(|p| p.name.as_str()).collect();
    for key in req_paths.keys() {
        if !declared.contains(key.as_str()) {
            return Err(JobError::UnknownPathParam {
                job: spec.name.clone(),
                param: key.clone(),
            });
        }
    }

    let mut resolved_map = BTreeMap::new();
    for param in &spec.path_params {
        match req_paths.get(&param.name) {
            None => {
                if param.required {
                    return Err(JobError::MissingPathParam {
                        job: spec.name.clone(),
                        param: param.name.clone(),
                    });
                }
            }
            Some(rel) => {
                if rel.is_empty() || rel.contains('\0') || rel.contains('\r') || rel.contains('\n')
                {
                    return Err(JobError::InvalidPath {
                        param: param.name.clone(),
                        detail: "path must be non-empty and contain no control characters"
                            .to_string(),
                    });
                }
                let host_path = run.resolve(rel).map_err(|detail| JobError::InvalidPath {
                    param: param.name.clone(),
                    detail,
                })?;
                if param.must_exist && !host_path.exists() {
                    return Err(JobError::InvalidPath {
                        param: param.name.clone(),
                        detail: format!("path '{rel}' does not exist"),
                    });
                }
                let container_path =
                    host_to_container_work_path(&run.root, &host_path).map_err(|detail| {
                        JobError::InvalidPath {
                            param: param.name.clone(),
                            detail,
                        }
                    })?;
                resolved_map.insert(param.name.clone(), container_path);
            }
        }
    }

    Ok(resolved_map)
}

/// Resolve and validate all caller-supplied path-list arguments against `spec.path_list_params`.
pub fn resolve_job_path_lists(
    run: &Run,
    spec: &JobSpec,
    req_path_lists: &BTreeMap<String, Vec<String>>,
) -> Result<BTreeMap<String, Vec<String>>, JobError> {
    let declared: BTreeSet<&str> = spec
        .path_list_params
        .iter()
        .map(|p| p.name.as_str())
        .collect();
    for key in req_path_lists.keys() {
        if !declared.contains(key.as_str()) {
            return Err(JobError::UnknownPathParam {
                job: spec.name.clone(),
                param: key.clone(),
            });
        }
    }

    let mut out = BTreeMap::new();
    for param in &spec.path_list_params {
        match req_path_lists.get(&param.name) {
            None => {
                if param.required {
                    return Err(JobError::MissingPathParam {
                        job: spec.name.clone(),
                        param: param.name.clone(),
                    });
                }
            }
            Some(list) => {
                if list.is_empty() {
                    if param.required {
                        return Err(JobError::MissingPathParam {
                            job: spec.name.clone(),
                            param: param.name.clone(),
                        });
                    }
                    continue;
                }
                if list.len() > param.max_items {
                    return Err(JobError::InvalidPath {
                        param: param.name.clone(),
                        detail: format!("at most {} paths allowed", param.max_items),
                    });
                }
                let mut resolved_items = Vec::with_capacity(list.len());
                for rel in list {
                    if rel.is_empty()
                        || rel.contains('\0')
                        || rel.contains('\r')
                        || rel.contains('\n')
                    {
                        return Err(JobError::InvalidPath {
                            param: param.name.clone(),
                            detail: "path must be non-empty and contain no control characters"
                                .to_string(),
                        });
                    }
                    let host_path = run.resolve(rel).map_err(|detail| JobError::InvalidPath {
                        param: param.name.clone(),
                        detail,
                    })?;
                    if param.must_exist && !host_path.exists() {
                        return Err(JobError::InvalidPath {
                            param: param.name.clone(),
                            detail: format!("path '{rel}' does not exist"),
                        });
                    }
                    let cpath =
                        host_to_container_work_path(&run.root, &host_path).map_err(|detail| {
                            JobError::InvalidPath {
                                param: param.name.clone(),
                                detail,
                            }
                        })?;
                    resolved_items.push(cpath);
                }
                out.insert(param.name.clone(), resolved_items);
            }
        }
    }
    Ok(out)
}

/// Validate and format caller-supplied typed options against `spec.option_params`.
pub fn resolve_job_options(
    spec: &JobSpec,
    req_options: &BTreeMap<String, serde_json::Value>,
) -> Result<Vec<String>, JobError> {
    let declared: BTreeSet<&str> = spec.option_params.iter().map(|o| o.name.as_str()).collect();
    for key in req_options.keys() {
        if !declared.contains(key.as_str()) {
            return Err(JobError::UnknownOption {
                job: spec.name.clone(),
                option: key.clone(),
            });
        }
    }

    let mut out = Vec::new();
    for opt in &spec.option_params {
        match req_options.get(&opt.name) {
            None => {
                if let Some(ref def) = opt.default {
                    match opt.kind {
                        OptionKind::Bool => {
                            if def == "true" {
                                out.push(opt.flag.clone());
                            }
                        }
                        _ => {
                            out.push(opt.flag.clone());
                            out.push(def.clone());
                        }
                    }
                } else if opt.required {
                    return Err(JobError::MissingOption {
                        job: spec.name.clone(),
                        option: opt.name.clone(),
                    });
                }
            }
            Some(val) => match &opt.kind {
                OptionKind::Int { min, max } => {
                    let n = val.as_i64().ok_or_else(|| JobError::InvalidOption {
                        option: opt.name.clone(),
                        detail: "expected a whole integer".to_string(),
                    })?;
                    if n < *min || n > *max {
                        return Err(JobError::InvalidOption {
                            option: opt.name.clone(),
                            detail: format!("must be in {min}..={max}"),
                        });
                    }
                    out.push(opt.flag.clone());
                    out.push(n.to_string());
                }
                OptionKind::Float { min, max } => {
                    let n = val.as_f64().ok_or_else(|| JobError::InvalidOption {
                        option: opt.name.clone(),
                        detail: "expected a finite number".to_string(),
                    })?;
                    if !n.is_finite() || n < *min || n > *max {
                        return Err(JobError::InvalidOption {
                            option: opt.name.clone(),
                            detail: format!("must be in {min}..={max}"),
                        });
                    }
                    out.push(opt.flag.clone());
                    out.push(format_cpus(n));
                }
                OptionKind::Bool => {
                    let b = val.as_bool().ok_or_else(|| JobError::InvalidOption {
                        option: opt.name.clone(),
                        detail: "expected a boolean".to_string(),
                    })?;
                    if b {
                        out.push(opt.flag.clone());
                    }
                }
                OptionKind::Enum { values } => {
                    let s = val.as_str().ok_or_else(|| JobError::InvalidOption {
                        option: opt.name.clone(),
                        detail: "expected a string".to_string(),
                    })?;
                    if !values.iter().any(|v| v == s) {
                        return Err(JobError::InvalidOption {
                            option: opt.name.clone(),
                            detail: format!("must be one of: {}", values.join(", ")),
                        });
                    }
                    out.push(opt.flag.clone());
                    out.push(s.to_string());
                }
                OptionKind::CsvEnum { values } => {
                    let raw_items: Vec<String> = if let Some(s) = val.as_str() {
                        s.split(',').map(|x| x.trim().to_string()).collect()
                    } else if let Some(arr) = val.as_array() {
                        let mut v = Vec::with_capacity(arr.len());
                        for item in arr {
                            let s = item.as_str().ok_or_else(|| JobError::InvalidOption {
                                option: opt.name.clone(),
                                detail: "expected string items".to_string(),
                            })?;
                            v.push(s.trim().to_string());
                        }
                        v
                    } else {
                        return Err(JobError::InvalidOption {
                            option: opt.name.clone(),
                            detail: "expected comma-separated string or string array".to_string(),
                        });
                    };
                    if raw_items.is_empty() {
                        return Err(JobError::InvalidOption {
                            option: opt.name.clone(),
                            detail: "must select at least one value".to_string(),
                        });
                    }
                    let mut chosen = Vec::new();
                    let mut seen = BTreeSet::new();
                    for item in raw_items {
                        if !values.iter().any(|v| v == &item) {
                            return Err(JobError::InvalidOption {
                                option: opt.name.clone(),
                                detail: format!("unknown value '{item}' (allowed: {})", values.join(", ")),
                            });
                        }
                        if seen.insert(item.clone()) {
                            chosen.push(item);
                        }
                    }
                    out.push(opt.flag.clone());
                    out.push(chosen.join(","));
                }
                OptionKind::HttpUrl => {
                    let s = val.as_str().ok_or_else(|| JobError::InvalidOption {
                        option: opt.name.clone(),
                        detail: "expected a URL string".to_string(),
                    })?;
                    if s.is_empty()
                        || s.len() > MAX_OPTION_URL_LEN
                        || s.starts_with('-')
                        || !(s.starts_with("https://") || s.starts_with("http://"))
                        || s.chars().any(|c| c.is_whitespace() || c.is_control())
                    {
                        return Err(JobError::InvalidOption {
                            option: opt.name.clone(),
                            detail: "must be an http:// or https:// URL without whitespace"
                                .to_string(),
                        });
                    }
                    out.push(opt.flag.clone());
                    out.push(s.to_string());
                }
            },
        }
    }
    Ok(out)
}

fn paths_overlap(a: &Path, b: &Path) -> bool {
    let ac = strip_win_verbatim(a);
    let bc = strip_win_verbatim(b);
    if ac.starts_with(&bc) || bc.starts_with(&ac) {
        return true;
    }
    let ca = canonicalize_with_tail(&ac).unwrap_or(ac);
    let cb = canonicalize_with_tail(&bc).unwrap_or(bc);
    ca.starts_with(&cb) || cb.starts_with(&ca)
}

fn load_run_json(run: &Run) -> Result<Option<serde_json::Value>, JobError> {
    let path = run.state.join("run.json");
    let raw = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(JobError::Io(e.to_string())),
    };
    serde_json::from_str(&raw)
        .map(Some)
        .map_err(|e| JobError::InvalidConfig(format!("invalid run.json: {e}")))
}

fn load_run_repo_dir(run: &Run) -> Result<Option<PathBuf>, JobError> {
    Ok(load_run_json(run)?.and_then(|val| {
        val.get("repo_dir")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
    }))
}

/// The Docker volume the run's creator named for /repo (`repo_volume` in run.state/run.json), if any.
pub fn load_run_repo_volume(run: &Run) -> Result<Option<String>, JobError> {
    let Some(val) = load_run_json(run)? else {
        return Ok(None);
    };
    match val.get("repo_volume") {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(s)) if s.is_empty() => Ok(None),
        Some(serde_json::Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(JobError::InvalidConfig(
            "run.json repo_volume must be a string".into(),
        )),
    }
}

/// Compute the effective wall-clock timeout for a request.
///
/// For `qa_browser`-style jobs declaring `ready_timeout_ms` and `bot_timeout_ms`, keeps
/// the job timeout strictly above `(ready_timeout_ms + bot_timeout_ms) * page_count`
/// (including `extra_pages`) plus 15 s startup headroom.
pub fn effective_timeout_secs(spec: &JobSpec, req: &JobStartRequest) -> u64 {
    let base = spec.limits.timeout_secs;
    let find_ms = |name: &str| -> Option<u64> {
        let opt = spec.option_params.iter().find(|o| o.name == name)?;
        if let Some(v) = req.options.get(name) {
            if let Some(n) = v.as_i64() {
                if n > 0 {
                    return Some(n as u64);
                }
            }
        }
        opt.default.as_deref().and_then(|s| s.parse::<u64>().ok())
    };
    if let (Some(ready_ms), Some(bot_ms)) = (find_ms("ready_timeout_ms"), find_ms("bot_timeout_ms"))
    {
        let extra = req
            .path_lists
            .get("extra_pages")
            .map_or(0u64, |v| (v.len() as u64).min(MAX_PATH_LIST_ITEMS as u64));
        let pages = 1u64.saturating_add(extra);
        let sum_secs = ready_ms
            .saturating_add(bot_ms)
            .saturating_mul(pages)
            .saturating_add(999)
            / 1000;
        let min_needed = sum_secs.saturating_add(15);
        return base.max(min_needed);
    }
    base
}

/// Build the complete `docker` CLI argument vector in one pure function so tests can
/// verify every isolation, mount, network, limit, privilege, user, and command invariant
/// without Docker.
pub fn build_docker_run_args(
    run: &Run,
    spec: &JobSpec,
    container_name: &str,
    job_id: &str,
    request_id: &str,
    deadline_unix_secs: u64,
    req_paths: &BTreeMap<String, String>,
) -> Result<Vec<String>, JobError> {
    let req = JobStartRequest {
        request_id: request_id.to_string(),
        job: spec.name.clone(),
        paths: req_paths.clone(),
        path_lists: BTreeMap::new(),
        options: BTreeMap::new(),
    };
    build_docker_run_args_for_request(run, spec, container_name, job_id, deadline_unix_secs, &req)
}

/// Build the complete `docker` CLI argument vector for a full [`JobStartRequest`]
/// (including `path_lists`, typed `options`, `--read-only`, `--tmpfs`, `--shm-size`,
/// `workdir`, and `/repo` read-only mount from `run.state/run.json`).
pub fn build_docker_run_args_for_request(
    run: &Run,
    spec: &JobSpec,
    container_name: &str,
    job_id: &str,
    deadline_unix_secs: u64,
    req: &JobStartRequest,
) -> Result<Vec<String>, JobError> {
    spec.validate()?;
    validate_label_value("run.id", &run.id)?;
    validate_label_value("job_id", job_id)?;
    validate_request_id(&req.request_id)?;
    validate_container_name(container_name)?;

    let clean_root = clean_host_path(&run.root).ok_or_else(|| {
        JobError::InvalidConfig("run.root is not valid UTF-8 or contains control characters".into())
    })?;
    if clean_root.contains(',') {
        return Err(JobError::InvalidConfig(
            "run.root may not contain ',' for docker --mount".into(),
        ));
    }
    if host_path_is_docker_socket(&run.root) {
        return Err(JobError::InvalidConfig(
            "run.root may not reference a container runtime socket".into(),
        ));
    }

    // Comment (decision): a run whose creator named a Docker volume mounts it at /repo instead of binding repo_dir: on Docker Desktop for Windows a bind of a C:\ folder made node hang in p9_client_rpc (pla, PM-899); the chat's reading tools keep using repo_dir
    let repo_volume = if spec.mount_repo_ro {
        load_run_repo_volume(run)?
    } else {
        None
    };
    if let Some(ref vol) = repo_volume {
        validate_repo_volume_name(vol)?;
    }
    let clean_repo = if spec.mount_repo_ro && repo_volume.is_none() {
        let repo_path = load_run_repo_dir(run)?.ok_or_else(|| {
            JobError::InvalidConfig(format!(
                "job '{}' requires repo_dir in run.state/run.json",
                spec.name
            ))
        })?;
        let cleaned = clean_host_path(&repo_path).ok_or_else(|| {
            JobError::InvalidConfig("repo_dir is not valid UTF-8 or contains control characters".into())
        })?;
        if cleaned.is_empty() || cleaned.contains(',') {
            return Err(JobError::InvalidConfig(
                "repo_dir may not be empty or contain ',' for docker --mount".into(),
            ));
        }
        if host_path_is_docker_socket(&repo_path) {
            return Err(JobError::InvalidConfig(
                "repo_dir may not reference a container runtime socket".into(),
            ));
        }
        if paths_overlap(&repo_path, &run.state) {
            return Err(JobError::InvalidConfig(
                "repo_dir may not overlap run.state".into(),
            ));
        }
        Some(cleaned)
    } else {
        None
    };

    let resolved_paths = resolve_job_paths(run, spec, &req.paths)?;
    let resolved_lists = resolve_job_path_lists(run, spec, &req.path_lists)?;
    let option_args = resolve_job_options(spec, &req.options)?;
    let fp = request_fingerprint_req(req);
    let eff_timeout = effective_timeout_secs(spec, req);

    let net = if spec.network { "bridge" } else { "none" };
    let mem = format!("{}m", spec.limits.memory_mb);
    let cpus = format_cpus(spec.limits.cpus);
    let pids = spec.limits.pids_limit.to_string();

    let mut args = vec![
        "run".to_string(),
        "-d".to_string(),
        "--init".to_string(),
        "--name".to_string(),
        container_name.to_string(),
        "--label".to_string(),
        format!("{LABEL_MANAGED}=1"),
        "--label".to_string(),
        format!("{LABEL_RUN_ID}={}", run.id),
        "--label".to_string(),
        format!("{LABEL_JOB_ID}={job_id}"),
        "--label".to_string(),
        format!("{LABEL_JOB_NAME}={}", spec.name),
        "--label".to_string(),
        format!("{LABEL_REQUEST_ID}={}", req.request_id),
        "--label".to_string(),
        format!("{LABEL_REQUEST_FP}={fp}"),
        "--label".to_string(),
        format!("{LABEL_TIMEOUT_SECS}={eff_timeout}"),
        "--label".to_string(),
        format!("{LABEL_DEADLINE_UNIX_SECS}={deadline_unix_secs}"),
        "--log-opt".to_string(),
        "max-size=10m".to_string(),
        "--log-opt".to_string(),
        "max-file=2".to_string(),
        "--network".to_string(),
        net.to_string(),
        "--memory".to_string(),
        mem.clone(),
        "--memory-swap".to_string(),
        mem,
        "--cpus".to_string(),
        cpus,
        "--pids-limit".to_string(),
        pids,
        "--stop-timeout".to_string(),
        "5".to_string(),
        "--cap-drop".to_string(),
        "ALL".to_string(),
        "--security-opt".to_string(),
        "no-new-privileges:true".to_string(),
    ];

    if spec.read_only_rootfs {
        args.push("--read-only".to_string());
    }
    if let Some(shm_mb) = spec.limits.shm_size_mb {
        args.push("--shm-size".to_string());
        args.push(format!("{shm_mb}m"));
    }
    for t in &spec.tmpfs {
        args.push("--tmpfs".to_string());
        args.push(t.clone());
    }

    if let Some(ref user) = spec.user {
        args.push("--user".to_string());
        args.push(user.clone());
    }

    if !spec.env.contains_key("HOME") {
        args.push("-e".to_string());
        args.push("HOME=/tmp".to_string());
    }
    for (k, v) in &spec.env {
        args.push("-e".to_string());
        args.push(format!("{k}={v}"));
    }

    args.push("--mount".to_string());
    args.push(format!("type=bind,source={clean_root},target=/work"));

    if let Some(ref vol) = repo_volume {
        // Comment (invariant): volume-nocopy keeps Docker from copying the image's /repo into an empty volume, so the server never writes to the volume pla fills
        args.push("--mount".to_string());
        args.push(format!("type=volume,source={vol},target=/repo,readonly,volume-nocopy"));
    } else if let Some(repo_host) = clean_repo {
        args.push("--mount".to_string());
        args.push(format!("type=bind,source={repo_host},target=/repo,readonly"));
    }
    if spec.mount_repo_ro && !spec.repo_tmpfs.is_empty() {
        let (uid, gid) = spec.user.as_deref().and_then(numeric_user_ids).ok_or_else(|| {
            JobError::InvalidConfig(format!(
                "job '{}' lists repo_tmpfs, which needs a numeric user 'uid:gid' to own the folders",
                spec.name
            ))
        })?;
        let size_mb = spec.limits.repo_tmpfs_mb.unwrap_or(DEFAULT_REPO_TMPFS_MB);
        for d in &spec.repo_tmpfs {
            args.push("--tmpfs".to_string());
            args.push(format!("/repo/{d}:rw,nosuid,nodev,size={size_mb}m,uid={uid},gid={gid}"));
        }
    }

    for m in &spec.read_only_mounts {
        let host = clean_host_path(&m.host_path).ok_or_else(|| {
            JobError::InvalidConfig(format!(
                "job '{}' read-only mount '{}' is not valid UTF-8",
                spec.name,
                m.host_path.display()
            ))
        })?;
        args.push("--mount".to_string());
        args.push(format!(
            "type=bind,source={host},target={},readonly",
            m.container_path
        ));
    }

    args.push("-w".to_string());
    args.push(spec.workdir.clone());

    // Comment (invariant): overriding ENTRYPOINT guarantees command[0] is execve'd directly even if the base image defines a shell entrypoint.
    args.push("--entrypoint".to_string());
    args.push(spec.command[0].clone());
    args.push(spec.image.clone());

    let param_names: BTreeSet<&str> = spec.path_params.iter().map(|p| p.name.as_str()).collect();
    let mut used_placeholders: BTreeSet<String> = BTreeSet::new();

    for word in &spec.command[1..] {
        if let Some(inner) = word.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
            if param_names.contains(inner) {
                used_placeholders.insert(inner.to_string());
                if let Some(cpath) = resolved_paths.get(inner) {
                    args.push(cpath.clone());
                }
                continue;
            }
        }
        args.push(word.clone());
    }

    for param in &spec.path_params {
        if used_placeholders.contains(&param.name) {
            continue;
        }
        if let Some(cpath) = resolved_paths.get(&param.name) {
            if let Some(ref flag) = param.flag {
                args.push(flag.clone());
            }
            args.push(cpath.clone());
        }
    }

    for param in &spec.path_list_params {
        if let Some(items) = resolved_lists.get(&param.name) {
            for cpath in items {
                if let Some(ref flag) = param.flag {
                    args.push(flag.clone());
                }
                args.push(cpath.clone());
            }
        }
    }

    args.extend(option_args);

    Ok(args)
}

/// Start a cataloged job in a container and return immediately.
pub fn job_start(
    run: &Run,
    catalog: &JobCatalog,
    req: &JobStartRequest,
) -> Result<JobStartResponse, JobError> {
    job_start_with(run, catalog, req, &SystemDocker, now_unix_secs())
}

/// Start a cataloged job using an explicit `DockerRunner` and clock (for unit/integration tests).
pub fn job_start_with(
    run: &Run,
    catalog: &JobCatalog,
    req: &JobStartRequest,
    runner: &dyn DockerRunner,
    now_secs: u64,
) -> Result<JobStartResponse, JobError> {
    validate_request_id(&req.request_id)?;
    let fingerprint = request_fingerprint_req(req);
    let job_id = derive_job_id(&run.id, &req.request_id);
    let container_name = derive_container_name(&run.id, &job_id);

    // Comment (invariant): docker run --mount type=volume makes a missing named volume, empty and without a word, so the job would build from an empty /repo: check the run's volume first, and only for a run that names one, so other runs make the same docker calls as before
    if catalog.get(&req.job).is_some_and(|s| s.mount_repo_ro) {
        if let Some(vol) = load_run_repo_volume(run)? {
            check_repo_volume(runner, &vol)?;
        }
    }

    // Comment (invariant): reserve slot and write `starting` record under run.lock, then drop lock while `docker run` executes so `job_status` answers without waiting on Docker.
    let (args, initial_rec, repo_tmpfs_note) = {
        let _run_lock = run.lock_for_call("jobs").map_err(JobError::Io)?;

        if let Some(existing) = load_record(run, &job_id)? {
            if existing.request_fingerprint == fingerprint {
                return Ok(JobStartResponse { job: existing, deduplicated: true });
            }
            return Err(JobError::IdempotencyConflict { request_id: req.request_id.clone() });
        }

        if let Some(res) = load_reservation(run, &req.request_id)? {
            if res.request_fingerprint != fingerprint {
                return Err(JobError::IdempotencyConflict { request_id: req.request_id.clone() });
            }
            if let Some(recovered) = try_recover_reserved(run, &res, runner, now_secs)? {
                return Ok(JobStartResponse { job: recovered, deduplicated: true });
            }
            let _ = remove_reservation(run, &req.request_id);
        }

        catalog.validate()?;
        let spec = catalog
            .get(&req.job)
            .ok_or_else(|| JobError::UnknownJob(req.job.clone()))?;
        let eff_timeout = effective_timeout_secs(spec, req);
        let deadline_unix_secs = now_secs.saturating_add(eff_timeout);
        let args = build_docker_run_args_for_request(
            run,
            spec,
            &container_name,
            &job_id,
            deadline_unix_secs,
            req,
        )?;
        check_repo_tmpfs_mountpoints(run, spec)?;
        let repo_tmpfs_note = repo_tmpfs_failure_note(run, spec);

        let existing_records = load_all_records(run)?;
        let mut running_count = 0usize;
        for rec in existing_records {
            if rec.starting {
                running_count += 1;
                continue;
            }
            let updated = if rec.state == JobState::Running {
                reconcile_record(run, rec, runner, now_secs)?
            } else {
                rec
            };
            if updated.state == JobState::Running {
                running_count += 1;
            }
        }
        if running_count >= catalog.max_running_jobs {
            return Err(JobError::TooManyRunningJobs { limit: catalog.max_running_jobs });
        }

        let reservation = RequestReservation {
            request_id: req.request_id.clone(),
            request_fingerprint: fingerprint.clone(),
            job_id: job_id.clone(),
            job_name: spec.name.clone(),
            container_name: container_name.clone(),
            started_at_unix_secs: now_secs,
            timeout_secs: eff_timeout,
            deadline_unix_secs,
        };
        if !try_create_reservation(run, &reservation)? {
            if let Some(existing) = load_record(run, &job_id)? {
                if existing.request_fingerprint == fingerprint {
                    return Ok(JobStartResponse { job: existing, deduplicated: true });
                }
                return Err(JobError::IdempotencyConflict { request_id: req.request_id.clone() });
            }
            return Err(JobError::InvalidRequest(format!(
                "request_id '{}' is already starting",
                req.request_id
            )));
        }

        let initial_rec = JobRecord {
            job_id: job_id.clone(),
            run_id: run.id.clone(),
            request_id: req.request_id.clone(),
            request_fingerprint: fingerprint.clone(),
            job_name: spec.name.clone(),
            container_name: container_name.clone(),
            container_id: None,
            state: JobState::Running,
            exit_code: None,
            started_at_unix_secs: now_secs,
            finished_at_unix_secs: None,
            timeout_secs: eff_timeout,
            deadline_unix_secs,
            error: None,
            output_truncated: false,
            logs_saved: false,
            output_bytes_seen: 0,
            last_output_at_unix_secs: None,
            log_save_attempts: 0,
            container_removed: false,
            starting: true,
            check_stdout_json_ok: spec.check_stdout_json_ok,
        };
        if let Err(e) = save_record(run, &initial_rec) {
            let _ = remove_reservation(run, &req.request_id);
            return Err(e);
        }
        (args, initial_rec, repo_tmpfs_note)
    };

    let run_res = runner.run(&args, 30);

    // Comment (invariant): giving up here loses no container: the record saved before docker run still says "starting", and settle_stale_start takes it up again
    let _run_lock = run.lock_for_call("jobs").map_err(JobError::Io)?;
    let mut rec = load_record(run, &job_id)?.unwrap_or(initial_rec);
    rec.starting = false;

    match run_res {
        Ok(o) if o.exit_code == Some(0) => {
            let cid_str = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if !cid_str.is_empty() {
                rec.container_id = Some(cid_str);
            }
            if rec.state == JobState::Stopped {
                let _ = stop_and_kill_container(runner, &rec.container_name);
                finalize_container_logs(run, &mut rec, runner);
            }
            save_record(run, &rec)?;
            Ok(JobStartResponse { job: rec, deduplicated: false })
        }
        other => {
            let start_err = match other {
                Ok(o) => format_docker_failure("docker run", &o),
                Err(e) => e,
            };
            let start_err = match repo_tmpfs_note {
                Some(note) => format!("{start_err}\n{note}"),
                None => start_err,
            };
            // Comment (invariant): docker run may time out after the daemon already created/started the container; inspect by name before dropping the reservation.
            match inspect_container(runner, &container_name) {
                Ok(ContainerInspect::Running { id }) | Ok(ContainerInspect::Exited { id, .. }) => {
                    if !id.is_empty() {
                        rec.container_id = Some(id);
                    }
                    if rec.state == JobState::Stopped {
                        let _ = stop_and_kill_container(runner, &rec.container_name);
                        finalize_container_logs(run, &mut rec, runner);
                        save_record(run, &rec)?;
                        return Ok(JobStartResponse { job: rec, deduplicated: false });
                    }
                    save_record(run, &rec)?;
                    let updated = reconcile_record(run, rec, runner, now_secs)?;
                    Ok(JobStartResponse { job: updated, deduplicated: false })
                }
                Ok(ContainerInspect::Missing) => {
                    let _ = remove_record(run, &job_id);
                    let _ = remove_reservation(run, &req.request_id);
                    Err(JobError::Docker(start_err))
                }
                Err(_) => {
                    let _ = remove_record(run, &job_id);
                    Err(JobError::Docker(start_err))
                }
            }
        }
    }
}

/// Poll the state of a job and read output from `cursor`.
pub fn job_status(run: &Run, req: &JobStatusRequest) -> Result<JobStatus, JobError> {
    job_status_with(run, req, &SystemDocker, now_unix_secs())
}

fn job_status_once(
    run: &Run,
    req: &JobStatusRequest,
    runner: &dyn DockerRunner,
    now_secs: u64,
    now_ms: u64,
) -> Result<JobStatus, JobError> {
    let rec = {
        let _run_lock = run.lock_for_call("jobs").map_err(JobError::Io)?;
        let rec = load_record(run, &req.job_id)?.ok_or_else(|| JobError::NotFound {
            job_id: req.job_id.clone(),
        })?;
        reconcile_record(run, rec, runner, now_secs)?
    };
    let (stdout_all, stderr_all, live_trunc, fallback) = read_status_logs(run, &rec, runner)?;
    let rec = if fallback.is_none() && rec.state == JobState::Running && !rec.starting {
        keep_running_output(run, &rec.job_id, &stdout_all, &stderr_all, now_secs)?.unwrap_or(rec)
    } else {
        rec
    };
    let mut status = build_status_response(
        &rec,
        &stdout_all,
        &stderr_all,
        live_trunc,
        req.cursor.as_deref(),
        req.max_bytes,
        now_ms,
    )?;
    if let Some(note) = fallback {
        status.notices.insert(0, note);
    }
    Ok(status)
}

// Comment (invariant): the live output is fetched outside run.lock, so it is written only while the record still says running, its final snapshot is not saved and the output grew; a slower status call can then never write older bytes over the snapshot a stop or a time limit saved
fn keep_running_output(
    run: &Run,
    job_id: &str,
    stdout: &[u8],
    stderr: &[u8],
    now_secs: u64,
) -> Result<Option<JobRecord>, JobError> {
    let _run_lock = run.lock_for_call("jobs").map_err(JobError::Io)?;
    let Some(mut rec) = load_record(run, job_id)? else {
        return Ok(None);
    };
    let seen = stdout.len().saturating_add(stderr.len());
    if rec.state != JobState::Running
        || rec.starting
        || rec.logs_saved
        || rec.container_removed
        || seen <= rec.output_bytes_seen
    {
        return Ok(Some(rec));
    }
    let (stdout_path, stderr_path) = log_paths(run, job_id);
    atomic_write(&stdout_path, &stdout[..stdout.len().min(MAX_LOG_BYTES)])?;
    atomic_write(&stderr_path, &stderr[..stderr.len().min(MAX_LOG_BYTES)])?;
    rec.output_bytes_seen = seen;
    rec.last_output_at_unix_secs = Some(now_secs);
    save_record(run, &rec)?;
    Ok(Some(rec))
}

// Comment (decision): a wedged Docker (pla's Docker Desktop) must not hide a running job's output: when docker logs fails, the status serves what the server kept and says so
fn read_status_logs(
    run: &Run,
    rec: &JobRecord,
    runner: &dyn DockerRunner,
) -> Result<(Vec<u8>, Vec<u8>, bool, Option<String>), JobError> {
    if rec.starting || rec.state.is_terminal() {
        let (so, se, t) = read_job_logs(run, rec, runner)?;
        return Ok((so, se, t, None));
    }
    match read_job_logs(run, rec, runner) {
        Ok((so, se, t)) => Ok((so, se, t, None)),
        Err(e) => {
            let (stdout_path, stderr_path) = log_paths(run, &rec.job_id);
            let (so, to) = read_file_bounded(&stdout_path, MAX_LOG_BYTES)?;
            let (se, te) = read_file_bounded(&stderr_path, MAX_LOG_BYTES)?;
            let when = match rec.last_output_at_unix_secs {
                Some(t) => format!("as kept at unix time {t}"),
                None => "nothing was kept yet".to_string(),
            };
            Ok((
                so,
                se,
                to || te,
                Some(format!("docker logs failed ({e}); this is the output the server kept while the job ran, {when}")),
            ))
        }
    }
}

/// Poll job status using an explicit `DockerRunner` and clock.
pub fn job_status_with(
    run: &Run,
    req: &JobStatusRequest,
    runner: &dyn DockerRunner,
    now_secs: u64,
) -> Result<JobStatus, JobError> {
    validate_job_id(&req.job_id)?;
    let wait_ms = req.wait_ms.unwrap_or(0);
    if wait_ms > MAX_STATUS_WAIT_MS {
        return Err(JobError::InvalidRequest(format!(
            "wait_ms must be <= {MAX_STATUS_WAIT_MS}"
        )));
    }
    let _ = parse_cursor(req.cursor.as_deref())?;

    let mut status = job_status_once(run, req, runner, now_secs, now_secs.saturating_mul(1000))?;
    if wait_ms == 0 || status.state.is_terminal() || !status.output.is_empty() {
        return Ok(status);
    }

    // Comment (invariant): never hold run.lock_for_call("jobs") across sleep so sibling job_start/status/stop calls stay unblocked.
    let initial_state = status.state;
    let started = Instant::now();
    let budget = Duration::from_millis(wait_ms);
    loop {
        let elapsed = started.elapsed();
        if elapsed >= budget {
            return Ok(status);
        }
        let step = if elapsed < Duration::from_millis(200) {
            Duration::from_millis(25)
        } else {
            Duration::from_millis(200)
        };
        std::thread::sleep(step.min(budget.saturating_sub(elapsed)));
        let after = started.elapsed();
        let poll_now_secs = now_secs.saturating_add(after.as_secs());
        let poll_now_ms = now_secs
            .saturating_mul(1000)
            .saturating_add(after.as_millis() as u64);
        status = job_status_once(run, req, runner, poll_now_secs, poll_now_ms)?;
        if status.state != initial_state || status.state.is_terminal() || !status.output.is_empty()
        {
            return Ok(status);
        }
    }
}

/// Stop a running job's container, snapshot its logs, and return final status.
pub fn job_stop(run: &Run, req: &JobStopRequest) -> Result<JobStatus, JobError> {
    job_stop_with(run, req, &SystemDocker, now_unix_secs())
}

/// Stop a job using an explicit `DockerRunner` and clock.
pub fn job_stop_with(
    run: &Run,
    req: &JobStopRequest,
    runner: &dyn DockerRunner,
    now_secs: u64,
) -> Result<JobStatus, JobError> {
    validate_job_id(&req.job_id)?;
    let rec = {
        let _run_lock = run.lock_for_call("jobs").map_err(JobError::Io)?;
        let mut rec = load_record(run, &req.job_id)?.ok_or_else(|| JobError::NotFound {
            job_id: req.job_id.clone(),
        })?;

        if !rec.state.is_terminal() {
            if rec.starting {
                rec.state = JobState::Stopped;
                rec.finished_at_unix_secs = Some(now_secs);
                save_record(run, &rec)?;
            } else {
                match inspect_container(runner, &rec.container_name)? {
                    ContainerInspect::Running { id } => {
                        if rec.container_id.is_none() && !id.is_empty() {
                            rec.container_id = Some(id);
                        }
                        stop_and_kill_container(runner, &rec.container_name)?;
                        rec.state = JobState::Stopped;
                        rec.finished_at_unix_secs = Some(now_secs);
                        finalize_container_logs(run, &mut rec, runner);
                        save_record(run, &rec)?;
                    }
                    ContainerInspect::Exited { id, exit_code } => {
                        if rec.container_id.is_none() && !id.is_empty() {
                            rec.container_id = Some(id);
                        }
                        rec.exit_code = Some(exit_code);
                        rec.state = if exit_code == 0 {
                            JobState::Succeeded
                        } else {
                            JobState::Failed
                        };
                        rec.finished_at_unix_secs = Some(now_secs);
                        finalize_container_logs(run, &mut rec, runner);
                        save_record(run, &rec)?;
                    }
                    ContainerInspect::Missing => {
                        rec.state = JobState::Stopped;
                        rec.finished_at_unix_secs = Some(now_secs);
                        rec.container_removed = true;
                        save_record(run, &rec)?;
                    }
                }
            }
        } else if !rec.logs_saved && !rec.container_removed && !rec.starting {
            finalize_container_logs(run, &mut rec, runner);
            save_record(run, &rec)?;
        }
        rec
    };

    let (stdout_all, stderr_all, live_trunc) = read_job_logs(run, &rec, runner)?;
    build_status_response(
        &rec,
        &stdout_all,
        &stderr_all,
        live_trunc,
        req.cursor.as_deref(),
        req.max_bytes,
        now_secs.saturating_mul(1000),
    )
}

/// Recover and reconcile all jobs belonging to `run` after a server restart.
pub fn recover_jobs(run: &Run) -> Result<Vec<JobRecord>, JobError> {
    recover_jobs_with(run, &SystemDocker, now_unix_secs())
}

/// Recover and reconcile all jobs belonging to `run` using an explicit `DockerRunner` and clock.
pub fn recover_jobs_with(
    run: &Run,
    runner: &dyn DockerRunner,
    now_secs: u64,
) -> Result<Vec<JobRecord>, JobError> {
    let _run_lock = run.lock_for_call("jobs").map_err(JobError::Io)?;
    let discovered = discover_run_containers(run, runner)?;
    for d in discovered {
        if validate_job_id(&d.job_id).is_err() {
            continue;
        }
        if load_record(run, &d.job_id)?.is_some() {
            continue;
        }
        let fingerprint = if !d.request_fingerprint.is_empty() {
            d.request_fingerprint
        } else {
            load_reservation(run, &d.request_id)?
                .map(|r| r.request_fingerprint)
                .unwrap_or_else(|| request_fingerprint(&d.job_name, &BTreeMap::new()))
        };
        let started_at = d.deadline_unix_secs.saturating_sub(d.timeout_secs);
        let rec = JobRecord {
            job_id: d.job_id,
            run_id: run.id.clone(),
            request_id: d.request_id,
            request_fingerprint: fingerprint,
            job_name: d.job_name,
            container_name: d.container_name,
            container_id: if d.container_id.is_empty() { None } else { Some(d.container_id) },
            state: JobState::Running,
            exit_code: None,
            started_at_unix_secs: started_at,
            finished_at_unix_secs: None,
            timeout_secs: d.timeout_secs,
            deadline_unix_secs: d.deadline_unix_secs,
            error: None,
            output_truncated: false,
            logs_saved: false,
            output_bytes_seen: 0,
            last_output_at_unix_secs: None,
            log_save_attempts: 0,
            container_removed: false,
            starting: false,
            check_stdout_json_ok: false,
        };
        save_record(run, &rec)?;
    }

    let records = load_all_records(run)?;
    let mut reconciled = Vec::with_capacity(records.len());
    for rec in records {
        reconciled.push(reconcile_record(run, rec, runner, now_secs)?);
    }
    Ok(reconciled)
}

/// Enforce wall-clock timeouts for any running jobs in `run` whose deadline has passed.
pub fn sweep_expired_jobs(run: &Run) -> Result<Vec<JobRecord>, JobError> {
    sweep_expired_jobs_with(run, &SystemDocker, now_unix_secs())
}

/// Enforce wall-clock timeouts using an explicit `DockerRunner` and clock.
pub fn sweep_expired_jobs_with(
    run: &Run,
    runner: &dyn DockerRunner,
    now_secs: u64,
) -> Result<Vec<JobRecord>, JobError> {
    let _run_lock = run.lock_for_call("jobs").map_err(JobError::Io)?;
    let records = load_all_records(run)?;
    let mut expired = Vec::new();
    for mut rec in records {
        settle_stale_start(&mut rec, now_secs);
        if !rec.starting && !rec.state.is_terminal() && now_secs >= rec.deadline_unix_secs {
            let updated = reconcile_record(run, rec, runner, now_secs)?;
            expired.push(updated);
        }
    }
    Ok(expired)
}

/// Far longer than `docker run` may take: a start still open after this was cut off with its server.
const STALE_START_SECS: u64 = 120;

/// A start whose server died midway counts as running again, so that its container is looked at and ended like any other.
fn settle_stale_start(rec: &mut JobRecord, now_secs: u64) {
    if rec.starting && now_secs >= rec.started_at_unix_secs.saturating_add(STALE_START_SECS) {
        rec.starting = false;
        rec.state = JobState::Running;
        rec.finished_at_unix_secs = None;
    }
}

/// Stop every job of a run that has ended: its token is gone, so nobody can stop them by a call any more.
pub fn stop_all_jobs(run: &Run) -> Result<usize, JobError> {
    stop_all_jobs_with(run, &SystemDocker, now_unix_secs())
}

/// [`stop_all_jobs`] with an explicit `DockerRunner` and clock. Ok: how many jobs were stopped. One that can
/// not be stopped does not keep the others running; its error is returned after all were tried.
pub fn stop_all_jobs_with(run: &Run, runner: &dyn DockerRunner, now_secs: u64) -> Result<usize, JobError> {
    let open: Vec<String> = {
        let _run_lock = run.lock_for_call("jobs").map_err(JobError::Io)?;
        let mut open = Vec::new();
        for mut rec in load_all_records(run)? {
            let was_starting = rec.starting;
            settle_stale_start(&mut rec, now_secs);
            if was_starting && !rec.starting {
                save_record(run, &rec)?;
            }
            if !rec.state.is_terminal() {
                open.push(rec.job_id);
            }
        }
        open
    };
    let mut stopped = 0;
    let mut first_error = None;
    for job_id in open {
        match job_stop_with(run, &JobStopRequest { job_id, cursor: None, max_bytes: None }, runner, now_secs) {
            Ok(_) => stopped += 1,
            Err(e) => first_error = first_error.or(Some(e)),
        }
    }
    match first_error {
        Some(e) => Err(e),
        None => Ok(stopped),
    }
}

pub const CATALOG_FILE: &str = "jobs_catalog.json";

/// Persist a validated startup `JobCatalog` inside `run.state` so `call()` can
/// serve `job_start` without any process-wide static state.
pub fn save_run_catalog(run: &Run, catalog: &JobCatalog) -> Result<(), JobError> {
    catalog.validate()?;
    let bytes = serde_json::to_vec_pretty(catalog).map_err(|e| JobError::Io(e.to_string()))?;
    atomic_write(&run.state.join(CATALOG_FILE), &bytes)
}

/// Load and validate the `JobCatalog` stored in `run.state`.
pub fn load_run_catalog(run: &Run) -> Result<JobCatalog, JobError> {
    let path = run.state.join(CATALOG_FILE);
    match fs::read_to_string(&path) {
        Ok(text) => JobCatalog::from_json(&text),
        Err(e) if e.kind() == ErrorKind::NotFound => Err(JobError::InvalidConfig(format!(
            "no job catalog configured for run '{}' (missing {})",
            run.id, CATALOG_FILE
        ))),
        Err(e) => Err(JobError::Io(e.to_string())),
    }
}

/// MCP tool definitions for `job_start`, `job_status`, and `job_stop`.
///
/// Contract (`lib.rs`): one `{"name", "description", "inputSchema"}` per tool;
/// no tool accepts a free command, a run id, or an absolute path.
fn default_job_description(name: &str) -> &'static str {
    match name {
        "repo_build" => "Build the playable bundle from the mounted game repo into the workspace.",
        "qa_browser" => "Run headless browser QA checks and capture screenshots for built HTML pages.",
        "package_networks" => "Package a built playable HTML file into ad-network deliverables.",
        "repo_install" => "Install repository dependencies for the workspace.",
        "fingerprint" => "Generate a structural fingerprint for a reference HTML page.",
        "analyze_reference" => {
            "Analyze a reference HTML page and write inspection outputs into the workspace."
        }
        "verify_html" => "Verify a built HTML page against structural and asset checks.",
        _ => "Cataloged worker job.",
    }
}

fn spec_summary(spec: &JobSpec) -> String {
    if let Some(raw) = spec.description.as_deref() {
        let first_line = raw
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("");
        let clean: String = first_line.chars().filter(|c| !c.is_control()).collect();
        if !clean.is_empty() {
            return clean;
        }
    }
    default_job_description(&spec.name).to_string()
}

fn example_for_path_param(name: &str, must_exist: bool) -> &'static str {
    match name {
        "plan" => "introspection_plan.json",
        "out_dir" => "out",
        "out_html" => "out/playable.html",
        "manifest" => "out/manifest.json",
        "page" | "input" => "out/playable.html",
        "screenshot_dir" | "output_dir" => "qa_shots",
        "reference_page" => "reference.html",
        _ if must_exist => "input.json",
        _ => "out/result",
    }
}

fn example_for_path_list(name: &str) -> &'static str {
    match name {
        "extra_pages" => "out/level2.html",
        _ => "input_2.html",
    }
}

fn format_option_kind_and_example(opt: &OptionParam) -> (String, serde_json::Value) {
    match &opt.kind {
        OptionKind::Int { min, max } => {
            let ex = opt
                .default
                .as_deref()
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(*min);
            (format!("integer ({min}..={max})"), serde_json::json!(ex))
        }
        OptionKind::Float { min, max } => {
            let ex = opt
                .default
                .as_deref()
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(if *min <= 30.0 && *max >= 30.0 {
                    30.0
                } else {
                    *min
                });
            (format!("number ({min}..={max})"), serde_json::json!(ex))
        }
        OptionKind::Bool => ("boolean".to_string(), serde_json::json!(true)),
        OptionKind::Enum { values } => {
            let ex = opt
                .default
                .as_deref()
                .or_else(|| values.first().map(String::as_str))
                .unwrap_or("");
            (format!("enum [{}]", values.join(", ")), serde_json::json!(ex))
        }
        OptionKind::CsvEnum { values } => {
            let ex = opt
                .default
                .clone()
                .unwrap_or_else(|| values.join(","));
            (
                format!("comma-separated from [{}]", values.join(", ")),
                serde_json::json!(ex),
            )
        }
        OptionKind::HttpUrl => (
            "http(s) URL".to_string(),
            serde_json::json!("https://example.com/app"),
        ),
    }
}

/// Format caller-facing usage for one cataloged job (name, one-line summary, argument
/// schemas, and an example).
///
/// Comment (invariant): never expose image, mounts, host paths, CLI flags, command words,
/// env, workdir, limits, or Docker container options.
pub fn format_job_usage(spec: &JobSpec) -> String {
    let mut lines = vec![format!("- {}: {}", spec.name, spec_summary(spec))];

    if !spec.path_params.is_empty() {
        let items: Vec<String> = spec
            .path_params
            .iter()
            .map(|p| {
                let kind = if p.must_exist {
                    "existing workspace-relative path"
                } else {
                    "workspace-relative output path"
                };
                let req = if p.required { "required" } else { "optional" };
                let ex = example_for_path_param(&p.name, p.must_exist);
                format!("{} ({kind}, {req}, e.g. \"{ex}\")", p.name)
            })
            .collect();
        lines.push(format!("  paths: {}", items.join(", ")));
    }

    if !spec.path_list_params.is_empty() {
        let items: Vec<String> = spec
            .path_list_params
            .iter()
            .map(|pl| {
                let req = if pl.required { "required" } else { "optional" };
                let ex = example_for_path_list(&pl.name);
                format!(
                    "{} (array of workspace-relative paths, max {}, {req}, e.g. [\"{ex}\"])",
                    pl.name, pl.max_items
                )
            })
            .collect();
        lines.push(format!("  path_lists: {}", items.join(", ")));
    }

    if !spec.option_params.is_empty() {
        let items: Vec<String> = spec
            .option_params
            .iter()
            .map(|o| {
                let (kind, ex) = format_option_kind_and_example(o);
                let req = if o.required { "required" } else { "optional" };
                let def = match o.default.as_deref() {
                    Some(d) => format!(", default {d}"),
                    None => String::new(),
                };
                format!("{} ({kind}, {req}{def}, e.g. {ex})", o.name)
            })
            .collect();
        lines.push(format!("  options: {}", items.join(", ")));
    }

    let mut ex_obj = serde_json::Map::new();
    ex_obj.insert("request_id".to_string(), serde_json::json!("req-1"));
    ex_obj.insert("job".to_string(), serde_json::json!(spec.name));
    let mut ex_paths = serde_json::Map::new();
    for p in spec.path_params.iter().filter(|p| p.required) {
        ex_paths.insert(
            p.name.clone(),
            serde_json::json!(example_for_path_param(&p.name, p.must_exist)),
        );
    }
    if !ex_paths.is_empty() {
        ex_obj.insert("paths".to_string(), serde_json::Value::Object(ex_paths));
    }
    let mut ex_lists = serde_json::Map::new();
    for pl in spec.path_list_params.iter().filter(|pl| pl.required) {
        ex_lists.insert(
            pl.name.clone(),
            serde_json::json!([example_for_path_list(&pl.name)]),
        );
    }
    if !ex_lists.is_empty() {
        ex_obj.insert("path_lists".to_string(), serde_json::Value::Object(ex_lists));
    }
    let mut ex_opts = serde_json::Map::new();
    for o in spec.option_params.iter().filter(|o| o.required) {
        let (_, ex) = format_option_kind_and_example(o);
        ex_opts.insert(o.name.clone(), ex);
    }
    if !ex_opts.is_empty() {
        ex_obj.insert("options".to_string(), serde_json::Value::Object(ex_opts));
    }
    lines.push(format!(
        "  example: {}",
        serde_json::Value::Object(ex_obj)
    ));
    lines.join("\n")
}

/// Format caller-facing usage for every job in `catalog` (no image, mounts, host paths,
/// or container options).
pub fn format_catalog_usage(catalog: &JobCatalog) -> String {
    if catalog.jobs.is_empty() {
        return "No jobs are configured for this run.".to_string();
    }
    let mut out = String::from("Available jobs for this run:\n");
    for (idx, spec) in catalog.jobs.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        out.push_str(&format_job_usage(spec));
    }
    out
}

/// Short list of cataloged job names offered by `run` (for `layers::brief`), empty when
/// no catalog is installed for the run.
pub fn brief_job_names(run: &Run) -> Vec<String> {
    match load_run_catalog(run) {
        Ok(catalog) => catalog.jobs.into_iter().map(|j| j.name).collect(),
        Err(_) => Vec::new(),
    }
}

/// Build the MCP tool list for this module with `job_start` tailored to `run`'s job catalog.
pub fn tools_for_run(run: &Run) -> Vec<serde_json::Value> {
    let catalog = load_run_catalog(run).ok();
    tools_with_catalog(catalog.as_ref())
}

/// Build the MCP tool list for this module with `job_start` tailored to `catalog`.
pub fn tools_for_catalog(catalog: &JobCatalog) -> Vec<serde_json::Value> {
    tools_with_catalog(Some(catalog))
}

pub fn tools() -> Vec<serde_json::Value> {
    tools_with_catalog(None)
}

fn tools_with_catalog(catalog: Option<&JobCatalog>) -> Vec<serde_json::Value> {
    let base_desc = "Start a preconfigured long-running job in an isolated container and return its job_id immediately. Only cataloged job names are allowed; paths must be relative to the run workspace. When job.check_stdout_json_ok is true (omitted when false), exit code 0 still fails unless stdout ends with a JSON object having ok: true.";
    let job_start_desc = match catalog {
        Some(cat) => format!("{base_desc}\n\n{}", format_catalog_usage(cat)),
        None => base_desc.to_string(),
    };
    let job_prop = match catalog {
        Some(cat) if !cat.jobs.is_empty() => {
            let names: Vec<serde_json::Value> =
                cat.jobs.iter().map(|j| serde_json::json!(j.name)).collect();
            serde_json::json!({
                "type": "string",
                "enum": names,
                "description": "Name of an allowed job for this run."
            })
        }
        _ => serde_json::json!({
            "type": "string",
            "description": "Name of an allowed job from the server startup catalog."
        }),
    };
    vec![
        serde_json::json!({
            "name": "job_start",
            "description": job_start_desc,
            "inputSchema": {
                "type": "object",
                "properties": {
                    "request_id": {
                        "type": "string",
                        "description": "Required idempotency key; repeating the same request_id never starts a second container."
                    },
                    "job": job_prop,
                    "paths": {
                        "type": "object",
                        "description": "Named relative paths inside the run workspace (no absolute paths or '..').",
                        "additionalProperties": { "type": "string" }
                    },
                    "path_lists": {
                        "type": "object",
                        "description": "Named arrays of workspace-relative paths (e.g. extra_pages).",
                        "additionalProperties": {
                            "type": "array",
                            "items": { "type": "string" }
                        }
                    },
                    "options": {
                        "type": "object",
                        "description": "Typed optional parameters declared by the server catalog for this job.",
                        "additionalProperties": true
                    }
                },
                "required": ["request_id", "job"],
                "additionalProperties": false
            }
        }),
        serde_json::json!({
            "name": "job_status",
            "description": "Return a job's current state, elapsed_ms, and incremental output since cursor. Optional wait_ms long-polls up to 25000 ms until new output arrives or the state changes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "job_id": {
                        "type": "string",
                        "description": "Job id returned by job_start."
                    },
                    "cursor": {
                        "type": "string",
                        "description": "Opaque cursor returned by the previous job_status call; omit to read from the beginning."
                    },
                    "max_bytes": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_OUTPUT_CHUNK_BYTES,
                        "description": "Maximum output bytes to return in this chunk."
                    },
                    "wait_ms": {
                        "type": "integer",
                        "minimum": 0,
                        "maximum": MAX_STATUS_WAIT_MS,
                        "description": "Optional long-poll wait in milliseconds (default 0, max 25000); returns immediately on new output or state change."
                    }
                },
                "required": ["job_id"],
                "additionalProperties": false
            }
        }),
        serde_json::json!({
            "name": "job_stop",
            "description": "Stop a running job container, snapshot its logs, and return its final status.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "job_id": {
                        "type": "string",
                        "description": "Job id returned by job_start."
                    },
                    "cursor": {
                        "type": "string",
                        "description": "Optional output cursor for reading remaining output."
                    },
                    "max_bytes": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_OUTPUT_CHUNK_BYTES,
                        "description": "Maximum output bytes to return in this chunk."
                    }
                },
                "required": ["job_id"],
                "additionalProperties": false
            }
        }),
    ]
}

/// Dispatch an MCP tool call for this module (`lib.rs` contract).
///
/// Returns `None` if `tool` is not one of `job_start`, `job_status`, `job_stop`.
pub fn call(
    run: &Run,
    tool: &str,
    args: &serde_json::Value,
) -> Option<Result<serde_json::Value, String>> {
    call_with(run, tool, args, &SystemDocker, now_unix_secs())
}

/// Dispatch an MCP tool call using an explicit `DockerRunner` and clock (for tests).
pub fn call_with(
    run: &Run,
    tool: &str,
    args: &serde_json::Value,
    runner: &dyn DockerRunner,
    now_secs: u64,
) -> Option<Result<serde_json::Value, String>> {
    match tool {
        "job_start" => Some(call_job_start(run, args, runner, now_secs)),
        "job_status" => Some(call_job_status(run, args, runner, now_secs)),
        "job_stop" => Some(call_job_stop(run, args, runner, now_secs)),
        _ => None,
    }
}

fn check_allowed_keys(
    tool: &str,
    args: &serde_json::Value,
    allowed: &[&str],
) -> Result<(), String> {
    let obj = args
        .as_object()
        .ok_or_else(|| format!("{tool} arguments must be a JSON object"))?;
    for key in obj.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("{tool} does not accept argument '{key}'"));
        }
    }
    Ok(())
}

fn format_job_start_refusal(
    catalog: &JobCatalog,
    job_name: Option<&str>,
    err: &str,
) -> String {
    if let Some(spec) = job_name.and_then(|n| catalog.get(n)) {
        format!(
            "{err}\nExpected arguments for '{}':\n{}",
            spec.name,
            format_job_usage(spec)
        )
    } else {
        format!("{err}\n{}", format_catalog_usage(catalog))
    }
}

fn call_job_start(
    run: &Run,
    args: &serde_json::Value,
    runner: &dyn DockerRunner,
    now_secs: u64,
) -> Result<serde_json::Value, String> {
    let hinted_job = args.get("job").and_then(|v| v.as_str());
    if let Err(e) = check_allowed_keys(
        "job_start",
        args,
        &["request_id", "job", "paths", "path_lists", "options"],
    ) {
        return Err(match load_run_catalog(run) {
            Ok(cat) => format_job_start_refusal(&cat, hinted_job, &e),
            Err(_) => e,
        });
    }
    let req: JobStartRequest = match serde_json::from_value(args.clone()) {
        Ok(r) => r,
        Err(e) => {
            let msg = format!("invalid job_start arguments: {e}");
            return Err(match load_run_catalog(run) {
                Ok(cat) => format_job_start_refusal(&cat, hinted_job, &msg),
                Err(_) => msg,
            });
        }
    };
    let catalog = load_run_catalog(run).map_err(|e| e.to_string())?;
    let resp = match job_start_with(run, &catalog, &req, runner, now_secs) {
        Ok(r) => r,
        Err(err) => {
            let text = err.to_string();
            return Err(match err {
                JobError::UnknownJob(_) => {
                    format!("{text}\n{}", format_catalog_usage(&catalog))
                }
                JobError::UnknownPathParam { .. }
                | JobError::MissingPathParam { .. }
                | JobError::InvalidPath { .. }
                | JobError::UnknownOption { .. }
                | JobError::MissingOption { .. }
                | JobError::InvalidOption { .. }
                | JobError::InvalidRequest(_) => {
                    format_job_start_refusal(&catalog, Some(&req.job), &text)
                }
                _ => text,
            });
        }
    };
    serde_json::to_value(resp).map_err(|e| e.to_string())
}

fn call_job_status(
    run: &Run,
    args: &serde_json::Value,
    runner: &dyn DockerRunner,
    now_secs: u64,
) -> Result<serde_json::Value, String> {
    check_allowed_keys("job_status", args, &["job_id", "cursor", "max_bytes", "wait_ms"])?;
    let req: JobStatusRequest = serde_json::from_value(args.clone())
        .map_err(|e| format!("invalid job_status arguments: {e}"))?;
    let resp = job_status_with(run, &req, runner, now_secs).map_err(|e| e.to_string())?;
    serde_json::to_value(resp).map_err(|e| e.to_string())
}

fn call_job_stop(
    run: &Run,
    args: &serde_json::Value,
    runner: &dyn DockerRunner,
    now_secs: u64,
) -> Result<serde_json::Value, String> {
    check_allowed_keys("job_stop", args, &["job_id", "cursor", "max_bytes"])?;
    let req: JobStopRequest = serde_json::from_value(args.clone())
        .map_err(|e| format!("invalid job_stop arguments: {e}"))?;
    let resp = job_stop_with(run, &req, runner, now_secs).map_err(|e| e.to_string())?;
    serde_json::to_value(resp).map_err(|e| e.to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RequestReservation {
    request_id: String,
    request_fingerprint: String,
    job_id: String,
    job_name: String,
    container_name: String,
    started_at_unix_secs: u64,
    timeout_secs: u64,
    deadline_unix_secs: u64,
}

#[derive(Debug, Clone)]
enum ContainerInspect {
    Running { id: String },
    Exited { id: String, exit_code: i32 },
    Missing,
}

#[derive(Debug, Clone)]
struct DiscoveredContainer {
    container_id: String,
    container_name: String,
    job_id: String,
    job_name: String,
    request_id: String,
    request_fingerprint: String,
    timeout_secs: u64,
    deadline_unix_secs: u64,
}

fn read_bounded<R: Read>(r: &mut R, max_bytes: usize) -> Vec<u8> {
    let cap = max_bytes.saturating_add(1);
    let mut buf = Vec::new();
    let mut scratch = [0u8; 8192];
    loop {
        match r.read(&mut scratch) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if buf.len() < cap {
                    let take = (cap - buf.len()).min(n);
                    buf.extend_from_slice(&scratch[..take]);
                }
            }
        }
    }
    buf
}

fn now_unix_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn jobs_dir(run: &Run) -> PathBuf { run.state.join("jobs") }
fn records_dir(run: &Run) -> PathBuf { jobs_dir(run).join("records") }
fn requests_dir(run: &Run) -> PathBuf { jobs_dir(run).join("requests") }
fn logs_dir(run: &Run) -> PathBuf { jobs_dir(run).join("logs") }
fn record_path(run: &Run, job_id: &str) -> PathBuf { records_dir(run).join(format!("{job_id}.json")) }

fn reservation_path(run: &Run, request_id: &str) -> PathBuf {
    let hash = sha256_hex(request_id.as_bytes());
    requests_dir(run).join(format!("{hash}.json"))
}

fn log_paths(run: &Run, job_id: &str) -> (PathBuf, PathBuf) {
    let dir = logs_dir(run);
    (dir.join(format!("{job_id}.stdout")), dir.join(format!("{job_id}.stderr")))
}

fn request_fingerprint(job: &str, paths: &BTreeMap<String, String>) -> String {
    let canonical = serde_json::to_string(&(job, paths)).unwrap_or_default();
    sha256_hex(canonical.as_bytes())
}

fn request_fingerprint_req(req: &JobStartRequest) -> String {
    if req.path_lists.is_empty() && req.options.is_empty() {
        return request_fingerprint(&req.job, &req.paths);
    }
    let canonical =
        serde_json::to_string(&(&req.job, &req.paths, &req.path_lists, &req.options))
            .unwrap_or_default();
    sha256_hex(canonical.as_bytes())
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), JobError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let pid = std::process::id();
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().subsec_nanos();
    let tid_raw = format!("{:?}", std::thread::current().id());
    let tid: String = tid_raw.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    for attempt in 0u32..1024 {
        let tmp = path.with_extension(format!("tmp.{pid}.{tid}.{nanos}.{attempt}"));
        match OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(mut f) => {
                if let Err(e) = f.write_all(bytes).and_then(|()| f.sync_all()) {
                    drop(f);
                    let _ = fs::remove_file(&tmp);
                    return Err(JobError::Io(e.to_string()));
                }
                drop(f);
                if let Err(e) = fs::rename(&tmp, path) {
                    let _ = fs::remove_file(&tmp);
                    return Err(JobError::Io(e.to_string()));
                }
                return Ok(());
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(JobError::Io(e.to_string())),
        }
    }
    Err(JobError::Io(format!("could not allocate unique temp file for '{}'", path.display())))
}

fn save_record(run: &Run, rec: &JobRecord) -> Result<(), JobError> {
    let bytes = serde_json::to_vec_pretty(rec).map_err(|e| JobError::Io(e.to_string()))?;
    atomic_write(&record_path(run, &rec.job_id), &bytes)
}

fn load_record(run: &Run, job_id: &str) -> Result<Option<JobRecord>, JobError> {
    let path = record_path(run, job_id);
    match fs::read(&path) {
        Ok(bytes) => {
            let rec = serde_json::from_slice(&bytes)
                .map_err(|e| JobError::Io(format!("parse '{}': {e}", path.display())))?;
            Ok(Some(rec))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(JobError::Io(e.to_string())),
    }
}

fn load_all_records(run: &Run) -> Result<Vec<JobRecord>, JobError> {
    let rd = match fs::read_dir(records_dir(run)) {
        Ok(rd) => rd,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(JobError::Io(e.to_string())),
    };
    let mut records = Vec::new();
    for entry in rd {
        let path = entry?.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let bytes = fs::read(&path)?;
        let rec: JobRecord = serde_json::from_slice(&bytes)
            .map_err(|e| JobError::Io(format!("parse '{}': {e}", path.display())))?;
        records.push(rec);
    }
    records.sort_by(|a, b| {
        a.started_at_unix_secs.cmp(&b.started_at_unix_secs).then_with(|| a.job_id.cmp(&b.job_id))
    });
    Ok(records)
}

fn try_create_reservation(run: &Run, res: &RequestReservation) -> Result<bool, JobError> {
    fs::create_dir_all(requests_dir(run))?;
    let path = reservation_path(run, &res.request_id);
    let bytes = serde_json::to_vec_pretty(res).map_err(|e| JobError::Io(e.to_string()))?;
    match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(mut f) => {
            f.write_all(&bytes)?;
            f.sync_all()?;
            Ok(true)
        }
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(JobError::Io(e.to_string())),
    }
}

fn load_reservation(run: &Run, request_id: &str) -> Result<Option<RequestReservation>, JobError> {
    let path = reservation_path(run, request_id);
    match fs::read(&path) {
        Ok(bytes) => {
            let res = serde_json::from_slice(&bytes)
                .map_err(|e| JobError::Io(format!("parse '{}': {e}", path.display())))?;
            Ok(Some(res))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(JobError::Io(e.to_string())),
    }
}

fn remove_record(run: &Run, job_id: &str) -> Result<(), JobError> {
    match fs::remove_file(record_path(run, job_id)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(JobError::Io(e.to_string())),
    }
}

fn remove_reservation(run: &Run, request_id: &str) -> Result<(), JobError> {
    match fs::remove_file(reservation_path(run, request_id)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(JobError::Io(e.to_string())),
    }
}

fn try_recover_reserved(
    run: &Run,
    res: &RequestReservation,
    runner: &dyn DockerRunner,
    now_secs: u64,
) -> Result<Option<JobRecord>, JobError> {
    match inspect_container(runner, &res.container_name)? {
        ContainerInspect::Missing => Ok(None),
        ContainerInspect::Running { id } | ContainerInspect::Exited { id, .. } => {
            let rec = JobRecord {
                job_id: res.job_id.clone(),
                run_id: run.id.clone(),
                request_id: res.request_id.clone(),
                request_fingerprint: res.request_fingerprint.clone(),
                job_name: res.job_name.clone(),
                container_name: res.container_name.clone(),
                container_id: if id.is_empty() { None } else { Some(id) },
                state: JobState::Running,
                exit_code: None,
                started_at_unix_secs: res.started_at_unix_secs,
                finished_at_unix_secs: None,
                timeout_secs: res.timeout_secs,
                deadline_unix_secs: res.deadline_unix_secs,
                error: None,
                output_truncated: false,
                logs_saved: false,
            output_bytes_seen: 0,
            last_output_at_unix_secs: None,
                log_save_attempts: 0,
                container_removed: false,
                starting: false,
                check_stdout_json_ok: false,
            };
            save_record(run, &rec)?;
            Ok(Some(reconcile_record(run, rec, runner, now_secs)?))
        }
    }
}

fn finalize_container_logs(run: &Run, rec: &mut JobRecord, runner: &dyn DockerRunner) {
    if rec.logs_saved || rec.container_removed {
        return;
    }
    match snapshot_container_logs(run, &rec.job_id, &rec.container_name, runner) {
        Ok((truncated, stdout_bytes)) => {
            rec.logs_saved = true;
            rec.output_truncated = rec.output_truncated || truncated;
            if rec.check_stdout_json_ok && rec.state == JobState::Succeeded {
                if let Err(msg) = verify_stdout_json_ok(&stdout_bytes) {
                    rec.state = JobState::Failed;
                    rec.error = match rec.error.take() {
                        Some(prev) => Some(format!("{prev}; {msg}")),
                        None => Some(msg),
                    };
                }
            }
            let _ = remove_container(runner, &rec.container_name);
            rec.container_removed = true;
        }
        Err(e) => {
            rec.log_save_attempts = rec.log_save_attempts.saturating_add(1);
            if rec.log_save_attempts >= MAX_LOG_SAVE_ATTEMPTS {
                let _ = remove_container(runner, &rec.container_name);
                rec.container_removed = true;
                let msg = format!(
                    "failed to save container logs after {} attempts: {e}",
                    rec.log_save_attempts
                );
                rec.error = match rec.error.take() {
                    Some(prev) => Some(format!("{prev}; {msg}")),
                    None => Some(msg),
                };
            }
        }
    }
}

fn reconcile_record(
    run: &Run,
    mut rec: JobRecord,
    runner: &dyn DockerRunner,
    now_secs: u64,
) -> Result<JobRecord, JobError> {
    if rec.starting {
        return Ok(rec);
    }
    if rec.state.is_terminal() {
        if !rec.logs_saved && !rec.container_removed {
            finalize_container_logs(run, &mut rec, runner);
            save_record(run, &rec)?;
        }
        return Ok(rec);
    }
    match inspect_container(runner, &rec.container_name)? {
        ContainerInspect::Running { id } => {
            let mut changed = false;
            if rec.container_id.is_none() && !id.is_empty() {
                rec.container_id = Some(id);
                changed = true;
            }
            if now_secs >= rec.deadline_unix_secs {
                let _ = stop_and_kill_container(runner, &rec.container_name);
                rec.state = JobState::TimedOut;
                rec.finished_at_unix_secs = Some(now_secs);
                rec.error = Some(format!("job exceeded time limit of {}s", rec.timeout_secs));
                finalize_container_logs(run, &mut rec, runner);
                changed = true;
            }
            if changed {
                save_record(run, &rec)?;
            }
        }
        ContainerInspect::Exited { id, exit_code } => {
            if rec.container_id.is_none() && !id.is_empty() {
                rec.container_id = Some(id);
            }
            rec.exit_code = Some(exit_code);
            rec.state = if exit_code == 0 { JobState::Succeeded } else { JobState::Failed };
            rec.finished_at_unix_secs = Some(now_secs);
            finalize_container_logs(run, &mut rec, runner);
            save_record(run, &rec)?;
        }
        ContainerInspect::Missing => {
            rec.state = JobState::Lost;
            rec.finished_at_unix_secs = Some(now_secs);
            rec.container_removed = true;
            rec.error = Some("container no longer exists in Docker".to_string());
            save_record(run, &rec)?;
        }
    }
    Ok(rec)
}

fn inspect_container(
    runner: &dyn DockerRunner,
    container_name: &str,
) -> Result<ContainerInspect, JobError> {
    let args = vec![
        "inspect".to_string(),
        "-f".to_string(),
        "{{.State.Status}}|{{.State.ExitCode}}|{{.Id}}".to_string(),
        container_name.to_string(),
    ];
    let out = runner.run(&args, 15).map_err(JobError::Docker)?;
    if out.exit_code != Some(0) {
        let err_lower = String::from_utf8_lossy(&out.stderr).to_ascii_lowercase();
        if err_lower.contains("no such object")
            || err_lower.contains("no such container")
            || err_lower.contains("not found")
        {
            return Ok(ContainerInspect::Missing);
        }
        return Err(JobError::Docker(format_docker_failure("docker inspect", &out)));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut parts = text.trim().splitn(3, '|');
    let status = parts.next().unwrap_or("");
    let code_str = parts.next().unwrap_or("0");
    let id = parts.next().unwrap_or("").trim().to_string();
    match status {
        "running" | "created" | "restarting" | "paused" => Ok(ContainerInspect::Running { id }),
        "exited" | "dead" | "removing" => {
            let exit_code = code_str.trim().parse::<i32>().unwrap_or(-1);
            Ok(ContainerInspect::Exited { id, exit_code })
        }
        other => Err(JobError::Docker(format!(
            "unexpected docker inspect status '{other}' for '{container_name}'"
        ))),
    }
}

fn discover_run_containers(
    run: &Run,
    runner: &dyn DockerRunner,
) -> Result<Vec<DiscoveredContainer>, JobError> {
    let fmt_str = format!(
        "{{{{.ID}}}}|{{{{.Names}}}}|{{{{.Label \"{LABEL_JOB_ID}\"}}}}|{{{{.Label \"{LABEL_JOB_NAME}\"}}}}|{{{{.Label \"{LABEL_REQUEST_ID}\"}}}}|{{{{.Label \"{LABEL_TIMEOUT_SECS}\"}}}}|{{{{.Label \"{LABEL_DEADLINE_UNIX_SECS}\"}}}}|{{{{.Label \"{LABEL_REQUEST_FP}\"}}}}"
    );
    let args = vec![
        "ps".to_string(),
        "-a".to_string(),
        "--no-trunc".to_string(),
        "--filter".to_string(),
        format!("label={LABEL_RUN_ID}={}", run.id),
        "--format".to_string(),
        fmt_str,
    ];
    let out = runner.run(&args, 15).map_err(JobError::Docker)?;
    if out.exit_code != Some(0) {
        return Err(JobError::Docker(format_docker_failure("docker ps", &out)));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut found = Vec::new();
    for line in text.lines() {
        let cols: Vec<&str> = line.trim().splitn(8, '|').collect();
        if cols.len() < 7 {
            continue;
        }
        let (job_id, job_name) = (cols[2].trim(), cols[3].trim());
        if job_id.is_empty() || job_name.is_empty() {
            continue;
        }
        found.push(DiscoveredContainer {
            container_id: cols[0].trim().to_string(),
            container_name: cols[1].trim().to_string(),
            job_id: job_id.to_string(),
            job_name: job_name.to_string(),
            request_id: cols[4].trim().to_string(),
            request_fingerprint: cols.get(7).map(|s| s.trim()).unwrap_or("").to_string(),
            timeout_secs: cols[5].trim().parse::<u64>().unwrap_or(60),
            deadline_unix_secs: cols[6].trim().parse::<u64>().unwrap_or(0),
        });
    }
    Ok(found)
}

fn stop_and_kill_container(runner: &dyn DockerRunner, container_name: &str) -> Result<(), JobError> {
    let stop_args = vec![
        "stop".to_string(),
        "-t".to_string(),
        "5".to_string(),
        container_name.to_string(),
    ];
    let out = runner.run(&stop_args, 20).map_err(JobError::Docker)?;
    if out.exit_code == Some(0) {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr).to_ascii_lowercase();
    if err.contains("no such container") || err.contains("not running") {
        return Ok(());
    }
    let kill_args = vec!["kill".to_string(), container_name.to_string()];
    let kout = runner.run(&kill_args, 15).map_err(JobError::Docker)?;
    if kout.exit_code == Some(0) {
        return Ok(());
    }
    let kerr = String::from_utf8_lossy(&kout.stderr).to_ascii_lowercase();
    if kerr.contains("no such container") || kerr.contains("not running") {
        return Ok(());
    }
    Err(JobError::Docker(format_docker_failure("docker stop/kill", &kout)))
}

fn remove_container(runner: &dyn DockerRunner, container_name: &str) -> Result<(), JobError> {
    let args = vec!["rm".to_string(), "-f".to_string(), container_name.to_string()];
    let _ = runner.run(&args, 15);
    Ok(())
}

fn read_file_bounded(path: &Path, max_bytes: usize) -> Result<(Vec<u8>, bool), JobError> {
    match fs::File::open(path) {
        Ok(mut f) => {
            let mut buf = read_bounded(&mut f, max_bytes);
            let truncated = buf.len() > max_bytes;
            if truncated {
                buf.truncate(max_bytes);
            }
            Ok((buf, truncated))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok((Vec::new(), false)),
        Err(e) => Err(JobError::Io(e.to_string())),
    }
}

fn verify_stdout_json_ok(stdout: &[u8]) -> Result<(), String> {
    let parsed = serde_json::from_slice::<serde_json::Value>(stdout).ok().or_else(|| {
        let text = std::str::from_utf8(stdout).ok()?;
        text.lines()
            .rev()
            .map(str::trim)
            .filter(|l| l.starts_with('{'))
            .find_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
    });
    match parsed.and_then(|v| v.get("ok").and_then(|o| o.as_bool())) {
        Some(true) => Ok(()),
        Some(false) => Err("qa check reported ok=false in stdout JSON".to_string()),
        None => Err("stdout JSON missing boolean 'ok' field".to_string()),
    }
}

fn snapshot_container_logs(
    run: &Run,
    job_id: &str,
    container_name: &str,
    runner: &dyn DockerRunner,
) -> Result<(bool, Vec<u8>), JobError> {
    let args = vec!["logs".to_string(), container_name.to_string()];
    let out = runner.run(&args, 30).map_err(JobError::Docker)?;
    if out.exit_code != Some(0) {
        return Err(JobError::Docker(format_docker_failure("docker logs", &out)));
    }
    let so_trunc = out.stdout.len() > MAX_LOG_BYTES;
    let se_trunc = out.stderr.len() > MAX_LOG_BYTES;
    let so_slice = if so_trunc { &out.stdout[..MAX_LOG_BYTES] } else { &out.stdout[..] };
    let se_slice = if se_trunc { &out.stderr[..MAX_LOG_BYTES] } else { &out.stderr[..] };
    let (stdout_path, stderr_path) = log_paths(run, job_id);
    atomic_write(&stdout_path, so_slice)?;
    atomic_write(&stderr_path, se_slice)?;
    Ok((so_trunc || se_trunc, so_slice.to_vec()))
}

fn read_job_logs(
    run: &Run,
    rec: &JobRecord,
    runner: &dyn DockerRunner,
) -> Result<(Vec<u8>, Vec<u8>, bool), JobError> {
    if rec.starting {
        return Ok((Vec::new(), Vec::new(), false));
    }
    if rec.state.is_terminal() {
        let (stdout_path, stderr_path) = log_paths(run, &rec.job_id);
        let (stdout, to) = read_file_bounded(&stdout_path, MAX_LOG_BYTES)?;
        let (stderr, te) = read_file_bounded(&stderr_path, MAX_LOG_BYTES)?;
        return Ok((stdout, stderr, to || te));
    }
    let args = vec!["logs".to_string(), rec.container_name.clone()];
    let out = runner.run(&args, 30).map_err(JobError::Docker)?;
    if out.exit_code != Some(0) {
        return Err(JobError::Docker(format_docker_failure("docker logs", &out)));
    }
    let mut so = out.stdout;
    let mut se = out.stderr;
    let truncated = so.len() > MAX_LOG_BYTES || se.len() > MAX_LOG_BYTES;
    if so.len() > MAX_LOG_BYTES {
        so.truncate(MAX_LOG_BYTES);
    }
    if se.len() > MAX_LOG_BYTES {
        se.truncate(MAX_LOG_BYTES);
    }
    Ok((so, se, truncated))
}

fn parse_cursor(cursor: Option<&str>) -> Result<(usize, usize), JobError> {
    let Some(raw) = cursor else { return Ok((0, 0)); };
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok((0, 0));
    }
    if let Some((a, b)) = raw.split_once(':') {
        let so = a.parse::<usize>().map_err(|_| JobError::InvalidCursor(raw.to_string()))?;
        let se = b.parse::<usize>().map_err(|_| JobError::InvalidCursor(raw.to_string()))?;
        Ok((so, se))
    } else {
        let so = raw.parse::<usize>().map_err(|_| JobError::InvalidCursor(raw.to_string()))?;
        Ok((so, 0))
    }
}

fn slice_utf8_chunk(data: &[u8], start: usize, budget: usize) -> (String, usize) {
    let s0 = start.min(data.len());
    if s0 >= data.len() || budget == 0 {
        return (String::new(), s0);
    }
    let mut s1 = s0.saturating_add(budget).min(data.len());
    if s1 < data.len() {
        let mut back = 0usize;
        while s1 > s0 && back < 3 && (data[s1] & 0xC0) == 0x80 {
            s1 -= 1;
            back += 1;
        }
        if s1 == s0 {
            s1 = (s0 + 1).min(data.len());
            while s1 < data.len() && (data[s1] & 0xC0) == 0x80 && s1 - s0 < 4 {
                s1 += 1;
            }
        }
    }
    (String::from_utf8_lossy(&data[s0..s1]).into_owned(), s1)
}

fn build_status_response(
    rec: &JobRecord,
    stdout_all: &[u8],
    stderr_all: &[u8],
    live_truncated: bool,
    cursor: Option<&str>,
    max_bytes: Option<usize>,
    now_ms: u64,
) -> Result<JobStatus, JobError> {
    let (s0, e0) = parse_cursor(cursor)?;
    let budget = max_bytes.unwrap_or(DEFAULT_OUTPUT_CHUNK_BYTES).clamp(1, MAX_OUTPUT_CHUNK_BYTES);
    let (stdout, s1) = slice_utf8_chunk(stdout_all, s0, budget);
    let rem = budget.saturating_sub(s1.saturating_sub(s0.min(stdout_all.len())));
    let (stderr, e1) = slice_utf8_chunk(stderr_all, e0, rem);
    let mut output = String::with_capacity(stdout.len() + stderr.len());
    output.push_str(&stdout);
    output.push_str(&stderr);
    let start_ms = rec.started_at_unix_secs.saturating_mul(1000);
    let end_ms = match rec.finished_at_unix_secs {
        Some(fin) => fin.saturating_mul(1000),
        None => now_ms,
    };
    let elapsed_ms = end_ms.saturating_sub(start_ms);
    let truncated = rec.output_truncated || live_truncated;
    let total_bytes = stdout_all.len().saturating_add(stderr_all.len());
    let last_output_secs_ago = rec
        .last_output_at_unix_secs
        .map(|t| (now_ms / 1000).saturating_sub(t));
    let last_lines = tail_lines(stdout_all, stderr_all, truncated);
    let mut notices = Vec::new();
    if !rec.starting && !matches!(rec.state, JobState::Running | JobState::Succeeded) {
        if total_bytes > 0 {
            let how = if rec.logs_saved {
                "saved when it ended"
            } else {
                "saved while it ran: the final snapshot could not be taken"
            };
            notices.push(format!(
                "its output ({total_bytes} bytes, {how}) is kept by the server as jobs/logs/{id}.stdout and jobs/logs/{id}.stderr in the run's state: page it with job_status and its cursor",
                id = rec.job_id
            ));
        } else if rec.logs_saved {
            notices.push("the job wrote no output before it ended".to_string());
        } else {
            notices.push("no output was kept: none was seen while the job ran, and its final logs could not be read".to_string());
        }
    }
    Ok(JobStatus {
        job_id: rec.job_id.clone(),
        job_name: rec.job_name.clone(),
        request_id: rec.request_id.clone(),
        state: rec.state,
        exit_code: rec.exit_code,
        started_at_unix_secs: rec.started_at_unix_secs,
        finished_at_unix_secs: rec.finished_at_unix_secs,
        elapsed_ms,
        timeout_secs: rec.timeout_secs,
        error: rec.error.clone(),
        output,
        stdout,
        stderr,
        next_cursor: format!("{s1}:{e1}"),
        has_more: s1 < stdout_all.len() || e1 < stderr_all.len(),
        total_bytes,
        truncated,
        last_output_secs_ago,
        last_lines,
        notices,
    })
}

const STATUS_TAIL_LINES: usize = 10;
const STATUS_TAIL_LINE_CHARS: usize = 300;

fn tail_lines(stdout: &[u8], stderr: &[u8], head_only: bool) -> Vec<String> {
    let mut out = Vec::new();
    for (label, bytes) in [("", stdout), ("stderr: ", stderr)] {
        let text = String::from_utf8_lossy(bytes);
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        for l in &lines[lines.len().saturating_sub(STATUS_TAIL_LINES)..] {
            let mut s: String = l.chars().take(STATUS_TAIL_LINE_CHARS).collect();
            if l.chars().count() > STATUS_TAIL_LINE_CHARS {
                s.push_str(" [cut]");
            }
            out.push(format!("{label}{s}"));
        }
    }
    if head_only && !out.is_empty() {
        out.push("[the output passed its size limit: these are the last lines kept, not the job's last lines]".to_string());
    }
    out
}

fn format_docker_failure(op: &str, out: &DockerOutput) -> String {
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let detail = if !stderr.is_empty() { stderr } else { stdout };
    match out.exit_code {
        Some(c) => format!("{op} failed (exit {c}): {detail}"),
        None => format!("{op} terminated without exit code: {detail}"),
    }
}

fn format_cpus(cpus: f64) -> String {
    format!("{cpus:.3}").trim_end_matches('0').trim_end_matches('.').to_string()
}

fn validate_request_id(request_id: &str) -> Result<(), JobError> {
    // Comment (constraint): '|' separates the columns of the docker ps answer that recovery reads, so an id holding one would shift the job's deadline into another column
    if request_id.is_empty() || request_id.len() > 128 || request_id.chars().any(|c| c.is_control() || c == '|') {
        return Err(JobError::InvalidRequest("request_id must be 1..=128 chars, without control chars or '|'".into()));
    }
    Ok(())
}

fn validate_job_id(job_id: &str) -> Result<(), JobError> {
    if job_id.is_empty()
        || job_id.len() > 64
        || !job_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(JobError::InvalidRequest(format!("invalid job_id '{job_id}'")));
    }
    Ok(())
}

fn validate_container_name(name: &str) -> Result<(), JobError> {
    let ok = !name.is_empty()
        && name.len() <= 63
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.');
    if !ok {
        return Err(JobError::InvalidRequest(format!("invalid container name '{name}'")));
    }
    Ok(())
}

fn validate_label_value(field: &str, val: &str) -> Result<(), JobError> {
    if val.is_empty() || val.chars().any(|c| c.is_control()) {
        return Err(JobError::InvalidRequest(format!("{field} must be non-empty without control chars")));
    }
    Ok(())
}

fn is_root_id_token(tok: &str) -> bool {
    if tok.eq_ignore_ascii_case("root") {
        return true;
    }
    if let Ok(n) = tok.parse::<i64>() {
        return n <= 0;
    }
    false
}

fn validate_non_root_user(job_name: &str, user: &str) -> Result<(), JobError> {
    if user.is_empty()
        || user.starts_with('-')
        || user.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(JobError::InvalidConfig(format!("job '{job_name}' has invalid user '{user}'")));
    }
    let parts: Vec<&str> = user.split(':').collect();
    if parts.len() > 2 || parts.iter().any(|p| p.is_empty()) {
        return Err(JobError::InvalidConfig(format!("job '{job_name}' has invalid user '{user}'")));
    }
    for tok in parts {
        if is_root_id_token(tok) {
            return Err(JobError::InvalidConfig(format!(
                "job '{job_name}' must not run as root uid/gid '{user}'"
            )));
        }
    }
    Ok(())
}

/// Docker volume names a run's creator may give for /repo: 2 to 128 of letters, digits, '_', '.'
/// or '-', starting with a letter or digit (a subset of Docker's own rule: no path, ':' or ',').
pub fn validate_repo_volume_name(name: &str) -> Result<(), JobError> {
    let ok = (2..=128).contains(&name.len())
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
    if ok {
        Ok(())
    } else {
        Err(JobError::InvalidConfig(format!(
            "repo volume name '{name}' is not allowed: use 2 to 128 letters, digits, '_', '.' or '-', starting with a letter or digit (no path, ':' or ',')"
        )))
    }
}

/// Refuse unless Docker already has the volume `name` (checked with `docker volume inspect`).
pub fn check_repo_volume(runner: &dyn DockerRunner, name: &str) -> Result<(), JobError> {
    validate_repo_volume_name(name)?;
    let args: Vec<String> = ["volume", "inspect", "--format", "{{.Name}}", name]
        .iter()
        .map(|s| s.to_string())
        .collect();
    match runner.run(&args, 15) {
        Ok(o) if o.exit_code == Some(0) => Ok(()),
        Ok(o) if String::from_utf8_lossy(&o.stderr).to_ascii_lowercase().contains("no such volume") => {
            Err(JobError::InvalidConfig(format!(
                "the run's repo volume '{name}' does not exist in Docker: create it (docker volume create {name}) and fill it with the repo before starting a job"
            )))
        }
        Ok(o) => Err(JobError::Docker(format_docker_failure("docker volume inspect", &o))),
        Err(e) => Err(JobError::Docker(e)),
    }
}

fn validate_repo_tmpfs_dir(job_name: &str, dir: &str) -> Result<(), JobError> {
    let bad = dir.is_empty()
        || dir.len() > 200
        || dir.starts_with('/')
        || dir.contains(['\\', ':', ','])
        || dir.chars().any(|c| c.is_whitespace() || c.is_control())
        || dir.split('/').any(|seg| seg.is_empty() || seg == "." || seg == "..");
    if bad {
        return Err(JobError::InvalidConfig(format!(
            "job '{job_name}' has invalid repo_tmpfs folder '{dir}': give a folder below /repo as a relative path, with no '..', '.', empty part, ':', ',', '\\' or space"
        )));
    }
    Ok(())
}

fn numeric_user_ids(user: &str) -> Option<(u32, u32)> {
    let (u, g) = user.split_once(':')?;
    let numeric = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !numeric(u) || !numeric(g) {
        return None;
    }
    Some((u.parse().ok()?, g.parse().ok()?))
}

// Comment (constraint): Docker cannot make a tmpfs mountpoint inside a read-only /repo, so each repo_tmpfs folder must already exist; with a bind the server can see the folder and says which one is missing before anything starts
fn check_repo_tmpfs_mountpoints(run: &Run, spec: &JobSpec) -> Result<(), JobError> {
    if spec.repo_tmpfs.is_empty() || !spec.mount_repo_ro || load_run_repo_volume(run)?.is_some() {
        return Ok(());
    }
    let Some(repo) = load_run_repo_dir(run)? else {
        return Ok(());
    };
    for d in &spec.repo_tmpfs {
        let folder = repo.join(d);
        if !folder.is_dir() {
            return Err(JobError::InvalidConfig(format!(
                "job '{}' puts a tmpfs on /repo/{d}, but the folder '{d}' is missing in the repo ({}): create it there, since /repo is read-only and Docker cannot make the mountpoint",
                spec.name,
                folder.display()
            )));
        }
    }
    Ok(())
}

fn repo_tmpfs_failure_note(run: &Run, spec: &JobSpec) -> Option<String> {
    if spec.repo_tmpfs.is_empty() || !spec.mount_repo_ro {
        return None;
    }
    let place = match load_run_repo_volume(run).ok().flatten() {
        Some(v) => format!("in the Docker volume '{v}'"),
        None => "in the repo folder".to_string(),
    };
    let folders: Vec<String> = spec.repo_tmpfs.iter().map(|d| format!("/repo/{d}")).collect();
    Some(format!(
        "note: job '{}' puts a tmpfs on {} below the read-only /repo; each folder must already exist {place}, so when Docker says it cannot make a mountpoint, create that folder there and start the job again",
        spec.name,
        folders.join(", ")
    ))
}

fn is_shell_binary(word: &str) -> bool {
    let base = word.rsplit(['/', '\\']).next().unwrap_or(word).to_ascii_lowercase();
    SHELL_NAMES.contains(&base.strip_suffix(".exe").unwrap_or(&base))
}

fn is_shell_command(command: &[String]) -> bool {
    if command.is_empty() {
        return false;
    }
    if is_shell_binary(&command[0]) {
        return true;
    }
    let base = command[0].rsplit(['/', '\\']).next().unwrap_or(&command[0]).to_ascii_lowercase();
    if base == "env" {
        for arg in &command[1..] {
            if arg.starts_with('-') || arg.contains('=') {
                continue;
            }
            return is_shell_binary(arg);
        }
    }
    false
}

fn is_docker_socket_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase().replace('\\', "/");
    lower.contains("docker.sock")
        || lower.contains("docker_engine")
        || lower.contains("podman.sock")
        || lower.contains("containerd.sock")
        || lower.contains("/var/run/docker")
        || lower.contains("/run/docker")
}

fn host_path_is_docker_socket(p: &Path) -> bool {
    if is_docker_socket_path(&p.to_string_lossy()) {
        return true;
    }
    if let Ok(target) = fs::read_link(p) {
        if is_docker_socket_path(&target.to_string_lossy()) {
            return true;
        }
        if target.is_relative() {
            if let Some(parent) = p.parent() {
                if is_docker_socket_path(&parent.join(&target).to_string_lossy()) {
                    return true;
                }
            }
        }
    }
    if let Some(resolved) = canonicalize_with_tail(p) {
        if is_docker_socket_path(&resolved.to_string_lossy()) {
            return true;
        }
    }
    false
}

fn validate_ro_mount(
    job_name: &str,
    m: &ReadOnlyMount,
    seen: &mut BTreeSet<String>,
) -> Result<(), JobError> {
    let host = clean_host_path(&m.host_path).ok_or_else(|| {
        JobError::InvalidConfig(format!("job '{job_name}' invalid ro host_path '{}'", m.host_path.display()))
    })?;
    if host.is_empty() || host.contains(',') {
        return Err(JobError::InvalidConfig(format!(
            "job '{job_name}' invalid ro host_path '{}'",
            m.host_path.display()
        )));
    }
    if host_path_is_docker_socket(&m.host_path) || is_docker_socket_path(&m.container_path) {
        return Err(JobError::InvalidConfig(format!(
            "job '{job_name}' may not mount a Docker or container runtime socket"
        )));
    }
    let cp = &m.container_path;
    if !cp.starts_with('/')
        || cp == "/"
        || cp == "/work"
        || cp.starts_with("/work/")
        || cp.contains(':')
        || cp.contains(',')
        || cp.chars().any(|c| c.is_control())
        || cp.split('/').any(|seg| seg == "..")
    {
        return Err(JobError::InvalidConfig(format!(
            "job '{job_name}' invalid ro container_path '{cp}'"
        )));
    }
    if !seen.insert(cp.clone()) {
        return Err(JobError::InvalidConfig(format!("job '{job_name}' duplicate ro target '{cp}'")));
    }
    Ok(())
}

fn strip_win_verbatim(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if s.len() >= 8
        && s.as_bytes()[..4] == *br"\\?\"
        && s.as_bytes()[4..8].eq_ignore_ascii_case(b"UNC\\")
    {
        PathBuf::from(format!(r"\\{}", &s[8..]))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        p.to_path_buf()
    }
}

fn clean_host_path(p: &Path) -> Option<String> {
    let cleaned = strip_win_verbatim(p);
    let s = cleaned.to_str()?;
    if s.chars().any(|c| c.is_control()) { None } else { Some(s.to_string()) }
}

fn canonicalize_with_tail(p: &Path) -> Option<PathBuf> {
    if let Ok(c) = fs::canonicalize(p) {
        return Some(strip_win_verbatim(&c));
    }
    let mut tail = Vec::new();
    let mut cur = p;
    loop {
        tail.push(cur.file_name()?.to_os_string());
        cur = cur.parent()?;
        if let Ok(base) = fs::canonicalize(cur) {
            let mut base = strip_win_verbatim(&base);
            for seg in tail.into_iter().rev() {
                base.push(seg);
            }
            return Some(base);
        }
    }
}

fn host_to_container_work_path(run_root: &Path, resolved: &Path) -> Result<String, String> {
    let root_clean = strip_win_verbatim(run_root);
    let res_clean = strip_win_verbatim(resolved);
    let rel = if let Ok(r) = res_clean.strip_prefix(&root_clean) {
        r.to_path_buf()
    } else {
        let canon_root = fs::canonicalize(&root_clean).map(|p| strip_win_verbatim(&p)).unwrap_or(root_clean);
        let canon_res = canonicalize_with_tail(&res_clean).unwrap_or(res_clean);
        canon_res
            .strip_prefix(&canon_root)
            .map(|r| r.to_path_buf())
            .map_err(|_| "resolved path is outside run.root".to_string())?
    };
    let mut parts = Vec::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_str().ok_or_else(|| "path contains non-UTF-8".to_string())?;
                if s.chars().any(|c| c.is_control()) {
                    return Err("path contains control characters".to_string());
                }
                parts.push(s.to_string());
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err("path escapes run.root".to_string());
            }
        }
    }
    if parts.is_empty() { Ok("/work".to_string()) } else { Ok(format!("/work/{}", parts.join("/"))) }
}

fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(((data.len() + 9 + 63) / 64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while padded.len() % 64 != 56 { padded.push(0); }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            let j = i * 4;
            w[i] = u32::from_be_bytes([chunk[j], chunk[j + 1], chunk[j + 2], chunk[j + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g; g = f; f = e; e = d.wrapping_add(t1);
            d = c; c = b; b = a; a = t1.wrapping_add(t2);
        }
        state[0] = state[0].wrapping_add(a); state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c); state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e); state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g); state[7] = state[7].wrapping_add(h);
    }
    let mut out = String::with_capacity(64);
    for word in state {
        let _ = fmt::Write::write_fmt(&mut out, format_args!("{word:08x}"));
    }
    out
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn slice_utf8_chunk_never_splits_multibyte_chars() {
        let s = "hello\u{2603}world";
        let bytes = s.as_bytes();
        let (c1, n1) = slice_utf8_chunk(bytes, 0, 6);
        assert_eq!((c1.as_str(), n1), ("hello", 5));
        let (c2, n2) = slice_utf8_chunk(bytes, n1, 4);
        assert_eq!((c2.as_str(), n2), ("\u{2603}w", 9));
        let (c3, n3) = slice_utf8_chunk(bytes, n2, 100);
        assert_eq!((c3.as_str(), n3), ("orld", bytes.len()));
    }
}
