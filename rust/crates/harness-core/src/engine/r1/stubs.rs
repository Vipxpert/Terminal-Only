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
pub fn scope_around(_rel: &str, _lines: &[String], _a: usize, _b: usize, _lo: usize, _hi: usize) -> Option<(String, usize, usize)> {
    unimplemented!("PORT-STUB r1 scope_around")
}

// Comment: harness.py L7329 (r2)
pub fn run_project_checks(_changed: &[String], _status: &mut super::odict::ODict<String>, _rolled: &mut std::collections::HashSet<String>) {
    unimplemented!("PORT-STUB r2 run_project_checks")
}

// Comment: harness.py L5020, later in r1 itself
pub fn _tree_norm_key(_head: &str) -> String {
    unimplemented!("PORT-STUB r1 _tree_norm_key")
}

// Comment: harness.py L17903 (r3)
pub fn agent_mode() -> bool {
    unimplemented!("PORT-STUB r3 agent_mode")
}

// Comment: harness.py L4927, later in r1 itself; Python returns a dict {line index: path}, kept here in its order
pub fn tree_node_paths(_lines: &[String]) -> Vec<(usize, String)> {
    unimplemented!("PORT-STUB r1 tree_node_paths")
}

// Comment: harness.py L5495, later in r1 itself; only its truthiness is used so far
pub fn tree_file_name(_p: &str, _here: &str) -> bool {
    unimplemented!("PORT-STUB r1 tree_file_name")
}

// Comment: harness.py L16534 (r3); None = no limit
pub fn session_write_limit(_rec: &Value, _reg: &Value, _name: &str) -> Option<Vec<String>> {
    unimplemented!("PORT-STUB r3 session_write_limit")
}

// Comment: harness.py L16570 (r3)
pub fn outside_paths(_paths: &[String], _allowed: &[String]) -> Vec<String> {
    unimplemented!("PORT-STUB r3 outside_paths")
}

// Comment: harness.py L5996, later in r1 itself
pub fn warn_stale_reads(_rel: &str, _text: &str, _raw: &[u8], _edited: &[String]) {
    unimplemented!("PORT-STUB r1 warn_stale_reads")
}

// Comment: harness.py L5071, later in r1 itself; -> (fixed lines, summary, error)
pub fn tree_fix_file(_lines: &[String]) -> (Vec<String>, String, Option<String>) {
    unimplemented!("PORT-STUB r1 tree_fix_file")
}

// Comment: harness.py L5277, later in r1 itself; -> (merged, added, preserved count, unmatched, error)
pub fn tree_sync_branch(_tree_lines: &[String], _rel: &str, _code_lines: &[String], _prune: bool, _descs: Option<&Value>) -> (Vec<String>, Vec<String>, usize, Vec<String>, Option<String>) {
    unimplemented!("PORT-STUB r1 tree_sync_branch")
}

// Comment: harness.py L2642, later in r1 itself; -> (checkpoint record or None, its upstream or None)
pub fn checkpoint_upstream() -> (Option<Value>, Option<String>) {
    unimplemented!("PORT-STUB r1 checkpoint_upstream")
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

// Comment: module global CURRENT_SCRIPT, set while a script runs (not assigned at module level in harness.py)
pub static CURRENT_SCRIPT: Mutex<Option<String>> = Mutex::new(None);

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

// Comment: harness.py L22278 (r4); -> (who, text, own)
pub fn note_audience(_arg: &str) -> (serde_json::Value, String, bool) {
    unimplemented!("PORT-STUB r4 note_audience")
}
