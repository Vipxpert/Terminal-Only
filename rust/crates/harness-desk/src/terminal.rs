// /llm_harness/rust/crates/harness-desk/src/terminal.rs
//! Manual-chat terminal safety invariants:
//! 1. `@WAIT_MSG` satisfaction never auto-copies to clipboard (prevents false-positive
//!    clipboard clobbers when another Windows Terminal tab is focused).
//! 2. Interactive manual runs drain buffered console input before process exit so
//!    accidental mid-run pastes never spill into PowerShell/shell.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyPolicy {
    Disabled,
    AutoCopy,
    AskUser,
}

/// Decide clipboard copy behavior at the end of a manual terminal run.
pub fn decide_copy_policy(
    no_copy_env: bool,
    is_tty: bool,
    wait_msg_ran: bool,
    replay: bool,
    env_mode: &str,
    terminal_focused: bool,
) -> CopyPolicy {
    if no_copy_env || !is_tty {
        return CopyPolicy::Disabled;
    }
    // Never auto-copy when @WAIT_MSG ran: satisfaction can fire while the user is
    // typing in another tab of the same terminal window.
    if wait_msg_ran {
        return CopyPolicy::AskUser;
    }
    if replay || env_mode.eq_ignore_ascii_case("auto") {
        return CopyPolicy::AutoCopy;
    }
    if env_mode.eq_ignore_ascii_case("ask") {
        return CopyPolicy::AskUser;
    }
    if terminal_focused {
        CopyPolicy::AutoCopy
    } else {
        CopyPolicy::AskUser
    }
}

/// Drain any buffered console keystrokes/pastes before exiting back to the user's shell.
/// Safe no-op when no interactive console is attached.
pub fn drain_console_input() {
    #[cfg(windows)]
    {
        const STD_INPUT_HANDLE: u32 = (-10i32) as u32;
        extern "system" {
            fn GetStdHandle(n_std_handle: u32) -> *mut core::ffi::c_void;
            fn FlushConsoleInputBuffer(h_console_input: *mut core::ffi::c_void) -> i32;
        }
        unsafe {
            let h = GetStdHandle(STD_INPUT_HANDLE);
            if !h.is_null() {
                let _ = FlushConsoleInputBuffer(h);
            }
        }
    }
}

/// Decide whether a yes/no confirmation prompt is pre-approved by a desk tab `y` keypress.
/// Never true in `agent_mode`, and never true for free-text prompts (`yes_no == false`).
pub fn desk_yes_no_preapproved(
    agent_mode: bool,
    is_tty: bool,
    yes_no: bool,
    desk_approved_env: bool,
) -> bool {
    !agent_mode && !is_tty && yes_no && desk_approved_env
}

/// Pure-Rust RFC 4648 base64 encoder used for OSC-52 SSH terminal clipboard payloads.
pub fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn spawn_pipe_stdin(program: &str, args: &[&str], data: &[u8]) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let Ok(mut child) = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut sin) = child.stdin.take() {
        if sin.write_all(data).is_err() {
            return false;
        }
    }
    child.wait().map(|s| s.success()).unwrap_or(false)
}

/// Write UTF-8 `text` to the system clipboard (or OSC-52 over SSH), returning the backend used.
pub fn copy_to_clipboard(text: &str) -> Result<&'static str, String> {
    if text.is_empty() {
        return Err("empty clipboard payload".to_string());
    }
    let ssh_active = std::env::var_os("SSH_TTY").is_some()
        || std::env::var_os("SSH_CONNECTION").is_some();
    let term_ok = std::env::var("TERM")
        .map(|t| !t.eq_ignore_ascii_case("dumb"))
        .unwrap_or(true);
    if ssh_active && term_ok && text.len() <= 74_994 {
        use std::io::Write;
        let b64 = encode_base64(text.as_bytes());
        let seq = format!("\x1b]52;c;{b64}\x07");
        let mut err = std::io::stderr();
        if err.write_all(seq.as_bytes()).is_ok() && err.flush().is_ok() {
            return Ok("osc52");
        }
    }

    #[cfg(windows)]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp = std::env::temp_dir().join(format!("lh_clip_{}_{nanos}.txt", std::process::id()));
        if std::fs::write(&tmp, text.as_bytes()).is_ok() {
            let escaped = tmp.display().to_string().replace('\'', "''");
            let ps_cmd = format!(
                "Get-Content -LiteralPath '{escaped}' -Raw -Encoding UTF8 | Set-Clipboard"
            );
            let status = std::process::Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", &ps_cmd])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            let _ = std::fs::remove_file(&tmp);
            if status.map(|s| s.success()).unwrap_or(false) {
                return Ok("powershell Set-Clipboard");
            }
        }
        if spawn_pipe_stdin("clip.exe", &[], text.as_bytes()) {
            return Ok("clip.exe");
        }
        return Err("Windows clipboard copy failed (Set-Clipboard and clip.exe unavailable)".to_string());
    }

    #[cfg(not(windows))]
    {
        if cfg!(target_os = "macos") && spawn_pipe_stdin("pbcopy", &[], text.as_bytes()) {
            return Ok("pbcopy");
        }
        if std::env::var_os("WAYLAND_DISPLAY").is_some()
            && spawn_pipe_stdin("wl-copy", &[], text.as_bytes())
        {
            return Ok("wl-copy");
        }
        if spawn_pipe_stdin("xclip", &["-selection", "clipboard"], text.as_bytes()) {
            return Ok("xclip");
        }
        if spawn_pipe_stdin("xsel", &["--clipboard", "--input"], text.as_bytes()) {
            return Ok("xsel");
        }
        let _ = spawn_pipe_stdin("pbcopy", &[], text.as_bytes());
        Err("no clipboard utility available (tried wl-copy, xclip, xsel, pbcopy)".to_string())
    }
}

/// Apply `decide_copy_policy` at the end of a manual terminal script run and copy `output`
/// when `CopyPolicy::AutoCopy` holds (never in `LLM_HARNESS_AGENT` mode or after `@WAIT_MSG`).
pub fn run_post_script_copy(output: &str, wait_msg_ran: bool) -> Option<String> {
    use std::io::IsTerminal;
    let agent_mode = std::env::var("LLM_HARNESS_AGENT")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false);
    let no_copy_env = agent_mode
        || std::env::var("LLM_HARNESS_NO_COPY")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
    let is_tty = std::io::stdout().is_terminal();
    let env_mode = std::env::var("LLM_HARNESS_COPY").unwrap_or_default();
    match decide_copy_policy(no_copy_env, is_tty, wait_msg_ran, false, &env_mode, true) {
        CopyPolicy::Disabled => None,
        CopyPolicy::AutoCopy => match copy_to_clipboard(output) {
            Ok(via) => Some(format!("  [COPIED TO CLIPBOARD via {via}]")),
            Err(e) => Some(format!("  [CLIPBOARD SKIPPED] {e}")),
        },
        CopyPolicy::AskUser => Some(
            "  [CLIPBOARD HELD] auto-copy skipped (@WAIT_MSG or ask policy); copy manually if needed."
                .to_string(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_msg_never_auto_copies_even_when_terminal_focused() {
        assert_eq!(
            decide_copy_policy(false, true, true, false, "", true),
            CopyPolicy::AskUser
        );
        assert_eq!(
            decide_copy_policy(false, true, true, false, "auto", true),
            CopyPolicy::AskUser
        );
        assert_eq!(
            decide_copy_policy(false, true, false, false, "", true),
            CopyPolicy::AutoCopy
        );
        assert_eq!(
            decide_copy_policy(true, true, false, false, "auto", true),
            CopyPolicy::Disabled
        );
    }

    #[test]
    fn desk_preapproval_only_for_non_agent_yes_no_without_tty() {
        assert!(desk_yes_no_preapproved(false, false, true, true));
        assert!(!desk_yes_no_preapproved(true, false, true, true));
        assert!(!desk_yes_no_preapproved(false, false, false, true));
        assert!(!desk_yes_no_preapproved(false, false, true, false));
    }

    #[test]
    fn encodes_base64_and_rejects_empty_clipboard_payload() {
        assert_eq!(encode_base64(b"hello"), "aGVsbG8=");
        assert_eq!(encode_base64(b"rust!"), "cnVzdCE=");
        assert!(copy_to_clipboard("").is_err());
    }
}
