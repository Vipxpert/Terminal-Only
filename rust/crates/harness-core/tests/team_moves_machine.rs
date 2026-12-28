// /llm_harness/rust/crates/harness-core/tests/team_moves_machine.rs
//! A team goes to another computer through git alone, end to end with the real engine: two clones with their own homes and machine names stand in for the two computers.
#![cfg(unix)]

use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const ENGINE: &str = env!("CARGO_BIN_EXE_llm_harness_engine");

struct Pc {
    ws: PathBuf,
    home: PathBuf,
    name: &'static str,
}

impl Pc {
    fn engine(&self, dir: &Path, envs: &[(&str, &str)], args: &[&str]) -> Command {
        let mut c = Command::new(ENGINE);
        c.args(args).current_dir(dir);
        for (k, _) in std::env::vars().filter(|(k, _)| k.starts_with("LLM_HARNESS_") || k.starts_with("CLAUDE") || k.starts_with("OPENCODE")) {
            c.env_remove(k);
        }
        c.env("HOME", self.home.parent().unwrap()).env("LLM_HARNESS_HOME", &self.home).env("LLM_HARNESS_WORK_MODE", "collab").env("LLM_HARNESS_NO_REAL_TABS", "1").env("LLM_HARNESS_FETCH", "off").env("LLM_HARNESS_USER", "alice").env("LLM_HARNESS_MACHINE", self.name);
        c.envs(envs.iter().copied()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        c
    }

    fn run(&self, dir: &Path, envs: &[(&str, &str)], sess: &str, body: &str) -> String {
        let mut p = self.engine(dir, envs, &[]).stdin(Stdio::piped()).spawn().unwrap();
        // Comment: the role gate refuses edits, commits and merges until the session has picked a role; @ROLE counts in the same script. A role in its own words, since a test's engine has no workflow_commands.txt beside it and so knows no catalogue role
        let text = format!("@SCRIPT [C: move test]\n@WORKSPACE {}\n@SESSION {sess} | {sess} work\n@ROLE fixture | delivers the test's change | ends when the test ends\n{body}\n", dir.display());
        p.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
        let o = p.wait_with_output().unwrap();
        String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)
    }

    fn state(&self, f: &str) -> PathBuf {
        self.ws.join(".git/terminal-only").join(f)
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git").arg("-C").arg(dir).args(["-c", "user.name=t", "-c", "user.email=t@example.com"]).args(args).output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().to_string() + &String::from_utf8_lossy(&o.stderr)
}

fn load(p: &Path) -> Value {
    std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null)
}

fn save(p: &Path, v: Value) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, v.to_string()).unwrap();
}

#[test]
fn a_team_goes_home_through_git() {
    let top = std::env::temp_dir().join(format!("team-moves-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&top);
    let pc = |d: &str, name| Pc { ws: top.join(d).join("proj"), home: top.join(d).join("home"), name };
    let (a, b) = (pc("a", "work-pc"), pc("b", "home-pc"));
    for p in [&a, &b] {
        std::fs::create_dir_all(&p.home).unwrap();
    }
    std::fs::create_dir_all(&a.ws).unwrap();
    git(&a.ws, &["init", "-q", "-b", "main"]);
    for (n, t) in [("a.txt", "one\n"), ("w1.txt", "w1 marker line\n"), ("w2.txt", "two\n")] {
        std::fs::write(a.ws.join(n), t).unwrap();
    }
    a.run(&a.ws, &[], "lead", "@LIST_DIR /");
    git(&a.ws, &["add", "-A"]);
    git(&a.ws, &["commit", "-qm", "init"]);

    let member = |n: &str| json!({"name": n, "mode": "new", "role": "qa", "host": "claude-code", "aim": "check", "paths": [format!("{n}.txt")], "skills": ["s1"], "prefetch": [format!("@PROBE /{n}.txt | Lines | 1-3")]});
    save(&a.state("team.json"), json!({"proposals": {"T-1": {"id": "T-1", "leader": "lead", "request": "r", "mode": "team", "reason": "x", "status": "approved", "members": [member("w1"), member("w2")], "reusable_chats": [], "created_at": 1.0, "updated_at": 1.0}}}));
    let mut reg = load(&a.state("sessions.json"));
    reg["lead"]["roles"] = json!(["leader", "worker"]);
    reg["lead"]["role"] = json!("leader");
    reg["lead"]["scope"] = json!({"aim": "lead work", "paths": ["a.txt"]});
    let mut roster = json!({});
    for w in ["w1", "w2"] {
        let wt = top.join("a").join(w);
        git(&a.ws, &["worktree", "add", "-q", "-b", &format!("swarm/lead/{w}"), wt.to_str().unwrap()]);
        let gd = a.ws.join(".git/worktrees").join(w);
        let rec = json!({"aim": "check", "brief": "opened to check", "created_by": "lead", "job": "qa", "skills": ["s1"], "scope": {"aim": "check", "paths": [format!("{w}.txt")]}, "last_active": 1.0});
        save(&gd.join("terminal-only/sessions.json"), json!({w: rec.clone()}));
        reg[w] = rec;
        reg[w]["prefetch"] = json!(["@GIT_STATUS"]);
        roster[w] = json!({"leader": "lead", "host": "claude-code", "worktree": wt, "git_dir": gd, "branch": format!("swarm/lead/{w}"), "state": "running", "pid": 0});
    }
    save(&a.state("sessions.json"), reg);
    save(&a.state("swarm.json"), roster);

    let worker = [("LLM_HARNESS_SWARM_WORKER", "lead/w1"), ("LLM_HARNESS_AGENT", "claude-code"), ("LLM_HARNESS_HOST_SESSION", "h-w1")];
    let own = a.run(&top.join("a/w1"), &worker, "w1", "@UNCLAIM Decisions: MARK-W1. Left: the last case.\n@PREFETCH w1\n@GREP marker | in w1.txt\n@END_PREFETCH");
    assert!(own.contains("[HANDED OVER]") && !own.contains("not allowed in auto-shell"), "a worker hands itself over: {own}");
    assert!(!top.join("a/w1/.llm_harness/sessions/w1.json").exists(), "its leader writes the file");

    let out = a.run(&a.ws, &[], "lead", "@UNCLAIM Decisions: MARK-LEAD. Left: home.");
    assert!(out.contains("[TEAM HANDED OVER] w1, w2"), "{out}");
    git(&a.ws, &["add", "-A"]);
    git(&a.ws, &["commit", "-qm", "rest"]);
    std::fs::create_dir_all(b.ws.parent().unwrap()).unwrap();
    git(&top, &["clone", "-q", a.ws.to_str().unwrap(), b.ws.to_str().unwrap()]);

    let lead = b.run(&b.ws, &[], "lead", "@LIST_DIR /");
    assert!(lead.contains("MARK-LEAD") && lead.contains("MOVED MACHINE") && lead.contains("=== FILES: lead holds here") && lead.contains("=== TEAM: T-1"), "{lead}");
    let reg = load(&b.state("sessions.json"));
    assert_eq!(reg["lead"]["scope"]["paths"], json!(["a.txt"]));
    assert!(reg["w1"]["scope"].is_null() && reg["w1"]["unclaimed"] == true, "a waiting session locks nothing: {}", reg["w1"]);
    assert_eq!(load(&b.state("team.json"))["proposals"]["T-1"]["status"], "proposed", "a file in git is no approval");

    let w1 = b.run(&b.ws, &[], "w1", "@LIST_DIR /");
    assert!(w1.contains("MARK-W1") && w1.contains("PREFETCHED: 1 read(s)") && w1.contains("w1 marker line") && w1.contains("worked in lead's team"), "the worker's own words and reads: {w1}");
    let rec = load(&b.state("sessions.json"))["w1"].clone();
    assert!(rec["job"] == "qa" && rec["skills"] == json!(["s1"]) && rec["scope"]["paths"] == json!(["w1.txt"]), "{rec}");

    let host = [("LLM_HARNESS_AGENT", "test-host"), ("LLM_HARNESS_HOST_SESSION", "h1"), ("LLM_HARNESS_SWARM_HOST_CMD", "true")];
    save(&b.home.join("conformance.json"), json!({"claude-code": {"verdict": "PASS"}}));
    git(&b.ws, &["add", "-A"]);
    git(&b.ws, &["commit", "-qm", "claimed"]);
    b.run(&b.ws, &host, "lead", "@GREP one | in a.txt");
    let on = b.engine(&b.ws, &[], &["--workspace", b.ws.to_str().unwrap(), "--trust", "lead"]).output().unwrap();
    let split = "@SCOPE lead work | a.txt, w2.txt\n@SPLIT w2 | go on checking | w2.txt | Decisions: none. Left: all | run claude-code";
    let no = b.run(&b.ws, &host, "lead", split);
    assert!(no.contains("the user has not approved a worker named w2"), "{no}\n{}", String::from_utf8_lossy(&on.stdout));
    assert!(load(&b.state("sessions.json"))["w2"]["portable"] == true, "a refusal leaves the waiting session as it was");
    let mut team = load(&b.state("team.json"));
    team["proposals"]["T-1"]["status"] = json!("approved");
    save(&b.state("team.json"), team);
    let yes = b.run(&b.ws, &host, "lead", split);
    let rec = load(&b.state("sessions.json"))["w2"].clone();
    assert!(rec["swarm"]["host"] == "claude-code" && rec["job"] == "qa", "opened again under its own name: {rec}\n{yes}");
    assert!(!b.ws.join(".llm_harness/sessions/w2.json").exists(), "nothing waits in git for it any more");

    let back = a.run(&a.ws, &[], "lead", "@GREP one | in a.txt");
    assert!(back.contains("CLAIMED") && !a.ws.join(".llm_harness/sessions/w1.json").exists(), "back on the first computer its workers are still there: {back}");
    let _ = std::fs::remove_dir_all(&top);
}
