// /port-r2/rust/crates/harness-core/src/engine/r2/stubs.rs
// Functions and globals of other ranges that r2 calls, until the leader merges the ranges (docs/port-engine.md rule 5).
// Lines marked "r2 pending" are this range's own, not ported yet; they go as their section is ported.
#![allow(dead_code, unused_variables)]

use std::sync::{LazyLock, Mutex};

// r1 constants and globals
pub const OUTPUT_BUDGET: usize = 25000;
pub const HOLD_MAX_S: f64 = 20.0;
pub static HARNESS_DIR: LazyLock<Mutex<String>> = LazyLock::new(|| unimplemented!("PORT-STUB r1 HARNESS_DIR"));
pub static SHARED_DIR: LazyLock<Mutex<String>> = LazyLock::new(|| unimplemented!("PORT-STUB r1 SHARED_DIR"));
pub static STATE_PATH: LazyLock<Mutex<String>> = LazyLock::new(|| unimplemented!("PORT-STUB r1 STATE_PATH"));

// r4
pub fn home_dir() -> String { unimplemented!("PORT-STUB r4 home_dir") }
pub fn host_session_id() -> String { unimplemented!("PORT-STUB r4 host_session_id") }

// r2 pending
pub fn flush_session_tree() { unimplemented!("PORT-STUB r2 flush_session_tree") }
