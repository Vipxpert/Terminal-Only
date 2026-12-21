// /llm_harness.swarm-readme-intro-integrate/rust/crates/harness-core/src/engine/r4b/stubs.rs
// Stand-ins for functions outside what r4b has ported so far. r3's (and through them r2's) stand-ins are shared, since the same worker holds all three; lines marked "r4b pending" are this range's own functions, gone as their section is ported.
#![allow(unused_variables, dead_code)]

pub use crate::engine::r3::stubs::*;
use serde_json::Value;

// r4b pending

/// sys.stdout = OutputTee(sys.stdout) unless it is one already (harness.py 6525)

// Re-exports of the real definitions (the ranges are merged)
pub use crate::engine::r1::io::decode_payload;
pub use crate::engine::r1::payload::parse_payload;
pub use crate::engine::r1::footer_git::tell_cli;
pub use crate::engine::r1::user_runs::record_user_run;
pub use crate::engine::r1::footer_more::start_hang_watch;
pub use crate::engine::r1::journal::repaste_choice;
pub use crate::engine::r1::journal::undo_from;
pub use crate::engine::r1::pick::git_pick_directive;
pub use crate::engine::r1::pick::pick_cli;
pub use crate::engine::r1::git_ops::run_git_ops;
pub use crate::engine::r1::readonly::run_list;
pub use crate::engine::r1::readonly::run_xref;
pub use crate::engine::r1::search::run_find;
pub use crate::engine::r1::search::run_grep;
pub use crate::engine::r1::run::run_command;
pub use crate::engine::r1::tree::apply_campaigns;
pub use crate::engine::r1::tree::tree_find_file;
pub use crate::engine::r1::tree_sync::tree_sync_branch;
pub use crate::engine::r1::verdicts::record_verdicts;
pub use crate::engine::r1::verdicts::confirm_verdict_cli;
pub use crate::engine::r1::verdicts::list_verdicts;
pub use crate::engine::r1::probe::run_probe;
pub use crate::engine::r1::consts::RUN_MARKS;
pub use crate::engine::r1::io::PAYLOAD_WARNINGS;
pub use crate::engine::r1::git::REPO_KINDS;
pub use crate::engine::r1::refs::CONTEXT_WANTED;
pub use crate::engine::r1::consts::CONFIG_PATH;
pub use crate::engine::r1::consts::GRAPH_PATH;
pub use crate::engine::r1::consts::WORKSPACE_NOTES_PATH;
pub use crate::engine::r1::journal::run_undo;
pub use crate::engine::r1::execute::execute_ops;
pub use crate::engine::r1::journal::save_history;
pub use crate::engine::r1::git::git_status_report;
pub use crate::engine::r1::consts::VERSION;
pub use crate::engine::r1::repo_ops::run_repo_ops;
pub use crate::engine::r4::knowledge::GIT_CARD;
pub use crate::engine::r1::consts::SENT_BT3;
pub use crate::engine::r1::consts::SENT_HSEND;
pub use crate::engine::r1::payload::DIRECTIVES;
pub use crate::engine::r4::host::new_turn_cli;
pub use crate::engine::r4::host::turn_end_cli;
pub use crate::engine::r4::context::context_export_cli;
pub use crate::engine::r4::ctx_import::context_import_cli;
pub use crate::engine::r4::workspace::is_install_home;
pub use crate::engine::r4::workspace::registered_project;
pub use crate::engine::r4::mode::inspect_cli;
pub use crate::engine::r4::mode::role_cli;
pub use crate::engine::r4::guard::update_guard_cli;
pub use crate::engine::r4::notes_store::execute_note_ops;
pub use crate::engine::r4::kb_ops::kb_add;
pub use crate::engine::r4::skills_cli::skills_cli;
pub use crate::engine::r4::notes::note_mark;
pub use crate::engine::r4::notes::NOTE_HEADER_RE;
pub use crate::engine::r4::notes::NOTE_ENTRY_RE;
pub use crate::engine::r4::guard::mode_label;
pub use crate::engine::r4::notes_store::print_workspace_notes;
pub use crate::engine::r4::signals::brief_reason;
pub use crate::engine::r4::library::print_kb;
pub use crate::engine::r4::skills_ui::print_playbook;
pub use crate::engine::r4::skills_cli::sessions_listing;
pub use crate::engine::r4::skills_cli::history_listing;
pub use crate::engine::r4::knowledge::print_languages;

pub use crate::engine::r1::tee::{tee_hold, tee_install, tee_parts_append, tee_release, tee_text, with_output_tee};
