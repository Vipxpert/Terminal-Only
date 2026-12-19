// /llm_harness/rust/crates/harness-core/src/lib.rs
//! Core script parser, state models, and hunk engine for `llm_harness`.

pub mod engine;
pub mod hunk;
pub mod script;
pub mod session;
pub mod state;

pub const VERSION: &str = "3.21";
