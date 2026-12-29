// /llm_harness/rust/crates/harness-core/src/engine/r2/unfinished.rs
// harness.py 7380-7560: reply waits and deadlocks, the unfinished-work report, and the footer's session context.

use super::pyutil::*;
use super::scopes::*;
use super::swarm::swarm_path;
use super::sessions::*;
use super::stubs::*;
use super::{CURRENT_SESSION, _DIRTY, _FOOT_CTX};
use crate::engine::common::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

/// (waiter, recipient, message) for each message a session still waits on for a reply the recipient has not sent.
pub fn unanswered_reply_waits(reg: &Value) -> Vec<(String, String, Value)> {
    // Comment (decision): @MSG_ACK hides a message from its recipient while a sender that waits for a reply stays blocked, so the recipient saw nothing and the sender waited for good (seen in another project, 2026-12-07); the recipient's footer, its acks and the deadlock check read this
    let store = load_json(Path::new(&messages_path()), json!({"seq": 0, "msgs": []}));
    let mut by_id: HashMap<String, Value> = HashMap::new();
    if let Some(a) = vget(&store, "msgs").as_array() {
        for m in a {
            by_id.insert(vtext(vget(m, "id")).to_uppercase(), m.clone());
        }
    }
    let mut out = vec![];
    let mut items: Vec<(&String, &Value)> = reg.as_object().map(|o| o.iter().collect()).unwrap_or_default();
    items.sort_by(|a, b| a.0.cmp(b.0));
    for (waiter, rec) in items {
        let w = vget(rec, "waiting_msg");
        if truthy(vget(w, "peer")) {
            continue;
        }
        let mids: Vec<String> = vget(w, "mids").as_array().map(|a| a.iter().map(vstr).collect()).unwrap_or_default();
        let rules = vget(w, "rules");
        let correlated: HashSet<String> = vget(w, "correlated").as_array().map(|a| a.iter().map(vstr).collect()).unwrap_or_default();
        let mut open_to: HashMap<String, i64> = HashMap::new();
        for m2 in &mids {
            if let Some(r) = by_id.get(&m2.to_uppercase()).and_then(|m| m.get("receipts")).and_then(|r| r.as_object()) {
                for t2 in r.keys() {
                    *open_to.entry(t2.clone()).or_insert(0) += 1;
                }
            }
        }
        for mid in &mids {
            let Some(m) = by_id.get(&mid.to_uppercase()) else { continue };
            let rule = rules.get(mid.as_str()).map(vstr).unwrap_or_else(|| "ack".into());
            if !truthy(m) || !correlated.contains(mid) || !(rule == "reply" || rule == "both") {
                continue;
            }
            let since = if truthy(vget(m, "time")) { py_float(&m["time"]) } else { py_float(vget(w, "started_at")) };
            let mut tos: Vec<String> = vget(m, "receipts").as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
            tos.sort();
            for to in tos {
                if to != *waiter && has(reg, &to) {
                    let mid_arg = if open_to.get(&to).copied().unwrap_or(0) > 1 { Some(mid.as_str()) } else { None };
                    if _new_replies_since(waiter, &[to.clone()], since, mid_arg).is_empty() {
                        out.push((waiter.clone(), to.clone(), m.clone()));
                    }
                }
            }
        }
    }
    out
}

/// One deadlock circle: the chats in it, and (waiter, holder, paths) around it.
pub type Deadlock = (Vec<String>, Vec<(String, String, Vec<String>)>);

/// Circles in who-waits-on-whom: each chat waits on a file the next one still holds, or on its reply to a message, so none of them can finish.
pub fn find_deadlocks(reg: &Value) -> Vec<Deadlock> {
    let mut edges: BTreeMap<String, BTreeMap<String, Vec<String>>> = BTreeMap::new();
    if let Some(o) = reg.as_object() {
        for (me, rec) in o {
            for w in vget(rec, "waiting").as_array().cloned().unwrap_or_default() {
                let owner = vtext(vget(&w, "owner"));
                let held: Vec<String> = vget(vget(vget(reg, &owner), "scope"), "paths").as_array().map(|a| a.iter().map(vstr).collect()).unwrap_or_default();
                let path = vstr(vget(&w, "path"));
                if !owner.is_empty() && owner != *me && has(reg, &owner) && !held.is_empty() && !scope_overlap(&[path.clone()], &held).is_empty() {
                    edges.entry(me.clone()).or_default().entry(owner).or_default().push(path);
                }
            }
        }
    }
    for (waiter, to, m) in unanswered_reply_waits(reg) {
        edges.entry(waiter).or_default().entry(to).or_default().push(format!("msg:{}", vstr(vget(&m, "id"))));
    }
    let mut found: Vec<Vec<String>> = vec![];
    fn walk(edges: &BTreeMap<String, BTreeMap<String, Vec<String>>>, start: &str, node: &str, trail: Vec<String>, found: &mut Vec<Vec<String>>) {
        if let Some(nexts) = edges.get(node) {
            for nxt in nexts.keys() {
                if nxt == start && trail.len() >= 2 {
                    found.push(trail.clone());
                } else if !trail.contains(nxt) && nxt.as_str() > start {
                    let mut t = trail.clone();
                    t.push(nxt.clone());
                    walk(edges, start, nxt, t, found);
                }
            }
        }
    }
    for start in edges.keys() {
        walk(&edges, start, start, vec![start.clone()], &mut found);
    }
    let circles: Vec<Deadlock> = found
        .into_iter()
        .map(|names| {
            let det = names
                .iter()
                .enumerate()
                .map(|(i, a)| {
                    let b = names[(i + 1) % names.len()].clone();
                    (a.clone(), b.clone(), edges[a][&b].clone())
                })
                .collect();
            (names, det)
        })
        .collect();
    // Comment (decision): a circle of message waits alone is no deadlock: a script that only sends messages or acks skips the wait lock (enforce_session_wait), so each chat can still answer
    circles.into_iter().filter(|c| c.1.iter().any(|(_, _, paths)| paths.iter().any(|p| !p.starts_with("msg:")))).collect()
}

pub const UNFINISHED_HEAD: &str = "=== UNFINISHED WORK (git mode; per session: changed files not committed, waits, hand-outs, worker commits not merged) ===";

/// Git mode only: one line per session in the middle of something, then one line for changed files no session changed through the harness. -> the lines; [] outside git mode.
pub fn unfinished_work_lines(reg: &Value, current: Option<&str>) -> Vec<String> {
    // Comment (decision): the owner wants the footer to say which session has unfinished, in-progress or uncommitted work, with its name, aim and chat address (2026-12-09); outside git mode there is no commit to compare with, so nothing is shown
    if g(&MODE) != "git" {
        return vec![];
    }
    // Comment (workaround): a worker's footer asks the same -uall status the dirty signal asks, so the footer's cache answers it; a new untracked folder then lists its files instead of one folder line
    let (rc, out, _) = run_git(&["status", "--porcelain", if footer_lean() { "-uall" } else { "--untracked-files=normal" }]);
    let mut dirty: Vec<String> = vec![];
    if rc == 0 {
        for l in splitlines(&out) {
            let tail = l.get(3..).unwrap_or("");
            let p = tail.split(" -> ").last().unwrap_or("").trim().trim_matches('"').to_string();
            // Comment (decision): the harness's own memory and the host trim file change on their own and are no session's work
            if !p.is_empty() && !crate::storage::in_memory_dir(&p) && p != ".claude/settings.local.json" {
                dirty.push(p);
            }
        }
    }
    let trust = load_json(Path::new(&trust_path()), json!({}));
    let t = match vget(&trust, &trust_key()) {
        v if truthy(v) => v.clone(),
        _ => json!({}),
    };
    // Comment (constraint): uncommitted_sessions caches git status the first time a run asks, which is before this script's changes apply; the footer comes after them, so the cache is dropped here and a file this script changed counts for its session in the same run, not as changed by no session
    _DIRTY.lock().unwrap().clear();
    let mut work: Vec<(String, Vec<String>)> = vec![];
    let mut held: HashSet<String> = HashSet::new();
    if let Some(o) = reg.as_object() {
        for (n, r) in o {
            // Comment (constraint): this runs in every footer, and the history scan behind own_uncommitted is the slow part, so it is skipped when git reports no changed file
            let (why, pend) = session_unfinished(n, r, &t, !dirty.is_empty());
            held.extend(pend);
            if !why.is_empty() {
                work.push((n.clone(), why));
            }
        }
    }
    let roster = if footer_lean() { json!({}) } else { load_json(Path::new(&swarm_path()), json!({})) };
    let empty = serde_json::Map::new();
    let roster_o = roster.as_object().unwrap_or(&empty);
    // Comment (workaround): a leader's roster keeps every worker it ever opened (14 on the owner's drive, 2026-12-14) and asking git about each branch cost about 0.65 s apiece there, so one ref listing says which branches still exist
    let mut heads: Option<HashSet<String>> = None;
    if roster_o.values().any(|w| truthy(vget(w, "branch"))) {
        let (rc, out, _) = run_git(&["for-each-ref", "--format=%(refname)", "refs/heads"]);
        heads = if rc == 0 { Some(splitlines(&out).into_iter().map(String::from).collect()) } else { None };
    }
    for (wn, w) in roster_o {
        let br = vtext(vget(w, "branch"));
        let refn = format!("refs/heads/{br}");
        let exists = !br.is_empty()
            && match &heads {
                Some(h) => h.contains(&refn),
                None => run_git(&["rev-parse", "--verify", "--quiet", &refn]).0 == 0,
            };
        if exists {
            let ahead = run_git(&["rev-list", "--count", &format!("HEAD..{br}")]).1.trim().to_string();
            if !(ahead.is_empty() || ahead == "0") {
                let leader = vtext(vget(w, "leader"));
                let line = format!("swarm worker of {}: {} commit(s) on {} not merged (@GIT_MERGE {})", if leader.is_empty() { "?" } else { &leader }, ahead, br, br);
                match work.iter_mut().find(|(n, _)| n == wn) {
                    Some((_, v)) => v.push(line),
                    None => work.push((wn.clone(), vec![line])),
                }
            }
        }
    }
    let mut order: Vec<String> = work.iter().map(|(n, _)| n.clone()).collect();
    order.sort_by(|a, b| {
        let ka = (Some(a.as_str()) != current, -py_float(vget(vget(reg, a), "last_active")));
        let kb = (Some(b.as_str()) != current, -py_float(vget(vget(reg, b), "last_active")));
        ka.partial_cmp(&kb).unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut rows = vec![];
    for n in order {
        let r = match vget(reg, &n) {
            v if truthy(v) => v.clone(),
            _ => json!({"aim": vget(vget(&roster, &n), "aim").clone()}),
        };
        let why = &work.iter().find(|(k, _)| *k == n).unwrap().1;
        let aim = vtext(vget(&r, "aim"));
        rows.push(format!("  {}{} | aim: {} | chat: {} | {}", n, if Some(n.as_str()) == current { " (this chat)" } else { "" }, if aim.is_empty() { "not set" } else { &aim }, continue_in(&r), why.join("; ")));
    }
    let free: Vec<&String> = dirty.iter().filter(|p| !held.contains(*p)).collect();
    if !free.is_empty() {
        let shown: Vec<String> = free.iter().take(5).map(|p| format!("/{p}")).collect();
        rows.push(format!("  changed by no session: {} file(s) not committed: {}{}", free.len(), shown.join(", "), if free.len() > 5 { ", ..." } else { "" }));
    }
    rows
}

pub const UNFINISHED_NONE: &str = "=== UNFINISHED WORK: none (no session holds changed files, waits or hand-outs, and nothing is left uncommitted or unmerged) ===";

/// The unfinished-work report: the UNFINISHED_HEAD block, or UNFINISHED_NONE when nothing is unfinished; '' outside git mode or a project.
pub fn unfinished_report(current: Option<&str>) -> String {
    // Comment (constraint): a project need not have a .llm_harness folder in it, so being inside a git work tree is what says this is a project to report on
    if g(&MODE) != "git" || (!footer_lean() && run_git(&["rev-parse", "--is-inside-work-tree"]).0 != 0) {
        return String::new();
    }
    let mut reg = load_json(Path::new(&sessions_path()), json!({}));
    if !truthy(&reg) {
        reg = json!({});
    }
    let rows = unfinished_work_lines(&reg, current);
    if rows.is_empty() {
        UNFINISHED_NONE.to_string()
    } else {
        format!("{}\n{}", UNFINISHED_HEAD, rows.join("\n"))
    }
}

/// The footer's last block: printed after the rules, so it is the last thing above the copy and PASTE IT INTO.
pub fn print_unfinished_report() {
    let _place = crate::engine::r1::footer_more::hang_place("looking for unfinished work");
    // Comment (decision): owner 2026-12-09: the report sat in the session lines above the whole rules print, about 30 KB above where the user looks, and a clean project printed nothing, so its absence looked like a missing feature; it now ends the footer and says none in one line
    let cur = CURRENT_SESSION.lock().unwrap().clone();
    let tp = session_tree_pending_line(cur.as_deref());
    if !tp.is_empty() {
        println!("{tp}");
    }
    let mut r = unfinished_report(cur.as_deref());
    // Comment (decision): docs/specs/team-and-roles.md 1d: only the git holder sees every session's unfinished work; another chat sees its own, what it waits on and one line naming the holder; the user's terminal commands (unfinished_tail) keep the full list
    if let (Some(c), true) = (cur.as_deref(), r.starts_with(UNFINISHED_HEAD)) {
        let reg = load_json(Path::new(&sessions_path()), json!({}));
        let rows: Vec<String> = r.lines().skip(1).map(String::from).collect();
        if let Some(short) = super::githolder::shorten_rows(&rows, &reg, c, super::githolder::holder(&super::githolder::load()).as_deref()) {
            r = if short.is_empty() { UNFINISHED_NONE.to_string() } else { format!("{}\n{}", UNFINISHED_HEAD, short.join("\n")) };
        }
    }
    // Comment (decision): the holder's footer counts the release lines since the last tag; a project with one session notices nothing new, so it is left out there
    if let Some(c) = cur.as_deref().filter(|_| g(&MODE) == "git") {
        let reg = load_json(Path::new(&sessions_path()), json!({}));
        if reg.as_object().map_or(0, |o| o.len()) > 1 && super::githolder::holder(&super::githolder::load()).as_deref() == Some(c) {
            if let Some(l) = super::githolder::release_count_line(&super::githolder::release_lines()) {
                r = if r.starts_with(UNFINISHED_HEAD) { format!("{r}\n{l}") } else { format!("{UNFINISHED_HEAD}\n{l}") };
            }
        }
        // Comment (decision): owner 2026-12-24: finished work must not stay open, so the holder sees the count of served items not settled since a merge; in a project with one session the holder is that session, so it sees it too
        if super::githolder::holder(&super::githolder::load()).as_deref() == Some(c) {
            if let Some(l) = super::serves::count_line() {
                r = if r.starts_with(UNFINISHED_HEAD) { format!("{r}\n{l}") } else { format!("{UNFINISHED_HEAD}\n{l}") };
            }
        }
    }
    // Comment (constraint): only an auto-shell chat gets the short form: in a manual chat the user reads this report in their own terminal, where nothing earlier shows it
    // Comment (decision): leader PM-486: a leader with workers got the whole list again on nearly every run when one commit count changed; each row is due once per prompt on its own text, with 'Nm ago' left out, so only the sessions that changed print again
    let agent = crate::engine::r1::stubs::agent_mode();
    let out = unfinished_print(&r, &|row| crate::engine::r3::glossary::line_due(&format!("unfinished:{}", row.split_whitespace().next().unwrap_or("")), &unfinished_key(row)), !agent || refresh_run());
    if !out.is_empty() {
        println!("{out}");
    }
}

/// A row as the once-per-prompt check sees it: without any 'Nm ago', which moves every minute although nothing changed.
pub fn unfinished_key(row: &str) -> String {
    regex::Regex::new(r"\b\d+[smhd] ago\b").unwrap().replace_all(row, "").into_owned()
}

/// The report as printed: in full when `all` (a manual chat, a refresh) or when every row is due (its first print this prompt), else one short line and only the rows that changed. `due` is asked once for every row, so each is marked seen.
pub fn unfinished_print(report: &str, due: &dyn Fn(&str) -> bool, all: bool) -> String {
    if !report.starts_with(UNFINISHED_HEAD) {
        return report.to_string();
    }
    let rows: Vec<&str> = report.lines().skip(1).collect();
    let fresh: Vec<bool> = rows.iter().map(|r| due(r)).collect();
    if all || fresh.iter().all(|d| *d) {
        return report.to_string();
    }
    let changed: Vec<&str> = rows.iter().zip(&fresh).filter(|(_, d)| **d).map(|(r, _)| *r).collect();
    if changed.is_empty() {
        return format!("=== UNFINISHED WORK: {} item(s), unchanged since they were listed in full earlier in this prompt ===", rows.len());
    }
    format!("=== UNFINISHED WORK: {} item(s), in full earlier in this prompt; {} changed since: ===\n{}", rows.len(), changed.len(), changed.join("\n"))
}

/// True when the report prints as one 'unchanged' line: an auto-shell chat that saw it in full earlier, and never on a refresh.
pub fn unfinished_short(report: &str, agent: bool, due: bool, refresh: bool) -> bool {
    // Comment (decision): owner 2026-12-24: "The purpose of a refresh is to give back the exact text that would get lost ... Not to show that something is unchanged", so @L1_REFRESH and the first run after a compaction print the list in full
    report.starts_with(UNFINISHED_HEAD) && agent && !due && !refresh
}

fn refresh_run() -> bool {
    crate::engine::r4::footer_body::refresh_now()
}

/// The unfinished-work report for the end of a terminal command's output, which has no script footer to carry it.
pub fn unfinished_tail(text: &str) -> String {
    // Comment (decision): owner 2026-12-09: the report printed only in a script's footer, so the user's own terminal commands ended at PASTE IT INTO without saying which sessions still hold, changed or wait on something
    if text.contains("=== NEXT SCRIPT NUMBER") {
        return String::new();
    }
    let cur = CURRENT_SESSION.lock().unwrap().clone();
    let r = unfinished_report(cur.as_deref());
    if r.is_empty() { r } else { format!("\n{r}") }
}

// Comment (decision): the session list's lines are footer rules on per-session signals (the sessions group of the signal table); print_sessions sets which session and registry they read (_FOOT_CTX), and a signal read anywhere else reads this chat's own
pub fn foot_session() -> Option<String> {
    let s = _FOOT_CTX.lock().unwrap().session.clone();
    match s {
        Some(x) => x,
        None => CURRENT_SESSION.lock().unwrap().clone(),
    }
}

pub fn foot_reg() -> Value {
    let r = _FOOT_CTX.lock().unwrap().reg.clone();
    r.unwrap_or_else(load_sessions_synced)
}

pub fn foot_mine() -> Value {
    let reg = foot_reg();
    match foot_session().and_then(|s| reg.get(&s).cloned()) {
        Some(v) if truthy(&v) => v,
        _ => json!({}),
    }
}

pub fn foot_state() -> Value {
    let s = _FOOT_CTX.lock().unwrap().state.clone();
    s.unwrap_or_else(load_state)
}

#[cfg(test)]
mod short_tests {
    use super::*;

    #[test]
    fn a_refresh_prints_unfinished_work_in_full() {
        let r = format!("{UNFINISHED_HEAD}\n  a | holds files");
        assert!(unfinished_short(&r, true, false, false), "seen earlier in an auto-shell chat: the short line");
        assert!(!unfinished_short(&r, true, false, true), "a refresh gives the full list back");
        assert!(!unfinished_short(&r, false, false, false), "a manual chat always reads it in full");
        assert!(!unfinished_short(&r, true, true, false), "due again: in full");
        assert!(!unfinished_short(UNFINISHED_NONE, true, false, false));
    }

    #[test]
    fn unfinished_work_prints_in_full_once_then_only_the_rows_that_changed() {
        let a = "  w1 | aim: x | 2 worker commit(s) not merged, last 3m ago";
        assert_eq!(unfinished_key(a), unfinished_key(&a.replace("3m ago", "4m ago")), "a minute passing is no change");
        assert_ne!(unfinished_key(a), unfinished_key(&a.replace("2 worker", "3 worker")), "a new commit is");
        let report = format!("{UNFINISHED_HEAD}\n  w1 | a\n  w2 | b\n  w3 | c");
        let seen = std::cell::RefCell::new(Vec::<String>::new());
        let due = |fresh: &'static [&'static str]| move |r: &str| fresh.iter().any(|f| r.contains(f));
        assert_eq!(unfinished_print(&report, &due(&["w1", "w2", "w3"]), false), report, "first print this prompt: in full");
        assert_eq!(unfinished_print(&report, &due(&[]), false), "=== UNFINISHED WORK: 3 item(s), unchanged since they were listed in full earlier in this prompt ===");
        assert_eq!(unfinished_print(&report, &due(&["w2"]), false), "=== UNFINISHED WORK: 3 item(s), in full earlier in this prompt; 1 changed since: ===\n  w2 | b");
        assert_eq!(unfinished_print(&report, &due(&[]), true), report, "a refresh or a manual chat: in full");
        assert_eq!(unfinished_print(UNFINISHED_NONE, &due(&[]), false), UNFINISHED_NONE);
        let count = |r: &str| {
            seen.borrow_mut().push(r.to_string());
            false
        };
        let _ = unfinished_print(&report, &count, false);
        assert_eq!(seen.borrow().len(), 3, "every row is asked once, so each is marked seen");
    }
}
