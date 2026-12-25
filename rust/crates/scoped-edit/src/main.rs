// /llm_harness/rust/crates/scoped-edit/src/main.rs
//! CLI entry point for the standalone `scoped-edit` JSON stdio bridge.
//!
//! Usage:
//!   scoped-edit --stream   # read one JSON request per line, write one JSON response per line
//!   scoped-edit            # read one JSON request from stdin, write one JSON response to stdout

use std::io::{self, BufRead, Read, Write};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!(
            "scoped-edit -- stateless scope-aware text-editing engine (JSON stdio bridge)\n\
             Usage:\n\
               scoped-edit --stream   JSONL request/response loop (one JSON object per line)\n\
               scoped-edit            one-shot JSON request from stdin\n\
             Ops: resolve_scope, apply_match, apply_elided, apply_whole_line_hunk,\n\
                  apply_line_edits, apply_text_replace, copy_range, diff_opcodes"
        );
        return;
    }

    if args.iter().any(|a| a == "--stream") {
        let stdin = io::stdin();
        let mut stdout = io::stdout().lock();
        for line in stdin.lock().lines() {
            let Ok(raw) = line else { break };
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let out = scoped_edit::bridge::dispatch_str(trimmed);
            if writeln!(stdout, "{out}").is_err() || stdout.flush().is_err() {
                break;
            }
        }
        return;
    }

    let mut raw = String::new();
    let _ = io::stdin().read_to_string(&mut raw);
    let out = scoped_edit::bridge::dispatch_str(raw.trim());
    println!("{out}");
}
