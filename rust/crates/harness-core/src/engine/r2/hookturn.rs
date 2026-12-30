// /llm_harness/rust/crates/harness-core/src/engine/r2/hookturn.rs
//! G1-G4 of tests/hook_parity_test.py: the Claude Code and Codex prompt, Stop and SessionStart-compact hooks run the engine's own --new-turn, --turn-end and --compacted, as adapters/claude-code/new_turn_hook.py, turn_end_hook.py and compact_hook.py do, and wrap its answer exactly as host_payload.py does, so the text has one source and the turn one agent_turn.json.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// What a hook prints, writes to stderr and exits with.
#[derive(Debug, Default, PartialEq)]
pub struct HookOut {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

fn env_s(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.trim().is_empty())
}

fn home() -> PathBuf {
    env_s("USERPROFILE").or_else(|| env_s("HOME")).map(PathBuf::from).unwrap_or_default()
}

/// The installed harness.py the hooks are tied to: LLM_HARNESS_PATH, else ~/.llm_harness/harness.py (it need not exist).
pub fn harness_path() -> String {
    env_s("LLM_HARNESS_PATH").unwrap_or_else(|| home().join(".llm_harness").join("harness.py").to_string_lossy().into_owned())
}

/// Where the installed Rust program sits beside harness.py, written with the harness path's own slashes (host_payload.py program_path).
pub fn program_path(harness: &str) -> String {
    let dir = Path::new(harness).parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let exe = dir.join("bin").join(if cfg!(windows) { "llm_harness.exe" } else { "llm_harness" }).to_string_lossy().into_owned();
    if harness.contains('\\') { exe } else { exe.replace('\\', "/") }
}

/// The installed Rust program when it is there and the engine switch does not say python (host_payload.py rust_program).
pub fn rust_program(harness: &str) -> Option<String> {
    let want = env_s("LLM_HARNESS_ENGINE").map(|s| s.trim().to_lowercase()).or_else(|| {
        Path::new(harness).parent().and_then(|d| std::fs::read_to_string(d.join("engine.txt")).ok()).map(|s| s.trim().to_lowercase())
    }).unwrap_or_default();
    let exe = program_path(harness);
    (want != "python" && Path::new(&exe).is_file()).then_some(exe)
}

/// The exact harness call the chat's shell tool must send (host_payload.py call_form, Claude Code and Codex).
pub fn call_form(harness: &str) -> String {
    match rust_program(harness) {
        Some(exe) => format!("@'<script>'@ | & '{exe}' --engine"),
        None => format!("@'<script>'@ | python '{harness}'"),
    }
}

/// Runs the engine's own command (args after the program, as `llm_harness --engine <args>` takes them) inside this process with envs set, and returns its exit code and what it printed.
// Comment (decision): PM-445: the hook is the engine's own program, so it runs --new-turn, --turn-end and --compacted here instead of starting harness.py or a second program: the text has one source and the turn one agent_turn.json, and engine.txt=python can no longer put harness.py's text back
// Comment (invariant): the engine prints only through common::write_out, whose innermost capture takes the text before the tee, so nothing of the run reaches the host's stdout around the hook's JSON
pub fn run_engine(args: &[String], envs: &[(String, Option<String>)]) -> (i32, String) {
    for (k, v) in envs {
        match v {
            Some(v) => std::env::set_var(k, v),
            None => std::env::remove_var(k),
        }
    }
    let argv: Vec<String> = std::iter::once("llm_harness".to_string()).chain(args.iter().cloned()).collect();
    let before = crate::engine::r2::pyutil::SYS_ARGV.lock().unwrap_or_else(|e| e.into_inner()).replace(argv);
    let tee = crate::engine::common::set_tee(None);
    crate::engine::common::push_capture();
    let code = crate::engine::r4b::mainrun::main();
    let out = crate::engine::common::pop_capture();
    crate::engine::common::set_tee(tee);
    *crate::engine::r2::pyutil::SYS_ARGV.lock().unwrap_or_else(|e| e.into_inner()) = before;
    (code, out)
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

/// The project the hook's folder belongs to: the payload's cwd, else the process's folder (new_turn_hook.py harness_root).
fn root_of(data: &Value, cwd_now: &Path) -> Option<PathBuf> {
    let h = home();
    let cwd = s(data, "cwd");
    let first = if cwd.is_empty() { None } else { crate::engine::r2::hookreach::project_root(Path::new(&cwd), &h) };
    first.or_else(|| crate::engine::r2::hookreach::project_root(cwd_now, &h))
}

fn base_env(agent: &str, sid: &str) -> Vec<(String, Option<String>)> {
    let mut e = vec![];
    if env_s("LLM_HARNESS_AGENT").is_none() {
        e.push(("LLM_HARNESS_AGENT".into(), Some(agent.to_string())));
    }
    if !sid.is_empty() {
        e.push(("LLM_HARNESS_HOST_SESSION".into(), Some(sid.to_string())));
    }
    e
}

fn session_id(data: &Value) -> String {
    let sid = s(data, "session_id");
    if sid.is_empty() { env_s("CLAUDE_CODE_SESSION_ID").unwrap_or_default() } else { sid }
}

/// Why this prompt starts a turn when it is the harness's own wake-up rather than the user's words: the swarm leader's resume prompt; None otherwise.
// Comment (decision): owner 2026-12-30 "I thought I fixed that from home though?": the home fix (N094) carries a wake-up only when a background '@WAIT_MSG inbox' ended (its inbox_woke file), but a swarm leader wakes its worker by resuming it with SWARM_RESUME_PROMPT, where no listener ran, so the worker needed one more run to read what woke it
pub fn wake_reason(prompt: &str) -> Option<String> {
    let head = crate::engine::r3::swarmlife::SWARM_RESUME_PROMPT.split("{leader}").next().unwrap_or_default();
    let rest = prompt.trim_start().strip_prefix(head)?;
    let leader = rest.split(" are waiting").next().unwrap_or("").trim();
    (!leader.is_empty()).then(|| format!("your swarm leader {leader} sent messages"))
}

/// The text after the engine's turn output, word for word as new_turn_hook.py adds it.
pub fn work_only_line(call: &str) -> String {
    format!("Work only through the harness: every terminal action is ONE script piped into it, exactly as  {call}  (the only command allowed: no other command and no $OutputEncoding prefix; keep one under about 30,000 characters, since Windows caps a command line, and send a longer change as several scripts, whose edits apply in order). Every other tool of this host (reading, searching or editing files, task lists, plan and wrap-up tools, subagents) is refused in this folder, so never call one: the harness script does that work, and @WORKSPACE may be left out, since the harness takes the project this chat runs in. Its first output in this prompt brings the standing rules this chat needs (unchanged ones stay as one compact line until a compaction); follow them, and answer the user in plain prose.")
}

/// The UserPromptSubmit hook for claude-code and codex (new_turn_hook.py).
pub fn prompt_hook(agent: &str, data: &Value, cwd_now: &Path) -> HookOut {
    let Some(root) = root_of(data, cwd_now) else { return HookOut::default() };
    let harness = harness_path();
    let sid = session_id(data);
    let mut envs = base_env(agent, &sid);
    let tp = s(data, "transcript_path");
    envs.push(("LLM_HARNESS_TRANSCRIPT".into(), if tp.trim().is_empty() { None } else { Some(tp) }));
    envs.push(("LLM_HARNESS_WAKE".into(), wake_reason(&s(data, "prompt"))));
    let mut args = vec!["--workspace".to_string(), root.to_string_lossy().into_owned(), "--new-turn".into()];
    let pid = [s(data, "prompt_id"), s(data, "turn_id")].into_iter().find(|p| !p.is_empty());
    if let Some(p) = pid {
        args.push(p);
    }
    let (rc, out) = run_engine(&args, &envs);
    let out = out.trim().to_string();
    let ok = rc == 0 && out.contains("AGENT TURN");
    if !ok {
        let tail: String = out.chars().rev().take(500).collect::<Vec<_>>().into_iter().rev().collect();
        return HookOut { code: 2, stdout: String::new(), stderr: format!("llm_harness: the prompt turn could not start, so this prompt is held back rather than run without the harness rules: {tail}\n") };
    }
    if out.lines().next().unwrap_or("").contains(" continues") {
        return HookOut::default();
    }
    let mut context = format!("MODE: auto-shell (this folder is a Terminal-Only project: {})\n{}\n{}", root.display(), out, work_only_line(&call_form(&harness)));
    if agent == "codex" {
        let risk = sandbox_python_risk(crate::engine::common::which("python"), &env_s("USERPROFILE").unwrap_or_default(), cfg!(windows));
        if !risk.is_empty() {
            context += &format!("\nPYTHON CHECK: {risk} If a harness call fails to start Python, tell the user this fix in plain words; do not suggest other commands, a different per-user Python or turning the sandbox off.");
        }
    }
    HookOut { code: 0, stdout: json!({"hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "additionalContext": context}}).to_string(), stderr: String::new() }
}

/// The fix python_check.py FIX names, word for word.
// Comment (constraint): python.org's big Download button fetches the Python install manager (.msix), which installs per user, so the fix names the standalone .exe installer; 3.16 and later have only the manager's administrator-run 'py install --target' (python_check.py keeps the sources of each point)
pub const PYTHON_FIX: &str = r#"on python.org's download page do not click the big highlighted Download button: it gets 'Installer (MSIX)', the Python install manager; take 'Windows installer (64-bit)' (the .exe) or the .msi instead. Before installing, first uninstall every Python 3.x entry and the Python install manager in Settings > Apps > Installed apps (a leftover per-user copy greys out 'Install for all users'); then run python.org's standalone 'Windows installer (64-bit)' .exe (python.org/downloads/windows), not the Python install manager .msix: choose Customize installation, tick 'py launcher' and its 'for all users', and on Advanced Options tick 'Install Python 3.XX for all users' (the location becomes C:\Program Files\Python3XX) and 'Add Python to environment variables'; turn off the python.exe and python3.exe entries in Settings > Apps > Advanced app settings > App execution aliases (keep py); then quit Codex completely, its tray icon too, and open it again so it reads the new PATH. Python 3.16 and later have no standalone installer: as administrator, py install --target="C:\Program Files\Python3XX" <version>, then add that folder to the system PATH"#;

/// When the python a bare `python` finds is one Codex's Windows sandbox cannot start (an App Execution Alias, or a per-user install in the profile), what to tell the chat; else "" (python_check.py sandbox_python_risk).
// Comment (constraint): Codex's Windows sandbox cannot launch packaged apps from WindowsApps (openai/codex#35871) nor run a per-user Python under AppData (openai/codex#38222), while the user's own terminal runs both
pub fn sandbox_python_risk(found: Option<String>, userprofile: &str, windows: bool) -> String {
    let Some(found) = found.filter(|f| windows && !f.is_empty()) else { return String::new() };
    let p = found.replace('/', "\\").to_lowercase();
    let why = if p.contains("\\microsoft\\windowsapps\\") {
        "it is a Windows App Execution Alias, which Codex's Windows sandbox cannot start"
    } else {
        let home = userprofile.replace('/', "\\").to_lowercase();
        if home.is_empty() || !p.starts_with(&format!("{}\\", home.trim_end_matches('\\'))) {
            return String::new();
        }
        "it is a per-user install inside your profile, which Codex's Windows sandbox may not be allowed to run"
    };
    format!("python resolves to {found}, and {why}; then every harness call fails before the harness starts. Fix: {PYTHON_FIX}.")
}

/// The SessionStart (compact) hook (compact_hook.py): records the compaction and tells the chat its rules may be gone.
pub fn compact_hook(agent: &str, data: &Value, cwd_now: &Path) -> HookOut {
    let Some(root) = root_of(data, cwd_now) else { return HookOut::default() };
    let harness = harness_path();
    let sid = session_id(data);
    let mut args = vec!["--workspace".to_string(), root.to_string_lossy().into_owned(), "--compacted".into()];
    if !sid.is_empty() {
        args.push("--host".into());
        args.push(sid.clone());
    }
    let source = Some(s(data, "source")).filter(|x| !x.is_empty()).unwrap_or_else(|| "compact".into());
    args.push(format!("{} compacted this chat (SessionStart {}) | High", if agent == "codex" { "Codex" } else { "Claude Code" }, source));
    let out = run_engine(&args, &base_env(agent, &sid)).1.trim().to_string();
    let stderr = if out.contains("COMPACTED:") {
        String::new()
    } else {
        let tail: String = out.chars().rev().take(300).collect::<Vec<_>>().into_iter().rev().collect();
        format!("llm_harness: the compaction could not be recorded, so ask the chat to send @L1_REFRESH: {tail}\n")
    };
    let context = format!("MODE: auto-shell (this folder is a Terminal-Only project: {})\nThis chat's context was just compacted, so the standing rules from earlier may be gone: the next harness run prints them in full again; read them before acting.\nWork only through the harness: every terminal action is ONE script piped into it, exactly as  {}  (the only command allowed); every other tool of this host (reading, searching or editing files, task lists, plan and wrap-up tools, subagents) is refused in this folder, so never call one; and answer the user in plain prose.", root.display(), call_form(&harness));
    HookOut { code: 0, stdout: json!({"hookSpecificOutput": {"hookEventName": "SessionStart", "additionalContext": context}}).to_string(), stderr }
}

/// The Stop hook (turn_end_hook.py): marks the host session's prompt turn ended; prints nothing and never fails the host.
pub fn stop_hook(agent: &str, data: &Value, cwd_now: &Path) -> HookOut {
    let Some(root) = root_of(data, cwd_now) else { return HookOut::default() };
    let sid = session_id(data);
    if sid.is_empty() {
        return HookOut::default();
    }
    let args = vec!["--workspace".to_string(), root.to_string_lossy().into_owned(), "--turn-end".into()];
    let _ = run_engine(&args, &base_env(agent, &sid));
    HookOut::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_swarm_resume_prompt_is_a_wake_up_and_the_users_words_are_not() {
        let p = crate::engine::r3::swarmlife::SWARM_RESUME_PROMPT.replace("{leader}", "lead-x").replace("{name}", "w1");
        assert_eq!(wake_reason(&p).as_deref(), Some("your swarm leader lead-x sent messages"));
        assert_eq!(wake_reason("please fix the build"), None);
        assert_eq!(wake_reason(""), None);
    }

    #[test]
    fn the_call_names_the_program_only_when_it_is_there_and_not_switched_off() {
        let d = std::env::temp_dir().join(format!("lh-hookturn-{}", std::process::id()));
        std::fs::create_dir_all(d.join("bin")).unwrap();
        let harness = d.join("harness.py").to_string_lossy().replace('\\', "/");
        assert_eq!(call_form(&harness), format!("@'<script>'@ | python '{harness}'"), "no program yet");
        let exe = program_path(&harness);
        std::fs::write(&exe, "").unwrap();
        assert_eq!(call_form(&harness), format!("@'<script>'@ | & '{exe}' --engine"));
        std::fs::write(d.join("engine.txt"), "python\n").unwrap();
        assert_eq!(rust_program(&harness), None, "engine.txt says python");
        assert!(program_path("C:\\u\\.llm_harness\\harness.py").contains('\\') || !cfg!(windows));
    }

    #[test]
    fn codex_hears_of_a_python_its_sandbox_cannot_start() {
        let up = r"C:\Users\Ann";
        assert_eq!(sandbox_python_risk(Some(r"C:\Python313\python.exe".into()), up, true), "", "a machine-wide install");
        assert_eq!(sandbox_python_risk(Some(r"C:\Users\Ann\AppData\Local\Microsoft\WindowsApps\python.exe".into()), up, false), "", "not Windows");
        assert_eq!(sandbox_python_risk(None, up, true), "");
        let alias = sandbox_python_risk(Some(r"C:\Users\Ann\AppData\Local\Microsoft\WindowsApps\python.exe".into()), up, true);
        assert!(alias.starts_with(r"python resolves to C:\Users\Ann\AppData\Local\Microsoft\WindowsApps\python.exe, and it is a Windows App Execution Alias") && alias.ends_with("to the system PATH."), "{alias}");
        let own = sandbox_python_risk(Some(r"c:/users/ann/AppData/Local/Programs/Python/Python313/python.exe".into()), up, true);
        assert!(own.contains("a per-user install inside your profile"), "{own}");
        assert!(PYTHON_FIX.contains(r#"--target="C:\Program Files\Python3XX" <version>"#));
    }

    #[test]
    fn outside_every_project_the_hooks_say_nothing() {
        let d = std::env::temp_dir().join(format!("lh-hookturn-out-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let data = json!({"cwd": d.to_string_lossy(), "session_id": "s"});
        assert_eq!(prompt_hook("claude-code", &data, &d), HookOut::default());
        assert_eq!(compact_hook("claude-code", &data, &d), HookOut::default());
        assert_eq!(stop_hook("claude-code", &data, &d), HookOut::default());
    }
}
