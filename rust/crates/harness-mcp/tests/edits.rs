// /llm_harness/rust/crates/harness-mcp/tests/edits.rs
//! scoped_edit and undo through the module contract only: tools() and call().

use harness_mcp::edits::{call, tools};
use harness_mcp::journal::{load_journal, sha256_hex};
use harness_mcp::Run;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn base(label: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("harness-mcp-edits-{label}-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn make_run(base: &Path, id: &str) -> Run {
    let r = Run { id: id.into(), root: base.join(id).join("workspace"), state: base.join(id).join("state") };
    fs::create_dir_all(&r.root).unwrap();
    fs::create_dir_all(&r.state).unwrap();
    r
}

fn new_run(label: &str) -> Run {
    make_run(&base(label), "run-1")
}

fn put(run: &Run, rel: &str, text: &str) -> String {
    fs::write(run.root.join(rel), text).unwrap();
    sha256_hex(text.as_bytes())
}

fn read(run: &Run, rel: &str) -> String {
    fs::read_to_string(run.root.join(rel)).unwrap()
}

fn edit(run: &Run, args: Value) -> Result<Value, String> {
    call(run, "scoped_edit", &args).expect("scoped_edit is a tool of edits.rs")
}

fn undo(run: &Run, id: &str) -> Result<Value, String> {
    call(run, "undo", &json!({"edit_id": id})).expect("undo is a tool of edits.rs")
}

fn one(request: &str, path: &str, old: &str, new: &str) -> Value {
    json!({"request_id": request, "edits": [{"path": path, "old": old, "new": new}]})
}

fn statuses(v: &Value) -> Vec<String> {
    v["lines"].as_array().unwrap().iter().map(|l| l["status"].as_str().unwrap().to_string()).collect()
}

#[test]
fn the_module_offers_two_tools_and_leaves_others_alone() {
    let names: Vec<String> = tools().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["scoped_edit", "undo"]);
    for t in tools() {
        assert!(t["description"].is_string() && t["inputSchema"].is_object());
    }
    assert!(call(&new_run("names"), "probe", &json!({})).is_none());
}

#[test]
fn an_edit_is_kept_with_a_scorecard_and_new_hashes() {
    let r = new_run("apply");
    let h = put(&r, "a.txt", "one\ntwo\nthree\n");
    let v = edit(&r, json!({"request_id": "q1", "edits": [{"path": "./a.txt", "old": "two", "new": "TWO", "expect": h.to_uppercase()}]})).unwrap();
    assert_eq!(read(&r, "a.txt"), "one\nTWO\nthree\n");
    assert_eq!((v["kept"].clone(), statuses(&v)), (json!(true), vec!["applied".to_string()]));
    assert_eq!(v["hashes"]["a.txt"], sha256_hex(b"one\nTWO\nthree\n"));
    assert_eq!(v["edit_id"], "E-0001");
}

#[test]
fn request_id_is_required_and_a_retry_gets_the_saved_answer() {
    let r = new_run("replay");
    put(&r, "a.txt", "one\ntwo\n");
    assert!(edit(&r, json!({"edits": [{"path": "a.txt", "old": "two", "new": "2"}]})).is_err());
    assert!(edit(&r, json!({"request_id": "  ", "edits": [{"path": "a.txt", "old": "two", "new": "2"}]})).is_err());
    let first = edit(&r, one("q1", "a.txt", "two", "2")).unwrap();
    put(&r, "a.txt", "one\ntwo\n");
    let again = edit(&r, one("q1", "a.txt", "two", "2")).unwrap();
    assert_eq!(again, first);
    assert_eq!(read(&r, "a.txt"), "one\ntwo\n", "a retry changes nothing");
    let err = edit(&r, one("q1", "a.txt", "two", "TWO")).unwrap_err();
    assert!(err.contains("q1"), "{err}");
    assert_eq!(read(&r, "a.txt"), "one\ntwo\n");
}

#[test]
fn a_stale_expect_is_refused_with_the_present_text_and_nothing_is_kept() {
    let r = new_run("expect");
    put(&r, "a.txt", "alpha\nbeta\n");
    let hb = put(&r, "b.txt", "x\ny\n");
    let v = edit(
        &r,
        json!({"request_id": "q", "edits": [
            {"path": "b.txt", "old": "x", "new": "X", "expect": hb},
            {"path": "a.txt", "old": "beta", "new": "BETA", "expect": sha256_hex(b"what the caller read")}
        ]}),
    )
    .unwrap();
    assert_eq!(v["kept"], false);
    assert_eq!(statuses(&v), ["rolled back", "refused"]);
    assert_eq!(v["lines"][1]["present_hash"], sha256_hex(b"alpha\nbeta\n"));
    assert_eq!(v["lines"][1]["scope_now"]["text"], "alpha\nbeta\n");
    assert_eq!((read(&r, "a.txt"), read(&r, "b.txt")), ("alpha\nbeta\n".into(), "x\ny\n".into()));
}

#[test]
fn a_list_of_edits_and_new_files_is_all_or_none() {
    let r = new_run("all");
    put(&r, "a.txt", "keep\n");
    let v = edit(
        &r,
        json!({"request_id": "q1", "edits": [
            {"path": "new/n.txt", "create": true, "new": "hello\n"},
            {"path": "a.txt", "old": "keep", "new": "changed"},
            {"path": "a.txt", "old": "absent", "new": "x"}
        ]}),
    )
    .unwrap();
    assert_eq!(statuses(&v), ["rolled back", "rolled back", "not found"]);
    assert!(!r.root.join("new/n.txt").exists());
    assert_eq!(read(&r, "a.txt"), "keep\n");
    let v = edit(&r, json!({"request_id": "q2", "edits": [{"path": "a.txt", "create": true, "new": "x"}]})).unwrap();
    assert_eq!(statuses(&v), ["refused"]);
    let v = edit(
        &r,
        json!({"request_id": "q3", "edits": [
            {"path": "new/n.txt", "create": true, "new": "hello\n"},
            {"path": "a.txt", "old": "keep", "new": "changed"}
        ]}),
    )
    .unwrap();
    assert_eq!((v["kept"].clone(), read(&r, "new/n.txt"), read(&r, "a.txt")), (json!(true), "hello\n".into(), "changed\n".into()));
}

#[cfg(unix)]
#[test]
fn a_failed_check_puts_every_file_back_and_the_caller_cannot_choose_it() {
    let r = new_run("check");
    // Comment: .txt files fail their check when they hold the word BAD
    let checks = json!({"checks": {"txt": ["sh", "-c", "if grep -q BAD \"$0\"; then echo found BAD; exit 1; fi", "{file}"]}});
    fs::write(r.state.join("run.json"), checks.to_string()).unwrap();
    put(&r, "a.txt", "fine\n");
    let v = edit(
        &r,
        json!({"request_id": "q1", "check": ["true"], "edits": [
            {"path": "a.txt", "old": "fine", "new": "good"},
            {"path": "c.txt", "create": true, "new": "BAD\n", "check": "true"}
        ]}),
    )
    .unwrap();
    assert_eq!(v["kept"], false);
    assert_eq!(statuses(&v), ["rolled back", "rolled back"]);
    let msg = v["check"][0].as_str().unwrap();
    assert!(msg.contains("c.txt") && msg.contains("found BAD"), "{msg}");
    assert_eq!(read(&r, "a.txt"), "fine\n");
    assert!(!r.root.join("c.txt").exists());
    assert_eq!(v["hashes"]["a.txt"], sha256_hex(b"fine\n"));
    let v = edit(&r, one("q2", "a.txt", "fine", "good")).unwrap();
    assert_eq!((v["kept"].clone(), read(&r, "a.txt")), (json!(true), "good\n".into()));
}

#[test]
fn undo_takes_back_one_call_unless_a_later_one_changed_the_same_place() {
    let r = new_run("undo");
    put(&r, "a.txt", "l1\nl2\nl3\nl4\nl5\nl6\nl7\nl8\nl9\n");
    let e1 = edit(&r, one("q1", "a.txt", "l2", "L2")).unwrap()["edit_id"].as_str().unwrap().to_string();
    edit(&r, one("q2", "a.txt", "l8", "L8")).unwrap();
    assert_eq!(undo(&r, &e1).unwrap()["status"], "undone");
    assert_eq!(read(&r, "a.txt"), "l1\nl2\nl3\nl4\nl5\nl6\nl7\nL8\nl9\n", "a later edit elsewhere stays");

    let e3 = edit(&r, one("q3", "a.txt", "l5", "L5")).unwrap()["edit_id"].as_str().unwrap().to_string();
    let e4 = edit(&r, one("q4", "a.txt", "L5", "M5")).unwrap()["edit_id"].as_str().unwrap().to_string();
    let err = undo(&r, &e3).unwrap_err();
    assert!(err.contains(&e4), "{err}");
    assert!(read(&r, "a.txt").contains("M5"));
    undo(&r, &e4).unwrap();
    undo(&r, &e3).unwrap();
    assert_eq!(read(&r, "a.txt"), "l1\nl2\nl3\nl4\nl5\nl6\nl7\nL8\nl9\n");
    assert_eq!(undo(&r, &e3).unwrap()["status"], "already undone");
    assert!(undo(&r, "E-0999").is_err());

    let refused = edit(&r, one("q5", "a.txt", "nothing like this", "x")).unwrap()["edit_id"].as_str().unwrap().to_string();
    assert!(undo(&r, &refused).is_err(), "a call that was not kept has nothing to undo");
    let made = edit(&r, json!({"request_id": "q6", "edits": [{"path": "n.txt", "create": true, "new": "new\n"}]})).unwrap();
    undo(&r, made["edit_id"].as_str().unwrap()).unwrap();
    assert!(!r.root.join("n.txt").exists());
}

#[cfg(unix)]
#[test]
fn a_link_that_leads_out_of_the_run_is_refused() {
    use std::os::unix::fs::symlink;
    let b = base("link");
    let r = make_run(&b, "run-1");
    let outside = b.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.txt"), "secret\n").unwrap();
    symlink(&outside, r.root.join("out")).unwrap();
    symlink(outside.join("secret.txt"), r.root.join("s.txt")).unwrap();
    let tries = [
        one("q1", "out/secret.txt", "secret", "changed"),
        one("q2", "s.txt", "secret", "changed"),
        json!({"request_id": "q3", "edits": [{"path": "out/new.txt", "create": true, "new": "x"}]}),
        json!({"request_id": "q4", "edits": [{"path": "../state/journal.json", "create": true, "new": "x"}]}),
        json!({"request_id": "q5", "edits": [{"path": "/etc/hosts", "old": "a", "new": "b"}]}),
    ];
    for t in tries {
        let v = edit(&r, t.clone()).unwrap();
        assert_eq!((v["kept"].clone(), statuses(&v)), (json!(false), vec!["refused".to_string()]), "{t}");
    }
    assert_eq!(fs::read_to_string(outside.join("secret.txt")).unwrap(), "secret\n");
    assert!(!outside.join("new.txt").exists());
}

#[test]
fn two_runs_side_by_side_keep_their_own_files_ids_and_undo() {
    let b = base("two");
    let (ra, rb) = (make_run(&b, "run-a"), make_run(&b, "run-b"));
    put(&ra, "a.txt", "same\n");
    put(&rb, "a.txt", "same\n");
    let va = edit(&ra, one("q1", "a.txt", "same", "A")).unwrap();
    let vb = edit(&rb, one("q1", "a.txt", "same", "B")).unwrap();
    assert_eq!((va["edit_id"].clone(), vb["edit_id"].clone()), (json!("E-0001"), json!("E-0001")));
    assert_eq!((read(&ra, "a.txt"), read(&rb, "a.txt")), ("A\n".into(), "B\n".into()));
    undo(&ra, "E-0001").unwrap();
    assert_eq!((read(&ra, "a.txt"), read(&rb, "a.txt")), ("same\n".into(), "B\n".into()));
}

#[test]
fn two_calls_on_one_run_at_the_same_time_never_mix() {
    let r = Arc::new(new_run("race"));
    let h = put(&r, "a.txt", "start\n");
    let racers: Vec<_> = (0..8)
        .map(|i| {
            let (r, h) = (r.clone(), h.clone());
            thread::spawn(move || {
                edit(&r, json!({"request_id": format!("q{i}"), "edits": [{"path": "a.txt", "old": "start", "new": format!("by {i}"), "expect": h}]}))
                    .unwrap()
            })
        })
        .collect();
    let results: Vec<Value> = racers.into_iter().map(|t| t.join().unwrap()).collect();
    let kept: Vec<&Value> = results.iter().filter(|v| v["kept"] == true).collect();
    assert_eq!(kept.len(), 1, "exactly one call saw the hash it expected");
    let winner = kept[0]["request_id"].as_str().unwrap().trim_start_matches('q').to_string();
    assert_eq!(read(&r, "a.txt"), format!("by {winner}\n"));
    let mut ids: Vec<String> = results.iter().map(|v| v["edit_id"].as_str().unwrap().to_string()).collect();
    ids.sort();
    assert_eq!(ids, (1..=8).map(|n| format!("E-{n:04}")).collect::<Vec<_>>());

    let same: Vec<_> = (0..4)
        .map(|_| {
            let r = r.clone();
            thread::spawn(move || edit(&r, one("same", "a.txt", "by", "x")).unwrap())
        })
        .collect();
    let answers: Vec<Value> = same.into_iter().map(|t| t.join().unwrap()).collect();
    assert!(answers.iter().all(|a| *a == answers[0]), "one request id gives one answer");
    assert_eq!(load_journal(&r).unwrap().entries.len(), 9);
    assert!(!r.state.join("edit.lock").exists());
}

#[test]
fn the_journal_keeps_hashes_and_the_texts_live_in_blobs() {
    let r = new_run("blobs");
    put(&r, "a.txt", "marker-before-7f3\n");
    let id = edit(&r, one("q1", "a.txt", "marker-before-7f3", "marker-after-9c1")).unwrap()["edit_id"].as_str().unwrap().to_string();
    let journal = fs::read_to_string(r.state.join("journal.json")).unwrap();
    assert!(!journal.contains("marker-before-7f3") && !journal.contains("marker-after-9c1"), "{journal}");
    assert_eq!(fs::read_dir(r.state.join("blobs")).unwrap().count(), 2);
    undo(&r, &id).unwrap();
    assert_eq!(read(&r, "a.txt"), "marker-before-7f3\n");
}

#[test]
fn undo_puts_the_files_back_when_the_journal_can_not_be_saved() {
    let r = new_run("undo-journal");
    put(&r, "a.txt", "one\n");
    let v = edit(
        &r,
        json!({"request_id": "q1", "edits": [
            {"path": "a.txt", "old": "one", "new": "two"},
            {"path": "n.txt", "create": true, "new": "new\n"}
        ]}),
    )
    .unwrap();
    let id = v["edit_id"].as_str().unwrap().to_string();
    // Comment: a folder where write_atomic puts its temp file makes the journal save (mark_undone) fail after the files were put back
    let blocker = r.state.join(format!("journal.json.tmp.{}", std::process::id()));
    fs::create_dir_all(&blocker).unwrap();
    let err = undo(&r, &id).unwrap_err();
    assert!(err.contains("put back"), "{err}");
    assert_eq!((read(&r, "a.txt"), read(&r, "n.txt")), ("two\n".into(), "new\n".into()));
    fs::remove_dir_all(&blocker).unwrap();
    undo(&r, &id).unwrap();
    assert_eq!(read(&r, "a.txt"), "one\n");
    assert!(!r.root.join("n.txt").exists());
}
