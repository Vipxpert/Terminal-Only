// /llm_harness/rust/crates/harness-core/src/engine/r3/address.rs
//! Where the user finds a session's chat: its app and project folder, and what to type there.
// Comment (decision): owner 2026-12-28: a message was left "for the graph-intel chat in Antigravity" and its wake-up line was pasted into another project's Antigravity chat, so the harness itself says which chat it is

use super::messages::sibling_checkouts;
use super::peers::{_peer_alias_for_ws, peers_path};
use crate::engine::common::*;
use crate::engine::r2::githolder;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::reuse::app_name;
use crate::engine::r2::stubs::*;
use serde_json::{json, Value};
use std::path::Path;

fn record_in(state: &str, name: &str) -> Option<Value> {
    let reg = load_json(Path::new(&join(&[state, "sessions.json"])), json!({}));
    let r = reg.as_object()?.iter().find(|(n, _)| n.eq_ignore_ascii_case(name))?.1.clone();
    r.is_object().then_some(r)
}

/// The chat that works as session `name` in `folder`, in words the user can find it by; None when no chat holds that session.
pub fn chat_at(rec: Option<&Value>, name: &str, folder: &str) -> Option<String> {
    let rec = rec.filter(|r| !truthy(vget(r, "unclaimed")))?;
    let app = match vtext(vget(rec, "host")).as_str() {
        "" => "the manual chat".to_string(),
        h => format!("the {} chat", app_name(h)),
    };
    Some(format!("{app} of the project folder {folder} (its session: {name})"))
}

/// Under a sent message: which chat reads it, and how the user wakes that chat when it is idle.
pub fn reach(name: &str, folder: &str, me: &str) -> String {
    let state = crate::storage::own_state_dir(Path::new(folder)).to_string_lossy().into_owned();
    match chat_at(record_in(&state, name).as_ref(), name, folder) {
        Some(at) => format!("    it goes to {at}; when that chat is idle, the user wakes it by typing there: Read your harness messages and do what {me} asks."),
        None => format!("    no chat works as '{name}' in {folder} now, so it waits there for one that does: tell the user"),
    }
}

/// When `branch` has commits the repository's main branch lacks: how many, and the chat that brings them there.
pub fn ready_for_main(branch: &str, me: &str) -> Option<String> {
    let trunk = githolder::base_branch()?;
    if branch == trunk {
        return None;
    }
    let (rc, n, _) = run_git(&["rev-list", "--count", &format!("{trunk}..{branch}")]);
    let n: usize = n.trim().parse().ok().filter(|n| rc == 0 && *n > 0)?;
    let head = format!("[NOT ON {trunk} YET] {branch} has {n} commit(s) that {trunk} lacks");
    let Some(who) = githolder::holder(&githolder::load()) else {
        return Some(format!("{head}; no session holds the shared git duty, so none merges them: '@GIT_HOLDER take' asks the user for it"));
    };
    if who == me {
        return Some(format!("{head}; this session holds the shared git duty, so it merges them"));
    }
    let mut found: Vec<(f64, String, Value)> = sibling_checkouts().into_iter().filter_map(|(f, s)| record_in(&s, &who).map(|r| (py_float(vget(&r, "last_active")), f, r))).collect();
    let here = std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let own = record_in(&crate::storage::own_state_dir(Path::new(&here)).to_string_lossy(), &who);
    let own_at = own.as_ref().map_or(0.0, |r| py_float(vget(r, "last_active")));
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (folder, rec, to) = match found.into_iter().next().filter(|f| f.0 > own_at) {
        Some((_, folder, rec)) => {
            let peers = load_json(Path::new(&peers_path()), json!({"peers": {}}));
            let to = format!("{}:{who}", _peer_alias_for_ws(&peers, &_norm_ws(&folder), ""));
            (folder, Some(rec), to)
        }
        None => (here, own, who.clone()),
    };
    Some(match chat_at(rec.as_ref(), &who, &folder) {
        Some(at) => format!("{head}; {who} merges them, {at}: ask with '@MESSAGE {to} | merge {branch} into {trunk}'"),
        None => format!("{head}; {who} holds the shared git duty but no chat works as it now: '@GIT_HOLDER take' asks the user to move the duty here"),
    })
}
