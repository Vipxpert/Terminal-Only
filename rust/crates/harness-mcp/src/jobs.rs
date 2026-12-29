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
pub const DEFAULT_MAX_RUNNING_JOBS: usize = 4;
pub const DEFAULT_OUTPUT_CHUNK_BYTES: usize = 32_768;
pub const MAX_OUTPUT_CHUNK_BYTES: usize = 40_000;
pub const NETWORK_ALLOWED_JOB: &str = "repo_install";

pub const LABEL_MANAGED: &str = "harness.mcp";
pub const LABEL_RUN_ID: &str = "harness.mcp.run_id";
pub const LABEL_JOB_ID: &str = "harness.mcp.job_id";
pub const LABEL_JOB_NAME: &str = "harness.mcp.job_name";
pub const LABEL_REQUEST_ID: &str = "harness.mcp.request_id";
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

fn default_non_root_user() -> Option<String> {
    Some(DEFAULT_CONTAINER_USER.to_string())
}

fn default_max_running_jobs() -> usize {
    DEFAULT_MAX_RUNNING_JOBS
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

/// Definition of one allowed job, loaded when the server starts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobSpec {
    pub name: String,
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
}

/// Server-startup catalog of allowed jobs and per-run concurrency cap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobCatalog {
    pub jobs: Vec<JobSpec>,
    #[serde(default = "default_max_running_jobs")]
    pub max_running_jobs: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobStartRequest {
    pub request_id: String,
    pub job: String,
    #[serde(default)]
    pub paths: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobStatusRequest {
    pub job_id: String,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub max_bytes: Option<usize>,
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
    pub timeout_secs: u64,
    pub error: Option<String>,
    pub output: String,
    pub stdout: String,
    pub stderr: String,
    pub next_cursor: String,
    pub has_more: bool,
    pub total_bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum JobError {
    InvalidConfig(String),
    UnknownJob(String),
    InvalidRequest(String),
    UnknownPathParam { job: String, param: String },
    MissingPathParam { job: String, param: String },
    InvalidPath { param: String, detail: String },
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
        let h_out = std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(ref mut r) = so {
                let _ = r.read_to_end(&mut buf);
            }
            buf
        });
        let h_err = std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(ref mut r) = se {
                let _ = r.read_to_end(&mut buf);
            }
            buf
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
        let jobs = vec![
            JobSpec {
                name: "fingerprint".to_string(),
                image: image.clone(),
                command: vec!["node".to_string(), "/tools/fingerprint.mjs".to_string()],
                limits: JobLimits {
                    memory_mb: 512,
                    cpus: 1.0,
                    pids_limit: 128,
                    timeout_secs: 20,
                },
                network: false,
                read_only_mounts: tools_mount.clone(),
                path_params: vec![PathParam {
                    name: "reference_page".to_string(),
                    flag: None,
                    required: true,
                    must_exist: true,
                }],
                user: default_non_root_user(),
                allow_image_default_user: false,
                env: BTreeMap::new(),
            },
            JobSpec {
                name: "analyze_reference".to_string(),
                image: image.clone(),
                command: vec![
                    "node".to_string(),
                    "/tools/analyze_reference.mjs".to_string(),
                ],
                limits: JobLimits {
                    memory_mb: 2048,
                    cpus: 2.0,
                    pids_limit: 256,
                    timeout_secs: 60,
                },
                network: false,
                read_only_mounts: tools_mount.clone(),
                path_params: vec![
                    PathParam {
                        name: "reference_page".to_string(),
                        flag: None,
                        required: true,
                        must_exist: true,
                    },
                    PathParam {
                        name: "output_dir".to_string(),
                        flag: None,
                        required: true,
                        must_exist: false,
                    },
                ],
                user: default_non_root_user(),
                allow_image_default_user: false,
                env: BTreeMap::new(),
            },
            JobSpec {
                name: "repo_build".to_string(),
                image: image.clone(),
                command: vec!["npm".to_string(), "run".to_string(), "build".to_string()],
                limits: JobLimits {
                    memory_mb: 2048,
                    cpus: 2.0,
                    pids_limit: 256,
                    timeout_secs: 300,
                },
                network: false,
                read_only_mounts: tools_mount.clone(),
                path_params: vec![],
                user: default_non_root_user(),
                allow_image_default_user: false,
                env: BTreeMap::new(),
            },
            JobSpec {
                name: "repo_install".to_string(),
                image: image.clone(),
                command: vec!["npm".to_string(), "ci".to_string()],
                limits: JobLimits {
                    memory_mb: 2048,
                    cpus: 2.0,
                    pids_limit: 256,
                    timeout_secs: 600,
                },
                network: true,
                read_only_mounts: tools_mount.clone(),
                path_params: vec![],
                user: default_non_root_user(),
                allow_image_default_user: false,
                env: BTreeMap::new(),
            },
            JobSpec {
                name: "qa_browser".to_string(),
                image: image.clone(),
                command: vec!["node".to_string(), "/tools/qa_browser.mjs".to_string()],
                limits: JobLimits {
                    memory_mb: 2048,
                    cpus: 2.0,
                    pids_limit: 256,
                    timeout_secs: 60,
                },
                network: false,
                read_only_mounts: tools_mount.clone(),
                path_params: vec![PathParam {
                    name: "page".to_string(),
                    flag: None,
                    required: true,
                    must_exist: true,
                }],
                user: default_non_root_user(),
                allow_image_default_user: false,
                env: BTreeMap::new(),
            },
            JobSpec {
                name: "package_networks".to_string(),
                image,
                command: vec![
                    "node".to_string(),
                    "/tools/package_networks.mjs".to_string(),
                ],
                limits: JobLimits {
                    memory_mb: 512,
                    cpus: 1.0,
                    pids_limit: 128,
                    timeout_secs: 30,
                },
                network: false,
                read_only_mounts: tools_mount,
                path_params: vec![],
                user: default_non_root_user(),
                allow_image_default_user: false,
                env: BTreeMap::new(),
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
    spec.validate()?;
    validate_label_value("run.id", &run.id)?;
    validate_label_value("job_id", job_id)?;
    validate_request_id(request_id)?;
    validate_container_name(container_name)?;

    let clean_root = clean_host_path(&run.root).ok_or_else(|| {
        JobError::InvalidConfig("run.root is not valid UTF-8 or contains control characters".into())
    })?;
    if is_docker_socket_path(&clean_root) {
        return Err(JobError::InvalidConfig(
            "run.root may not reference a container runtime socket".into(),
        ));
    }

    let resolved_paths = resolve_job_paths(run, spec, req_paths)?;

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
        format!("{LABEL_REQUEST_ID}={request_id}"),
        "--label".to_string(),
        format!("{LABEL_TIMEOUT_SECS}={}", spec.limits.timeout_secs),
        "--label".to_string(),
        format!("{LABEL_DEADLINE_UNIX_SECS}={deadline_unix_secs}"),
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

    args.push("-v".to_string());
    args.push(format!("{clean_root}:/work"));

    for m in &spec.read_only_mounts {
        let host = clean_host_path(&m.host_path).ok_or_else(|| {
            JobError::InvalidConfig(format!(
                "job '{}' read-only mount '{}' is not valid UTF-8",
                spec.name,
                m.host_path.display()
            ))
        })?;
        args.push("-v".to_string());
        args.push(format!("{host}:{}:ro", m.container_path));
    }

    args.push("-w".to_string());
    args.push("/work".to_string());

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
    let fingerprint = request_fingerprint(&req.job, &req.paths);
    let job_id = derive_job_id(&run.id, &req.request_id);
    let container_name = derive_container_name(&run.id, &job_id);

    if let Some(existing) = load_record(run, &job_id)? {
        if existing.request_fingerprint == fingerprint {
            return Ok(JobStartResponse {
                job: existing,
                deduplicated: true,
            });
        }
        return Err(JobError::IdempotencyConflict {
            request_id: req.request_id.clone(),
        });
    }

    if let Some(res) = load_reservation(run, &req.request_id)? {
        if res.request_fingerprint != fingerprint {
            return Err(JobError::IdempotencyConflict {
                request_id: req.request_id.clone(),
            });
        }
        if let Some(recovered) = try_recover_reserved(run, &res, runner, now_secs)? {
            return Ok(JobStartResponse {
                job: recovered,
                deduplicated: true,
            });
        }
        let _ = remove_reservation(run, &req.request_id);
    }

    catalog.validate()?;
    let spec = catalog
        .get(&req.job)
        .ok_or_else(|| JobError::UnknownJob(req.job.clone()))?;
    let deadline_unix_secs = now_secs.saturating_add(spec.limits.timeout_secs);
    let args = build_docker_run_args(
        run,
        spec,
        &container_name,
        &job_id,
        &req.request_id,
        deadline_unix_secs,
        &req.paths,
    )?;

    let existing_records = load_all_records(run)?;
    let mut running_count = 0usize;
    for rec in existing_records {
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
        return Err(JobError::TooManyRunningJobs {
            limit: catalog.max_running_jobs,
        });
    }

    let reservation = RequestReservation {
        request_id: req.request_id.clone(),
        request_fingerprint: fingerprint.clone(),
        job_id: job_id.clone(),
        job_name: spec.name.clone(),
        container_name: container_name.clone(),
        started_at_unix_secs: now_secs,
        timeout_secs: spec.limits.timeout_secs,
        deadline_unix_secs,
    };
    if !try_create_reservation(run, &reservation)? {
        if let Some(existing) = load_record(run, &job_id)? {
            if existing.request_fingerprint == fingerprint {
                return Ok(JobStartResponse {
                    job: existing,
                    deduplicated: true,
                });
            }
            return Err(JobError::IdempotencyConflict {
                request_id: req.request_id.clone(),
            });
        }
        if let Some(res) = load_reservation(run, &req.request_id)? {
            if res.request_fingerprint != fingerprint {
                return Err(JobError::IdempotencyConflict {
                    request_id: req.request_id.clone(),
                });
            }
            if let Some(recovered) = try_recover_reserved(run, &res, runner, now_secs)? {
                return Ok(JobStartResponse {
                    job: recovered,
                    deduplicated: true,
                });
            }
        }
        return Err(JobError::InvalidRequest(format!(
            "request_id '{}' is already starting",
            req.request_id
        )));
    }

    let out = match runner.run(&args, 30) {
        Ok(o) if o.exit_code == Some(0) => o,
        Ok(o) => {
            let _ = remove_reservation(run, &req.request_id);
            return Err(JobError::Docker(format_docker_failure("docker run", &o)));
        }
        Err(e) => {
            let _ = remove_reservation(run, &req.request_id);
            return Err(JobError::Docker(e));
        }
    };

    let cid_str = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let container_id = if cid_str.is_empty() {
        None
    } else {
        Some(cid_str)
    };

    let record = JobRecord {
        job_id,
        run_id: run.id.clone(),
        request_id: req.request_id.clone(),
        request_fingerprint: fingerprint,
        job_name: spec.name.clone(),
        container_name,
        container_id,
        state: JobState::Running,
        exit_code: None,
        started_at_unix_secs: now_secs,
        finished_at_unix_secs: None,
        timeout_secs: spec.limits.timeout_secs,
        deadline_unix_secs,
        error: None,
    };
    save_record(run, &record)?;

    Ok(JobStartResponse {
        job: record,
        deduplicated: false,
    })
}

/// Poll the state of a job and read output from `cursor`.
pub fn job_status(run: &Run, req: &JobStatusRequest) -> Result<JobStatus, JobError> {
    job_status_with(run, req, &SystemDocker, now_unix_secs())
}

/// Poll job status using an explicit `DockerRunner` and clock.
pub fn job_status_with(
    run: &Run,
    req: &JobStatusRequest,
    runner: &dyn DockerRunner,
    now_secs: u64,
) -> Result<JobStatus, JobError> {
    validate_job_id(&req.job_id)?;
    let rec = load_record(run, &req.job_id)?.ok_or_else(|| JobError::NotFound {
        job_id: req.job_id.clone(),
    })?;
    let rec = reconcile_record(run, rec, runner, now_secs)?;
    let (stdout_all, stderr_all) = read_job_logs(run, &rec, runner)?;
    build_status_response(
        &rec,
        &stdout_all,
        &stderr_all,
        req.cursor.as_deref(),
        req.max_bytes,
    )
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
    let mut rec = load_record(run, &req.job_id)?.ok_or_else(|| JobError::NotFound {
        job_id: req.job_id.clone(),
    })?;

    if !rec.state.is_terminal() {
        match inspect_container(runner, &rec.container_name)? {
            ContainerInspect::Running { id } => {
                if rec.container_id.is_none() && !id.is_empty() {
                    rec.container_id = Some(id);
                }
                stop_and_kill_container(runner, &rec.container_name)?;
                let _ = snapshot_container_logs(run, &rec.job_id, &rec.container_name, runner);
                let _ = remove_container(runner, &rec.container_name);
                rec.state = JobState::Stopped;
                rec.finished_at_unix_secs = Some(now_secs);
                save_record(run, &rec)?;
            }
            ContainerInspect::Exited { id, exit_code } => {
                if rec.container_id.is_none() && !id.is_empty() {
                    rec.container_id = Some(id);
                }
                let _ = snapshot_container_logs(run, &rec.job_id, &rec.container_name, runner);
                let _ = remove_container(runner, &rec.container_name);
                rec.exit_code = Some(exit_code);
                rec.state = if exit_code == 0 {
                    JobState::Succeeded
                } else {
                    JobState::Failed
                };
                rec.finished_at_unix_secs = Some(now_secs);
                save_record(run, &rec)?;
            }
            ContainerInspect::Missing => {
                rec.state = JobState::Stopped;
                rec.finished_at_unix_secs = Some(now_secs);
                save_record(run, &rec)?;
            }
        }
    }

    let (stdout_all, stderr_all) = read_job_logs(run, &rec, runner)?;
    build_status_response(
        &rec,
        &stdout_all,
        &stderr_all,
        req.cursor.as_deref(),
        req.max_bytes,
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
    let discovered = discover_run_containers(run, runner)?;
    for d in discovered {
        if validate_job_id(&d.job_id).is_err() {
            continue;
        }
        if load_record(run, &d.job_id)?.is_some() {
            continue;
        }
        let fingerprint = load_reservation(run, &d.request_id)?
            .map(|r| r.request_fingerprint)
            .unwrap_or_else(|| request_fingerprint(&d.job_name, &BTreeMap::new()));
        let started_at = d.deadline_unix_secs.saturating_sub(d.timeout_secs);
        let rec = JobRecord {
            job_id: d.job_id,
            run_id: run.id.clone(),
            request_id: d.request_id,
            request_fingerprint: fingerprint,
            job_name: d.job_name,
            container_name: d.container_name,
            container_id: if d.container_id.is_empty() {
                None
            } else {
                Some(d.container_id)
            },
            state: JobState::Running,
            exit_code: None,
            started_at_unix_secs: started_at,
            finished_at_unix_secs: None,
            timeout_secs: d.timeout_secs,
            deadline_unix_secs: d.deadline_unix_secs,
            error: None,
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
    let records = load_all_records(run)?;
    let mut expired = Vec::new();
    for rec in records {
        if !rec.state.is_terminal() && now_secs >= rec.deadline_unix_secs {
            let updated = reconcile_record(run, rec, runner, now_secs)?;
            expired.push(updated);
        }
    }
    Ok(expired)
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
    timeout_secs: u64,
    deadline_unix_secs: u64,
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
    serde_json::to_string(&(job, paths)).unwrap_or_default()
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), JobError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().subsec_nanos();
    let tmp = path.with_extension(format!("tmp.{}.{nanos}", std::process::id()));
    {
        let mut f = OpenOptions::new().write(true).create(true).truncate(true).open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(JobError::Io(e.to_string()));
    }
    Ok(())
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
            };
            save_record(run, &rec)?;
            Ok(Some(reconcile_record(run, rec, runner, now_secs)?))
        }
    }
}

fn reconcile_record(
    run: &Run,
    mut rec: JobRecord,
    runner: &dyn DockerRunner,
    now_secs: u64,
) -> Result<JobRecord, JobError> {
    if rec.state.is_terminal() {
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
                let _ = snapshot_container_logs(run, &rec.job_id, &rec.container_name, runner);
                let _ = remove_container(runner, &rec.container_name);
                rec.state = JobState::TimedOut;
                rec.finished_at_unix_secs = Some(now_secs);
                rec.error = Some(format!("job exceeded time limit of {}s", rec.timeout_secs));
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
            let _ = snapshot_container_logs(run, &rec.job_id, &rec.container_name, runner);
            let _ = remove_container(runner, &rec.container_name);
            rec.exit_code = Some(exit_code);
            rec.state = if exit_code == 0 { JobState::Succeeded } else { JobState::Failed };
            rec.finished_at_unix_secs = Some(now_secs);
            save_record(run, &rec)?;
        }
        ContainerInspect::Missing => {
            rec.state = JobState::Lost;
            rec.finished_at_unix_secs = Some(now_secs);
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
        "{{{{.ID}}}}|{{{{.Names}}}}|{{{{.Label \"{LABEL_JOB_ID}\"}}}}|{{{{.Label \"{LABEL_JOB_NAME}\"}}}}|{{{{.Label \"{LABEL_REQUEST_ID}\"}}}}|{{{{.Label \"{LABEL_TIMEOUT_SECS}\"}}}}|{{{{.Label \"{LABEL_DEADLINE_UNIX_SECS}\"}}}}"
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
        let cols: Vec<&str> = line.trim().splitn(7, '|').collect();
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

fn snapshot_container_logs(
    run: &Run,
    job_id: &str,
    container_name: &str,
    runner: &dyn DockerRunner,
) -> Result<(), JobError> {
    let args = vec!["logs".to_string(), container_name.to_string()];
    let out = runner.run(&args, 30).map_err(JobError::Docker)?;
    if out.exit_code != Some(0) {
        return Err(JobError::Docker(format_docker_failure("docker logs", &out)));
    }
    let (stdout_path, stderr_path) = log_paths(run, job_id);
    atomic_write(&stdout_path, &out.stdout)?;
    atomic_write(&stderr_path, &out.stderr)?;
    Ok(())
}

fn read_job_logs(
    run: &Run,
    rec: &JobRecord,
    runner: &dyn DockerRunner,
) -> Result<(Vec<u8>, Vec<u8>), JobError> {
    if rec.state.is_terminal() {
        let (stdout_path, stderr_path) = log_paths(run, &rec.job_id);
        let stdout = match fs::read(&stdout_path) {
            Ok(b) => b,
            Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(JobError::Io(e.to_string())),
        };
        let stderr = match fs::read(&stderr_path) {
            Ok(b) => b,
            Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(JobError::Io(e.to_string())),
        };
        return Ok((stdout, stderr));
    }
    let args = vec!["logs".to_string(), rec.container_name.clone()];
    let out = runner.run(&args, 30).map_err(JobError::Docker)?;
    if out.exit_code != Some(0) {
        return Err(JobError::Docker(format_docker_failure("docker logs", &out)));
    }
    Ok((out.stdout, out.stderr))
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
    cursor: Option<&str>,
    max_bytes: Option<usize>,
) -> Result<JobStatus, JobError> {
    let (s0, e0) = parse_cursor(cursor)?;
    let budget = max_bytes.unwrap_or(DEFAULT_OUTPUT_CHUNK_BYTES).clamp(1, MAX_OUTPUT_CHUNK_BYTES);
    let (stdout, s1) = slice_utf8_chunk(stdout_all, s0, budget);
    let rem = budget.saturating_sub(s1.saturating_sub(s0.min(stdout_all.len())));
    let (stderr, e1) = slice_utf8_chunk(stderr_all, e0, rem);
    let mut output = String::with_capacity(stdout.len() + stderr.len());
    output.push_str(&stdout);
    output.push_str(&stderr);
    Ok(JobStatus {
        job_id: rec.job_id.clone(),
        job_name: rec.job_name.clone(),
        request_id: rec.request_id.clone(),
        state: rec.state,
        exit_code: rec.exit_code,
        started_at_unix_secs: rec.started_at_unix_secs,
        finished_at_unix_secs: rec.finished_at_unix_secs,
        timeout_secs: rec.timeout_secs,
        error: rec.error.clone(),
        output,
        stdout,
        stderr,
        next_cursor: format!("{s1}:{e1}"),
        has_more: s1 < stdout_all.len() || e1 < stderr_all.len(),
        total_bytes: stdout_all.len().saturating_add(stderr_all.len()),
    })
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
    if request_id.is_empty() || request_id.len() > 128 || request_id.chars().any(|c| c.is_control()) {
        return Err(JobError::InvalidRequest("request_id must be 1..=128 non-control chars".into()));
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

fn validate_non_root_user(job_name: &str, user: &str) -> Result<(), JobError> {
    if user.is_empty()
        || user.starts_with('-')
        || user.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(JobError::InvalidConfig(format!("job '{job_name}' has invalid user '{user}'")));
    }
    let uid_part = user.split(':').next().unwrap_or("");
    if uid_part == "0" || uid_part.eq_ignore_ascii_case("root") {
        return Err(JobError::InvalidConfig(format!(
            "job '{job_name}' must not run as root user '{user}'"
        )));
    }
    Ok(())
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

fn validate_ro_mount(
    job_name: &str,
    m: &ReadOnlyMount,
    seen: &mut BTreeSet<String>,
) -> Result<(), JobError> {
    let host = clean_host_path(&m.host_path).ok_or_else(|| {
        JobError::InvalidConfig(format!("job '{job_name}' invalid ro host_path '{}'", m.host_path.display()))
    })?;
    if host.is_empty() {
        return Err(JobError::InvalidConfig(format!("job '{job_name}' empty ro host_path")));
    }
    if is_docker_socket_path(&host) || is_docker_socket_path(&m.container_path) {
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
    if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{unc}"))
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
