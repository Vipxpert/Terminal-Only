// /llm_harness/rust/crates/harness-cli/tests/said_hook.rs
//! The prompt hook's path end to end: the built program gets what adapters/claude-code/new_turn_hook.py gives it, and @SAID's reader gives the user's words back.
use std::process::Command;

#[test]
fn a_prompt_hook_reaches_the_note_and_said_gives_the_users_words_back() {
    let root = std::env::temp_dir().join(format!("said-hook-e2e-{}", std::process::id()));
    let (home, proj) = (root.join("home"), root.join("proj"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(proj.join(".llm_harness")).unwrap();
    let sid = "e2e-chat-1";
    let transcript = root.join(format!("{sid}.jsonl"));
    let lines = [
        r#"{"type":"user","timestamp":"2026-12-24T09:00:00Z","message":{"role":"user","content":"keep the grey badge small, exactly as before"}}"#,
        r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"tool output"}]}}"#,
        r#"{"type":"user","isSidechain":true,"message":{"content":"a subagent's brief"}}"#,
    ];
    std::fs::write(&transcript, lines.join("\n")).unwrap();
    // Comment: the same argv and environment the Python hook gives the harness
    let out = Command::new(env!("CARGO_BIN_EXE_llm_harness"))
        .args(["--workspace", proj.to_str().unwrap(), "--new-turn", "prompt-1"])
        .env("LLM_HARNESS_HOME", &home)
        .env("LLM_HARNESS_AGENT", "claude-code")
        .env("LLM_HARNESS_HOST_SESSION", sid)
        .env("LLM_HARNESS_TRANSCRIPT", &transcript)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("AGENT TURN"), "the turn starts as before: {stdout}");
    let note = std::fs::read_to_string(home.join("said").join(format!("{sid}.json"))).expect("the hook noted this chat's transcript");
    assert!(note.contains(&format!("{sid}.jsonl")) && !note.contains("grey badge"), "the path and times, never the text: {note}");
    let other = Command::new(env!("CARGO_BIN_EXE_llm_harness"))
        .args(["--workspace", proj.to_str().unwrap(), "--new-turn", "prompt-2"])
        .env("LLM_HARNESS_HOME", &home)
        .env("LLM_HARNESS_HOST_SESSION", "another-chat")
        .env("LLM_HARNESS_TRANSCRIPT", &transcript)
        .output()
        .unwrap();
    assert!(other.status.success() && !home.join("said").join("another-chat.json").exists(), "another chat's transcript is never noted");
    // Comment: the installed launcher hands the hook's call to the engine with --engine first, which reaches r4/host.rs's --new-turn, not main.rs's
    let sid2 = "e2e-chat-2";
    let transcript2 = root.join(format!("{sid2}.jsonl"));
    std::fs::write(&transcript2, lines[0]).unwrap();
    let engine = Command::new(env!("CARGO_BIN_EXE_llm_harness"))
        .args(["--engine", "--workspace", proj.to_str().unwrap(), "--new-turn", "prompt-3"])
        .env("LLM_HARNESS_HOME", &home)
        .env("LLM_HARNESS_AGENT", "claude-code")
        .env("LLM_HARNESS_HOST_SESSION", sid2)
        .env("LLM_HARNESS_TRANSCRIPT", &transcript2)
        .output()
        .unwrap();
    assert!(home.join("said").join(format!("{sid2}.json")).exists(), "the engine's --new-turn notes it too: {}", String::from_utf8_lossy(&engine.stdout));
    std::env::set_var("LLM_HARNESS_HOME", &home);
    std::env::set_var("LLM_HARNESS_AGENT", "claude-code");
    std::env::set_var("LLM_HARNESS_HOST_SESSION", sid);
    let said = harness_core::engine::r3::said::said_command("");
    assert!(said.contains("  keep the grey badge small, exactly as before\n") && said.contains(": 1 of 1 ===") && !said.contains("subagent"), "{said}");
    let _ = std::fs::remove_dir_all(&root);
}
