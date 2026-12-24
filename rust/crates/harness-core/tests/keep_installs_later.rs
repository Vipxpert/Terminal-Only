// /llm_harness/rust/crates/harness-core/tests/keep_installs_later.rs
//! c in --trust review, end to end with the real engine: trust is back while the install still runs, and the install holds the kept commit, not what is edited meanwhile. The harness folder is a stand-in whose run.sh sleeps and notes what it saw, so nothing real is installed.
#![cfg(unix)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const ENGINE: &str = env!("CARGO_BIN_EXE_llm_harness_engine");

struct Case {
    top: PathBuf,
    src: PathBuf,
    home: PathBuf,
}

impl Case {
    fn engine(&self, args: &[&str], host: bool) -> Command {
        let mut c = Command::new(ENGINE);
        c.args(args).current_dir(&self.src).env("HOME", &self.top).env("LLM_HARNESS_HOME", &self.home).env("LLM_HARNESS_SOURCE", &self.src).env("LLM_HARNESS_WORK_MODE", "collab").env("LLM_HARNESS_NO_REAL_TABS", "1");
        for k in ["LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_NO_PROMPT"] {
            c.env_remove(k);
        }
        if host {
            c.env("LLM_HARNESS_AGENT", "test-host").env("LLM_HARNESS_HOST_SESSION", "h1");
        }
        c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        c
    }

    fn script(&self, body: &str) -> String {
        let mut p = self.engine(&[], true).stdin(Stdio::piped()).spawn().unwrap();
        // Comment: the role gate refuses edits, commits and merges until the session has picked a role; @ROLE counts in the same script. A role in its own words, since a test's engine has no workflow_commands.txt beside it and so knows no catalogue role
        let text = format!("@SCRIPT [C: keep test]\n@WORKSPACE {}\n@SESSION alpha | alpha\n@ROLE fixture | delivers the test's change | ends when the test ends\n{body}\n", self.src.display());
        p.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
        let o = p.wait_with_output().unwrap();
        String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)
    }

    fn git(&self, args: &[&str]) -> String {
        let o = Command::new("git").arg("-C").arg(&self.src).args(args).output().unwrap();
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_default()
}

#[test]
fn trust_is_back_while_the_kept_commit_installs() {
    let top = std::env::temp_dir().join(format!("keep-later-{}", std::process::id()));
    let c = Case { src: top.join("src"), home: top.join("home"), top: top.clone() };
    std::fs::create_dir_all(&c.src).unwrap();
    std::fs::create_dir_all(&c.home).unwrap();
    c.git(&["init", "-q"]);
    c.git(&["config", "user.email", "t@example.com"]);
    c.git(&["config", "user.name", "t"]);
    for (n, t) in [("harness.py", "# x\n"), ("workflow_commands.txt", "c\n"), ("a.txt", "one\n")] {
        std::fs::write(c.src.join(n), t).unwrap();
    }
    let (began, go, saw) = (top.join("began"), top.join("go"), top.join("saw"));
    std::fs::write(c.src.join("run.sh"), format!("touch '{}'\ni=0\nwhile [ ! -e '{}' ] && [ $i -lt 300 ]; do sleep 0.1; i=$((i+1)); done\ncat \"$(dirname \"$0\")/a.txt\" > '{}'\necho \"$LLM_HARNESS_KEPT_FROM\" >> '{}'\n", began.display(), go.display(), saw.display(), saw.display())).unwrap();
    c.git(&["add", "-A"]);
    c.git(&["commit", "-qm", "init"]);

    c.script("@GREP one");
    let on = c.engine(&["--workspace", c.src.to_str().unwrap(), "--trust", "alpha"], false).output().unwrap();
    std::fs::write(c.src.join("a.txt"), "kept\n").unwrap();
    let out = c.script("@GIT_COMMIT fix: kept\n/a.txt\n@END_GIT_COMMIT\n@DESK --recommend c | test");
    assert_eq!(c.git(&["log", "-1", "--format=%s"]), "fix: kept", "{}\n{out}", String::from_utf8_lossy(&on.stdout));

    let review = c.engine(&["--workspace", c.src.to_str().unwrap(), "--trust", "review"], false).env("LLM_HARNESS_REVIEW_CHOICE", "c").spawn().unwrap();
    let start = Instant::now();
    while !began.exists() && start.elapsed() < Duration::from_secs(40) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let running = began.exists();
    let trust = read(&c.home.join("trust.json"));
    let busy = read(&c.home.join("review_busy.json"));
    let branch = c.git(&["rev-parse", "--abbrev-ref", "HEAD"]);
    std::fs::write(c.src.join("a.txt"), "edited meanwhile\n").unwrap();
    std::fs::write(&go, "").unwrap();
    let o = review.wait_with_output().unwrap();
    let out = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);

    assert!(running, "the install ran: {out}");
    assert!(trust.contains("\"alpha\""), "trust is back while the install runs: {trust}\n{out}");
    assert!(!busy.contains("since"), "no script waits for the review any more: {busy}");
    assert!(branch.starts_with("trust/alpha"), "a new checkpoint is open: {branch}");
    let saw = read(&saw);
    assert_eq!(saw.lines().next(), Some("kept"), "the install holds the kept commit only: {saw}\n{out}");
    assert_eq!(saw.lines().nth(1), c.src.to_str(), "and knows the user's own folder");
    assert!(!c.home.join("install_busy.lock").exists());
    let _ = std::fs::remove_dir_all(&top);
}
