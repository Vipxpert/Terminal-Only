// /llm_harness/rust/crates/harness-desk/src/runner.rs
//! Desk child-process runner with reliable process-tree termination (Batch 3):
//! ensures pressing `e` or timing out terminates blocking children and nested
//! subprocesses (`taskkill /T /F` on Windows, process-group kill on Unix) with
//! zero orphaned processes.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempScriptGuard(PathBuf);

impl Drop for TempScriptGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunOutcome {
    Exited(i32),
    TimedOutKilled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunCaptured {
    pub outcome: RunOutcome,
    pub output: String,
}

/// True when `cmd` is a dependency fetch/install command that requires network access inside the sandbox.
pub fn is_dependency_fetch_cmd(cmd: &str) -> bool {
    let t = cmd.trim().to_ascii_lowercase();
    [
        "cargo fetch",
        "npm ci",
        "npm install",
        "pnpm install",
        "pip install",
        "go mod download",
        "dotnet restore",
        "bundle install",
        "composer install",
        "flutter pub get",
    ]
    .iter()
    .any(|p| t.starts_with(p))
}

/// Execute `cmd` inside the configured Docker sandbox image (workspace mounted at `/work`,
/// `.git` read-only, no network except dependency fetch commands) with hard timeout cleanup.
pub fn run_in_docker_sandbox(
    image: &str,
    cmd: &str,
    cwd: &Path,
    timeout: Duration,
) -> Result<RunCaptured, String> {
    let mut c = Command::new("docker");
    c.args(["run", "--rm", "-w", "/work"]);
    if !is_dependency_fetch_cmd(cmd) {
        c.args(["--network", "none"]);
    }
    c.arg("-v").arg(format!("{}:/work", cwd.display()));
    let git_dir = cwd.join(".git");
    if git_dir.is_dir() {
        c.arg("-v").arg(format!("{}:/work/.git:ro", git_dir.display()));
    }
    c.arg(image).args(["sh", "-lc", cmd]);
    run_command_capture_with_timeout(c, cwd, timeout)
}

// Comment (constraint): passing a long or multi-line @RUN_BLOCK directly on PowerShell's -Command line hits Windows WinError 206 and mangles quotes; writing it to a temp script file lifts the limit and removes it on exit/timeout via TempScriptGuard
/// Execute a multi-line or long shell block from a temporary script file (`.ps1` on Windows,
/// `.sh` on Unix) with hard timeout and process-tree cleanup.
pub fn run_block_capture_with_timeout(
    script_body: &str,
    cwd: &Path,
    timeout: Duration,
) -> Result<RunCaptured, String> {
    let ext = if cfg!(windows) { "ps1" } else { "sh" };
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = std::env::temp_dir().join(format!(
        "llm_harness_block_{}_{}_{}.{}",
        std::process::id(),
        nanos,
        seq,
        ext
    ));
    fs::write(&tmp_path, script_body.as_bytes())
        .map_err(|e| format!("failed to write temp block script: {e}"))?;
    let _guard = TempScriptGuard(tmp_path.clone());
    let cmd = if cfg!(windows) {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]);
        c.arg(&tmp_path);
        c
    } else {
        let mut c = Command::new("sh");
        c.arg(&tmp_path);
        c
    };
    run_command_capture_with_timeout(cmd, cwd, timeout)
}

/// Run a shell command with a hard timeout while capturing combined stdout+stderr;
/// on timeout, terminates the entire child process tree cleanly.
/// Multi-line or long (>4000 byte) commands automatically execute from a temp script file.
pub fn run_shell_capture_with_timeout(
    cmd_str: &str,
    cwd: &Path,
    timeout: Duration,
) -> Result<RunCaptured, String> {
    if cmd_str.contains('\n') || cmd_str.len() > 4000 {
        return run_block_capture_with_timeout(cmd_str, cwd, timeout);
    }
    let cmd = if cfg!(windows) {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-Command", cmd_str]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", cmd_str]);
        c
    };
    run_command_capture_with_timeout(cmd, cwd, timeout)
}

fn run_command_capture_with_timeout(
    mut cmd: Command,
    cwd: &Path,
    timeout: Duration,
) -> Result<RunCaptured, String> {
    cmd.current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        unsafe {
            cmd.pre_exec(|| {
                let _ = libc_setpgid_fallback();
                Ok(())
            });
        }
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to spawn command: {e}"))?;
    let pid = child.id();
    let stdout_handle = child.stdout.take().map(|mut s| {
        thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = s.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    });
    let stderr_handle = child.stderr.take().map(|mut s| {
        thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = s.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    });

    let deadline = Instant::now() + timeout;
    let outcome = loop {
        match child.try_wait() {
            Ok(Some(status)) => break RunOutcome::Exited(status.code().unwrap_or(1)),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = kill_process_tree(pid);
                    let _ = child.kill();
                    let _ = child.wait();
                    break RunOutcome::TimedOutKilled;
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return Err(format!("wait failed: {e}")),
        }
    };

    let mut output = String::new();
    if let Some(h) = stdout_handle {
        if let Ok(s) = h.join() {
            output.push_str(&s);
        }
    }
    if let Some(h) = stderr_handle {
        if let Ok(s) = h.join() {
            output.push_str(&s);
        }
    }
    Ok(RunCaptured { outcome, output })
}

/// Terminate `pid` and its entire child process tree cleanly on Windows or Unix.
pub fn kill_process_tree(pid: u32) -> Result<(), String> {
    #[cfg(windows)]
    {
        let out = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| format!("taskkill failed: {e}"))?;
        let _ = out;
        Ok(())
    }
    #[cfg(unix)]
    {
        // Comment (constraint): invoke POSIX kill(2) directly instead of shelling out to `/bin/kill -KILL -<pid>`,
        // because util-linux /bin/kill rejects `-<pid>` as an unknown option without `--`, leaving grandchild pipes open.
        extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        let pgid = -(pid as i32);
        let direct = pid as i32;
        unsafe {
            let _ = kill(pgid, 15); // SIGTERM process group
        }
        thread::sleep(Duration::from_millis(50));
        unsafe {
            let _ = kill(pgid, 9); // SIGKILL process group
            let _ = kill(direct, 9); // SIGKILL direct fallback
        }
        Ok(())
    }
}

/// Run a shell command with a hard timeout; on timeout, terminate its entire process tree.
pub fn run_shell_with_timeout(
    cmd_str: &str,
    cwd: &Path,
    timeout: Duration,
) -> Result<RunOutcome, String> {
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.args(["/C", cmd_str]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", cmd_str]);
        c
    };
    cmd.current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Start in its own process group so `kill -KILL -pid` reaps all descendants.
        unsafe {
            cmd.pre_exec(|| {
                if libc_setpgid_fallback() != 0 {
                    // non-fatal; direct kill fallback still runs
                }
                Ok(())
            });
        }
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to spawn command: {e}"))?;
    let pid = child.id();
    let deadline = Instant::now() + timeout;

    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(RunOutcome::Exited(status.code().unwrap_or(1))),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = kill_process_tree(pid);
                    let _ = child.kill();
                    let _ = child.wait();
                    return Ok(RunOutcome::TimedOutKilled);
                }
                thread::sleep(Duration::from_millis(25));
            }
            Err(e) => return Err(format!("try_wait failed: {e}")),
        }
    }
}

#[cfg(unix)]
fn libc_setpgid_fallback() -> i32 {
    extern "C" {
        fn setpgid(pid: i32, pgid: i32) -> i32;
    }
    unsafe { setpgid(0, 0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_exit_and_timeout_process_tree_kill() {
        let cwd = std::env::temp_dir();
        let ok = run_shell_with_timeout("exit 0", &cwd, Duration::from_secs(3)).unwrap();
        assert_eq!(ok, RunOutcome::Exited(0));

        let blocking = if cfg!(windows) {
            "ping -n 30 127.0.0.1 >nul"
        } else {
            "sleep 30 & wait"
        };
        let started = Instant::now();
        let killed = run_shell_with_timeout(blocking, &cwd, Duration::from_millis(200)).unwrap();
        assert_eq!(killed, RunOutcome::TimedOutKilled);
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "process-tree kill took too long: {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn captures_output_and_kills_timed_out_child_tree() {
        let cwd = std::env::temp_dir();
        let cap = run_shell_capture_with_timeout("echo captured_ok", &cwd, Duration::from_secs(3)).unwrap();
        assert_eq!(cap.outcome, RunOutcome::Exited(0));
        assert!(cap.output.contains("captured_ok"));

        let blocking = if cfg!(windows) {
            "Start-Sleep -Seconds 30"
        } else {
            "sleep 30 & wait"
        };
        let started = Instant::now();
        let killed = run_shell_capture_with_timeout(blocking, &cwd, Duration::from_millis(200)).unwrap();
        assert_eq!(killed.outcome, RunOutcome::TimedOutKilled);
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "captured process-tree kill waited on orphaned grandchild pipe: {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn runs_large_multiline_block_via_temp_script_without_arg_limit() {
        let cwd = std::env::temp_dir();
        let mut body = String::new();
        for i in 0..400 {
            if cfg!(windows) {
                body.push_str(&format!("# padding line {i} to exceed command line limit\r\n"));
            } else {
                body.push_str(&format!("# padding line {i} to exceed command line limit\n"));
            }
        }
        body.push_str("echo large_block_ok\n");
        assert!(body.len() > 12_000);
        let cap = run_block_capture_with_timeout(&body, &cwd, Duration::from_secs(5)).unwrap();
        assert_eq!(cap.outcome, RunOutcome::Exited(0));
        assert!(cap.output.contains("large_block_ok"), "got: {}", cap.output);
    }
}
