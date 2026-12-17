// /llm_harness/rust/crates/harness-cli/tests/conformance.rs
//! Zero-Python end-to-end conformance test exercising the compiled `llm_harness` binary
//! across all 7 workspace crates (`core`, `fs`, `tree`, `rules`, `git`, `desk`, `cli`).

use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_llm_harness")
}

fn run_stdin(ws: &std::path::Path, script: &str) -> (bool, String) {
    let mut child = Command::new(bin())
        .current_dir(ws)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn llm_harness");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(script.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), combined)
}

#[test]
fn full_zero_python_lifecycle_conformance() {
    let dir = std::env::temp_dir().join(format!("harness-conformance-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("docs/trees")).unwrap();
    fs::create_dir_all(dir.join("knowledge")).unwrap();
    fs::write(
        dir.join("workflow_commands.txt"),
        "[L1-Harness] Always run scripts.\n[L1-Git Gate] Test before commit.\n",
    )
    .unwrap();
    fs::write(
        dir.join("docs/trees/tree_master.txt"),
        "/ws\n\\-- app.py (entry)\n",
    )
    .unwrap();
    fs::write(
        dir.join("knowledge/rust.txt"),
        "## rust-conformance\ntags: rust, high-confidence\nsymptom: s\ntrap: t\nfix: use cargo test\nobserved: today\nvariables: none\nverified: yes\n",
    )
    .unwrap();

    for args in [
        vec!["init"],
        vec!["config", "user.email", "ci@example.com"],
        vec!["config", "user.name", "CI"],
    ] {
        Command::new("git").args(&args).current_dir(&dir).output().unwrap();
    }

    let script = concat!(
        "@SCRIPT [CDRTG: full native conformance]\n",
        "@SESSION w1 | full conformance test\n",
        "@SCOPE build app | /app.py, /docs/trees/tree_master.txt\n",
        "@NEW_FILE /app.py\n",
        "def run():\n",
        "    return 1\n",
        "@END_NEW_FILE\n",
        "@FILE /app.py\n",
        "@HUNK run | return 42\n",
        "=== OLD ===\n",
        "    return 1\n",
        "=== NEW ===\n",
        "    return 42\n",
        "=== END ===\n",
        "@TREE sync /app.py\n",
        "@TREE check /docs/trees/tree_master.txt\n",
        "@PROBE /app.py | Scope | run\n",
        "@KB rust\n",
        "@NOTE_ADD own | Todo: ship rust\n",
        "@CONTRACT rust/** | zero warnings\n",
        "@VERDICT /app.py | ported | verified\n",
        "@RUN echo conformance_ok\n",
        "@GIT_STATUS\n",
        "@GIT_COMMIT feat: add app\n",
        "/app.py\n",
        "/docs/trees/tree_master.txt\n",
        "@END_GIT_COMMIT\n",
        "@SCOPE_END\n",
        "@MESSAGE unclaimed-next | handoff ready\n",
        "@DESK --trust review\n",
        "@L1_REFRESH\n",
    );

    let (ok, out) = run_stdin(&dir, script);
    assert!(ok, "conformance script failed:\n{out}");
    assert!(out.contains("llm_harness v3."), "missing header:\n{out}");
    assert!(out.contains("(rust)"), "expected native rust run:\n{out}");
    assert!(out.contains("return 42"), "hunk not applied:\n{out}");
    assert!(out.contains("rust-conformance"), "KB search failed:\n{out}");
    assert!(out.contains("[NOTE ADDED] N001"), "note failed:\n{out}");
    assert!(out.contains("[CONTRACT ADDED] C001"), "contract failed:\n{out}");
    assert!(out.contains("[VERDICT] /app.py = ported"), "verdict failed:\n{out}");
    assert!(out.contains("conformance_ok"), "@RUN failed:\n{out}");
    assert!(out.contains("[COMMITTED]"), "@GIT_COMMIT failed:\n{out}");
    assert!(out.contains("[MESSAGE SENT] M-001"), "@MESSAGE failed:\n{out}");
    assert!(out.contains("[DESK] queued"), "@DESK failed:\n{out}");
    assert!(out.contains("[L1-Harness] Always run scripts."), "L1 refresh failed:\n{out}");

    // Undo snapshot 1 restores /app.py (deletes newly created file).
    let (ok_undo, out_undo) = run_stdin(&dir, "@SCRIPT [U: undo]\n@SESSION w1 | undo\n@UNDO 1\n");
    assert!(ok_undo, "undo failed:\n{out_undo}");
    assert!(out_undo.contains("[UNDO] restored 1 file(s)"), "undo output:\n{out_undo}");
    assert!(!dir.join("app.py").exists(), "app.py should be removed by undo");

    let _ = fs::remove_dir_all(&dir);
}
