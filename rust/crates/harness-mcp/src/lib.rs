// /llm_harness/rust/crates/harness-mcp/src/lib.rs
//! Remote MCP worker server (`harness-mcp`).
//!
//! Takes a [`Run`] value on every call with no process-wide current run.

pub mod run;

pub use run::Run;
