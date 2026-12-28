// /llm_harness/rust/crates/scoped-edit/src/lib.rs
//! Standalone, stateless scope-aware text-editing engine.
//!
//! Zero harness/session/git/UI dependencies: depends only on `regex` and `serde_json`.
//! Provides multi-language scope resolution (`Class.method`, `# Stage`, `Anchor +N..+M`,
//! cross-layer ranges, tree scopes), exact/fuzzy/whitespace-blind/elided whole-line hunk
//! matching, `=== LINE EDITS ===`, `@TEXT_REPLACE`, range copies, CPython-compatible
//! `difflib` opcodes, atomic file writes, and a `--stream` JSON stdio bridge.

pub mod bridge;
pub mod difflib;
pub mod hunk;
pub mod matching;
pub mod scope;
