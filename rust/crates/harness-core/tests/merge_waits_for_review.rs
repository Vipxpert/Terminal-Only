// /llm_harness/rust/crates/harness-core/tests/merge_waits_for_review.rs
//! @GIT_MERGE with the real engine: it says when there was nothing to merge and which review still holds the work, and waits for a keep of that branch that is still running.
#![cfg(unix)]

use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const ENGINE: &str = env!("CARGO_BIN_EXE_llm_harness_engine");

fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git").arg("-C").arg(dir).args(["-c", "user.name=t", "-c", "user.email=t@example.com"]).args(args).output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn start(top: &Path, ws: &Path, title: &str) -> Child {
    let mut c = Command::new(ENGINE);
    for (k, _) in std::env::vars().filter(|(k, _)| k.starts_with("LLM_HARNESS_") || k.starts_with("CLAUDE") || k.starts_with("OPENCODE")) {
        c.env_remove(k);
    }
    c.current_dir(ws).env("HOME", top).env("LLM_HARNESS_HOME", top.join("home")).env("LLM_HARNESS_WORK_MODE", "collab").env("LLM_HARNESS_NO_REAL_TABS", "1").env("LLM_HARNESS_FETCH", "off");
    let mut p = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    // Comment: the role gate refuses edits, commits and merges until the session has picked a role; @ROLE counts in the same script. A role in its own words, since a test's engine has no workflow_commands.txt beside it and so knows no catalogue role
    let text = format!("@SCRIPT [G: {title}]\n@WORKSPACE {}\n@SESSION a | a\n@ROLE fixture | delivers the test's change | ends when the test ends\n@GIT_MERGE feature\n", ws.display());
    p.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
    p
}

fn end(p: Child) -> String {
    let o = p.wait_with_output().unwrap();
    String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)
}

fn save(p: PathBuf, v: Value) {
    std::fs::write(p, v.to_string()).unwrap();
}

#[test]
fn a_merge_says_what_it_brought_and_waits_for_the_keep() {
    let top = std::env::temp_dir().join(format!("merge-waits-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&top);
    let ws = top.join("proj");
    std::fs::create_dir_all(&ws).unwrap();
    std::fs::create_dir_all(top.join("home")).unwrap();
    git(&ws, &["init", "-q", "-b", "main"]);
    git(&ws, &["config", "user.name", "t"]);
    git(&ws, &["config", "user.email", "t@example.com"]);
    std::fs::write(ws.join("a.txt"), "one\n").unwrap();
    git(&ws, &["add", "-A"]);
    git(&ws, &["commit", "-qm", "init"]);
    git(&ws, &["branch", "feature"]);

    let none = end(start(&top, &ws, "none"));
    assert!(none.contains("[NOTHING TO MERGE] main already has every commit of feature") && !none.contains("[MERGED]") && !none.contains("--trust review in"), "{none}");

    git(&ws, &["checkout", "-qb", "trust/a-1", "feature"]);
    std::fs::write(ws.join("b.txt"), "two\n").unwrap();
    git(&ws, &["add", "b.txt"]);
    git(&ws, &["commit", "-qm", "work"]);
    git(&ws, &["checkout", "-q", "main"]);
    save(top.join("home/trust.json"), json!({"/x/wt": {"session": "s", "checkpoint": {"branch": "trust/a-1", "base_branch": "feature"}}}));
    let held = end(start(&top, &ws, "held"));
    assert!(held.contains("1 commit(s) for it still wait for the user's --trust review in /x/wt"), "{held}");

    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64();
    save(top.join("home/review_busy.json"), json!({"/x/wt": {"since": since, "pid": std::process::id(), "branch": "feature"}}));
    let mut p = start(&top, &ws, "waits");
    std::thread::sleep(Duration::from_millis(1500));
    assert!(p.try_wait().unwrap().is_none(), "it waits while the keep runs");
    git(&ws, &["branch", "-f", "feature", "trust/a-1"]);
    save(top.join("home/review_busy.json"), json!({}));
    let out = end(p);
    assert!(out.contains("[WAITING]") && out.contains("[MERGED] merged feature into main") && ws.join("b.txt").exists(), "{out}");
    let _ = std::fs::remove_dir_all(&top);
}
