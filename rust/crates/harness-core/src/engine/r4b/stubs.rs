// /port-r2/rust/crates/harness-core/src/engine/r4b/stubs.rs
// Stand-ins for functions outside what r4b has ported so far. r3's (and through them r2's) stand-ins are shared, since the same worker holds all three; lines marked "r4b pending" are this range's own functions, gone as their section is ported.
#![allow(unused_variables, dead_code)]

pub use crate::engine::r3::stubs::*;
use serde_json::Value;

// r4b pending

// r1
pub static GIT_CARD: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| unimplemented!("PORT-STUB r1 GIT_CARD"));
pub static SENT_BT3: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| unimplemented!("PORT-STUB r1 SENT_BT3"));
pub static SENT_HSEND: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| unimplemented!("PORT-STUB r1 SENT_HSEND"));
pub static DIRECTIVES: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| unimplemented!("PORT-STUB r1 DIRECTIVES"));

// r4 (harness.py 19908-24106)
pub fn brief_reason(conds: &[String]) -> String { unimplemented!("PORT-STUB r4 brief_reason") }
pub fn print_kb(words: &str) { unimplemented!("PORT-STUB r4 print_kb") }
pub fn print_playbook(name: &str) { unimplemented!("PORT-STUB r4 print_playbook") }
pub fn sessions_listing() { unimplemented!("PORT-STUB r4 sessions_listing") }
pub fn history_listing(arg: &str) { unimplemented!("PORT-STUB r4 history_listing") }
pub fn print_languages() { unimplemented!("PORT-STUB r4 print_languages") }
