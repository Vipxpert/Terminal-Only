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
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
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
// Comment (invariant): only directives that stay inside their script's own folder are listed; @RUN can touch anything, @GIT_PICK writes another branch, and a word in none of these lists makes the script run alone
const IN_FOLDER: &[&str] = &[
    "SCOPE", "FILE", "HUNK", "NEW_FILE", "END_NEW_FILE", "TEXT_REPLACE", "DELETE_FILE", "RENAME", "TREE", "NOTE_ADD", "NOTE_EDIT", "NOTE_REMOVE", "GIT_COMMIT", "END_GIT_COMMIT", "GIT_PUSH", "GIT_MERGE", "GIT_PULL",
    "GIT_BRANCH", "GIT_TAG",
];
// Comment (decision): owner 2026-12-29 "I've never seen the channel feature comes in play. Press s to switch to another channel prompt. Is it working yet or not?": every script touched its folder, so '@TEAM approve' and a script with only a @MESSAGE stood one behind the other; reading changes nothing, and a message or an ack changes only the mail
const READS: &[&str] = &["SCRIPT", "SESSION", "WORKSPACE", "DESK", "PROBE", "GREP", "FIND", "XREF", "LIST_DIR", "HELP", "MORE", "PING", "GIT_STATUS", "GIT_COMPARE"];
const ON_MAIL: &[&str] = &["MESSAGE", "MSG_ACK"];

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
    let target = WORDS.captures_iter(&script).find(|m| &m[1] == "WORKSPACE" && !m[2].trim().is_empty()).map_or(dir, |m| norm_real_path(m[2].trim()));
    let (mut alone, mut in_folder) = (false, false);
    for m in WORDS.captures_iter(&script) {
        let (word, rest) = (&m[1], m[2].trim());
        if READS.contains(&word) {
            continue;
        }
        if ON_MAIL.contains(&word) {
            on.insert("the mail".to_string());
        } else if word == "TEAM" && rest.to_lowercase().starts_with("approve") {
            on.insert("the team".to_string());
        } else if IN_FOLDER.contains(&word) {
            in_folder = true;
        } else {
            alone = true;
        }
        if word == "GIT_MERGE" {
            let b = rest.split_whitespace().next().unwrap_or("");
            on.insert(format!("branch {}", b.strip_prefix("origin/").unwrap_or(b)));
        }
    }
    if in_folder {
        on.insert(format!("folder {target}"));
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
        match wait_words(o, &open, &|x: &Open| held_review(x, ws)) {
            Some(b) => format!("QUEUED {what} behind {b}"),
            None if desk_is_review(&o.item) => format!("REVIEW READY (non-blocking, keep going) {what}, for {}", age(now() - vget(&o.item, "at").as_f64().unwrap_or_else(now))),
            None => format!("WAITS FOR THE USER {what}, for {}", age(now() - vget(&o.item, "at").as_f64().unwrap_or_else(now))),
        }
    }).collect();
    // Comment (decision): owner 2026-12-28: a chat asked for a key, ended its turn, and nothing would have woken it on that key; the line that names the request says so until a listener runs
    let deaf = if super::advisors::inbox_wakes_on_desk(session) { "" } else { "; NO LISTENER: no key pressed here wakes you, so before your turn ends start '@WAIT_MSG inbox | desk' alone as a background command" };
    Some(format!("DESK TAB NOW (ask the user for a key only for WAITS FOR THE USER; REVIEW READY is non-blocking so keep going; what is not named here is not in the tab{deaf}): {}", bits.join(" | ")))
}

/// A review the chat's own uncommitted edits hold back, in words.
fn held_review(o: &Open, ws: &str) -> Option<String> {
    if !desk_is_review(&o.item) {
        return None;
    }
    review_held(&folder(&o.item, ws), now()).map(|h| format!("{h}, until you commit them"))
}

/// Why a waiting request cannot take its answer yet; None when it may.
// Comment (invariant): the chat's DESK TAB NOW line and the page's channel rows both take their words from here, so they never disagree
fn wait_words(o: &Open, open: &[Open], held: &dyn Fn(&Open) -> Option<String>) -> Option<String> {
    desk_blocker(o, open).map(desk_behind).or_else(|| held(o))
}

/// Where each open request of a chat stands in the page's channels, by id: row (the id its row starts with), step (0 for that head, then in the order they would run), behind (what it waits for directly, or ''), why (the words the chat gets for that wait) and on (what it touches).
pub fn desk_channels(session: &str, ws: &str) -> BTreeMap<String, Value> {
    channel_places(&desk_open_items(session, ws), &|o: &Open| held_review(o, ws))
}

fn channel_places(open: &[Open], held: &dyn Fn(&Open) -> Option<String>) -> BTreeMap<String, Value> {
    let id = |o: &Open| vtext(vget(&o.item, "id"));
    let mut link: HashMap<String, String> = HashMap::new();
    let mut facts: Vec<(String, String, String)> = Vec::new();
    for o in open {
        // Comment (invariant): a run always heads its own row: desk_blocker asked about a run can name another run
        if o.running {
            facts.push((id(o), String::new(), String::new()));
            continue;
        }
        let why = wait_words(o, open, held).unwrap_or_default();
        let behind = desk_blocker(o, open).map(|b| {
            // Comment (invariant): behind a run only because the most runs are going, it shares nothing with that run, so it is a row of its own, not a step of that run's channel
            if !b.running || o.runs.alone || b.runs.alone || o.runs.meets(&b.runs) {
                link.insert(id(o), id(b));
            }
            id(b)
        });
        facts.push((id(o), behind.unwrap_or_default(), why));
    }
    let head_of = |start: String| {
        let (mut k, mut depth, mut seen) = (start, 0usize, HashSet::new());
        while let Some(next) = link.get(&k) {
            if !seen.insert(k.clone()) {
                break;
            }
            k = next.clone();
            depth += 1;
        }
        (k, depth)
    };
    let mut rows: BTreeMap<String, Vec<(usize, bool, f64, String)>> = BTreeMap::new();
    for o in open {
        let (head, depth) = head_of(id(o));
        rows.entry(head).or_default().push((depth, !desk_is_review(&o.item), vget(&o.item, "at").as_f64().unwrap_or(0.0), id(o)));
    }
    let mut placed: HashMap<String, (String, usize)> = HashMap::new();
    for (head, mut members) in rows {
        members.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
        for (step, m) in members.iter().enumerate() {
            placed.insert(m.3.clone(), (head.clone(), step));
        }
    }
    open.iter().zip(facts).map(|(o, (k, behind, why))| {
        let mut on: Vec<String> = o.runs.on.iter().cloned().collect();
        if o.runs.alone {
            on.insert(0, "runs beside nothing".into());
        }
        let (row, step) = placed.get(&k).cloned().unwrap_or((k.clone(), 0));
        (k, json!({"row": row, "step": step, "behind": behind, "why": why, "on": on}))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(all: &[(&Value, bool)], held: &dyn Fn(&Open) -> Option<String>) -> BTreeMap<String, Value> {
        let open: Vec<Open> = all.iter().map(|(i, r)| desk_as_open(i, *r, "/tmp")).collect();
        channel_places(&open, held)
    }

    fn free(_: &Open) -> Option<String> {
        None
    }

    #[test]
    fn a_chain_is_one_row_of_steps_and_unrelated_ones_are_rows_of_their_own() {
        let a = ask("1", 1.0, "/tmp/chan-a", "@SESSION x | y\n@FILE /a.py");
        let b = ask("2", 2.0, "/tmp/chan-a", "@GIT_COMMIT fix: x\n/a.py\n@END_GIT_COMMIT");
        let c = ask("3", 3.0, "/tmp/chan-a", "@GIT_PUSH");
        let p = places(&[(&a, false), (&b, false), (&c, false)], &free);
        for (k, s) in [("1", 0), ("2", 1), ("3", 2)] {
            assert_eq!((p[k]["row"].as_str(), p[k]["step"].as_u64()), (Some("1"), Some(s)), "{k}");
        }
        assert_eq!((p["1"]["behind"].as_str(), p["2"]["behind"].as_str()), (Some(""), Some("1")));
        assert!(p["1"]["why"].as_str() == Some("") && !p["2"]["why"].as_str().unwrap().is_empty());
        assert!(p["1"]["on"].as_array().unwrap().iter().any(|x| x.as_str().unwrap().starts_with("folder ")));
        let other = ask("4", 4.0, "/tmp/chan-b", "@GIT_PUSH");
        let q = places(&[(&a, false), (&other, false)], &free);
        assert_eq!((q["1"]["row"].as_str(), q["4"]["row"].as_str(), q["4"]["step"].as_u64()), (Some("1"), Some("4"), Some(0)));
        let runs = ask("5", 5.0, "/tmp/chan-c", "@RUN make");
        assert_eq!(places(&[(&runs, false)], &free)["5"]["on"][0].as_str(), Some("runs beside nothing"));
    }

    #[test]
    fn a_run_always_heads_its_own_row() {
        let r1 = ask("1", 1.0, "/tmp/chan-a", "@FILE /a.py");
        let r2 = ask("2", 2.0, "/tmp/chan-a", "@FILE /b.py");
        let p = places(&[(&r1, true), (&r2, true)], &free);
        for k in ["1", "2"] {
            assert_eq!((p[k]["row"].as_str(), p[k]["step"].as_u64(), p[k]["behind"].as_str()), (Some(k), Some(0), Some("")), "{k}");
        }
    }

    #[test]
    fn a_request_held_only_by_the_most_runs_is_a_row_of_its_own() {
        let going: Vec<Value> = (0..3).map(|i| ask(&i.to_string(), i as f64, &format!("/tmp/chan-{i}"), "@GIT_PUSH")).collect();
        let next = ask("9", 9.0, "/tmp/chan-9", "@GIT_PUSH");
        let mut all: Vec<(&Value, bool)> = going.iter().map(|g| (g, true)).collect();
        all.push((&next, false));
        let p = places(&all, &free);
        assert_eq!((p["9"]["row"].as_str(), p["9"]["step"].as_u64()), (Some("9"), Some(0)));
        assert!(!p["9"]["behind"].as_str().unwrap().is_empty() && !p["9"]["why"].as_str().unwrap().is_empty(), "it says why it waits");
    }

    #[test]
    fn a_review_held_by_the_chats_edits_heads_its_row_with_the_reason() {
        let h = ask("5", 5.0, "/tmp/chan-h", "@GIT_PUSH");
        let held = |o: &Open| (vtext(vget(&o.item, "id")) == "5").then(|| "2 uncommitted file(s), until you commit them".to_string());
        let p = places(&[(&h, false)], &held);
        assert_eq!((p["5"]["row"].as_str(), p["5"]["step"].as_u64(), p["5"]["behind"].as_str()), (Some("5"), Some(0), Some("")));
        assert!(p["5"]["why"].as_str().unwrap().ends_with("until you commit them"));
    }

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

    #[test]
    fn messages_reads_and_a_team_approval_touch_no_folder() {
        let edit = ask("1", 1.0, "/tmp/chan-a", "@SCRIPT [C: x]\n@SESSION x | y\n@FILE /a.py");
        let tell = ask("2", 2.0, "/tmp/chan-a", "@SCRIPT [P: tell]\n@SESSION x | y\n@MESSAGE other:z | hello | wait none");
        let team = ask("3", 3.0, "/tmp/chan-a", "@SESSION x | y\n@TEAM approve");
        let read = ask("4", 4.0, "/tmp/chan-a", "@SESSION x | y\n@PROBE /a.py | Lines | 1-5\n@GREP foo | in *.rs");
        let ack = ask("5", 5.0, "/tmp/chan-a", "@SESSION x | y\n@MSG_ACK M-1 | ok");
        let c1 = ask("6", 6.0, "/tmp/chan-a", "@GIT_COMMIT fix: a\n/a.py\n@END_GIT_COMMIT");
        let c2 = ask("7", 7.0, "/tmp/chan-a", "@GIT_COMMIT fix: b\n/b.py\n@END_GIT_COMMIT");
        for running in [true, false] {
            for me in [&tell, &team, &read] {
                assert_eq!(blocked(me, &[(&edit, running)]), None, "{} beside an edit of its folder", me["id"]);
            }
            assert_eq!(blocked(&team, &[(&tell, running)]), None, "a message and a team approval");
            assert_eq!(blocked(&ack, &[(&tell, running)]).as_deref(), Some("2"), "the mail itself goes in order");
            assert_eq!(blocked(&c2, &[(&c1, running)]).as_deref(), Some("6"), "two commits of one folder still queue");
        }
        let t = desk_as_open(&tell, false, "/tmp");
        assert!(!t.runs.alone && t.runs.on.contains("the mail") && !t.runs.on.iter().any(|n| n.starts_with("folder ")), "{:?}", t.runs);
        assert!(desk_as_open(&ask("8", 8.0, "/tmp/chan-a", "@TEAM disband"), false, "/tmp").runs.alone, "what is not known still runs alone");
        assert!(desk_as_open(&ask("9", 9.0, "/tmp/chan-a", "@MESSAGE z | hi\n@RUN make"), false, "/tmp").runs.alone);
    }
}
