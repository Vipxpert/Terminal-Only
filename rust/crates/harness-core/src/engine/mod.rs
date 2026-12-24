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
mod suite_ports_left;
#[cfg(test)]
mod suite_ports_install;
#[cfg(test)]
mod suite_ports_short;
#[cfg(test)]
mod suite_ports_swarm;
#[cfg(test)]
mod suite_ports_skills;

pub use r1::*;
pub use r2::*;
pub use r3::*;
pub use r4::*;
pub use r4b::*;

/// The engine as a process: the footer rules registered, then the __main__ block (r4b::entry). Returns the exit code.
// Comment (invariant): llm_harness_engine and 'llm_harness --engine' both start here; calling mainrun::main alone left the footer rules unregistered, so every script panicked with 'KeyError: THIS SESSION' (exit 101) and skipped the user-run record and the timing log (2026-12-22)
pub fn run_engine() -> i32 {
    register_footer_rules();
    r4b::entry()
}

/// Every range's footer rules, registered once per process.
// Comment (order): Python registers its @footer_rule lines at import time in file order, so they are registered here in that order, before anything runs
// Comment (invariant): whatever calls engine functions without run_engine (the terminal menu) calls this first; the menu did not, and "Start a new chat" panicked with 'KeyError: GOAL' (2026-12-23)
pub fn register_footer_rules() {
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(|| {
        r2::register_footer_rules_r2();
        r2::register_footer_rules_r2b();
        r2::register_footer_rules_r2c();
        r3::register_footer_rules_r3a();
        r3::register_footer_rules_r3b();
        r3::register_footer_rules_r3c();
        r3::register_footer_rules_r3d();
        r3::register_footer_rules_r3e();
    });
}
