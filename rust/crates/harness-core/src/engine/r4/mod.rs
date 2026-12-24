// /llm_harness/rust/crates/harness-core/src/engine/r4/mod.rs
//! harness.py lines 19908-26514 (claude_plugin_ids ... main), ported by worker port-r1 (PM-044).
//! Globals Python reassigns at run time (docs/port-engine.md rule 4): _LAYER_MOVED (rule_ops.rs); SESSION_GAP (layer_print.rs); CLONE_ROLE (mode.rs; INSPECT_DIR stays r1's stub static, which mode.rs sets); _KB_LIBRARY (kb_facts.rs).

pub(crate) mod stubs;
pub mod host;
pub use host::*;
pub mod signals;
pub use signals::*;
pub mod layered;
pub mod when;
pub use layered::*;
pub mod context;
pub use context::*;
pub mod ctx_import;
pub use ctx_import::*;
pub mod rule_ops;
pub use rule_ops::*;
pub mod layer_print;
pub use layer_print::*;
pub mod footer_body;
pub mod saidfoot;
pub use footer_body::*;
pub mod workspace;
pub use workspace::*;
pub mod mode;
pub use mode::*;
pub mod guard;
pub use guard::*;
pub mod notes;
pub use notes::*;
pub mod notes_store;
pub use notes_store::*;
pub mod knowledge;
pub use knowledge::*;
pub mod kb_facts;
pub use kb_facts::*;
pub mod kb_ops;
pub use kb_ops::*;
pub mod tags;
pub use tags::*;
pub mod tag_match;
pub use tag_match::*;
pub mod library;
pub use library::*;
pub mod skills;
pub use skills::*;
pub mod skills_ui;
pub use skills_ui::*;
pub mod skills_cli;
pub use skills_cli::*;
// Comment (decision): l1_cases, case_signals and case_index have one copy, r4b::cases; main() is r4b::mainrun::main
pub use crate::engine::r4b::cases::{case_index, case_signals, l1_cases};
