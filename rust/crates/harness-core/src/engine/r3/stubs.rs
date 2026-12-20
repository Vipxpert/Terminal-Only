// /port-r2/rust/crates/harness-core/src/engine/r3/stubs.rs
// Stand-ins for functions outside what r3 has ported so far. r2's stand-ins are shared (the same worker holds both ranges), so their signatures stay one; lines marked "r3 pending" are this range's own functions, gone as their section is ported.
#![allow(unused_variables, dead_code)]

pub use crate::engine::r2::stubs::*;
use serde_json::Value;
use std::collections::HashMap;

// r3 pending
pub fn host_cli_path(name: &str) -> Option<String> { unimplemented!("PORT-STUB r3 host_cli_path") }
pub fn agy_allow_harness(dirs: &[String]) -> Option<String> { unimplemented!("PORT-STUB r3 agy_allow_harness") }
pub fn sandbox_start(image: &str) -> Option<String> { unimplemented!("PORT-STUB r3 sandbox_start") }
pub fn sandbox_name() -> String { unimplemented!("PORT-STUB r3 sandbox_name") }
pub fn ready_command(args: &str) -> String { unimplemented!("PORT-STUB r3 ready_command") }
pub fn sandbox_stop() { unimplemented!("PORT-STUB r3 sandbox_stop") }
pub fn trust_cli() { unimplemented!("PORT-STUB r3 trust_cli") }

// r1
pub fn git_init(ident: Option<&str>) { unimplemented!("PORT-STUB r1 git_init") }
/// What park_tokens set aside (truthy when something was).
pub fn park_tokens(incoming: &[String]) -> Value { unimplemented!("PORT-STUB r1 park_tokens") }
pub fn unpark_tokens(parked: &Value, moved: bool) -> String { unimplemented!("PORT-STUB r1 unpark_tokens") }
/// Why the repository cannot do `what` now, or ''.
pub fn repo_guard(what: &str, clean: Option<bool>, alone: Option<bool>) -> String { unimplemented!("PORT-STUB r1 repo_guard") }
/// (ahead, behind) for a 'a...b' range.
pub fn count_pair(spec: &str) -> (i64, i64) { unimplemented!("PORT-STUB r1 count_pair") }
pub fn run_git_network(args: &[&str], timeout: Option<f64>, quiet: Option<bool>) -> (i32, String, String) { unimplemented!("PORT-STUB r1 run_git_network") }
pub fn glob_files(pattern: &str) -> Vec<String> { unimplemented!("PORT-STUB r1 glob_files") }
pub fn carry_state(src: &str, with_state: bool) { unimplemented!("PORT-STUB r1 carry_state") }
pub static TXT_OLD: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| unimplemented!("PORT-STUB r1 TXT_OLD"));
pub static TXT_NEW: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| unimplemented!("PORT-STUB r1 TXT_NEW"));
pub static TXT_OLD_MS: std::sync::LazyLock<Vec<String>> = std::sync::LazyLock::new(|| unimplemented!("PORT-STUB r1 TXT_OLD_MS"));
pub static TXT_NEW_MS: std::sync::LazyLock<Vec<String>> = std::sync::LazyLock::new(|| unimplemented!("PORT-STUB r1 TXT_NEW_MS"));
pub static END_MS: std::sync::LazyLock<Vec<String>> = std::sync::LazyLock::new(|| unimplemented!("PORT-STUB r1 END_MS"));
/// {"scheme", "host", ...} of the remote's login, or Null.
pub fn remote_login_info() -> Value { unimplemented!("PORT-STUB r1 remote_login_info") }
/// (signed-in account names, the rest of Python's tuple).
pub fn known_accounts(host: &str) -> (Vec<String>, Value) { unimplemented!("PORT-STUB r1 known_accounts") }
/// Python's sys.stdout.text(): everything this run printed so far (the OutputTee's buffer); '' when the output is not teed.
pub fn stdout_text() -> String { unimplemented!("PORT-STUB r1 sys.stdout.text (OutputTee)") }
pub fn drain_console(fi: Option<i64>) { unimplemented!("PORT-STUB r1 drain_console") }
pub fn verdicts_path() -> String { unimplemented!("PORT-STUB r1 verdicts_path") }
pub static RULES_PATH: std::sync::LazyLock<std::sync::Mutex<String>> = std::sync::LazyLock::new(|| unimplemented!("PORT-STUB r1 RULES_PATH"));
pub static RUN_FAILED: std::sync::Mutex<bool> = std::sync::Mutex::new(false);
/// (rc, upstream ref, stderr), as Python's upstream_ref().
pub fn upstream_ref() -> (i32, String, String) { unimplemented!("PORT-STUB r1 upstream_ref") }
pub fn docker_installed() -> bool { unimplemented!("PORT-STUB r3 docker_installed") }
pub fn docker_run(args: &[&str], timeout: f64) -> (i32, String) { unimplemented!("PORT-STUB r3 docker_run") }

// r4
pub static PUSH_PENDING: std::sync::Mutex<Vec<bool>> = std::sync::Mutex::new(Vec::new());
pub fn push_after_keep() -> bool { unimplemented!("PORT-STUB r4 push_after_keep") }
pub fn install_after_keep() { unimplemented!("PORT-STUB r4 install_after_keep") }
/// Runs a user command function as if its flag and words were on the command line.
pub fn run_cli_as(cli: fn(), flag: &str, words: &[String]) { unimplemented!("PORT-STUB r4 run_cli_as") }
pub fn trust_record() -> Value { unimplemented!("PORT-STUB r4 trust_record") }
/// (the note's text as shown, or None while its condition does not hold; why it fired, or '').
pub fn note_view(note: &Value) -> (Option<String>, String) { unimplemented!("PORT-STUB r4 note_view") }
pub fn note_for(note: &Value, session: Option<&str>) -> bool { unimplemented!("PORT-STUB r4 note_for") }
pub fn machine_notes_path() -> String { unimplemented!("PORT-STUB r4 machine_notes_path") }
pub fn machine_note_for(note: &Value, session: Option<&str>) -> bool { unimplemented!("PORT-STUB r4 machine_note_for") }
/// (notes, next id).
pub fn load_workspace_notes(path: Option<&str>) -> (Vec<Value>, i64) { unimplemented!("PORT-STUB r4 load_workspace_notes") }
pub fn write_workspace_notes(notes: &[Value], next_id: i64, path: Option<&str>) { unimplemented!("PORT-STUB r4 write_workspace_notes") }
/// The knowledge entries, each with "id" and "tech".
pub fn kb_library() -> Vec<Value> { unimplemented!("PORT-STUB r4 kb_library") }
pub fn inspect_registry_path() -> String { unimplemented!("PORT-STUB r4 inspect_registry_path") }
pub fn host_context_trim(host: &str, root: Option<&str>) -> Result<(), String> { unimplemented!("PORT-STUB r4 host_context_trim") }
/// (its git dir, the repository's common git dir), or None outside a worktree checkout.
pub fn gitfile_dirs(root: &str) -> Option<(Option<String>, Option<String>)> { unimplemented!("PORT-STUB r4 gitfile_dirs") }
