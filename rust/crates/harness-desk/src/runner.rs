// /llm_harness/rust/crates/harness-desk/src/runner.rs
//! Desk child-process runner with reliable process-tree termination (Batch 3):
//! ensures pressing `e` or timing out terminates blocking children and nested
//! subprocesses (`taskkill /T /F` on Windows, process-group kill on Unix) with
//! zero orphaned processes.

use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunOutcome {
    Exited(i32),
    TimedOutKilled,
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
        // Kill process group first (if leader), then direct PID as fallback.
        let pg = format!("-{pid}");
        let _ = Command::new("kill").args(["-TERM", &pg]).status();
        thread::sleep(Duration::from_millis(50));
        let _ = Command::new("kill").args(["-KILL", &pg]).status();
        let _ = Command::new("kill").args(["-KILL", &pid.to_string()]).status();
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
}
