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

pub fn session_tree_pending_line(session: Option<&str>) -> String { unimplemented!("PORT-STUB r1 session_tree_pending_line") }
pub fn footer_lean() -> bool { unimplemented!("PORT-STUB r1 footer_lean") }

pub fn user_runs_path() -> String { unimplemented!("PORT-STUB r1 user_runs_path") }
pub fn user_messages_path() -> String { unimplemented!("PORT-STUB r1 user_messages_path") }

pub fn footer_rule(rid: &str, signals: &[&str], render: fn(&str) -> serde_json::Value) { unimplemented!("PORT-STUB r1 footer_rule") }
pub fn ctx(kind: &str, item: &str, status: &str, reason: &str) { unimplemented!("PORT-STUB r1 ctx") }

// r3
pub fn _format_wait_requirements(w: &serde_json::Value) -> String { unimplemented!("PORT-STUB r3 _format_wait_requirements") }
pub fn gloss_due(key: &str) -> bool { unimplemented!("PORT-STUB r3 gloss_due") }
pub fn session_is_watch_advisor(rec: &serde_json::Value) -> bool { unimplemented!("PORT-STUB r3 session_is_watch_advisor") }
pub fn session_roles(rec: &serde_json::Value, reg: Option<&serde_json::Value>, name: Option<&str>) -> Vec<String> { unimplemented!("PORT-STUB r3 session_roles") }
pub fn session_has_advisor(rec: &serde_json::Value, reg: Option<&serde_json::Value>, name: Option<&str>) -> bool { unimplemented!("PORT-STUB r3 session_has_advisor") }
pub fn _wait_status(w: &serde_json::Value, me: &str) -> (bool, String) { unimplemented!("PORT-STUB r3 _wait_status") }
pub fn session_owns_advisor_scope(rec: &serde_json::Value, reg: Option<&serde_json::Value>, name: Option<&str>) -> bool { unimplemented!("PORT-STUB r3 session_owns_advisor_scope") }
pub fn messages_path() -> String { unimplemented!("PORT-STUB r3 messages_path") }
pub fn _new_replies_since(me: &str, senders: &[String], since_ts: f64, mid: Option<&str>) -> Vec<serde_json::Value> { unimplemented!("PORT-STUB r3 _new_replies_since") }
pub fn load_state() -> serde_json::Value { unimplemented!("PORT-STUB r3 load_state") }
pub fn trust_path() -> String { unimplemented!("PORT-STUB r3 trust_path") }
pub fn trust_key() -> String { unimplemented!("PORT-STUB r3 trust_key") }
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

pub fn enter_workspace(path: Option<String>) -> String { unimplemented!("PORT-STUB r4 enter_workspace") }
pub fn arg_value(name: &str) -> Option<String> { unimplemented!("PORT-STUB r4 arg_value") }
pub fn session_unfinished(n: &str, r: &serde_json::Value, t: &serde_json::Value, changes: bool) -> (Vec<String>, Vec<String>) { unimplemented!("PORT-STUB r4 session_unfinished") }
pub fn continue_in(r: &serde_json::Value) -> String { unimplemented!("PORT-STUB r4 continue_in") }

// r1 (more)
pub const ACTIVE_S: f64 = 15.0 * 60.0;
pub fn read_text(path: &str) -> std::io::Result<String> { unimplemented!("PORT-STUB r1 read_text") }
pub static GOAL_PATH: LazyLock<Mutex<String>> = LazyLock::new(|| unimplemented!("PORT-STUB r1 GOAL_PATH"));

// r3 (more)
pub fn evidence_text(e: &serde_json::Value) -> String { unimplemented!("PORT-STUB r3 evidence_text") }
pub static GLOSSARY: LazyLock<serde_json::Value> = LazyLock::new(|| unimplemented!("PORT-STUB r3 GLOSSARY"));
pub fn session_role(rec: &serde_json::Value) -> String { unimplemented!("PORT-STUB r3 session_role") }

// r2 pending (desk, harness.py 9841-12263)
pub fn desk_chat_state(name: &str) -> Option<(String, f64)> { unimplemented!("PORT-STUB r2 desk_chat_state") }
pub fn desk_pending(name: &str) -> Vec<serde_json::Value> { unimplemented!("PORT-STUB r2 desk_pending") }
pub fn desk_available() -> bool { unimplemented!("PORT-STUB r2 desk_available") }
pub const DESK_TURN_QUIET_S: f64 = 180.0;

// r2 pending
pub fn footer_rules_print(rids: &[&str]) { unimplemented!("PORT-STUB r1 footer_rules_print") }
pub fn agent_turn_path() -> String { unimplemented!("PORT-STUB r4 agent_turn_path") }
pub fn scope_overlap(paths_a: &[String], paths_b: &[String]) -> bool { unimplemented!("PORT-STUB r2 scope_overlap") }
pub fn swarm_path() -> String { unimplemented!("PORT-STUB r2 swarm_path") }
pub fn literal_base(pattern: &str) -> String { unimplemented!("PORT-STUB r2 literal_base") }
pub fn scope_item(item: &str) -> (String, String, Option<i64>) { unimplemented!("PORT-STUB r2 scope_item") }
pub fn desk_dir() -> String { unimplemented!("PORT-STUB r2 desk_dir") }
pub fn desk_name(session: &str) -> String { unimplemented!("PORT-STUB r2 desk_name") }
