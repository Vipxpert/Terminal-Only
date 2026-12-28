// /llm_harness/rust/crates/harness-core/src/engine/suite_ports.rs
//! The checks of the Python suites that import harness.py in-process (tests/<name>_test.py), ported to the Rust functions they test, so they keep guarding the engine once harness.py is gone; each test names its suite.

use crate::engine::r1::io::{decode_payload, PAYLOAD_WARNINGS};
use crate::engine::r1::run::run_source_writes;
use crate::engine::r2::deskguard::ps_quote_problem;
use crate::engine::r3::opsexpand::expand_redo;
use crate::engine::r4::rule_ops::layer_core_case_skill;
use crate::engine::r4::signals::rule_catalog;
use crate::engine::r4b::cases::{case_index, case_signals, l1_cases};
use std::sync::Mutex;

/// The suites share the engine's globals (the workspace, the warnings list), so they run one at a time.
pub(crate) static SERIAL: Mutex<()> = Mutex::new(());

fn rules_text() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../workflow_commands.txt")).expect("workflow_commands.txt beside the repository root")
}

/// tests/run_bash_test.py (the Windows-only pick of bash runs only where harness.py's suite runs on Windows)
#[test]
fn run_bash() {
    use crate::engine::r1::run::wsl_launcher;
    assert!(wsl_launcher(Some(r"C:\Windows\System32\bash.exe")), "WSL's System32 launcher is recognized");
    assert!(wsl_launcher(Some("C:/Users/a/AppData/Local/Microsoft/WindowsApps/bash.exe")), "WSL's WindowsApps alias is recognized");
    assert!(!wsl_launcher(Some(r"C:\Program Files\Git\bin\bash.exe")), "Git Bash is not taken for WSL");
}

/// tests/write_retry_test.py: a held file (EINVAL, EACCES) is retried, a full disk is not
#[test]
fn write_retry() {
    use crate::engine::r1::io::{transient_write_error, write_bytes};
    assert!(transient_write_error(&std::io::Error::from_raw_os_error(22)), "EINVAL from a file held for a moment is retried");
    assert!(transient_write_error(&std::io::Error::from_raw_os_error(13)), "EACCES the same");
    assert!(!transient_write_error(&std::io::Error::from_raw_os_error(28)), "ENOSPC fails at once");
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let back = std::env::current_dir().unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").into());
    let dir = std::env::temp_dir().join(format!("harness-retry-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Comment (constraint): every harness write is logged to the workspace's writes.log, found from the cwd; run from the crate folder, a test would leave .llm_harness/writes.log in the source tree
    std::env::set_current_dir(&dir).unwrap();
    let target = dir.join("f.txt");
    let wrote = write_bytes(target.to_str().unwrap(), b"done\n");
    let read = std::fs::read(&target);
    std::env::set_current_dir(&back).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(wrote.is_ok(), "a plain write succeeds");
    assert_eq!(read.unwrap(), b"done\n");
}

/// tests/json_atomic_test.py: a reader never sees a state file empty or half-written, and no temp file is left
#[test]
fn json_atomic() {
    use crate::engine::common::{load_json, save_json_raw};
    use serde_json::{json, Map, Value};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let dir = std::env::temp_dir().join(format!("harness-atomic-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("sessions.json");
    let mut big = Map::new();
    for i in 0..400 {
        big.insert(format!("session{i}"), json!({"aim": "an aim that is long enough to make the file big ".repeat(4), "n": i}));
    }
    let big = Value::Object(big);
    save_json_raw(&path, &big).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let (p2, s2) = (path.clone(), stop.clone());
    let reader = std::thread::spawn(move || {
        let mut bad = vec![];
        while !s2.load(Ordering::SeqCst) {
            let got = load_json(&p2, Value::Null);
            if got.as_object().map_or(true, |o| o.len() != 400) {
                bad.push(got.as_object().map(|o| o.len()));
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        bad
    });
    for _ in 0..300 {
        save_json_raw(&path, &big).unwrap();
    }
    stop.store(true, Ordering::SeqCst);
    let bad = reader.join().unwrap();
    assert!(bad.is_empty(), "a reader never sees a state file empty or half-written: {} bad reads, e.g. {:?}", bad.len(), &bad[..bad.len().min(5)]);
    let left: Vec<String> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".tmp")).collect();
    assert!(left.is_empty(), "no temp files are left behind: {left:?}");
    assert_eq!(load_json(&dir.join("missing.json"), json!("none")), json!("none"), "a file that really is missing gives the default at once");
    let _ = std::fs::remove_dir_all(&dir);
}

/// tests/note_when_test.py (the footer half runs the program)
#[test]
fn note_when() {
    use crate::engine::r4::layered::{layer_rule_check, layer_step};
    use crate::engine::r4::notes::note_rule;
    use serde_json::json;
    let r = note_rule(&json!({"id": "N9", "text": "(when: ledger, dirty) SHORT || LONG"}));
    let (pos, _) = layer_step(&r, None, &[], None);
    assert_eq!(pos["at"], "waiting", "a conditioned note waits while none of its signals holds: {pos}");
    let (pos, fired) = layer_step(&r, Some(&pos), &["dirty".to_string()], None);
    assert!(pos["at"] == "brief" && fired.is_some(), "a signal opens it at its brief: {pos}");
    let (pos, _) = layer_step(&r, Some(&pos), &[], None);
    assert_eq!(pos["at"], "waiting", "it goes back to waiting once none holds: {pos}");
    let problems = layer_rule_check(&r, "note N9");
    assert!(problems.is_empty(), "its rule passes the layered rule checks: {problems:?}");
}

/// tests/event_log_test.py: the event log stays bounded, but an unread message to a live session survives the trim
#[test]
fn event_log() {
    use crate::engine::common::{load_json, save_json_raw};
    use crate::engine::r2::events::log_event;
    use crate::engine::r2::scopes::events_path;
    use crate::engine::r2::sessions::sessions_path;
    use crate::engine::r2::state::state_lock;
    use serde_json::{json, Value};
    use std::path::Path;
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    fresh_home("events");
    let ws = std::env::temp_dir().join(format!("harness-events-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();
    crate::engine::r4::workspace::enter_workspace(Some(&ws.to_string_lossy()));
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64();
    let sessions = |seen: i64| save_json_raw(Path::new(&sessions_path()), &json!({"alpha": {"seen_seq": seen, "last_active": now}})).unwrap();
    let log = || load_json(Path::new(&events_path()), json!({}));
    let texts = |l: &Value| l["events"].as_array().cloned().unwrap_or_default().iter().map(|e| e["text"].as_str().unwrap_or("").to_string()).collect::<Vec<String>>();
    {
        let _lock = state_lock("event_log test").expect("the state lock");
        sessions(0);
        log_event(json!({"session": "beta", "kind": "message", "to": "alpha", "text": "keep me"}));
        log_event(json!({"session": "beta", "kind": "message", "to": "nobody", "text": "to nobody"}));
        for i in 0..250 {
            log_event(json!({"session": "beta", "kind": "scope", "text": format!("noise {i}")}));
        }
    }
    let t = texts(&log());
    assert!(t.iter().any(|x| x == "keep me"), "an unread message survives 250 newer events ({} kept)", t.len());
    assert!(!t.iter().any(|x| x == "to nobody"), "a message to a session that does not exist is trimmed like the rest");
    assert_eq!(t.len(), 201, "the log stays bounded: the newest 200 plus the one unread message");
    {
        let _lock = state_lock("event_log test").expect("the state lock");
        sessions(log()["seq"].as_i64().unwrap_or(0));
        log_event(json!({"session": "beta", "kind": "scope", "text": "one more"}));
    }
    let t = texts(&log());
    let _ = std::fs::remove_dir_all(&ws);
    assert!(!t.iter().any(|x| x == "keep me") && t.len() == 200, "once the chat has read it, it is trimmed like the rest ({} kept)", t.len());
}

/// tests/gh_account_test.py (its parser checks; the fake-gh runs are in the suite)
#[test]
fn gh_account() {
    use crate::engine::r1::git_accounts::parse_gh_accounts;
    let sample = serde_json::json!({"hosts": {"github.com": [
        {"state": "success", "active": false, "host": "github.com", "login": "alice"},
        {"state": "success", "active": true, "host": "github.com", "login": "bob"},
        {"state": "error", "active": false, "host": "github.com", "login": "carol"}],
        "other.example": [{"state": "success", "active": true, "host": "other.example", "login": "dave"}]}})
    .to_string();
    assert_eq!(parse_gh_accounts(&sample, "github.com"), (vec!["alice".to_string(), "bob".to_string()], Some("bob".to_string())), "the parser keeps healthy accounts of the asked host and finds the active one");
    let none = (Vec::<String>::new(), None);
    assert!(parse_gh_accounts("not json", "github.com") == none && parse_gh_accounts("{}", "github.com") == none && parse_gh_accounts(&sample, "gitlab.com") == none, "garbage, an empty object and an unknown host give no accounts");
}

/// tests/code_only_test.py: strings and comments are stripped from a line
#[test]
fn code_only() {
    use crate::engine::r1::scope::code_only as strip;
    let a = strip(r#"a("say \"hi\" //x") + b"#, true);
    assert!(!a.contains("hi") && a.contains("a(") && a.trim_end().ends_with('b'), "an escaped quote does not end the string early: {a}");
    let b = strip("f(`http://example.com`) + g", true);
    assert!(!b.contains("example") && b.trim_end().ends_with('g'), "a backtick string with // inside is stripped whole: {b}");
    let c = strip("x = 1; /* note */ y = 2 // tail", true);
    assert!(!c.contains("note") && !c.contains("tail") && c.contains("x = 1;") && c.contains("y = 2"), "block and line comments are stripped: {c}");
}

/// tests/run_ps_unwrap_test.py: a 'powershell -Command "<text>"' @RUN runs <text> directly
#[test]
fn run_ps_unwrap() {
    use crate::engine::r3::agentrun::unwrap_powershell;
    let cases: [(&str, Option<&str>); 7] = [
        (r#"powershell -Command "1..3 | % { $_ * 2 }""#, Some("1..3 | % { $_ * 2 }")),
        (r#"powershell -NoProfile -NonInteractive -Command "for ($i=0; $i -lt 2; $i++) { $i }""#, Some("for ($i=0; $i -lt 2; $i++) { $i }")),
        (r#"pwsh.exe -ExecutionPolicy Bypass -c "Write-Output `"hi $env:USERNAME`"""#, Some(r#"Write-Output "hi $env:USERNAME""#)),
        ("powershell -Command 'Get-Date'", None),
        ("powershell -File run.ps1", None),
        (r#"powershell -Command "a" "b""#, None),
        (r#"python -c "print(1)""#, None),
    ];
    for (cmd, want) in cases {
        assert_eq!(unwrap_powershell(cmd).as_deref(), want, "{cmd}");
    }
}

/// tests/script_gap_test.py (its in-process half; the footer half runs the engine)
#[test]
fn script_gap() {
    use crate::engine::r4::layer_print::script_gap_note as gap;
    assert_eq!(gap(Some("5"), Some("6")), "", "no line for the next number in a row");
    assert_eq!(gap(None, Some("9")), "", "no line for a session's first script");
    assert!(gap(Some("5"), Some("7")).contains("NUMBERS SKIPPED: 6 went"), "one skipped number is named alone");
    assert!(gap(Some("P-11"), Some("CR-14")).contains("NUMBERS SKIPPED: 12-13 went") && gap(Some("P-11"), Some("P-12")).is_empty(), "ids with action letters count by their number");
    let run = gap(Some("5"), Some("9"));
    assert!(run.contains("NUMBERS SKIPPED: 6-8 went") && run.contains("previous script was 5"), "a run as a range: {run}");
}

/// tests/sandbox_mount_test.py: a container that sees the project folder empty is caught
#[test]
fn sandbox_mount() {
    use crate::engine::r3::sandbox::sandbox_mount_missing as missing;
    let root = std::env::temp_dir().join(format!("mount-ws-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    for n in ["src", "Cargo.toml", ".git"] {
        std::fs::write(root.join(n), b"").unwrap();
    }
    let r = root.to_str().unwrap();
    let mut got = missing(r, "");
    got.sort();
    assert_eq!(got, vec!["Cargo.toml".to_string(), "src".to_string()], "an empty /work is caught, naming the files it lacks");
    assert!(missing(r, ".git\nCargo.toml\nsrc\n").is_empty(), "a /work that sees the project passes");
    assert!(missing(root.join("nope").to_str().unwrap(), "").is_empty(), "a folder that cannot be read is not blamed on the mount");
    let _ = std::fs::remove_dir_all(&root);
}

/// tests/block_bounds_brace_test.py: a brace-language definition stays together
#[test]
fn block_bounds_brace() {
    use crate::engine::r1::scope::block_bounds;
    let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let cs = v(&["class A", "{", "    public void Foo<T>(int a)", "    where T : class", "    {", "        x();", "    }", "", "    public void Bar()", "    {", "    }", "}"]);
    assert_eq!(block_bounds(&cs, 2, false).1, 7, "a C# method with a where clause ends at its closing brace");
    let c = v(&["int main()", "{", "    goto cleanup;", "cleanup:", "    return 0;", "}"]);
    assert_eq!(block_bounds(&c, 0, false).1, 6, "a C function with a label at column 0 ends at its closing brace");
}

/// tests/git_write_re_test.py: history-changing git commands in @RUN are refused, listing forms pass
#[test]
fn git_write_re() {
    use crate::engine::r1::run::git_write_search;
    let refused = [
        "git tag v1.0", "git tag -a v1.0 -m x", "git tag -d v1.0", "git commit -m x", "git push origin main", "git checkout main", "git worktree remove --force x", "git update-ref -d HEAD", "git symbolic-ref HEAD refs/heads/x", "git filter-branch -f",
        "git -C . reset --hard", "git -c commit.gpgsign=false commit -m x", "git --git-dir=.git --work-tree=. checkout main", "git --no-pager -C sub push", r#"git -C "a b" stash"#, "/usr/bin/git push", r#""C:\Program Files\Git\bin\git.exe" commit -m x"#, r"C:\Git\cmd\git.exe -C . rebase main", "echo x && git -C . clean -fd",
        "git merge foo", "git merge --abort", "git merge --no-edit origin/main", "git merge-base HEAD main; git push",
    ];
    let allowed = [
        "git tag", "git tag -l", "git tag --list", "git tag -n", "git tag -n1 --list", "git tag -n5", "git tag --contains abc123", "git status", "git log --oneline", "git worktree list", "git symbolic-ref HEAD",
        "git -C . status", "git -c color.ui=never log --oneline", "git -C sub tag -l", "/usr/bin/git diff", "python3 legit.py commit",
        "git merge-base HEAD main", "git merge-base --is-ancestor HEAD main", "git merge-tree --write-tree HEAD main",
    ];
    let wrongly_allowed: Vec<_> = refused.iter().filter(|c| !git_write_search(c)).collect();
    let wrongly_refused: Vec<_> = allowed.iter().filter(|c| git_write_search(c)).collect();
    assert!(wrongly_allowed.is_empty(), "writes are refused: {wrongly_allowed:?}");
    assert!(wrongly_refused.is_empty(), "listing forms are allowed: {wrongly_refused:?}");
}

/// tests/git_account_test.py (its in-process half: the Windows credential list parser)
#[test]
fn git_account() {
    use crate::engine::r1::git_accounts::parse_cmdkey_accounts as parse;
    let sample = "\nCurrent credentials:\n\n    Target: LegacyGeneric:target=git:https://github.com\n    Type: Generic\n    User: alice\n    Local machine persistence\n\n    Target: LegacyGeneric:target=git:https://alice@github.com\n    Type: Generic\n    User: alice\n\n    Target: LegacyGeneric:target=git:https://bob@github.com\n    Type: Generic\n    User: bob\n\n    Target: LegacyGeneric:target=git:https://carol@gitlab.com\n    Type: Generic\n    User: carol\n";
    assert_eq!(parse(sample, "github.com"), vec!["alice", "bob"]);
    assert_eq!(parse(sample, "gitlab.com"), vec!["carol"]);
    assert!(parse("", "github.com").is_empty());
}

/// tests/path_filter_list_test.py: a comma list of globs filters paths
#[test]
fn path_filter_list() {
    use crate::engine::r1::search::path_filter;
    let f = path_filter("*.py,*.sh");
    assert!(f("a/b.py") && f("run.sh") && !f("README.md"), "a comma list of globs matches a file any of them matches");
    let f = path_filter("*.py, /docs/*");
    assert!(f("x/y.py") && f("docs/a.md") && !f("other/a.md"), "spaces after the comma and a rooted glob work");
    assert!(path_filter("*.md")("docs/a.md") && path_filter("tests")("tests/a.py") && !path_filter("tests")("docs/a.md"), "a single glob and a substring work as before");
}

/// tests/sessions_read_test.py (its in-process half): the desk counts @SESSIONS as a read
#[test]
fn sessions_read() {
    use crate::engine::r2::deskfeed::desk_script_cat;
    assert_eq!(desk_script_cat("@SESSION a\n@SESSIONS\n"), "read", "@SESSIONS is a read");
    assert_eq!(desk_script_cat("@SESSION a\n@BORROW b\n"), "change", "@BORROW is a change");
}

/// tests/project_case_test.py: the project list keeps one entry per folder whatever the case
#[test]
fn project_case() {
    use crate::engine::r4b::home::merge_project_entries;
    let lower = |s: &str| s.to_lowercase();
    let got = merge_project_entries(
        &serde_json::json!({
            "x:\\vipxpert_minimal_os": {"last_used": 300},
            "X:\\vipxpert_minimal_os": {"last_used": 100},
            "d:\\Work\\Web\\project\\llm_harness": {"last_used": 50},
            "D:\\Work\\Web\\project\\llm_harness": {"last_used": 400},
            "D:\\Work\\Web\\project\\halagames-tools": {"last_used": 200},
        }),
        Some(&lower),
    );
    let mut keys: Vec<_> = got.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, vec!["D:\\Work\\Web\\project\\halagames-tools", "D:\\Work\\Web\\project\\llm_harness", "X:\\vipxpert_minimal_os"], "one entry per folder, whatever the case");
    assert_eq!(got["X:\\vipxpert_minimal_os"]["last_used"], 300, "each keeps its latest use");
    assert_eq!(got["D:\\Work\\Web\\project\\llm_harness"]["last_used"], 400, "each keeps its latest use");
    let apart = merge_project_entries(&serde_json::json!({"/a/b": {}, "/a/c": {}}), None);
    assert_eq!(apart.as_object().unwrap().len(), 2, "paths that differ beyond case stay apart");
}

/// tests/tree_hashes_test.py (its in-process half): nested stage hashes
#[test]
fn tree_hashes() {
    use crate::engine::r1::tree_check::stage_hash;
    let src = "# /demo/nested.py\ndef chunky():\n    # stage 1 looping fun\n    for i in range(3):\n        # stage 1 first step of fun\n        x = i + 1\n        # stage 1 second step of fun\n        y = x * 2\n    return 0\n";
    let (o, i1, i2) = (stage_hash(src, "stage 1 looping fun"), stage_hash(src, "stage 1 first step of fun"), stage_hash(src, "stage 1 second step of fun"));
    assert!(o.is_some() && i1.is_some() && i2.is_some(), "each stage has a hash");
    let m = src.replace("x = i + 1", "x = i + 99");
    assert_ne!(stage_hash(&m, "stage 1 looping fun"), o, "the outer stage changes");
    assert_ne!(stage_hash(&m, "stage 1 first step of fun"), i1, "the changed inner stage changes");
    assert_eq!(stage_hash(&m, "stage 1 second step of fun"), i2, "the sibling inner stage stays");
}

/// tests/tree_hashes_memory_test.py: tree_hashes.json is project memory a commit may name, and the memory commit lists it
#[test]
fn tree_hashes_memory() {
    assert!(crate::engine::r1::git::MEMORY_FILES.contains(&".llm_harness/tree_hashes.json"), "a commit may name tree_hashes.json");
    let src = include_str!("r2/scopes.rs");
    assert!(src.contains(r#""git.json", "tree_hashes.json""#), "the harness's own memory commit lists tree_hashes.json");
}

/// tests/note_own_merge_test.py: a merge keeps a note's own tag, and the parser reads it back
#[test]
fn note_own_merge() {
    use crate::engine::r4b::merges::{merge_notes_text, parse_notes_text};
    let base = "<!-- llm_harness_notes_next_id: 2 -->\n- [N001] Env: shared\n";
    let ours = "<!-- llm_harness_notes_next_id: 3 -->\n- [N001] Env: shared\n- [N002] [own: alpha] Todo: mine\n";
    let theirs = "<!-- llm_harness_notes_next_id: 3 -->\n- [N001] Env: shared\n- [N002] Todo: theirs\n";
    let out = merge_notes_text(base, ours, theirs).unwrap();
    assert!(out.contains("[own: alpha] Todo: mine") && out.contains("Todo: theirs") && out.contains("Env: shared"), "the merge keeps the own tag and the other note: {out}");
    let (notes, _) = parse_notes_text(&out).unwrap();
    let mine: Vec<_> = notes.iter().filter(|n| n["text"] == "Todo: mine").collect();
    assert!(mine.len() == 1 && mine[0]["own"] == serde_json::json!(true) && mine[0]["for"] == serde_json::json!(["alpha"]), "read as an own note pinned to its chat: {notes:?}");
}

/// tests/playbook_test.py (its in-process half): playbook files, and the shipped ones
#[test]
fn playbook() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    use crate::engine::r4::skills::playbook_files;
    let fx = std::env::temp_dir().join(format!("harness-pb-{}", std::process::id()));
    std::fs::create_dir_all(&fx).unwrap();
    std::fs::write(fx.join("alpha.txt"), "# /demo/playbooks/alpha.txt\n# use when: a small thing needs a plan\nStep one.\nStep two.\n").unwrap();
    std::fs::write(fx.join("beta.txt"), "# use when: a large thing needs a plan\nOnly step.\n").unwrap();
    #[allow(unused_unsafe)]
    unsafe { std::env::set_var("LLM_HARNESS_PLAYBOOKS", &fx) };
    let books: std::collections::HashMap<String, String> = playbook_files().into_iter().collect();
    let mut names: Vec<_> = books.keys().cloned().collect();
    names.sort();
    assert_eq!(names, ["alpha", "beta"], "each playbook is read");
    assert!(books["alpha"].starts_with("# use when:") && !books["alpha"].contains("/demo/"), "without the automatic header line: {:?}", books["alpha"]);
    #[allow(unused_unsafe)]
    unsafe { std::env::set_var("LLM_HARNESS_PLAYBOOKS", concat!(env!("CARGO_MANIFEST_DIR"), "/../../../playbooks")) };
    let shipped: std::collections::HashMap<String, String> = playbook_files().into_iter().collect();
    #[allow(unused_unsafe)]
    unsafe { std::env::remove_var("LLM_HARNESS_PLAYBOOKS") };
    for n in ["plan-first", "plan-project", "review", "intro"] {
        assert!(shipped.contains_key(n), "the shipped playbooks include {n}");
    }
    let bad: Vec<_> = shipped.iter().filter(|(_, t)| !t.split('\n').next().unwrap_or("").contains("use when:") || t.chars().count() > 3500 || t.split('\n').count() > 40).map(|(n, _)| n.clone()).collect();
    assert!(bad.is_empty(), "every shipped playbook says when to use it and stays short: {bad:?}");
    let _ = std::fs::remove_dir_all(&fx);
}

/// tests/repeat_less_test.py (its in-process half): the knowledge format check
#[test]
fn repeat_less() {
    use crate::engine::r4::knowledge::kb_format_problems;
    let entry = |id: &str, tags: &str| format!("## {id}\ntags: {tags}\nsymptom: s\ntrap: t\nfix: f\nobserved: o\nvariables: v\nverified: tested\n");
    let good = format!("# tech: demo\n\n{}", entry("demo-good", "demo, high-confidence"));
    let bad = format!("{good}{}wrapped line without indent\n", entry("demo-bad", "demo, high-confidence, low-confidence").replace("observed: o", "observerd: o"));
    let probs = kb_format_problems(&bad, None, true);
    assert!(probs.len() == 1 && ["demo-bad", "unknown field", "not indented", "2 confidence tags", "missing observed"].iter().all(|w| probs[0].contains(w)), "a misspelt field, an unindented line and two confidence tags are named: {probs:?}");
    assert!(!kb_format_problems(&entry("x-y", "demo"), None, true).is_empty() && kb_format_problems(&entry("x-y", "demo"), None, false).is_empty(), "strict mode wants a confidence tag; the plain mode does not");
}

/// tests/case_index_test.py (its in-process half): case lines parse, the index names top-level cases
#[test]
fn case_index_parse() {
    let text = "- **L1 Case - `[a]` (top) when x happens:** `do A`\n- **L1 Case - `[a-more]` (a) when y follows:** `do B`\n- **L1 Case - `[c]` (top) when z:** `do C`\n";
    let cases = l1_cases(Some(text));
    let t = |a: &str, b: &str, c: &str, d: &str| (a.to_string(), b.to_string(), c.to_string(), d.to_string());
    assert_eq!(cases, vec![t("a", "top", "x happens", "do A"), t("a-more", "a", "y follows", "do B"), t("c", "top", "z", "do C")], "case lines parse into name, parent, trigger and body");
    let idx = case_index(&cases);
    assert!(idx.contains("a: x happens") && idx.contains("c: z") && !idx.contains("a-more"), "the index names top-level cases only: {idx}");
}

/// tests/case_open_test.py (its in-process half): case signals, and every one is in the signal table
#[test]
fn case_open_signals() {
    use crate::engine::r4::signals::LAYER_SIGNALS;
    let text = "- **L1 Case - `[a]` (top; opens on: deadlock, work-lent) when x happens:** `do A`\n- **L1 Case - `[b]` (a) when y:** `do B`\n";
    let t = |a: &str, b: &str, c: &str, d: &str| (a.to_string(), b.to_string(), c.to_string(), d.to_string());
    assert_eq!(l1_cases(Some(text)), vec![t("a", "top", "x happens", "do A"), t("b", "a", "y", "do B")], "a case line with signals still parses");
    assert_eq!(case_signals(Some(text)), vec![("a".to_string(), vec!["deadlock".to_string(), "work-lent".to_string()])], "case_signals reads the signals");
    let real = case_signals(Some(&rules_text()));
    let unknown: Vec<_> = real.iter().flat_map(|(_, s)| s.iter()).filter(|s| !LAYER_SIGNALS.iter().any(|(n, _)| n == s)).collect();
    assert!(!real.is_empty() && unknown.is_empty(), "every signal a real case opens on is in the table: {unknown:?}");
    let both = "- **L1 Case - `[c]` (top; opens on: deadlock; closes on: caught-up) when z:** `do C`\n";
    let closes = |t: &str| crate::engine::r4b::cases::case_closes(Some(t));
    assert_eq!((l1_cases(Some(both)), case_signals(Some(both)), closes(both)), (vec![t("c", "top", "z", "do C")], vec![("c".to_string(), vec!["deadlock".to_string()])], vec![("c".to_string(), vec!["caught-up".to_string()])]), "a case line names what opens it and what closes it");
    let real_closes = closes(&rules_text());
    assert!(real_closes.iter().any(|(n, s)| n == "returned" && *s == ["caught-up"]) && real_closes.iter().flat_map(|(_, s)| s).all(|s| LAYER_SIGNALS.iter().any(|(n, _)| n == s)), "every signal a real case closes on is in the table: {real_closes:?}");
    let of = |c: &str| real.iter().find(|(n, _)| n == c).map(|(_, s)| s.clone()).unwrap_or_default();
    assert!(of("coordination").contains(&"work-inherited".to_string()) && of("coordination-borrow").contains(&"work-borrowed".to_string()), "the coordination cases open on the session signals: {real:?}");
}

/// tests/memory_merge_test.py (its in-process half): notes merge by id, verdicts by key
#[test]
fn memory_merge() {
    use crate::engine::r4b::merges::{merge_notes_text, merge_verdicts_text, parse_notes_text};
    use serde_json::{json, Value};
    let notes = |next: i64, lines: &[&str]| format!("<!-- llm_harness_notes_next_id: {next} -->\n") + &lines.iter().map(|l| format!("- {l}\n")).collect::<String>();
    let mn = |b: &str, o: &str, t: &str| merge_notes_text(b, o, t).unwrap();
    let base = notes(2, &["[N001] base"]);
    let m = mn("", &notes(2, &["[N001] from ours"]), &notes(2, &["[N001] from theirs"]));
    assert!(m.contains("[N001] from ours") && m.contains("[N002] from theirs") && m.contains("next_id: 3"), "same-id additions both kept: {m}");
    assert_eq!(mn("", &notes(2, &["[N001] same"]), &notes(2, &["[N001] same"])).matches("same").count(), 1, "identical additions stay one note");
    let m = mn(&base, &notes(3, &["[N001] base edited here", "[N002] mine"]), &notes(3, &["[N001] base", "[N002] theirs new"]));
    assert!(m.contains("base edited here") && m.contains("[N002] mine") && m.contains("theirs new"), "an edit and a new note both survive: {m}");
    assert!(!mn(&base, &base, &notes(2, &[])).contains("[N001]") && !mn(&base, &notes(2, &[]), &base).contains("[N001]"), "a removed note stays removed");
    let m = mn(&base, &notes(2, &["[N001] our edit"]), &notes(2, &["[N001] their edit"]));
    assert!(m.contains("[N001] our edit") && m.contains("the other side's edit of N001) their edit"), "both edit one note: {m}");
    assert!(mn("", &notes(2, &["[N001] [pin: a, b] pinned"]), &notes(2, &[])).contains("[N001] [pin: a, b] pinned"), "pins survive a merge");
    assert!(merge_notes_text(&base, &base, "<<<<<<< ours\n- [N001] x\n=======\n").is_err(), "a side that cannot be read is refused");
    let (na, _) = parse_notes_text(&mn("", &notes(3, &["[N001] a", "[N002] b"]), &notes(3, &["[N001] c", "[N002] d"]))).unwrap();
    let ids: std::collections::HashSet<_> = na.iter().map(|n| n["id"].to_string()).collect();
    assert!(ids.len() == na.len() && na.len() == 4, "no duplicate ids: {na:?}");
    let mv = |b: Value, o: Value, t: Value| -> Value { serde_json::from_str(&merge_verdicts_text(&b.to_string(), &o.to_string(), &t.to_string()).unwrap()).unwrap() };
    let m = mv(json!({}), json!({"verdicts": {"x\ta": {"time": 1, "verdict": "ok"}}}), json!({"verdicts": {"y\tb": {"time": 2, "verdict": "bad"}}}));
    assert!(m["verdicts"].get("x\ta").is_some() && m["verdicts"].get("y\tb").is_some() && m["verdicts"].as_object().unwrap().len() == 2, "one-side verdicts are kept: {m}");
    let b = json!({"verdicts": {"k": {"time": 1, "verdict": "old"}}});
    let m = mv(b.clone(), json!({"verdicts": {"k": {"time": 5, "verdict": "mine"}}}), json!({"verdicts": {"k": {"time": 9, "verdict": "theirs"}}}));
    assert_eq!(m["verdicts"]["k"]["verdict"], "theirs", "the newer verdict wins");
    assert!(mv(b.clone(), b, json!({"verdicts": {}}))["verdicts"].get("k").is_none(), "a removed verdict stays removed");
    let m = mv(json!({}), json!({"campaigns": {"c1": {"time": 1}}}), json!({"campaigns": {"c2": {"time": 1}}}));
    assert!(m["campaigns"].get("c1").is_some() && m["campaigns"].get("c2").is_some(), "campaigns merge by name: {m}");
    for rule in ["notes.md merge=llm-harness-notes", "verdicts.json merge=llm-harness-verdicts", "tokens.json merge=llm-harness-tokens", "tree_hashes.json merge=llm-harness-treehashes"] {
        assert!(crate::engine::r1::git::GITATTRIBUTES_DEFAULT.contains(rule), "the default .gitattributes has {rule}");
    }
}

/// tests/unfinished_work_test.py (its in-process check): outside git mode nothing is shown
#[test]
fn unfinished_work() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    use crate::engine::r1::consts::MODE;
    let was = MODE.read().unwrap().clone();
    *MODE.write().unwrap() = "plain".into();
    let got = crate::engine::r2::unfinished::unfinished_work_lines(&serde_json::json!({"alpha": {"aim": "x"}}), Some("alpha"));
    *MODE.write().unwrap() = was;
    assert!(got.is_empty(), "outside git mode nothing is shown: {got:?}");
}

/// tests/language_scope_test.py: definitions in C#, Java, Kotlin, Rust, C and C++ are found, statements and prose are not, and brace blocks end at their own brace
#[test]
fn language_scope() {
    use crate::engine::r1::graph::CODE_EXTS;
    use crate::engine::r1::scope::{block_bounds, def_info};
    let name = |l: &str| def_info(l).map(|d| d.0);
    let miss = |cases: &[(&str, &str)]| cases.iter().filter(|(l, w)| name(l).as_deref() != Some(*w)).map(|(l, w)| (l.to_string(), name(l), w.to_string())).collect::<Vec<_>>();
    let found = |lines: &[&str]| lines.iter().filter(|l| name(l).is_some()).map(|l| (l.to_string(), name(l))).collect::<Vec<_>>();
    let cases = [
        ("    public class Player : MonoBehaviour", "Player"), ("namespace Game", "Game"), ("        public Player(int hp)", "Player"), ("        public async Task<int> Heal(int amount)", "Heal"),
        ("        private static void Log(string s) => Console.WriteLine(s);", "Log"), ("        public override string ToString()", "ToString"), ("    public static void main(String[] args) {", "main"),
        ("    void run() {", "run"), ("    public int read() throws IOException {", "read"), ("public record Point(int x, int y) {", "Point"), ("fun main() {", "main"),
        ("    override fun toString(): String {", "toString"), ("fun String.shout() = uppercase()", "shout"), ("data class Point(val x: Int)", "Point"), ("object Config {", "Config"),
        ("    pub async fn run(&self) -> Result<()> {", "run"), ("impl Player {", "Player"), ("mod tests {", "tests"), ("int main(int argc, char** argv)", "main"),
        ("void Player::Heal(int a) const {", "Heal"), ("static int helper(int v) {", "helper"), ("struct Node {", "Node"),
    ];
    let bad = miss(&cases);
    assert!(bad.is_empty(), "definitions are found in C#, Java, Kotlin, Rust, C and C++: {bad:?}");
    let nots = [
        "            await Task.Delay(1);", "            return amount;", "            health = hp;", "        [SerializeField] private int health;",
        "        if (x) {", "        } else if (y) {", "        for (int i = 0; i < n; i++) {", "        catch (Exception e) {", "        while (a) {", "        synchronized (this) {",
        "        new Thread(() -> {", "        return foo(bar);", "        throw new Foo(x);", "    printf(\"hi\");", "    std::cout << foo(x) << \"\\n\";",
        "    x = foo(a)", "    assert foo(x)", "    if a and foo(b):", "    a and foo(b)", "    print(foo(x))", "    return foo(a)", "const x = foo(a)", "export default connect(mapState)(Foo)",
        "    x := foo(a)", "    go foo(x)", "    defer foo()", "let y = foo(1);",
    ];
    let wrong = found(&nots);
    assert!(wrong.is_empty(), "calls, conditions and statements are not mistaken for definitions: {wrong:?}");
    let old = [("def foo(a, b):", "foo"), ("class A:", "A"), ("    async def run(self):", "run"), ("func (s *Server) Start() error {", "Start"), ("  render() {", "render"), ("  async fetchData(id) {", "fetchData"), ("const f = (a) => a", "f"), ("export function load() {", "load")];
    let bad = miss(&old);
    assert!(bad.is_empty(), "Python, Go and JS definitions are found as before: {bad:?}");
    let cs: Vec<String> = [
        "namespace Game", "{", "    [Serializable]", "    public class Player : MonoBehaviour", "    {", "        [SerializeField] private int health;", "", "        public Player(int hp)", "        {", "            health = hp;", "        }", "",
        "        [Obsolete(\"use Heal\")]", "        public async Task<int> Heal(int amount)", "        {", "            await Task.Delay(1);", "            return amount;", "        }", "", "        private static void Log(string s) => Console.WriteLine(s);", "    }", "}",
    ].iter().map(|s| s.to_string()).collect();
    let at = |lines: &[String], key: &str| lines.iter().position(|l| l.contains(key)).unwrap();
    let has = |part: &[String], key: &str| part.iter().any(|l| l.contains(key));
    let (lo, hi) = block_bounds(&cs, at(&cs, "Heal(int amount)"), false);
    let body = &cs[lo..hi];
    assert!(body[0].trim().starts_with("[Obsolete") && body[body.len() - 1].trim() == "}" && has(body, "Task.Delay") && !has(body, "Log("), "a C# method's block runs from its attribute to its closing brace, Allman braces included: {body:?}");
    let (lo, hi) = block_bounds(&cs, at(&cs, "public Player(int hp)"), false);
    assert!(has(&cs[lo..hi], "health = hp") && !has(&cs[lo..hi], "Heal"), "a constructor's block does not swallow the method after it: {:?}", &cs[lo..hi]);
    let (lo, hi) = block_bounds(&cs, at(&cs, "public class Player"), false);
    assert!(cs[lo].trim() == "[Serializable]" && cs[hi - 1].trim() == "}" && has(&cs[lo..hi], "Log("), "a class block starts at its attribute and ends at its closing brace: {:?}", &cs[lo..hi]);
    assert!([".cs", ".java", ".kt", ".rs", ".cpp", ".h", ".swift"].iter().all(|e| CODE_EXTS.contains(e)), "the source files of these languages are scanned for @XREF and the Unused probe");
    let unity = [
        ("    void Start()", "Start"), ("    void Update()", "Update"), ("    void OnTriggerEnter2D(Collider2D collision)", "OnTriggerEnter2D"), ("    private void Awake()", "Awake"), ("    IEnumerator Fade(float t)", "Fade"),
        ("    List<int> Items()", "Items"), ("    public IActionResult Get([FromQuery] int id)", "Get"), ("    public void Run(Dictionary<string, int> map, int n = 3)", "Run"), ("object Config {", "Config"),
        ("record Point(int x, int y) {", "Point"), ("mod tests;", "tests"),
    ];
    let bad = miss(&unity);
    assert!(bad.is_empty(), "Unity-style methods with no modifier and the brace on the next line are found: {bad:?}");
    let prose = [
        "headers: module headers install location (posix_local is /local/ prefixed)", "    Return a tuple (low, high) where low and high are", "    WARNING: It would be disastrous to call run_until_complete()",
        "    year, month, day (required, base 1)", "    Returns None (see below)", "object is then obtained by calling opener with (*name*, *flags*).", "record to it.", "extension module development.",
        "STAT                    stat()", "float constructor (for example, '-2.3' or '1e10')", "object types: modules, functions, classes,",
    ];
    let wrong = found(&prose);
    assert!(wrong.is_empty(), "prose lines in docstrings and comments are not mistaken for definitions: {wrong:?}");
    let snip: Vec<String> = "class A : MonoBehaviour\n{\n    void Start()\n    {\n        x = 1;\n    }\n\n    void Update()\n    {\n        y = 2;\n    }\n}".split('\n').map(String::from).collect();
    let (lo, hi) = block_bounds(&snip, at(&snip, "void Start()"), false);
    assert!(has(&snip[lo..hi], "x = 1") && !has(&snip[lo..hi], "y = 2"), "a modifier-less Allman method's block ends at its own closing brace: {:?}", &snip[lo..hi]);
}

/// tests/tree_hashes_merge_test.py: the tree hashes merge keeps both sides, refuses a malformed side, and the shipped defaults name the file
#[test]
fn tree_hashes_merge() {
    use crate::engine::r1::git::{GITATTRIBUTES_DEFAULT, GITIGNORE_DEFAULT};
    use crate::engine::r4b::merges::{merge_tree_hashes_text, MERGE_DRIVERS};
    let base = r#"{"nodes": {}}"#;
    let ours = r#"{"nodes": {"a": {"hash": "1", "time": 10}, "c": {"hash": "3", "time": 5}}}"#;
    let theirs = r#"{"nodes": {"a": {"hash": "2", "time": 20}, "b": {"hash": "9", "time": 1}, "c": {"hash": "x", "time": 1}}}"#;
    let out: serde_json::Value = serde_json::from_str(&merge_tree_hashes_text(base, ours, theirs).unwrap()).unwrap();
    let n = &out["nodes"];
    assert!(n.as_object().map(|m| m.len()) == Some(3) && n["a"]["hash"] == "2" && n["c"]["hash"] == "3", "the merge keeps both sides' nodes and the newer one on a conflict: {out}");
    assert!(merge_tree_hashes_text(base, "[1]", theirs).is_err(), "a malformed side is refused instead of destroying the file");
    assert!(GITATTRIBUTES_DEFAULT.contains("tree_hashes.json merge=llm-harness-treehashes") && GITIGNORE_DEFAULT.contains("!.llm_harness/tree_hashes.json") && MERGE_DRIVERS.iter().any(|(k, v)| *k == "llm-harness-treehashes" && *v == "treehashes"), "the shipped defaults name the tree hashes file");
}

/// tests/readonly_directives_test.py: @TAKEOVER and @STEWARD are neither read-only nor side-allowed
#[test]
fn readonly_directives() {
    use crate::engine::r1::payload::parse_payload;
    use crate::engine::r3::opsexpand::{read_only, side_allowed};
    let parse = |l: &str| serde_json::Value::Object(parse_payload(&format!("@SCRIPT [C: x]\n@SESSION alpha | alpha work\n{l}\n")));
    let (take, stew, plain) = (parse("@TAKEOVER beta"), parse("@STEWARD on"), parse("@LIST_DIR /"));
    assert!(!read_only(&take) && !side_allowed(&take), "@TAKEOVER is neither read-only nor side-allowed: {take}");
    assert!(!read_only(&stew) && !side_allowed(&stew), "@STEWARD is neither read-only nor side-allowed: {stew}");
    assert!(read_only(&plain) && side_allowed(&plain), "control: a plain listing is both: {plain}");
}

/// tests/knowledge_test.py (in-process half): entries are read with their fields, found by technology, symptom or tag words, retired ones only when asked, and the shipped library is clean
#[test]
fn knowledge() {
    use crate::engine::r4::knowledge::{kb_entries, kb_format_problems, kb_lint};
    use crate::engine::r4::library::kb_rank;
    let fx = std::env::temp_dir().join(format!("harness-kb-port-{}", std::process::id()));
    std::fs::create_dir_all(&fx).unwrap();
    let entry = |id: &str, tags: &str, symptom: &str, trap: &str, fix: &str, extra: &str| format!("## {id}\ntags: {tags}\nsymptom: {symptom}\ntrap: {trap}\nfix: {fix}\nverified: tested 2026-11\n{extra}\n");
    let mut alpha = "# tech: alpha-lang\n# detect: alpha\n\n".to_string();
    alpha += &entry("alpha-eager-call", "eager, callback, freeze", "The window freezes during a callback.", "Calling the function instead of passing it runs it early.", "Pass the function itself.", "");
    alpha += &entry("alpha-old-way", "eager", "Old advice.", "Old trap.", "Old fix.", "obsolete: alpha-eager-call");
    alpha += "## alpha-wrapped\ntags: wrap\nsymptom: A long note\ntrap: first part\n  continued on the next line\nfix: the fix\nverified: tested 2026-11\n";
    std::fs::write(fx.join("alpha.txt"), alpha).unwrap();
    let beta: String = (1..9).map(|i| entry(&format!("beta-{i}"), "join, memory", &format!("Memory blows up after a join {i}."), &format!("trap {i}"), &format!("fix {i}"), "")).collect();
    std::fs::write(fx.join("beta.txt"), format!("# tech: beta-db\n# detect: *\n\n{beta}")).unwrap();
    let entries = kb_entries(Some(fx.to_str().unwrap()));
    let _ = std::fs::remove_dir_all(&fx);
    let s = |e: &serde_json::Value, k: &str| e[k].as_str().unwrap_or("").to_string();
    let mut all: Vec<(String, String)> = entries.iter().map(|e| (s(e, "tech"), String::new())).collect();
    all.dedup();
    assert!(entries.len() == 11 && s(&entries[0], "tech") == "alpha-lang" && s(&entries[0], "id") == "alpha-eager-call" && s(&entries[0], "fix") == "Pass the function itself.", "entries are read with their technology, id and fields: {:?}", entries.first());
    let wrapped = entries.iter().find(|e| s(e, "id") == "alpha-wrapped").unwrap();
    assert!(s(wrapped, "trap") == "first part continued on the next line" && s(wrapped, "fix") == "the fix", "a value continues on an indented line: {wrapped}");
    let ids = |w: &str| kb_rank(w, &entries, &all).0.iter().map(|e| s(e, "id")).collect::<Vec<_>>();
    assert_eq!(ids("alpha-lang"), ["alpha-eager-call", "alpha-wrapped"], "a technology name finds its entries, retired ones left out");
    assert_eq!(ids("freezes callback").first().map(String::as_str), Some("alpha-eager-call"), "a symptom word finds the entry");
    assert_eq!(ids("wrap"), ["alpha-wrapped"], "a tag finds the entries that carry it");
    assert!(ids("eager obsolete").iter().any(|i| i == "alpha-old-way"), "retired entries appear when asked for");
    let lib = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../knowledge");
    let real = kb_entries(Some(lib));
    assert!(real.len() >= 10, "the shipped library has entries: {} in {lib}", real.len());
    let lint = kb_lint(&real);
    assert!(lint.is_empty(), "the shipped library has no malformed, repeated or contradicted entries: {lint:?}");
    let mut names: Vec<String> = std::fs::read_dir(lib).unwrap().filter_map(|d| d.ok()).map(|d| d.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".txt")).collect();
    names.sort();
    let text = |n: &str| std::fs::read_to_string(format!("{lib}/{n}")).unwrap_or_default();
    let plain: Vec<_> = names.iter().flat_map(|n| kb_format_problems(&text(n), None, false)).collect();
    assert!(plain.is_empty(), "no shipped entry has a line the library would drop, or a confidence tag repeated or unknown: {plain:?}");
    let strict = kb_format_problems(&text("starter.txt"), None, true);
    assert!(names.iter().any(|n| n == "starter.txt") && strict.is_empty(), "the starter entries have every field and one confidence tag: {strict:?}");
}

/// tests/menu_fallbacks_test.py (in-process half): paste mode takes the script out of a copied PowerShell command or bash heredoc, a bare script as it is, and refuses text with no @WORKSPACE line
#[test]
fn menu_fallbacks() {
    use crate::engine::r4b::home::clipboard_script;
    let body = "@SESSION a | b\n@WORKSPACE D:\\x\n@PROBE /a.py | Lines | 1-2\n";
    let ps = format!("@'\r\n{}'@ | python 'C:\\h\\harness.py'\r\n", body.replace('\n', "\r\n"));
    assert_eq!(clipboard_script(&ps).replace('\r', ""), body, "a copied PowerShell command gives the script between the here-string marks");
    let sh = format!("python3 ~/.llm_harness/harness.py <<'EOF'\n{body}EOF\n");
    assert_eq!(clipboard_script(&sh), body, "a copied bash heredoc gives the script inside it");
    assert_eq!(clipboard_script(body), body, "a bare script is taken as it is");
    assert_eq!(clipboard_script("hello\nworld"), "", "text with no @WORKSPACE line is refused");
}

/// tests/portable_session_owner_test.py (in-process half): a session with no owner matches anyone, an owner matches case-insensitively, and the machine id needs no variable
#[test]
fn portable_session_owner() {
    use crate::engine::r2::sessions::{session_machine_id, session_owned_by_me};
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    assert!(session_owned_by_me(&serde_json::json!({"aim": "old", "unclaimed": true}), Some("bob")), "legacy session without owner matches any user");
    let owned = serde_json::json!({"owner": "Vipxpert"});
    assert!(session_owned_by_me(&owned, Some("vipxpert")) && !session_owned_by_me(&owned, Some("bob")), "owned session matches same user case-insensitively and rejects others");
    let old = std::env::var("LLM_HARNESS_MACHINE").ok();
    #[allow(unused_unsafe)]
    unsafe { std::env::remove_var("LLM_HARNESS_MACHINE") };
    let got = session_machine_id();
    if let Some(v) = old {
        #[allow(unused_unsafe)]
        unsafe { std::env::set_var("LLM_HARNESS_MACHINE", v) };
    }
    assert!(!got.is_empty(), "session_machine_id() works without LLM_HARNESS_MACHINE");
}

/// tests/layer_rest_test.py (in-process half): a long flat note is a problem with the ' || ' template, a briefed or conditional one is not, a skill's long first layer is, standing rules and knowledge are left out
#[test]
fn layer_rest() {
    use crate::engine::r4::layered::{layer_rest_problem, layer_skill_check};
    use crate::engine::r4::notes::note_rule;
    use serde_json::json;
    let p = |text: String| layer_rest_problem(&note_rule(&json!({"id": "N001", "text": text})), "");
    let long = p(format!("Todo: {}", "x".repeat(200)));
    assert!(!long.is_empty() && long[0].contains("||"), "a long flat note is a problem, with the ' || ' template: {long:?}");
    assert!(p(format!("Todo || {}", "x".repeat(200))).is_empty(), "a briefed note is not");
    assert!(p(format!("(when: failed) {}", "x".repeat(200))).is_empty(), "a note behind a condition shows nothing until it holds, so it is not");
    let skill = json!({"id": "sk", "rules": [{"id": "r1", "kind": "skill", "layers": [{"id": "a", "text": "y".repeat(200)}]}]});
    let got = layer_skill_check(&skill, None, None);
    assert!(got.iter().any(|g| g.contains("at most")), "a skill rule with a long first layer is a problem: {got:?}");
    assert!(layer_rest_problem(&json!({"id": "L1-X", "kind": "rule", "layers": [{"id": "full", "text": "z".repeat(500)}]}), "").is_empty() && layer_rest_problem(&json!({"id": "k", "kind": "knowledge", "layers": [{"id": "title", "text": "z".repeat(500)}]}), "").is_empty(), "standing rules and knowledge are left out");
}

/// tests/context_export_test.py (in-process half): a brief with no rule and a case with a missing parent are reported
#[test]
fn context_export_problems() {
    use crate::engine::r4::context::layers_core;
    let bad = "- **L1 Rule - `[L1-A]`:** `full a`\n- **L1 Brief - `[L1-B]` (failed):** `brief b`\n- **L1 Case - `[c1]` (nope) when x happens:** `do y`\n";
    let got = layers_core(bad).1;
    assert!(got.iter().any(|g| g.contains("brief L1-B")) && got.iter().any(|g| g.contains("c1") && g.contains("nope")), "a brief with no rule and a case with a missing parent are reported: {got:?}");
}

/// tests/sandbox_hint_test.py: the sandbox image fits the project's files, a Windows-only build gets none and says why, and the trust offer carries it
#[test]
fn sandbox_hint() {
    use crate::engine::r3::trustui::{sandbox_hint, trust_offer};
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let n = std::sync::atomic::AtomicUsize::new(0);
    let project = |files: &[(&str, &str)]| {
        let root = std::env::temp_dir().join(format!("harness-sbhint-{}-{}", std::process::id(), n.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        std::fs::create_dir_all(&root).unwrap();
        for (rel, text) in files {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        root
    };
    let hint = |files: &[(&str, &str)]| sandbox_hint(Some(project(files).to_str().unwrap()));
    let s = |v: &str| Some(v.to_string());
    assert_eq!(hint(&[("package.json", "{}")]), (s("node:22"), None), "package.json gets node");
    assert_eq!(hint(&[("App.sln", ""), ("web/package.json", "{}")]).0, s("mcr.microsoft.com/dotnet/sdk:10.0"), "a solution with web assets gets the .NET SDK");
    assert_eq!(hint(&[("Cargo.toml", "")]).0, s("rust:1"), "Cargo.toml gets rust");
    assert_eq!(hint(&[("src/App.csproj", "<Project><PropertyGroup><TargetFramework>net10.0</TargetFramework></PropertyGroup></Project>")]).0, s("mcr.microsoft.com/dotnet/sdk:10.0"), "a project one folder down is found");
    let wpf = hint(&[("WayText/WayText.csproj", "<Project><PropertyGroup><TargetFramework>net10.0-windows</TargetFramework><UseWPF>true</UseWPF></PropertyGroup></Project>")]);
    assert!(wpf.0.is_none() && wpf.1.as_deref().unwrap_or("").contains("Windows"), "a WPF project gets no image and says why: {wpf:?}");
    let vc = hint(&[("Game.vcxproj", "")]);
    assert!(vc.0.is_none() && vc.1.as_deref().unwrap_or("").contains("Windows"), "a Visual C++ project gets no image: {vc:?}");
    assert_eq!(hint(&[("node_modules/package.json", "{}")]), (None, None), "build output folders are skipped");
    assert_eq!(hint(&[]), (None, None), "an empty project gets nothing");
    let here = std::env::current_dir().unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").into());
    std::env::set_current_dir(project(&[("package.json", "{}")])).unwrap();
    let node = trust_offer("s1");
    std::env::set_current_dir(project(&[("WayText/WayText.csproj", "<UseWindowsForms>true</UseWindowsForms>")])).unwrap();
    let win = trust_offer("s1");
    std::env::set_current_dir(here).unwrap();
    assert!(node.contains("--trust s1 --sandbox node:22"), "the ready command carries the fitting image: {node}");
    assert!(win.contains("no --sandbox for this project") && win.contains("--agent-allow"), "for a Windows-only build it says no sandbox can build it: {win}");
}

/// tests/scope_hint_test.py (in-process half): a scope naming a missing tree node lists the names under its parent, or the top-level names
#[test]
fn scope_hint_tree() {
    use crate::engine::r1::scope::{resolve_tree_scope, tree_nodes};
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../docs/trees/tree_master.txt")).unwrap();
    let lines: Vec<String> = text.split('\n').map(String::from).collect();
    let nodes = tree_nodes(&lines);
    assert!(nodes.iter().any(|n| n.2.contains("note_brief_test.py")), "the tree lists the test files");
    // Comment: the tree holds two /tests nodes (the repository's and harness-cli's), so a short parent path is ambiguous and the probe answers that instead
    let parent = "/llm_harness > /tests";
    let note = resolve_tree_scope(&lines, &format!("{parent} > no_such_node_xyz")).2.unwrap_or_default();
    assert!(note.contains("not found under") && note.contains("_test.py"), "a missing child lists the names under its parent: {note}");
    let top = resolve_tree_scope(&lines, "no_such_top_xyz").2.unwrap_or_default();
    assert!(top.contains("the nodes there are:") && !top.split(';').next().unwrap_or("").contains("under"), "a missing top-level node lists the top-level names: {top}");
}

/// tests/kb_search_test.py (in-process half): technologies are detected from the project, a search keeps to them and counts the rest, and each says why it counts
#[test]
fn kb_search() {
    use crate::engine::r4::kb_facts::kb_project_facts;
    use crate::engine::r4::kb_ops::kb_active;
    use crate::engine::r4::knowledge::kb_entries;
    use crate::engine::r4::library::kb_rank;
    use std::collections::BTreeSet;
    let n = std::sync::atomic::AtomicUsize::new(0);
    let dir = |tag: &str| {
        let d = std::env::temp_dir().join(format!("harness-kbs-{tag}-{}-{}", std::process::id(), n.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        std::fs::create_dir_all(&d).unwrap();
        d
    };
    let put = |d: &std::path::Path, name: &str, text: &str| std::fs::write(d.join(name), text).unwrap();
    let entry = |id: &str, tags: &str, symptom: &str, trap: &str, fix: &str| format!("## {id}\ntags: {tags}\nsymptom: {symptom}\ntrap: {trap}\nfix: {fix}\nverified: tested 2026-11\n\n");
    let (lib, proj) = (dir("lib"), dir("proj"));
    put(&lib, "one.txt", &format!("# tech: one-lang\n# detect: one-lib\n\n{}{}{}", entry("one-a", "event loop, freeze, hang", "The window freezes.", "A call blocks.", "Do not block."), entry("one-b", "other", "Slow.", "It uses a lot of memory.", "Use less."), entry("one-c", "hang", "Stuck.", "A wait.", "Do not wait.")));
    put(&lib, "two.txt", &format!("# tech: two-ext\n# detect: *.two\n\n{}", entry("two-a", "twotag", "S.", "T.", "F.")));
    put(&lib, "three.txt", &format!("# tech: three-file\n# detect: three.config\n\n{}", entry("three-a", "threetag", "S.", "T.", "F.")));
    put(&lib, "four.txt", &format!("# tech: four-import\n# detect: fourlib\n\n{}", entry("four-a", "fourtag", "S.", "T.", "F.")));
    put(&lib, "five.txt", &format!("# tech: five-all\n# detect: *\n\n{}", entry("five-a", "fivetag", "S.", "T.", "F.")));
    put(&lib, "six.txt", &format!("# tech: six-unused\n# detect: six-lib\n\n{}", entry("six-a", "freeze, hang", "The tool freezes.", "A trap.", "A fix.")));
    put(&proj, "requirements.txt", "one-lib==1.0\n");
    put(&proj, "data.two", "x\n");
    put(&proj, "three.config", "x\n");
    put(&proj, "main.py", "import os\nimport fourlib\n");
    let p = |d: &std::path::Path| d.to_str().unwrap().to_string();
    let e = kb_entries(Some(&p(&lib)));
    let active = kb_active(&e, Some(&kb_project_facts(&p(&proj))));
    let techs: BTreeSet<&str> = active.iter().map(|a| a.0.as_str()).collect();
    assert_eq!(techs, ["one-lang", "two-ext", "three-file", "four-import", "five-all"].into_iter().collect(), "a technology is detected from a manifest word, a file extension, a file name, an import line, or always");
    let id = |v: &serde_json::Value| v["id"].as_str().unwrap_or("").to_string();
    let ids = |w: &str| kb_rank(w, &e, &active).0.iter().map(id).collect::<Vec<_>>();
    let (hits, hidden) = kb_rank("freeze hang", &e, &active);
    assert!(!hits.iter().any(|h| id(h) == "six-a") && hidden == 1, "a technology the project does not use stays out, and is counted: {:?} {hidden}", ids("freeze hang"));
    assert!(ids("six-unused freeze").contains(&"six-a".to_string()), "naming the technology shows it");
    assert!(ids("freeze hang all").contains(&"six-a".to_string()), "the word all includes technologies the project does not use");
    assert!(ids("event loop").contains(&"one-a".to_string()) && ids("freezes").contains(&"one-a".to_string()), "the words of a tag phrase match it, and a plural matches its stem");
    assert!(ids("memory").is_empty(), "one common word that is only in an entry's text pulls nothing in: {:?}", ids("memory"));
    assert_eq!(ids("event loop freeze hang"), ["one-a"], "an entry that covers little of the question is left out next to one that covers it");
    let why = |k: &str| active.iter().find(|a| a.0 == k).map(|a| a.1.clone()).unwrap_or_default();
    assert!(why("one-lang") == "'one-lib' in requirements.txt" && why("two-ext") == "a .two file" && why("three-file") == "file three.config" && why("four-import") == "'fourlib' imported in main.py" && why("five-all") == "every project", "each technology says why it counts as used: {active:?}");
    let real = kb_entries(Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../knowledge")));
    let (py, go) = (dir("py"), dir("go"));
    put(&py, "requirements.txt", "fastapi==0.115\n");
    put(&py, "app.py", "import asyncio\n");
    put(&go, "go.mod", "module example.com/x\n");
    let top = kb_rank("asyncio to_thread blocks event loop", &real, &kb_active(&real, Some(&kb_project_facts(&p(&py))))).0;
    assert!(top.first().map(id).as_deref() == Some("py-thread-handoff-eager"), "in a Python project a question about to_thread finds the matching entry first: {:?}", top.iter().map(id).collect::<Vec<_>>());
    let (hits, hidden) = kb_rank("freeze thread memory", &real, &kb_active(&real, Some(&kb_project_facts(&p(&go)))));
    assert!(hits.is_empty() && hidden >= 1, "in a Go project the same kind of question shows no Python, SQL or grid entries: {:?} {hidden}", hits.iter().map(id).collect::<Vec<_>>());
    // Comment: kb_entries keeps a folder's entries for two seconds, which the Python suite's slow process runs outlast; a changed library is a fresh copy here
    let grow = |name: &str, text: &str| {
        let d = dir("lib");
        for f in std::fs::read_dir(&lib).unwrap().flatten() {
            std::fs::copy(f.path(), d.join(f.file_name())).unwrap();
        }
        put(&d, name, text);
        d
    };
    let lib2 = grow("seven.txt", &format!("# tech: seven-nuget\n# detect: sevenlib\n\n{}", entry("seven-a", "seventag", "S.", "T.", "F.")));
    let (nug_a, nug_b) = (dir("nuget"), dir("nuget"));
    put(&nug_a, "app.csproj", "<Project><ItemGroup><Reference Include=\"sevenlib\" /></ItemGroup></Project>\n");
    put(&nug_b, "app.csproj", "<Project><ItemGroup><PackageReference Include=\"sevenlib\" Version=\"1.0\" /></ItemGroup></Project>\n");
    let e2 = kb_entries(Some(&p(&lib2)));
    let before = kb_active(&e2, Some(&kb_project_facts(&p(&nug_a))));
    let after = kb_active(&e2, Some(&kb_project_facts(&p(&nug_b))));
    assert!(!before.iter().any(|a| a.0 == "seven-nuget") && after.iter().any(|a| a.0 == "seven-nuget" && a.1 == "'sevenlib' in app.csproj"), "in a .csproj only PackageReference lines count, and the reason names the file: {before:?} {after:?}");
    let lib3 = grow("eight.txt", &format!("# tech: eight-python\n# detect: eightlib\n\n{}", entry("eight-a", "eighttag, freeze", "The tool freezes.", "T.", "F.")));
    let e3 = kb_entries(Some(&p(&lib3)));
    let act3 = kb_active(&e3, Some(&kb_project_facts(&p(&proj))));
    let r3 = |w: &str| kb_rank(w, &e3, &act3).0.iter().map(id).collect::<Vec<_>>();
    assert!(!r3("python freeze").contains(&"eight-a".to_string()) && r3("eight-python freeze").contains(&"eight-a".to_string()), "a common word such as python does not name a technology, but its full name does: {:?}", r3("python freeze"));
    for d in [lib, lib2, lib3, proj, py, go, nug_a, nug_b] {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// tests/trust_queued_host_test.py: --trust trusts the chat that queued it in the desk, else the session's recorded chat, and the desk passes the queuing chat to a harness command only
#[test]
fn trust_queued_host() {
    use crate::engine::r3::trustui::trust_host_id;
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let rec = serde_json::json!({"host": "claude-code", "host_session_id": "old-chat"});
    #[allow(unused_unsafe)]
    unsafe { std::env::remove_var("LLM_HARNESS_DESK_HOST") };
    assert_eq!(trust_host_id(&rec), "old-chat", "typed at the terminal, the session's recorded chat is trusted");
    #[allow(unused_unsafe)]
    unsafe { std::env::set_var("LLM_HARNESS_DESK_HOST", "new-chat") };
    let (queued, empty) = (trust_host_id(&rec), trust_host_id(&serde_json::json!({})));
    #[allow(unused_unsafe)]
    unsafe { std::env::remove_var("LLM_HARNESS_DESK_HOST") };
    assert_eq!(queued, "new-chat", "queued from the desk, the chat that queued it is trusted");
    assert_eq!(empty, "new-chat", "even when the record names no chat yet");
    let src = include_str!("r2/deskact.rs");
    assert!(src.contains("env.remove(\"LLM_HARNESS_DESK_HOST\")") && src.contains("env.insert(\"LLM_HARNESS_DESK_HOST\".into(), py_str(vget(item, \"host\")))"), "the desk passes the queuing chat for a harness command only");
}

/// tests/trust_home_race_test.py (in-process half): projects saving trust at once each keep their entry, and the review notice names trust held by an earlier chat
#[test]
fn trust_home_race() {
    use crate::engine::r3::trustbits::{save_trust, trust_state};
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = std::env::temp_dir().join(format!("harness-trust-race-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let old: Vec<(&str, Option<String>)> = ["LLM_HARNESS_HOME", "LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION"].iter().map(|k| (*k, std::env::var(k).ok())).collect();
    #[allow(unused_unsafe)]
    unsafe { std::env::set_var("LLM_HARNESS_HOME", &home) };
    let threads: Vec<_> = (0..6).map(|k| std::thread::spawn(move || (0..25).for_each(|i| save_trust(&format!("project{k}"), Some(serde_json::json!({"n": i})))))).collect();
    threads.into_iter().for_each(|t| t.join().unwrap());
    let data: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(home.join("trust.json")).unwrap_or_default()).unwrap_or_default();
    #[allow(unused_unsafe)]
    unsafe {
        std::env::set_var("LLM_HARNESS_AGENT", "test-host");
        std::env::set_var("LLM_HARNESS_HOST_SESSION", "h2");
    }
    let state = trust_state(&serde_json::json!({"session": "alpha", "host": "test-host", "host_session_id": "h1", "until": null}));
    for (k, v) in old {
        #[allow(unused_unsafe)]
        unsafe {
            match v {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
    }
    let _ = std::fs::remove_dir_all(&home);
    assert!((0..6).all(|k| data[format!("project{k}")]["n"] == 24), "six projects saving trust at once each keep their own entry: {data}");
    assert!(state.contains("earlier test-host chat only"), "the review notice says trust is on for an earlier chat only: {state}");
}

/// tests/agent_restrict_test.py (in-process half): in agent mode a terminal question gets no answer at once
#[test]
fn agent_restrict_console() {
    use crate::engine::r1::journal::ask_console;
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let old = std::env::var("LLM_HARNESS_AGENT").ok();
    #[allow(unused_unsafe)]
    unsafe { std::env::set_var("LLM_HARNESS_AGENT", "test-host") };
    let got = ask_console("(agent_restrict test: if you can read this the agent-mode guard failed) ", false);
    #[allow(unused_unsafe)]
    unsafe {
        match old {
            Some(v) => std::env::set_var("LLM_HARNESS_AGENT", v),
            None => std::env::remove_var("LLM_HARNESS_AGENT"),
        }
    }
    assert_eq!(got, None, "in agent mode a terminal question gets no answer at once");
}

/// tests/language_header_test.py: each language's own comment marker, below a doctype, XML declaration, PHP tag, shebang or coding line
#[test]
fn language_header() {
    use crate::engine::r1::fileops::COMMENT_LINE_RE;
    use crate::engine::r1::header::{ensure_line1_header, _PROJECT};
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    {
        let mut p = _PROJECT.lock().unwrap();
        p.clear();
        p.push("p".into());
    }
    let first = |rel: &str, text: &str| ensure_line1_header(rel, text).0.split('\n').map(String::from).collect::<Vec<_>>();
    for (rel, body, marker) in [("Game/Player.cs", "using System;\n", "// "), ("src/Main.java", "package app;\n", "// "), ("src/Main.kt", "fun main() {}\n", "// "), ("src/lib.rs", "fn main() {}\n", "// "), ("src/a.cpp", "#include <a>\n", "// "), ("db/q.sql", "select 1;\n", "-- ")] {
        let l = first(rel, body);
        assert_eq!((l[0].as_str(), l[1].as_str()), (format!("{marker}/p/{rel}").as_str(), body.trim_end_matches('\n')), "{rel} gets the header with its own marker");
    }
    assert_eq!(first("site.css", "body {}\n")[0], "/* /p/site.css */", "CSS gets a block-comment header");
    let l = first("web/index.html", "<!DOCTYPE html>\n<html></html>\n");
    assert!(l[0].to_lowercase().starts_with("<!doctype") && l[1] == "<!-- /p/web/index.html -->", "HTML keeps its doctype first: {l:?}");
    let l = first("conf/app.xml", "<?xml version=\"1.0\"?>\n<a/>\n");
    assert!(l[0].starts_with("<?xml") && l[1] == "<!-- /p/conf/app.xml -->", "XML keeps its declaration first: {l:?}");
    let l = first("web/page.php", "<?php\necho 1;\n");
    assert!(l[0] == "<?php" && l[1] == "// /p/web/page.php", "PHP gets the header below its opening tag: {l:?}");
    assert_eq!(ensure_line1_header("web/plain.php", "<html>text</html>\n"), ("<html>text</html>\n".into(), "N/A"), "a PHP file that starts with plain text is left alone");
    let once = ensure_line1_header("Game/Player.cs", "using System;\n").0;
    let twice = ensure_line1_header("Game/Player.cs", &once);
    assert!(twice.0 == once && twice.0.matches("/p/Game/Player.cs").count() == 1 && twice.1 == "Valid", "running again keeps exactly one header");
    let l = first("tool.py", "#!/usr/bin/env python3\n# -*- coding: utf-8 -*-\nprint(1)\n");
    assert!(l[0].starts_with("#!") && l[1].contains("coding") && l[2] == "# /p/tool.py", "Python puts the header below the shebang and coding line: {l:?}");
    assert_eq!(ensure_line1_header("data.json", "{\"a\": 1}\n"), ("{\"a\": 1}\n".into(), "N/A"), "JSON takes no comment");
    for s in ["// Comment (decision): x", "    # Comment: y", "/* Comment: z */", "<!-- Comment (order): w -->", "-- Comment: q"] {
        assert!(COMMENT_LINE_RE.is_match(s), "the Comment convention is recognised: {s}");
    }
    for s in ["// a plain comment", "# comment-like text", "int comments = 1;", "--i;"] {
        assert!(!COMMENT_LINE_RE.is_match(s), "not mistaken for a Comment line: {s}");
    }
}

/// tests/checkpoint_return_test.py: a review answered on another branch switches to the checkpoint only when nothing would come along; a network drive's mode-only changes stop mode tracking
#[test]
fn checkpoint_return_switch() {
    use crate::engine::r3::keep::checkpoint_return;
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let back = std::env::current_dir().unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").into());
    let home = std::env::temp_dir().join(format!("cpr-home-{}", std::process::id()));
    #[allow(unused_unsafe)]
    unsafe {
        std::env::set_var("LLM_HARNESS_HOME", &home);
        for (k, v) in [("GIT_AUTHOR_NAME", "t"), ("GIT_AUTHOR_EMAIL", "t@t"), ("GIT_COMMITTER_NAME", "t"), ("GIT_COMMITTER_EMAIL", "t@t"), ("LLM_HARNESS_DESK_NETWORK", "0")] {
            std::env::set_var(k, v);
        }
    }
    let git = |a: &[&str]| String::from_utf8_lossy(&std::process::Command::new("git").args(a).output().unwrap().stdout).trim().to_string();
    let n = std::sync::atomic::AtomicUsize::new(0);
    let repo = || {
        let d = std::env::temp_dir().join(format!("cpr-{}-{}", std::process::id(), n.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::env::set_current_dir(&d).unwrap();
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "core.fileMode", "true"]);
        std::fs::write("run.sh", "echo hi\n").unwrap();
        git(&["update-index", "--add", "--chmod=+x", "run.sh"]);
        git(&["commit", "-q", "-m", "start"]);
        git(&["branch", "trust/a"]);
        git(&["checkout", "-q", "-b", "trust/b"]);
    };
    let here = || git(&["rev-parse", "--abbrev-ref", "HEAD"]);
    repo();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions("run.sh", std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let ok = checkpoint_return("trust/b", "trust/a");
    let at = here();
    let other = git(&["rev-parse", "--verify", "--quiet", "trust/b"]);
    repo();
    std::fs::write("run.sh", "echo hi\necho more\n").unwrap();
    let dirty = checkpoint_return("trust/b", "trust/a");
    let dirty_at = here();
    // Comment (constraint): the branch records run.sh as executable and the file on disk is not (a fresh write on Unix, no executable bit on Windows), so the two differ in mode only
    repo();
    let mode_local = checkpoint_return("trust/b", "trust/a");
    let mode_local_at = here();
    #[allow(unused_unsafe)]
    unsafe { std::env::set_var("LLM_HARNESS_DESK_NETWORK", "1") };
    let mode_net = checkpoint_return("trust/b", "trust/a");
    let (net_at, fm) = (here(), git(&["config", "core.fileMode"]));
    std::env::set_current_dir(&back).unwrap();
    #[allow(unused_unsafe)]
    unsafe {
        std::env::remove_var("LLM_HARNESS_DESK_NETWORK");
        std::env::remove_var("LLM_HARNESS_HOME");
    }
    assert!(ok && at == "trust/a", "a clean project on another branch switches to the checkpoint branch: {at}");
    assert!(!other.is_empty(), "and the other branch stays");
    assert!(!dirty && dirty_at == "trust/b", "an uncommitted change refuses the switch: {dirty_at}");
    assert!(!mode_local && mode_local_at == "trust/b", "a mode-only change on a local drive still refuses: {mode_local_at}");
    assert!(mode_net && net_at == "trust/a" && fm == "false", "on a network drive a mode-only change stops mode tracking and switches: {net_at} {fm}");
}

/// tests/runs_prune_test.py: only the newest RUNS_KEEP numbered runs stay, and a flood of side runs never pushes them out
#[test]
fn runs_prune() {
    use crate::engine::r2::state::{runs_dir, RUNS_KEEP};
    use crate::engine::r3::opsexpand::save_run;
    use crate::engine::r4::workspace::enter_workspace;
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let back = std::env::current_dir().unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").into());
    let ws = std::env::temp_dir().join(format!("harness-runs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();
    let err = enter_workspace(Some(&ws.to_string_lossy()));
    let names = || {
        let mut v: Vec<String> = std::fs::read_dir(runs_dir()).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    };
    let numbered = |v: &[String]| v.iter().filter(|f| f.len() > 6 && f[..6].chars().all(|c| c.is_ascii_digit())).cloned().collect::<Vec<_>>();
    let last = RUNS_KEEP + 2;
    for n in 1..=last {
        save_run(&serde_json::json!({"side": false, "num": n, "id": format!("C-{n}")}), &format!("script {n}"), "out");
    }
    let first = numbered(&names());
    for i in 0..RUNS_KEEP + 10 {
        save_run(&serde_json::json!({"side": true, "id": format!("S-{i}")}), &format!("side script {i}"), "out");
    }
    save_run(&serde_json::json!({"side": false, "num": last + 1, "id": format!("C-{}", last + 1)}), &format!("script {}", last + 1), "out");
    let all = names();
    let after = numbered(&all);
    let side = all.len() - after.len();
    std::env::set_current_dir(&back).unwrap();
    assert!(err.is_empty() && first.len() == RUNS_KEEP && first[0].starts_with("000003"), "only the newest RUNS_KEEP numbered runs are kept: {err} {:?}", first.first());
    assert!(after.len() == RUNS_KEEP && after.last().is_some_and(|l| l.starts_with(&format!("{:06}", last + 1))), "a flood of side runs never pushes the numbered runs out: {:?}", after.last());
    assert!(side <= RUNS_KEEP, "side runs are bounded too: {side}");
}

/// tests/verdict_clear_test.py: '@VERDICTS clear <words>' drops only this chat's matching verdicts; bare clear drops the rest of this chat's; no session clears nothing
#[test]
fn verdict_clear() {
    use crate::engine::r1::search::verdicts_path;
    use crate::engine::r1::verdicts::list_verdicts;
    use crate::engine::r2::CURRENT_SESSION;
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let back = std::env::current_dir().unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").into());
    let ws = std::env::temp_dir().join(format!("vclr-ws-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(ws.join(".llm_harness")).unwrap();
    std::env::set_current_dir(&ws).unwrap();
    *crate::engine::r1::consts::WORKSPACE_NOTES_DIR.write().unwrap() = ".llm_harness".into();
    let v = serde_json::json!({"verdicts": {
        "a.py\ta": {"path": "a.py", "verdict": "ok", "note": "", "session": "a", "aim": "Desk resize fix"},
        "b.py\ta": {"path": "b.py", "verdict": "ok", "note": "desk", "session": "a", "aim": "Other work"},
        "c.py\ta": {"path": "c.py", "verdict": "ok", "note": "", "session": "a", "aim": "Verdict labels"},
        "a.py\tb": {"path": "a.py", "verdict": "ok", "note": "", "session": "b", "aim": "Desk resize fix"},
    }});
    std::fs::write(verdicts_path(), v.to_string()).unwrap();
    let left = || {
        let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(verdicts_path()).unwrap()).unwrap();
        let mut k: Vec<String> = j["verdicts"].as_object().unwrap().keys().cloned().collect();
        k.sort();
        k
    };
    *CURRENT_SESSION.lock().unwrap() = Some("a".into());
    list_verdicts("find desk");
    let found = left().len();
    list_verdicts("clear desk");
    let after_words = left();
    list_verdicts("clear nothing-like-this");
    let after_none = left();
    list_verdicts("clear");
    let after_bare = left();
    *CURRENT_SESSION.lock().unwrap() = None;
    list_verdicts("clear");
    let after_nosession = left();
    std::env::set_current_dir(&back).unwrap();
    assert_eq!(found, 4, "find changes nothing");
    assert_eq!(after_words, vec!["a.py\tb", "c.py\ta"], "clear <words> drops this chat's verdicts whose aim or note holds them");
    assert_eq!(after_none, after_words, "words that match nothing change nothing");
    assert_eq!(after_bare, vec!["a.py\tb"], "bare clear drops the rest of this chat's, never another chat's");
    assert_eq!(after_nosession, vec!["a.py\tb"], "with no session nothing is cleared");
}

/// tests/unfinished_tail_test.py: an output with no script footer (a keep, a review) gets the unfinished-work report; a footer, a non-project or no git gets nothing
#[test]
fn unfinished_tail() {
    use crate::engine::r1::consts::{MODE, WORKSPACE_NOTES_DIR};
    use crate::engine::r2::unfinished::{unfinished_tail, UNFINISHED_HEAD, UNFINISHED_NONE};
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let back = std::env::current_dir().unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").into());
    let tmp = std::env::temp_dir().join(format!("harness-tail-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let (repo, bare) = (tmp.join("repo"), tmp.join("bare"));
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(&bare).unwrap();
    #[allow(unused_unsafe)]
    unsafe { std::env::set_var("LLM_HARNESS_HOME", tmp.join("home")) };
    std::process::Command::new("git").args(["init", "-q"]).arg(&repo).output().unwrap();
    *WORKSPACE_NOTES_DIR.write().unwrap() = ".llm_harness".into();
    *MODE.write().unwrap() = "git".into();
    std::env::set_current_dir(&bare).unwrap();
    let none_project = unfinished_tail("some output");
    std::env::set_current_dir(&repo).unwrap();
    std::fs::create_dir_all(".llm_harness").unwrap();
    let clean = unfinished_tail("some output");
    std::fs::write("a.txt", "x\n").unwrap();
    let t = unfinished_tail("KEPT: something merged\n");
    let footer = unfinished_tail("...\n=== NEXT SCRIPT NUMBER: 12 ===\n");
    *MODE.write().unwrap() = "nogit".into();
    let nogit = unfinished_tail("some output");
    *MODE.write().unwrap() = "git".into();
    std::env::set_current_dir(&back).unwrap();
    #[allow(unused_unsafe)]
    unsafe { std::env::remove_var("LLM_HARNESS_HOME") };
    assert_eq!(none_project, "", "a folder that is no project gets nothing");
    assert_eq!(clean, format!("\n{UNFINISHED_NONE}"), "a project with nothing unfinished gets the one-line none report");
    assert!(t.starts_with(&format!("\n{UNFINISHED_HEAD}")) && t.contains("changed by no session: 1 file(s) not committed: /a.txt"), "an output with no footer gets the report, naming a changed file no session made: {t}");
    assert_eq!(footer, "", "an output that already ends with a script footer gets nothing more");
    assert_eq!(nogit, "", "outside git mode it gets nothing");
}

/// tests/install_guard_test.py: an update of the harness folder waits only for trusted work that is really unreviewed (changed files or commits since trust began), and says so in three short lines
#[test]
fn install_guard() {
    use crate::engine::r4b::install::{install_blocked, install_refusal};
    use crate::engine::common::{normcase, sha256_hex};
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let back = std::env::current_dir().unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").into());
    let base = std::env::temp_dir().join(format!("harness-install-guard-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (home, src) = (base.join("home"), base.join("src"));
    std::fs::create_dir_all(&home).unwrap();
    #[allow(unused_unsafe)]
    unsafe { std::env::set_var("LLM_HARNESS_HOME", &home) };
    let git = |a: &[&str]| String::from_utf8_lossy(&std::process::Command::new("git").arg("-C").arg(&src).args(a).output().unwrap().stdout).trim().to_string();
    std::process::Command::new("git").args(["init", "-q", "-b", "main"]).arg(&src).output().unwrap();
    git(&["config", "user.email", "t@x"]);
    git(&["config", "user.name", "t"]);
    std::fs::write(src.join("harness.py"), "# v1\n").unwrap();
    std::fs::write(src.join("mine.txt"), "mine\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "v1"]);
    std::fs::write(src.join("mine.txt"), "mine, changed before trust\n").unwrap();
    std::fs::create_dir_all(src.join(".llm_harness")).unwrap();
    std::fs::write(src.join(".llm_harness").join("tokens.json"), "{}\n").unwrap();
    let base_sha = git(&["rev-parse", "HEAD"]);
    git(&["switch", "-qc", "trust/s-1"]);
    let digest = sha256_hex(&std::fs::read(src.join("mine.txt")).unwrap());
    let cp = serde_json::json!({"branch": "trust/s-1", "base_branch": "main", "base_sha": base_sha, "dirty": {"mine.txt": digest}});
    let srcs = src.to_string_lossy().into_owned();
    let key = normcase(&std::fs::canonicalize(&src).unwrap().to_string_lossy());
    let put = |rec: serde_json::Value| std::fs::write(home.join("trust.json"), serde_json::json!({ key.clone(): rec }).to_string()).unwrap();
    std::env::set_current_dir(&src).unwrap();
    put(serde_json::json!({"checkpoint": cp}));
    let empty = install_blocked(&srcs);
    let notes_before = crate::engine::r1::consts::WORKSPACE_NOTES_DIR.read().unwrap().clone();
    *crate::engine::r1::consts::WORKSPACE_NOTES_DIR.write().unwrap() = base.join("memory-elsewhere").to_string_lossy().into_owned();
    let elsewhere = install_blocked(&srcs);
    put(serde_json::json!({"session": "s", "until": null, "checkpoint": cp}));
    let trusted_idle = install_blocked(&srcs);
    std::fs::write(src.join("harness.py"), "# v1\n# chat edit\n").unwrap();
    let edited = install_blocked(&srcs);
    git(&["commit", "-qam", "chat work"]);
    let committed = install_blocked(&srcs);
    let refusal = install_refusal(&srcs).unwrap_or_default();
    let mut gone = cp.clone();
    gone["branch"] = serde_json::json!("trust/gone");
    put(serde_json::json!({"checkpoint": gone}));
    let branch_gone = install_blocked(&srcs);
    *crate::engine::r1::consts::WORKSPACE_NOTES_DIR.write().unwrap() = notes_before;
    std::env::set_current_dir(&back).unwrap();
    #[allow(unused_unsafe)]
    unsafe { std::env::remove_var("LLM_HARNESS_HOME") };
    assert_eq!(empty, None, "an empty checkpoint, with only the user's own earlier change and the memory files, does not block");
    assert_eq!(elsewhere, None, "the folder's .llm_harness files still do not count when the memory is kept elsewhere");
    assert_eq!(trusted_idle, None, "a chat trusted right now that has done nothing yet does not block");
    assert!(edited.as_deref().is_some_and(|w| w.contains("harness.py") && !w.contains("mine.txt")), "a file changed since trust began blocks, named: {edited:?}");
    assert!(committed.as_deref().is_some_and(|w| w.contains("1 commit(s) on trust/s-1")), "a commit on the checkpoint branch blocks: {committed:?}");
    let lines: Vec<&str> = refusal.split('\n').collect();
    assert!(refusal.contains("[NOT UPDATED]") && lines.last().is_some_and(|l| l.contains("--trust review")) && lines.len() == 3 && lines.iter().all(|l| l.len() < 220), "the refusal is a few short lines that hand the review command: {refusal}");
    assert_eq!(branch_gone, None, "a checkpoint whose branch is gone with no uncommitted changes does not block");
}

/// tests/rules_mode_test.py: each host mode keeps only its own [L1-Harness] rule; roles and expandable rules still parse; a swarm watcher waits only within its grace
#[test]
fn rules_mode() {
    use crate::engine::r2::swarm::{swarm_watch_waits, SWARM_WATCH_GRACE_S};
    use crate::engine::r3::roles::l1_roles;
    use crate::engine::r4::signals::rule_catalog;
    use crate::engine::r4b::card::rules_for_mode;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let text = std::fs::read_to_string(root.join("workflow_commands.txt")).unwrap().replace("\r\n", "\n");
    let (a, c) = (rules_for_mode(&text, true), rules_for_mode(&text, false));
    assert!(!a.contains("`[L1-Harness]` (chat)") && a.contains("`[L1-Harness]` (agent)"), "agent mode drops the chat rule and keeps the agent one");
    assert!(!c.contains("`[L1-Harness]` (agent)") && c.contains("`[L1-Harness]` (chat)"), "chat mode drops the agent rule and keeps the chat one");
    assert!(text.split('\n').count() - a.split('\n').count() == 1 && a.contains("[L1-Sessions]") && a.contains("[R-handshake]"), "nothing else is dropped");
    assert_eq!((l1_roles(Some(&text)).len(), rule_catalog(Some(&text)).len()), (3, 6), "the roles and expandable rules are still read from it");
    let tmp = std::env::temp_dir().join(format!("rules-mode-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let gone = tmp.join("none.history.txt").to_string_lossy().into_owned();
    assert!(swarm_watch_waits(&gone, false, 100.0, Some(105.0)), "a watcher keeps looking for a worker not on the roster yet");
    assert!(!swarm_watch_waits(&gone, false, 100.0, Some(100.0 + SWARM_WATCH_GRACE_S + 1.0)), "it gives up after the grace");
    assert!(!swarm_watch_waits(&gone, true, 100.0, Some(101.0)), "--once never waits");
    let kept = tmp.join("w.history.txt");
    std::fs::write(&kept, "x").unwrap();
    assert!(!swarm_watch_waits(&kept.to_string_lossy(), false, 100.0, Some(101.0)), "a closed worker's kept history shows at once");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// tests/steward_prompt_test.py: @STEWARD on/off changes only on the user's own answer at the terminal; no terminal, a side script or an unknown word change nothing
#[test]
fn steward_prompt() {
    use crate::engine::common::{pop_capture, push_capture};
    use crate::engine::r1::journal::TEST_ASK_CONSOLE;
    use crate::engine::r3::roledirs::steward_directive;
    use crate::engine::r3::switches::steward_on;
    use crate::engine::r4::workspace::enter_workspace;
    use std::sync::{Arc, Mutex};
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let back = std::env::current_dir().unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").into());
    let ws = std::env::temp_dir().join(format!("harness-steward-prompt-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();
    let err = enter_workspace(Some(&ws.to_string_lossy()));
    let asked = Arc::new(Mutex::new(0usize));
    let answer = |v: Option<&'static str>| {
        let a = asked.clone();
        *TEST_ASK_CONSOLE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(move |_p: &str| {
            *a.lock().unwrap() += 1;
            v.map(String::from)
        }));
    };
    let ask = |word: &str, side: bool| -> (bool, usize, String) {
        *asked.lock().unwrap() = 0;
        push_capture();
        steward_directive(&serde_json::json!({"steward": word, "side": side}));
        let out = pop_capture();
        (steward_on(), *asked.lock().unwrap(), out)
    };
    let mut seen = Vec::new();
    answer(Some(""));
    seen.push(("Enter at the terminal switches it on, after one question", ask("on", false), true, Some(1), ""));
    seen.push(("asking for what already is so asks nothing", ask("on", false), true, Some(0), ""));
    answer(Some("n"));
    seen.push(("answering n leaves it on", ask("off", false), true, Some(1), ""));
    answer(None);
    seen.push(("with no terminal nothing changes", ask("off", false), true, None, "NOT CHANGED"));
    answer(Some(""));
    seen.push(("a side script cannot ask, so it stays on", ask("off", true), true, Some(0), "REFUSED"));
    seen.push(("an unknown word is refused and asks nothing", ask("maybe", false), true, Some(0), "REFUSED"));
    answer(Some("yes"));
    seen.push(("yes at the terminal switches it off", ask("off", false), false, Some(1), ""));
    *TEST_ASK_CONSOLE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    std::env::set_current_dir(&back).unwrap();
    let _ = std::fs::remove_dir_all(&ws);
    assert!(err.is_empty(), "the workspace opens: {err}");
    for (name, (on, n, out), want_on, want_n, want_text) in seen {
        assert!(on == want_on && want_n.is_none_or(|w| w == n) && out.contains(want_text), "{name}: on={on} asked={n} out={out}");
    }
}

/// tests/layered_rules_test.py: the layered rule engine (README "Layered rules"): checks, word and signal exits, retained layers, back, first, discard, one move per change
#[test]
fn layered_rules() {
    use crate::engine::r4::layered::{layer_pos_new, layer_rule_check, layer_step, layer_view};
    use serde_json::{json, Value};
    let w = |words: &str, go: &str| json!({"when": {"words": words}, "go": go});
    let s = |k: &str, sigs: &[&str], go: &str| json!({"when": {k: sigs}, "go": go});
    let sv = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<String>>();
    let texts = |rule: &Value, pos: &Value| layer_view(rule, Some(pos)).0;
    let words = |rule: &Value, pos: &Value| layer_view(rule, Some(pos)).1.iter().map(|x| x["when"]["words"].clone()).collect::<Vec<Value>>();
    let debug = json!({"id": "debug", "layers": [
        {"id": "brief", "text": "fix directly", "exits": [w("same bug survives 2 fixes", "next")]},
        {"id": "ledger", "text": "keep a ledger", "retain": true, "exits": [w("test passes but the system fails", "next")]},
        {"id": "clash", "text": "bring features in", "exits": [w("the test was wrong", "back")]}],
        "exits": [w("the fix works", "first")]});
    assert!(layer_rule_check(&debug, "").is_empty(), "the README's debugging rule passes the checks: {:?}", layer_rule_check(&debug, ""));
    let pos = layer_pos_new(&debug);
    assert!(texts(&debug, &pos) == vec![json!("fix directly")] && words(&debug, &pos) == vec![json!("same bug survives 2 fixes"), json!("the fix works")], "at the start the AI sees the brief and two exits it can report");
    let (pos, f) = layer_step(&debug, Some(&pos), &[], Some(&json!(1)));
    assert!(pos["at"] == "ledger" && texts(&debug, &pos) == vec![json!("keep a ledger")] && f.as_ref().is_some_and(|f| f["go"] == "next"), "a reported exit moves it to the next layer, which replaces the brief: {pos}");
    let (pos, _) = layer_step(&debug, Some(&pos), &[], Some(&json!(1)));
    assert!(pos["at"] == "clash" && texts(&debug, &pos) == vec![json!("keep a ledger"), json!("bring features in")] && words(&debug, &pos) == vec![json!("the test was wrong"), json!("the fix works")], "a retained layer stays visible below the deeper one, and the exit already taken drops out: {pos}");
    let (pos, _) = layer_step(&debug, Some(&pos), &[], Some(&json!(1)));
    assert!(pos["at"] == "ledger" && pos["path"] == json!(["brief", "ledger"]), "back returns to the layer last visited: {pos}");
    let (pos, _) = layer_step(&debug, Some(&pos), &[], Some(&json!(2)));
    assert!(pos["at"] == "brief" && pos["path"] == json!(["brief"]) && texts(&debug, &pos) == vec![json!("fix directly")], "first is a full reset: {pos}");
    let (p2, f) = layer_step(&debug, Some(&pos), &[], Some(&json!(9)));
    assert!(p2["at"] == "brief" && f.is_none(), "a report that names no visible exit moves nothing: {p2}");
    let col = json!({"id": "c", "layers": [{"id": "brief", "text": "short", "exits": [s("any", &["failed-code", "ledger"], "next")]}, {"id": "full", "text": "long", "exits": [s("none", &["failed-code", "ledger"], "first")]}]});
    let (mut pos, mut seq) = (layer_pos_new(&col), Vec::new());
    for now in [&[][..], &["failed-code"], &["failed-code"], &["ledger"], &[], &[]] {
        pos = layer_step(&col, Some(&pos), &sv(now), None).0;
        seq.push(pos["at"].as_str().unwrap_or("").to_string());
    }
    assert_eq!(seq, ["brief", "full", "full", "full", "brief", "brief"], "a brief opens while one of its signals holds and closes once none does");
    let mut stuck = layer_pos_new(&col);
    stuck["at"] = json!("full");
    stuck["path"] = json!(["brief", "full"]);
    assert_eq!(layer_step(&col, Some(&stuck), &[], None).0["at"], "brief", "a rule found open with no signal record closes when none of its signals holds");
    let lp = json!({"id": "l", "layers": [{"id": "a", "text": "A", "exits": [s("any", &["dirty"], "next")]}, {"id": "b", "text": "B", "exits": [s("any", &["dirty"], "first")]}]});
    let (mut pos, mut seq) = (layer_pos_new(&lp), Vec::new());
    for now in [&["dirty"][..], &["dirty"], &["dirty"], &[], &["dirty"]] {
        pos = layer_step(&lp, Some(&pos), &sv(now), None).0;
        seq.push(pos["at"].as_str().unwrap_or("").to_string());
    }
    assert_eq!(seq, ["b", "b", "b", "b", "a"], "an exit fires once each time its condition becomes true, so two exits on one signal never loop");
    let two = json!({"id": "t", "layers": [{"id": "a", "text": "", "exits": [s("any", &["failed"], "x"), s("any", &["dirty"], "y")]}, {"id": "x", "text": "X", "exits": [s("none", &["failed"], "first")]}, {"id": "y", "text": "Y", "exits": [s("none", &["dirty"], "first")]}]});
    let (pos, _) = layer_step(&two, None, &sv(&["failed", "dirty"]), None);
    assert!(layer_rule_check(&two, "").is_empty() && pos["at"] == "x", "when two exits become true together, the first listed wins and the rule moves once: {pos}");
    let dis = json!({"id": "d", "layers": [{"id": "intro", "text": "hello", "exits": [w("the project is set up", "discard")]}]});
    let (pos, _) = layer_step(&dis, None, &[], Some(&json!(1)));
    let (pos2, _) = layer_step(&dis, Some(&pos), &sv(&["failed"]), None);
    let view = layer_view(&dis, Some(&pos2));
    assert!(pos["off"].as_bool() == Some(true) && view.0.is_empty() && view.1.is_empty(), "discard takes the rule out for the session: it shows nothing and moves no more: {pos2}");
    let p1 = layer_rule_check(&json!({"id": "b1", "layers": [{"id": "a", "text": "", "exits": [s("any", &["level_is_hard"], "first"), w("x", "nowhere")]}]}), "");
    assert!(p1.iter().any(|p| p.contains("level_is_hard")) && p1.iter().any(|p| p.contains("nowhere")), "checks: a signal the code never sends and a destination that is no layer: {p1:?}");
    let p2 = layer_rule_check(&json!({"id": "b2", "layers": [{"id": "a", "text": "A", "exits": [w("go", "next")]}]}), "");
    let p3 = layer_rule_check(&json!({"id": "b3", "layers": [{"id": "a", "text": "A"}, {"id": "b", "text": "B"}]}), "");
    let p4 = layer_rule_check(&json!({"id": "b4", "layers": [{"id": "a", "text": "A", "exits": [w("go", "next")]}, {"id": "b", "text": "B"}]}), "");
    assert!(p2.iter().any(|p| p.contains("goes nowhere")) && p3.iter().any(|p| p.contains("cannot be reached")) && p4.iter().any(|p| p.contains("no way back out")), "checks: next from the last layer, a layer nothing reaches, a deep layer with no way out: {p2:?} {p3:?} {p4:?}");
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let kdir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../knowledge");
    #[allow(unused_unsafe)]
    unsafe { std::env::set_var("LLM_HARNESS_KNOWLEDGE", &kdir) };
    let pt = layer_rule_check(&json!({"id": "g", "layers": [{"id": "a", "text": "", "exits": [s("any", &["tag:python"], "next")]}, {"id": "b", "text": "B", "exits": [s("none", &["tag:python"], "first")]}]}), "");
    #[allow(unused_unsafe)]
    unsafe { std::env::remove_var("LLM_HARNESS_KNOWLEDGE") };
    assert!(pt.is_empty(), "a tag of the official list is a signal a rule may wait for: {pt:?}");
}

/// tests/library_tags_test.py (in-process part): the official tag list resolves spellings, kinds and file patterns; entries get their tags; a session gets a stack's entries only on a shared stack, area or workflow
#[test]
fn library_tags() {
    use crate::engine::r4::tag_match::{file_stacks, item_tags, library_match, tag_files, tag_resolve, ItemTags};
    use crate::engine::r4::tags::{tag_registry, _TAG_REGISTRY};
    use serde_json::json;
    use std::collections::BTreeSet;
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let load = |dir: &std::path::Path| {
        #[allow(unused_unsafe)]
        unsafe { std::env::set_var("LLM_HARNESS_KNOWLEDGE", dir) };
        _TAG_REGISTRY.lock().unwrap().clear();
    };
    let set = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<BTreeSet<String>>();
    let hit = |w: &str| tag_resolve(w, false).0;
    let base = std::env::temp_dir().join(format!("harness-library-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (empty, kdir) = (base.join("empty"), base.join("knowledge"));
    std::fs::create_dir_all(&empty).unwrap();
    std::fs::create_dir_all(&kdir).unwrap();
    std::fs::write(kdir.join("tags.list"), "stack unity = unity3d\nstack csharp = c#, c-sharp | *.cs\nstack vue = vuejs | *.vue\nstack python = py | *.py\nstack godot | *.gd\narea gamedev\narea frontend = front-end\nworkflow debugging = debug\n").unwrap();
    load(&empty);
    let (k, o) = tag_registry();
    let none = tag_resolve("unity", false);
    load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../knowledge"));
    let real = [hit("C#"), hit("PostgreSQL"), hit("node.js"), hit("psql"), hit("ui"), hit("area:frontend"), hit("area:python")];
    let stacks = [file_stacks(".github/workflows/ci.yml"), file_stacks("src/App.vue"), file_stacks("README.md"), file_stacks("lib/x.h"), file_stacks("deploy/Dockerfile")];
    let gen = item_tags(&json!({"tech": "google-oauth", "cls": {"area": ["auth"]}, "tags": "python, docker, debugging"}));
    let stk = item_tags(&json!({"tech": "vue", "cls": {}, "tags": "router, python"}));
    load(&kdir);
    let fixture = (hit("godot"), hit("vuejs"), tag_files().get("vue").cloned(), file_stacks("src/Main.CS"));
    _TAG_REGISTRY.lock().unwrap().clear();
    #[allow(unused_unsafe)]
    unsafe { std::env::remove_var("LLM_HARNESS_KNOWLEDGE") };
    let _ = std::fs::remove_dir_all(&base);
    let s = |x: &str| Some(x.to_string());
    assert!(k.is_empty() && o.is_empty() && none.0.is_none() && none.1.is_none() && none.2 == json!([]), "a missing tag list resolves nothing and does not fail");
    assert_eq!(real[..3], [s("csharp"), s("postgres"), s("nodejs")], "the shipped list maps spellings to one official name");
    assert_eq!(real[3..5], [None, None], "related ideas are not other names");
    assert_eq!(real[5..], [s("frontend"), None], "a kind qualifier keeps a word to that kind");
    assert_eq!(stacks, [set(&["github-actions"]), set(&["vue"]), set(&[]), set(&[]), set(&["docker"])], "the shipped patterns map files to stacks, and ambiguous files to none");
    assert!(fixture.0 == s("godot") && fixture.1 == s("vue") && fixture.2 == Some(json!(["*.vue"])) && fixture.3 == set(&["csharp"]), "a tag line with file patterns and no other names loads, and patterns stay out of the other names: {fixture:?}");
    let want_gen: ItemTags = [("stack", set(&[])), ("area", set(&["auth"])), ("workflow", set(&["debugging"]))].into_iter().map(|(a, b)| (a.to_string(), b)).collect();
    assert!(gen == want_gen && stk["stack"] == set(&["vue", "python"]), "a file naming only areas or workflows stays general; a stack file keeps its technology and stack words: {gen:?} {stk:?}");
    let ops = json!({"area": ["devops"], "workflow": ["review"]});
    let tags = |st: &[&str], ar: &[&str]| -> ItemTags { [("stack", set(st)), ("area", set(ar)), ("workflow", set(&[]))].into_iter().map(|(a, b)| (a.to_string(), b)).collect() };
    assert!(library_match(&ops, &tags(&["ag-grid"], &[])).is_none() && library_match(&ops, &tags(&["docker"], &["devops"])) == Some(2) && library_match(&json!({"stack": ["python"]}), &stk) == Some(1), "a session naming no stack gets a stack's entries only when they share an area or workflow");
}

/// harness.py merge_tokens_text: the git merge driver and the install's tokens.json merge
#[test]
fn merge_tokens_keeps_every_field() {
    let base = r#"{"buckets": {"a@m": {"tokens": 5, "sessions": {"s1": {"tokens": 2}}}}}"#;
    let ours = r#"{"buckets": {"a@m": {"tokens": 9, "last_tok": 4, "last_session": "s1", "sessions": {"s1": {"tokens": 6, "last_chars": 3}}}}}"#;
    let theirs = r#"{"buckets": {"a@m": {"tokens": 8, "sessions": {"s1": {"tokens": 4}}}, "b@n": {"account": "bob", "tokens": 2}}}"#;
    let out = crate::engine::r4b::merges::merge_tokens_text(base, ours, theirs).unwrap();
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let a = &v["buckets"]["a@m"];
    assert_eq!((a["tokens"].as_i64(), a["last_tok"].as_i64(), a["last_session"].as_str(), a["account"].as_str(), a["machine"].as_str()), (Some(12), Some(4), Some("s1"), Some("a"), Some("m")));
    assert_eq!((a["sessions"]["s1"]["tokens"].as_i64(), a["sessions"]["s1"]["last_chars"].as_i64()), (Some(8), Some(3)));
    assert_eq!(v["buckets"]["b@n"]["account"].as_str(), Some("bob"));
    assert!(out.starts_with("{\n \"buckets\""), "harness.py writes one-space indents: {out}");
    assert!(crate::engine::r4b::merges::merge_tokens_text("", "[1]", "").is_err());
}

/// tests/token_label_test.py
#[test]
fn token_label() {
    use crate::engine::r3::tokens::usable_accounts;
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<String>>();
    assert!(usable_accounts(&s(&["Personal Access Token"])).is_empty(), "the placeholder alone leaves no usable account");
    assert_eq!(usable_accounts(&s(&["Personal Access Token", "bob"])), s(&["bob"]), "real accounts pass through next to the placeholder");
    assert_eq!(usable_accounts(&s(&["alice", "bob"])), s(&["alice", "bob"]), "real accounts pass through alone");
}

/// tests/payload_sentinel_test.py (the tokens are built in pieces so this file's own payload is not decoded on its way in)
#[test]
fn payload_sentinel() {
    let at2 = "@@";
    let raw = format!("@NEW_FILE /a.ps1\n$s = @'\nhi\n{at2}HSEND{at2}\n@END_NEW_FILE\n");
    let txt = decode_payload(raw.as_bytes());
    assert!(txt.contains("\nhi\n'@\n@END_NEW_FILE"), "a here-string's closing token becomes quote-at at the line's start: {txt}");
    let raw2 = format!("x {at2}BT3{at2} https{at2}://e.com");
    let txt2 = decode_payload(raw2.as_bytes());
    assert_eq!(txt2, format!("x {} https://e.com", "`".repeat(3)), "the backtick and URL tokens still decode");
}

/// tests/wait_default_test.py
#[test]
fn wait_default() {
    use crate::engine::r3::waits::default_wait_secs;
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let keys = ["LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID", "OPENCODE_SESSION_ID"];
    let saved: Vec<(&str, Option<String>)> = keys.iter().map(|k| (*k, std::env::var(k).ok())).collect();
    for k in keys {
        unsafe { std::env::remove_var(k) };
    }
    let chat = default_wait_secs();
    unsafe { std::env::set_var("LLM_HARNESS_AGENT", "1") };
    let auto = default_wait_secs();
    for (k, v) in saved {
        match v {
            Some(v) => unsafe { std::env::set_var(k, v) },
            None => unsafe { std::env::remove_var(k) },
        }
    }
    assert!(chat.is_infinite(), "the chat flow default wait has no time limit: {chat}");
    assert_eq!(auto, 600.0, "the auto-shell default wait is 600 seconds");
}

/// tests/redo_hint_test.py (the refusal's own hint is covered by the program half of that suite)
#[test]
fn redo_hint() {
    use crate::engine::r1::fileops::NEXT_STEPS;
    let hint = |k: &str| NEXT_STEPS.iter().find(|(key, _)| *key == k).map(|(_, t)| t.clone()).unwrap_or_default();
    assert!(hint("MALFORMED").contains("@REDO") && hint("REFUSED").contains("@REDO"), "the MALFORMED and REFUSED hints name @REDO");
}

/// tests/reply_default_test.py
#[test]
fn reply_default() {
    use crate::engine::r3::waits::_queue_auto_wait;
    use serde_json::{json, Value};
    let q = |mid: &str, text: &str, rule: Option<(&str, Option<&str>)>| {
        let mut p = json!({});
        _queue_auto_wait(&mut p, mid, text, rule);
        p.get("auto_waits").cloned().unwrap_or(Value::Null)
    };
    assert_eq!(q("M-1", "is the schema ready?", None), json!([["M-1", "reply", null]]), "a message ending in ? waits for a reply");
    assert_eq!(q("M-2", "schema is ready", None), json!([["M-2", "reply", null]]), "a plain message waits for a reply too");
    assert_eq!(q("M-4", "fyi, docs done", Some(("ack", None))), json!([["M-4", "ack", null]]), "an explicit wait ack keeps the ack wait");
    assert!(q("M-3", "re M-1 yes, it is ready?", None).is_null(), "a reply queues no wait");
}

/// tests/ps_inline_program_test.py
#[test]
fn ps_inline_program() {
    let bad = ps_quote_problem(r#"python -c "import subprocess; print(\"Unity.exe\")""#);
    assert!(bad.as_deref().map_or(false, |b| b.contains("@NEW_FILE /tools/")), "an inline python program with an escaped quote is refused: {bad:?}");
    assert!(ps_quote_problem(r#"node -e "console.log(\"x\")""#).is_some(), "node -e the same");
    assert!(ps_quote_problem(r#"python -c "print('ok')""#).is_none(), "an inline program with single quotes inside runs");
    assert!(ps_quote_problem(r#"git log --format="%h \"%s\"""#).is_none(), "a plain command with an escaped quote elsewhere runs");
    assert!(ps_quote_problem(r#"ssh pi "echo \$HOME""#).is_some(), "the bash-style $ escape is still refused");
}

/// tests/run_write_guard_test.py (the in-run refusal itself is covered by the program suites)
#[test]
fn run_write_guard() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let cases: &[(&str, &[&str])] = &[
        (r#"python -c "open('Assets/A.cs','w').write(x)""#, &["Assets/A.cs"]),
        (r#"python -c "from pathlib import Path; Path('src/x.py').write_text('a')""#, &["src/x.py"]),
        ("Set-Content -Path Assets/B.cs -Value $x", &["Assets/B.cs"]),
        ("echo hi > src/c.ts", &["src/c.ts"]),
        ("sed -i 's/a/b/' src/d.go", &["src/d.go"]),
        ("cat a.py | tee b.py", &["b.py"]),
        ("python3 tests/run_all.py harness.py > /tmp/x.txt 2>&1", &[]),
        ("git show HEAD:harness.py > /tmp/h_old.py", &[]),
        ("python3 tests/x_test.py harness.py", &[]),
        ("cargo test 2>&1 | grep -E 'a|b' | head", &[]),
        (r#"python -c "print(open('src/a.py').read())""#, &[]),
        ("dotnet build > $env:TEMP/build.cs", &[]),
    ];
    for (cmd, want) in cases {
        assert_eq!(run_source_writes(cmd), want.iter().map(|s| s.to_string()).collect::<Vec<_>>(), "{cmd}");
    }
    PAYLOAD_WARNINGS.lock().unwrap().clear();
    let txt = decode_payload("a \u{1ea1} b <<U+12>> c".as_bytes());
    assert!(txt.contains("a \u{1ea1} b"), "a valid code is decoded: {txt}");
    assert!(PAYLOAD_WARNINGS.lock().unwrap().iter().any(|x| x.contains("<<U+12>>")), "an undecoded code is named");
    PAYLOAD_WARNINGS.lock().unwrap().clear();
    decode_payload(b"bad \xff byte");
    assert!(PAYLOAD_WARNINGS.lock().unwrap().iter().any(|x| x.contains("not UTF-8")), "bytes that are not UTF-8 are named");
}

/// tests/code_exits_hidden_test.py
#[test]
fn code_exits_hidden() {
    let text = rules_text();
    let footer = ["UNSETTLED CLASH", "DEADLOCK", "INHERITED", "DELEGATED", "LENT", "BORROWING", "[BRAKED]", "ADVISOR"];
    let cases = l1_cases(Some(&text));
    let sigs = case_signals(Some(&text));
    let sig = |n: &str| sigs.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone()).unwrap_or_default();
    let mut words: Vec<String> = cases.iter().map(|c| c.2.clone()).collect();
    let sk = layer_core_case_skill(Some(&text)).expect("the layered case skill");
    for r in sk["rules"].as_array().cloned().unwrap_or_default() {
        let mut lys = r["layers"].as_array().cloned().unwrap_or_default();
        lys.push(r.clone());
        for ly in lys {
            for e in ly["exits"].as_array().cloned().unwrap_or_default() {
                if let Some(w) = e["when"]["words"].as_str() {
                    words.push(w.to_string());
                }
            }
        }
    }
    let bad: Vec<&String> = words.iter().filter(|w| footer.iter().any(|x| w.contains(x))).collect();
    assert!(bad.is_empty(), "no case offers a footer state the harness computes as words to report: {bad:?}");
    let adv = cases.iter().find(|c| c.0 == "coordination-advisor");
    assert!(adv.map_or(false, |a| a.2.is_empty()) && sig("coordination-advisor").contains(&"is-advisor".to_string()), "a case that only signals open is parsed, with no words: {adv:?}");
    assert!(sig("coordination").contains(&"braked".to_string()), "the coordination case opens on a brake too");
    assert!(!case_index(&cases).contains("coordination-advisor"), "a signal-only case is offered nowhere");
    let cat = rule_catalog(Some(&text));
    let gone: Vec<&str> = ["R-paste-mode", "R-docker-restart"].into_iter().filter(|k| cat.iter().any(|(n, _)| n == k)).collect();
    assert!(gone.is_empty(), "rules about what the harness sees itself are no longer the chat's to expand: {gone:?}");
    let src = include_str!("r4/signals.rs");
    let missing: Vec<&String> = sigs.iter().flat_map(|(_, v)| v.iter()).filter(|s| !src.contains(&format!("signal(t, \"{s}\""))).collect();
    assert!(missing.is_empty(), "every 'opens on' signal exists in the signal table: {missing:?}");
}

/// tests/contract_test.py (its in-process check; the rest runs the program)
#[test]
fn contract() {
    use crate::engine::r2::contracts::contract_pin_outside;
    let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<String>>();
    assert_eq!(contract_pin_outside(&v(&["tests/ui/x.py", "tests/api/y.py", "src/ui/a/**", "src/api/**"]), &v(&["src/ui/**"])), v(&["tests/api/y.py", "src/api/**"]), "a pin outside the territory is outside, the tests twin of a src path is not");
    assert!(contract_pin_outside(&v(&["src/api/**"]), &[]).is_empty(), "an advisor of the whole project may pin anywhere");
}

/// tests/contract_test.py: a delivery contract closes for good once the registry is saved without the session that opened its work.
#[test]
fn contract_purge_on_registry_save() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let ws = std::env::temp_dir().join(format!("contract-purge-{}", std::process::id()));
    std::fs::create_dir_all(&ws).unwrap();
    crate::engine::r4::workspace::enter_workspace(Some(&ws.to_string_lossy()));
    let sp = crate::engine::r2::sessions::sessions_path();
    let (d, _) = crate::engine::r2::advisors::contract_files();
    crate::engine::common::save_json_raw(std::path::Path::new(&d), &serde_json::json!({"C001": {"kind": "delivery", "opener": "root"}, "C002": {"kind": "standing", "opener": "root"}})).unwrap();
    crate::engine::common::save_json(std::path::Path::new(&sp), &serde_json::json!({"other": {}})).unwrap();
    let left = crate::engine::common::load_json(std::path::Path::new(&d), serde_json::json!({}));
    let _ = std::fs::remove_dir_all(&ws);
    assert!(left.get("C001").is_none() && left.get("C002").is_some(), "{left}");
}

/// tests/run_block_banner_test.py (its banner text checks; the end-to-end run is in the suite)
#[test]
fn run_block_banner() {
    use crate::engine::r1::run::_run_banner;
    assert_eq!(_run_banner("python3 -m unittest"), "python3 -m unittest", "short single-line command stays intact");
    let b_long = _run_banner(&format!("python3 -c {}", "x".repeat(150)));
    assert!(b_long.chars().count() == 120 && b_long.ends_with("..."), "long single-line command truncates at 120 chars: {b_long}");
    let b_multi = _run_banner("echo line_one\necho SECRET_SECOND_LINE\necho line_three\n");
    assert_eq!(b_multi, "echo line_one (+2 lines)", "multi-line @RUN_BLOCK banner shows first line + (+2 lines) and omits body");
}

/// tests/manual_chat_host_switch_test.py (its MEMORY_FILES check)
#[test]
fn manual_chat_host_switch() {
    use crate::engine::r1::git::MEMORY_FILES;
    for f in ["tokens.json", "git.json", "contracts.json"] {
        assert!(MEMORY_FILES.contains(&format!(".llm_harness/{f}").as_str()), "MEMORY_FILES includes {f}");
    }
}

/// A fresh harness home for a test (LLM_HARNESS_HOME), as the Python suites set one.
fn fresh_home(tag: &str) -> std::path::PathBuf {
    let h = std::env::temp_dir().join(format!("{tag}-home-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&h);
    std::fs::create_dir_all(&h).unwrap();
    unsafe { std::env::set_var("LLM_HARNESS_HOME", &h) };
    h
}

/// tests/review_recommend_test.py
#[test]
fn review_recommend() {
    use crate::engine::r2::deskreview::{desk_review_hint, parse_recommend, review_recommendation, save_recommendation, DESK_REC};
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_home("recommend");
    assert_eq!(parse_recommend("--recommend c | feature work; do not push yet"), Some(("c".into(), "feature work; do not push yet".into())), "a key and its reason are parsed");
    assert_eq!(parse_recommend("--recommend K"), Some(("k".into(), String::new())), "a reason is optional");
    assert!(parse_recommend("--recommend r 2 | x").is_none() && parse_recommend("--recommend").is_none(), "a key the review does not take is refused");
    save_recommendation("proj", "trust/s-1", "c", "keep it on the feature branch", "s", "");
    let rec = review_recommendation("proj", "trust/s-1");
    assert!(rec.as_ref().map_or(false, |r| r["key"] == "c" && r["why"] == "keep it on the feature branch"), "the recommendation shows for its own checkpoint: {rec:?}");
    assert!(review_recommendation("proj", "trust/s-2").is_none(), "a later checkpoint does not inherit it");
    assert!(review_recommendation("other", "trust/s-1").is_none(), "another project does not see it");
    let item = serde_json::json!({"id": "9-rev", "argv": ["--trust", "review"]});
    assert_eq!(desk_review_hint(&item), "k, c, p or d answers it here, y opens the whole review", "with no recommendation the bar names only the keys");
    DESK_REC.lock().unwrap().insert("9-rev".into(), Some(("c".into(), "keep it on the branch".into())));
    assert!(desk_review_hint(&item).ends_with("| THE CHAT RECOMMENDS c"), "the bar names the recommended key");
    DESK_REC.lock().unwrap().remove("9-rev");
    let _ = std::fs::remove_dir_all(home);
}

/// tests/review_recommend_stale_test.py: a recommendation belongs to the commits the chat had made when it gave it.
#[test]
fn review_recommend_stale() {
    use crate::engine::r2::deskreview::{desk_recommend, review_recommendation};
    use crate::engine::r3::trustbits::{trust_key, trust_path};
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = fresh_home("rec-stale");
    let ws = std::env::temp_dir().join(format!("rec-stale-ws-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();
    let git = |a: &[&str]| {
        let o = std::process::Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(a).current_dir(&ws).output().unwrap();
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["commit", "-q", "--allow-empty", "-m", "init"]);
    let base = git(&["rev-parse", "HEAD"]);
    git(&["checkout", "-q", "-b", "trust/x-1"]);
    crate::engine::r4::workspace::enter_workspace(Some(&ws.to_string_lossy()));
    let key = trust_key();
    let tp = trust_path();
    std::fs::create_dir_all(std::path::Path::new(&tp).parent().unwrap()).unwrap();
    std::fs::write(&tp, serde_json::json!({key.clone(): {"checkpoint": {"branch": "trust/x-1", "base_branch": "main", "base_sha": base, "since": 0}}}).to_string()).unwrap();
    let p = serde_json::json!({"session": "s"});
    assert!(!desk_recommend(&p, "--recommend p | old words") && review_recommendation(&key, "trust/x-1").is_none(), "a recommendation on a checkpoint with no commit yet is refused");
    git(&["commit", "-q", "--allow-empty", "-m", "work 1"]);
    assert!(desk_recommend(&p, "--recommend k | for work 1") && review_recommendation(&key, "trust/x-1").map_or(false, |r| r["why"] == "for work 1"), "one given after a commit is saved and shown");
    git(&["commit", "-q", "--allow-empty", "-m", "work 2"]);
    assert!(review_recommendation(&key, "trust/x-1").is_none(), "a later commit hides it, since it never saw that work");
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(home);
}

/// tests/redo_markers_test.py: the saved script is run 7 of a throwaway workspace.
#[test]
fn redo_markers() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let ws = std::env::temp_dir().join(format!("redo-markers-{}", std::process::id()));
    std::fs::create_dir_all(&ws).unwrap();
    crate::engine::r4::workspace::enter_workspace(Some(&ws.to_string_lossy()));
    let runs = crate::engine::r2::state::runs_dir();
    std::fs::create_dir_all(&runs).unwrap();
    let saved = "@FILE /a.py\n@HUNK f | x\n=== OLD ===\n    a = 1\n=== NEW ===\n    a = 2\n=== END ===\n@RUN python3 a.py";
    std::fs::write(std::path::Path::new(&runs).join("000007_x.json"), serde_json::json!({"payload": saved}).to_string()).unwrap();
    let redo = |corr: &[&str]| expand_redo(&format!("@REDO 7\n{}", corr.join("\n")));
    let (txt, err) = redo(&["--- [OLD TEXT] ---", "    a = 2", "+++ [NEW TEXT] +++", "    a = 3", "=== [END TEXT] ==="]);
    assert!(err.is_none() && txt.contains("    a = 3") && !txt.contains("    a = 2"), "the documented markers correct the saved script: {txt} {err:?}");
    let (txt, err) = redo(&["--- [OLD TEXT] ---", "    a = 2", "+++ [NEW TEXT] +++", "    a = 3", "=== [END REDO] ==="]);
    assert!(err.is_none() && txt.contains("    a = 3"), "a guessed '=== [END REDO] ===' closes a correction too: {txt} {err:?}");
    let (txt, err) = redo(&["--- [OLD TEXT] ---", "    a = 1", "=== NEW ===", "    a = 2", "=== END ===", "+++ [NEW TEXT] +++", "    a = 5", "=== NEW ===", "    a = 2", "=== END ===", "=== [END TEXT] ==="]);
    assert!(err.is_none() && txt.contains("    a = 5") && txt.matches("=== END ===").count() == 1, "a hunk's own markers inside the corrected text stay text: {txt} {err:?}");
    let (_, err) = redo(&["--- [OLD TEXT] ---", "    a = 2", "=== NEW ===", "    a = 3", "=== END ==="]);
    assert!(err.as_deref().map_or(false, |e| e.contains("=== [END TEXT] ===") && e.contains("the new text")), "a correction with no NEW TEXT marker is refused with the whole shape: {err:?}");
    let (txt, err) = redo(&["@DROP @FILE /a.py"]);
    assert!(err.is_none() && !txt.contains("@FILE /a.py") && !txt.contains("a = 1") && txt.contains("@RUN python3 a.py"), "@DROP @FILE drops that file block and its hunks while keeping trailing @RUN: {txt} {err:?}");
    let (txt, err) = redo(&["@DROP @RUN python3"]);
    assert!(err.is_none() && txt.contains("@FILE /a.py") && !txt.contains("@RUN python3 a.py"), "@DROP @RUN drops matching @RUN line: {txt} {err:?}");
    let (_, err) = redo(&["@DROP @FILE /nope.py"]);
    assert!(err.as_deref().map_or(false, |e| e.contains("matched no @FILE block")), "unmatched @DROP @FILE returns an error: {err:?}");
    let _ = std::fs::remove_dir_all(&ws);
}
