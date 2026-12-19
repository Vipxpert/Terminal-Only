// /port-r2/rust/crates/harness-core/src/engine/r2/mod.rs
//! harness.py lines 6634-13263 (hold_max_s ... up to swarm_launch), ported by worker port-r2.
//!
//! Module globals Python reassigns at run time, first assigned in this range:
//! CURRENT_SESSION, LOCK_DEPTH, TREE_PENDING, ATEXIT (Python's atexit registry; main must call atexit_run).

use std::sync::atomic::{AtomicBool, AtomicI64};
use std::sync::Mutex;

pub static CURRENT_SESSION: Mutex<Option<String>> = Mutex::new(None);
pub static LOCK_DEPTH: AtomicI64 = AtomicI64::new(0);
pub static TREE_PENDING: AtomicBool = AtomicBool::new(false);

pub mod pyutil;
pub mod stubs;

pub mod output;
pub use output::*;
pub mod state;
pub use state::*;
pub mod sessions;
pub use sessions::*;
