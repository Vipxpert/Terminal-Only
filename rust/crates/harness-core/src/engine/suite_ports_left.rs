// /llm_harness/rust/crates/harness-core/src/engine/suite_ports_left.rs
//! Rust unit-test ports of the last suites that checked harness.py's own functions in-process; each runs in a process of its own (suite_ports_short::alone_in).

use super::suite_ports_short::{alone_in, captured, Place};
use crate::engine::common::save_json;
use crate::engine::r1::checks::PreImage;
use crate::engine::r1::fileops::{_tree_format_issues, session_tree_pending_line, tree_sync_reminder};
use crate::engine::r1::tree_sync::{tree_fix_file, tree_sync_branch};
use crate::engine::r2::sessions::sessions_path;
use crate::engine::r2::CURRENT_SESSION;
use serde_json::json;
use std::collections::HashMap;
use std::path::Path;

const MID: &str = "\u{251c}\u{2500}\u{2500} ";
const END: &str = "\u{2514}\u{2500}\u{2500} ";

fn write(p: impl AsRef<Path>, text: &str) {
    if let Some(d) = p.as_ref().parent() {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(p, text).unwrap();
}

fn file_lines(p: &str) -> Vec<String> {
    std::fs::read_to_string(p).unwrap().lines().map(String::from).collect()
}

fn one_change(rel: &str, raw: Vec<u8>) -> (Vec<String>, HashMap<String, PreImage>) {
    (vec![rel.to_string()], HashMap::from([(rel.to_string(), PreImage { raw: Some(raw), mode: None })]))
}

/// tests/tree_help_and_format_test.py, its in-process part: the format checks, the tree reminders, tree_sync_branch and tree_fix_file (the @HELP TREE, @TREE sync and @TREE check runs stay there, run as the program).
#[test]
fn tree_help_and_format() {
    if !alone_in(module_path!(), "tree_help_and_format") {
        return;
    }
    let p = Place::project("tree format");
    let proj = "project";
    write("workers/engine.py", "def run_engine():\n    return 1\n");
    write("workers/sub/solver.py", "class CurveSolver:\n    def fit(self):\n        # Stage 1: Validate inputs\n        return 42\n\ndef top_helper():\n    return 1\n");
    let bad = vec![
        format!("# /{proj}/docs/trees/tree_bad.txt"),
        format!("/{proj}/docs/trees/tree_bad.txt (Wrong root)"),
        format!("{MID}/workers/engine.py (Leading-slash file node)"),
        format!("{END}/workers/a.py & b.py (Ampersand-combined file node)"),
    ];
    write("docs/trees/tree_bad.txt", &(bad.join("\n") + "\n"));
    let good = vec![
        format!("# /{proj}/docs/trees/tree_master.txt"),
        format!("/{proj}"),
        format!("{END}/workers (Workers)"),
        format!("    {END}engine.py (Engine)"),
        format!("        {END}run_engine() (Entrypoint)"),
    ];
    write("docs/trees/tree_master.txt", &(good.join("\n") + "\n"));
    *CURRENT_SESSION.lock().unwrap() = Some("tree-test".into());
    save_json(Path::new(&sessions_path()), &json!({"tree-test": {"aim": "test", "roles": ["worker", "advisor"]}})).unwrap();

    let whys = _tree_format_issues(&bad).into_iter().map(|(_, _, w)| w).collect::<Vec<_>>().join("\n");
    assert!(whys.contains(&format!("root node should be /{proj}")), "check_tree flags wrong root node: {whys}");
    assert!(whys.contains("bare filename under its /folder node"), "check_tree flags leading-slash file node: {whys}");
    assert!(whys.contains("split '&'-combined files"), "check_tree flags '&'-combined file node: {whys}");
    assert!(_tree_format_issues(&good).is_empty(), "canonical tree has 0 format issues: {:?}", _tree_format_issues(&good));

    let (_, _, _, _, err) = tree_sync_branch(&bad, "workers/sub/solver.py", &file_lines("workers/sub/solver.py"), false, None);
    assert!(err.as_deref().unwrap_or("").contains("format issue(s)"), "@TREE sync refuses broken-format tree cleanly: {err:?}");

    let (changed, pre) = one_change("docs/trees/tree_bad.txt", Vec::new());
    let out = captured(|| tree_sync_reminder(&changed, &pre));
    let pend = session_tree_pending_line(Some("tree-test"));
    assert!(out.contains("=== TREE FORMAT WARNING ===") && pend.contains("=== TREE SYNC PENDING (this session):"), "editing a broken tree file triggers immediate TREE FORMAT WARNING and TREE SYNC PENDING: {out} | {pend}");

    let old_raw = std::fs::read("workers/engine.py").unwrap();
    write("workers/engine.py", "def run_engine():\n    return 1\n\ndef helper_fn():\n    return 2\n");
    let (changed, pre) = one_change("workers/engine.py", old_raw);
    let out = captured(|| tree_sync_reminder(&changed, &pre));
    let pend = session_tree_pending_line(Some("tree-test"));
    assert!(out.contains("@TREE sync /workers/engine.py"), "adding a symbol points TREE SYNC REMINDER to @TREE sync /workers/engine.py: {out}");
    assert!(pend.contains("=== TREE SYNC PENDING (this session):") && pend.contains("/workers/engine.py") && pend.contains("@TREE sync /workers/engine.py"), "TREE SYNC PENDING persists automatically on the next turn without user prompting: {pend}");

    write("docs/trees/tree_bad.txt", &(good.join("\n") + "\n"));
    let (merged, _, _, _, err) = tree_sync_branch(&good, "workers/engine.py", &file_lines("workers/engine.py"), false, Some(&json!({"helper_fn": "Helper"})));
    assert!(err.is_none() && merged.iter().any(|l| l.contains("helper_fn() (Helper)")), "in-process tree_sync_branch merges new symbol with inline description: {err:?} {merged:?}");
    write("docs/trees/tree_master.txt", &(merged.join("\n") + "\n"));
    let pend = session_tree_pending_line(Some("tree-test"));
    assert_eq!(pend, "", "syncing code + fixing tree format clears TREE SYNC PENDING completely (zero footer noise)");

    let roas_like = vec![
        format!("# /{proj}/docs/trees/tree_fixme.txt"),
        format!("/{proj}/docs/trees/tree_fixme.txt (Wrong root)"),
        format!("{MID}[1. Workers Section]"),
        format!("    {MID}/workers/engine.py (Engine desc preserved)"),
        format!("    {END}/workers/sub/solver.py & workers/engine.py (Combined desc)"),
    ];
    let (fixed, summary, ferr) = tree_fix_file(&roas_like);
    let text = fixed.join("\n");
    assert!(
        ferr.is_none() && fixed.get(1).map(String::as_str) == Some("/project") && text.contains("/workers") && text.contains("engine.py (Engine desc preserved)") && text.contains("solver.py (Combined desc)") && _tree_format_issues(&fixed).is_empty(),
        "@TREE fix repairs wrong root, [Section], flattened /paths, and '&' files while preserving descriptions: {ferr:?} {summary} {text}"
    );
    let missing = vec![format!("# /{proj}/docs/trees/tree_missing.txt"), format!("/{proj}/docs/trees/tree_missing.txt (Wrong root)"), format!("{END}/workers/does_not_exist.py (Ghost file)")];
    let (_, _, ferr) = tree_fix_file(&missing);
    assert!(ferr.as_deref().unwrap_or("").contains("missing/ambiguous"), "@TREE fix refuses cleanly when flattened path is missing on disk: {ferr:?}");
    drop(p);
}

use crate::engine::common::now;
use crate::engine::r1::footer_git::user_runs_path;
use crate::engine::r2::advisors::wait_inbox;
use crate::engine::r2::desk::{desk_dir, desk_name};
use crate::engine::r3::trustbits::trust_key;
use crate::engine::r4::signals::_sig_not_listening;
use serde_json::{Map, Value};
use std::time::{Duration, SystemTime};

/// tests/inbox_wake_filter_test.py, its in-process half: made-up run records (another session's script, a script of none, a clean --trust review keep) and the stale sibling; the program half stays there.
#[test]
fn inbox_wake_filter() {
    if !alone_in(module_path!(), "inbox_wake_filter") {
        return;
    }
    let p = Place::project("inbox filter");
    *CURRENT_SESSION.lock().unwrap() = Some("worker-a".into());
    let reg = |others: Value| {
        let mut r = json!({"worker-a": {"aim": "work", "last_active": now()}});
        for (k, v) in others.as_object().unwrap() {
            r[k] = v.clone();
        }
        save_json(Path::new(&sessions_path()), &r).unwrap();
    };
    let stale = json!({"stale-old": {"aim": "old", "last_active": now() - 7200.0}});

    // Comment (order): LISTEN is read before the waits below, since a session that has just waited on its inbox counts as listening
    std::env::set_var("LLM_HARNESS_AGENT", "1");
    reg(stale.clone());
    let quiet = _sig_not_listening();
    assert_eq!(quiet, "", "LISTEN stays quiet when only stale/inactive sessions exist");
    reg(json!({"active-peer": {"aim": "active", "last_active": now()}}));
    let loud = _sig_not_listening();
    assert!(loud.contains("1 active sibling"), "LISTEN fires when an active sibling session exists: {loud}");
    std::env::remove_var("LLM_HARNESS_AGENT");

    reg(stale);
    let runs = |v: Value| {
        let mut m = Map::new();
        m.insert(trust_key(), v);
        save_json(Path::new(&user_runs_path()), &Value::Object(m)).unwrap();
    };
    let at = now() + 10.0;
    runs(json!([
        {"at": at, "what": "a script", "lines": ["ok"], "seen": []},
        {"at": at, "what": "a script", "session": "proj-advisor", "lines": ["ok"], "seen": []},
        {"at": at, "what": "the chat's script 123 (--trust review), answered with p in its desk tab", "session": "worker-a", "lines": ["KEPT: merged"], "seen": []}
    ]));
    let done = Path::new(&desk_dir()).join(format!("{}.rev1.done.json", desk_name("worker-a")));
    save_json(&done, &json!({"state": "ran", "exit": 0, "at": at, "output": ["CHECKPOINT ...", "KEPT: trust/worker-a merged into main"]})).unwrap();
    std::fs::File::options().write(true).open(&done).unwrap().set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs_f64(at)).unwrap();
    let out = captured(|| wait_inbox("worker-a", 2.4));
    assert!(out.contains("no message for worker-a within"), "unrelated scripts and clean k/c/p trust-review keeps do NOT wake wait_inbox: {out}");

    runs(json!([{"at": now() + 10.0, "what": "--trust worker-a", "lines": ["TRUST ON"], "seen": []}]));
    let out = captured(|| wait_inbox("worker-a", 4.0));
    assert!(out.contains("--trust worker-a") && !out.contains("no message for"), "--trust worker-a still wakes wait_inbox immediately: {out}");
    drop(p);
}
