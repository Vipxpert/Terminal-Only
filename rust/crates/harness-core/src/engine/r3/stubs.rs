// /port-r2/rust/crates/harness-core/src/engine/r3/stubs.rs
// Stand-ins for functions outside what r3 has ported so far. r2's stand-ins are shared (the same worker holds both ranges), so their signatures stay one; lines marked "r3 pending" are this range's own functions, gone as their section is ported.
#![allow(unused_variables, dead_code)]

pub use crate::engine::r2::stubs::*;
use serde_json::Value;
use std::collections::HashMap;

// r3 pending
pub fn host_cli_path(name: &str) -> Option<String> { unimplemented!("PORT-STUB r3 host_cli_path") }
pub fn swarm_env(me: &str, name: &str) -> HashMap<String, String> { unimplemented!("PORT-STUB r3 swarm_env") }
pub fn agy_allow_harness(dirs: &[String]) -> Option<String> { unimplemented!("PORT-STUB r3 agy_allow_harness") }
pub fn swarm_agy_dirs(wt: &Value) -> Vec<String> { unimplemented!("PORT-STUB r3 swarm_agy_dirs") }
pub fn sandbox_start(image: &str) -> Option<String> { unimplemented!("PORT-STUB r3 sandbox_start") }
pub fn sandbox_name() -> String { unimplemented!("PORT-STUB r3 sandbox_name") }
pub fn save_trust(key: &str, rec: Option<Value>) { unimplemented!("PORT-STUB r3 save_trust") }
pub fn swarm_spawn_host(name: &str, host: &str, cmd: &[String], cwd: &str, env: &HashMap<String, String>, log: &str) -> (Option<i64>, String) { unimplemented!("PORT-STUB r3 swarm_spawn_host") }
pub fn swarm_wake(me: &str, name: &str, prompt: &str) -> bool { unimplemented!("PORT-STUB r3 swarm_wake") }
pub fn docker_installed() -> bool { unimplemented!("PORT-STUB r3 docker_installed") }
pub fn docker_run(args: &[&str], timeout: f64) -> (i32, String) { unimplemented!("PORT-STUB r3 docker_run") }

// r4
pub fn host_context_trim(host: &str, root: Option<&str>) -> Result<(), String> { unimplemented!("PORT-STUB r4 host_context_trim") }
