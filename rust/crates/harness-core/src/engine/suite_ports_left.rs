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

use crate::engine::common::load_json;
use crate::engine::r3::agentrun::CLAUDE_TOOLS_DENY;
use crate::engine::r3::extras::{agy_allow_harness, agy_conformance_rules_drop, offer_swarm_hosts, setup_tools_menu};
use crate::engine::r3::hostsetup::{swarm_hosts_setup, SWARM_HOST_SETUP, TEST_RUN_HERE};
use crate::engine::r3::sandbox::{TEST_SETUP_ASK, TEST_SETUP_INTERACTIVE};
use crate::engine::r3::swarmlife::SWARM_RESUME;
use crate::engine::r4b::conform::{conformance_path, CONFORMANCE_HOSTS};
use crate::engine::r4b::home::TEST_ASK_LINE_FN;
use std::sync::{Arc, Mutex};

/// tests/swarm_hosts_test.py: the hosts' run and resume forms, and the Claude tools denied
#[test]
fn swarm_hosts_tables() {
    let agy = &SWARM_RESUME["antigravity"];
    let p = agy.iter().position(|a| *a == "-p").unwrap();
    assert!(agy[p + 1] == "{prompt}" && agy.contains(&"--conversation"), "agy's resume gives -p the prompt as its value: {agy:?}");
    let run: Vec<String> = CONFORMANCE_HOSTS.get("codex").unwrap().clone();
    let resume: Vec<String> = SWARM_RESUME["codex"].iter().map(|s| s.to_string()).collect();
    for t in [&run, &resume] {
        let at = |w: &str| t.iter().position(|a| a == w).unwrap_or(usize::MAX);
        assert!(t.iter().any(|a| a.contains("sandbox_mode=workspace-write")) && t.iter().any(|a| a.contains("approval_policy=never")) && at("-c") < at("exec"), "codex runs and resumes able to write, never stopping for an approval: {t:?}");
    }
    let install = SWARM_HOST_SETUP("opencode").unwrap().install.unwrap();
    assert!(CONFORMANCE_HOSTS.get("opencode").unwrap().iter().any(|a| a == "--auto") && SWARM_RESUME["opencode"].contains(&"--auto") && install.iter().any(|a| a == "@opencode/cli"), "opencode runs and resumes with --auto, from its V2 package: {install:?}");
    assert!(!CLAUDE_TOOLS_DENY().iter().any(|t| t == "MultiEdit"), "no Claude tool that newer versions lack is denied: {:?}", CLAUDE_TOOLS_DENY());
}

/// tests/swarm_hosts_test.py: the Allow rules in agy's settings, for the harness folder, a project's git folder, and a check's throwaway ones
#[test]
fn swarm_hosts_agy_rules() {
    if !alone_in(module_path!(), "swarm_hosts_agy_rules") {
        return;
    }
    let p = Place::project("agy rules");
    let home = p.dir.join("userhome");
    std::fs::create_dir_all(&home).unwrap();
    let h = home.to_string_lossy().into_owned();
    std::env::set_var("HOME", &h);
    std::env::set_var("USERPROFILE", &h);
    // Comment (constraint): agy_allow_harness looks for the Antigravity adapter in the harness folder the install came from; a test binary has no install beside it, so it is pointed at this checkout
    std::env::set_var("LLM_HARNESS_SOURCE", Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join(".."));
    let settings = home.join(".gemini").join("antigravity-cli").join("settings.json");
    let allow = || -> Vec<String> { load_json(&settings, json!({}))["permissions"]["allow"].as_array().cloned().unwrap_or_default().into_iter().filter_map(|v| v.as_str().map(String::from)).collect() };
    let hs = h.replace('\\', "/");
    let note = agy_allow_harness(&[]);
    assert!(allow().contains(&format!("write_file({hs}/.llm_harness)")), "agy's sandbox gets the Allow rule for the harness folder, its folder made when missing: {note:?} {:?}", allow());
    agy_allow_harness(&[home.join("proj").join(".git").to_string_lossy().into_owned()]);
    let a = allow();
    assert!(a.contains(&format!("write_file({hs}/proj/.git)")) && a.len() == 2, "a project's git folder gets its own rule, the harness folder's kept once: {a:?}");
    let tmp = |id: &str| home.join("tmp").join(format!("tonly-conformance-antigravity-{id}")).join(".git").to_string_lossy().into_owned();
    agy_allow_harness(&[tmp("abc"), tmp("def")]);
    let gone = agy_conformance_rules_drop();
    let a = allow();
    assert!(gone == 2 && a.len() == 2 && !a.iter().any(|r| r.contains("tonly-conformance-")), "a check's throwaway rules are taken out, the harness's and a worker's kept: {gone} {a:?}");
    drop(p);
}

#[cfg(unix)]
fn stand_in(dir: &Path, name: &str, exit: i32) {
    use std::os::unix::fs::PermissionsExt;
    let f = dir.join(name);
    let log = dir.join("calls.log");
    // Comment (constraint): PATH holds only the stand-ins, so they name themselves with the shell's own ${0##*/}, not basename
    std::fs::write(&f, format!("#!/bin/sh\necho \"${{0##*/}} $*\" >> '{}'\nexit {exit}\n", log.display())).unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// The host lists swarm_hosts_setup went through, one per run, read from its printed headings.
fn setups_in(out: &str) -> Vec<Vec<String>> {
    let (mut all, mut cur) = (Vec::new(), Vec::new());
    for l in out.lines() {
        if let Some(rest) = l.strip_prefix("=== SWARM HOST: ") {
            cur.push(rest.split(' ').next().unwrap_or("").to_string());
        } else if l.starts_with("=== SWARM HOSTS ===") {
            all.push(std::mem::take(&mut cur));
        }
    }
    all
}

fn verdict(m: &Map<String, Value>, host: &str) -> String {
    m.get(host).and_then(Value::as_str).unwrap_or("").to_string()
}

/// tests/swarm_hosts_test.py: --swarm-hosts and setup's step, with stand-in host programs on a PATH of their own (Unix only: the stand-ins are shell scripts). A host's conformance verdict and the free disk space come from the TEST_CONFORMANCE_HOST and TEST_DISK_FREE hooks.
#[cfg(unix)]
#[test]
fn swarm_hosts_setup_flow() {
    if !alone_in(module_path!(), "swarm_hosts_setup_flow") {
        return;
    }
    let p = Place::project("swarm hosts");
    let (home, bin) = (p.dir.join("userhome"), p.dir.join("bin"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&bin).unwrap();
    std::env::set_var("HOME", &home);
    // Comment (constraint): nothing real is found, installed or run: PATH holds only the stand-ins, installs go to the run_here hook, a host's check to the conformance hook (the real one starts the host program) and the free disk space to the disk hook
    std::env::set_var("PATH", &bin);
    std::env::remove_var("LLM_SKIP_CLAUDE");
    let asked = Arc::new(Mutex::new(Vec::<String>::new()));
    let answers = Arc::new(Mutex::new(Vec::<bool>::new()));
    let always_yes = Arc::new(Mutex::new(false));
    {
        let (asked, answers, always_yes) = (asked.clone(), answers.clone(), always_yes.clone());
        *TEST_SETUP_ASK.lock().unwrap() = Some(Box::new(move |q: &str| {
            asked.lock().unwrap().push(q.to_string());
            let mut a = answers.lock().unwrap();
            *always_yes.lock().unwrap() || (!a.is_empty() && a.remove(0))
        }));
    }
    let ran = Arc::new(Mutex::new(Vec::<Vec<String>>::new()));
    let leaves_shim = Arc::new(Mutex::new(false));
    let installs_ok = Arc::new(Mutex::new(false));
    {
        let (ran, leaves_shim, installs_ok, bin) = (ran.clone(), leaves_shim.clone(), installs_ok.clone(), bin.clone());
        *TEST_RUN_HERE.lock().unwrap() = Some(Box::new(move |cmd: &[String]| {
            ran.lock().unwrap().push(cmd.to_vec());
            let npm_install = cmd.get(1..3) == Some(&["install".to_string(), "-g".to_string()][..]);
            if *installs_ok.lock().unwrap() && npm_install {
                stand_in(&bin, "codex", 0);
                return "0".to_string();
            }
            if *leaves_shim.lock().unwrap() && npm_install {
                stand_in(&bin, "codex", 1);
            }
            "1".to_string()
        }));
    }
    let checked = Arc::new(Mutex::new(Vec::<String>::new()));
    let verdicts_given = Arc::new(Mutex::new(Vec::<&'static str>::new()));
    {
        let (checked, verdicts_given) = (checked.clone(), verdicts_given.clone());
        *crate::engine::r4b::conform::TEST_CONFORMANCE_HOST.lock().unwrap() = Some(Box::new(move |host: &str| {
            checked.lock().unwrap().push(host.to_string());
            let mut v = verdicts_given.lock().unwrap();
            json!({"verdict": if v.is_empty() { "FAIL" } else { v.remove(0) }, "version": "1.0"})
        }));
    }
    *crate::engine::r3::extras::TEST_DISK_FREE.lock().unwrap() = Some(1e12);
    let save_verdicts = |v: Value| save_json(Path::new(&conformance_path()), &v).unwrap();
    let set_answers = |v: &[bool]| *answers.lock().unwrap() = v.to_vec();
    let is_install = |c: &Vec<String>| c.get(1..3) == Some(&["install".to_string(), "-g".to_string()][..]);

    stand_in(&bin, "opencode", 0);
    save_verdicts(json!({"opencode": {"verdict": "PASS", "version": "0.9"}}));
    let mut res = Map::new();
    let out = captured(|| res = swarm_hosts_setup(None, false));
    let saved = load_json(Path::new(&conformance_path()), json!({}));
    assert!(verdict(&res, "opencode") == "PASS" && saved["opencode"]["version"] == "0.9", "a host that passed before is left alone: {saved} {out}");
    assert!(verdict(&res, "antigravity") == "NOT INSTALLED" && !ran.lock().unwrap().iter().any(|c| c.join(" ").contains("antigravity.google")), "a host with no install known for this system says so and is not tried: {res:?} {out}");
    assert!(verdict(&res, "codex") == "NOT INSTALLED" && ran.lock().unwrap().is_empty() && !asked.lock().unwrap().iter().any(|q| q.starts_with("codex is not installed")), "without npm an npm install is not tried: {res:?} {:?}", asked.lock().unwrap());

    stand_in(&bin, "npm", 0);
    let codex = vec!["codex".to_string()];
    *crate::engine::r3::extras::TEST_DISK_FREE.lock().unwrap() = Some(5e8);
    set_answers(&[true]);
    let out = captured(|| res = swarm_hosts_setup(Some(&codex), false));
    assert!(verdict(&res, "codex") == "NOT INSTALLED" && ran.lock().unwrap().is_empty() && checked.lock().unwrap().is_empty() && !asked.lock().unwrap().iter().any(|q| q.starts_with("codex is not installed")), "with too little disk space no install is tried: {res:?} {out}");
    *crate::engine::r3::extras::TEST_DISK_FREE.lock().unwrap() = Some(1e12);

    *installs_ok.lock().unwrap() = true;
    *verdicts_given.lock().unwrap() = vec!["PASS"];
    set_answers(&[true]);
    let out = captured(|| res = swarm_hosts_setup(Some(&codex), false));
    assert!(verdict(&res, "codex") == "PASS" && ran.lock().unwrap().iter().any(|c| is_install(c)) && *checked.lock().unwrap() == codex, "a missing npm program is installed when the user agrees, then checked: {res:?} {:?} {out}", checked.lock().unwrap());
    *installs_ok.lock().unwrap() = false;

    checked.lock().unwrap().clear();
    *verdicts_given.lock().unwrap() = vec!["NOT SIGNED IN", "PASS"];
    set_answers(&[true]);
    let _ = std::fs::remove_file(bin.join("calls.log"));
    let out = captured(|| res = swarm_hosts_setup(Some(&codex), true));
    let calls = std::fs::read_to_string(bin.join("calls.log")).unwrap_or_default();
    let signin = SWARM_HOST_SETUP("codex").unwrap().signin;
    assert!(!signin.is_empty() && calls.lines().any(|l| l == format!("codex {}", signin[1..].join(" "))), "codex has a sign-in, run as the installed program: {signin:?} {calls:?}");
    assert!(verdict(&res, "codex") == "PASS" && checked.lock().unwrap().len() == 2 && asked.lock().unwrap().iter().any(|q| q.starts_with("codex is not signed in")), "NOT SIGNED IN gets its sign-in opened, then passes: {res:?} {:?} {out}", asked.lock().unwrap());
    let saved = load_json(Path::new(&conformance_path()), json!({}));
    assert!(saved["codex"]["verdict"] == "PASS" && saved["codex"]["version"] == "1.0" && saved["opencode"]["version"] == "0.9", "the verdicts are saved where the swarm gate reads them, the other hosts' kept: {saved}");
    let _ = std::fs::remove_file(bin.join("codex"));
    ran.lock().unwrap().clear();

    *leaves_shim.lock().unwrap() = true;
    set_answers(&[true]);
    let codex = vec!["codex".to_string()];
    let out = captured(|| res = swarm_hosts_setup(Some(&codex), false));
    assert!(verdict(&res, "codex") == "NOT INSTALLED" && ran.lock().unwrap().iter().any(|c| is_install(c)) && !out.contains("=== CONFORMANCE"), "a failed install that leaves a shim is not installed, and not checked: {res:?} {out}");
    ran.lock().unwrap().clear();
    set_answers(&[true]);
    let out = captured(|| res = swarm_hosts_setup(Some(&codex), false));
    assert!(ran.lock().unwrap().iter().any(|c| is_install(c)) && out.contains("does not start"), "a program that does not start is offered for install again: {:?} {out}", ran.lock().unwrap());

    for n in ["opencode", "codex"] {
        let _ = std::fs::remove_file(bin.join(n));
    }
    *leaves_shim.lock().unwrap() = false;
    *TEST_SETUP_INTERACTIVE.lock().unwrap() = Some(true);
    let mut setups: Vec<Vec<String>> = Vec::new();
    let offer = |setups: &mut Vec<Vec<String>>| setups.extend(setups_in(&captured(|| offer_swarm_hosts(false))));
    let hosts = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<String>>();
    save_verdicts(json!({"claude-code": {"verdict": "PASS"}, "codex": {"verdict": "NOT SIGNED IN"}}));
    set_answers(&[true]);
    offer(&mut setups);
    assert_eq!(setups, vec![hosts(&["codex", "opencode", "antigravity"])], "an update offers the hosts not ready and sets up only those");
    set_answers(&[false]);
    offer(&mut setups);
    set_answers(&[true]);
    offer(&mut setups);
    assert_eq!(setups.len(), 1, "a declined set is not offered again: {setups:?}");
    save_verdicts(json!({"claude-code": {"verdict": "PASS"}, "codex": {"verdict": "PASS"}}));
    offer(&mut setups);
    assert_eq!(setups.last(), Some(&hosts(&["opencode", "antigravity"])), "a changed set is offered again: {setups:?}");
    set_answers(&[false]);
    offer(&mut setups);
    *TEST_ASK_LINE_FN.lock().unwrap() = Some(Box::new(|_: &str| Some("m".to_string())));
    *always_yes.lock().unwrap() = true;
    let out = captured(|| {
        setup_tools_menu();
    });
    setups.extend(setups_in(&out));
    let prof = load_json(&p.dir.join("home").join("setup_profile.json"), json!({}));
    assert!(prof["profile"] == "minimal" && setups.last() == Some(&hosts(&["opencode", "antigravity"])) && setups.len() == 3, "the menu's o switches the install profile and offers the declined hosts again: {prof} {setups:?} {out}");
    drop(p);
}
