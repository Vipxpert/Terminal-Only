// /llm_harness/rust/crates/harness-core/src/engine/r3/stubs.rs
// Stand-ins for functions outside what r3 has ported so far. r2's stand-ins are shared (the same worker holds both ranges), so their signatures stay one; lines marked "r3 pending" are this range's own functions, gone as their section is ported.
#![allow(unused_variables, dead_code)]

pub use crate::engine::r2::stubs::*;
use serde_json::Value;
use std::collections::HashMap;

// r3 pending

pub use crate::engine::r4b::conform::{conformance_host, conformance_path};
/// The conformance record of one host: {"verdict", "version", ...}.
pub use crate::engine::r4b::install::{install_after_keep, install_kept, install_later, install_source, push_after_keep, PUSH_PENDING};
/// Runs a user command function as if its flag and words were on the command line.
pub use crate::engine::r4b::menus::run_cli_as;

// Re-exports of the real definitions (the ranges are merged)
pub use crate::engine::r1::git::git_init;
// Comment (decision): r3 was written against Python's shapes (a tuple or None, a dict or None, keyword defaults); these adapters call r1's and r4's real functions and hand back those shapes
/// park_tokens: Python's (saved text, path) tuple as a JSON list, Null when nothing was set aside.
pub fn park_tokens(incoming: &[String]) -> Value {
    match crate::engine::r1::git::park_tokens(incoming) {
        Some((a, b)) => serde_json::json!([a, b]),
        None => Value::Null,
    }
}
pub fn unpark_tokens(parked: &Value, moved: bool) -> String {
    let t = (crate::engine::r2::pyutil::vtext(&parked[0]), crate::engine::r2::pyutil::vtext(&parked[1]));
    crate::engine::r1::git::unpark_tokens(&t, moved)
}
/// repo_guard(what, clean=True, alone=True)
pub fn repo_guard(what: &str, clean: Option<bool>, alone: Option<bool>) -> String {
    crate::engine::r1::git_accounts::repo_guard(what, clean.unwrap_or(true), alone.unwrap_or(true))
}
pub use crate::engine::r1::footer_git::count_pair;
/// run_git_network(args, timeout=120, quiet=False)
pub fn run_git_network(args: &[&str], timeout: Option<f64>, quiet: Option<bool>) -> (i32, String, String) {
    crate::engine::r1::footer_more::run_git_network(args, timeout.map(|t| t as u64).unwrap_or(120), quiet.unwrap_or(false))
}
pub use crate::engine::r1::search::glob_files;
pub use crate::engine::r1::git::carry_state;
pub use crate::engine::r1::consts::TXT_OLD;
pub use crate::engine::r1::consts::TXT_NEW;
pub use crate::engine::r1::consts::TXT_OLD_MS;
pub use crate::engine::r1::consts::TXT_NEW_MS;
pub use crate::engine::r1::consts::END_MS;
/// {"url", "scheme", "host"} of the remote's login, or Null.
pub fn remote_login_info() -> Value {
    match crate::engine::r1::git_accounts::remote_login_info() {
        Some(i) => serde_json::json!({"url": i.url, "scheme": i.scheme, "host": i.host}),
        None => Value::Null,
    }
}
pub use crate::engine::r1::git_accounts::known_accounts;
/// Python's sys.stdout.text(): '' when the output is not teed.
pub fn stdout_text() -> String {
    crate::engine::r1::tee::stdout_text().unwrap_or_default()
}
pub use crate::engine::r1::journal::drain_console;
pub use crate::engine::r1::search::verdicts_path;
pub use crate::engine::r1::consts::RULES_PATH;
pub use crate::engine::r1::execute::RUN_FAILED;
pub use crate::engine::r1::git::upstream_ref;
pub use crate::engine::r4::signals::rule_catalog;
pub use crate::engine::r4::ctx_import::rule_wide;
pub use crate::engine::r4::signals::trust_record;
pub use crate::engine::r4::notes::note_view;
pub use crate::engine::r4::notes::note_for;
pub use crate::engine::r4::notes::machine_notes_path;
pub use crate::engine::r4::notes::machine_note_for;
/// (notes, next id); an unreadable notes file stops the run, as Python's exception does.
pub fn load_workspace_notes(path: Option<&str>) -> (Vec<Value>, i64) {
    crate::engine::r4::notes_store::load_workspace_notes(path).unwrap_or_else(|e| panic!("{}", e))
}
pub use crate::engine::r4::notes_store::write_workspace_notes;
pub use crate::engine::r4::kb_facts::kb_library;
pub use crate::engine::r4::mode::inspect_registry_path;
pub use crate::engine::r4::host::host_context_trim;
pub use crate::engine::r4::mode::gitfile_dirs;
