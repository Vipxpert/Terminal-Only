// /llm_harness/rust/crates/harness-desk/src/hooks.rs
//! Native Rust host-hook guard (`--hook-pretool <agent>`): zero-Python replacement
//! for `adapters/claude-code/pretooluse_hook.py` across Antigravity, Claude Code, and Codex.

use harness_core::hunk::write_atomic;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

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
    // Comment (constraint): fail-closed grammar check; NEVER use substring matching like
    // `cmd.contains("llm_harness")` because comments or chained commands (`rm foo; # llm_harness`)
    // would smuggle arbitrary shell operations past auto-approval.
    // Comment (decision): Claude Code on Windows invokes PowerShell as tool `PowerShell` (while Bash/Codex use `Bash` and Antigravity uses `run_command`)
    let is_shell = matches!(
        t,
        "run_command" | "Bash" | "bash" | "shell" | "PowerShell" | "powershell" | "pwsh"
    );
    if is_shell {
        let cmd = command_line.unwrap_or("");
        if agent == "antigravity" && conversation_id.is_empty() {
            return HookDecision::Deny("Missing Antigravity conversationId.".to_string());
        }
        match validate_harness_shell_command(agent, conversation_id, cmd) {
            Ok(()) => return HookDecision::AutoApprove,
            Err(reason) => return HookDecision::Deny(reason),
        }
    }

    let msg = if agent == "antigravity" {
        format!(
            "Tool '{t}' is disabled in a Terminal-Only project; use a harness script (or view_file on .system_generated/steps/<N>/output.txt)."
        )
    } else {
        format!("Tool '{t}' is disabled in a Terminal-Only project; use a harness script.")
    };
    HookDecision::Deny(msg)
}

fn is_safe_path_token(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() {
        return false;
    }
    let unquoted = if (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
        || (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
    {
        &s[1..s.len() - 1]
    } else {
        s
    };
    if unquoted.is_empty() {
        return false;
    }
    // Reject all shell metacharacters, command separators, redirections, subshells, and comments.
    !unquoted.chars().any(|c| {
        matches!(
            c,
            ';' | '&' | '|' | '>' | '<' | '`' | '$' | '(' | ')' | '#' | '\r' | '\n' | '\0'
        )
    })
}

/// Validate that `runner` is strictly a single harness executable invocation with no trailing
/// shell operators, pipes, redirections, comments, or extra commands.
fn is_strict_harness_runner(runner: &str, powershell: bool) -> bool {
    let mut r = runner.trim();
    // Comment (decision): owner 2026-12-22: PowerShell starts the Rust program by its quoted path only through the call operator, so '& ' may open the runner there, and only for that program
    let mut call_op = false;
    if let Some(rest) = r.strip_prefix('&') {
        if rest.starts_with([' ', '\t']) {
            r = rest.trim_start();
            call_op = true;
        }
    }
    if r.is_empty() || r.contains('\n') || r.contains('\r') {
        return false;
    }
    // Reject any shell separator, pipe, redirection, subshell, comment, or backtick anywhere in the runner.
    if r.chars().any(|c| {
        matches!(c, ';' | '&' | '|' | '>' | '<' | '`' | '$' | '(' | ')' | '#')
    }) {
        return false;
    }
    // Tokenize respecting single/double quotes (no escapes needed for valid paths).
    let mut tokens: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for ch in r.chars() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                cur.push(ch);
            }
        } else if ch == '\'' || ch == '"' {
            quote = Some(ch);
        } else if ch.is_ascii_whitespace() {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if quote.is_some() {
        return false; // unclosed quote
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    if tokens.is_empty() {
        return false;
    }
    let norm = |s: &str| s.replace('\\', "/").to_ascii_lowercase();
    let first = norm(&tokens[0]);
    // Case 1: `python` / `python3` <path/to/harness.py>
    if first == "python" || first == "python3" || first.ends_with("/python.exe") || first.ends_with("/python3") {
        if call_op || tokens.len() != 2 {
            return false;
        }
        let script = norm(&tokens[1]);
        return is_safe_path_token(&tokens[1]) && (script == "harness.py" || script.ends_with("/harness.py"));
    }
    // Case 2: the installed Rust program `[& ]'<home>/.llm_harness/bin/llm_harness[.exe]' --engine` (the call operator in PowerShell, none in a POSIX heredoc)
    // Comment (invariant): one accepted form keeps this guard and its look-alike tests simple, so a bare pipe into the program is refused although it reaches the same engine
    let installed = norm(&harness_core::engine::r2::delegate::program_path(&harness_core::engine::r2::delegate::installed_harness()));
    tokens.len() == 2 && tokens[1] == "--engine" && call_op == powershell && is_safe_path_token(&tokens[0]) && first == installed
}

/// Strictly validate that the ENTIRE shell command is a single legitimate harness script
/// invocation (PowerShell single-quoted `@'...'@ | <runner>` or POSIX single-quoted
/// `<runner> <<'DELIM'...DELIM`), rejecting chained commands, comments, and unsafe expansions.
pub fn validate_harness_shell_command(
    agent: &str,
    conversation_id: &str,
    cmd: &str,
) -> Result<(), String> {
    let mut rest = cmd.trim();
    if agent == "antigravity" {
        let expected = format!(
            "$env:LLM_HARNESS_AGENT='antigravity'; $env:LLM_HARNESS_HOST_SESSION='{conversation_id}';"
        );
        let Some(after) = rest.strip_prefix(&expected) else {
            return Err(format!(
                "Only harness script calls starting with `{expected}` are allowed in this Terminal-Only project."
            ));
        };
        rest = after.trim_start();
    } else if let Some(after) = rest
        .strip_prefix("$OutputEncoding = [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false);")
    {
        rest = after.trim_start();
    }

    // Shape A: PowerShell single-quoted here-string: `@'\n...\n'@ | <strict_harness_runner>`
    if let Some(after_open) = rest.strip_prefix("@'\r\n").or_else(|| rest.strip_prefix("@'\n")) {
        // Split on the FIRST closing `'@` at column 0 so an attacker cannot close the here-string
        // early, smuggle commands, and re-open another here-string.
        let close_pos = after_open
            .find("\r\n'@")
            .map(|p| (p, 4))
            .or_else(|| after_open.find("\n'@").map(|p| (p, 3)))
            .or_else(|| if after_open.starts_with("'@") { Some((0, 2)) } else { None });
        let Some((pos, len)) = close_pos else {
            return Err("Malformed PowerShell here-string: missing closing `'@`.".to_string());
        };
        let tail = after_open[pos + len..].trim_start();
        let Some(runner) = tail.strip_prefix('|') else {
            return Err("Chained or trailing shell syntax after `'@` is forbidden; only `| <harness>` is allowed.".to_string());
        };
        if is_strict_harness_runner(runner, true) {
            return Ok(());
        }
        return Err(format!("Only a single harness call is allowed after `|` (no chaining, redirection, or comments): exactly  {} ; a pipe into the Rust program without --engine reaches a separate runner with its own state.", harness_core::engine::r2::delegate::harness_runner(&harness_core::engine::r2::delegate::installed_harness())));
    }

    // Shape B: POSIX single-quoted heredoc: `<strict_harness_runner> <<'DELIM'\n...\nDELIM`
    if let Some(first_nl) = rest.find('\n') {
        let first_line = rest[..first_nl].trim_end_matches('\r').trim();
        let body_and_end = &rest[first_nl + 1..];
        if let Some((runner_part, delim_part)) = first_line.split_once("<<'") {
            if let Some(delim) = delim_part.strip_suffix('\'') {
                if !delim.is_empty()
                    && delim.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                    && is_strict_harness_runner(runner_part, false)
                {
                    // Find the FIRST line matching `delim` and ensure NOTHING trails after it.
                    let mut lines = body_and_end.lines();
                    let mut found_delim = false;
                    for line in lines.by_ref() {
                        if line.trim_end_matches('\r') == delim {
                            found_delim = true;
                            break;
                        }
                    }
                    if found_delim && lines.all(|l| l.trim().is_empty()) {
                        return Ok(());
                    }
                    return Err("Trailing commands after heredoc delimiter are forbidden.".to_string());
                }
            }
        }
    }

    Err("Only a single-quoted harness script (`@'...'@ | <harness>` or `<harness> <<'EOF'...EOF`) is allowed; chained commands, comments, and arbitrary shell calls are denied.".to_string())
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

/// Notes this chat's transcript for @SAID from a prompt hook's input; silent, and nothing for a host whose transcript field is not confirmed.
pub fn note_prompt_from_payload(agent: &str, v: &Value, sid: &str) {
    // Comment (constraint): Claude Code puts a UserPromptSubmit hook's output into the chat, so this prints nothing and swallows every failure; only Claude Code's transcript_path is confirmed (leader PM-327), so no other host's field is guessed
    if agent != "claude-code" {
        return;
    }
    if let Some(t) = v["transcript_path"].as_str() {
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = harness_core::engine::r3::said::note_prompt(sid, t, at);
    }
}

/// Evaluate `--hook-turn <agent>`: implements the silent-by-default Antigravity PreInvocation
/// policy (silent on `continues` and bound Turn 2+ unless fresh, `HOST TRIM`, or desk run occurred).
pub fn evaluate_new_turn_hook(
    agent: &str,
    workspace: &str,
    sid: &str,
    turn_out: &str,
) -> Option<Value> {
    let first_line = turn_out.lines().next().unwrap_or("");
    if first_line.contains(" continues") {
        return None;
    }
    if agent == "antigravity" {
        let fresh = first_line.contains("AGENT TURN 1 ") || turn_out.contains("harness session: none yet");
        let compacted = turn_out.contains("HOST TRIM");
        if !fresh && !compacted {
            if let Some(idx) = turn_out.find("=== THE USER RAN AT THEIR TERMINAL") {
                let news = turn_out[idx..].trim();
                return Some(json!({
                    "injectSteps": [{"systemMessage": {"systemMessage": news, "metadata": {"source": "llm-harness"}}}]
                }));
            }
            return None;
        }
    }
    let runner = harness_core::engine::r2::delegate::harness_runner(&harness_core::engine::r2::delegate::installed_harness());
    let call = if agent == "antigravity" {
        format!("$env:LLM_HARNESS_AGENT='antigravity'; $env:LLM_HARNESS_HOST_SESSION='{sid}'; @'<script>'@ | {runner}")
    } else {
        format!("@'<script>'@ | {runner}")
    };
    let ctx = format!(
        "MODE: auto-shell (this folder is a Terminal-Only project: {workspace})\n{turn_out}\nWork only through the harness (host session: {sid}): every terminal action is ONE script piped into it, exactly as  {call}"
    );
    if agent == "antigravity" {
        Some(json!({
            "injectSteps": [{"systemMessage": {"systemMessage": ctx, "metadata": {"source": "llm-harness"}}}]
        }))
    } else {
        Some(json!({
            "hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "additionalContext": ctx}
        }))
    }
}

/// True when `dir` (or any ancestor) is a Terminal-Only project (holds a memory folder under either name of harness_core::storage::MEMORY_DIRS).
/// Non-Terminal-Only projects must always pass through untouched when user-level hooks are installed.
pub fn is_terminal_only_project(dir: &Path) -> bool {
    find_terminal_only_root(dir).is_some()
}

/// Walk `dir` and its ancestors to find the nearest Terminal-Only project root.
pub fn find_terminal_only_root(dir: &Path) -> Option<PathBuf> {
    root_below(dir, user_home().as_deref())
}

fn user_home() -> Option<PathBuf> {
    ["USERPROFILE", "HOME"].iter().filter_map(std::env::var_os).find(|v| !v.is_empty()).map(PathBuf::from)
}



/// The nearest folder at or above dir with a memory folder under either name, leaving out the home folder itself and an install.
fn root_below(dir: &Path, home: Option<&Path>) -> Option<PathBuf> {
    // Comment (decision): PM-445: the one root finder of the hooks, harness_project.py harness_root's port, which also counts a folder whose git repository holds the harness's state (.git/llm_harness, a worktree's own or its main one); this one did not, so in such a folder the Antigravity hooks let every tool through
    harness_core::engine::r2::hookreach::project_root(dir, home.unwrap_or(Path::new("")))
}

/// Resolve the real workspace path for host hook invocations (`--hook-turn`, `--hook-pretool`):
/// Antigravity often spawns user-level hooks with cwd=`~/.gemini/config`, passing the real
/// workspace in JSON fields (`workspace`, `cwd`, `workspacePaths[0]`, `workspaceRoots[0]`, `projectDir`).
// Comment (constraint): Antigravity's own name for the list is workspacePaths, as host_payload.py reads it; without it a call that carried only that was refused as one from outside every project (2026-12-28)
pub fn resolve_hook_workspace(payload: &Value, fallback_cwd: &Path) -> PathBuf {
    let candidates = [
        payload.get("workspace").and_then(|v| v.as_str()),
        payload.get("cwd").and_then(|v| v.as_str()),
        payload.get("projectDir").and_then(|v| v.as_str()),
        payload
            .get("workspacePaths")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|v| v.as_str()),
        payload
            .get("workspaceRoots")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|v| v.as_str()),
    ];
    for c in candidates.into_iter().flatten() {
        let trimmed = c.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if let Some(root) = find_terminal_only_root(&p) {
                return root;
            }
            return p;
        }
    }
    find_terminal_only_root(fallback_cwd).unwrap_or_else(|| fallback_cwd.to_path_buf())
}

/// Write zero-Python native Rust hook configuration (`--hook-pretool` + `--hook-turn`)
/// matching Antigravity's real `~/.gemini/config/hooks.json` (`llm-harness` named entry)
/// and Claude Code's `~/.claude/settings.json` schema, backing up any existing file first.
pub fn install_host_hooks(
    home_or_root: &Path,
    agent: &str,
    bin_path: &str,
) -> Result<PathBuf, String> {
    let bin = bin_path.trim();
    if bin.is_empty() {
        return Err("hook installer requires a non-empty llm_harness binary path".to_string());
    }
    let pretool_cmd = format!("\"{bin}\" --hook-pretool {agent}");
    let turn_cmd = format!("\"{bin}\" --hook-turn {agent}");
    let stop_cmd = format!("\"{bin}\" --hook-stop {agent}");
    // Comment (decision): Antigravity native hooks.json supports Stop (rootConversationId/conversationId) as of Dec 2026, so register --hook-stop for both Antigravity and Claude Code so desk tabs flip immediately to CHAT DONE
    let (target, patch) = match agent.trim().to_ascii_lowercase().as_str() {
        "antigravity" => (
            home_or_root.join(".gemini").join("config").join("hooks.json"),
            json!({
                "llm-harness": {
                    "PreInvocation": [{"type": "command", "command": turn_cmd}],
                    "PreToolUse": [{"matcher": "*", "hooks": [{"type": "command", "command": pretool_cmd}]}],
                    "Stop": [{"type": "command", "command": stop_cmd}]
                }
            }),
        ),
        "claude-code" | "claude" => (
            home_or_root.join(".claude").join("settings.json"),
            json!({
                "hooks": {
                    "PreToolUse": [{"matcher": "*", "hooks": [claude_hook(bin, "--hook-pretool", agent, 15, true)]}],
                    "UserPromptSubmit": [{"hooks": [claude_hook(bin, "--hook-turn", agent, 30, true)]}],
                    "SessionStart": [{"matcher": "compact", "hooks": [claude_hook(bin, "--hook-compact", agent, 30, false)]}],
                    "Stop": [{"hooks": [claude_hook(bin, "--hook-stop", agent, 15, false)]}]
                }
            }),
        ),
        other => {
            return Err(format!(
                "unsupported hook agent '{other}' (expected antigravity or claude-code)"
            ))
        }
    };

    let mut existing: Value = if target.is_file() {
        let bak = target.with_extension("json.llm_harness-backup");
        let _ = fs::copy(&target, &bak);
        fs::read_to_string(&target)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| json!({}))
    } else {
        json!({})
    };
    let is_claude = matches!(agent.trim().to_ascii_lowercase().as_str(), "claude-code" | "claude");
    if is_claude {
        merge_dedup_claude_hooks(&mut existing, bin, agent);
        // Comment (decision): Claude Code runs hooks from both settings.json and settings.local.json; strip duplicate harness hooks from the sibling local file while keeping all non-harness settings and hooks untouched
        strip_local_harness_hooks(&target.with_file_name("settings.local.json"))?;
    } else if let (Some(dst_obj), Some(src_obj)) = (existing.as_object_mut(), patch.as_object()) {
        for (k, v) in src_obj {
            dst_obj.insert(k.clone(), v.clone());
        }
    }
    let body = serde_json::to_string_pretty(&existing)
        .map_err(|e| format!("serialize hooks JSON failed: {e}"))?;
    write_atomic(&target, body.as_bytes())?;
    Ok(target)
}

/// One Claude Code hook that starts the harness itself, with no shell between, matching install_hooks.py's timeout and fail-closed settings.
// Comment (constraint): a hook given as one command line runs through a shell, which on Windows is Git's bash.exe; on 2026-12-29 every new bash hung (a stuck msys process kept bad shared state alive), so each message waited 30 s and commands never started. `args` makes Claude Code start the program itself
fn claude_hook(bin: &str, flag: &str, agent: &str, timeout: u64, block: bool) -> Value {
    let mut h = json!({"type": "command", "command": bin, "args": [flag, agent], "timeout": timeout});
    if block {
        h["onFailure"] = json!("block");
    }
    h
}

/// Count or convert harness hooks written as one command line (`"<bin>" --hook-<which> <agent>`); used to flag outdated shell-wrapped hooks.
fn start_hooks_directly(settings: &mut Value) -> usize {
    let mut changed = 0;
    let Some(events) = settings.get_mut("hooks").and_then(Value::as_object_mut) else {
        return 0;
    };
    for entry in events.values_mut().filter_map(Value::as_array_mut).flatten() {
        let Some(items) = entry.get_mut("hooks").and_then(Value::as_array_mut) else {
            continue;
        };
        for item in items.iter_mut().filter(|i| i.get("args").is_none()) {
            let Some(line) = item.get("command").and_then(Value::as_str).map(String::from) else {
                continue;
            };
            let Some((bin, rest)) = line.trim().strip_prefix('"').and_then(|l| l.split_once('"')) else {
                continue;
            };
            let args: Vec<&str> = rest.split_whitespace().collect();
            if bin.contains("llm_harness") && args.len() == 2 && args[0].starts_with("--hook-") {
                item["command"] = json!(bin);
                item["args"] = json!(args);
                changed += 1;
            }
        }
    }
    changed
}

/// Strip only llm_harness hooks from a Claude settings JSON object, preserving every other setting and hook; returns the number of removed hook items.
fn strip_claude_harness_hooks(settings: &mut Value) -> usize {
    let mut removed = 0;
    let Some(root) = settings.as_object_mut() else {
        return 0;
    };
    let mut drop_hooks = false;
    if let Some(hooks_obj) = root.get_mut("hooks").and_then(Value::as_object_mut) {
        let mut empty_events: Vec<String> = Vec::new();
        for (event, entries) in hooks_obj.iter_mut() {
            let Some(arr) = entries.as_array_mut() else {
                continue;
            };
            let mut kept: Vec<Value> = Vec::with_capacity(arr.len());
            for mut el in arr.drain(..) {
                if let Some(inner) = el.get_mut("hooks").and_then(Value::as_array_mut) {
                    let before = inner.len();
                    inner.retain(|h| !hook_item_is_llm_harness(h));
                    removed += before - inner.len();
                    if !inner.is_empty() {
                        kept.push(el);
                    }
                } else if hook_item_is_llm_harness(&el) {
                    removed += 1;
                } else {
                    kept.push(el);
                }
            }
            if kept.is_empty() {
                empty_events.push(event.clone());
            } else {
                *arr = kept;
            }
        }
        for ev in empty_events {
            hooks_obj.remove(&ev);
        }
        drop_hooks = hooks_obj.is_empty();
    }
    if drop_hooks {
        root.remove("hooks");
    }
    removed
}

/// Remove duplicate llm_harness hooks from a sibling `settings.local.json`, leaving it untouched when absent, unreadable, or free of harness hooks.
fn strip_local_harness_hooks(file: &Path) -> Result<usize, String> {
    let Some(mut settings) = fs::read_to_string(file).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()) else {
        return Ok(0);
    };
    let removed = strip_claude_harness_hooks(&mut settings);
    if removed > 0 {
        let _ = fs::copy(file, file.with_extension("json.llm_harness-backup"));
        let body = serde_json::to_string_pretty(&settings).map_err(|e| format!("serialize hooks JSON failed: {e}"))?;
        write_atomic(file, body.as_bytes())?;
    }
    Ok(removed)
}

fn is_llm_harness_hook_command(cmd: &str) -> bool {
    let low = cmd.replace('\\', "/").to_ascii_lowercase();
    low.contains("auto_shell_hook.cmd")
        || low.contains("auto_shell_hook.ps1")
        || low.contains("auto_shell_hook.sh")
        || low.contains("new_turn_hook.py")
        || low.contains("pretooluse_hook.py")
        || low.contains("compact_hook.py")
        || low.contains("turn_end_hook.py")
        || low.contains("sessionstart_hook.py")
        || low.contains("userpromptsubmit_hook.py")
        || low.contains("--hook-pretool")
        || low.contains("--hook-turn")
        || low.contains("--hook-compact")
        || low.contains("--hook-stop")
        || low.contains("harness.py")
        || low.contains("llm_harness")
}

fn hook_item_is_llm_harness(h: &Value) -> bool {
    if h.get("command")
        .and_then(|v| v.as_str())
        .map(is_llm_harness_hook_command)
        .unwrap_or(false)
    {
        return true;
    }
    // Comment (decision): legacy Windows Claude Code hooks use `"command": "cmd"` with `auto_shell_hook.cmd` inside `"args"`
    if let Some(args) = h.get("args").and_then(|v| v.as_array()) {
        if args.iter().any(|a| a.as_str().map(is_llm_harness_hook_command).unwrap_or(false)) {
            return true;
        }
    }
    false
}

/// Replace any existing Python or Rust llm_harness hook entries in Claude Code `settings.json`
/// with the four direct native Rust hooks (PreToolUse, UserPromptSubmit, SessionStart compact, Stop)
/// and the PowerShell-tool env switch, preserving non-harness hooks and settings.
fn merge_dedup_claude_hooks(existing: &mut Value, bin: &str, agent: &str) {
    if !existing.is_object() {
        *existing = json!({});
    }
    strip_claude_harness_hooks(existing);
    let root = existing.as_object_mut().unwrap();
    let hooks_val = root.entry("hooks").or_insert_with(|| json!({}));
    if !hooks_val.is_object() {
        *hooks_val = json!({});
    }
    let hooks_obj = hooks_val.as_object_mut().unwrap();
    let pre = hooks_obj
        .entry("PreToolUse")
        .or_insert_with(|| json!([]))
        .as_array_mut();
    if let Some(arr) = pre {
        arr.push(json!({"matcher": "*", "hooks": [claude_hook(bin, "--hook-pretool", agent, 15, true)]}));
    }
    let turn = hooks_obj
        .entry("UserPromptSubmit")
        .or_insert_with(|| json!([]))
        .as_array_mut();
    if let Some(arr) = turn {
        arr.push(json!({"hooks": [claude_hook(bin, "--hook-turn", agent, 30, true)]}));
    }
    let compact = hooks_obj
        .entry("SessionStart")
        .or_insert_with(|| json!([]))
        .as_array_mut();
    if let Some(arr) = compact {
        arr.push(json!({"matcher": "compact", "hooks": [claude_hook(bin, "--hook-compact", agent, 30, false)]}));
    }
    let stop = hooks_obj
        .entry("Stop")
        .or_insert_with(|| json!([]))
        .as_array_mut();
    if let Some(arr) = stop {
        arr.push(json!({"hooks": [claude_hook(bin, "--hook-stop", agent, 15, false)]}));
    }
    let env_val = root.entry("env").or_insert_with(|| json!({}));
    if let Some(env_obj) = env_val.as_object_mut() {
        env_obj.entry("CLAUDE_CODE_USE_POWERSHELL_TOOL").or_insert_with(|| json!("1"));
    }
}

/// Extract host conversation/session ID from an Antigravity (native/portable) or Claude Code Stop payload
/// and stamp `ended_at` in the workspace's `agent_turn.json` so desk tabs flip immediately to `CHAT DONE`.
pub fn record_hook_stop(workspace: &Path, payload: &Value, now_secs: f64) -> bool {
    let sid = payload
        .get("rootConversationId")
        .or_else(|| payload.get("conversationId"))
        .or_else(|| payload.get("session_id"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let Some(sid) = sid else {
        return false;
    };
    let state_dir = harness_core::storage::own_state_dir(workspace);
    let _ = harness_core::storage::make_dirs(&state_dir);
    let turn_path = state_dir.join("agent_turn.json");
    let mut data: Value = fs::read_to_string(&turn_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .filter(|v: &Value| v.is_object())
        .unwrap_or_else(|| json!({}));
    if !data.get("hosts").map_or(false, Value::is_object) {
        data["hosts"] = json!({});
    }
    let hosts = data["hosts"].as_object_mut().unwrap();
    let rec = hosts.entry(sid.to_string()).or_insert_with(|| json!({}));
    if !rec.is_object() {
        *rec = json!({});
    }
    rec["ended_at"] = json!(now_secs);
    fs::write(&turn_path, serde_json::to_string_pretty(&data).unwrap_or_default()).is_ok()
}

/// Inspect whether native Rust hooks (including Stop) are installed for a given host platform.
/// Returns `(short_status_badge, human_detail)`.
pub fn host_hook_status(home_or_root: &Path, agent: &str) -> (String, String) {
    match agent.trim().to_ascii_lowercase().as_str() {
        "antigravity" => {
            let path = home_or_root.join(".gemini").join("config").join("hooks.json");
            let Ok(raw) = fs::read_to_string(&path) else {
                return ("not installed".into(), format!("No hooks file at {}. Press Enter to install Antigravity hooks.", path.display()));
            };
            let Ok(v) = serde_json::from_str::<Value>(&raw) else {
                return ("invalid".into(), format!("Could not parse {}. Press Enter to reinstall.", path.display()));
            };
            let lh = &v["llm-harness"];
            let has_turn = lh["PreInvocation"].to_string().contains("--hook-turn");
            let has_pre = lh["PreToolUse"].to_string().contains("--hook-pretool");
            let has_stop = lh["Stop"].to_string().contains("--hook-stop");
            if has_turn && has_pre && has_stop {
                ("installed".into(), format!("Active in {} (PreInvocation, PreToolUse, Stop). Press Enter to reinstall.", path.display()))
            } else if has_turn || has_pre || has_stop {
                ("outdated".into(), format!("Partial hooks in {} (missing {}). Press Enter to update.", path.display(), if !has_stop { "Stop" } else { "native hooks" }))
            } else {
                ("not installed".into(), format!("No llm-harness entry in {}. Press Enter to install.", path.display()))
            }
        }
        "claude-code" | "claude" => {
            let path = home_or_root.join(".claude").join("settings.json");
            let Ok(raw) = fs::read_to_string(&path) else {
                return ("not installed".into(), format!("No settings file at {}. Press Enter to install Claude Code hooks.", path.display()));
            };
            let Ok(v) = serde_json::from_str::<Value>(&raw) else {
                return ("invalid".into(), format!("Could not parse {}. Press Enter to reinstall.", path.display()));
            };
            let h = &v["hooks"];
            let has_pre = h["PreToolUse"].to_string().contains("--hook-pretool");
            let has_turn = h["UserPromptSubmit"].to_string().contains("--hook-turn");
            let has_compact = h["SessionStart"].to_string().contains("--hook-compact");
            let has_stop = h["Stop"].to_string().contains("--hook-stop");
            let local_dups = fs::read_to_string(path.with_file_name("settings.local.json"))
                .ok()
                .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                .map(|mut lv| strip_claude_harness_hooks(&mut lv) > 0)
                .unwrap_or(false);
            if start_hooks_directly(&mut v.clone()) > 0 {
                ("outdated".into(), format!("Hooks in {} run through a shell, which can hang. Press Enter to start them directly.", path.display()))
            } else if local_dups {
                ("outdated".into(), format!("Duplicate harness hooks also sit in {}. Press Enter to deduplicate.", path.with_file_name("settings.local.json").display()))
            } else if has_pre && has_turn && has_compact && has_stop {
                ("installed".into(), format!("Active in {} (PreToolUse, UserPromptSubmit, SessionStart compact, Stop). Press Enter to reinstall.", path.display()))
            } else if has_pre || has_turn || has_compact || has_stop || raw.contains("auto_shell_hook") || raw.contains("harness.py") {
                ("outdated".into(), format!("Older or partial hooks in {}. Press Enter to update and deduplicate.", path.display()))
            } else {
                ("not installed".into(), format!("No llm-harness hooks in {}. Press Enter to install.", path.display()))
            }
        }
        other => ("unknown".into(), format!("Unsupported agent '{other}'.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_hook_installed_for_antigravity_and_records_ended_at() {
        let tmp = std::env::temp_dir().join(format!("to-stop-hook-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let _ = fs::create_dir_all(tmp.join(".llm_harness"));
        let hooks_file = install_host_hooks(&tmp, "antigravity", "C:/bin/llm_harness.exe").unwrap();
        let cfg: Value = serde_json::from_str(&fs::read_to_string(&hooks_file).unwrap()).unwrap();
        assert_eq!(cfg["llm-harness"]["Stop"][0]["command"], "\"C:/bin/llm_harness.exe\" --hook-stop antigravity");
        assert_eq!(host_hook_status(&tmp, "antigravity").0, "installed");
        assert_eq!(host_hook_status(&tmp, "claude-code").0, "not installed");

        let payload = json!({
            "hookEventName": "Stop",
            "conversationId": "sub-1",
            "rootConversationId": "root-conv-123",
            "fullyIdle": true
        });
        assert!(record_hook_stop(&tmp, &payload, 1798000123.5));
        let turn_path = harness_core::storage::own_state_dir(&tmp).join("agent_turn.json");
        let saved: Value = serde_json::from_str(&fs::read_to_string(&turn_path).unwrap()).unwrap();
        assert_eq!(saved["hosts"]["root-conv-123"]["ended_at"], json!(1798000123.5));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn the_prompt_hook_notes_claude_codes_transcript_and_no_other_hosts() {
        let root = std::env::temp_dir().join(format!("hook-said-{}", std::process::id()));
        let prev = std::env::var("LLM_HARNESS_HOME").ok();
        std::env::set_var("LLM_HARNESS_HOME", &root);
        let v = json!({"session_id": "s-1", "transcript_path": "/p/s-1.jsonl", "prompt": "hi", "hook_event_name": "UserPromptSubmit"});
        note_prompt_from_payload("codex", &v, "s-1");
        assert!(!root.join("said").join("s-1.json").exists(), "no other host's field is guessed");
        note_prompt_from_payload("claude-code", &v, "s-1");
        let rec: Value = serde_json::from_str(&std::fs::read_to_string(root.join("said").join("s-1.json")).unwrap()).unwrap();
        assert_eq!(rec["transcript"], "/p/s-1.jsonl");
        assert!(!rec.to_string().contains("hi\""), "the prompt's text is never kept: {rec}");
        let _ = std::fs::remove_dir_all(&root);
        match prev {
            Some(p) => std::env::set_var("LLM_HARNESS_HOME", p),
            None => std::env::remove_var("LLM_HARNESS_HOME"),
        }
    }

    #[test]
    fn new_turn_hook_stays_silent_on_continues_and_bound_turn_2() {
        assert!(evaluate_new_turn_hook("antigravity", "/ws", "c1", "AGENT TURN 2 continues (ev)").is_none());
        assert!(evaluate_new_turn_hook("antigravity", "/ws", "c1", "AGENT TURN 2 starts | harness session: s1").is_none());
        let turn1 = evaluate_new_turn_hook("antigravity", "/ws", "c1", "AGENT TURN 1 starts | harness session: none yet");
        assert!(turn1.is_some());
        let desk = evaluate_new_turn_hook(
            "antigravity",
            "/ws",
            "c1",
            "AGENT TURN 5 starts | harness session: s1\n=== THE USER RAN AT THEIR TERMINAL ===\n  | OK",
        )
        .unwrap();
        let msg = desk["injectSteps"][0]["systemMessage"]["systemMessage"]
            .as_str()
            .unwrap();
        assert!(msg.starts_with("=== THE USER RAN AT THEIR TERMINAL"));
        assert!(!msg.contains("MODE: auto-shell"));
    }

    #[test]
    fn blocks_command_smuggling_chaining_and_unsafe_heredocs() {
        let pfx = "$env:LLM_HARNESS_AGENT='antigravity'; $env:LLM_HARNESS_HOST_SESSION='c1';";
        // Legitimate Antigravity PowerShell invocations pass.
        let ok_py = format!("{pfx} @'\n@PING\n'@ | python 'C:\\Users\\Admin\\.llm_harness\\harness.py'");
        assert_eq!(
            evaluate_pretool("antigravity", "c1", "run_command", Some(&ok_py), None),
            HookDecision::AutoApprove
        );
        let prog = harness_core::engine::r2::delegate::program_path(&harness_core::engine::r2::delegate::installed_harness());
        let ok_rs = format!("{pfx} @'\n@PING\n'@ | & '{prog}' --engine");
        assert_eq!(
            evaluate_pretool("antigravity", "c1", "run_command", Some(&ok_rs), None),
            HookDecision::AutoApprove
        );
        // Legitimate POSIX single-quoted heredoc passes for non-Antigravity hosts.
        assert_eq!(
            evaluate_pretool("claude-code", "c1", "Bash", Some(&format!("'{prog}' --engine <<'EOF'\n@PING\nEOF")), None),
            HookDecision::AutoApprove
        );

        // Adversarial smuggling payloads MUST ALL BE DENIED.
        let bad_cases = [
            "Remove-Item important-file; # llm_harness".to_string(),
            format!("{pfx} Remove-Item important-file; # llm_harness"),
            format!("{pfx} @'\n@PING\n'@ | python 'C:\\Users\\Admin\\.llm_harness\\harness.py'; whoami"),
            format!("{pfx} @'\n@PING\n'@ | llm_harness.exe && calc.exe"),
            format!("{pfx} @'\n@PING\n'@ | llm_harness.exe | cat"),
            format!("{pfx} @'\n@PING\n'@; evil; @'\n'@ | llm_harness.exe"),
            format!("{pfx} @\"\n$(evil)\n\"@ | llm_harness.exe"),
            "llm_harness <<EOF\n$(evil)\nEOF".to_string(),
            "llm_harness <<'EOF'\n@PING\nEOF\nrm -rf /".to_string(),
            // Every look-alike of the one accepted form is refused.
            format!("{pfx} @'\n@PING\n'@ | '{prog}'"),
            format!("{pfx} @'\n@PING\n'@ | & '{prog}'"),
            format!("{pfx} @'\n@PING\n'@ | & '{prog}' --native"),
            format!("{pfx} @'\n@PING\n'@ | '{prog}' --engine"),
            format!("{pfx} @'\n@PING\n'@ | & '{prog}' --engine --native"),
            format!("{pfx} @'\n@PING\n'@ | & 'C:\\other\\bin\\llm_harness.exe' --engine"),
            format!("{pfx} @'\n@PING\n'@ | & llm_harness --engine"),
            format!("{pfx} @'\n@PING\n'@ | & python 'C:\\Users\\Admin\\.llm_harness\\harness.py'"),
            "llm_harness <<'EOF'\n@PING\nEOF".to_string(),
            format!("& '{prog}' --engine <<'EOF'\n@PING\nEOF"),
        ];
        for (idx, bad) in bad_cases.iter().enumerate() {
            let agent = if bad.starts_with("$env:") { "antigravity" } else { "claude-code" };
            let tool = if agent == "antigravity" { "run_command" } else { "Bash" };
            let dec = evaluate_pretool(agent, "c1", tool, Some(bad), None);
            assert!(
                matches!(dec, HookDecision::Deny(_)),
                "smuggling case #{idx} was NOT denied: {bad:?} -> {dec:?}"
            );
        }
    }

    #[test]
    fn installs_native_hooks_and_preserves_existing_settings() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("lh_hooks_inst_{nanos}"));
        harness_core::storage::make_dirs(dir.join(".claude")).unwrap();
        fs::write(
            dir.join(".claude").join("settings.json"),
            r#"{"permissions":{"allow":["Read"]}}"#,
        )
        .unwrap();
        let p = install_host_hooks(&dir, "claude-code", "/usr/local/bin/llm_harness").unwrap();
        let raw = fs::read_to_string(&p).unwrap();
        let saved: Value = serde_json::from_str(&raw).unwrap();
        for (event, flag, timeout, block) in [
            ("PreToolUse", "--hook-pretool", 15, true),
            ("UserPromptSubmit", "--hook-turn", 30, true),
            ("SessionStart", "--hook-compact", 30, false),
            ("Stop", "--hook-stop", 15, false),
        ] {
            assert_eq!(saved["hooks"][event][0]["hooks"][0], claude_hook("/usr/local/bin/llm_harness", flag, "claude-code", timeout, block), "{event}");
        }
        assert_eq!(saved["env"]["CLAUDE_CODE_USE_POWERSHELL_TOOL"], json!("1"));
        assert!(raw.contains("permissions"));
        assert!(dir.join(".claude").join("settings.json.llm_harness-backup").is_file());

        let ag = install_host_hooks(&dir, "antigravity", "C:/bin/llm_harness.exe").unwrap();
        assert!(ag.ends_with(Path::new(".gemini").join("config").join("hooks.json")));
        let ag_raw = fs::read_to_string(&ag).unwrap();
        assert!(ag_raw.contains("\"llm-harness\"") && ag_raw.contains("PreInvocation") && ag_raw.contains("--hook-pretool antigravity"));

        assert!(!is_terminal_only_project(&dir));
        for n in harness_core::storage::MEMORY_DIRS {
            harness_core::storage::make_dirs(dir.join(n)).unwrap();
            assert!(is_terminal_only_project(&dir), "{n}");
            assert_eq!(find_terminal_only_root(&dir.join(n)).as_deref(), Some(dir.as_path()), "{n}");
            fs::remove_dir_all(dir.join(n)).unwrap();
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn home_and_install_folders_are_never_a_project() {
        let base = std::env::temp_dir().join(format!("lh_hooks_home_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let home = base.join("home");
        harness_core::storage::make_dirs(home.join(".llm_harness").join("bin")).unwrap();
        fs::write(home.join(".llm_harness").join("harness.py"), "").unwrap();
        let plain = home.join("work").join("plain");
        harness_core::storage::make_dirs(&plain).unwrap();
        assert_eq!(root_below(&plain, Some(&home)), None, "a plain folder below a home with ~/.llm_harness is no project");
        fs::remove_file(home.join(".llm_harness").join("harness.py")).unwrap();
        assert_eq!(root_below(&plain, Some(&home)), None, "the home folder itself is never a project");
        let proj = home.join("work").join("proj");
        harness_core::storage::make_dirs(proj.join("src")).unwrap();
        for n in harness_core::storage::MEMORY_DIRS {
            harness_core::storage::make_dirs(proj.join(n)).unwrap();
            assert_eq!(root_below(&proj.join("src"), Some(&home)).as_deref(), Some(proj.as_path()), "{n}");
            fs::remove_dir_all(proj.join(n)).unwrap();
        }
        let inst = base.join("inst");
        harness_core::storage::make_dirs(inst.join(".terminal-only").join("bin")).unwrap();
        fs::write(inst.join(".terminal-only").join("bin").join(format!("llm_harness{}", std::env::consts::EXE_SUFFIX)), "").unwrap();
        assert_eq!(root_below(&inst, None), None, "a folder holding the installed program is an install");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn guards_antigravity_tools_and_approves_matching_harness_call() {
        let prog = harness_core::engine::r2::delegate::program_path(&harness_core::engine::r2::delegate::installed_harness());
        let ok_cmd = format!("$env:LLM_HARNESS_AGENT='antigravity'; $env:LLM_HARNESS_HOST_SESSION='c1'; @'\n@PING\n'@ | & '{prog}' --engine");
        assert_eq!(
            evaluate_pretool("antigravity", "c1", "run_command", Some(&ok_cmd), None),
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

    #[test]
    fn claude_code_powershell_payload_allows_exact_harness_and_denies_rest() {
        let real_ps = "@'\n@SESSION cli-redesign | redesign the terminal menu\n@GREP /is disabled in a Terminal-Only project/\n'@ | python 'C:\\Users\\Admin\\.llm_harness\\harness.py'";
        let dec = evaluate_pretool("claude-code", "cc-1", "PowerShell", Some(real_ps), None);
        assert_eq!(dec, HookDecision::AutoApprove);
        let out = format_hook_json("claude-code", &dec);
        assert_eq!(out["hookSpecificOutput"]["permissionDecision"], "allow");

        let prog = harness_core::engine::r2::delegate::program_path(&harness_core::engine::r2::delegate::installed_harness());
        let real_ps_utf8 = format!("$OutputEncoding = [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); @'\n@PING\n'@ | & '{prog}' --engine");
        assert_eq!(
            evaluate_pretool("claude-code", "cc-1", "PowerShell", Some(&real_ps_utf8), None),
            HookDecision::AutoApprove
        );

        assert!(matches!(
            evaluate_pretool("claude-code", "cc-1", "PowerShell", Some("Get-ChildItem"), None),
            HookDecision::Deny(_)
        ));
        let smuggled = format!("{real_ps}; whoami");
        assert!(matches!(
            evaluate_pretool("claude-code", "cc-1", "PowerShell", Some(&smuggled), None),
            HookDecision::Deny(_)
        ));
        match evaluate_pretool("claude-code", "cc-1", "Read", None, Some("D:/proj/a.rs")) {
            HookDecision::Deny(reason) => {
                assert!(reason.contains("Tool 'Read' is disabled"));
                assert!(!reason.contains(".system_generated/steps"), "Claude Code refusal must not cite Antigravity path: {reason}");
            }
            other => panic!("expected Deny for Read, got {other:?}"),
        }
    }

    #[test]
    fn install_host_hooks_deduplicates_old_and_repeated_claude_hooks() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("lh_hooks_dedup_{nanos}"));
        harness_core::storage::make_dirs(dir.join(".claude")).unwrap();
        let existing = json!({
            "permissions": {"allow": ["Read"]},
            "hooks": {
                "PreToolUse": [
                    {"matcher": "*", "hooks": [{"type": "command", "command": "python C:/Users/Admin/.llm_harness/pretooluse_hook.py claude-code"}]},
                    {"matcher": "WebFetch", "hooks": [{"type": "command", "command": "my-custom-guard"}]}
                ],
                "UserPromptSubmit": [
                    {"hooks": [{"type": "command", "command": "python C:/Users/Admin/.llm_harness/harness.py --new-turn claude-code"}]}
                ],
                "SessionStart": [
                    {"matcher": "compact", "hooks": [{"type": "command", "command": "cmd", "args": ["/d", "/q", "/c", "C:\\Users\\Admin\\.llm_harness\\auto_shell_hook.cmd", "compact"]}]}
                ],
                "Stop": [
                    {"hooks": [{"type": "command", "command": "cmd", "args": ["/d", "/q", "/c", "C:\\Users\\Admin\\.llm_harness\\auto_shell_hook.cmd", "stop"]}]}
                ],
                "Notification": [
                    {"hooks": [{"type": "command", "command": "notify-send done"}]}
                ]
            }
        });
        fs::write(
            dir.join(".claude").join("settings.json"),
            serde_json::to_string_pretty(&existing).unwrap(),
        )
        .unwrap();

        let p = install_host_hooks(&dir, "claude-code", "C:/Users/Admin/.llm_harness/bin/llm_harness.exe").unwrap();
        let _ = install_host_hooks(&dir, "claude-code", "C:/Users/Admin/.llm_harness/bin/llm_harness.exe").unwrap();
        let saved: Value = serde_json::from_str(&fs::read_to_string(&p).unwrap()).unwrap();
        let hooks = saved["hooks"].as_object().unwrap();
        let compact = hooks["SessionStart"].as_array().unwrap();
        assert_eq!(compact.len(), 1, "expected stale SessionStart replaced by 1 native compact hook, got {compact:?}");
        assert!(compact[0].to_string().contains("--hook-compact") && !compact[0].to_string().contains("auto_shell_hook.cmd"));
        let stop = hooks["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 1, "expected stale Stop auto_shell_hook.cmd replaced by 1 native Stop hook, got {stop:?}");
        assert!(stop[0].to_string().contains("--hook-stop") && !stop[0].to_string().contains("auto_shell_hook.cmd"));
        assert!(hooks.contains_key("Notification"), "non-harness user hook should be preserved");
        let pre = hooks["PreToolUse"].as_array().unwrap();
        assert_eq!(pre.len(), 2, "expected user custom hook + 1 native PreToolUse hook, got {pre:?}");
        let turn = hooks["UserPromptSubmit"].as_array().unwrap();
        assert_eq!(turn.len(), 1, "expected exactly 1 UserPromptSubmit hook, got {turn:?}");
        assert!(turn[0].to_string().contains("--hook-turn"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn harness_hooks_never_run_through_a_shell_and_local_duplicates_are_stripped() {
        let dir = std::env::temp_dir().join(format!("lh_hooks_direct_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        harness_core::storage::make_dirs(dir.join(".claude")).unwrap();
        let bin = r"C:\Users\A B\.llm_harness\bin\llm_harness.exe";
        let old = json!({"permissions": {"deny": ["Read"]}, "hooks": {
            "PreToolUse": [{"matcher": "*", "hooks": [{"type": "command", "command": format!("\"{bin}\" --hook-pretool claude-code"), "timeout": 30}]}],
            "Notification": [{"hooks": [{"type": "command", "command": "\"my tool\" --hook-me now"}]}]
        }});
        let shared = dir.join(".claude").join("settings.json");
        let local = dir.join(".claude").join("settings.local.json");
        fs::write(&shared, old.to_string()).unwrap();
        fs::write(&local, old.to_string()).unwrap();
        assert_eq!(host_hook_status(&dir, "claude-code").0, "outdated");

        install_host_hooks(&dir, "claude-code", bin).unwrap();
        assert_eq!(host_hook_status(&dir, "claude-code").0, "installed");
        let read = |f: &Path| serde_json::from_str::<Value>(&fs::read_to_string(f).unwrap()).unwrap();
        assert_eq!(read(&shared)["hooks"]["PreToolUse"][0]["hooks"][0], claude_hook(bin, "--hook-pretool", "claude-code", 15, true));
        let want = json!({"permissions": {"deny": ["Read"]}, "hooks": {
            "Notification": [{"hooks": [{"type": "command", "command": "\"my tool\" --hook-me now"}]}]
        }});
        assert_eq!(read(&local), want, "duplicate harness hook stripped from settings.local.json while keeping permissions and other hooks");
        let _ = fs::remove_dir_all(&dir);
    }
}
