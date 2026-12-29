// /llm_harness/rust/crates/harness-core/src/engine/r2/hookpretool.rs
//! G5 of tests/hook_parity_test.py: the Claude Code and Codex PreToolUse check, decided and worded as adapters/claude-code/pretooluse_hook.py does it, so a refused call tells the chat which file or what in the command is wrong and the exact call to send.

use super::hookturn::{call_form, harness_path, program_path, HookOut};
use super::hookreach::{project_root, reached_project, unreachable_project};
use regex::Regex;
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};

/// Past this a Windows command line cannot start (32767 less room for the host's own part), as WINDOWS_CMD_MAX.
pub const WINDOWS_CMD_MAX: usize = 32767 - 1000;

fn home() -> PathBuf {
    ["USERPROFILE", "HOME"].iter().filter_map(std::env::var_os).find(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_default()
}

/// os.path.normcase(os.path.abspath(p)): made absolute against the process's folder, . and .. folded, and on Windows lower case with backslashes.
pub fn norm_path(p: &str) -> String {
    let pb = Path::new(p);
    let full = if pb.is_absolute() { pb.to_path_buf() } else { std::env::current_dir().unwrap_or_default().join(pb) };
    let mut out = PathBuf::new();
    for c in full.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            o => out.push(o.as_os_str()),
        }
    }
    let s = out.to_string_lossy().into_owned();
    if cfg!(windows) { s.replace('/', "\\").to_lowercase() } else { s }
}

/// Why a shell command is not the one allowed harness call, or "" when it is (pretooluse_hook.py allowed_command, without Antigravity's prefix).
pub fn allowed_command(cmd: &str, harness: &str) -> String {
    let n = cmd.chars().count() + cmd.matches('"').count();
    if cfg!(windows) && n > WINDOWS_CMD_MAX {
        return format!("the script is {} characters, too long for one Windows command line (the host cannot start a call past about {WINDOWS_CMD_MAX}): split it into scripts sent one after another, each under about 30,000 characters; their edits apply in order, and only the last needs the @RUN checks and the @GIT_COMMIT", cmd.chars().count());
    }
    let whole = Regex::new(r"^\s*@'\r?\n(?s:(.*?))\r?\n'@[ \t]*\|[ \t]*([^\r\n]*?)\s*$").unwrap();
    let Some(m) = whole.captures(cmd) else { return "the command is not one here-string piped into the harness".into() };
    let (body, runner) = (m.get(1).map_or("", |x| x.as_str()), m.get(2).map_or("", |x| x.as_str()));
    // Comment (invariant): a line starting with '@ ends a PowerShell here-string early, and whatever follows would run as a second command
    if body.split('\n').any(|l| l.trim_start_matches('\r').starts_with("'@")) {
        return "a line inside the script starts with '@, which would end the here-string early (for a here-string the script writes or runs, write \x40\x40HSEND\x40\x40 at that line's start: the harness turns it back into '@)".into();
    }
    // Comment (decision): owner 2026-12-22: exactly two forms follow the pipe: the installed Rust program with --engine as its one argument, and python with the installed harness.py
    if let Some(rs) = Regex::new(r"^&[ \t]+'([^'\r\n]+)'[ \t]+--engine$").unwrap().captures(runner) {
        return if norm_path(&rs[1]) != norm_path(&program_path(harness)) { "that is not the installed harness program".into() } else { String::new() };
    }
    if Regex::new(r"(?i)llm_harness(\.exe)?'?(?:[ \t]|$)").unwrap().is_match(runner) {
        return "the Rust program takes a script only as  & '<its installed path>' --engine  (a pipe into it without --engine reaches a separate runner that keeps its own state)".into();
    }
    let Some(py) = Regex::new(r"^(\S+)[ \t]+'([^'\r\n]+)'$").unwrap().captures(runner) else { return "the command is not one here-string piped into the harness".into() };
    if !["python", "python3"].contains(&py[1].to_lowercase().as_str()) {
        return "Python must be named python (found on the PATH), not given by path".into();
    }
    if norm_path(&py[2]) != norm_path(harness) {
        return "that is not the installed harness".into();
    }
    String::new()
}

/// Whether a path is Claude Code's own background-task output (<temp>/.../claude.../tasks/<id>.output), which a chat may read (task_output).
pub fn task_output(path: &str) -> bool {
    if path.is_empty() {
        return false;
    }
    let real = |p: &Path| std::fs::canonicalize(p).map(|x| x.to_string_lossy().into_owned()).unwrap_or_else(|_| norm_path(&p.to_string_lossy()));
    let low = |s: String| if cfg!(windows) { s.to_lowercase() } else { s };
    let (full, temp) = (low(real(Path::new(path))), low(real(&std::env::temp_dir())));
    let sep = std::path::MAIN_SEPARATOR;
    let parts: Vec<&str> = full.split(['/', '\\']).collect();
    let skip = temp.split(['/', '\\']).count();
    full.starts_with(&format!("{temp}{sep}")) && full.ends_with(".output") && parts.len() > 2 && parts[parts.len() - 2] == "tasks" && parts.iter().skip(skip).any(|p| p.contains("claude"))
}

fn decide(agent: &str, tool: &str, sid: &str, kind: &str, reason: &str) -> HookOut {
    if let Some(log) = std::env::var_os("LLM_HARNESS_HOOK_LOG").filter(|v| !v.is_empty()) {
        use std::io::Write;
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
            let _ = writeln!(f, "{}", json!({"time": t, "host": agent, "decision": kind, "tool": tool, "session_id": sid}));
        }
    }
    HookOut { code: 0, stdout: json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": kind, "permissionDecisionReason": reason}}).to_string(), stderr: String::new() }
}

/// The PreToolUse hook for claude-code and codex (pretooluse_hook.py main).
pub fn pretool_hook(agent: &str, data: &Value, cwd_now: &Path) -> HookOut {
    let s = |k: &str| data.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let h = home();
    let cwd = Some(s("cwd")).filter(|c| !c.is_empty()).map(PathBuf::from).unwrap_or_else(|| cwd_now.to_path_buf());
    let hh = std::env::var_os("LLM_HARNESS_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| h.join(".llm_harness"));
    let root = project_root(&cwd, &h)
        .or_else(|| project_root(cwd_now, &h))
        .or_else(|| unreachable_project(&cwd, &hh));
    let (tool, sid) = (s("tool_name"), s("session_id"));
    let tin = data.get("tool_input").cloned().unwrap_or(Value::Null);
    let harness = harness_path();
    let call = call_form(&harness.replace('\\', "/"));
    let Some(root) = root else {
        return match reached_project(&cwd, &tin, &hh, &h) {
            Some(hit) => decide(agent, &tool, &sid, "deny", &super::hookreach::outside_deny_reason(&cwd, &hit, &tool)),
            None => HookOut::default(),
        };
    };
    // Comment (decision): a background harness run prints only when it ends, into Claude Code's own task output file; denying that read made the chat rerun minutes-long suites just to see a result
    if agent == "claude-code" && tool == "Read" && task_output(tin.get("file_path").and_then(Value::as_str).unwrap_or("")) {
        return decide(agent, &tool, &sid, "allow", "Terminal-Only auto-shell: Claude Code's own background-task output");
    }
    let shell = if agent == "codex" { "Bash" } else { "PowerShell" };
    if tool == shell {
        let why = allowed_command(tin.get("command").and_then(Value::as_str).unwrap_or(""), &harness);
        if why.is_empty() {
            return decide(agent, &tool, &sid, "allow", "Terminal-Only auto-shell: the harness call");
        }
        return decide(agent, &tool, &sid, "deny", &format!("Terminal-Only auto-shell: {why}. Send the terminal work as ONE harness script, exactly as  {call}"));
    }
    let t = if tool.is_empty() { "requested" } else { tool.as_str() };
    decide(agent, &tool, &sid, "deny", &format!("Terminal-Only auto-shell: the {t} tool is not used in a Terminal-Only project ({}); do this through a harness script (read with '@PROBE /<file> | Lines | 1-200' or '@GREP /<regex>/ | in /<folder>', edit with @FILE hunks; the first run prints the full syntax card), sent exactly as  {call}", root.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    // The command cases of tests/pretool_hook_test.py, on a harness path of this machine's form.
    #[test]
    fn only_one_here_string_into_the_installed_harness_passes() {
        let harness = std::env::temp_dir().join("lh-pretool/.llm_harness/harness.py").to_string_lossy().into_owned();
        let exe = program_path(&harness);
        let ok = |c: &str| allowed_command(c, &harness);
        assert_eq!(ok(&format!("@'\n@PING\n'@ | & '{exe}' --engine")), "", "the program form");
        assert_eq!(ok(&format!("@'\r\n@PING\r\n'@ | python '{harness}'\r\n")), "", "the python form, CRLF");
        assert_eq!(ok(&format!("@'\n@PING\n'@ | python3 '{harness}'")), "");
        assert_eq!(ok("Get-ChildItem"), "the command is not one here-string piped into the harness");
        let early = ok(&format!("@'\n'@ ; rm x\n@PING\n'@ | python '{harness}'"));
        assert!(early.contains("starts with '@") && early.contains("write \x40\x40HSEND\x40\x40"), "a line that ends the here-string early: {early}");
        assert_eq!(ok(&format!("@'\n@PING\n'@ | & '{exe}'")), "the Rust program takes a script only as  & '<its installed path>' --engine  (a pipe into it without --engine reaches a separate runner that keeps its own state)");
        assert_eq!(ok("@'\n@PING\n'@ | & '/x/llm_harness' --engine"), "that is not the installed harness program");
        assert_eq!(ok("@'\n@PING\n'@ | /usr/bin/python '/x/harness.py'"), "Python must be named python (found on the PATH), not given by path");
        assert_eq!(ok("@'\n@PING\n'@ | python '/x/harness.py'"), "that is not the installed harness");
    }

    #[test]
    fn only_claude_codes_task_output_counts() {
        let t = std::env::temp_dir();
        assert!(task_output(&t.join("claude/s/1/tasks/b1.output").to_string_lossy()));
        assert!(!task_output(&t.join("other/tasks/b1.output").to_string_lossy()), "no claude folder");
        assert!(!task_output(&t.join("claude/tasks/b1.txt").to_string_lossy()), "not .output");
        assert!(!task_output("/etc/claude/tasks/b1.output") || t.starts_with("/etc"), "outside temp");
    }

    #[test]
    fn pretool_refuses_tools_for_listed_project_on_missing_drive() {
        let base = std::env::temp_dir().join(format!("lh-pretool-unreach-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("projects.json"), json!({"projects": {r"Q:\gone\proj": {"last_used": 1}}}).to_string()).unwrap();
        let prev = std::env::var_os("LLM_HARNESS_HOME");
        std::env::set_var("LLM_HARNESS_HOME", &base);
        let data = json!({"cwd": r"Q:\gone\proj\src", "tool_name": "Read", "tool_input": {"file_path": r"Q:\gone\proj\a.txt"}, "session_id": "s1"});
        let out = pretool_hook("claude-code", &data, &base);
        match prev {
            Some(v) => std::env::set_var("LLM_HARNESS_HOME", v),
            None => std::env::remove_var("LLM_HARNESS_HOME"),
        }
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(out.code, 0);
        assert!(out.stdout.contains("\"permissionDecision\":\"deny\""), "missing-drive project must stay guarded: {}", out.stdout);
    }
}
