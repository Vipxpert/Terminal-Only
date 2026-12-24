// /llm_harness/rust/crates/harness-cli/tests/old_name.rs
//! A message sent to a session's old name reaches the session that now holds it (leader PM-403; docs/specs/team-and-roles.md 1c).
use std::io::Write;
use std::path::{Path, PathBuf};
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

fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(f) = find(&p, name) {
                return Some(f);
            }
        } else if p.file_name().is_some_and(|n| n == name) {
            return Some(p);
        }
    }
    None
}

#[test]
fn a_message_to_an_old_name_reaches_the_renamed_session() {
    let root = std::env::temp_dir().join(format!("old-name-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (home, proj) = (root.join("home"), root.join("proj"));
    std::fs::create_dir_all(proj.join(".llm_harness")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    run(&proj, &home, "@SESSION page-developer | the page\n@LIST_DIR /\n");
    run(&proj, &home, "@SESSION sender | x\n@LIST_DIR /\n");
    // Comment: the record as a rename leaves it: the old name is one of its aliases (names::rename_in_registry)
    let path = find(&proj, "sessions.json").expect("the engine keeps a sessions.json");
    let mut reg: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(reg.get("page-developer").is_some(), "{reg}");
    reg["page-developer"]["aliases"] = serde_json::json!(["dev-1"]);
    std::fs::write(&path, serde_json::to_string(&reg).unwrap()).unwrap();
    let text = run(&proj, &home, "@SESSION sender | x\n@MESSAGE dev-1 | hello under the old name | wait none\n");
    let sent = text.lines().find(|l| l.contains("[SENT]") || l.contains("[NOT SENT]")).unwrap_or("").to_string();
    assert!(sent.contains("[SENT]") && sent.contains("to page-developer"), "the message went to the session holding the old name: {sent}");
    let got = run(&proj, &home, "@SESSION page-developer | the page\n@LIST_DIR /\n");
    let _ = std::fs::remove_dir_all(&root);
    assert!(got.contains("hello under the old name"), "the renamed session reads it: {got}");
}
