// /llm_harness.swarm-readme-intro-integrate/rust/crates/harness-core/src/engine/r4/stubs.rs
//! Functions, constants and globals of other ranges that r4 calls before they are ported (docs/port-engine.md rule 5); r1's
//! stand-ins are reused so a global such as CURRENT_SESSION stays one object. The leader removes these when the ranges merge.

// Re-exports of the real definitions (the ranges are merged)
pub use crate::engine::r3::glossary::working_set_add;
pub use crate::engine::r3::trustbits::todo_aim_mark;
pub use crate::engine::r4b::home::ask_line;
pub use crate::engine::r4b::cases::print_named_syntax;
pub use crate::engine::r4b::cases::print_case;
pub use crate::engine::r4::skills::session_tags_now;
pub use crate::engine::r2::scopes::scope_item;
pub use crate::engine::r3::agentrun::agent_turn_path;
pub use crate::engine::r2::desk::desk_available;
pub use crate::engine::r2::deskact::desk_follow_on;
pub use crate::engine::r2::desk::desk_tab_path;
pub use crate::engine::r2::deskproxy::desk_tab_alive;
pub use crate::engine::r2::deskopen::desk_open;
pub use crate::engine::r3::swarmlife::session_surgery_chat;
pub use crate::engine::r3::switches::compact_on;
pub use crate::engine::r2::output::experimental_context;
pub use crate::engine::r2::sessions::load_sessions_synced;
pub use crate::engine::r2::sessions::session_owned_by_me;
pub use crate::engine::r3::review::checkpoint_highlight;
pub use crate::engine::r3::trustbits::rule_hash;
pub use crate::engine::r3::trustbits::agent_audience;
pub use crate::engine::r3::agentrun::CLAUDE_TOOLS_DENY;
pub use crate::engine::r3::agentrun::HOST_TRIM;
pub use crate::engine::r3::agentrun::HOST_TRIM_MARK;
pub use crate::engine::r3::agentrun::CODEX_TOP;
pub use crate::engine::r3::agentrun::CODEX_LEAN;
pub use crate::engine::r2::unfinished::foot_reg;
pub use crate::engine::r2::unfinished::foot_mine;
pub use crate::engine::r2::unfinished::foot_state;
pub use crate::engine::r2::advisors::advisor_territory;
pub use crate::engine::r2::advisors::inbox_listening;
pub use crate::engine::r2::advisors::inbox_woke_path;
pub use crate::engine::r2::advisors::inbox_woke_take;
pub use crate::engine::r2::contracts::foot_contracts;
pub use crate::engine::r2::contracts::foot_advisor;
pub use crate::engine::r2::contracts::recent_milestones;
pub use crate::engine::r2::unfinished::unanswered_reply_waits;
pub use crate::engine::r2::unfinished::find_deadlocks;
pub use crate::engine::r2::sessions::valid_link;
pub use crate::engine::r2::guard::unsettled_clashes;
pub use crate::engine::r3::glossary::auto_on;
pub use crate::engine::r3::opsexpand::LOOP_AT;
pub use crate::engine::r3::trustgit::trust_for;
pub use crate::engine::r3::agentrun::codex_hooks_off;
pub use crate::engine::r3::agentrun::host_name;
pub use crate::engine::r4b::cases::help_lines;
pub use crate::engine::r4b::install::install_source;
pub use crate::engine::r3::roles::session_roles;
pub use crate::engine::r2::treepage::print_sessions;
pub use crate::engine::r3::glossary::L1_REFRESH;
pub use crate::engine::r3::glossary::PING_ONLY;
pub use crate::engine::r3::switches::PROOF_TITLE;
pub use crate::engine::r3::trustui::TRUST_FOOTER;
pub use crate::engine::r3::glossary::compact_max_turns;
pub use crate::engine::r3::glossary::session_l1_anchor;
pub use crate::engine::r3::glossary::restore_line;
pub use crate::engine::r3::switches::compact_mode_info;
pub use crate::engine::r3::switches::proof_store;
pub use crate::engine::r3::switches::steward_on;
pub use crate::engine::r3::switches::step_on;
pub use crate::engine::r3::roles::l1_roles;
pub use crate::engine::r3::roles::role_without;
pub use crate::engine::r3::roles::role_rule;
pub use crate::engine::r3::trustbits::print_goal;
pub use crate::engine::r3::trustbits::print_footer_notes;
pub use crate::engine::r4b::home::projects_path;
pub use crate::engine::r4b::home::record_project;

pub(crate) use crate::engine::r1::stubs::{agent_mode, arg_value, host_session_id, print, scope_path_covers, sessions_path, state_lock, CURRENT_SESSION, INSPECT_DIR};
pub(crate) use super::rule_ops::{install_stale, layer_brief_reason, layer_signal_reason}; pub(crate) use super::workspace::enter_workspace;

pub(crate) use super::notes::note_rule_find;

pub(crate) use super::notes_store::load_workspace_notes;

use serde_json::{json, Value};
use std::sync::LazyLock;

fn sep_join(a: &str, b: &str) -> String {
    format!("{}{}{}", a, std::path::MAIN_SEPARATOR, b)
}

pub(crate) use crate::engine::r1::stubs::{foot_session, gloss_due, solo_foreign_commits, solo_state, trust_key, trust_path};

pub(crate) use super::library::{kb_hint, kb_hint_state, library_hint};

pub(crate) use super::tags::tag_registry;

pub(crate) use crate::engine::r4b::cases::l1_cases;

pub(crate) use super::knowledge::{kb_entries, kb_format_problems, KB_FIELDS};

pub(crate) use super::kb_facts::{kb_inbox_dir, kb_project_dir};

pub(crate) use super::ctx_import::layer_skill_read;
pub(crate) use crate::engine::r1::stubs::home_dir;

// Comment: harness.py L22921 (r4, not ported yet): the knowledge library read once per run; move this global there when that section is ported
pub(crate) use super::kb_facts::_KB_LIBRARY;

pub(crate) use super::skills::{skill_state, skill_tags, skills_all};
