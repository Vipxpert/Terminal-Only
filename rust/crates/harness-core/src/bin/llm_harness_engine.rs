// /llm_harness/rust/crates/harness-core/src/bin/llm_harness_engine.rs
//! The ported harness as a program: `llm_harness_engine <the same arguments as harness.py>` with the script on stdin.
fn main() {
    std::process::exit(harness_core::engine::run_engine());
}
