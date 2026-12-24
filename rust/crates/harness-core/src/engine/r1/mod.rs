// /llm_harness/rust/crates/harness-core/src/engine/r1/mod.rs
//! harness.py lines 1-6633 (constants, IO helpers, payload parsing, edits, probes, ... up to hold_max_s), ported by worker port-r1.
//!
//! Module globals harness.py reassigns at run time (rule 4), first assigned in this range: MODE, HARNESS_DIR, SHARED_DIR,
//! GIT_DIR, HISTORY_DIR, STATE_PATH, CONFIG_PATH, GRAPH_PATH, WORKSPACE_NOTES_DIR, WORKSPACE_NOTES_PATH, GOAL_PATH (consts.rs,
//! read with gv, set with gset); RUN_MARKS (consts.rs); PAYLOAD_WARNINGS (io.rs); _PROJECT (header.rs).
//! Stand-ins for other ranges live in stubs.rs, which is private so its names never clash with the real ones on merge.

pub(crate) mod stubs;
pub mod pyos;
pub mod consts;
pub use consts::*;
pub mod edits;
pub use edits::*;
pub mod io;
pub use io::*;
pub mod header;
pub use header::*;
pub mod scope;
pub use scope::*;
pub mod odict;
pub use odict::*;
pub mod matching;
pub use matching::*;
pub mod checks;
pub use checks::*;
pub mod payload;
pub use payload::*;
pub mod difflib;
pub mod fileops;
pub use fileops::*;
pub mod execute;
pub use execute::*;
pub mod journal;
pub use journal::*;
pub mod lan;
pub use lan::*;
pub mod git;
pub use git::*;
pub mod git_accounts;
pub use git_accounts::*;
pub mod footer_git;
pub use footer_git::*;
pub mod user_runs;
pub use user_runs::*;
pub mod footer_more;
pub use footer_more::*;
pub mod ci;
pub use ci::*;
pub mod repo_ops;
pub use repo_ops::*;
pub mod pick;
pub use pick::*;
pub mod git_ops;
pub use git_ops::*;
pub mod readonly;
pub use readonly::*;
pub mod graph;
pub use graph::*;
pub mod search;
pub use search::*;
pub mod run;
pub use run::*;
pub mod tree;
pub use tree::*;
pub mod tree_sync;
pub use tree_sync::*;
pub mod tree_check;
pub use tree_check::*;
pub mod refs;
pub use refs::*;
pub mod verdicts;
pub use verdicts::*;
pub mod probe;
pub use probe::*;
pub mod tee;
pub use tee::*;
