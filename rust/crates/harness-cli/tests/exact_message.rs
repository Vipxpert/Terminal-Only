// /llm_harness/rust/crates/harness-cli/tests/exact_message.rs
//! A message arrives exactly as written: bars, a table and several lines in a block (leader PM-431).
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn run(proj: &Path, home: &Path, script: &str) -> String {
    let mut c = Command::new(env!("CARGO_BIN_EXE_llm_harness"))
        .args(["--engine"])
        .current_dir(proj)
        .env("LLM_HARNESS_HOME", home)
        .env_remove("LLM_HARNESS_AGENT")
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("LLM_HARNESS_HOST_SESSION")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(format!("@WORKSPACE {}\n{script}", proj.display()).as_bytes()).unwrap();
    String::from_utf8_lossy(&c.wait_with_output().unwrap().stdout).into_owned()
}

/// Every stored message text under the project, from whichever store keeps it.
fn texts(dir: &Path, out: &mut Vec<String>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            texts(&p, out);
        } else if p.extension().is_some_and(|x| x == "json") {
            let v: serde_json::Value = std::fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
            for m in v["msgs"].as_array().into_iter().flatten() {
                out.push(m["text"].as_str().unwrap_or("").to_string());
            }
        }
    }
}

#[test]
fn a_message_arrives_exactly_as_written() {
    let root = std::env::temp_dir().join(format!("exact-msg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (home, proj) = (root.join("home"), root.join("proj"));
    std::fs::create_dir_all(proj.join(".llm_harness")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    run(&proj, &home, "@SESSION receiver | r\n@LIST_DIR /\n");
    let block = "    let f = |a, b| a || b;\n| name | value |\n|---|---|\n| x | 1 |\n@RUN echo SHOULD_NOT_RUN";
    let out = run(&proj, &home, &format!("@SESSION sender | s\n@MESSAGE receiver | wait none\n{block}\n@END_MESSAGE\n@MESSAGE receiver | if a|b then c || d | wait none\n"));
    let shown = run(&proj, &home, "@SESSION receiver | r\n@LIST_DIR /\n");
    let mut got = Vec::new();
    texts(&proj, &mut got);
    assert!(shown.contains("\n      | name | value |\n      |---|---|\n      | x | 1 |\n      @RUN echo SHOULD_NOT_RUN"), "the footer shows the message's lines, each kept, under the message: {shown}");
    let _ = std::fs::remove_dir_all(&root);
    assert!(!out.contains("SHOULD_NOT_RUN ===") && !out.contains("RUN: echo"), "a line of the block is text, never run: {out}");
    assert!(got.iter().any(|t| t == block), "the block arrives byte for byte: {got:?}\n{out}");
    assert!(got.iter().any(|t| t == "if a|b then c || d"), "a one-line message keeps its bars and its '| wait none' still works: {got:?}");
}
