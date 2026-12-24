// /llm_harness/rust/crates/harness-core/src/engine/suite_ports_install.rs
//! The checks of tests/install_after_keep_test.py, and those of tests/brief_size_test.py that called harness.py's own functions.

use super::r1::tee::OutputTee;
use super::r2::output::{cut_results, page_output, print_more, split_footer_rules, spool_path};
use super::r4b::install::{install_after_keep, install_cmd, install_kept, install_later};
use super::suite_ports_short::{alone_in, captured, git, Place};
use crate::engine::common::*;
use crate::engine::pyutil::clen;
use crate::engine::OUTPUT_BUDGET;
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The last three checks of tests/unsend_test.py: a footer that alone nearly fills the budget.
#[test]
fn unsend_long_footer() {
    let rules: String = (0..30).map(|i| format!("[L1-R{i:02}] {}\n", "r".repeat(900))).collect();
    let results: String = (0..200).map(|i| format!("result line {i} {}\n", "x".repeat(60))).collect();
    let text = format!("=== llm_harness ===\n{results}\n=== THIS SESSION: s ===\n=== L1 CONTRACT (standing rules; apply, never echo) ===\n{rules}=== UNFINISHED WORK: none ===\n");
    let (shown, more) = cut_results(&text, None);
    assert!(more.is_some_and(|m| !m.is_empty()) && shown.contains("=== OUTPUT CUT") && !shown.contains("result line 199"), "results give way entirely when the footer alone nearly fills the budget");
    let (kept, late) = split_footer_rules(&shown, None);
    assert!(clen(&kept) <= OUTPUT_BUDGET, "the output stays under the budget: {}", clen(&kept));
    assert!(kept.contains("=== RULES CONTINUED") && late.contains("[L1-R29]") && !kept.contains("[L1-R29]"), "the last rules move to the next run");
    assert!(kept.trim_end().ends_with("=== UNFINISHED WORK: none ===") && kept.contains("[L1-R00]"), "with the footer's end whole");
    assert_eq!(split_footer_rules("small\n", None), ("small\n".to_string(), String::new()), "an output under the budget is left alone");
}

/// tests/install_after_keep_test.py, with the real installer steps: a stand-in run.sh in a harness folder of its own, and an install folder of its own.
// Comment (constraint): the installer runs run.cmd on Windows, where this stand-in is not written, so Windows is not covered here
#[cfg(unix)]
#[test]
fn a_keep_judges_the_install_by_its_files() {
    if !alone_in(module_path!(), "a_keep_judges_the_install_by_its_files") {
        return;
    }
    let p = Place::project("keep install");
    let (src, inst) = (p.dir.join("project"), p.dir.join("inst"));
    std::fs::create_dir_all(&inst).unwrap();
    std::env::set_var("LLM_HARNESS_SELF", inst.join("harness.py"));
    std::env::set_var("LLM_HARNESS_SOURCE", &src);
    std::env::set_current_dir(&src).unwrap();
    std::fs::write(src.join("workflow_commands.txt"), "new\n").unwrap();
    std::fs::write(src.join("harness.py"), "# new\n").unwrap();
    let keep = |run: &str, later: bool| {
        for f in std::fs::read_dir(&inst).unwrap().flatten() {
            std::fs::remove_file(f.path()).unwrap();
        }
        std::fs::write(src.join("run.sh"), run).unwrap();
        git(&src, &["add", "-A"]);
        git(&src, &["commit", "-qm", "kept", "--allow-empty"]);
        captured(|| {
            if later {
                install_later();
            }
            install_after_keep();
            if later {
                install_kept();
            }
        })
    };
    let brings = format!("cd \"$(dirname \"$0\")\" && cp harness.py workflow_commands.txt run.sh '{}'\n", inst.display());
    for later in [false, true] {
        let out = keep("exit 0\n", later);
        assert!(out.contains("[NOT INSTALLED]") && !out.contains("INSTALLED: "), "an install that exits 0 but leaves the files old is no install (later: {later}): {out}");
        assert!(out.contains("harness.py") && out.contains(&format!("@DESK --run {}", install_cmd())), "it names a file and the command a chat sends (later: {later}): {out}");
        let out = keep(&brings, later);
        assert!(out.contains("INSTALLED: ") && out.contains("the next harness command runs") && !out.contains("[NOT INSTALLED]"), "one that brings the files up to date is an install (later: {later}): {out}");
        let out = keep("exit 2\n", later);
        assert!(out.contains("[NOT INSTALLED] the install exited 2"), "a failing one names its exit code (later: {later}): {out}");
    }
}

/// An install and a harness folder without harness.py: the push after a keep starts the installed program, an update runs from the folder, and an older install with harness.py keeps its own way.
// Comment (constraint): the stand-in programs are shell scripts, so Windows is not covered here
#[cfg(unix)]
#[test]
fn an_install_without_harness_py_runs_its_program() {
    if !alone_in(module_path!(), "an_install_without_harness_py_runs_its_program") {
        return;
    }
    use super::r2::delegate::rust_program;
    use super::r4b::install::{is_harness_folder, push_after_keep, update_install, JUST_INSTALLED};
    use std::os::unix::fs::PermissionsExt;
    let p = Place::project("no python");
    let (src, inst) = (p.dir.join("project"), p.dir.join("inst"));
    std::fs::create_dir_all(inst.join("bin")).unwrap();
    std::fs::create_dir_all(src.join("rust")).unwrap();
    for k in ["LLM_HARNESS_ENGINE", "LLM_HARNESS_SELF"] {
        std::env::remove_var(k);
    }
    let harness = inst.join("harness.py").to_string_lossy().into_owned();
    assert_eq!(rust_program(&harness), None, "no program, nothing to run");
    let exe = inst.join("bin").join("llm_harness");
    std::fs::write(&exe, "#!/bin/sh\necho \"$@\" > \"$(dirname \"$0\")/args\"\necho pushed > \"$LLM_HARNESS_PUSH_KEPT_OUT\"\n").unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(rust_program(&harness).as_deref(), exe.to_str(), "without harness.py the program is what runs, whatever the switch");
    std::fs::write(&harness, "").unwrap();
    // Comment (decision): leader PM-377, the owner's words: "Why not use rust?": with no switch written the installed program runs; only a switch saying python keeps harness.py
    assert_eq!(rust_program(&harness).as_deref(), exe.to_str(), "an install that never switched runs its program");
    std::fs::write(inst.join("engine.txt"), "python\n").unwrap();
    assert_eq!(rust_program(&harness), None, "an install switched to python keeps harness.py");
    std::fs::remove_file(inst.join("engine.txt")).unwrap();
    std::fs::remove_file(&harness).unwrap();

    std::env::set_current_dir(&src).unwrap();
    *JUST_INSTALLED.lock().unwrap() = vec![inst.to_string_lossy().into_owned()];
    assert!(push_after_keep(), "the installed program's exit code says the push went through");
    let args = std::fs::read_to_string(inst.join("bin").join("args")).unwrap();
    assert!(args.starts_with("--engine --workspace ") && args.trim_end().ends_with("--push-kept"), "{args}");

    std::env::set_var("LLM_HARNESS_SOURCE", &src);
    let s = src.to_string_lossy().into_owned();
    std::fs::write(src.join("run.sh"), "touch ran\n").unwrap();
    std::fs::write(src.join("workflow_commands.txt"), "w\n").unwrap();
    let mut rc = 0;
    let out = captured(|| rc = update_install(false));
    assert!(rc == 1 && !is_harness_folder(&s) && out.contains("[NOT UPDATED] no harness folder to update from"), "rules alone are no harness folder: {out}");
    std::fs::write(src.join("rust").join("Cargo.toml"), "").unwrap();
    let out = captured(|| rc = update_install(false));
    assert!(rc == 0 && is_harness_folder(&s) && src.join("ran").is_file(), "the Rust sources make it one: {out}");
}

const B: usize = 6000;
const HEAD: &str = "=== llm_harness v3 | EXECUTING ===\n=== RUN: ls ===\n  a.py\n";
const FOOT: &str = "=== THIS SESSION: s ===\n=== L1 CONTRACT (standing rules; apply, never echo) ===\n[L1-Core] the rules\n";

fn card() -> String {
    "=== SYNTAX CARD (shown once) ===\n".to_string() + &(0..300).map(|i| format!("card line {i}\n")).collect::<String>()
}

fn work() -> String {
    "\n=== WORKFLOW AND RULES (once) ===\n".to_string() + &(0..400).map(|i| format!("workflow line {i}\n")).collect::<String>()
}

fn results() -> String {
    "hdr\n=== RUN: big ===\n".to_string() + &(0..600).map(|i| format!("result line {i:05} {}\n", "x".repeat(60))).collect::<String>()
}

/// tests/brief_size_test.py: page_output and cut_results on made-up text.
#[test]
fn brief_size_pages() {
    let page = |t: &str, s: &str| page_output(t, s, Some(B), false, true);
    let small = format!("{HEAD}{FOOT}");
    assert_eq!(page(&small, ""), (small.clone(), String::new()), "a small output is shown as it is");
    let big = format!("{HEAD}{}{}{FOOT}", card(), work());
    let (shown, spool) = page(&big, "");
    assert!(clen(&shown) <= B, "a big first output stays under the budget: {}", clen(&shown));
    assert!(shown.contains("a.py") && shown.trim_end().ends_with("[L1-Core] the rules"), "its results and footer are kept: {shown}");
    assert!(spool.contains("card line 299") && spool.contains("workflow line 399") && shown.contains("BRIEF HELD BACK") && !shown.contains("card line 299"), "{shown}");
    assert_eq!(page(&big, &spool).1, spool, "a second handshake does not spool the brief twice");
    assert_eq!(page("AGENT TURN 2 starts\n", &spool), ("AGENT TURN 2 starts\n".to_string(), spool.clone()), "no part rides on an output without a run's footer");
    let (mut left, mut parts, mut got) = (spool.clone(), 0, String::new());
    while !left.is_empty() {
        let (shown, next) = page(&small, &left);
        assert!(clen(&shown) <= B && next.len() < left.len() && shown.find("BRIEF, CONTINUED").unwrap() < shown.find("=== THIS SESSION").unwrap(), "{shown}");
        got += &left[..left.len() - next.len()];
        (left, parts) = (next, parts + 1);
    }
    assert!(parts > 1 && got == spool, "later runs carry the rest, all of it: {parts}");
    let (shown, next) = page(&small, "x\n");
    assert!(shown.contains("this is its last part") && next.is_empty());
    let over = HEAD.to_string() + &(0..2000).map(|i| format!("result {i}\n")).collect::<String>() + FOOT;
    assert_eq!(page(&over, ""), (over.clone(), String::new()), "an output big for its own results is left whole");
    assert_eq!(page(&over, "waiting\n"), (over.clone(), "waiting\n".to_string()), "too little room leaves the spool for later");

    let whole = results();
    let (shown, more) = cut_results(&format!("{whole}{FOOT}"), None);
    let more = more.unwrap();
    assert!(clen(&shown) <= OUTPUT_BUDGET && shown.ends_with(FOOT) && more.starts_with("result line"), "cut at a line, the footer whole");
    assert_eq!(shown.split("=== OUTPUT CUT").next().unwrap().to_string() + &more, whole, "nothing is lost");
    assert_eq!(cut_results(&small, None), (small.clone(), None), "an output under the budget is not cut");
    assert_eq!(cut_results(&whole.repeat(2), None).1, None, "nor one with no footer");
}

struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// tests/brief_size_test.py: held output, its spill, and @MORE.
#[test]
fn brief_size_held_output() {
    if !alone_in(module_path!(), "brief_size_held_output") {
        return;
    }
    let _p = Place::project("brief size");
    for (k, v) in [("LLM_HARNESS_EXPERIMENTAL_CONTEXT", "1"), ("LLM_HARNESS_AGENT", "claude-code"), ("LLM_HARNESS_HOST_SESSION", "tee-test")] {
        std::env::set_var(k, v);
    }
    let held = |secs: f64| {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let tee = Arc::new(OutputTee::new(Box::new(Sink(buf.clone()))));
        tee.hold(Some(secs));
        (tee, move || String::from_utf8(buf.lock().unwrap().clone()).unwrap())
    };
    let spool = || load_json(Path::new(&spool_path()), json!({}));

    let (tee, seen) = held(60.0);
    tee.write(&format!("{HEAD}{}{}", card(), work()));
    tee.write(FOOT);
    assert_eq!(seen(), "", "held output is not written before the run ends");
    tee.release();
    assert!(!seen().is_empty() && clen(&seen()) <= OUTPUT_BUDGET && seen().matches("a.py").count() == 1, "at the end it is written once: {}", seen());

    let (tee, seen) = held(0.2);
    tee.write(&format!("{HEAD}{}", card()));
    std::thread::sleep(Duration::from_millis(500));
    tee.write("late line\n");
    let v = seen();
    assert!(v.contains("a.py") && !v.contains("card line 5") && v.contains("BRIEF HELD BACK") && !v.contains("late line"), "a long run spills, and holds its later lines again: {v}");
    tee.release();
    let v = seen();
    assert!(v.ends_with("late line\n") && v.matches("late line").count() == 1 && v.matches("a.py").count() == 1, "those are written at the end, once: {v}");
    assert!(spool()["text"].as_str().unwrap_or("").contains("card line 5"), "the card waits for the next runs");

    std::env::set_var("LLM_HARNESS_HOST_SESSION", "cut-test");
    let (tee, seen) = held(60.0);
    tee.write(&results());
    tee.write(FOOT);
    tee.release();
    assert!(clen(&seen()) <= OUTPUT_BUDGET && seen().ends_with(FOOT) && spool()["more"].as_str().unwrap_or("").starts_with("result line"), "too much output arrives cut, footer whole, the rest saved");

    std::env::set_var("LLM_HARNESS_HOST_SESSION", "few-test");
    let rules: String = (0..40).map(|i| format!("[L1-R{i}] {}\n", "r".repeat(1000))).collect();
    let (tee, seen) = held(60.0);
    tee.write(HEAD);
    tee.write(&format!("=== THIS SESSION: s ===\n=== L1 CONTRACT (standing rules; apply, never echo) ===\n{rules}=== UNFINISHED WORK: none ===\n"));
    tee.release();
    let v = seen();
    assert!(clen(&v) <= OUTPUT_BUDGET && v.starts_with(HEAD) && !v.contains("=== OUTPUT CUT") && v.contains("=== RULES CONTINUED"), "small results stay, and the rules give way: {v}");
    assert!(spool()["text"].as_str().unwrap_or("").contains("[L1-R39]") && spool()["more"].is_null(), "the rules that did not fit wait for the next run");

    std::env::set_var("LLM_HARNESS_HOST_SESSION", "more-test");
    let more = results();
    std::fs::create_dir_all(Path::new(&spool_path()).parent().unwrap()).unwrap();
    std::fs::write(spool_path(), json!({"text": "BRIEF-REST", "more": more}).to_string()).unwrap();
    let (mut got, mut rounds) = (String::new(), 0);
    while rounds < 20 {
        let out = captured(print_more);
        if out.contains("nothing waits") {
            break;
        }
        got += out.split_once(" ===\n").unwrap().1;
        rounds += 1;
    }
    let lines = |t: &str| t.lines().filter(|l| !l.is_empty()).map(str::to_string).collect::<Vec<_>>();
    assert!(rounds > 1 && lines(&got) == lines(&more), "@MORE gives the saved results back in parts until the last: {rounds}");
    assert_eq!(spool()["text"], Value::from("BRIEF-REST"), "and leaves the brief's spool as it was");
}
