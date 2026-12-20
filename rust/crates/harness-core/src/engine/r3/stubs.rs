// /port-r2/rust/crates/harness-core/src/engine/r3/stubs.rs
// Stand-ins for functions outside what r3 has ported so far. r2's stand-ins are shared (the same worker holds both ranges), so their signatures stay one; lines marked "r3 pending" are this range's own functions, gone as their section is ported.
#![allow(unused_variables, dead_code)]

pub use crate::engine::r2::stubs::*;
use serde_json::Value;
use std::collections::HashMap;

// r3 pending
pub fn host_cli_path(name: &str) -> Option<String> { unimplemented!("PORT-STUB r3 host_cli_path") }
pub fn agy_allow_harness(dirs: &[String]) -> Option<String> { unimplemented!("PORT-STUB r3 agy_allow_harness") }
pub fn sandbox_start(image: &str) -> Option<String> { unimplemented!("PORT-STUB r3 sandbox_start") }
pub fn sandbox_name() -> String { unimplemented!("PORT-STUB r3 sandbox_name") }
pub fn save_trust(key: &str, rec: Option<Value>) { unimplemented!("PORT-STUB r3 save_trust") }
pub fn agent_allow_path() -> String { unimplemented!("PORT-STUB r3 agent_allow_path") }
pub fn agent_audience() -> bool { unimplemented!("PORT-STUB r3 agent_audience") }
pub fn read_only(p: &Value) -> bool { unimplemented!("PORT-STUB r3 read_only") }

// r1
pub static RUN_FAILED: std::sync::Mutex<bool> = std::sync::Mutex::new(false);
/// (rc, upstream ref, stderr), as Python's upstream_ref().
pub fn upstream_ref() -> (i32, String, String) { unimplemented!("PORT-STUB r1 upstream_ref") }
pub fn brief_gaps(brief: &str) -> Vec<String> { unimplemented!("PORT-STUB r3 brief_gaps") }
/// (name, limit, blurb) per role.
pub fn l1_roles(rules_text: Option<&str>) -> Vec<(String, Value, String)> { unimplemented!("PORT-STUB r3 l1_roles") }
/// (role, role set, worker limit, lens info).
pub fn parse_role_spec(spec: &str, roles_map: Option<&Value>) -> (Option<String>, Value, Option<i64>, Option<Vec<Value>>) { unimplemented!("PORT-STUB r3 parse_role_spec") }
/// (watch only, advisor domain).
pub fn role_spec_flags(spec: &str) -> (bool, String) { unimplemented!("PORT-STUB r3 role_spec_flags") }
/// roles: {name: [limit, blurb]}.
pub fn role_problem(reg: &Value, name: &str, rec: &Value, want: &str, roles: &Value, role_set: &Value, worker_limit: Option<i64>, watch_only: bool, domain: &str) -> Option<String> { unimplemented!("PORT-STUB r3 role_problem") }
pub fn role_grant_problem(reg: &Value, me: &str, role: &str, own: bool, role_set: &Value) -> Option<String> { unimplemented!("PORT-STUB r3 role_grant_problem") }
pub fn docker_installed() -> bool { unimplemented!("PORT-STUB r3 docker_installed") }
pub fn docker_run(args: &[&str], timeout: f64) -> (i32, String) { unimplemented!("PORT-STUB r3 docker_run") }

// r4
/// The knowledge entries, each with "id" and "tech".
pub fn kb_library() -> Vec<Value> { unimplemented!("PORT-STUB r4 kb_library") }
pub fn inspect_registry_path() -> String { unimplemented!("PORT-STUB r4 inspect_registry_path") }
pub fn host_context_trim(host: &str, root: Option<&str>) -> Result<(), String> { unimplemented!("PORT-STUB r4 host_context_trim") }
/// (its git dir, the repository's common git dir), or None outside a worktree checkout.
pub fn gitfile_dirs(root: &str) -> Option<(Option<String>, Option<String>)> { unimplemented!("PORT-STUB r4 gitfile_dirs") }
