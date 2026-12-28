// /llm_harness/rust/crates/harness-core/src/engine/r2/footlines.rs
// harness.py 7906-7990: the footer's session-group lines (Python's @footer_rule functions); register_footer_rules_r2 registers them in r1's FOOTER_RULES.

use super::advisors::*;
use super::contracts::*;
use super::pyutil::*;
use super::sessions::*;
use super::stubs::*;
use super::unfinished::*;
use super::_FOOT_CTX;
use crate::engine::common::*;
use serde_json::{json, Value};

fn s(v: Value) -> Value {
    v
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().map(vstr).collect()).unwrap_or_default()
}

fn sess_text() -> String {
    foot_session().unwrap_or_else(|| "None".into())
}

/// Python's import-time @footer_rule registrations of this range, in file order; main calls it once at startup.
pub fn register_footer_rules_r2() {
    footer_rule("THIS SESSION", &["has-session"], _foot_this_session);
    footer_rule("NAME CHECK", &["has-session"], _foot_name_check);
    footer_rule("WAITING_MSG", &["waits-for-message"], _foot_waiting_msg);
    footer_rule("WAITING ON", &["waits-on-files"], _foot_waiting);
    footer_rule("WAITING ON YOU", &["reply-owed"], _foot_owed_reply);
    footer_rule("DEADLOCK", &["deadlock"], _foot_deadlock);
    footer_rule("INHERITED", &["work-inherited"], _foot_inherited);
    footer_rule("DELEGATED", &["work-delegated"], _foot_delegated);
    footer_rule("YOU ARE THE PROJECT'S ADVISOR", &["is-advisor"], _foot_advisor);
    footer_rule("ADVISOR", &["has-advisor"], _foot_advised);
    footer_rule("SPLIT FROM", &["split-from"], _foot_split_from);
    footer_rule("CONTRACTS", &["contracts-bind"], _foot_contracts);
}

pub fn _foot_this_session(_why: &str) -> Value {
    ctx("session", &sess_text(), "shown", "this chat's own session line");
    let full = _FOOT_CTX.lock().unwrap().full;
    let reg = foot_reg();
    let fs = foot_session();
    s(json!(format!("THIS SESSION: {} | {}", sess_text(), session_describe(&foot_mine(), !full, Some(&reg), fs.as_deref()))))
}

/// The name check (docs/specs/team-and-roles.md 1c), right under the session line: empty while the name says the session's role and area.
pub fn _foot_name_check(_why: &str) -> Value {
    json!(crate::engine::r2::names::name_check_line(&sess_text(), &foot_mine(), false, crate::engine::r3::agent_mode()).unwrap_or_default())
}

pub fn _foot_waiting_msg(_why: &str) -> Value {
    let wm = vget(&foot_mine(), "waiting_msg").clone();
    let mids = strs(vget(&wm, "mids"));
    let soft = strs(vget(&wm, "soft"));
    if mids.iter().all(|m| soft.contains(m)) {
        return json!("");
    }
    let first = mids.first().cloned().unwrap_or_else(|| "WAIT".into());
    json!(format!("WAITING_MSG (session-level wait; Ctrl+C does not clear — break requires typing 'BREAK {}'): {}", first, _format_wait_requirements(&wm)).replace("—", "\u{2014}"))
}

pub fn _foot_waiting(_why: &str) -> Value {
    let items: Vec<String> = vget(&foot_mine(), "waiting")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|w| {
            let owner = vstr(vget(w, "owner"));
            let script = vtext(vget(w, "script"));
            format!("/{} held by {}{} since {}", vstr(vget(w, "path")), owner, chat_link(&owner), if script.is_empty() { "?" } else { &script })
        })
        .collect();
    json!(format!("WAITING ON (blocked work to resume, never to drop silently): {}", items.join("; ")))
}

pub fn _foot_owed_reply(_why: &str) -> Value {
    let reg = foot_reg();
    let me = foot_session();
    let mut out = vec![];
    for (waiter, to, m) in unanswered_reply_waits(&reg) {
        if Some(to.as_str()) == me.as_deref() {
            let t = if truthy(vget(&m, "time")) { py_float(&m["time"]) } else { now() };
            let mins = ((now() - t).max(0.0) / 60.0).floor() as i64;
            let id = vstr(vget(&m, "id"));
            let soft = strs(vget(vget(vget(&reg, &waiter), "waiting_msg"), "soft"));
            let verb = if soft.contains(&id) { "waits for your reply to" } else { "is blocked until you reply to" };
            let ago = if mins < 120 { format!("{mins}m") } else { format!("{}h", mins / 60) };
            out.push(json!(format!("WAITING ON YOU: {}{} {} {} (\"{}\"), sent {} ago; an @MSG_ACK, even with a note or accepted, does not end its wait: answer with @MESSAGE {} | re {} <your answer> (a reply creates no wait of yours)", waiter, chat_link(&waiter), verb, id, cprefix(&vtext(vget(&m, "text")), 100), ago, waiter, id)));
        }
    }
    Value::Array(out)
}

pub fn _foot_deadlock(_why: &str) -> Value {
    let cur = foot_session();
    let mut out = vec![];
    for (names, details) in find_deadlocks(&foot_reg()) {
        if !names.iter().any(|n| Some(n.as_str()) == cur.as_deref()) {
            continue;
        }
        let det = details
            .iter()
            .map(|(a, b, paths)| {
                let ps: Vec<String> = paths.iter().take(3).map(|p| if let Some(id) = p.strip_prefix("msg:") { format!("a reply to {id}") } else { format!("/{p}") }).collect();
                format!("{} waits on {} for {}", a, b, ps.join(", "))
            })
            .collect::<Vec<_>>()
            .join("; ");
        let chats = names.iter().filter(|n| Some(n.as_str()) != cur.as_deref()).map(|n| format!("{}{}", n, chat_link(n))).collect::<Vec<_>>().join(", ");
        out.push(json!(format!("DEADLOCK (chats waiting on each other's files or replies, so none can finish): {} | chats: {} | tell the user; a chat that owes a reply sends it (@MESSAGE <chat> | re M-### <answer>); the chat that can finish its part first commits and releases (@SCOPE_END), or one hands the files the other waits for to it with @DELEGATE <chat> | <paths> | <task>; the others resume on [UNBLOCKED]", det, chats)));
    }
    Value::Array(out)
}

pub fn _foot_inherited(_why: &str) -> Value {
    let items: Vec<String> = vget(&foot_mine(), "inherited")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|i| {
            let from = vstr(vget(i, "from"));
            let ps: Vec<String> = strs(vget(i, "paths")).into_iter().take(4).map(|p| format!("/{p}")).collect();
            format!("from {}{}: {} ({})", from, chat_link(&from), vstr(vget(i, "task")), ps.join(", "))
        })
        .collect();
    json!(format!("INHERITED (the user set delegation to run automatically: these files and tasks were handed to this chat and are in its scope now; do each task, then @RETURN <chat> | <result>): {}", items.join("; ")))
}

pub fn _foot_delegated(_why: &str) -> Value {
    let hs = live_handouts(vget(&foot_mine(), "delegated"), &foot_reg());
    if hs.is_empty() {
        return json!("");
    }
    let items: Vec<String> = hs.iter().map(|h| handout_text(h, &chat_link(&h.to))).collect();
    let to: Vec<String> = hs.iter().map(|h| h.to.clone()).collect();
    json!(delegated_line(&items, &to, show_full("delegated", &items.join("; "))))
}

/// The work this session handed to one other session: every file that session still holds and every task, once.
#[derive(Debug, Clone, PartialEq)]
pub struct Handout {
    pub to: String,
    pub paths: Vec<String>,
    pub tasks: Vec<String>,
}

// Comment (decision): PM-379 (2026-12-24): the leader's footer named rust-direct twice and page-ui-dev twice and kept hand-outs long returned, so hand-outs are grouped per session and a file the other session no longer holds is dropped
/// A session's 'delegated' list as one Handout per receiving session, in first-handed order, keeping only the files that session's scope still holds; a hand-out with none left is gone.
pub fn live_handouts(delegated: &Value, reg: &Value) -> Vec<Handout> {
    let mut out: Vec<Handout> = vec![];
    for d in delegated.as_array().into_iter().flatten() {
        let to = vstr(vget(d, "to"));
        let held = strs(vget(vget(vget(reg, &to), "scope"), "paths"));
        // Comment (constraint): a receiver missing from this folder's registry (a swarm worker whose record lives only in its own worktree) cannot show it gave files back, so its hand-out stays as it was; sync_worker_scopes keeps a known worker's scope current
        let known = reg.get(&to).is_some();
        let paths: Vec<String> = strs(vget(d, "paths")).into_iter().filter(|p| !known || held.contains(p)).collect();
        if to.is_empty() || paths.is_empty() {
            continue;
        }
        let task = vstr(vget(d, "task"));
        let i = match out.iter().position(|h| h.to == to) {
            Some(i) => i,
            None => {
                out.push(Handout { to, paths: vec![], tasks: vec![] });
                out.len() - 1
            }
        };
        let h = &mut out[i];
        for p in paths {
            if !h.paths.contains(&p) {
                h.paths.push(p);
            }
        }
        if !task.is_empty() && !h.tasks.contains(&task) {
            h.tasks.push(task);
        }
    }
    out
}

/// One hand-out as the DELEGATED line shows it: the session, its chat link, up to four files and every task.
pub fn handout_text(h: &Handout, link: &str) -> String {
    let ps: Vec<String> = h.paths.iter().take(4).map(|p| format!("/{p}")).collect();
    let more = if h.paths.len() > 4 { format!(" and {} more", h.paths.len() - 4) } else { String::new() };
    format!("{}{} has {}{} ({})", h.to, link, ps.join(", "), more, h.tasks.join("; "))
}

/// The sessions a hand-out list still waits on, each once (for UNFINISHED WORK, which has no registry at hand).
pub fn handout_targets_now(delegated: &Value) -> Vec<String> {
    let reg = load_json(std::path::Path::new(&sessions_path()), json!({}));
    live_handouts(delegated, &reg).into_iter().map(|h| h.to).collect()
}

// Comment (decision): owner 2026-12-24 (PM-365): a refresh gives back the exact text a compaction would lose, so on @L1_REFRESH and the first run after a host compaction every line that would say 'in full earlier' prints whole
/// True on a refresh run: @L1_REFRESH, or the first run after a host compaction (r4 footer_body decides).
pub fn refresh_now() -> bool {
    crate::engine::r4::footer_body::refresh_now()
}

/// Whether a repeating line prints whole: always on a refresh, else once per rules window (line_due).
pub fn show_full(rid: &str, text: &str) -> bool {
    full_after(refresh_now(), || crate::engine::r3::glossary::line_due(rid, text))
}

/// A refresh decides alone, and the once-per-window check is not consulted (nor marked shown) then.
pub fn full_after(refresh: bool, due: impl FnOnce() -> bool) -> bool {
    refresh || due()
}

/// The DELEGATED line: every hand-out with its files and task when `full`, else who still has files.
pub fn delegated_line(items: &[String], to: &[String], full: bool) -> String {
    if full {
        format!("DELEGATED (handed to other chats; each hands the files back with @RETURN, then claim them again to continue): {}", items.join("; "))
    } else {
        format!("DELEGATED: files are still with {} (unchanged, in full earlier)", to.join(", "))
    }
}

/// The CONTRACTS lines: the header and each contract's text when `full`, else their ids.
pub fn contracts_lines(out: Vec<Value>, ids: &[&str], full: bool) -> Value {
    if full {
        Value::Array(out)
    } else {
        json!(format!("CONTRACTS: {} still bind your work on their files (unchanged, in full earlier; @CONTRACTS prints them)", ids.join(", ")))
    }
}

pub fn _foot_advisor(_why: &str) -> Value {
    let mine = foot_mine();
    let reg = foot_reg();
    let me = foot_session();
    let terr = advisor_territory(&mine);
    let tail = if terr.is_empty() { String::new() } else { format!(" | YOUR TERRITORY: {}; another advisor may hold another part, and a worker whose files lie in yours asks you", terr.join(", ")) };
    // Comment (decision): pure [advisor] is read-only (allowed == []); only narrowed worker presets (ba/architect) or worker+advisor can claim/write docs/prototypes/
    let read_only = session_write_limit(&mine, Some(&reg), me.as_deref()).map_or(false, |lim| lim.is_empty());
    if read_only {
        let who = me.as_deref().unwrap_or("<session>");
        return json!(format!("YOU ARE THE PROJECT'S ADVISOR (read-only: you claim and edit no files; use @CONTRACT and @MESSAGE; to write mockups/specs under docs/, switch to 'ba' via --session-role {who} ba or @DESK --session-role {who} ba): frame requests, review proposals, plan, answer workers' questions yourself instead of passing them to the user (ask the user only what you cannot settle), and hand out work with @SPLIT whose brief states what is already settled{tail}"));
    }
    json!(format!("YOU ARE THE PROJECT'S ADVISOR: you change no code (your scope stays in docs/: plans, the tree, the backlog); frame requests, review proposals, plan, answer workers' questions yourself instead of passing them to the user (ask the user only what you cannot settle), and hand out work with @SPLIT whose brief states what is already settled; when a look, layout or feel is still open, build a self-contained HTML mockup (an Option A / B toggle) in docs/prototypes/, which is docs and yours to write, and give the user its file:/// link before writing specs for workers; while the user is still choosing (comparing options, thinking aloud), answer and ask before you send a script that acts on it; once a look is settled, collapse the mockup to that one version (no option switcher) and make it the worker's reference: the brief names that file as the implementation to match (exact CSS, timings, easing, shadows) and tells the worker to read it whole in one probe (@PROBE /<file> | Lines | all) before building, and whole again once it is no longer verbatim in context, never in parts across prompts, with the plan only for the why (change a mockup with @FILE hunks, never by sending the page again, and start a variant with @NEW_FILE /<new> from /<old>){tail}"))
}

pub fn _foot_advised(_why: &str) -> Value {
    let adv = foot_advisor().unwrap_or_else(|| "None".into());
    let terr = advisor_territory(vget(&foot_reg(), &adv));
    let keeps = if terr.is_empty() { "project's direction".to_string() } else { format!("direction of {}", terr.join(", ")) };
    json!(format!("ADVISOR: {}{} keeps the {} and settled the design it handed out: a question about requirements, design, cross-worker interfaces, data ownership or direction goes to it by @MESSAGE, not to the user (the user hears only what the advisor cannot settle); when the user asks you to pass something to it, make the message stand alone, since it sees neither your chat nor the screen: the user's ask in their words, what exists now and where its code lives (paths, components, routes, prototype or reference files), what is settled, and what you need back (a prototype, a decision, a review); never wait on it for local work", adv, chat_link(&adv), keeps))
}

pub fn _foot_split_from(_why: &str) -> Value {
    let p = vget_or(&foot_mine(), "created_by", "None");
    // Comment (decision): owner 2026-12-15: questions climb the split tree one step at a time, so the user hears only what the sessions above cannot settle, instead of every leaf asking the user
    json!(format!("SPLIT FROM {}{}: a question this task raises (what it should do, an interface, a choice inside its files) goes first to {} by @MESSAGE, which settles what lies inside its own work and passes on to the user only what it cannot; a question about the requirements of an area an advisor keeps goes to that advisor, as the ADVISOR line says", p, chat_link(&p), p))
}

pub fn _foot_contracts(_why: &str) -> Value {
    let reg = foot_reg();
    let mut out = vec![json!("CONTRACTS (set by an advisor, not by the user: they bind your work on these files and you never change one; a note of the user's outranks them; one the code cannot meet goes to its advisor by @MESSAGE, or, once that advisor has ended, to the session that opened the work, then the user)")];
    let all = foot_contracts();
    for (k, c) in &all {
        out.push(json!(format!("  {}", contract_line(k, c, &reg))));
    }
    let ids: Vec<&str> = all.iter().map(|(k, _)| k.as_str()).collect();
    let full = show_full("contracts", &json!(out).to_string());
    contracts_lines(out, &ids, full)
}

#[cfg(test)]
mod refresh_tests {
    use super::*;

    #[test]
    fn hand_outs_name_each_session_once_and_drop_returned_files() {
        let reg = json!({"rd": {"scope": {"paths": ["a.rs", "b.rs"]}}, "pu": {"scope": {"paths": ["p.html"]}}, "gone": {"scope": {"paths": []}}});
        let del = json!([
            {"to": "rd", "paths": ["a.rs"], "task": "t1"},
            {"to": "pu", "paths": ["p.html"], "task": "page"},
            {"to": "rd", "paths": ["b.rs", "a.rs"], "task": "t2"},
            {"to": "pu", "paths": ["old.css"], "task": "old"},
            {"to": "gone", "paths": ["x.rs"], "task": "x"},
            {"to": "nobody", "paths": ["y.rs"], "task": "y"},
            {"to": "nobody", "paths": ["y.rs", "z.rs"], "task": "y2"}
        ]);
        let hs = live_handouts(&del, &reg);
        assert_eq!(hs, vec![
            Handout { to: "rd".into(), paths: vec!["a.rs".into(), "b.rs".into()], tasks: vec!["t1".into(), "t2".into()] },
            Handout { to: "pu".into(), paths: vec!["p.html".into()], tasks: vec!["page".into()] },
            Handout { to: "nobody".into(), paths: vec!["y.rs".into(), "z.rs".into()], tasks: vec!["y".into(), "y2".into()] },
        ]);
        assert_eq!(handout_text(&hs[0], ""), "rd has /a.rs, /b.rs (t1; t2)");
        let items: Vec<String> = hs.iter().map(|h| handout_text(h, "")).collect();
        assert_eq!(delegated_line(&items[..2], &["rd".into(), "pu".into()], false), "DELEGATED: files are still with rd, pu (unchanged, in full earlier)");
        assert!(live_handouts(&json!([{"to": "rd", "paths": ["z.rs"]}]), &reg).is_empty());
    }

    #[test]
    fn a_refresh_prints_each_short_line_whole() {
        let mut asked = false;
        assert!(full_after(true, || { asked = true; false }));
        assert!(!asked, "a refresh never marks the line shown");
        assert!(!full_after(false, || false) && full_after(false, || true));
        let paths = vec!["src/a.rs".to_string(), "src/b.rs".to_string()];
        assert_eq!(crate::engine::r2::contracts::scope_text("aim", &paths, true, false), "aim (src/a.rs, src/b.rs)");
        assert_eq!(crate::engine::r2::contracts::scope_text("aim", &paths, true, true), "aim (2 paths, listed in full earlier in this rules window)");
        let items = vec!["w1 has /a.rs (fix it)".to_string()];
        assert!(delegated_line(&items, &["w1".into()], true).ends_with(": w1 has /a.rs (fix it)"));
        assert_eq!(delegated_line(&items, &["w1".into()], false), "DELEGATED: files are still with w1 (unchanged, in full earlier)");
        let out = vec![json!("CONTRACTS (header)"), json!("  CONTRACT C001 ...: keep it")];
        assert_eq!(contracts_lines(out.clone(), &["C001"], true), Value::Array(out.clone()));
        assert!(contracts_lines(out, &["C001"], false).as_str().unwrap().starts_with("CONTRACTS: C001 still bind"));
        let long = "x".repeat(200);
        assert_eq!(crate::engine::r2::events::message_text("M-1", &long, true), long);
        assert!(crate::engine::r2::events::message_text("M-1", &long, false).ends_with("(in full earlier; still waits for its @MSG_ACK or answer)"));
        assert_eq!(crate::engine::r2::events::message_text("M-1", "short", false), "short");
    }
}
