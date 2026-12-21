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
