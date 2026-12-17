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
}
