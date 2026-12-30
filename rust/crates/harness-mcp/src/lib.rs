// /llm_harness/rust/crates/harness-mcp/src/lib.rs
//! Remote MCP worker server (`harness-mcp`).
//!
//! Takes a [`Run`] value on every call with no process-wide current run.

// Comment (contract): reads, edits and layers each give the server the same two functions, so http.rs needs to know no tool by name:
//   pub fn tools() -> Vec<serde_json::Value>            one {"name", "description", "inputSchema"} per tool
//   pub fn call(run: &Run, tool: &str, args: &serde_json::Value) -> Option<Result<serde_json::Value, String>>
// None: not a tool of this module. Err: a refusal in plain words for the caller. Ok: a JSON object; one with an "image"
// key ({"data": base64, "mimeType"}) is sent as a picture. No tool takes a run id or an absolute path, and nothing is kept in a static.
pub mod admin;
pub mod edits;
pub mod http;
pub mod jobs;
pub mod journal;
pub mod layers;
pub mod reads;
pub mod run;

pub use run::{Run, RunConfig, RunLock};
