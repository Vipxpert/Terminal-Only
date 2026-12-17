// /llm_harness/rust/crates/harness-cli/src/main.rs
//! `llm_harness` native CLI front-end (Strangler Fig M0/M1).
//!
//! Handles ported CLI commands natively (`--version`, `--help`, `--merge-tokens`,
//! `--parse-check`) and transparently delegates unported flags and stdin scripts
//! to `harness.py` while M1-M4 modules are migrated incrementally.

mod native;

use harness_core::script::parse_script;
use harness_core::state::merge_tokens_text;
use harness_core::VERSION;
use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

fn locate_python_harness() -> Option<PathBuf> {
    if let Ok(p) = env::var("LLM_HARNESS_PY") {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    if let Ok(exe) = env::current_exe() {
        for ancestor in exe.ancestors().skip(1) {
            let candidate = ancestor.join("harness.py");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let cwd_cand = Path::new("harness.py");
    if cwd_cand.is_file() {
        return Some(cwd_cand.to_path_buf());
    }
    let home = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE"));
    if let Some(h) = home {
        let installed = PathBuf::from(h).join(".llm_harness").join("harness.py");
        if installed.is_file() {
            return Some(installed);
        }
    }
    None
}

fn delegate_to_python(args: &[String]) -> ExitCode {
    let Some(harness_py) = locate_python_harness() else {
        eprintln!(
            "llm_harness: unported command requires harness.py fallback, but harness.py was not found (set LLM_HARNESS_PY)"
        );
        return ExitCode::from(2);
    };
    let mut stdin_buf = Vec::new();
    let _ = io::stdin().read_to_end(&mut stdin_buf);

    let py_bins: &[&str] = if cfg!(windows) {
        &["python", "python3"]
    } else {
        &["python3", "python"]
    };
    for py in py_bins {
        let child = Command::new(py)
            .arg(&harness_py)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .spawn();
        if let Ok(mut child) = child {
            if let Some(mut sin) = child.stdin.take() {
                let _ = sin.write_all(&stdin_buf);
            }
            if let Ok(status) = child.wait() {
                return ExitCode::from(status.code().unwrap_or(1) as u8);
            }
        }
    }
    eprintln!("llm_harness: could not launch python3/python for fallback to {}", harness_py.display());
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();

    if args.iter().any(|a| a == "--version") {
        println!("llm_harness v{VERSION}");
        return ExitCode::SUCCESS;
    }

    if args.len() == 1 && (args[0] == "--help" || args[0] == "-h") {
        println!("llm_harness v{VERSION} (Rust Strangler Fig CLI, M0/M1)");
        println!("Native commands:");
        println!("  --version                          Print harness version");
        println!("  --merge-tokens <base> <ours> <theirs>  3-way merge tokens.json to stdout");
        println!("  --parse-check                      Parse a @SCRIPT payload on stdin and report summary");
        println!("  --native                           Execute read/edit @SCRIPT payload natively in Rust");
        println!("All other flags and stdin @SCRIPT runs delegate transparently to harness.py.");
        return ExitCode::SUCCESS;
    }

    if args.len() == 1 && args[0] == "--native" {
        let mut buf = String::new();
        if let Err(e) = io::stdin().read_to_string(&mut buf) {
            eprintln!("llm_harness: stdin read error: {e}");
            return ExitCode::from(1);
        }
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        match native::execute_native(&buf, &cwd) {
            Ok(out) => {
                print!("{out}");
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("NATIVE ERROR: {e}");
                return ExitCode::from(1);
            }
        }
    }

    if args.first().map(|s| s.as_str()) == Some("--merge-tokens") {
        if args.len() != 4 {
            eprintln!("usage: llm_harness --merge-tokens <base> <ours> <theirs>");
            return ExitCode::from(2);
        }
        let read_opt = |p: &str| fs::read_to_string(p).unwrap_or_default();
        match merge_tokens_text(&read_opt(&args[1]), &read_opt(&args[2]), &read_opt(&args[3])) {
            Ok(merged) => {
                println!("{merged}");
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("llm_harness: --merge-tokens failed: {e}");
                return ExitCode::from(1);
            }
        }
    }

    if args.len() == 1 && args[0] == "--parse-check" {
        let mut buf = String::new();
        if let Err(e) = io::stdin().read_to_string(&mut buf) {
            eprintln!("llm_harness: stdin read error: {e}");
            return ExitCode::from(1);
        }
        match parse_script(&buf) {
            Ok(script) => {
                let title = script
                    .header
                    .as_ref()
                    .map(|h| format!("[{}: {}]", h.action_letters, h.title))
                    .unwrap_or_else(|| "(no header)".to_string());
                println!("OK {title} ({} directive(s))", script.directives.len());
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("PARSE ERROR: {e}");
                return ExitCode::from(1);
            }
        }
    }

    delegate_to_python(&args)
}
