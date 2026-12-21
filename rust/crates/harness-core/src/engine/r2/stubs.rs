// /llm_harness.swarm-readme-intro-integrate/rust/crates/harness-core/src/engine/r2/stubs.rs
// Functions and globals of other ranges that r2 calls, until the leader merges the ranges (docs/port-engine.md rule 5).
// Lines marked "r2 pending" are this range's own, not ported yet; they go as their section is ported.
#![allow(dead_code, unused_variables)]

use std::sync::{LazyLock, Mutex};

// r3
pub use crate::engine::r3::_format_wait_requirements;
pub use crate::engine::r3::gloss_due;
pub use crate::engine::r3::{session_has_advisor, session_is_watch_advisor, session_roles};
pub use crate::engine::r3::_wait_status;
pub use crate::engine::r3::session_owns_advisor_scope;
pub use crate::engine::r3::messages_path;
pub use crate::engine::r3::_new_replies_since;
pub use crate::engine::r3::load_state;
pub use crate::engine::r3::{trust_key, trust_path};
pub use crate::engine::r3::idle_script;
pub use crate::engine::r3::agent_mode;

// r4
pub use crate::engine::r4b::install::home_dir;
pub use crate::engine::r3::host_session_id;

// Re-exports of the real definitions (the ranges are merged)
pub use crate::engine::r1::tee::OUTPUT_BUDGET;
pub use crate::engine::r1::tee::HOLD_MAX_S;
pub use crate::engine::r1::consts::HARNESS_DIR;
pub use crate::engine::r1::consts::SHARED_DIR;
pub use crate::engine::r1::consts::STATE_PATH;
pub use crate::engine::r1::consts::MODE;
pub use crate::engine::r1::consts::WORKSPACE_NOTES_DIR;
pub use crate::engine::r1::consts::SELF_PATH;
pub use crate::engine::r1::journal::ask_console;
pub use crate::engine::r1::git::run_git;
pub use crate::engine::r1::git_ops::git_policy;
pub use crate::engine::r1::fileops::session_tree_pending_line;
pub use crate::engine::r1::footer_more::footer_lean;
pub use crate::engine::r1::footer_git::user_runs_path;
pub use crate::engine::r1::footer_git::user_messages_path;
pub use crate::engine::r1::footer_git::footer_rule;
pub use crate::engine::r1::refs::ctx;
pub use crate::engine::r4::layer_print::SESSION_GAP;
pub use crate::engine::r4::mode::CLONE_ROLE;
pub use crate::engine::r4::tags::TAG_LINES;
pub use crate::engine::r4::tag_match::tags_text;
pub use crate::engine::r4::tag_match::session_tags_set;
pub use crate::engine::r4::workspace::enter_workspace;
pub use crate::engine::r1::git::ACTIVE_S;
pub use crate::engine::r1::io::read_text;
pub use crate::engine::r1::consts::GOAL_PATH;
pub use crate::engine::r1::footer_git::footer_rules_print;
pub use crate::engine::r1::footer_git::tell_chat;
pub use crate::engine::r3::agentrun::CODEX_LEAN;
pub use crate::engine::r4::host::codex_mcp_ids;
pub use crate::engine::r1::consts::GIT_DIR;
pub use crate::engine::r1::footer_git::upstream_status;
pub use crate::engine::r1::footer_git::foot_memo;
pub use crate::engine::r1::io::recent_harness_writes;
pub use crate::engine::r1::io::sha_of;
pub use crate::engine::r1::consts::HISTORY_DIR;
pub use crate::engine::r4::notes_store::harness_call;
pub use crate::engine::r1::refs::CURRENT_SCRIPT;
pub use crate::engine::r1::execute::FAIL_KINDS;
pub use crate::engine::r3::sandbox::sandbox_args;
pub use crate::engine::r3::sandbox::dependency_command;
pub use crate::engine::r3::sandbox::sandbox_network;
pub use crate::engine::r1::git::MEMORY_FILES;
pub use crate::engine::r1::io::safe_rel;
pub use crate::engine::r1::io::decode_bytes;
pub use crate::engine::r1::io::read_bytes;
pub use crate::engine::r1::scope::resolve_scope;
pub use crate::engine::r1::git::git_blockers;
pub use crate::engine::r1::readonly::repo_files;
pub use crate::engine::r1::search::within_depth;
pub use crate::engine::r1::refs::print_context_ledger;
pub use crate::engine::r1::git::_FOOTER_GIT;
pub use crate::engine::r4::footer_body::print_footer_body;
pub use crate::engine::r4b::cases::cases_auto_open;

pub use crate::engine::r4::mode::INSPECT_DIR;

pub use crate::engine::r4b::menus::arg_value;
pub use crate::engine::r4b::menus::{continue_in, session_unfinished};

// r3 (more)
pub use crate::engine::r3::evidence_text;
pub use crate::engine::r3::GLOSSARY;
pub use crate::engine::r3::session_role;

// r2 pending (desk, harness.py 9841-12263)

pub use crate::engine::r3::agent_turn_path;
pub use crate::engine::r3::copy_to_clipboard;
pub use crate::engine::r3::pygments_ready;
/// The error text, or "" when the install worked (Python returned a falsy value).
pub use crate::engine::r3::pygments_install;
pub use crate::engine::r4b::home::ask_line;

// r4 (swarm)
pub use crate::engine::r3::trust_for;
pub use crate::engine::r4b::conform::CONFORMANCE_HOSTS;

pub use crate::engine::r3::trust_guarded;
pub use crate::engine::r3::mark_messages_delivered;
pub use crate::engine::r3::return_loan;
pub use crate::engine::r3::peer_messages_path;
pub use crate::engine::r3::peers_path;
pub use crate::engine::r3::_norm_ws;
pub use crate::engine::r3::{_peer_alias_for_ws, mark_peer_message_delivered};

pub use crate::engine::r3::{release_unfinished, swarm_close};
pub use crate::engine::r3::{outside_paths, session_write_limit};
// Comment (decision): readme-intro PM-030/PM-056: the print layer lives in engine::common (one process-wide sink); re-exported here so the ranges' existing imports keep working
pub use crate::engine::common::{pop_capture, print, push_capture, write_out};
pub use crate::engine::r3::ask_key;
pub use crate::engine::r3::{ancestors, process_parents};

// r1 / r4 (desk proxy)
pub use crate::engine::r4b::mainrun::TRUSTED;

// r3 / r4 (footer)
pub use crate::engine::r3::print_wait_tail;
pub use crate::engine::r3::print_auto_line;
pub use crate::engine::r3::glossary_commit;
pub use crate::engine::r4b::home::ago_text;
