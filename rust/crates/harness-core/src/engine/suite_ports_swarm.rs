// /llm_harness/rust/crates/harness-core/src/engine/suite_ports_swarm.rs
//! Rust unit-test ports of the swarm suites that checked harness.py's own functions in-process; each runs in a process of its own (suite_ports_short::alone_in).

use super::suite_ports_short::{alone_in, captured, dead_pid, git, real, Place};
use crate::engine::common::{load_json, now, save_json};
use crate::engine::r2::delegate::SWARM_PROMPT;
use crate::engine::r2::sessions::sessions_path;
use crate::engine::r2::swarm::{swarm_gate, swarm_path};
use crate::engine::r3::split::swarm_wake;
use crate::engine::r3::swarmlife::{claude_session_file, session_context_tokens, session_surgery, session_surgery_log_path, session_surgery_report, swarm_compact, COMPACT_COLD_S};
use crate::engine::r3::swarmrun::{swarm_agy_dirs, swarm_compact_move, swarm_run_path, swarm_unclaimed_dead};
use crate::engine::r3::trustbits::{save_trust, trust_key, trust_path};
use crate::engine::r4b::cases::print_help;
use serde_json::{json, Value};
use std::path::Path;

/// tests/swarm_dead_worker_test.py
#[test]
fn swarm_dead_worker() {
    if !alone_in(module_path!(), "swarm_dead_worker") {
        return;
    }
    let p = Place::project("dead worker");
    let dir = |n: &str| {
        let d = p.dir.join(n);
        std::fs::create_dir_all(&d).unwrap();
        d.to_string_lossy().into_owned()
    };
    let logs = dir("logs");
    let log = |n: &str, text: &str| {
        let f = Path::new(&logs).join(n);
        std::fs::write(&f, text).unwrap();
        f.to_string_lossy().into_owned()
    };
    let gone = dead_pid();
    let worker = |n: &str, log: &str| json!({"leader": "lead", "state": "running", "pid": gone, "worktree": dir(n), "log": log, "host": "antigravity"});
    let w1 = log("w1.log", "starting agy\nError: sandbox refused C:/x/harness (Errno 13)\n");
    let mut roster = json!({"w1": worker("wt1", &w1), "w2": worker("wt2", &format!("{logs}/none.log"))});
    let save = |r: &Value| save_json(Path::new(&swarm_path()), r).unwrap();
    save(&roster);
    let why = swarm_unclaimed_dead("w1").unwrap_or_default();
    assert!(why.contains("never claimed its session") && why.contains("Errno 13"), "a worker that died before claiming its session says why with its log: {why}");
    let why = swarm_unclaimed_dead("w2").unwrap_or_default();
    assert!(why.contains("empty or missing"), "with no log it says the host wrote nothing: {why}");
    let mut ok = true;
    let out = captured(|| ok = swarm_wake("lead", "w1", None, true));
    assert!(!ok && out.contains("[WORKER NOT RESUMED] w1") && out.contains("Errno 13"), "waking it fails with the log's last lines: {out}");
    crate::engine::r1::footer_git::upstream_seen_set(Some(json!({"up": "origin/main", "behind": 2})));
    let out = captured(|| ok = swarm_wake("lead", "w1", None, false));
    crate::engine::r1::footer_git::upstream_forget();
    assert!(!ok && out.contains("[WORKER HELD] w1: the message is stored, but its ended run is not resumed: origin/main has 2 commit(s)") && !out.contains("NOT RESUMED"), "while the leader's folder lacks upstream commits the wake is held before anything is tried: {out}");

    std::env::set_current_dir(p.dir.join("wt1")).unwrap();
    let key = trust_key();
    std::env::set_current_dir(p.dir.join("project")).unwrap();
    save_trust(&key, Some(json!({"session": "w1", "host_session_id": "abc"})));
    assert_eq!(swarm_unclaimed_dead("w1"), None, "a worker that claimed its session is not called unreachable");
    save_trust(&key, None);
    roster["w1"]["state"] = json!("closed");
    save(&roster);
    assert_eq!(swarm_unclaimed_dead("w1"), None, "a closed worker is not reported as dead here");

    let out = captured(|| print_help("SWARM", "bash"));
    // Comment (decision): owner 2026-12-12: the leader role is the user's to give, so the help names the desk command and not the older @ROLE leader
    for want in ["@DESK --session-role", "@DESK --trust", "run <host>", "antigravity", "claude-code"] {
        assert!(out.contains(want), "@HELP SWARM names {want}: {out}");
    }
    let why = swarm_gate(&json!({}), "lead", "w9", "antigravity", &[]).unwrap_or_default();
    assert!(why.contains("@DESK --trust lead"), "the trust refusal names the command: {why}");
    assert!(SWARM_PROMPT.contains("never as a background command"), "the worker prompt asks for foreground harness runs");

    let said = |id: &str| format!("I1213 16:58:14.540129 1 session.go:221] Print mode: conversation={id}, sending message\n");
    let agy = log("w3.agy.log", &said("b8c5acf3-0cdf-4d04-a3d1-de10655c1e91"));
    roster["w3"] = worker("wt3", &format!("{logs}/w3.log"));
    roster["w3"]["host_log"] = json!(agy);
    let own = log("w4.log", &(said("20ae6577-71c8-45a9-bb6c-701caf13106d") + "root agent idle; waiting for 1 background task(s) to finish\n"));
    roster["w4"] = worker("wt4", &own);
    roster["w4"]["host_log"] = json!("nowhere/w4.agy.log");
    save(&roster);
    assert_eq!(swarm_unclaimed_dead("w3"), None, "an unclaimed worker whose own log names its conversation is not unreachable");
    // Comment (constraint): on Windows a wake starts its loop through the desktop shell and waits for that loop's process id, which a test program never reports
    if !cfg!(windows) {
        std::env::remove_var("LLM_HARNESS_SWARM_RESUME_CMD");
        for (name, id, host_log) in [("w3", "b8c5acf3-0cdf-4d04-a3d1-de10655c1e91", agy.as_str()), ("w4", "20ae6577-71c8-45a9-bb6c-701caf13106d", "nowhere/w4.agy.log")] {
            let mut ok = false;
            let out = captured(|| ok = swarm_wake("lead", name, None, true));
            let run = load_json(Path::new(&swarm_run_path(name)), json!({}));
            let cmd: Vec<&str> = run["cmd"].as_array().map(|a| a.iter().filter_map(|v| v.as_str()).collect()).unwrap_or_default();
            assert!(ok && cmd.contains(&id) && cmd[1..3] == ["--log-file", host_log], "waking {name} resumes its conversation, keeping agy's log: {out} {cmd:?}");
            assert!(cmd.iter().any(|a| a.contains("first harness script") && a.contains("in the foreground")) && out.contains("to send its first harness script again"), "and asks for its first script again: {out} {cmd:?}");
        }
    }

    let (repo, wt) = (p.dir.join("repo"), p.dir.join("w5"));
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "start"]);
    git(&repo, &["worktree", "add", "-q", "-b", "w5", &wt.to_string_lossy()]);
    let gd = repo.join(".git").join("worktrees").join("w5");
    let dirs: Vec<_> = swarm_agy_dirs(&json!({"path": wt.to_string_lossy(), "git_dir": gd.to_string_lossy()})).iter().map(real).collect();
    assert_eq!(dirs, [real(&gd), real(repo.join(".git"))], "an antigravity worker's sandbox is allowed its own git folder and the shared one");
}

const RULES: &str = "=== L1 CONTRACT (standing rules; apply, never echo) ===\n[L1-Core] rule one\n[L1-Debug] rule two\n";

/// A claude-code session file with two harness outputs that each print the standing rules, padded by pad characters.
fn history(pad: usize) -> String {
    let out = format!("=== RUN: ls ===\n  a.py\n{RULES}{}=== UNFINISHED WORK ===\n  none\n", if pad > 0 { format!("[L1-Pad] {}\n", "x".repeat(pad)) } else { String::new() });
    let line = |uid: &str, parent: Value, typ: &str, content: Value| json!({"uuid": uid, "parentUuid": parent, "type": typ, "sessionId": "old", "message": {"role": typ, "content": content}}).to_string();
    [
        line("u1", Value::Null, "user", json!("Do the task.")),
        line("a1", json!("u1"), "assistant", json!([{"type": "text", "text": "I quote [L1-Core] rule one here"}, {"type": "tool_use", "id": "t1", "name": "PowerShell", "input": {}}])),
        line("r1", json!("a1"), "user", json!([{"type": "tool_result", "tool_use_id": "t1", "content": out}])),
        line("a2", json!("r1"), "assistant", json!([{"type": "tool_use", "id": "t2", "name": "PowerShell", "input": {}}])),
        line("r2", json!("a2"), "user", json!([{"type": "tool_result", "tool_use_id": "t2", "content": [{"type": "text", "text": out}]}])),
    ]
    .join("\n")
        + "\n"
}

/// tests/swarm_compact_test.py
#[test]
fn swarm_compact_suite() {
    if !alone_in(module_path!(), "swarm_compact_suite") {
        return;
    }
    let p = Place::project("compact");
    let claude = p.dir.join("claude");
    let proj = claude.join("projects").join("E--work");
    std::fs::create_dir_all(&proj).unwrap();
    std::env::set_var("CLAUDE_CONFIG_DIR", &claude);
    std::env::remove_var("LLM_HARNESS_NO_COMPACT");
    let mode = |m: &str| std::env::set_var("LLM_HARNESS_SESSION_SURGERY", m);
    mode("on");
    let src = proj.join("old.jsonl");
    std::fs::write(&src, history(0)).unwrap();
    std::fs::write(proj.join("big.jsonl"), history(12_000)).unwrap();
    let left = |sid: &str| (sid.to_string(), None);
    let host = |h: &str| json!({"host": h});
    let later = Some(now() + COMPACT_COLD_S + 10.0);

    assert_eq!(claude_session_file("old").map(real), Some(real(&src)), "the session file is found by its id");
    let mut w = host("claude-code");
    assert_eq!(swarm_compact(&mut w, "old", None, None), left("old"), "a small, fresh history is left alone");
    let (sid, note) = swarm_compact(&mut w, "old", later, None);
    let text = std::fs::read_to_string(proj.join(format!("{sid}.jsonl"))).unwrap_or_default();
    let got: Vec<Value> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert!(sid != "old" && !got.is_empty() && got.iter().all(|g| g["sessionId"] == sid.as_str()), "a cold cache compacts to a copy with its own id: {sid} {note:?}");
    let count = |t: &str| text.matches(t).count();
    assert_eq!([count("[L1-Debug]"), count("a.py"), count("UNFINISHED WORK"), count("compactor")], [0, 2, 2, 2], "both rule prints are cut, the rest kept: {text}");
    assert_eq!(got[1]["message"]["content"][0]["text"], "I quote [L1-Core] rule one here", "the AI's own turn is left whole");
    assert_eq!(std::fs::read_to_string(&src).unwrap(), history(0), "the original stays untouched");
    let last = w["compactions"].as_array().and_then(|a| a.last()).cloned().unwrap_or_default();
    assert!(last["from"] == "old" && last["blocks"] == 2, "the worker remembers the compaction: {w}");
    assert_ne!(swarm_compact(&mut host("claude-code"), "big", None, None).0, "big", "enough cut compacts even while the cache is warm");
    assert_eq!(swarm_compact(&mut host("codex"), "old", later, None), left("old"), "another host is never compacted");
    mode("off");
    assert_eq!(swarm_compact(&mut host("claude-code"), "old", later, None), left("old"), "with session surgery off, no worker is compacted");

    mode("shadow");
    let files = || std::fs::read_dir(&proj).unwrap().count();
    let log = || std::fs::read_to_string(session_surgery_log_path()).unwrap_or_default().lines().map(|l| serde_json::from_str::<Value>(l).unwrap()).collect::<Vec<_>>();
    let (files_before, log_before) = (files(), log().len());
    let (same, note) = swarm_compact(&mut host("claude-code"), "old", later, Some("w-shadow"));
    let note = note.unwrap_or_default();
    assert!(same == "old" && note.starts_with("shadow: a compaction would cut 2"), "in shadow the original is resumed, with a note: {note}");
    assert_eq!(files(), files_before, "in shadow no copy is written");
    let recs = log();
    let r = recs.last().unwrap();
    assert!(recs.len() == log_before + 1 && r["worker"] == "w-shadow" && r["mode"] == "shadow" && r["blocks"] == 2, "every measured wake is logged: {r}");
    assert!(r["chars"].as_i64() > Some(0) && r["history_chars"].as_i64() > r["chars"].as_i64(), "with the characters cut and the history's size: {r}");
    let rep = session_surgery_report(None);
    for want in ["worker wake(s)", "1 in shadow", "shadow worker w-shadow: 2 print(s)", "would have paid on"] {
        assert!(rep.contains(want), "the report sums the log up ({want}): {rep}");
    }
    let usage = json!({"type": "assistant", "message": {"role": "assistant", "usage": {"input_tokens": 5, "cache_read_input_tokens": 1000, "cache_creation_input_tokens": 200}}}).to_string();
    let after = json!({"type": "user", "message": {"content": "x"}}).to_string();
    assert_eq!(session_context_tokens(&["{}".into(), usage, after]), Some(1205), "the context size comes from the last assistant message's usage");
    assert_eq!(session_context_tokens(&["{}".into()]), None);
    std::env::remove_var("LLM_HARNESS_SESSION_SURGERY");
    assert_eq!(session_surgery(), "shadow", "shadow is the default");
    mode("on");
    assert_eq!(swarm_compact(&mut host("claude-code"), "missing", later, None), left("missing"), "a session with no file is left alone");

    let key = trust_key();
    save_trust(&key, Some(json!({"session": "w1", "host_session_id": "old"})));
    save_json(Path::new(&sessions_path()), &json!({"w1": {"host_session_id": "old", "l1_anchor": "x"}})).unwrap();
    swarm_compact_move("w1", &json!({"worktree": p.dir.join("project").to_string_lossy()}), "old", &sid);
    assert_eq!(load_json(Path::new(&trust_path()), json!({}))[&key]["host_session_id"], sid.as_str(), "the worker's trust follows it to the copy");
    let w1 = load_json(Path::new(&sessions_path()), json!({}))["w1"].clone();
    assert!(w1.get("l1_anchor").is_none() && w1["host_session_id"] == sid.as_str() && w1["compacted_reason"].as_str().is_some_and(|r| r.contains("COMPACTED")), "its session forgets its rules anchor: {w1}");
}
