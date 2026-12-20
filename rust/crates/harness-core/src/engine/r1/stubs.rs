// /llm_harness/rust/crates/harness-core/src/engine/r1/stubs.rs
//! Functions and globals of other ranges that r1 calls before they are ported (docs/port-engine.md rule 5); the leader
//! removes these when the ranges merge.

use serde_json::Value;
use std::sync::Mutex;

// Comment: harness.py L4914, later in r1 itself; replaced when that section is ported
pub use super::tree::scope_around;

// Comment: harness.py L5020, later in r1 itself
pub use super::tree::_tree_norm_key;

// Comment: harness.py L4927, later in r1 itself; Python returns a dict {line index: path}, kept here in its order
pub use super::tree::tree_node_paths;

// Comment: harness.py L5495, later in r1 itself; only its truthiness is used so far
pub use super::tree::tree_file_name;

pub use super::refs::warn_stale_reads;

// Comment: harness.py L5071, later in r1 itself; -> (fixed lines, summary, error)
pub use super::tree_sync::tree_fix_file;

// Comment: harness.py L5277, later in r1 itself; -> (merged, added, preserved count, unmatched, error)
pub use super::tree_sync::tree_sync_branch;

pub use super::refs::ctx;

// Comment: r3 global GLOSSARY (harness.py L15827), read by key

// Re-exports of the real definitions (the ranges are merged)
pub use crate::engine::r2::sessions::sessions_path;
pub use crate::engine::r2::treepage::session_tree_after_save;
pub use crate::engine::r2::CURRENT_SESSION;
pub use crate::engine::common::print;
pub use crate::engine::r2::checks::run_project_checks;
pub use crate::engine::r3::trustbits::agent_mode;
pub use crate::engine::r3::roles::session_write_limit;
pub use crate::engine::r3::roles::outside_paths;
pub use crate::engine::r3::switches::solo_foreign_commits;
pub use crate::engine::r3::switches::solo_state;
pub use crate::engine::r3::switches::solo_path;
pub use crate::engine::r2::unfinished::foot_session;
pub use crate::engine::r2::scopes::scope_path_covers;
pub use crate::engine::r4b::merges::has_merge_rules;
pub use crate::engine::r3::switches::SOLO_FETCH_EVERY;
pub use crate::engine::r3::switches::solo_on;
pub use crate::engine::r3::trustbits::trust_path;
pub use crate::engine::r3::trustbits::trust_key;
pub use crate::engine::r3::glossary::gloss_due;
pub use crate::engine::r4b::install::install_blocked;
pub use crate::engine::r4b::install::home_dir;
pub use crate::engine::r2::state::home_lock;
pub use crate::engine::r4::workspace::enter_workspace;
pub use crate::engine::r4b::menus::arg_value;
pub use crate::engine::r4::mode::set_mode;
pub use crate::engine::r4b::merges::merge_tokens_text;
pub use crate::engine::r3::opsexpand::prune_emptied_parents;
pub use crate::engine::r3::opsexpand::report_pruned;
pub use crate::engine::r4::knowledge::report_kb_format;
pub use crate::engine::r4::kb_ops::kb_touch;
pub use crate::engine::r2::state::state_lock;
pub use crate::engine::r2::sessions::chat_link;
pub use crate::engine::r2::scopes::path_in;
pub use crate::engine::r2::scopes::scope_owner;
pub use crate::engine::r3::enforce::content_fingerprint;
pub use crate::engine::r3::focus::start_tty_focus;
pub use crate::engine::r3::focus::poll_tty_focus;
pub use crate::engine::r3::focus::stop_tty_focus;
pub use crate::engine::r3::focus::ask_key;
pub use crate::engine::r4b::mainrun::RUN_WORKSPACE;
pub use crate::engine::r3::agentrun::host_session_id;
pub use crate::engine::r2::desk::desk_dir;
pub use crate::engine::r2::desk::desk_name;
pub use crate::engine::r2::deskreview::desk_send_cmd;
pub use crate::engine::r2::checks::project_checks;
pub use crate::engine::r2::checks::run_check_command;
pub use crate::engine::r2::events::session_branch_mismatch;
pub use crate::engine::r3::trustgit::trusted_pull;
pub use crate::engine::r3::keep::merge_check;
pub use crate::engine::r4b::mainrun::COMMIT_RECOMMEND;
pub use crate::engine::r3::enforce::commit_check_problem;
pub use crate::engine::r2::events::foreign_uncommitted;
pub use crate::engine::r3::trustbits::checkpoint_commit_refusal;
pub use crate::engine::r2::deskproxy::desk_proxy_ready;
pub use crate::engine::r2::deskproxy::desk_proxy_call;
pub use crate::engine::r2::deskopen::desk_queue_review;
pub use crate::engine::r2::deskreview::desk_recommend;
pub use crate::engine::r2::scopes::literal_base;
pub use crate::engine::r2::deskguard::ps_quote_problem;
pub use crate::engine::r2::deskguard::desk_send_run;
pub use crate::engine::r2::deskact::run_console_output;
pub use crate::engine::r2::deskact::run_console_input;
pub use crate::engine::r3::sandbox::docker_run;
pub use crate::engine::r3::sandbox::dependency_command;
pub use crate::engine::r3::sandbox::sandbox_network;
pub use crate::engine::r3::sandbox::sandbox_args;
pub use crate::engine::r3::agentrun::unwrap_powershell;
pub use crate::engine::r3::agentrun::agent_run_args;
pub use crate::engine::r4::notes_store::harness_call;
pub use crate::engine::r4::notes::note_audience;
pub use crate::engine::r3::directives::folders_path;
pub use crate::engine::r3::enforce::check_evidence;
pub use crate::engine::r3::enforce::evidence_text;
pub use crate::engine::r2::output::hold_max_s;
pub use crate::engine::r2::output::spool_path;
pub use crate::engine::r2::output::page_output;
pub use crate::engine::r2::output::cut_results;
pub use crate::engine::r2::output::split_footer_rules;
pub use crate::engine::r2::desk::paint_line;

// Comment: r3 global GLOSSARY; r1 reads one tag's explanation
pub fn glossary(key: &str) -> String {
    crate::engine::r2::pyutil::vstr(crate::engine::r2::pyutil::vget(&crate::engine::r3::glossary::GLOSSARY, key))
}

// Comment: harness.py L21410 (r4)
pub use crate::engine::r4::layer_brief_reason;

pub use super::refs::CURRENT_SCRIPT;

// Comment: r3 global TTY_FOCUS (harness.py L17201); r1 reads only TTY_FOCUS["active"]
pub fn tty_focus_active() -> bool {
    crate::engine::r3::focus::TTY_FOCUS.lock().unwrap().active
}

pub use super::tee::stdout_text;

// Comment: the TRUSTED global, set at run time when the user trusts this chat
pub fn trusted() -> bool {
    crate::engine::r2::pyutil::truthy(&crate::engine::r4b::mainrun::TRUSTED.lock().unwrap())
}

pub use super::verdicts::verdict_changes;

pub use super::refs::print_call_sites;

pub use super::verdicts::show_verdicts_for;

#[cfg(test)]
pub static TEST_TRUSTED_SANDBOX: std::sync::Mutex<Option<Value>> = std::sync::Mutex::new(None);

// Comment: TRUSTED.get("sandbox"): the Docker sandbox a trusted chat's @RUN goes into (TRUSTED is a dict set at run time)
pub fn trusted_sandbox() -> Option<Value> {
    #[cfg(test)]
    if let Some(sb) = TEST_TRUSTED_SANDBOX.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return Some(sb);
    }
    crate::engine::r4b::mainrun::TRUSTED.lock().unwrap().get("sandbox").cloned()
}

// Comment: INSPECT_DIR, set at run time by --inspect (harness.py L21986-22003, r4); '' when not inspecting
pub use crate::engine::r4::mode::INSPECT_DIR;
