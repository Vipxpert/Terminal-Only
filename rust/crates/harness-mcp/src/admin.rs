// /llm_harness/rust/crates/harness-mcp/src/admin.rs
//! Server-local run and token administration (`--mcp-run create|withdraw|end`).
//!
//! Tokens are 32 random bytes from the OS CSPRNG, returned once at creation and
//! never persisted in plaintext. Only the lowercase hex SHA-256 hash is stored
//! in `run.state/token.json`, outside the worker's reachable `run.root`.
//! Holds no global or process-wide state.

use crate::run::{Run, RunConfig};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const TOKEN_RECORD_FILE: &str = "token.json";
pub const DEFAULT_TTL_SECS: u64 = 8 * 3600;
const TOKEN_RANDOM_BYTES: usize = 32;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Server-owned token and lifecycle record stored at `run.state/token.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRecord {
    pub run_id: String,
    pub root: PathBuf,
    pub state: PathBuf,
    /// Lowercase hex SHA-256 of the bearer token string; `None` once withdrawn/ended.
    pub token_sha256: Option<String>,
    pub created_at: u64,
    pub expires_at: u64,
    pub revoked: bool,
    pub ended: bool,
    #[serde(default)]
    pub base_html_sha256: Option<String>,
}

/// Parameters for creating a new isolated worker run.
#[derive(Debug, Clone, Default)]
pub struct CreateRunOptions {
    pub run_id: Option<String>,
    pub root: Option<PathBuf>,
    pub ttl_secs: Option<u64>,
    pub goal: Option<String>,
    pub from_page: Option<PathBuf>,
    pub page_sha256: Option<String>,
    pub edit_scope: Option<String>,
    pub adjustment_prompt: Option<String>,
    pub layers_dir: Option<PathBuf>,
    pub stack: Option<String>,
    pub repo: bool,
    pub repo_dir: Option<PathBuf>,
    pub repo_volume: Option<String>,
    pub jobs_catalog: Option<PathBuf>,
    pub checks: BTreeMap<String, Vec<String>>,
}

/// Result of creating a run. `token` is returned once and never stored on disk.
#[derive(Clone)]
pub struct CreatedRun {
    pub run: Run,
    pub token: String,
    pub expires_at: u64,
    pub base_html_sha256: Option<String>,
}

// Comment (constraint): written by hand so that a log line or a failed assertion never prints the token
impl std::fmt::Debug for CreatedRun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CreatedRun")
            .field("run", &self.run)
            .field("token", &"<hidden>")
            .field("expires_at", &self.expires_at)
            .field("base_html_sha256", &self.base_html_sha256)
            .finish()
    }
}

/// Authentication failure (kept opaque so HTTP callers get no hint of what exists).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthError {
    Missing,
    Invalid,
}

/// Filesystem-backed run registry rooted at a server-owned directory (`--state <dir>`).
///
/// Multiple stores and multiple runs operate side by side with zero global state.
#[derive(Debug, Clone)]
pub struct RunStore {
    state_dir: PathBuf,
}

impl RunStore {
    pub fn new(state_dir: impl Into<PathBuf>) -> Self {
        Self {
            state_dir: state_dir.into(),
        }
    }

    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }

    /// Create a new run, optionally copying and SHA-256-verifying `workspace/base.html`
    /// BEFORE any token is generated or stored.
    pub fn create_run(&self, opts: CreateRunOptions) -> Result<CreatedRun, String> {
        self.create_run_at(opts, unix_now())
    }

    /// Deterministic-clock variant of [`RunStore::create_run`].
    pub fn create_run_at(
        &self,
        opts: CreateRunOptions,
        now_unix: u64,
    ) -> Result<CreatedRun, String> {
        if let Some(scope) = opts.edit_scope.as_deref() {
            if scope != "level_data_only" && scope != "full_html" {
                return Err(format!(
                    "invalid edit_scope '{scope}' (expected 'level_data_only' or 'full_html')"
                ));
            }
        }
        if opts.page_sha256.is_some() && opts.from_page.is_none() {
            return Err("--page-sha256 requires --from-page".to_string());
        }

        let run_id = match opts.run_id {
            Some(id) => {
                validate_run_id(&id)?;
                id
            }
            None => generate_run_id()?,
        };

        fs::create_dir_all(&self.state_dir).map_err(|e| {
            format!(
                "cannot create runs state dir '{}': {e}",
                self.state_dir.display()
            )
        })?;

        let run_dir = self.state_dir.join(&run_id);
        if run_dir.exists() {
            return Err(format!("run '{run_id}' already exists"));
        }

        let state = run_dir.join("state");
        let root_created_by_us = opts.root.is_none();
        let root = opts.root.unwrap_or_else(|| run_dir.join("workspace"));

        let res = (|| -> Result<CreatedRun, String> {
            fs::create_dir_all(&state)
                .map_err(|e| format!("cannot create run state '{}': {e}", state.display()))?;
            fs::create_dir_all(&root)
                .map_err(|e| format!("cannot create run workspace '{}': {e}", root.display()))?;

            let canon_state = fs::canonicalize(&state).map_err(|e| {
                format!("cannot canonicalize run state '{}': {e}", state.display())
            })?;
            let canon_root = fs::canonicalize(&root).map_err(|e| {
                format!("cannot canonicalize run root '{}': {e}", root.display())
            })?;
            if canon_root.starts_with(&canon_state) || canon_state.starts_with(&canon_root) {
                return Err(
                    "run root and run state must not overlap (state must sit outside worker reach)"
                        .to_string(),
                );
            }

            let run = Run {
                id: run_id.clone(),
                root: canon_root,
                state: canon_state,
            };

            // Comment (invariant): copy workspace/base.html and verify its SHA-256 BEFORE
            // generating or persisting any bearer token (spec 3.6 + PM-626).
            let base_html_sha256 = if let Some(src_page) = opts.from_page.as_deref() {
                let bytes = fs::read(src_page).map_err(|e| {
                    format!("cannot read parent page '{}': {e}", src_page.display())
                })?;
                let actual = sha256_hex(&bytes);
                if let Some(expected_raw) = opts.page_sha256.as_deref() {
                    let expected = expected_raw.trim().to_ascii_lowercase();
                    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err(format!(
                            "invalid --page-sha256 (expected 64 hex chars): '{expected_raw}'"
                        ));
                    }
                    if !ct_eq(actual.as_bytes(), expected.as_bytes()) {
                        return Err(format!(
                            "base.html SHA-256 mismatch: expected {expected}, got {actual}"
                        ));
                    }
                }
                run.write_file("base.html", &bytes)?;
                let verified = run
                    .read_file("base.html")?
                    .ok_or_else(|| "workspace/base.html missing after copy".to_string())?;
                let verified_sha = sha256_hex(&verified);
                if !ct_eq(verified_sha.as_bytes(), actual.as_bytes()) {
                    return Err("workspace/base.html verification after copy failed".to_string());
                }
                Some(actual)
            } else {
                None
            };

            let (repo_dir, repo_flag) = if let Some(ref rd) = opts.repo_dir {
                let canon_repo = fs::canonicalize(rd).map_err(|e| {
                    format!("cannot canonicalize --repo-dir '{}': {e}", rd.display())
                })?;
                if !canon_repo.is_dir() {
                    return Err(format!(
                        "--repo-dir is not a directory: '{}'",
                        canon_repo.display()
                    ));
                }
                // Comment (invariant): canonicalize run.state too so Windows \\?\ prefixes and symlinked temp dirs compare equal to canon_repo.
                let canon_state = fs::canonicalize(&run.state).unwrap_or_else(|_| run.state.clone());
                if canon_repo.starts_with(&canon_state) || canon_state.starts_with(&canon_repo) {
                    return Err(
                        "repo_dir and run state must not overlap (state must sit outside container reach)"
                            .to_string(),
                    );
                }
                (Some(canon_repo), true)
            } else {
                (None, opts.repo)
            };

            // Comment (constraint): the volume is only for jobs; the chat's reading tools read repo_dir, so a volume comes with --repo-dir
            if let Some(ref vol) = opts.repo_volume {
                if repo_dir.is_none() {
                    return Err(
                        "--repo-volume needs --repo-dir: the chat's reading tools read the repo from that folder"
                            .to_string(),
                    );
                }
                crate::jobs::check_repo_volume(&crate::jobs::SystemDocker, vol)
                    .map_err(|e| format!("--repo-volume: {e}"))?;
            }

            let cfg = RunConfig {
                goal: opts.goal,
                edit_scope: opts.edit_scope,
                adjustment_prompt: opts.adjustment_prompt,
                layers_dir: opts.layers_dir,
                stack: opts.stack,
                repo: repo_flag,
                repo_dir,
                repo_volume: opts.repo_volume,
                checks: opts.checks,
            };
            cfg.save(&run)?;

            if let Some(ref cat_path) = opts.jobs_catalog {
                let catalog = crate::jobs::JobCatalog::from_file(cat_path).map_err(|e| {
                    format!("invalid --jobs-catalog '{}': {e}", cat_path.display())
                })?;
                crate::jobs::save_run_catalog(&run, &catalog)
                    .map_err(|e| format!("cannot save run jobs catalog: {e}"))?;
            }

            let mut raw_token = [0u8; TOKEN_RANDOM_BYTES];
            fill_random_bytes(&mut raw_token)?;
            let token = encode_hex(&raw_token);
            let token_sha256 = sha256_hex(token.as_bytes());
            let ttl = opts.ttl_secs.unwrap_or(DEFAULT_TTL_SECS);
            let expires_at = now_unix.saturating_add(ttl);

            let record = RunRecord {
                run_id: run.id.clone(),
                root: run.root.clone(),
                state: run.state.clone(),
                token_sha256: Some(token_sha256),
                created_at: now_unix,
                expires_at,
                revoked: false,
                ended: false,
                base_html_sha256: base_html_sha256.clone(),
            };
            write_record_atomic(&run.state, &record)?;

            Ok(CreatedRun {
                run,
                token,
                expires_at,
                base_html_sha256,
            })
        })();

        if res.is_err() {
            let _ = fs::remove_dir_all(&run_dir);
            if root_created_by_us {
                let _ = fs::remove_dir_all(&root);
            }
        }
        res
    }

    /// Immediately withdraw a run's bearer token (wipes hash and sets `revoked = true`).
    pub fn withdraw_run(&self, run_id: &str) -> Result<RunRecord, String> {
        validate_run_id(run_id)?;
        let state = self.state_dir.join(run_id).join("state");
        let mut rec = load_record(&state)?;
        rec.revoked = true;
        rec.token_sha256 = None;
        write_record_atomic(&state, &rec)?;
        Ok(rec)
    }

    /// End a run and immediately withdraw its bearer token.
    pub fn end_run(&self, run_id: &str) -> Result<RunRecord, String> {
        validate_run_id(run_id)?;
        let state = self.state_dir.join(run_id).join("state");
        let mut rec = load_record(&state)?;
        rec.revoked = true;
        rec.ended = true;
        rec.token_sha256 = None;
        write_record_atomic(&state, &rec)?;
        Ok(rec)
    }

    /// Resolve a bearer token to its active [`Run`] (checks hash, withdrawal, and expiry).
    pub fn authenticate(&self, bearer_token: &str) -> Result<Run, AuthError> {
        self.authenticate_at(bearer_token, unix_now())
    }

    /// Deterministic-clock variant of [`RunStore::authenticate`].
    pub fn authenticate_at(&self, bearer_token: &str, now_unix: u64) -> Result<Run, AuthError> {
        if bearer_token.is_empty() {
            return Err(AuthError::Missing);
        }
        let candidate_hash = sha256_hex(bearer_token.as_bytes());
        let entries = match fs::read_dir(&self.state_dir) {
            Ok(e) => e,
            Err(_) => return Err(AuthError::Invalid),
        };

        let mut matched: Option<RunRecord> = None;
        for entry in entries.flatten() {
            let state_dir = entry.path().join("state");
            let Ok(rec) = load_record(&state_dir) else {
                continue;
            };
            if let Some(stored_hash) = rec.token_sha256.as_deref() {
                if ct_eq(stored_hash.as_bytes(), candidate_hash.as_bytes()) {
                    matched = Some(rec);
                }
            }
        }

        let Some(rec) = matched else {
            return Err(AuthError::Invalid);
        };
        if rec.revoked || rec.ended || now_unix >= rec.expires_at {
            return Err(AuthError::Invalid);
        }
        Ok(Run {
            id: rec.run_id,
            root: rec.root,
            state: rec.state,
        })
    }

    /// List all non-ended runs in this store (used by background job sweeping).
    pub fn list_active_runs(&self) -> Result<Vec<Run>, String> {
        self.list_runs(false)
    }

    /// List the ended runs, whose leftover jobs the sweeper stops.
    pub fn list_ended_runs(&self) -> Result<Vec<Run>, String> {
        self.list_runs(true)
    }

    fn list_runs(&self, ended: bool) -> Result<Vec<Run>, String> {
        let entries = match fs::read_dir(&self.state_dir) {
            Ok(e) => e,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => {
                return Err(format!(
                    "cannot list runs state dir '{}': {e}",
                    self.state_dir.display()
                ))
            }
        };
        let mut runs = Vec::new();
        for entry in entries.flatten() {
            let state_dir = entry.path().join("state");
            if let Ok(rec) = load_record(&state_dir) {
                if rec.ended == ended {
                    runs.push(Run {
                        id: rec.run_id,
                        root: rec.root,
                        state: rec.state,
                    });
                }
            }
        }
        Ok(runs)
    }

    /// Load a run's record by id (server-local admin helper).
    pub fn get_record(&self, run_id: &str) -> Result<RunRecord, String> {
        validate_run_id(run_id)?;
        let state = self.state_dir.join(run_id).join("state");
        load_record(&state)
    }
}

fn validate_run_id(id: &str) -> Result<(), String> {
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(format!(
            "invalid run_id '{id}' (use 1..=64 ASCII letters, digits, '-' or '_')"
        ));
    }
    if crate::run::is_windows_device_name(id) {
        return Err(format!("invalid run_id '{id}': Windows keeps this name for a device"));
    }
    Ok(())
}

fn generate_run_id() -> Result<String, String> {
    let mut raw = [0u8; 8];
    fill_random_bytes(&mut raw)?;
    Ok(format!("run-{}", encode_hex(&raw)))
}

fn load_record(state_dir: &Path) -> Result<RunRecord, String> {
    let path = state_dir.join(TOKEN_RECORD_FILE);
    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("cannot read run record '{}': {e}", path.display()))?;
    serde_json::from_str(&raw)
        .map_err(|e| format!("invalid run record '{}': {e}", path.display()))
}

fn write_record_atomic(state_dir: &Path, rec: &RunRecord) -> Result<(), String> {
    fs::create_dir_all(state_dir)
        .map_err(|e| format!("cannot create state dir '{}': {e}", state_dir.display()))?;
    let body = serde_json::to_string_pretty(rec)
        .map_err(|e| format!("cannot serialize run record: {e}"))?;
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = state_dir.join(format!(
        "{TOKEN_RECORD_FILE}.tmp.{}.{seq}",
        std::process::id()
    ));
    let dst = state_dir.join(TOKEN_RECORD_FILE);
    fs::write(&tmp, body)
        .map_err(|e| format!("cannot write temp run record '{}': {e}", tmp.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, &dst).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("cannot replace run record '{}': {e}", dst.display())
    })?;
    Ok(())
}

/// Current Unix timestamp in seconds.
pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Constant-time byte-slice equality check (prevents timing side channels on hashes).
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

#[cfg(unix)]
fn fill_random_bytes(buf: &mut [u8]) -> Result<(), String> {
    use std::io::Read;
    let mut f = fs::File::open("/dev/urandom")
        .map_err(|e| format!("cannot open /dev/urandom: {e}"))?;
    f.read_exact(buf)
        .map_err(|e| format!("cannot read random bytes from /dev/urandom: {e}"))
}

#[cfg(windows)]
fn fill_random_bytes(buf: &mut [u8]) -> Result<(), String> {
    #[link(name = "advapi32")]
    extern "system" {
        fn SystemFunction036(buf: *mut u8, len: u32) -> u8;
    }
    let len = u32::try_from(buf.len()).map_err(|_| "random buffer too large".to_string())?;
    // SAFETY: buf points to `len` writable bytes; SystemFunction036 fills them via OS CSPRNG.
    let ok = unsafe { SystemFunction036(buf.as_mut_ptr(), len) };
    if ok == 0 {
        return Err("OS CSPRNG (SystemFunction036) failed".to_string());
    }
    Ok(())
}

/// Pure-Rust FIPS 180-4 SHA-256 returning 64 lowercase hex characters.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(((data.len() + 9 + 63) / 64) * 64);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    let mut w = [0u32; 64];
    for chunk in msg.chunks_exact(64) {
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hv] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hv.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hv = g; g = f; f = e; e = d.wrapping_add(t1);
            d = c; c = b; b = a; a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a); h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c); h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e); h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g); h[7] = h[7].wrapping_add(hv);
    }
    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

/// Parse and execute `llm_harness --mcp-run <create|withdraw|end> ...`.
pub fn run_cli(args: &[String]) -> Result<String, String> {
    let mut subcmd: Option<String> = None;
    let mut positional: Vec<String> = Vec::new();
    let mut state_dir: Option<PathBuf> = None;
    let mut workspace_dir: Option<PathBuf> = None;
    let mut json_out = false;
    let mut opts = CreateRunOptions::default();

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--mcp-run" => {
                if i + 1 < args.len() && !args[i + 1].starts_with("--") {
                    subcmd = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "--state" | "--runs-dir" => {
                state_dir = Some(PathBuf::from(need_val(args, i, arg)?));
                i += 2;
            }
            "--workspace" => {
                workspace_dir = Some(PathBuf::from(need_val(args, i, arg)?));
                i += 2;
            }
            "--id" | "--run-id" => {
                opts.run_id = Some(need_val(args, i, arg)?.to_string());
                i += 2;
            }
            "--root" => {
                opts.root = Some(PathBuf::from(need_val(args, i, arg)?));
                i += 2;
            }
            "--ttl" => {
                let raw = need_val(args, i, arg)?;
                let secs = raw
                    .parse::<u64>()
                    .map_err(|_| format!("invalid --ttl '{raw}' (expected integer seconds)"))?;
                opts.ttl_secs = Some(secs);
                i += 2;
            }
            "--goal" => {
                opts.goal = Some(need_val(args, i, arg)?.to_string());
                i += 2;
            }
            "--from-page" | "--base-html" => {
                opts.from_page = Some(PathBuf::from(need_val(args, i, arg)?));
                i += 2;
            }
            "--page-sha256" | "--base-sha256" => {
                opts.page_sha256 = Some(need_val(args, i, arg)?.to_string());
                i += 2;
            }
            "--edit-scope" => {
                opts.edit_scope = Some(need_val(args, i, arg)?.to_string());
                i += 2;
            }
            "--adjustment-prompt" => {
                opts.adjustment_prompt = Some(need_val(args, i, arg)?.to_string());
                i += 2;
            }
            "--layers" => {
                opts.layers_dir = Some(PathBuf::from(need_val(args, i, arg)?));
                i += 2;
            }
            "--stack" => {
                opts.stack = Some(need_val(args, i, arg)?.to_string());
                i += 2;
            }
            "--repo" => {
                opts.repo = true;
                i += 1;
            }
            "--repo-dir" => {
                opts.repo_dir = Some(PathBuf::from(need_val(args, i, arg)?));
                opts.repo = true;
                i += 2;
            }
            "--repo-volume" => {
                opts.repo_volume = Some(need_val(args, i, arg)?.to_string());
                i += 2;
            }
            "--jobs-catalog" => {
                opts.jobs_catalog = Some(PathBuf::from(need_val(args, i, arg)?));
                i += 2;
            }
            "--check" => {
                let spec = need_val(args, i, arg)?;
                let (ext, cmd) = parse_check_spec(spec)?;
                opts.checks.insert(ext, cmd);
                i += 2;
            }
            "--json" => {
                json_out = true;
                i += 1;
            }
            other if other.starts_with("--") => {
                return Err(format!("unknown --mcp-run option: '{other}'\n{MCP_RUN_USAGE}"));
            }
            other => {
                if subcmd.is_none() {
                    subcmd = Some(other.to_string());
                } else {
                    positional.push(other.to_string());
                }
                i += 1;
            }
        }
    }

    let resolved_state = state_dir.unwrap_or_else(|| {
        workspace_dir
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
            .join(".harness-mcp-runs")
    });
    let store = RunStore::new(resolved_state);

    match subcmd.as_deref() {
        Some("create") => {
            let created = store.create_run(opts)?;
            if json_out {
                let payload = serde_json::json!({
                    "run_id": created.run.id,
                    "token": created.token,
                    "root": created.run.root,
                    "state": created.run.state,
                    "expires_at": created.expires_at,
                    "base_html_sha256": created.base_html_sha256,
                });
                Ok(format!("{payload}\n"))
            } else {
                Ok(format!(
                    "run_id: {}\ntoken: {}\nroot: {}\nstate: {}\nexpires_at: {}\n",
                    created.run.id,
                    created.token,
                    created.run.root.display(),
                    created.run.state.display(),
                    created.expires_at
                ))
            }
        }
        Some("withdraw") => {
            let run_id = positional
                .first()
                .cloned()
                .or(opts.run_id)
                .ok_or_else(|| "usage: --mcp-run withdraw <run_id> [--state <dir>]".to_string())?;
            let rec = store.withdraw_run(&run_id)?;
            if json_out {
                Ok(format!(
                    "{}\n",
                    serde_json::json!({
                        "run_id": rec.run_id,
                        "revoked": rec.revoked,
                        "ended": rec.ended,
                    })
                ))
            } else {
                Ok(format!("withdrawn: {}\n", rec.run_id))
            }
        }
        Some("end") => {
            let run_id = positional
                .first()
                .cloned()
                .or(opts.run_id)
                .ok_or_else(|| "usage: --mcp-run end <run_id> [--state <dir>]".to_string())?;
            let rec = store.end_run(&run_id)?;
            let run = Run { id: rec.run_id.clone(), root: rec.root.clone(), state: rec.state.clone() };
            if let Err(e) = crate::jobs::stop_all_jobs(&run) {
                eprintln!("run {}: a job could not be stopped now ({e}); a running server tries again on its next sweep", rec.run_id);
            }
            if json_out {
                Ok(format!(
                    "{}\n",
                    serde_json::json!({
                        "run_id": rec.run_id,
                        "revoked": rec.revoked,
                        "ended": rec.ended,
                    })
                ))
            } else {
                Ok(format!("ended: {}\n", rec.run_id))
            }
        }
        Some(other) => Err(format!(
            "unknown --mcp-run subcommand '{other}' (expected create|withdraw|end)"
        )),
        None => Err(MCP_RUN_USAGE.to_string()),
    }
}

const MCP_RUN_USAGE: &str = "usage: --mcp-run <create|withdraw|end> [options]
  create [--state <dir>] [--workspace <dir>] [--id <run_id>] [--root <dir>] [--ttl <secs>] [--goal <text>]
         [--from-page <page.html> [--page-sha256 <hash>]] [--edit-scope <scope>] [--adjustment-prompt <text>]
         [--layers <dir>] [--stack <name>] [--repo] [--repo-dir <dir> [--repo-volume <name>]]
         [--jobs-catalog <file>] [--check <spec>] [--json]
    --repo-dir <dir>      the project, read only: the chat reads it as repo/, jobs mount it at /repo
    --repo-volume <name>  an existing Docker volume holding the same project: jobs mount it read-only at /repo
                          in place of --repo-dir (the chat still reads --repo-dir); the server never writes to it
  withdraw <run_id> [--state <dir>]
  end <run_id> [--state <dir>]";

fn need_val<'a>(args: &'a [String], idx: usize, flag: &str) -> Result<&'a str, String> {
    args.get(idx + 1)
        .map(|s| s.as_str())
        .ok_or_else(|| format!("missing value for {flag}"))
}

fn parse_check_spec(spec: &str) -> Result<(String, Vec<String>), String> {
    let Some((raw_ext, raw_cmd)) = spec.split_once('=') else {
        return Err(format!(
            "invalid --check '{spec}' (expected <ext>=<program> [args...])"
        ));
    };
    let ext = raw_ext.trim().trim_start_matches('.').to_ascii_lowercase();
    if ext.is_empty()
        || !ext
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(format!("invalid check extension in '{spec}'"));
    }
    let cmd: Vec<String> = raw_cmd.split_whitespace().map(|s| s.to_string()).collect();
    if cmd.is_empty() {
        return Err(format!("empty check command in '{spec}'"));
    }
    Ok((ext, cmd))
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let n = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "harness-mcp-admin-{label}-{}-{n}",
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

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn create_run_hashes_token_enforces_expiry_and_withdrawal() {
        let tmp = TempDir::new("lifecycle");
        let store = RunStore::new(tmp.0.join("runs"));
        let created = store
            .create_run_at(
                CreateRunOptions {
                    run_id: Some("r1".to_string()),
                    ttl_secs: Some(60),
                    ..Default::default()
                },
                1_000,
            )
            .unwrap();

        assert_eq!(created.token.len(), 64);
        assert!(created.token.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(created.expires_at, 1_060);

        let token_json = fs::read_to_string(created.run.state.join(TOKEN_RECORD_FILE)).unwrap();
        assert!(!token_json.contains(&created.token));
        assert!(token_json.contains(&sha256_hex(created.token.as_bytes())));

        assert_eq!(store.authenticate_at(&created.token, 1_059).unwrap().id, "r1");
        assert_eq!(store.authenticate_at(&created.token, 1_060), Err(AuthError::Invalid));
        assert_eq!(store.authenticate_at("0000", 1_010), Err(AuthError::Invalid));
        assert_eq!(store.authenticate_at("", 1_010), Err(AuthError::Missing));

        let withdrawn = store.withdraw_run("r1").unwrap();
        assert!(withdrawn.revoked);
        assert!(withdrawn.token_sha256.is_none());
        assert_eq!(store.authenticate_at(&created.token, 1_010), Err(AuthError::Invalid));
    }

    #[test]
    fn base_html_sha256_checked_before_token_exists_and_config_saved() {
        let tmp = TempDir::new("base-html");
        let store = RunStore::new(tmp.0.join("runs"));
        let parent_page = tmp.0.join("parent.html");
        let html = b"<!doctype html><html><body>level 1</body></html>";
        fs::write(&parent_page, html).unwrap();
        let good_sha = sha256_hex(html);

        assert!(store
            .create_run_at(
                CreateRunOptions {
                    run_id: Some("bad-run".to_string()),
                    from_page: Some(parent_page.clone()),
                    page_sha256: Some("0".repeat(64)),
                    ..Default::default()
                },
                2_000,
            )
            .is_err());
        assert!(!tmp.0.join("runs").join("bad-run").exists());

        assert!(store
            .create_run_at(
                CreateRunOptions {
                    run_id: Some("bad-scope".to_string()),
                    edit_scope: Some("arbitrary".to_string()),
                    ..Default::default()
                },
                2_000,
            )
            .is_err());

        let mut checks = BTreeMap::new();
        checks.insert("html".to_string(), vec!["node".to_string(), "check.js".to_string()]);
        let created = store
            .create_run_at(
                CreateRunOptions {
                    run_id: Some("rev-1".to_string()),
                    from_page: Some(parent_page),
                    page_sha256: Some(good_sha.clone()),
                    goal: Some("tune jump height".to_string()),
                    edit_scope: Some("level_data_only".to_string()),
                    adjustment_prompt: Some("raise platform 2 by 20px".to_string()),
                    layers_dir: Some(PathBuf::from("/opt/rules")),
                    stack: Some("phaser".to_string()),
                    repo: true,
                    checks: checks.clone(),
                    ..Default::default()
                },
                2_000,
            )
            .unwrap();

        assert_eq!(created.base_html_sha256.as_deref(), Some(good_sha.as_str()));
        assert_eq!(
            created.run.read_file("base.html").unwrap().as_deref(),
            Some(html.as_slice())
        );
        let cfg = created.run.load_config().unwrap();
        assert_eq!(cfg.goal.as_deref(), Some("tune jump height"));
        assert_eq!(cfg.edit_scope.as_deref(), Some("level_data_only"));
        assert_eq!(cfg.adjustment_prompt.as_deref(), Some("raise platform 2 by 20px"));
        assert_eq!(cfg.layers_dir, Some(PathBuf::from("/opt/rules")));
        assert_eq!(cfg.stack.as_deref(), Some("phaser"));
        assert!(cfg.repo);
        assert_eq!(cfg.checks, checks);
    }

    #[test]
    fn cli_create_withdraw_and_end_roundtrip() {
        let tmp = TempDir::new("cli");
        let state_dir = tmp.0.join("state");
        let custom_root = tmp.0.join("custom-ws");
        let args: Vec<String> = [
            "--mcp-run", "create",
            "--state", state_dir.to_str().unwrap(),
            "--root", custom_root.to_str().unwrap(),
            "--edit-scope", "full_html",
            "--adjustment-prompt", "fix title",
            "--check", "html=node check.js",
            "--json",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();

        let out = run_cli(&args).unwrap();
        let val: serde_json::Value = serde_json::from_str(out.trim()).unwrap();
        let run_id = val["run_id"].as_str().unwrap().to_string();
        let token = val["token"].as_str().unwrap().to_string();
        assert_eq!(token.len(), 64);

        let store = RunStore::new(&state_dir);
        let run = store.authenticate(&token).unwrap();
        assert_eq!(run.id, run_id);
        let cfg = run.load_config().unwrap();
        assert_eq!(cfg.edit_scope.as_deref(), Some("full_html"));
        assert_eq!(cfg.adjustment_prompt.as_deref(), Some("fix title"));
        assert_eq!(cfg.checks.get("html"), Some(&vec!["node".to_string(), "check.js".to_string()]));

        let end_args: Vec<String> = [
            "--mcp-run", "end", &run_id, "--state", state_dir.to_str().unwrap(), "--json",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let end_out = run_cli(&end_args).unwrap();
        let end_val: serde_json::Value = serde_json::from_str(end_out.trim()).unwrap();
        assert_eq!(end_val["ended"], serde_json::json!(true));
        assert_eq!(end_val["revoked"], serde_json::json!(true));
        assert_eq!(store.authenticate(&token), Err(AuthError::Invalid));
        assert!(store.list_active_runs().unwrap().is_empty());
    }

    #[test]
    fn cli_repo_volume_needs_repo_dir_and_a_plain_name() {
        let tmp = TempDir::new("repo-volume");
        let state_dir = tmp.0.join("runs-state");
        let repo_dir = tmp.0.join("game-repo");
        fs::create_dir_all(&repo_dir).unwrap();
        let store = RunStore::new(&state_dir);

        let err = store
            .create_run_at(
                CreateRunOptions { repo_volume: Some("pla-game-repo".into()), ..Default::default() },
                3_000,
            )
            .unwrap_err();
        assert!(err.contains("--repo-volume needs --repo-dir"), "{err}");

        // The name is checked before any docker call, so these need no Docker.
        for bad in ["a:b", "-x", "../x", "a,b", "a b", r"C:\repo", "/var/lib/docker/volumes/x"] {
            let err = store
                .create_run_at(
                    CreateRunOptions {
                        repo_dir: Some(repo_dir.clone()),
                        repo_volume: Some(bad.into()),
                        ..Default::default()
                    },
                    3_001,
                )
                .unwrap_err();
            assert!(err.contains("--repo-volume") && err.contains("is not allowed"), "{bad}: {err}");
        }

        let args: Vec<String> = [
            "--mcp-run", "create",
            "--state", state_dir.to_str().unwrap(),
            "--repo-dir", repo_dir.to_str().unwrap(),
            "--repo-volume", "a:b",
            "--json",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let err = run_cli(&args).unwrap_err();
        assert!(err.contains("is not allowed"), "{err}");

        let usage = run_cli(&["--mcp-run".to_string()]).unwrap_err();
        assert!(usage.contains("--repo-volume <name>") && usage.contains("--repo-dir <dir>"), "{usage}");
        let unknown = run_cli(&["--mcp-run".to_string(), "create".to_string(), "--repo-volumes".to_string()]).unwrap_err();
        assert!(unknown.contains("unknown --mcp-run option") && unknown.contains("--repo-volume <name>"), "{unknown}");
    }

    #[test]
    fn cli_repo_dir_and_jobs_catalog_and_state_overlap_refused() {
        let tmp = TempDir::new("repo-dir");
        let state_dir = tmp.0.join("runs-state");
        let repo_dir = tmp.0.join("game-repo");
        fs::create_dir_all(&repo_dir).unwrap();
        let cat_path = tmp.0.join("catalog.json");
        let cat = crate::jobs::JobCatalog::hala_pla_catalog("hala-pla-worker:latest");
        fs::write(&cat_path, serde_json::to_string_pretty(&cat).unwrap()).unwrap();

        // --repo-dir turns repo on and saves canonical repo_dir + jobs_catalog.json.
        let args: Vec<String> = [
            "--mcp-run", "create",
            "--state", state_dir.to_str().unwrap(),
            "--repo-dir", repo_dir.to_str().unwrap(),
            "--jobs-catalog", cat_path.to_str().unwrap(),
            "--json",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let out = run_cli(&args).unwrap();
        let val: serde_json::Value = serde_json::from_str(out.trim()).unwrap();
        let token = val["token"].as_str().unwrap();
        let store = RunStore::new(&state_dir);
        let run = store.authenticate(token).unwrap();
        let cfg = run.load_config().unwrap();
        assert!(cfg.repo);
        assert_eq!(cfg.repo_dir, Some(fs::canonicalize(&repo_dir).unwrap()));
        let loaded_cat = crate::jobs::load_run_catalog(&run).unwrap();
        assert!(loaded_cat.get("repo_build").is_some());

        // Plain --repo stays a boolean switch and does not swallow the next argument.
        let plain_args: Vec<String> = [
            "--mcp-run", "create",
            "--state", state_dir.to_str().unwrap(),
            "--repo",
            "--json",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let plain_out = run_cli(&plain_args).unwrap();
        let plain_val: serde_json::Value = serde_json::from_str(plain_out.trim()).unwrap();
        let plain_run = store.authenticate(plain_val["token"].as_str().unwrap()).unwrap();
        let plain_cfg = plain_run.load_config().unwrap();
        assert!(plain_cfg.repo);
        assert_eq!(plain_cfg.repo_dir, None);

        // Refuses repo_dir that holds the run's state folder (state_dir or its parent).
        for bad_repo in [&state_dir, &tmp.0] {
            let err = store
                .create_run_at(
                    CreateRunOptions {
                        repo_dir: Some(bad_repo.clone()),
                        ..Default::default()
                    },
                    3_000,
                )
                .unwrap_err();
            assert!(err.contains("overlap"), "expected overlap error, got: {err}");
        }

        // Refuses repo_dir inside run.state or pointing to a regular file.
        let file_repo = tmp.0.join("not-a-dir.txt");
        fs::write(&file_repo, "x").unwrap();
        assert!(store
            .create_run_at(
                CreateRunOptions {
                    repo_dir: Some(file_repo),
                    ..Default::default()
                },
                3_001,
            )
            .is_err());
        assert!(store
            .create_run_at(
                CreateRunOptions {
                    run_id: Some("run-nested".into()),
                    repo_dir: Some(state_dir.join("run-nested").join("state").join("inside")),
                    ..Default::default()
                },
                3_002,
            )
            .is_err());
    }
}
