// /port-r1/rust/crates/harness-core/src/engine/r1/stubs.rs
//! Functions and globals of other ranges that r1 calls before they are ported (docs/port-engine.md rule 5); the leader
//! removes these when the ranges merge.

use serde_json::Value;
use std::sync::Mutex;

// Comment: harness.py L6975 (r2)
pub fn sessions_path() -> String {
    unimplemented!("PORT-STUB r2 sessions_path")
}

// Comment: harness.py L8461 (r2)
pub fn session_tree_after_save(_path: &str, _obj: &Value) {
    unimplemented!("PORT-STUB r2 session_tree_after_save")
}

// Comment: module global of r2 (harness.py L8543 CURRENT_SESSION = None), a stand-in until the ranges merge
pub static CURRENT_SESSION: Mutex<Option<String>> = Mutex::new(None);

// Comment: stand-in for the redirectable stdout asked of engine::common (PM-026); Python print(text)
pub fn print(text: &str) {
    println!("{}", text);
}

// Comment: harness.py L4914, later in r1 itself; replaced when that section is ported
pub use super::tree::scope_around;

// Comment: harness.py L7329 (r2)
pub fn run_project_checks(_changed: &[String], _status: &mut super::odict::ODict<String>, _rolled: &mut std::collections::HashSet<String>) {
    unimplemented!("PORT-STUB r2 run_project_checks")
}

// Comment: harness.py L5020, later in r1 itself
pub use super::tree::_tree_norm_key;

// Comment: harness.py L17903 (r3)
pub fn agent_mode() -> bool {
    unimplemented!("PORT-STUB r3 agent_mode")
}

// Comment: harness.py L4927, later in r1 itself; Python returns a dict {line index: path}, kept here in its order
pub use super::tree::tree_node_paths;

// Comment: harness.py L5495, later in r1 itself; only its truthiness is used so far
pub use super::tree::tree_file_name;

// Comment: harness.py L16534 (r3); None = no limit
pub fn session_write_limit(_rec: &Value, _reg: &Value, _name: &str) -> Option<Vec<String>> {
    unimplemented!("PORT-STUB r3 session_write_limit")
}

// Comment: harness.py L16570 (r3)
pub fn outside_paths(_paths: &[String], _allowed: &[String]) -> Vec<String> {
    unimplemented!("PORT-STUB r3 outside_paths")
}

pub use super::refs::warn_stale_reads;

// Comment: harness.py L5071, later in r1 itself; -> (fixed lines, summary, error)
pub use super::tree_sync::tree_fix_file;

// Comment: harness.py L5277, later in r1 itself; -> (merged, added, preserved count, unmatched, error)
pub use super::tree_sync::tree_sync_branch;


// Comment: harness.py solo_foreign_commits (solo mode, near solo_on L16199); -> [{"sha", "who", ...}]
pub fn solo_foreign_commits() -> Vec<Value> {
    unimplemented!("PORT-STUB solo_foreign_commits")
}

// Comment: harness.py solo_state (solo mode, near solo_on L16199)
pub fn solo_state() -> Value {
    unimplemented!("PORT-STUB solo_state")
}

// Comment: harness.py solo_path (solo mode, near solo_on L16199)
pub fn solo_path() -> String {
    unimplemented!("PORT-STUB solo_path")
}

// Comment: harness.py L7544 (r2); None when this run has no session
pub fn foot_session() -> Option<String> {
    unimplemented!("PORT-STUB r2 foot_session")
}

// Comment: harness.py L8602 (r2)
pub fn scope_path_covers(_path: &str, _item: &str) -> bool {
    unimplemented!("PORT-STUB r2 scope_path_covers")
}

// Comment: harness.py L25615 (r4)
pub fn has_merge_rules() -> bool {
    unimplemented!("PORT-STUB r4 has_merge_rules")
}

pub use super::refs::ctx;

// Comment: harness.py L16178 (r3), a plain constant copied so r1 compiles
pub const SOLO_FETCH_EVERY: i64 = 1800;

// Comment: harness.py L16199 (r3)
pub fn solo_on() -> bool {
    unimplemented!("PORT-STUB r3 solo_on")
}

// Comment: harness.py L17925 (r3)
pub fn trust_path() -> String {
    unimplemented!("PORT-STUB r3 trust_path")
}

// Comment: harness.py L17930 (r3)
pub fn trust_key() -> String {
    unimplemented!("PORT-STUB r3 trust_key")
}

// Comment: r3 global GLOSSARY (harness.py L15827), read by key
pub fn glossary(_key: &str) -> String {
    unimplemented!("PORT-STUB r3 GLOSSARY")
}

// Comment: harness.py L15854 (r3)
pub fn gloss_due(_key: &str) -> bool {
    unimplemented!("PORT-STUB r3 gloss_due")
}

// Comment: harness.py L21410 (r4); '' when no signal holds
pub fn layer_brief_reason(_conds: &[&str]) -> String {
    unimplemented!("PORT-STUB r4 layer_brief_reason")
}

// Comment: harness.py L24525 (r4); '' when the install is not held
pub fn install_blocked(_src: &str) -> String {
    unimplemented!("PORT-STUB r4 install_blocked")
}

// Comment: harness.py L24708 (r4)
pub fn home_dir() -> String {
    unimplemented!("PORT-STUB r4 home_dir")
}

// Comment: harness.py L6834 (r2); the lock is held while the returned guard lives
pub fn home_lock() -> Box<dyn std::any::Any> {
    unimplemented!("PORT-STUB r2 home_lock")
}

// Comment: harness.py L21973 (r4); -> the error text, '' on success
pub fn enter_workspace(_path: Option<&str>) -> String {
    unimplemented!("PORT-STUB r4 enter_workspace")
}

// Comment: harness.py L25804 (r4)
pub fn arg_value(_name: &str) -> Option<String> {
    unimplemented!("PORT-STUB r4 arg_value")
}

// Comment: harness.py L22055 (r4)
pub fn set_mode(_mode: &str) {
    unimplemented!("PORT-STUB r4 set_mode")
}

// Comment: harness.py L25535 (r4); Err stands for the OSError/ValueError/KeyError/TypeError its caller catches
pub fn merge_tokens_text(_base: &str, _ours: &str, _theirs: &str) -> Result<String, String> {
    unimplemented!("PORT-STUB r4 merge_tokens_text")
}

// Comment: harness.py L17546 (r3)
pub fn prune_emptied_parents(_paths: &[String]) -> Value {
    unimplemented!("PORT-STUB r3 prune_emptied_parents")
}

// Comment: harness.py L17569 (r3)
pub fn report_pruned(_result: &Value) {
    unimplemented!("PORT-STUB r3 report_pruned")
}

// Comment: harness.py L22833 (r4)
pub fn report_kb_format(_changed: &[String], _pre: &std::collections::HashMap<String, super::checks::PreImage>, _rolled: &std::collections::HashSet<String>) {
    unimplemented!("PORT-STUB r4 report_kb_format")
}

// Comment: harness.py L23005 (r4)
pub fn kb_touch(_rels: &[String]) {
    unimplemented!("PORT-STUB r4 kb_touch")
}

pub use super::refs::CURRENT_SCRIPT;

// Comment: harness.py L6827 (r2); the cross-process lock is held while the returned guard lives
pub fn state_lock() -> Box<dyn std::any::Any> {
    unimplemented!("PORT-STUB r2 state_lock")
}

// Comment: harness.py L7217 (r2)
pub fn chat_link(_name: &str) -> String {
    unimplemented!("PORT-STUB r2 chat_link")
}

// Comment: harness.py L8574 (r2)
pub fn path_in(_path: &str, _pattern: &str) -> bool {
    unimplemented!("PORT-STUB r2 path_in")
}

// Comment: harness.py L8746 (r2); -> (holder, the rest of Python's tuple)
pub fn scope_owner(_path: &str, _me: &str, _op: Option<&str>) -> (Option<String>, Value) {
    unimplemented!("PORT-STUB r2 scope_owner")
}

// Comment: harness.py L15657 (r3)
pub fn content_fingerprint() -> Value {
    unimplemented!("PORT-STUB r3 content_fingerprint")
}

// Comment: harness.py L17213 (r3)
pub fn start_tty_focus(_resume: bool) {
    unimplemented!("PORT-STUB r3 start_tty_focus")
}

// Comment: harness.py L17235 (r3)
pub fn poll_tty_focus() {
    unimplemented!("PORT-STUB r3 poll_tty_focus")
}

// Comment: harness.py L17255 (r3)
pub fn stop_tty_focus(_keep_state: bool) {
    unimplemented!("PORT-STUB r3 stop_tty_focus")
}

// Comment: r3 global TTY_FOCUS (harness.py L17201); r1 reads only TTY_FOCUS["active"]
pub fn tty_focus_active() -> bool {
    unimplemented!("PORT-STUB r3 TTY_FOCUS")
}

// Comment: harness.py L17311 (r3), aliases left at None; -> the key pressed, None when no one is at a terminal
pub fn ask_key(_prompt: &str, _keys: &str) -> Option<String> {
    unimplemented!("PORT-STUB r3 ask_key")
}

// Comment: harness.py L6525 OutputTee.text (r1, until ported); None when stdout is not the tee
pub fn stdout_text() -> Option<String> {
    unimplemented!("PORT-STUB r1 OutputTee.text")
}

// Comment: the RUN_WORKSPACE global, set at run time (Python reads it with globals().get)
pub static RUN_WORKSPACE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

// Comment: harness.py L19835; '' when the host gave no session id
pub fn host_session_id() -> String {
    unimplemented!("PORT-STUB host_session_id")
}

// Comment: harness.py L9816 (r2)
pub fn desk_dir() -> String {
    unimplemented!("PORT-STUB r2 desk_dir")
}

// Comment: harness.py L9825 (r2)
pub fn desk_name(_session: &str) -> String {
    unimplemented!("PORT-STUB r2 desk_name")
}

// Comment: harness.py L10672 (r2); sends a harness command to the chat's desk tab -> whether it ran
pub fn desk_send_cmd(_p: &Value, _args: &str) -> bool {
    unimplemented!("PORT-STUB r2 desk_send_cmd")
}

// Comment: harness.py L7307 (r2); {".ext": "check command"}
pub fn project_checks() -> Value {
    unimplemented!("PORT-STUB r2 project_checks")
}

// Comment: harness.py L7315 (r2); -> (exit code, or "timeout", or None when nothing ran; its output)
pub fn run_check_command(_cmd: &str) -> (Value, String) {
    unimplemented!("PORT-STUB r2 run_check_command")
}

// Comment: harness.py L9256 (r2); '' when the branch fits this session's claim
pub fn session_branch_mismatch(_branch: &str) -> String {
    unimplemented!("PORT-STUB r2 session_branch_mismatch")
}

// Comment: harness.py L18021 (r3); True when it pulled
pub fn trusted_pull(_t: &Value, _mode: &str) -> bool {
    unimplemented!("PORT-STUB r3 trusted_pull")
}

// Comment: harness.py merge_check(ref, as_is=False); True when the merged result passes the project's check
pub fn merge_check(_reference: &str, _as_is: bool) -> bool {
    unimplemented!("PORT-STUB merge_check")
}

// Comment: the TRUSTED global, set at run time when the user trusts this chat
pub fn trusted() -> bool {
    unimplemented!("PORT-STUB TRUSTED")
}

// Comment: the COMMIT_RECOMMEND global, set by @DESK --recommend (harness.py L26075, r4): (P, its arguments)
pub static COMMIT_RECOMMEND: std::sync::Mutex<Option<(Value, String)>> = std::sync::Mutex::new(None);

// Comment: harness.py L15681 (r3); '' when the required check passes
pub fn commit_check_problem(_need: &Value, _paths: &[String], _policy: &Value) -> String {
    unimplemented!("PORT-STUB r3 commit_check_problem")
}

// Comment: harness.py L9298 (r2); the other active sessions with uncommitted changes in rel
pub fn foreign_uncommitted(_rel: &str) -> Vec<String> {
    unimplemented!("PORT-STUB r2 foreign_uncommitted")
}

// Comment: harness.py L17953 (r3); why a commit is refused on the trust checkpoint, None when it is not
pub fn checkpoint_commit_refusal(_session: Option<&str>) -> Option<String> {
    unimplemented!("PORT-STUB r3 checkpoint_commit_refusal")
}

// Comment: harness.py L9949 (r2)
pub fn desk_proxy_ready(_session: Option<&str>) -> bool {
    unimplemented!("PORT-STUB r2 desk_proxy_ready")
}

// Comment: harness.py L9956 (r2); the desk tab's answer, None when it did not answer
pub fn desk_proxy_call(_session: Option<&str>, _payload: Value, _wait_secs: u64) -> Option<Value> {
    unimplemented!("PORT-STUB r2 desk_proxy_call")
}

// Comment: harness.py L10167 (r2)
pub fn desk_queue_review() {
    unimplemented!("PORT-STUB r2 desk_queue_review")
}

// Comment: harness.py L10559 (r2)
pub fn desk_recommend(_p: &Value, _args: &str) {
    unimplemented!("PORT-STUB r2 desk_recommend")
}

// Comment: harness.py L8585 (r2); the fixed folder or file part of a scope pattern, before any wildcard
pub fn literal_base(_pattern: &str) -> String {
    unimplemented!("PORT-STUB r2 literal_base")
}

pub use super::verdicts::verdict_changes;

pub use super::refs::print_call_sites;

pub use super::verdicts::show_verdicts_for;

// Comment: TRUSTED.get("sandbox"): the Docker sandbox a trusted chat's @RUN goes into (TRUSTED is a dict set at run time)
pub fn trusted_sandbox() -> Option<Value> {
    unimplemented!("PORT-STUB TRUSTED sandbox")
}

// Comment: harness.py L10872 (r2); why PowerShell would mangle this command, None when it would not
pub fn ps_quote_problem(_cmd: &str) -> Option<String> {
    unimplemented!("PORT-STUB r2 ps_quote_problem")
}

// Comment: harness.py L10974 (r2); True when the command went to the user's desk tab
pub fn desk_send_run(_cmd: &str) -> bool {
    unimplemented!("PORT-STUB r2 desk_send_run")
}

// Comment: harness.py L11285 / L11293 (r2); the console's CONOUT$ / CONIN$, None when there is none
pub fn run_console_output() -> Option<std::fs::File> {
    unimplemented!("PORT-STUB r2 run_console_output")
}

pub fn run_console_input() -> Option<std::fs::File> {
    unimplemented!("PORT-STUB r2 run_console_input")
}

// Comment: harness.py L18625 (r3); return type guessed, run_command ignores it
pub fn docker_run(_args: &[&str], _timeout: u64) -> (Option<i32>, String, String) {
    unimplemented!("PORT-STUB r3 docker_run")
}

// Comment: harness.py L18763 / L18768 / L18774 (r3)
pub fn dependency_command(_cmd: &str) -> bool {
    unimplemented!("PORT-STUB r3 dependency_command")
}

pub fn sandbox_network(_sb: &Value, _on: bool) -> (bool, String) {
    unimplemented!("PORT-STUB r3 sandbox_network")
}

pub fn sandbox_args(_sb: &Value, _cmd: &str, _timeout: Option<u64>) -> (Option<Vec<String>>, String) {
    unimplemented!("PORT-STUB r3 sandbox_args")
}

// Comment: harness.py L19732 / L19740 (r3)
pub fn unwrap_powershell(_cmd: &str) -> Option<String> {
    unimplemented!("PORT-STUB r3 unwrap_powershell")
}

pub fn agent_run_args(_cmd: &str) -> (Option<Vec<String>>, String) {
    unimplemented!("PORT-STUB r3 agent_run_args")
}

// Comment: harness.py L22624 (r4)
pub fn harness_call(_shell: &str) -> String {
    unimplemented!("PORT-STUB r4 harness_call")
}

// Comment: INSPECT_DIR, set at run time by --inspect (harness.py L21986-22003, r4); '' when not inspecting
pub static INSPECT_DIR: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

// Comment: harness.py L22278 (r4); -> (who, text, own)
pub fn note_audience(_arg: &str) -> (serde_json::Value, String, bool) {
    unimplemented!("PORT-STUB r4 note_audience")
}

// Comment: harness.py L14321 (another range); the attached-folders file (@ATTACH)
pub fn folders_path() -> String {
    unimplemented!("PORT-STUB folders_path")
}

// Comment: harness.py L15703 (another range); the session's latest check as a dict ({cmd, exit, at, num, fp} or {none})
pub fn check_evidence(_session: &str) -> Value {
    unimplemented!("PORT-STUB check_evidence")
}

// Comment: harness.py L15716 (another range); '' when ev is missing
pub fn evidence_text(_ev: Option<&Value>) -> String {
    unimplemented!("PORT-STUB evidence_text")
}

// Comment: harness.py L6634 (r2); seconds a run's output is held
pub fn hold_max_s() -> f64 {
    unimplemented!("PORT-STUB r2 hold_max_s")
}

// Comment: harness.py L6674 (r2)
pub fn spool_path() -> String {
    unimplemented!("PORT-STUB r2 spool_path")
}

// Comment: harness.py L6679 (r2); -> (shown, rest of the spool)
pub fn page_output(_text: &str, _spool: &str, _budget: usize, _force: bool, _part: bool) -> (String, String) {
    unimplemented!("PORT-STUB r2 page_output")
}

// Comment: harness.py L6713 (r2); -> (shown, the cut results or None)
pub fn cut_results(_text: &str, _budget: usize) -> (String, Option<String>) {
    unimplemented!("PORT-STUB r2 cut_results")
}

// Comment: harness.py L6734 (r2); -> (shown, the late standing rules or '')
pub fn split_footer_rules(_text: &str, _budget: usize) -> (String, String) {
    unimplemented!("PORT-STUB r2 split_footer_rules")
}

// Comment: harness.py L9771 (another range); one output line coloured for the desk tab
pub fn paint_line(_line: &str) -> String {
    unimplemented!("PORT-STUB paint_line")
}
