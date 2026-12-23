// /llm_harness/rust/crates/harness-core/src/engine/r2/deskchannel.rs
//! Execution channels of the desk: which requests may run side by side, and which wait for another. The harness decides
//! it from what a request touches; a chat has no directive for it.

use super::desk::*;
use super::deskact::*;
use super::deskopen::*;
use super::deskproxy::*;
use super::deskreview::*;
use super::pyutil::*;
use super::stubs::*;
use crate::engine::common::*;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashSet};
use std::path::Path;
use std::sync::{LazyLock, Mutex};

/// The most runs one chat's desk has going at once.
const CHANNELS_MAX: usize = 3;

/// What a request touches. Two that share a name run one after the other; one that is alone runs beside nothing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Touch {
    pub alone: bool,
    pub on: BTreeSet<String>,
}

impl Touch {
    fn meets(&self, other: &Touch) -> bool {
        !self.on.is_disjoint(&other.on)
    }
}

/// A request with no result yet, and what it touches while it runs and while it waits.
pub struct Open {
    pub item: Value,
    pub running: bool,
    runs: Touch,
    waits: Touch,
}

static WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\s*@(\w+)[ \t]*(.*)$").unwrap());
// Comment (invariant): only directives that stay inside their script's own folder are listed; @RUN can touch anything, @GIT_PICK writes another branch, and a word not listed here makes the script run alone
const IN_FOLDER: [&str; 33] = [
    "SESSION", "WORKSPACE", "DESK", "SCOPE", "PROBE", "GREP", "FIND", "XREF", "LIST_DIR", "HELP", "MORE", "FILE", "HUNK", "NEW_FILE", "END_NEW_FILE", "TEXT_REPLACE", "DELETE_FILE", "RENAME",
    "TREE", "NOTE_ADD", "NOTE_EDIT", "NOTE_REMOVE", "MESSAGE", "MSG_ACK", "GIT_STATUS", "GIT_COMPARE", "GIT_COMMIT", "END_GIT_COMMIT", "GIT_PUSH", "GIT_MERGE", "GIT_PULL", "GIT_BRANCH", "GIT_TAG",
];

fn folder(item: &Value, ws: &str) -> String {
    let own = vget(item, "ws");
    norm_real_path(&if truthy(own) { py_str(own) } else { ws.to_string() })
}

// Comment (constraint): install_kept (r4b/install.rs) prints this when it starts; the install that reads the project's own folder has other words and keeps holding that folder
const FROM_A_COPY: &str = "from a copy of its own;";

/// Whether a kept review has come to its install, which works in a copy of its own.
// Comment (decision): owner 2026-12-23: the reinstall after a p held every other request back for 9 to 32 minutes, a merge and an @UNSEND among them; the keep itself takes seconds, and install_kept reads nothing of the project's folder
fn installs(item: &Value) -> bool {
    static SEEN: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
    let live = desk_live_path(item);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if seen.contains(&live) {
        return true;
    }
    let now = std::fs::read(&live).is_ok_and(|b| String::from_utf8_lossy(&b).lines().any(|l| l.trim_start().starts_with("installing the kept harness") && l.contains(FROM_A_COPY)));
    if now {
        seen.insert(live);
    }
    now
}

fn touch(item: &Value, ws: &str, running: bool) -> Touch {
    let dir = folder(item, ws);
    let mut on = BTreeSet::new();
    let argv = strs(vget(item, "argv"));
    if desk_is_review(item) {
        if running && installs(item) {
            return Touch { alone: false, on: BTreeSet::from(["the installer".to_string()]) };
        }
        let trust = load_json(Path::new(&trust_path()), json!({}));
        let base = vtext(vget(vget(vget(&trust, &dir), "checkpoint"), "base_branch"));
        if !base.is_empty() {
            on.insert(format!("branch {base}"));
        }
        on.insert(format!("trust {dir}"));
        on.insert(format!("folder {dir}"));
        return Touch { alone: false, on };
    }
    if !argv.is_empty() {
        let trust = argv[0] == "--trust";
        on.insert(format!("folder {dir}"));
        if trust {
            on.insert(format!("trust {dir}"));
        }
        return Touch { alone: !trust, on };
    }
    let sc = vget(item, "script");
    let script = if truthy(sc) { py_str(sc) } else { String::new() };
    let (mut alone, mut other) = (false, false);
    for m in WORDS.captures_iter(&script) {
        let (word, rest) = (&m[1], m[2].trim());
        alone |= !IN_FOLDER.contains(&word);
        if word == "WORKSPACE" && !rest.is_empty() {
            other = true;
            on.insert(format!("folder {}", norm_real_path(rest)));
        }
        if word == "GIT_MERGE" {
            let b = rest.split_whitespace().next().unwrap_or("");
            on.insert(format!("branch {}", b.strip_prefix("origin/").unwrap_or(b)));
        }
    }
    if !other {
        on.insert(format!("folder {dir}"));
    }
    Touch { alone, on }
}

pub fn desk_as_open(item: &Value, running: bool, ws: &str) -> Open {
    let runs = touch(item, ws, running);
    let mut waits = runs.clone();
    if desk_is_review(item) {
        // Comment (decision): a waiting review holds back what needs its answer (a merge of its branch, a new --trust), not every script of its folder: a review the chat is still adding to would hold the very script the chat waits for
        waits.on.retain(|n| !n.starts_with("folder "));
    }
    Open { item: item.clone(), running, runs, waits }
}

/// The requests of this chat's desk that have no result yet.
pub fn desk_open_items(session: &str, ws: &str) -> Vec<Open> {
    desk_pending(session).iter().map(|i| desk_as_open(i, Path::new(&desk_live_path(i)).exists() && desk_claim_live(i, None), ws)).collect()
}

/// The request this one is queued behind, or None when it may take its answer now: a run that touches the same, or one sent before it that does and still waits.
pub fn desk_blocker<'a>(me: &Open, all: &'a [Open]) -> Option<&'a Open> {
    let id = |o: &Open| vtext(vget(&o.item, "id"));
    let mine = id(me);
    let others: Vec<&Open> = all.iter().filter(|o| id(o) != mine).collect();
    let going: Vec<&&Open> = others.iter().filter(|o| o.running).collect();
    if let Some(r) = going.iter().find(|r| me.runs.alone || r.runs.alone || me.runs.meets(&r.runs)) {
        return Some(**r);
    }
    if going.len() >= CHANNELS_MAX {
        return Some(*going[0]);
    }
    // Comment (order): a review comes before whatever needs its answer, even when that was sent first; everything else goes in the order it was sent. Owner 2026-12-23: a review and the merge that needs it both said WAITS FOR YOU, the y on the merge came first and merged nothing, and it had to be sent and approved again
    let place = |o: &Open| (!desk_is_review(&o.item), vget(&o.item, "at").as_f64().unwrap_or(0.0), id(o));
    let here = place(me);
    others.into_iter().filter(|o| !o.running && place(o) < here && me.waits.meets(&o.waits)).min_by(|a, b| place(a).partial_cmp(&place(b)).unwrap_or(std::cmp::Ordering::Equal))
}

/// What a queued request waits for, in words: the end of a run, or the user's answer to another request.
pub fn desk_behind(blocker: &Open) -> String {
    if blocker.running {
        return format!("{}, nothing for you to do yet", cprefix(&desk_item_summary(&blocker.item), 60));
    }
    if desk_is_review(&blocker.item) {
        return "the --trust review above, answer that one first".into();
    }
    format!("{}, answer that one first", cprefix(&desk_item_summary(&blocker.item), 60))
}

/// A run that printed nothing for this long may be stuck.
const SILENT_S: f64 = 300.0;

fn age(s: f64) -> String {
    let s = s.max(0.0) as i64;
    if s < 60 { format!("{s}s") } else if s < 3600 { format!("{}m", s / 60) } else { format!("{}h {}m", s / 3600, s % 3600 / 60) }
}

/// What this chat's desk tab holds now, for the chat: what runs and when it last printed, what waits for the user, and what is queued behind what. None when nothing is open.
// Comment (decision): owner 2026-12-23: a chat asked for a key for half an hour while a reinstall held the tab, and later for a y on a prompt that was not there; it learned both from the owner's paste. How each request ended already comes as THE USER RAN
pub fn desk_state_line(session: &str, ws: &str) -> Option<String> {
    let open = desk_open_items(session, ws);
    if open.is_empty() {
        return None;
    }
    let since = |p: &str| std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok()).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    let bits: Vec<String> = open.iter().map(|o| {
        let what = cprefix(&desk_item_summary(&o.item), 80).to_string();
        if o.running {
            let quiet = since(&desk_live_path(&o.item));
            let stuck = if quiet > SILENT_S { ", so it may be stuck: say so to the user, who stops it with e" } else { "" };
            return format!("RUNNING {what}, for {}, last printed {} ago{stuck}", age(since(&format!("{}.claim", desk_result_path(&o.item)))), age(quiet));
        }
        let held = || review_held(&folder(&o.item, ws), now()).map(|h| format!("{h}, until you commit them"));
        match desk_blocker(o, &open).map(desk_behind).or_else(|| if desk_is_review(&o.item) { held() } else { None }) {
            Some(b) => format!("QUEUED {what} behind {b}"),
            None => format!("WAITS FOR THE USER {what}, for {}", age(now() - vget(&o.item, "at").as_f64().unwrap_or_else(now))),
        }
    }).collect();
    Some(format!("DESK TAB NOW (ask the user for a key only for what WAITS FOR THE USER; what is not named here is not in the tab): {}", bits.join(" | ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(id: &str, at: f64, ws: &str, script: &str) -> Value {
        json!({"id": id, "session": "chan", "at": at, "ws": ws, "script": script})
    }

    fn blocked(me: &Value, all: &[(&Value, bool)]) -> Option<String> {
        let open: Vec<Open> = all.iter().map(|(i, r)| desk_as_open(i, *r, "/tmp")).collect();
        desk_blocker(&desk_as_open(me, false, "/tmp"), &open).map(|o| vtext(vget(&o.item, "id")))
    }

    #[test]
    fn only_what_touches_the_same_waits() {
        let edit = ask("1", 1.0, "/tmp/chan-a", "@SESSION x | y\n@FILE /a.py");
        let same = ask("2", 2.0, "/tmp/chan-a", "@GIT_COMMIT fix: x\n/a.py\n@END_GIT_COMMIT");
        let else_where = ask("3", 3.0, "/tmp/chan-b", "@GIT_MERGE feat\n@GIT_PUSH");
        let named = ask("4", 4.0, "/tmp/chan-b", "@WORKSPACE /tmp/chan-a\n@GIT_PUSH");
        let runs = ask("5", 5.0, "/tmp/chan-c", "@RUN make");
        for running in [true, false] {
            assert_eq!(blocked(&same, &[(&edit, running)]).as_deref(), Some("1"), "one folder, in order");
            assert_eq!(blocked(&named, &[(&edit, running)]).as_deref(), Some("1"), "the folder the script names counts");
            assert_eq!(blocked(&else_where, &[(&edit, running)]), None, "another folder is free");
        }
        assert_eq!(blocked(&edit, &[(&same, false)]), None, "the first one never waits for a later one");
        assert_eq!(blocked(&runs, &[(&edit, true)]).as_deref(), Some("1"), "a script that can touch anything runs beside nothing");
        assert_eq!(blocked(&else_where, &[(&runs, true)]).as_deref(), Some("5"));
        assert_eq!(blocked(&else_where, &[(&runs, false)]), None, "it waits only for its own turn");
    }

    #[test]
    fn at_most_three_run_at_once() {
        let going: Vec<Value> = (0..3).map(|i| ask(&i.to_string(), i as f64, &format!("/tmp/chan-{i}"), "@GIT_PUSH")).collect();
        let next = ask("9", 9.0, "/tmp/chan-9", "@GIT_PUSH");
        let all: Vec<(&Value, bool)> = going.iter().map(|g| (g, true)).collect();
        assert!(blocked(&next, &all).is_some());
        assert_eq!(blocked(&next, &all[..2]), None);
    }
}
