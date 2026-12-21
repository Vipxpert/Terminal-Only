// /port-r2/rust/crates/harness-core/src/bin/llm_harness_engine.rs
//! The ported harness as a program: `llm_harness_engine <the same arguments as harness.py>` with the script on stdin.
fn main() {
    use harness_core::engine::*;
    // Comment (order): Python registers its @footer_rule lines at import time in file order, so they are registered here once, in that order, before anything runs
    r2::register_footer_rules_r2();
    r2::register_footer_rules_r2b();
    r2::register_footer_rules_r2c();
    r3::register_footer_rules_r3a();
    r3::register_footer_rules_r3b();
    r3::register_footer_rules_r3c();
    r3::register_footer_rules_r3d();
    r3::register_footer_rules_r3e();
    std::process::exit(r4b::entry());
}
