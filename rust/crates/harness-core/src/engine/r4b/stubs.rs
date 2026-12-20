// /port-r2/rust/crates/harness-core/src/engine/r4b/stubs.rs
// Stand-ins for functions outside what r4b has ported so far. r3's (and through them r2's) stand-ins are shared, since the same worker holds all three; lines marked "r4b pending" are this range's own functions, gone as their section is ported.
#![allow(unused_variables, dead_code)]

pub use crate::engine::r3::stubs::*;
use serde_json::Value;

// r4b pending

// r1
pub static CONFIG_PATH: std::sync::LazyLock<std::sync::Mutex<String>> = std::sync::LazyLock::new(|| unimplemented!("PORT-STUB r1 CONFIG_PATH"));
pub static GRAPH_PATH: std::sync::LazyLock<std::sync::Mutex<String>> = std::sync::LazyLock::new(|| unimplemented!("PORT-STUB r1 GRAPH_PATH"));
pub static WORKSPACE_NOTES_PATH: std::sync::LazyLock<std::sync::Mutex<String>> = std::sync::LazyLock::new(|| unimplemented!("PORT-STUB r1 WORKSPACE_NOTES_PATH"));
pub fn run_undo(spec: &str, state: &mut Value) { unimplemented!("PORT-STUB r1 run_undo") }
/// -> (hunk_log, files_log)
pub fn execute_ops(ops: &[Value]) -> (Value, Value) { unimplemented!("PORT-STUB r1 execute_ops") }
pub fn save_history(p: &Value, raw_txt: &str, hunk_log: &Value, files_log: &Value) { unimplemented!("PORT-STUB r1 save_history") }
pub fn git_status_report() { unimplemented!("PORT-STUB r1 git_status_report") }
/// sys.stdout = OutputTee(real) around f, restored after (harness.py 6525)
pub fn with_output_tee(f: &dyn Fn()) { unimplemented!("PORT-STUB r1 OutputTee") }
pub static VERSION: &str = "3.21";
pub fn run_repo_ops(ops: &[Value]) -> bool { unimplemented!("PORT-STUB r1 run_repo_ops") }
/// OutputTee.parts.append(text) when sys.stdout is the tee (harness.py 6525)
pub fn tee_parts_append(text: &str) { unimplemented!("PORT-STUB r1 OutputTee.parts") }
/// OutputTee.text() when sys.stdout is the tee, else None
pub fn tee_text() -> Option<String> { unimplemented!("PORT-STUB r1 OutputTee.text") }
pub static GIT_CARD: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| unimplemented!("PORT-STUB r1 GIT_CARD"));
pub static SENT_BT3: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| unimplemented!("PORT-STUB r1 SENT_BT3"));
pub static SENT_HSEND: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| unimplemented!("PORT-STUB r1 SENT_HSEND"));
pub static DIRECTIVES: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| unimplemented!("PORT-STUB r1 DIRECTIVES"));

// r4 (harness.py 19908-24106)
pub fn note_mark(note: &Value) -> String { unimplemented!("PORT-STUB r4 note_mark") }
pub static NOTE_HEADER_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"^<!-- llm_harness_notes_next_id: (\d+) -->$").unwrap());
pub static NOTE_ENTRY_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"^- \[([NG]\d+)\] (.+)$").unwrap());
pub fn mode_label() -> String { unimplemented!("PORT-STUB r4 mode_label") }
pub fn print_workspace_notes(query: Option<&str>) { unimplemented!("PORT-STUB r4 print_workspace_notes") }
pub fn brief_reason(conds: &[String]) -> String { unimplemented!("PORT-STUB r4 brief_reason") }
pub fn print_kb(words: &str) { unimplemented!("PORT-STUB r4 print_kb") }
pub fn print_playbook(name: &str) { unimplemented!("PORT-STUB r4 print_playbook") }
pub fn sessions_listing() { unimplemented!("PORT-STUB r4 sessions_listing") }
pub fn history_listing(arg: &str) { unimplemented!("PORT-STUB r4 history_listing") }
pub fn print_languages() { unimplemented!("PORT-STUB r4 print_languages") }
