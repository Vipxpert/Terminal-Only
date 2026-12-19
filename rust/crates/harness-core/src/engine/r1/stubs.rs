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
