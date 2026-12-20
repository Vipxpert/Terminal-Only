// /llm_harness.swarm-readme-intro-integrate/rust/crates/harness-core/src/engine/suite_ports.rs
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
static SERIAL: Mutex<()> = Mutex::new(());

fn rules_text() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../workflow_commands.txt")).expect("workflow_commands.txt beside the repository root")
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
    let _ = std::fs::remove_dir_all(&ws);
}
