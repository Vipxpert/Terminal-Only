// /llm_harness/rust/crates/layered-content/src/lib.rs
//! Stateless, zero-harness-dependency layered-content engine (layered rules, cases, skills, notes, knowledge).
//!
//! Snap into any Rust project as a library crate, or into Go / Python / Node / C#
//! via the `layered-content` JSON stdio binary (`bridge::handle_request`).

pub mod bridge;
pub mod engine;
pub mod snapshot;
pub mod when;

pub use bridge::handle_request;
pub use engine::{
    applies, brief_rule, check_rule, move_to, pos_new, py_iter, py_repr, py_str, rest_text,
    said_of, step, truthy, view, word_label, RuleSchema, LAYER_GO, LAYER_REST_MAX,
    LAYER_TARGET_RE,
};
pub use snapshot::{waiting_snapshot, AspectItem, WaitingSnapshot};
pub use when::{
    when_compound, when_eval, when_open, when_parse, when_problems_with, when_signals, when_text,
    when_words, WHEN_KEYS,
};
