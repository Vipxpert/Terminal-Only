// /llm_harness/rust/crates/harness-desk/src/hooks.rs
//! Native Rust host-hook guard (`--hook-pretool <agent>`): zero-Python replacement
//! for `adapters/claude-code/pretooluse_hook.py` across Antigravity, Claude Code, and Codex.

use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookDecision {
    AutoApprove,
    Allow,
    Deny(String),
    Passthrough,
}

/// Evaluate a host PreToolUse / PreInvocation tool call inside a Terminal-Only workspace.
pub fn evaluate_pretool(
    agent: &str,
    conversation_id: &str,
    tool_name: &str,
    command_line: Option<&str>,
    file_path: Option<&str>,
) -> HookDecision {
    let t = tool_name.trim();
    // Redirect Antigravity's internal todo tool to Terminal-Only Todo notes so work transfers across chats.
    if agent == "antigravity" && t == "update_steps" {
        return HookDecision::Deny(
            "Do not use update_steps in a Terminal-Only project; track todos with '@NOTE_ADD own | Todo: ...' in a harness script so work transfers across chats.".to_string(),
        );
    }
    // Allow reading clipped Antigravity step outputs under ~/.gemini/.../.system_generated/steps/<N>/output.txt.
    if agent == "antigravity" && (t == "view_file" || t == "read_file") {
        if let Some(p) = file_path {
            let norm = p.replace('\\', "/").to_lowercase();
            if norm.contains("/.gemini/") && norm.contains("/.system_generated/steps/") && norm.ends_with("/output.txt") {
                return HookDecision::Allow;
            }
        }
    }
    // Approve shell calls only when piping a harness script with the matching host session opening.
    let is_shell = matches!(t, "run_command" | "Bash" | "bash" | "shell");
    if is_shell {
        let cmd = command_line.unwrap_or("");
        if agent == "antigravity" {
            if conversation_id.is_empty() {
                return HookDecision::Deny("Missing Antigravity conversationId.".to_string());
            }
            let expected = format!(
                "$env:LLM_HARNESS_AGENT='antigravity'; $env:LLM_HARNESS_HOST_SESSION='{conversation_id}';"
            );
            let invokes_harness = cmd.contains("harness.py") || cmd.contains("llm_harness");
            if cmd.trim_start().starts_with(&expected) && invokes_harness {
                return HookDecision::AutoApprove;
            }
            return HookDecision::Deny(format!(
                "Only harness script calls starting with `{expected}` are allowed in this Terminal-Only project."
            ));
        }
        if cmd.contains("harness.py") || cmd.contains("llm_harness") {
            return HookDecision::AutoApprove;
        }
        return HookDecision::Deny(
            "Only harness script calls are allowed in this Terminal-Only project.".to_string(),
        );
    }

    HookDecision::Deny(format!(
        "Tool '{t}' is disabled in a Terminal-Only project; use a harness script (or view_file on .system_generated/steps/<N>/output.txt)."
    ))
}

/// Format a `HookDecision` into the host-specific JSON response.
pub fn format_hook_json(agent: &str, decision: &HookDecision) -> Value {
    match decision {
        HookDecision::Passthrough => json!({}),
        HookDecision::AutoApprove => {
            if agent == "antigravity" {
                json!({"decision": "auto_approve"})
            } else {
                json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "allow"}})
            }
        }
        HookDecision::Allow => {
            if agent == "antigravity" {
                json!({"decision": "allow"})
            } else {
                json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "allow"}})
            }
        }
        HookDecision::Deny(reason) => {
            if agent == "antigravity" {
                json!({"decision": "deny", "reason": reason})
            } else {
                json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": reason}})
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guards_antigravity_tools_and_approves_matching_harness_call() {
        let ok_cmd = "$env:LLM_HARNESS_AGENT='antigravity'; $env:LLM_HARNESS_HOST_SESSION='c1'; @'\n@PING\n'@ | llm_harness";
        assert_eq!(
            evaluate_pretool("antigravity", "c1", "run_command", Some(ok_cmd), None),
            HookDecision::AutoApprove
        );
        assert!(matches!(
            evaluate_pretool("antigravity", "c1", "run_command", Some("Get-ChildItem"), None),
            HookDecision::Deny(_)
        ));
        assert!(matches!(
            evaluate_pretool("antigravity", "c1", "update_steps", None, None),
            HookDecision::Deny(_)
        ));
        assert_eq!(
            evaluate_pretool(
                "antigravity",
                "c1",
                "view_file",
                None,
                Some("C:/Users/Admin/.gemini/antigravity/brain/c1/.system_generated/steps/9/output.txt")
            ),
            HookDecision::Allow
        );
        assert!(matches!(
            evaluate_pretool("antigravity", "c1", "view_file", None, Some("D:/proj/src/main.rs")),
            HookDecision::Deny(_)
        ));
    }
}
