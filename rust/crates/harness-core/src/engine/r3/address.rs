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

/// The git folder all checkouts of `folder`'s repository share.
// Comment (constraint): a worktree names it as '<git folder>/worktrees/<name>/../..', which equals no other spelling and has no last name, so it is resolved on disk; canonicalize puts \\?\ before a Windows path
fn common_of(folder: &str) -> Option<std::path::PathBuf> {
    let shared = Path::new(folder).join(".git").exists().then(|| crate::storage::shared_state_dir(Path::new(folder)))?;
    let real = shared.parent()?.canonicalize().ok()?;
    Some(std::path::PathBuf::from(real.to_string_lossy().trim_start_matches(r"\\?\")))
}

/// Every checkout of the repository `folder` is in, itself included: (its folder, its state folder).
fn checkouts_of(folder: &str) -> Vec<(String, String)> {
    let text = |p: &Path| p.to_string_lossy().into_owned();
    let mut out = vec![(folder.to_string(), text(&crate::storage::own_state_dir(Path::new(folder))))];
    let Some(common) = common_of(folder) else { return out };
    if let Some(main) = common.parent().filter(|_| common.file_name().is_some_and(|n| n == ".git")) {
        out.push((text(main), text(&crate::storage::git_state_subdir(&common))));
    }
    for e in std::fs::read_dir(common.join("worktrees")).into_iter().flatten().flatten() {
        let Ok(dot) = std::fs::read_to_string(e.path().join("gitdir")) else { continue };
        if let Some(tree) = Path::new(dot.trim()).parent().filter(|t| t.is_dir()) {
            out.push((text(tree), text(&crate::storage::git_state_subdir(&e.path()))));
        }
    }
    out
}

/// Whether a chat works as `name` with its records in `state`; None when that folder does not know the name at all.
pub fn worked_on(state: &str, name: &str) -> Option<bool> {
    record_in(state, name).map(|r| !truthy(vget(&r, "unclaimed")))
}

/// The folder a message for session `name` of `folder` belongs in: that one when it knows the name (or where its redirect points), otherwise the checkout of the same repository where a chat works under it.
// Comment (decision): owner 2026-12-29: "You didn't receive it at all for real?"; a message from another project went to llm_harness:harness-leader, whose chat works in a worktree, and waited in the main folder's mail for a chat that never came
pub fn home_of(name: &str, folder: &str) -> String {
    let all = checkouts_of(folder);
    if let Some(r) = record_in(&all[0].1, name) {
        let to = vtext(vget(&r, "mail_to"));
        return if !to.is_empty() && Path::new(&to).is_dir() { to } else { folder.to_string() };
    }
    all.into_iter()
        .filter_map(|(f, s)| record_in(&s, name).filter(|r| !truthy(vget(r, "unclaimed"))).map(|r| (py_float(vget(&r, "last_active")), f)))
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(folder.to_string(), |(_, f)| f)
}

/// Whether two folders are checkouts of one repository.
pub fn same_repo(a: &str, b: &str) -> bool {
    let common = |f: &str| common_of(f).map(|c| _norm_ws(&c.to_string_lossy()));
    _norm_ws(a) == _norm_ws(b) || common(a).is_some_and(|c| common(b) == Some(c))
}

/// The chat that works as session `name` in `folder`, in words the user can find it by; None when no chat holds that session.
pub fn chat_at(rec: Option<&Value>, name: &str, folder: &str) -> Option<String> {
    let rec = rec.filter(|r| !truthy(vget(r, "unclaimed")))?;
    let app = match vtext(vget(rec, "host")).as_str() {
        "" => match open_at(rec) {
            Some(link) => format!("the manual chat at {link}"),
            None => "the manual chat".to_string(),
        },
        h => format!("the {} chat", app_name(h)),
    };
    Some(format!("{app} of the project folder {folder} (its session: {name})"))
}

/// The address that opens a manual chat, from its session record; None for an auto-shell chat or one with no address.
// Comment (decision): owner 2026-12-30: PM-739 waited in one Gemini chat while the owner looked in another, since the sender's output named only the folder and the session
pub fn open_at(rec: &Value) -> Option<String> {
    super::chatid::chat_id(rec).filter(|id| id.is_manual()).map(|id| id.text().to_string())
}

/// Under a sent message: the line with the address that opens the manual chat working as `name` in `folder`; None when that chat has no address or is an auto-shell chat.
pub fn open_line(name: &str, folder: &str) -> Option<String> {
    let state = crate::storage::own_state_dir(Path::new(folder)).to_string_lossy().into_owned();
    let link = open_at(&record_in(&state, name)?)?;
    Some(format!("    {name} is a manual chat: it opens at {link}"))
}

#[cfg(test)]
mod chat_link_tests {
    use super::*;

    #[test]
    fn chat_at_gives_a_manual_chat_its_address() {
        let rec = json!({"link": "https://chat.example.test/app/a1"});
        let at = chat_at(Some(&rec), "pla", "D:/work/alpha").unwrap();
        assert!(at.starts_with("the manual chat at https://chat.example.test/app/a1 of the project folder D:/work/alpha"), "{at}");
    }

    #[test]
    fn chat_at_without_an_address_stays_as_it_was() {
        let at = chat_at(Some(&json!({"link": "x"})), "pla", "D:/work/alpha").unwrap();
        assert_eq!(at, "the manual chat of the project folder D:/work/alpha (its session: pla)");
        assert_eq!(open_at(&json!({"host": "claude-code", "host_session_id": "h1", "link": "https://chat.example.test/b"})), None);
    }
}

/// Under a sent message: which chat reads it, and how the user wakes that chat when it is idle.
pub fn reach(name: &str, folder: &str, me: &str) -> String {
    let state = crate::storage::own_state_dir(Path::new(folder)).to_string_lossy().into_owned();
    match chat_at(record_in(&state, name).as_ref(), name, folder) {
        // Comment (decision): owner 2026-12-29: "can agy put a listener for this situation please? This's a really bad flow lol": a chat that listens wakes by itself, in Antigravity too (tried that day), so the user is asked to type only when it does not listen
        Some(at) if crate::engine::r2::advisors::listening_in(&state, name) => format!("    it goes to {at}; that chat is listening, so this wakes it: the user has nothing to type there"),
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
