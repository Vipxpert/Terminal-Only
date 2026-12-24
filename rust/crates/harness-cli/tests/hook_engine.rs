// /llm_harness/rust/crates/harness-cli/tests/hook_engine.rs
//! Claude Code's prompt and compaction hooks, run as the host runs them against an install laid out as run.cmd lays it out, are answered by the installed Rust program, not by harness.py.
use std::process::{Command, Stdio};
use std::io::Write;

fn hook(adapters: &std::path::Path, name: &str, payload: &str, harness: &std::path::Path, home: &std::path::Path, proj: &std::path::Path) -> (String, String) {
    let mut c = Command::new("python3")
        .arg(adapters.join(name))
        .arg("claude-code")
        .current_dir(proj)
        .env("LLM_HARNESS_PATH", harness)
        .env("LLM_HARNESS_HOME", home)
        .env_remove("LLM_HARNESS_ENGINE")
        .env_remove("LLM_HARNESS_AGENT")
        .env_remove("LLM_HARNESS_HOST_SESSION")
        .env_remove("LLM_HARNESS_TRANSCRIPT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("python3 runs the hook");
    c.stdin.take().unwrap().write_all(payload.as_bytes()).unwrap();
    let out = c.wait_with_output().unwrap();
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn both_hooks_are_answered_by_the_installed_rust_program() {
    let root = std::env::temp_dir().join(format!("hook-engine-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (inst, proj) = (root.join("home").join(".llm_harness"), root.join("proj"));
    std::fs::create_dir_all(inst.join("bin")).unwrap();
    std::fs::create_dir_all(proj.join(".llm_harness")).unwrap();
    // Comment: the install's layout: harness.py beside bin/llm_harness and the engine switch; this harness.py gives itself away if it answers
    let harness = inst.join("harness.py");
    std::fs::write(&harness, "print('PYTHON ANSWERED: AGENT TURN 1 starts')\n").unwrap();
    let exe = inst.join("bin").join(if cfg!(windows) { "llm_harness.exe" } else { "llm_harness" });
    std::fs::copy(env!("CARGO_BIN_EXE_llm_harness"), &exe).unwrap();
    std::fs::write(inst.join("engine.txt"), "rust\n").unwrap();
    let adapters = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../adapters/claude-code");
    let sid = "hook-chat-1";
    let transcript = root.join(format!("{sid}.jsonl"));
    std::fs::write(&transcript, r#"{"type":"user","timestamp":"2026-12-24T09:00:00Z","message":{"role":"user","content":"hello"}}"#).unwrap();
    let turn = format!(r#"{{"session_id":"{sid}","prompt_id":"p1","hook_event_name":"UserPromptSubmit","prompt":"hello","cwd":"{}","transcript_path":"{}"}}"#, proj.display(), transcript.display());
    let (out, err) = hook(&adapters, "new_turn_hook.py", &turn, &harness, &inst, &proj);
    assert!(out.contains("AGENT TURN 1 starts for host session hook-chat-1") && !out.contains("PYTHON ANSWERED"), "the Rust program answered the prompt hook: {out} {err}");
    assert!(inst.join("said").join(format!("{sid}.json")).exists(), "and noted the chat's transcript for @SAID: {out} {err}");
    let compact = format!(r#"{{"session_id":"{sid}","source":"compact","cwd":"{}"}}"#, proj.display());
    let (out, err) = hook(&adapters, "compact_hook.py", &compact, &harness, &inst, &proj);
    assert!(out.contains("additionalContext") && !err.contains("could not be recorded"), "the Rust program answered the compaction hook: {out} {err}");
    // Comment: with no engine.txt (nothing installs one) the Rust program is still the default
    std::fs::remove_file(inst.join("engine.txt")).unwrap();
    let (out, err) = hook(&adapters, "new_turn_hook.py", &turn.replace("p1", "p0"), &harness, &inst, &proj);
    assert!(out.contains("AGENT TURN 2 starts") && !out.contains("PYTHON ANSWERED") && out.contains("--engine"), "no switch written: the Rust program answers and the chat is told its call: {out} {err}");
    std::fs::write(inst.join("engine.txt"), "python\n").unwrap();
    let (out, _) = hook(&adapters, "new_turn_hook.py", &turn.replace("p1", "p9"), &harness, &inst, &proj);
    assert!(out.contains("PYTHON ANSWERED"), "engine.txt saying python sends the hook to harness.py: {out}");
    // Comment: with the program gone the hooks fall back to harness.py, so a missing program never holds a prompt back
    std::fs::remove_file(&exe).unwrap();
    let (out, _) = hook(&adapters, "new_turn_hook.py", &turn.replace("p1", "p2"), &harness, &inst, &proj);
    assert!(out.contains("PYTHON ANSWERED"), "{out}");
    let _ = std::fs::remove_dir_all(&root);
}
