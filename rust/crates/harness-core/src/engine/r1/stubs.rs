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

// Comment: harness.py L22278 (r4); -> (who, text, own)
pub fn note_audience(_arg: &str) -> (serde_json::Value, String, bool) {
    unimplemented!("PORT-STUB r4 note_audience")
}
