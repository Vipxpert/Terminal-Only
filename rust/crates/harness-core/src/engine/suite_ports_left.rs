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
