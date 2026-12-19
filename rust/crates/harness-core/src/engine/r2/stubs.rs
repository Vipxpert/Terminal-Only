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
pub const DESK_TURN_QUIET_S: f64 = 180.0;

// r2 pending
pub fn footer_rules_print(rids: &[&str]) { unimplemented!("PORT-STUB r1 footer_rules_print") }
pub fn agent_turn_path() -> String { unimplemented!("PORT-STUB r4 agent_turn_path") }
pub fn no_real_tabs() -> bool { unimplemented!("PORT-STUB r2 no_real_tabs") }

// r4 (swarm)
pub fn trust_for(session: &str) -> serde_json::Value { unimplemented!("PORT-STUB r4 trust_for") }
pub static CONFORMANCE_HOSTS: LazyLock<std::collections::BTreeMap<String, Vec<String>>> = LazyLock::new(|| unimplemented!("PORT-STUB r4 CONFORMANCE_HOSTS"));
pub static CODEX_LEAN: LazyLock<Vec<String>> = LazyLock::new(|| unimplemented!("PORT-STUB r4 CODEX_LEAN"));
pub fn codex_mcp_ids() -> Vec<String> { unimplemented!("PORT-STUB r4 codex_mcp_ids") }

// r1 / r4 (guard)
pub static GIT_DIR: LazyLock<Mutex<String>> = LazyLock::new(|| unimplemented!("PORT-STUB r1 GIT_DIR"));
pub fn upstream_status() -> Option<serde_json::Value> { unimplemented!("PORT-STUB r1 upstream_status") }
pub fn foot_memo(key: &str, f: fn() -> serde_json::Value) -> serde_json::Value { unimplemented!("PORT-STUB r1 foot_memo") }
pub fn recent_harness_writes(since: f64) -> std::collections::HashMap<String, std::collections::HashSet<String>> { unimplemented!("PORT-STUB r1 recent_harness_writes") }
pub fn sha_of(rel: &str) -> Option<String> { unimplemented!("PORT-STUB r1 sha_of") }
pub fn trust_guarded(path: &str) -> bool { unimplemented!("PORT-STUB r4 trust_guarded") }
pub static HISTORY_DIR: LazyLock<Mutex<String>> = LazyLock::new(|| unimplemented!("PORT-STUB r1 HISTORY_DIR"));
pub fn mark_messages_delivered(me: &str, ids: &[String]) { unimplemented!("PORT-STUB r3 mark_messages_delivered") }
pub fn return_loan(reg: &mut serde_json::Value, holder: &str, owner: &str, result: &str, force: bool) { unimplemented!("PORT-STUB r3 return_loan") }
pub fn harness_call(shell: &str) -> String { unimplemented!("PORT-STUB r4 harness_call") }
pub fn peer_messages_path() -> String { unimplemented!("PORT-STUB r3 peer_messages_path") }
pub fn peers_path() -> String { unimplemented!("PORT-STUB r3 peers_path") }
pub fn _norm_ws(path: &str) -> String { unimplemented!("PORT-STUB r3 _norm_ws") }
pub fn mark_peer_message_delivered(ids: &[String]) { unimplemented!("PORT-STUB r3 mark_peer_message_delivered") }
pub fn _peer_alias_for_ws(peers_doc: &serde_json::Value, ws_norm: &str, fallback: &str) -> String { unimplemented!("PORT-STUB r3 _peer_alias_for_ws") }

// r1 / r3 (scope change)
pub static CURRENT_SCRIPT: LazyLock<Mutex<Option<String>>> = LazyLock::new(|| unimplemented!("PORT-STUB r1 CURRENT_SCRIPT"));
pub static FAIL_KINDS: LazyLock<Mutex<std::collections::BTreeSet<String>>> = LazyLock::new(|| unimplemented!("PORT-STUB r1 FAIL_KINDS"));
pub fn swarm_close(reg: &mut serde_json::Value, me: &str, name: &str, discard: bool) { unimplemented!("PORT-STUB r3 swarm_close") }
pub fn release_unfinished(reg: &mut serde_json::Value, me: &str) { unimplemented!("PORT-STUB r3 release_unfinished") }
pub fn session_write_limit(rec: &serde_json::Value, reg: Option<&serde_json::Value>, name: Option<&str>) -> Option<Vec<String>> { unimplemented!("PORT-STUB r3 session_write_limit") }
pub fn outside_paths(paths: &[String], allowed: Option<&[String]>) -> Vec<String> { unimplemented!("PORT-STUB r3 outside_paths") }
// Comment (decision): readme-intro PM-030: harness.py swaps sys.stdout at run time (OutputTee, redirect_stdout), so ported code prints only through print / write_out and captures with push_capture / pop_capture; these stand-ins work (stdout, or the innermost capture) until engine::common's land at merge
thread_local! {
    static CAPTURES: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}
pub fn write_out(text: &str) {
    let taken = CAPTURES.with(|c| match c.borrow_mut().last_mut() {
        Some(top) => {
            top.push_str(text);
            true
        }
        None => false,
    });
    if !taken {
        use std::io::Write;
        let mut o = std::io::stdout();
        let _ = o.write_all(text.as_bytes());
        let _ = o.flush();
    }
}
pub fn print(text: &str) {
    write_out(&format!("{text}\n"));
}
pub fn push_capture() {
    CAPTURES.with(|c| c.borrow_mut().push(String::new()));
}
pub fn pop_capture() -> String {
    CAPTURES.with(|c| c.borrow_mut().pop().unwrap_or_default())
}
pub fn ask_key(prompt: &str, keys: &str, aliases: &[(&str, &str)]) -> Option<String> { unimplemented!("PORT-STUB r4 ask_key") }
pub fn desk_script_rows(script: &str) -> Vec<String> { unimplemented!("PORT-STUB r2 desk_script_rows") }
pub fn desk_run_output(item: &serde_json::Value) -> Vec<String> { unimplemented!("PORT-STUB r2 desk_run_output") }
pub fn desk_find_window(session: &str) -> (i64, bool) { unimplemented!("PORT-STUB r2 desk_find_window") }
pub fn desk_title_names(title: &str, session: &str) -> bool { unimplemented!("PORT-STUB r2 desk_title_names") }
pub fn desk_exit_log(session: &str, why: &str) { unimplemented!("PORT-STUB r2 desk_exit_log") }
pub fn desk_act(item: &serde_json::Value, key: &str, stdout_piped: bool, choice: Option<&str>, progress: Option<&mut dyn FnMut(&str)>) -> String { unimplemented!("PORT-STUB r2 desk_act") }
pub fn desk_ensure_user_run(item: &serde_json::Value, ws: &str, captured: &[String], label: &str) { unimplemented!("PORT-STUB r2 desk_ensure_user_run") }
pub fn desk_code_stamp() -> serde_json::Value { unimplemented!("PORT-STUB r2 desk_code_stamp") }
pub fn desk_run_recorded(item: &serde_json::Value) -> bool { unimplemented!("PORT-STUB r2 desk_run_recorded") }
pub fn desk_window_group(ws: &str) -> String { unimplemented!("PORT-STUB r2 desk_window_group") }
pub fn desk_join_mode() -> String { unimplemented!("PORT-STUB r2 desk_join_mode") }
pub fn desk_other_tab_alive(session: &str) -> bool { unimplemented!("PORT-STUB r2 desk_other_tab_alive") }

// r1 / r4 (desk proxy)
pub static TRUSTED: LazyLock<Mutex<serde_json::Value>> = LazyLock::new(|| unimplemented!("PORT-STUB r4 TRUSTED (set through globals())"));
pub fn sandbox_args(sb: &serde_json::Value, cmd: &str, timeout: i64) -> (Option<Vec<String>>, String) { unimplemented!("PORT-STUB r4 sandbox_args") }
pub fn dependency_command(cmd: &str) -> bool { unimplemented!("PORT-STUB r4 dependency_command") }
pub fn sandbox_network(sb: &serde_json::Value, on: bool) -> (bool, String) { unimplemented!("PORT-STUB r4 sandbox_network") }
pub static MEMORY_FILES: LazyLock<std::collections::HashMap<String, String>> = LazyLock::new(|| unimplemented!("PORT-STUB r1 MEMORY_FILES"));
pub fn safe_rel(p: &str, allow_root: bool) -> Option<String> { unimplemented!("PORT-STUB r1 safe_rel") }

// r1 (scope helpers)
pub fn decode_bytes(raw: &[u8]) -> (String, serde_json::Value) { unimplemented!("PORT-STUB r1 decode_bytes") }
pub fn read_bytes(rel: &str) -> Vec<u8> { unimplemented!("PORT-STUB r1 read_bytes") }
pub fn resolve_scope(rel: &str, lines: &[String], scope: &str) -> (usize, usize, Option<String>) { unimplemented!("PORT-STUB r1 resolve_scope") }
pub fn git_blockers() -> Vec<String> { unimplemented!("PORT-STUB r1 git_blockers") }
pub fn repo_files(base: &str) -> Vec<String> { unimplemented!("PORT-STUB r1 repo_files") }
pub fn within_depth(rel: &str, base: &str, depth: Option<i64>) -> bool { unimplemented!("PORT-STUB r1 within_depth") }
pub fn print_context_ledger() { unimplemented!("PORT-STUB r1 print_context_ledger") }
pub static _FOOTER_GIT: LazyLock<Mutex<Option<serde_json::Value>>> = LazyLock::new(|| unimplemented!("PORT-STUB r1 _FOOTER_GIT"));

// r3 / r4 (footer)
pub fn print_wait_tail() { unimplemented!("PORT-STUB r3 print_wait_tail") }
pub fn print_auto_line(state: &serde_json::Value) { unimplemented!("PORT-STUB r3 print_auto_line") }
pub fn glossary_commit() { unimplemented!("PORT-STUB r3 glossary_commit") }
pub fn print_footer_body(state: &serde_json::Value) -> serde_json::Value { unimplemented!("PORT-STUB r4 print_footer_body") }
pub fn cases_auto_open(state: &serde_json::Value) { unimplemented!("PORT-STUB r4 cases_auto_open") }
pub fn ago_text(ts: f64) -> String { unimplemented!("PORT-STUB r4 ago_text") }
