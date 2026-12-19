// /port-r2/rust/crates/harness-core/src/engine/r2/stubs.rs
// Functions and globals of other ranges that r2 calls, until the leader merges the ranges (docs/port-engine.md rule 5).
// Lines marked "r2 pending" are this range's own, not ported yet; they go as their section is ported.
#![allow(dead_code, unused_variables)]

use std::sync::{LazyLock, Mutex};

// r1 constants and globals
pub const OUTPUT_BUDGET: usize = 25000;
pub const HOLD_MAX_S: f64 = 20.0;
pub static HARNESS_DIR: LazyLock<Mutex<String>> = LazyLock::new(|| unimplemented!("PORT-STUB r1 HARNESS_DIR"));
pub static SHARED_DIR: LazyLock<Mutex<String>> = LazyLock::new(|| unimplemented!("PORT-STUB r1 SHARED_DIR"));
pub static STATE_PATH: LazyLock<Mutex<String>> = LazyLock::new(|| unimplemented!("PORT-STUB r1 STATE_PATH"));

pub static MODE: LazyLock<Mutex<String>> = LazyLock::new(|| unimplemented!("PORT-STUB r1 MODE"));
pub static WORKSPACE_NOTES_DIR: LazyLock<Mutex<String>> = LazyLock::new(|| unimplemented!("PORT-STUB r1 WORKSPACE_NOTES_DIR"));
pub static SELF_PATH: LazyLock<String> = LazyLock::new(|| unimplemented!("PORT-STUB r1 SELF_PATH"));
pub fn ask_console(prompt: &str, yes_no: bool) -> Option<String> { unimplemented!("PORT-STUB r1 ask_console") }
pub fn run_git(args: &[&str]) -> (i32, String, String) { unimplemented!("PORT-STUB r1 run_git") }
pub fn git_policy() -> serde_json::Value { unimplemented!("PORT-STUB r1 git_policy") }

// r3
pub fn idle_script(p: &serde_json::Value) -> bool { unimplemented!("PORT-STUB r3 idle_script") }
pub fn agent_mode() -> bool { unimplemented!("PORT-STUB r3 agent_mode") }

// r4
pub fn home_dir() -> String { unimplemented!("PORT-STUB r4 home_dir") }
pub fn host_session_id() -> String { unimplemented!("PORT-STUB r4 host_session_id") }
pub static SESSION_GAP: LazyLock<Mutex<serde_json::Value>> = LazyLock::new(|| unimplemented!("PORT-STUB r4 SESSION_GAP"));
pub static INSPECT_DIR: LazyLock<Mutex<String>> = LazyLock::new(|| unimplemented!("PORT-STUB r4 INSPECT_DIR"));
pub static CLONE_ROLE: LazyLock<Mutex<String>> = LazyLock::new(|| unimplemented!("PORT-STUB r4 CLONE_ROLE"));
pub static TAG_LINES: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| unimplemented!("PORT-STUB r4 TAG_LINES"));
pub fn tags_text(tags: &serde_json::Value) -> String { unimplemented!("PORT-STUB r4 tags_text") }
pub fn session_tags_set(rec: &mut serde_json::Value, words: &serde_json::Value) -> Vec<String> { unimplemented!("PORT-STUB r4 session_tags_set") }

// r2 pending
pub fn flush_session_tree() { unimplemented!("PORT-STUB r2 flush_session_tree") }
