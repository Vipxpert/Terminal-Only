// /llm_harness/rust/crates/harness-core/src/engine/mod.rs
//! The faithful Rust port of harness.py (docs/port-engine.md): the same functions, under the same names, with the same output,
//! files and exit codes, so the test suites written for harness.py pass against it. Each range module holds one slice of
//! harness.py's lines and is ported by one worker; `common` is the shared Python-stdlib layer.

pub mod common;
pub mod r1;
pub mod r2;
pub mod r3;
pub mod r4;
pub mod r4b;
#[cfg(test)]
mod suite_ports;
#[cfg(test)]
mod suite_ports_desk;
#[cfg(test)]
mod suite_ports_sandbox;
#[cfg(test)]
mod suite_ports_sessions;
#[cfg(test)]
mod suite_ports_skills;

pub use r1::*;
pub use r2::*;
pub use r3::*;
pub use r4::*;
pub use r4b::*;

/// The engine as a process: the footer rules registered, then the __main__ block (r4b::entry). Returns the exit code.
// Comment (invariant): llm_harness_engine and 'llm_harness --engine' both start here; calling mainrun::main alone left the footer rules unregistered, so every script panicked with 'KeyError: THIS SESSION' (exit 101) and skipped the user-run record and the timing log (2026-12-22)
// Comment (order): Python registers its @footer_rule lines at import time in file order, so they are registered here once, in that order, before anything runs
pub fn run_engine() -> i32 {
    r2::register_footer_rules_r2();
    r2::register_footer_rules_r2b();
    r2::register_footer_rules_r2c();
    r3::register_footer_rules_r3a();
    r3::register_footer_rules_r3b();
    r3::register_footer_rules_r3c();
    r3::register_footer_rules_r3d();
    r3::register_footer_rules_r3e();
    r4b::entry()
}
