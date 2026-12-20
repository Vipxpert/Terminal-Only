// /port-r2/rust/crates/harness-core/src/engine/r4b/stubs.rs
// Stand-ins for functions outside what r4b has ported so far. r3's (and through them r2's) stand-ins are shared, since the same worker holds all three; lines marked "r4b pending" are this range's own functions, gone as their section is ported.
#![allow(unused_variables, dead_code)]

pub use crate::engine::r3::stubs::*;
use serde_json::Value;

// r4b pending

// r1 (main's calls; harness.py line of each def)
pub fn decode_payload(raw: &[u8]) -> String { unimplemented!("PORT-STUB r1 decode_payload (235)") }
pub fn parse_payload(txt: &str) -> Value { unimplemented!("PORT-STUB r1 parse_payload (911)") }
pub fn tell_cli() { unimplemented!("PORT-STUB r1 tell_cli (2764)") }
pub fn record_user_run() { unimplemented!("PORT-STUB r1 record_user_run (2782)") }
pub fn start_hang_watch(after: Option<f64>) { unimplemented!("PORT-STUB r1 start_hang_watch (3042)") }
pub fn repaste_choice(rid: &str, session: Option<&str>) -> String { unimplemented!("PORT-STUB r1 repaste_choice (2071)") }
pub fn undo_from(start: i64, session: Option<&str>, state: &mut Value) { unimplemented!("PORT-STUB r1 undo_from (2077)") }
pub fn git_pick_directive(p: &mut Value, pk: &Value) { unimplemented!("PORT-STUB r1 git_pick_directive (3791)") }
pub fn pick_cli() { unimplemented!("PORT-STUB r1 pick_cli (3804)") }
pub fn run_git_ops(ops: &[Value]) -> bool { unimplemented!("PORT-STUB r1 run_git_ops (3946)") }
pub fn run_list(arg: &str, recursive: bool) { unimplemented!("PORT-STUB r1 run_list (4107)") }
pub fn run_xref(arg: &str) { unimplemented!("PORT-STUB r1 run_xref (4145)") }
pub fn run_find(pattern: &str) { unimplemented!("PORT-STUB r1 run_find (4500)") }
pub fn run_grep(arg: &str) { unimplemented!("PORT-STUB r1 run_grep (4530)") }
pub fn run_command(cmd: &str, timeout: Option<f64>, shell: &str, explicit: bool) -> i32 { unimplemented!("PORT-STUB r1 run_command (4641)") }
pub fn apply_campaigns(p: &Value) { unimplemented!("PORT-STUB r1 apply_campaigns (4966)") }
pub fn tree_find_file(rel: &str) -> Option<String> { unimplemented!("PORT-STUB r1 tree_find_file (5060)") }
/// -> (.., .., .., unmatched node lines, error)
pub fn tree_sync_branch(tree_lines: &[String], rel: &str, code_lines: &[String], prune: bool) -> (Value, Value, Value, Vec<String>, Option<String>) { unimplemented!("PORT-STUB r1 tree_sync_branch (5277)") }
pub fn record_verdicts(p: &Value) { unimplemented!("PORT-STUB r1 record_verdicts (6115)") }
pub fn confirm_verdict_cli() { unimplemented!("PORT-STUB r1 confirm_verdict_cli (6183)") }
pub fn list_verdicts(arg: &str) { unimplemented!("PORT-STUB r1 list_verdicts (6231)") }
pub fn run_probe(spec: &str) { unimplemented!("PORT-STUB r1 run_probe (6416)") }
/// RUN_MARKS (harness.py 9): when the run's phases began, for the timing log
pub static RUN_MARKS: std::sync::LazyLock<std::sync::Mutex<serde_json::Map<String, Value>>> = std::sync::LazyLock::new(|| { let mut m = serde_json::Map::new(); m.insert("import".into(), serde_json::json!(crate::engine::common::now())); std::sync::Mutex::new(m) });
/// PAYLOAD_WARNINGS (harness.py 250)
pub static PAYLOAD_WARNINGS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
/// REPO_KINDS (harness.py 2372)
pub const REPO_KINDS: &[&str] = &["branch", "worktree", "tag", "push", "pull", "merge", "account"];
/// CONTEXT_WANTED (harness.py 6030)
pub static CONTEXT_WANTED: std::sync::Mutex<bool> = std::sync::Mutex::new(false);
/// sys.stdout = OutputTee(sys.stdout) unless it is one already (harness.py 6525)
pub fn tee_install() { unimplemented!("PORT-STUB r1 OutputTee") }
/// OutputTee.hold()
pub fn tee_hold() { unimplemented!("PORT-STUB r1 OutputTee.hold") }
/// OutputTee.release() when sys.stdout is the tee
pub fn tee_release() { unimplemented!("PORT-STUB r1 OutputTee.release") }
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
pub fn new_turn_cli() { unimplemented!("PORT-STUB r4 new_turn_cli (20096)") }
pub fn turn_end_cli() { unimplemented!("PORT-STUB r4 turn_end_cli (20173)") }
pub fn context_export_cli() -> i32 { unimplemented!("PORT-STUB r4 context_export_cli (21088)") }
pub fn context_import_cli() -> i32 { unimplemented!("PORT-STUB r4 context_import_cli (21248)") }
pub fn is_install_home(d: &str) -> bool { unimplemented!("PORT-STUB r4 is_install_home (21938)") }
pub fn registered_project(start: &str, session: &str) -> Option<String> { unimplemented!("PORT-STUB r4 registered_project (21944)") }
pub fn inspect_cli() { unimplemented!("PORT-STUB r4 inspect_cli (22015)") }
pub fn role_cli() { unimplemented!("PORT-STUB r4 role_cli (22138)") }
pub fn update_guard_cli() -> i32 { unimplemented!("PORT-STUB r4 update_guard_cli (22172)") }
pub fn execute_note_ops(ops: &[Value]) { unimplemented!("PORT-STUB r4 execute_note_ops (22505)") }
pub fn kb_add(tech: &str, text: &str) { unimplemented!("PORT-STUB r4 kb_add (22968)") }
pub fn skills_cli() -> i32 { unimplemented!("PORT-STUB r4 skills_cli (24004)") }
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
