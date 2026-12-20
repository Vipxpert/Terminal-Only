// /port-r2/rust/crates/harness-core/src/engine/r3/peers.rs
// harness.py 14151-14231: message states, the message and peer-bus paths, and the user's --peer command.

use super::stubs::*;
use super::*;
use super::util::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;

pub static MSG_RANK: LazyLock<HashMap<&'static str, i64>> = LazyLock::new(|| HashMap::from([("queued", 0), ("delivered", 1), ("ack", 2), ("accepted", 3), ("rejected", 3), ("completed", 4)]));
pub static MSG_STATE_MAP: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    HashMap::from([("ack", "ack"), ("acknowledged", "ack"), ("accept", "accepted"), ("accepted", "accepted"), ("reject", "rejected"), ("rejected", "rejected"), ("done", "completed"), ("complete", "completed"), ("completed", "completed")])
});

pub fn messages_path() -> String {
    join(&[&g(&HARNESS_DIR), "messages.json"])
}

pub fn peer_dir() -> String {
    // Comment (decision): store peer workspace aliases and cross-workspace PM-### messages outside both repos' private .git/llm_harness state so neither workspace commits transient chatter or couples its session registry
    env("LLM_HARNESS_PEER_DIR").filter(|v| !v.is_empty()).unwrap_or_else(|| join(&[&expand_home(), ".llm_harness"]))
}

pub fn peers_path() -> String {
    join(&[&peer_dir(), "peers.json"])
}

pub fn peer_messages_path() -> String {
    join(&[&peer_dir(), "peer_messages.json"])
}

pub fn _norm_ws(path: &str) -> String {
    if path.is_empty() { String::new() } else { normcase(&abspath(path)) }
}

fn info_path(info: &Value) -> String {
    if info.is_object() { vtext(vget(info, "path")) } else if truthy(info) { py_str(info) } else { String::new() }
}

pub fn _peer_alias_for_ws(peers_doc: &Value, ws_norm: &str, fallback: &str) -> String {
    if let Some(m) = vget(peers_doc, "peers").as_object() {
        let mut items: Vec<(&String, &Value)> = m.iter().collect();
        items.sort_by(|a, b| a.0.cmp(b.0));
        for (alias, info) in items {
            if _norm_ws(&info_path(info)) == ws_norm {
                return alias.clone();
            }
        }
    }
    if !fallback.is_empty() {
        return fallback.to_string();
    }
    let b = basename(ws_norm.trim_end_matches(['\\', '/'])).to_string();
    if b.is_empty() { "peer".into() } else { b }
}

/// The peer bus's cross-process lock, held while the guard lives.
pub fn peer_bus_lock() -> Result<FileLock, String> {
    let base = peer_dir();
    makedirs(&base);
    file_lock(&join(&[&base, "peer_bus.lock"]), "peer_bus_lock")
}

fn alias_clean(s: &str) -> String {
    static RX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^A-Za-z0-9_.-]+").unwrap());
    RX.replace_all(s, "-").trim_matches('-').to_string()
}

fn peers_doc() -> Value {
    let d = load_json(Path::new(&peers_path()), json!({"peers": {}}));
    if truthy(&d) { d } else { json!({"peers": {}}) }
}

/// User terminal command: harness.py --peer <alias> <workspace_path> | list | remove <alias>.
pub fn peer_cli() {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let i = args.iter().position(|a| a == "--peer").unwrap_or(0);
    let rest: Vec<&String> = args[i + 1..].iter().filter(|a| !a.starts_with("--")).collect();
    if rest.is_empty() || rest[0].to_lowercase() == "list" {
        let doc = peers_doc();
        let peers = vget(&doc, "peers").as_object().cloned().unwrap_or_default();
        if peers.is_empty() {
            println!("PEERS: none registered (add one with: harness.py --peer <alias> <workspace_path>)");
            return;
        }
        println!("PEERS ({}):", peers.len());
        let mut items: Vec<_> = peers.iter().collect();
        items.sort_by(|a, b| a.0.cmp(b.0));
        for (alias, info) in items {
            println!("  {alias} -> {}", info_path(info));
        }
        return;
    }
    // Comment (workaround): Python's file_lock raised when the lock could not be had; here that error is printed and nothing changes
    if ["remove", "rm", "delete"].contains(&rest[0].to_lowercase().as_str()) {
        if rest.len() < 2 {
            println!("usage: harness.py --peer remove <alias>");
            return;
        }
        let alias = alias_clean(rest[1]);
        let victim;
        {
            let _lock = match peer_bus_lock() {
                Ok(l) => l,
                Err(e) => return println!("{e}"),
            };
            let mut doc = peers_doc();
            if !doc["peers"].is_object() {
                doc["peers"] = json!({});
            }
            let peers = doc["peers"].as_object_mut().unwrap();
            let Some(v) = peers.keys().find(|k| k.to_lowercase() == alias.to_lowercase()).cloned() else {
                println!("PEER NOT FOUND: {alias}");
                return;
            };
            peers.remove(&v);
            let _ = save_json(Path::new(&peers_path()), &doc);
            victim = v;
        }
        println!("PEER REMOVED: {victim}");
        return;
    }
    if rest.len() < 2 {
        println!("usage: harness.py --peer <alias> <workspace_path> | list | remove <alias>");
        return;
    }
    let alias = alias_clean(rest[0]);
    let target_ws = abspath(rest[1]);
    if alias.is_empty() || !isdir(&target_ws) {
        println!("PEER REFUSED: alias '{}' invalid or workspace folder does not exist: {}", rest[0], rest[1]);
        return;
    }
    let existing;
    {
        let _lock = match peer_bus_lock() {
            Ok(l) => l,
            Err(e) => return println!("{e}"),
        };
        let mut doc = peers_doc();
        if !doc["peers"].is_object() {
            doc["peers"] = json!({});
        }
        let peers = doc["peers"].as_object_mut().unwrap();
        existing = peers.keys().find(|k| k.to_lowercase() == alias.to_lowercase()).cloned().unwrap_or(alias);
        peers.insert(existing.clone(), json!({"path": target_ws, "added_at": now()}));
        let _ = save_json(Path::new(&peers_path()), &doc);
    }
    println!("PEER REGISTERED: {existing} -> {target_ws}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peer_bits() {
        assert_eq!(MSG_RANK["completed"], 4);
        assert_eq!(MSG_STATE_MAP["done"], "completed");
        assert_eq!(_norm_ws(""), "");
        let ws = _norm_ws("/tmp/a-ws");
        let doc = json!({"peers": {"zed": {"path": "/tmp/a-ws"}, "other": "/tmp/b"}});
        assert_eq!(_peer_alias_for_ws(&doc, &ws, ""), "zed");
        assert_eq!(_peer_alias_for_ws(&doc, &_norm_ws("/tmp/c-ws/"), ""), "c-ws");
        assert_eq!(_peer_alias_for_ws(&doc, &_norm_ws("/tmp/c"), "fb"), "fb");
        assert_eq!(alias_clean("  my peer! "), "my-peer");
    }
}
