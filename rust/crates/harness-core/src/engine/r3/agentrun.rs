// /port-r2/rust/crates/harness-core/src/engine/r3/agentrun.rs
// harness.py 19715-19906: agent-mode @RUN (a PowerShell -Command unwrapped, the allowlist and its built-in defaults, allow_match), the host's session id and name, Codex's hooks check, recording the host, and the host trim tables.

use super::stubs::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::LazyLock;

/// The text of a 'powershell -Command "<text>"' line, for an @RUN that already runs in PowerShell; else None.
pub fn unwrap_powershell(cmd: &str) -> Option<String> {
    static RX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?is)^\s*(?:powershell|pwsh)(?:\.exe)?((?:\s+-(?:NoProfile|NonInteractive|NoLogo|ExecutionPolicy\s+\S+))*)\s+-(?:Command|c)\s+"(.*)"\s*$"#).unwrap());
    let c = RX.captures(cmd)?;
    let body = c[2].to_string();
    // Comment (workaround): regex crate has no lookaround; was r'(?<!`)"' (a double quote not escaped by a backtick)
    let chars: Vec<char> = body.chars().collect();
    if chars.iter().enumerate().any(|(i, ch)| *ch == '"' && (i == 0 || chars[i - 1] != '`')) {
        return None;
    }
    Some(body.replace("`\"", "\""))
}

// Comment (constraint): each default names its subcommand and takes only plain arguments, never a package name, an address or a flag that runs another program (cargo --config, go -exec/-toolexec), so installs come only from the project's own manifest or lockfile
pub const ALLOW_ARG: &str = r"[\w./\\:=+~,@\[\]-]+";
pub const ALLOW_FLAGS: &str = r"( --?[\w-]+(=[\w./\\:,@-]+)?)*";
pub static ALLOW_ARGS: LazyLock<String> = LazyLock::new(|| format!("({ALLOW_ARG}( {ALLOW_ARG})*)?"));

pub static DEFAULT_AGENT_ALLOW: LazyLock<Vec<(String, String)>> = LazyLock::new(|| {
    let a = ALLOW_ARG;
    let f = ALLOW_FLAGS;
    let args = ALLOW_ARGS.as_str();
    let mut v: Vec<(String, String)> = vec![
        ("dotnet".into(), format!("(build|test|restore)( {a})*")),
        ("npm".into(), format!("(ci|i|install|test|run (build|test|lint)){f}")),
        ("pnpm".into(), format!("(install|test|build|lint|run (build|test|lint)){f}")),
        ("yarn".into(), format!("((install|test|build|lint|run (build|test|lint)){f})?")),
        ("cargo".into(), format!("(build|test|check|fetch|clippy)( (?!--config){a})*")),
        ("go".into(), format!(r"(build|test|vet)( (?!-(exec|toolexec)\b){a})*|mod download")),
        ("pytest".into(), format!("( {a})*")),
        ("python".into(), format!(r"-m pytest( {a})*|-m pip install -r requirements[\w.-]*\.txt")),
        ("python3".into(), format!(r"-m pytest( {a})*|-m pip install -r requirements[\w.-]*\.txt")),
        ("py".into(), format!(r"-m pytest( {a})*|-m pip install -r requirements[\w.-]*\.txt")),
        ("pip".into(), r"install -r requirements[\w.-]*\.txt".into()),
        ("pip3".into(), r"install -r requirements[\w.-]*\.txt".into()),
        ("uv".into(), format!("sync{f}|run pytest( {a})*")),
        ("poetry".into(), format!("install{f}")),
        ("mvn".into(), r"(-q )?(compile|test|package|verify)( -[\w.=-]+)*".into()),
        ("gradle".into(), format!("(build|test|assemble|check){f}")),
        ("make".into(), "(build|test|check|all)?".into()),
        ("gradlew".into(), format!("(build|test|assemble|check){f}")),
        ("mvnw".into(), r"(-q )?(compile|test|package|verify)( -[\w.=-]+)*".into()),
        ("bun".into(), format!("(install|test|build|run (build|test|lint)){f}")),
        ("deno".into(), format!("(test|check|lint|task (build|test|lint))( {a})*")),
        ("bundle".into(), format!("install{f}|exec (rake|rspec)( {a})*")),
        ("rake".into(), format!("((test|spec|build)( {a})*)?")),
        ("rspec".into(), args.into()),
        ("composer".into(), format!("install{f}")),
        ("phpunit".into(), args.into()),
        ("dart".into(), format!("pub get{f}|(test|analyze)( {a})*")),
        ("flutter".into(), format!("pub get{f}|(test|analyze)( {a})*|build (apk|appbundle|web|windows|linux|macos|ios){f}")),
        ("swift".into(), format!("(build|test){f}")),
        ("cmake".into(), format!("(--build|-S|-B)( {a})*")),
        ("ctest".into(), args.into()),
        ("ninja".into(), args.into()),
        ("msbuild".into(), args.into()),
        ("mix".into(), format!(r"(deps\.get|compile|test)( {a})*")),
        ("tsc".into(), args.into()),
    ];
    // Comment (decision): asking a tool for its version or installed SDKs changes nothing, so every tool above answers it; 'npm version' is left out, since it bumps the package version
    for t in ["dotnet", "node", "npm", "pnpm", "yarn", "bun", "deno", "cargo", "rustc", "go", "python", "python3", "py", "pip", "pip3", "uv", "poetry", "java", "javac", "mvn", "gradle", "make", "cmake", "ruby", "bundle", "php", "composer", "dart", "flutter", "swift", "mix", "elixir", "tsc", "git"] {
        v.push((t.into(), "--?version|--info|--list-sdks|--list-runtimes".into()));
    }
    v.push(("go".into(), r"version|env( \w+)*".into()));
    v
});

pub const BUILD_WRAPPERS: &[(&str, &str)] = &[("gradlew", "gradlew"), ("gradlew.bat", "gradlew"), ("mvnw", "mvnw"), ("mvnw.cmd", "mvnw")];

fn wrapper_of(name: &str) -> Option<&'static str> {
    BUILD_WRAPPERS.iter().find(|(k, _)| *k == name).map(|(_, v)| *v)
}

/// A pattern's '( (?!X)ARG)*' lookaheads taken out: (the pattern without them, the X each later argument may not start with).
// Comment (workaround): regex crate has no lookaround; was r"( (?!--config)ARG)*" and r"( (?!-(exec|toolexec)\b)ARG)*" in the built-in defaults: the lookahead is removed and every argument after the subcommand is checked against it by hand
fn split_lookahead(pattern: &str) -> (String, Vec<String>) {
    let mut out = String::new();
    let mut forbid = vec![];
    let mut rest = pattern;
    while let Some(i) = rest.find("(?!") {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 3..];
        let mut depth = 1;
        let mut end = 0;
        for (j, ch) in tail.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = j;
                        break;
                    }
                }
                _ => {}
            }
        }
        forbid.push(tail[..end].to_string());
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    (out, forbid)
}

/// True when an allowlist argument pattern accepts these arguments in full: as a * wildcard (a trailing ' *' also takes no arguments) or as a regular expression.
pub fn allow_match(pattern: &str, rest: &str) -> bool {
    // Comment (decision): users and chats write patterns like 'build *' as wildcards, which as a regular expression would mean 'build' and spaces only, so a pattern counts when either reading accepts the arguments
    if fnmatchcase(rest, pattern) || (pattern.ends_with(" *") && fnmatchcase(rest, &pattern[..pattern.len() - 2])) {
        return true;
    }
    let (pat, forbid) = split_lookahead(pattern);
    let Ok(re) = Regex::new(&format!("^(?:{pat})$")) else { return false };
    if !re.is_match(rest) {
        return false;
    }
    for f in forbid {
        let Ok(fr) = Regex::new(&format!("^(?:{f})")) else { return false };
        if rest.split(' ').skip(1).any(|tok| fr.is_match(tok)) {
            return false;
        }
    }
    true
}

/// Agent mode: the program and arguments to run directly (no shell) when the command has no shell operators, names its program without a path, and matches an allowlist entry in full; else None and the reason.
pub fn agent_run_args(cmd: &str) -> (Option<Vec<String>>, String) {
    static OPS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[|&;<>`\r\n]|\$\(").unwrap());
    if OPS.is_match(cmd) {
        return (None, "shell operators (| & ; < > backtick, $( and newlines) are not allowed".into());
    }
    let mut toks = match shlex_split(cmd, !cfg!(windows)) {
        Ok(t) => t,
        Err(e) => return (None, format!("the command could not be split into a program and arguments ({e})")),
    };
    if cfg!(windows) {
        toks = toks.into_iter().map(|t| { let c: Vec<char> = t.chars().collect(); if c.len() > 1 && c[0] == c[c.len() - 1] && (c[0] == '"' || c[0] == '\'') { c[1..c.len() - 1].iter().collect() } else { t } }).collect();
    }
    if toks.is_empty() {
        return (None, "the command is empty".into());
    }
    // Comment (decision): a project's own build wrapper (gradlew, mvnw) is the one program run by its path, and only from the project's top folder
    let mut wrapper = toks[0].strip_prefix("./").or_else(|| toks[0].strip_prefix(".\\")).unwrap_or(&toks[0]).to_string();
    let local = wrapper_of(&wrapper.to_lowercase()).is_some() && isfile(&wrapper);
    if !local && (toks[0].contains('/') || toks[0].contains('\\')) {
        return (None, "name the program, not a path to it".into());
    }
    if local && cfg!(windows) && !(wrapper.to_lowercase().ends_with(".bat") || wrapper.to_lowercase().ends_with(".cmd")) {
        if let Some(w) = [".bat", ".cmd"].iter().map(|e| format!("{wrapper}{e}")).find(|w| isfile(w)) {
            wrapper = w;
        }
    }
    let low0 = toks[0].to_lowercase();
    let name = if local { wrapper_of(&wrapper.to_lowercase()).or_else(|| wrapper_of(&toks[0].to_lowercase().trim_start_matches("./").to_string())).unwrap_or("").to_string() } else { low0.strip_suffix(".exe").map(String::from).unwrap_or(low0.clone()) };
    let rest = toks[1..].join(" ");
    let data = load_json(Path::new(&agent_allow_path()), json!({}));
    let mut mine: Vec<String> = vget(&data, "entries").as_array().cloned().unwrap_or_default().iter().filter(|e| e["exe"] == name.as_str()).map(|e| vtext(vget(e, "args"))).collect();
    // Comment (invariant): the built-in defaults hold only where the chat cannot change the files a build or install runs (untrusted auto-shell); a trusted chat without a sandbox edits code itself, so a build there would run its code with the user's rights, and it keeps to the user's own entries
    let defaults_on = data.get("defaults").map(truthy).unwrap_or(true);
    if defaults_on && !truthy(&TRUSTED.lock().unwrap()) {
        mine.extend(DEFAULT_AGENT_ALLOW.iter().filter(|(e, _)| *e == name).map(|(_, p)| p.clone()));
    }
    for pattern in &mine {
        if allow_match(pattern, &rest) {
            let path = if local { Some(abspath(&wrapper)) } else { which(&toks[0]) };
            let Some(path) = path else { return (None, format!("{} is allowed but was not found on this machine", toks[0])) };
            let mut out = vec![path];
            out.extend(toks[1..].iter().cloned());
            return (Some(out), String::new());
        }
    }
    if !mine.is_empty() {
        return (None, format!("{name} is allowed here only with arguments matching {}, and '{rest}' does not", mine.iter().map(|p| format!("'{p}'")).collect::<Vec<_>>().join(" or ")));
    }
    (None, format!("'{}' is not on this project's allowlist", cmd.trim()))
}

/// The host app's own session id in agent mode; empty outside agent mode.
pub fn host_session_id() -> String {
    // Comment (decision): Codex gives every command CODEX_SESSION_ID (the root conversation, the same id its hooks receive) and CODEX_THREAD_ID (the thread running it); the session id comes first so subagent threads share their chat's turn and trust
    if !agent_mode() {
        return String::new();
    }
    ["LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID", "OPENCODE_SESSION_ID"].iter().filter_map(|k| env(k)).find(|v| !v.is_empty()).unwrap_or_default().trim().to_string()
}

/// Codex runs a new or changed hook only after the user approves it in /hooks: the Codex session id while no prompt turn was recorded for it, or ''.
pub fn codex_hooks_off() -> String {
    let hid = host_session_id();
    if hid.is_empty() || host_name() != "codex" {
        return String::new();
    }
    let t = vget(vget(&load_json(Path::new(&agent_turn_path()), json!({})), "hosts"), &hid).clone();
    if truthy(vget(&t, "turn")) { String::new() } else { hid }
}

/// Python's import-time @footer_rule registration of CODEX HOOKS NOT RUNNING; main calls it once at startup, after register_footer_rules_r3d.
pub fn register_footer_rules_r3e() {
    footer_rule("CODEX HOOKS NOT RUNNING", &["codex-hooks-off"], _foot_codex_hooks);
}

pub fn _foot_codex_hooks(_why: &str) -> Value {
    json!(format!("CODEX HOOKS NOT RUNNING: no prompt of Codex session {} reached the harness's prompt hook, so the auto-shell guard is off in this chat. Tell the user to open /hooks in Codex, review and trust the llm_harness hooks (needed after setup and after any change to them), then send a new prompt; if they are trusted already, the id Codex gives commands differs from the one its hooks get, which the harness needs to know", codex_hooks_off()))
}

/// The host app's name for the session list: the LLM_HARNESS_AGENT value, or the host it is switched on inside.
pub fn host_name() -> String {
    let v = env("LLM_HARNESS_HOST").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| env("LLM_HARNESS_AGENT").unwrap_or_default().trim().to_string());
    let set = |k: &str| env(k).map(|x| !x.is_empty()).unwrap_or(false);
    if v.is_empty() || ["1", "true", "yes", "on"].contains(&v.to_lowercase().as_str()) {
        return if set("CLAUDE_CODE_SESSION_ID") { "claude-code" } else if set("CODEX_SESSION_ID") || set("CODEX_THREAD_ID") { "codex" } else if set("OPENCODE_SESSION_ID") { "opencode" } else { "agent" }.into();
    }
    v
}

/// Agent mode: keep the host app and its session id beside the chat address, and map that host session to this harness session.
pub fn record_host(p: &Value) -> Result<(), String> {
    let hid = host_session_id();
    let me = vtext(vget(p, "session"));
    if hid.is_empty() || me.is_empty() || truthy(vget(p, "side")) {
        return Ok(());
    }
    let _lock = state_lock("record_host")?;
    let mut reg = load_json(Path::new(&sessions_path()), json!({}));
    if let Some(rec) = reg.get_mut(&me).filter(|r| r.is_object()) {
        let old = vtext(vget(rec, "host_session_id"));
        // Comment (decision): a new host chat (another window, a rewind or /clear) on a session an earlier chat was briefed in found that chat's compact anchor and got '11 unchanged standing rules omitted' with no rules in its own context (G-475, G-493); a changed host id now counts as a compaction, so the rules, notes and footer explanations print in full
        if !old.is_empty() && old != hid {
            let o = rec.as_object_mut().unwrap();
            for k in ["l1_anchor", "l1_token", "turn_seen", "l1_shown_full"] {
                o.remove(k);
            }
            o.insert("l1_compact_turns".into(), json!(0));
            o.insert("compacted_reason".into(), json!(format!("NEW CHAT: host session {} now runs this harness session, which chat {} was briefed in, so the rules are not in this chat yet", cprefix(&hid, 8), cprefix(&old, 8))));
            if let Some(r) = _GLOSSARY_RUN.lock().unwrap().as_mut() {
                r.win_key = None;
            }
        }
        rec["host"] = json!(host_name());
        rec["host_session_id"] = json!(hid);
        let _ = save_json(Path::new(&sessions_path()), &reg);
    }
    let mut data = load_json(Path::new(&agent_turn_path()), json!({}));
    if !data.is_object() {
        data = json!({});
    }
    if !data["hosts"].is_object() {
        data["hosts"] = json!({});
    }
    if !data["hosts"][&hid].is_object() {
        data["hosts"][&hid] = json!({"turn": 0, "events": []});
    }
    data["hosts"][&hid]["session"] = json!(me);
    let _ = save_json(Path::new(&agent_turn_path()), &data);
    Ok(())
}

pub fn agent_turn_path() -> String {
    join(&[&g(&HARNESS_DIR), "agent_turn.json"])
}

// Comment (decision): from Claude Code's docs as relayed by the user (ChatGPT, 2026-12-09), not yet measured with /context here: in a Terminal-Only project the agent may use only its shell tool, so tool definitions and skill lists it can never use only cost context; the desktop app's own in-process connectors have no documented off switch, so their tools are denied (which also drops them from the context) rather than stopped. Codex and OpenCode follow the same reading of their docs (2026-12-09); Antigravity has no blanket switch (its MCP tools load lazily already, and its manifests exclude only named items), so it gets none
// Comment (decision): Claude Code's docs (relayed by the user from ChatGPT, 2026-12-09) say a bare tool name in permissions.deny removes that tool from the chat's context, not only its use, and that the desktop app reads the same settings files; the PreToolUse hook already refuses every one of these in a Terminal-Only project, so their definitions (most of the about 39K of system tools /context showed) only cost context. The shell the harness call goes through stays: PowerShell on Windows, where Bash is denied, and both elsewhere. Deny is listed tool by tool, since a deny rule wins over any allow rule; EndConversation is never listed (the docs exempt it)
pub fn CLAUDE_TOOLS_DENY() -> Vec<String> {
    let mut v: Vec<String> = ["Read", "Edit", "Write", "NotebookEdit", "Glob", "Grep", "WebFetch", "WebSearch", "Agent", "Task", "TodoWrite", "TaskCreate", "TaskUpdate", "TaskList", "TaskGet", "TaskOutput", "TaskStop", "Skill", "ToolSearch", "Monitor", "CronCreate", "CronDelete", "CronList", "ScheduleWakeup", "RemoteTrigger", "PushNotification", "EnterPlanMode", "ExitPlanMode", "EnterWorktree", "ExitWorktree", "AskUserQuestion", "SendMessage", "ListAgents", "Workflow", "Artifact"].iter().map(|s| s.to_string()).collect();
    if cfg!(windows) {
        v.push("Bash".into());
    }
    v
}

/// What each host's trim writes, by host.
pub fn HOST_TRIM() -> Value {
    let mut deny = vec![json!("mcp__*")];
    deny.extend(CLAUDE_TOOLS_DENY().into_iter().map(|s| json!(s)));
    json!({
        "claude-code": {"file": join(&[".claude", "settings.local.json"]),
                        "keys": {"env.ENABLE_TOOL_SEARCH": "true", "disableClaudeAiConnectors": true, "disableBundledSkills": true, "syncClaudeAiSkills": false, "syncClaudeAiPlugins": false},
                        "lists": {"permissions.deny": deny},
                        "says": "MCP tools and every built-in tool but the shell denied, so their definitions stay out of the context; claude.ai connectors and bundled or synced skills off; the emergency exit (unblock_auto_shell) takes the denies back"},
        // Comment (invariant): plugin.use stays allowed: the Terminal-Only guard is itself an OpenCode plugin, and denying plugins would switch it off
        // Comment (decision): OpenCode's V2 docs (relayed by the user from ChatGPT, 2026-12-09): websearch false and a browser deny on '*' remove those tools from the model's requests; denying read, edit or the like only blocks the call and keeps the definition, and denying execute even lists Code Mode's tools one by one, so neither is done
        "opencode": {"file": join(&[".opencode", "opencode.json"]), "keys": {"websearch": false},
                     "lists": {"policies": [{"action": "mcp.use", "resource": "*", "effect": "deny"}, {"action": "skill.use", "resource": "*", "effect": "deny"}, {"action": "browser", "resource": "*", "effect": "deny"}]},
                     "says": "web search and the browser catalog removed, MCP servers and skills denied by policy; plugins stay, since the Terminal-Only guard is one, and OpenCode's other built-in tools have no documented way out of the context"},
        "codex": {"file": join(&[".codex", "config.toml"]), "toml": true,
                  "says": "web search, view_image, multi-agent, update_plan and request_user_input tools off, and apps, plugins, bundled skills, skill instructions and the MCP servers of your Codex config; apply_patch has no documented switch, so it stays; Codex reads this file only in a project you trusted"},
    })
}

pub const HOST_TRIM_MARK: (&str, &str) = ("# >>> llm_harness host trim: LLM_HARNESS_HOST_TRIM=0 removes this block", "# <<< llm_harness host trim");
// Comment (decision): Codex's config reference and schema (relayed by the user from ChatGPT, 2026-12-09) switch these built-in tools off one by one; there is no switch for apply_patch nor one for every built-in tool, so Codex keeps more than the shell. web_search is a top-level key, so it goes in a marked block at the very top of the file (a key after a table would belong to that table)
pub const CODEX_TOP: &[&str] = &["web_search = \"disabled\""];
pub const CODEX_LEAN: &[&str] = &["apps._default.enabled=false", "plugins._default.enabled=false", "skills.bundled.enabled=false", "skills.include_instructions=false", "features.view_image=false", "features.multi_agent=false", "tools.update_plan.enabled=false", "tools.experimental_request_user_input.enabled=false"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agentrun_bits() {
        assert_eq!(unwrap_powershell("powershell -NoProfile -Command \"echo `\"hi`\"\"").as_deref(), Some("echo \"hi\""));
        assert_eq!(unwrap_powershell("pwsh -c \"a\"b\""), None);
        assert_eq!(unwrap_powershell("cmd /c x"), None);
        assert!(allow_match("build *", "build"));
        assert!(allow_match("build *", "build x y"));
        let cargo = &DEFAULT_AGENT_ALLOW.iter().find(|(e, _)| e == "cargo").unwrap().1;
        assert!(allow_match(cargo, "test --release"));
        assert!(!allow_match(cargo, "test --config=x"));
        let go = &DEFAULT_AGENT_ALLOW.iter().find(|(e, _)| e == "go").unwrap().1;
        assert!(allow_match(go, "test ./..."));
        assert!(!allow_match(go, "test -exec x"));
        assert!(allow_match(go, "mod download"));
        assert!(!allow_match("(", "x"));
        assert_eq!(split_lookahead("a(?!b(c))d"), ("ad".to_string(), vec!["b(c)".to_string()]));
        assert_eq!(agent_run_args("a | b").1, "shell operators (| & ; < > backtick, $( and newlines) are not allowed");
        assert_eq!(agent_run_args("/bin/ls").1, "name the program, not a path to it");
        assert!(CLAUDE_TOOLS_DENY().contains(&"Read".to_string()));
        assert_eq!(HOST_TRIM()["codex"]["toml"], true);
    }
}
