// /llm_harness/rust/crates/harness-core/src/engine/r2/sessiontree.rs
// harness.py 7992-8178: the last footer session rules (LENT, BORROWING, MILESTONES, OTHER SESSIONS) and the session tree as data and text.

use super::advisors::*;
use super::contracts::*;
use super::desk::*;
use super::deskalert::{desk_chat_state, DESK_TURN_QUIET_S};
use super::pyutil::*;
use super::sessions::*;
use super::stubs::*;
use super::unfinished::*;
use super::_FOOT_CTX;
use crate::engine::common::*;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

fn strs(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().map(vstr).collect()).unwrap_or_default()
}

fn slash_paths(v: &Value, n: usize) -> String {
    strs(v).into_iter().take(n).map(|p| format!("/{p}")).collect::<Vec<_>>().join(", ")
}

/// The rest of Python's @footer_rule registrations of this range, in file order (after register_footer_rules_r2's).
pub fn register_footer_rules_r2b() {
    footer_rule("LENT", &["work-lent"], _foot_lent);
    footer_rule("BORROWING", &["work-borrowed"], _foot_borrowing);
    footer_rule("MILESTONES", &["recent-milestones"], _foot_milestones);
    footer_rule("OTHER SESSIONS", &["other-sessions"], _foot_others);
}

pub fn _foot_lent(_why: &str) -> Value {
    let lt = vget(&foot_mine(), "lent").clone();
    let to = vstr(vget(&lt, "to"));
    let since = vtext(vget(&lt, "since"));
    json!(format!("LENT (this session's work is held by {}{} since {}: {}; it stays yours, so do not change those files; @RECLAIM takes it back after the user's answer at the terminal)", to, chat_link(&to), if since.is_empty() { "?" } else { &since }, slash_paths(vget(&lt, "paths"), 6)))
}

pub fn _foot_borrowing(_why: &str) -> Value {
    let out: Vec<Value> = vget(&foot_mine(), "borrowed")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|b| {
            let from = vstr(vget(b, "from"));
            json!(format!("BORROWING (this chat holds {}'s work: {}; it stays {}'s: after each finished step record it with @MILESTONE <what is done>, so a lost chat leaves a trail; when done, @RETURN {} | <what was done>)", from, slash_paths(vget(b, "paths"), 6), from, from))
        })
        .collect();
    Value::Array(out)
}

pub fn _foot_milestones(_why: &str) -> Value {
    let recent = recent_milestones(&foot_mine());
    ctx("milestone", &format!("{} recorded", recent.len()), "shown", "the last three from the past week");
    let items: Vec<String> = recent
        .iter()
        .map(|m| {
            let script = vtext(vget(m, "script"));
            format!("{} at {}: {}{}", vstr(vget(m, "by")), if script.is_empty() { "?" } else { &script }, vget_or(m, "text", ""), evidence_text(vget(m, "evidence")))
        })
        .collect();
    json!(format!("MILESTONES (what chats that held this session's work recorded as done, a week at most): {}", items.join("; ")))
}

/// A worker of this leader is as recent as its newest run in its own worktree (swarmwatch::worker_last_run), with that run's script id, when that is newer than what the leader's registry holds.
pub fn worker_time(rec: &mut Value, roster_rec: Option<&Value>, leader: Option<&str>) {
    let Some(w) = roster_rec.filter(|w| leader.is_some() && vget(w, "leader").as_str() == leader) else { return };
    if let Some((t, id)) = super::swarmwatch::worker_last_run(w) {
        if t > py_float(vget(rec, "last_active")) {
            rec["last_active"] = json!(t);
            // Comment (decision): a fresh time beside the registry's old id would name the wrong script, so an id the run record does not give is dropped ('?')
            rec["last_script"] = if id.is_empty() { json!("?") } else { json!(id) };
        }
    }
}

/// A session's line as the once-per-prompt check sees it: without its 'Nm ago', which moves every minute although nothing changed.
pub fn others_key(line: &str) -> String {
    regex::Regex::new(r", \d+[mhd] ago").unwrap().replace_all(line, "").into_owned()
}

/// The full OTHER SESSIONS list from (line, due) rows: every line when all are due (the prompt's first print, a refresh, @SESSIONS), else one short line and only the due ones.
pub fn others_lines(rows: &[(String, bool)]) -> Value {
    let changed: Vec<&String> = rows.iter().filter(|r| r.1).map(|r| &r.0).collect();
    if changed.len() == rows.len() {
        let mut out = vec![json!("OTHER SESSIONS (newest first)")];
        out.extend(rows.iter().map(|r| json!(r.0)));
        return Value::Array(out);
    }
    if changed.is_empty() {
        return json!(format!("OTHER SESSIONS: {} (unchanged, in full earlier; @SESSIONS lists them)", rows.len()));
    }
    let mut out = vec![json!(format!("OTHER SESSIONS: {} (in full earlier; {} changed since):", rows.len(), changed.len()))];
    out.extend(changed.into_iter().map(|l| json!(l)));
    Value::Array(out)
}

pub fn _foot_others(_why: &str) -> Value {
    let (reg, cur, mine) = (foot_reg(), foot_session(), foot_mine());
    let mut others: Vec<(String, Value)> = reg.as_object().map(|o| o.iter().filter(|(n, _)| Some(n.as_str()) != cur.as_deref()).map(|(n, r)| (n.clone(), r.clone())).collect()).unwrap_or_default();
    let roster = load_json(std::path::Path::new(&super::swarm::swarm_path()), json!({}));
    for (n, r) in others.iter_mut() {
        worker_time(r, roster.get(n.as_str()), cur.as_deref());
    }
    others.sort_by(|a, b| py_float(vget(&b.1, "last_active")).partial_cmp(&py_float(vget(&a.1, "last_active"))).unwrap_or(std::cmp::Ordering::Equal));
    let full = _FOOT_CTX.lock().unwrap().full;
    // Comment (decision): every footer used to list every registered session with its scope and address, a cost that grows with the number of chats and never shrinks (idle ones stayed); now a count and the names, and the full list only on request (@SESSIONS) or when this chat waits, holds delegated or inherited work, or is braked
    if full || truthy(vget(&mine, "waiting")) || truthy(vget(&mine, "inherited")) || truthy(vget(&mine, "delegated")) || truthy(vget(&mine, "brake")) {
        ctx("session", &format!("{} other(s)", others.len()), "shown", "in full: @SESSIONS asked, or this chat waits, holds delegated or inherited work, or is braked");
        // Comment (decision): leader PM-467: a leader always takes this branch (it holds delegated work), so the whole list, about 7000 characters, came back on every run of a prompt; now in full once per prompt and on a refresh (show_full), then a short line and only the sessions whose line changed, as DELEGATED does
        let rows: Vec<(String, bool)> = others
            .iter()
            .map(|(n, r)| {
                let line = format!("  {}: {}", n, session_describe(r, false, None, None));
                let due = full || super::footlines::show_full(&format!("others:{n}"), &others_key(&line));
                (line, due)
            })
            .collect();
        return others_lines(&rows);
    }
    let t = now();
    let active = others.iter().filter(|(_, r)| t - py_float(vget(r, "last_active")) < ACTIVE_S as f64).count();
    let names = others.iter().take(8).map(|(n, _)| n.clone()).collect::<Vec<_>>().join(", ") + if others.len() > 8 { ", ..." } else { "" };
    ctx("session", &format!("{} other(s)", others.len()), "held back", "names only, since this chat waits on none of them; @SESSIONS lists aims, scopes and addresses");
    let my_unclaimed: Vec<String> = others.iter().filter(|(_, r)| truthy(vget(r, "unclaimed")) && session_owned_by_me(r, None)).map(|(n, _)| n.clone()).collect();
    let unc = if my_unclaimed.is_empty() { String::new() } else { format!("; UNCLAIMED, waiting for a new chat: {}", my_unclaimed.join(", ")) };
    let gl = if gloss_due("OTHER SESSIONS") { format!(" | {}", vstr(vget(&GLOSSARY, "OTHER SESSIONS"))) } else { String::new() };
    let peer_list = {
        let mut aliases: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let cur = crate::engine::r3::peers::_norm_ws(&abspath("."));
        let pdoc = load_json(std::path::Path::new(&crate::engine::r3::peers::peers_path()), json!({"peers": {}}));
        if let Some(o) = vget(&pdoc, "peers").as_object() {
            for (k, info) in o {
                let p = if info.is_object() { vtext(vget(info, "path")) } else { py_str(info) };
                if !p.is_empty() && crate::engine::r3::peers::_norm_ws(&p) != cur {
                    aliases.insert(k.clone());
                }
            }
        }
        let fdoc = load_json(std::path::Path::new(&crate::engine::r3::directives::folders_path()), json!({"folders": {}}));
        if let Some(o) = vget(&fdoc, "folders").as_object() {
            for (k, info) in o {
                let p = vtext(vget(info, "path"));
                if !p.is_empty() && crate::engine::r3::peers::_norm_ws(&p) != cur {
                    aliases.insert(k.clone());
                }
            }
        }
        if aliases.is_empty() {
            String::new()
        } else {
            format!(" | PEERS: {} (@MESSAGE <peer>:<session>)", aliases.into_iter().collect::<Vec<_>>().join(", "))
        }
    };
    json!(format!("OTHER SESSIONS: {} ({} active): {}{}{}{}", others.len(), active, names, unc, peer_list, gl))
}

/// Whether the owner talks to this session directly: a chat of its own took it up, and it is no background worker of a leader.
pub fn own_chat(rec: &Value) -> bool {
    !truthy(vget(rec, "unclaimed")) && !truthy(vget(rec, "swarm")) && ["host_session_id", "link", "claimed_at"].iter().any(|k| truthy(vget(rec, k)))
}

/// Who set this session up, when that is another session.
pub fn set_up_by(name: &str, rec: &Value) -> Option<String> {
    Some(vtext(vget(rec, "created_by"))).filter(|p| !p.is_empty() && p != name)
}

/// The session this one stands under in the tree, or None when it stands directly under the owner.
pub fn tree_parent(name: &str, rec: &Value) -> Option<String> {
    // Comment (decision): owner 2026-12-29 (N100): "the chat that has a chat interface would always be the one that connect direct to me in the tree node"; until then a chat stood under whoever set it up, and the owner took their silent review chat for the busy background worker beside it
    if own_chat(rec) { None } else { set_up_by(name, rec) }
}

/// The sessions as a tree, from the registry alone: [(depth, name, record, note)] in drawing order.
pub fn session_tree(reg: &Value) -> Vec<(usize, String, Value, String)> {
    // Comment (decision): owner 2026-12-15: the split tree is drawn by code from sessions.json, never written by a chat, so it cannot drift from what the harness enforces
    let empty = serde_json::Map::new();
    let o = reg.as_object().unwrap_or(&empty);
    let names: Vec<String> = o.iter().filter(|(_, r)| r.is_object()).map(|(n, _)| n.clone()).collect();
    let mut kids: HashMap<String, Vec<String>> = HashMap::new();
    let mut roots: Vec<String> = vec![];
    for n in &names {
        let p = tree_parent(n, &o[n]).unwrap_or_default();
        if !p.is_empty() && vget(reg, &p).is_object() {
            kids.entry(p).or_default().push(n.clone());
        } else {
            roots.push(n.clone());
        }
    }
    let newest = |ns: &[String]| -> Vec<String> {
        let mut v = ns.to_vec();
        v.sort_by(|a, b| py_float(vget(&o[b], "last_active")).partial_cmp(&py_float(vget(&o[a], "last_active"))).unwrap_or(std::cmp::Ordering::Equal));
        v
    };
    let mut out = vec![];
    let mut seen: HashSet<String> = HashSet::new();
    fn walk(n: &str, depth: usize, reg: &Value, kids: &HashMap<String, Vec<String>>, newest: &dyn Fn(&[String]) -> Vec<String>, seen: &mut HashSet<String>, out: &mut Vec<(usize, String, Value, String)>) {
        seen.insert(n.to_string());
        let rec = vget(reg, n).clone();
        let note = match set_up_by(n, &rec) {
            Some(p) if own_chat(&rec) => format!("set up by {p}"),
            Some(p) if !vget(reg, &p).is_object() => format!("split off by {p}, which has ended"),
            _ => String::new(),
        };
        out.push((depth, n.to_string(), rec, note));
        for k in newest(kids.get(n).map(|v| v.as_slice()).unwrap_or(&[])) {
            if !seen.contains(&k) {
                walk(&k, depth + 1, reg, kids, newest, seen, out);
            }
        }
    }
    let mut order = newest(&roots);
    order.extend(newest(&names));
    for n in order {
        if !seen.contains(&n) {
            walk(&n, 0, reg, &kids, &newest, &mut seen, &mut out);
        }
    }
    out
}

/// What the tree says of one session: its role, marks, aim, files, last script and time, and its chat address.
pub fn session_tree_facts(rec: &Value) -> Value {
    let part = |k: &str| -> Value { if vget(rec, k).is_object() { rec[k].clone() } else { json!({}) } };
    let dicts = |k: &str| -> Vec<Value> { vget(rec, k).as_array().map(|a| a.iter().filter(|d| d.is_object()).cloned().collect()).unwrap_or_default() };
    let (held, inh) = (dicts("borrowed"), dicts("inherited"));
    let mut paths: Vec<String> = strs(vget(&part("scope"), "paths"));
    for d in &inh {
        for p in strs(vget(d, "paths")) {
            if !paths.contains(&p) {
                paths.push(p);
            }
        }
    }
    let or_q = |v: &Value| { let t = vtext(v); if t.is_empty() { "?".to_string() } else { t } };
    let mut marks: Vec<String> = vec![];
    if truthy(vget(rec, "unclaimed")) { marks.push("unclaimed".into()); }
    if truthy(vget(rec, "brake")) { marks.push("braked".into()); }
    if truthy(&part("lent")) { marks.push(format!("lent to {}", or_q(vget(&part("lent"), "to")))); }
    if !held.is_empty() { marks.push(format!("holds the work of {}", held.iter().map(|b| or_q(vget(b, "from"))).collect::<Vec<_>>().join(", "))); }
    if !inh.is_empty() { marks.push(format!("inherited from {}", inh.iter().map(|d| or_q(vget(d, "from"))).collect::<Vec<_>>().join(", "))); }
    if truthy(&part("swarm")) { marks.push(format!("swarm worker on {}", or_q(vget(&part("swarm"), "host")))); }
    let terr = advisor_territory(rec);
    if !terr.is_empty() { marks.push(format!("advises {}", terr.join(", "))); }
    let link = match vget(rec, "link") { Value::String(s) if valid_link(Some(s)) => s.trim().to_string(), _ => String::new() };
    let host = if truthy(vget(rec, "host_session_id")) {
        let h = vtext(vget(rec, "host"));
        format!("{} session {}", if h.is_empty() { "agent" } else { &h }, vstr(&rec["host_session_id"]))
    } else { String::new() };
    let last = if truthy(vget(rec, "last_active")) { rec["last_active"].clone() } else { json!(0) };
    let script = if truthy(vget(rec, "last_script")) { rec["last_script"].clone() } else { json!("?") };
    json!({"role": session_role(rec), "marks": marks, "aim": vtext(vget(rec, "aim")), "paths": paths, "link": link, "host": host, "last": last, "script": script})
}

/// A session's live status for the tree: waiting, running, else idle.
pub fn session_tree_status(name: &str, rec: &Value) -> String {
    let w = if vget(rec, "waiting_msg").is_object() { rec["waiting_msg"].clone() } else { json!({}) };
    let mids = strs(vget(&w, "mids"));
    let soft = strs(vget(&w, "soft"));
    if truthy(vget(rec, "waiting")) || (!mids.is_empty() && !mids.iter().all(|m| soft.contains(m))) {
        return "waiting".into();
    }
    if let Some((s, age)) = desk_chat_state(name) {
        if (s == "working" && age < 6.0 * 3600.0) || (s == "turn" && age < DESK_TURN_QUIET_S) {
            return "running".into();
        }
    }
    "idle".into()
}

/// A short age: 40s, 12m, 3h, 2d.
pub fn session_tree_age(secs: f64) -> String {
    let secs = (secs.max(0.0)) as i64;
    if secs < 60 { format!("{secs}s") } else if secs < 7200 { format!("{}m", secs / 60) } else if secs < 3 * 86400 { format!("{}h", secs / 3600) } else { format!("{}d", secs / 86400) }
}

/// The tree as data for the live page and the text.
pub fn session_tree_data(reg: &Value, now_t: Option<f64>) -> Value {
    // Comment (decision): owner 2026-12-15 (contract C001): the page is a fixed template that reads this data from a file beside it, so it stays live without a reload and keeps its scroll, filters and open panel
    let t = now_t.unwrap_or_else(now);
    let cs = load_contracts(Some(reg));
    let goal = read_text(&g(&GOAL_PATH)).map(|s| s.trim().to_string()).unwrap_or_default();
    let mut flat: Vec<(usize, Value)> = vec![];
    let mut cs_items: Vec<(String, Value)> = cs.as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
    cs_items.sort_by(|a, b| a.0.cmp(&b.0));
    for (depth, n, rec, note) in session_tree(reg) {
        let f = session_tree_facts(&rec);
        let mut status = session_tree_status(&n, &rec);
        // Comment (decision): owner 2026-12-15 (M-009): the y stays in the desk tab for now; the page shows which session has a script waiting for it, on its card and in its panel, naming the tab
        let pend = if desk_available() { desk_pending(&n) } else { vec![] };
        if !pend.is_empty() {
            status = "waiting".into();
        }
        let roles = session_roles(&rec, Some(reg), Some(&n));
        let held = held_paths(&rec);
        let cons: Vec<Value> = cs_items
            .iter()
            .filter(|(_, c)| c.is_object() && (vget(c, "by").as_str() == Some(n.as_str()) || (!held.is_empty() && territory_overlap(&held, &strs(vget(c, "paths"))))))
            .map(|(k, c)| {
                let by = vtext(vget(c, "by"));
                json!({"id": k, "by": if by.is_empty() { "?".to_string() } else { by }, "on": strs(vget(c, "paths")).join(", "), "text": vtext(vget(c, "text")), "sets": vget(c, "by").as_str() == Some(n.as_str())})
            })
            .collect();
        let aim = vstr(&f["aim"]);
        let nowtxt = if !pend.is_empty() { format!("waits for your y in the desk tab: chat {n}") } else if status != "idle" { aim.clone() } else { String::new() };
        let mut marks = f["marks"].as_array().cloned().unwrap_or_default();
        if !note.is_empty() {
            marks.push(json!(note));
        }
        let chat = { let l = vstr(&f["link"]); if l.is_empty() { vstr(&f["host"]) } else { l } };
        let node = json!({"name": n, "roles": roles, "status": status, "now": nowtxt, "aim": aim, "brief": vtext(vget(&rec, "brief")), "files": f["paths"].clone(), "marks": marks, "last": f["script"].clone(), "at": f["last"].clone(), "chat": chat, "contracts": cons, "kids": []});
        flat.push((depth, node));
    }
    fn build(flat: &[(usize, Value)], i: &mut usize, depth: usize) -> Vec<Value> {
        let mut out = vec![];
        while *i < flat.len() && flat[*i].0 >= depth {
            if flat[*i].0 > depth {
                // a deeper node with no parent at this depth: Python's stack hangs it on the last node; reached only through a skipped level
                let kids = build(flat, i, flat[*i].0);
                if let Some(last) = out.last_mut() {
                    let last: &mut Value = last;
                    last["kids"].as_array_mut().unwrap().extend(kids);
                } else {
                    out.extend(kids);
                }
                continue;
            }
            let mut node = flat[*i].1.clone();
            *i += 1;
            node["kids"] = Value::Array(build(flat, i, depth + 1));
            out.push(node);
        }
        out
    }
    let mut i = 0;
    let nodes = build(&flat, &mut i, 0);
    json!({"project": basename(&abspath(".")), "goal": goal, "now": t, "tree": nodes})
}

/// The data file the page reads: one call of treeData() with the data as JSON, '<' escaped so no text in it can close the script.
pub fn session_tree_data_js(reg: &Value, now_t: Option<f64>) -> String {
    format!("treeData({});\n", dumps(&session_tree_data(reg, now_t), None, false).replace('<', "\\u003c"))
}

/// The tree as text: the goal line, then a line a session under the one that split it off.
pub fn session_tree_lines(reg: &Value, current: Option<&str>, now_t: Option<f64>) -> Vec<String> {
    let t = now_t.unwrap_or_else(now);
    let d = session_tree_data(reg, Some(t));
    let goal = vstr(&d["goal"]);
    let mut lines = vec![format!("goal: {}", if goal.is_empty() { "not set (@GOAL <text> pins it)".to_string() } else { goal })];
    fn walk(nodes: &[Value], pre: &str, t: f64, current: Option<&str>, lines: &mut Vec<String>) {
        for (i, nd) in nodes.iter().enumerate() {
            let last = i == nodes.len() - 1;
            let nf = nd["files"].as_array().map(|a| a.len()).unwrap_or(0);
            let aim = [vstr(&nd["now"]), vstr(&nd["aim"])].into_iter().find(|s| !s.is_empty()).unwrap_or_else(|| "no aim".into());
            let at = py_float(&nd["at"]);
            let name = vstr(&nd["name"]);
            let roles: Vec<String> = nd["roles"].as_array().map(|a| a.iter().map(vstr).collect()).unwrap_or_default();
            lines.push(format!("{}{}{}  {}  [{}]  {}  {} file{}  {}{}{}", pre, if last { "`- " } else { "|- " }, name, vstr(&nd["status"]), roles.join(", "), if at != 0.0 { session_tree_age(t - at) } else { "never".into() }, nf, if nf == 1 { "" } else { "s" }, cprefix(&aim, 70), if clen(&aim) > 70 { "..." } else { "" }, if Some(name.as_str()) == current { "  (this chat)" } else { "" }));
            let kids = nd["kids"].as_array().cloned().unwrap_or_default();
            walk(&kids, &format!("{}{}", pre, if last { "   " } else { "|  " }), t, current, lines);
        }
    }
    let tree = d["tree"].as_array().cloned().unwrap_or_default();
    walk(&tree, "", t, current, &mut lines);
    lines
}

/// @SESSIONS tree <name>: one session in full, as the page's details panel shows it.
pub fn session_tree_one(reg: &Value, name: &str, current: Option<&str>, now_t: Option<f64>) -> Vec<String> {
    let t = now_t.unwrap_or_else(now);
    let d = session_tree_data(reg, Some(t));
    fn find(nodes: &[Value], name: &str) -> Option<Value> {
        for nd in nodes {
            if nd["name"].as_str() == Some(name) {
                return Some(nd.clone());
            }
            if let Some(hit) = find(nd["kids"].as_array().map(|a| a.as_slice()).unwrap_or(&[]), name) {
                return Some(hit);
            }
        }
        None
    }
    let Some(nd) = find(d["tree"].as_array().map(|a| a.as_slice()).unwrap_or(&[]), name) else {
        return vec![format!("no session named {name} (@SESSIONS tree lists them)")];
    };
    let parent = tree_parent(name, vget(reg, name)).unwrap_or_default();
    let at = py_float(&nd["at"]);
    let join_s = |v: &Value| v.as_array().map(|a| a.iter().map(vstr).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    let or_d = |s: String, d: &str| if s.is_empty() { d.to_string() } else { s };
    let mut out = vec![
        format!("session: {}{}", name, if Some(name) == current { "  (this chat)" } else { "" }),
        format!("status: {} | roles: {} | last: {}, {} ago", vstr(&nd["status"]), join_s(&nd["roles"]), vstr(&nd["last"]), if at != 0.0 { session_tree_age(t - at) } else { "never".into() }),
        if !parent.is_empty() && vget(reg, &parent).is_object() { format!("split off by: {parent}") } else { "a root session, under the user".into() },
        format!("now: {}", or_d(vstr(&nd["now"]), "idle")),
        format!("aim: {}", or_d(vstr(&nd["aim"]), "not set")),
        format!("brief: {}", or_d(vstr(&nd["brief"]), "none")),
        format!("files: {}", or_d(join_s(&nd["files"]), "none")),
    ];
    if truthy(&nd["marks"]) {
        out.push(format!("marks: {}", join_s(&nd["marks"])));
    }
    for c in nd["contracts"].as_array().cloned().unwrap_or_default() {
        out.push(format!("contract {}, {} on {}: {}", vstr(&c["id"]), if truthy(&c["sets"]) { "set here".to_string() } else { format!("set by {}", vstr(&c["by"])) }, vstr(&c["on"]), vstr(&c["text"])));
    }
    let kids = nd["kids"].as_array().cloned().unwrap_or_default();
    if !kids.is_empty() {
        out.push(format!("splits: {}", kids.iter().map(|k| vstr(&k["name"])).collect::<Vec<_>>().join(", ")));
    }
    out.push(format!("chat: {}", or_d(vstr(&nd["chat"]), "no chat address")));
    out
}

#[cfg(test)]
mod worker_time_tests {
    use super::*;

    #[test]
    fn a_workers_last_run_is_read_from_its_own_runs_folder() {
        let gd = std::env::temp_dir().join(format!("worker-runs-{}", std::process::id()));
        std::fs::create_dir_all(gd.join("llm_harness").join("runs")).unwrap();
        std::fs::write(gd.join("llm_harness").join("runs").join("000012_ab12cd.json"), "{}").unwrap();
        std::fs::write(gd.join("llm_harness").join("runs").join("side_x.json"), "{}").unwrap();
        let w = json!({"leader": "lead", "git_dir": gd.to_string_lossy()});
        let mut rec = json!({"last_active": 1000.0, "last_script": "S-8560"});
        worker_time(&mut rec, Some(&w), Some("lead"));
        assert_eq!(rec["last_script"], "S-12");
        assert!(now() - py_float(&rec["last_active"]) < 120.0, "{rec}");
        let mut other = json!({"last_active": 1000.0, "last_script": "S-1"});
        worker_time(&mut other, Some(&w), Some("someone-else"));
        assert_eq!(other["last_script"], "S-1", "only this leader's own workers");
        let _ = std::fs::remove_dir_all(&gd);
    }

    #[test]
    fn other_sessions_print_in_full_once_then_only_what_changed() {
        let a = "  w1: aim: x | write scope: y | last S-12, 3m ago | host: h";
        assert_eq!(others_key(a), others_key(&a.replace("3m ago", "4m ago")), "a minute passing is no change");
        assert_ne!(others_key(a), others_key(&a.replace("S-12", "S-13")), "a new run is");
        let rows = |d: [bool; 3]| vec![("  w1: a".to_string(), d[0]), ("  w2: b".to_string(), d[1]), ("  w3: c".to_string(), d[2])];
        assert_eq!(others_lines(&rows([true; 3])), json!(["OTHER SESSIONS (newest first)", "  w1: a", "  w2: b", "  w3: c"]));
        assert_eq!(others_lines(&rows([false; 3])), json!("OTHER SESSIONS: 3 (unchanged, in full earlier; @SESSIONS lists them)"));
        assert_eq!(others_lines(&rows([false, true, false])), json!(["OTHER SESSIONS: 3 (in full earlier; 1 changed since):", "  w2: b"]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_order_and_age() {
        let reg = json!({"a": {"last_active": 1.0}, "b": {"created_by": "a", "last_active": 3.0}, "c": {"created_by": "a", "last_active": 2.0}, "d": {"created_by": "gone", "last_active": 5.0}});
        let t: Vec<(usize, String)> = session_tree(&reg).into_iter().map(|(d, n, _, _)| (d, n)).collect();
        assert_eq!(t, vec![(0, "d".into()), (0, "a".into()), (1, "b".into()), (1, "c".into())]);
        assert_eq!(session_tree(&reg)[0].3, "split off by gone, which has ended");
        // the owner's rule of 2026-12-29: a chat they talk to stands under them, whoever set it up; a background worker, and one no chat has taken up, stay under who set them up
        let reg = json!({
            "lead": {"last_active": 9.0, "host_session_id": "h1"},
            "review": {"created_by": "lead", "last_active": 8.0, "host_session_id": "h2"},
            "manual": {"created_by": "lead", "last_active": 7.0, "claimed_at": 5.0},
            "worker": {"created_by": "lead", "last_active": 6.0, "host_session_id": "h3", "swarm": {"host": "antigravity"}},
            "waiting": {"created_by": "lead", "last_active": 5.0, "unclaimed": true, "claimed_at": 1.0}
        });
        let t: Vec<(usize, String, String)> = session_tree(&reg).into_iter().map(|(d, n, _, note)| (d, n, note)).collect();
        let row = |d: usize, n: &str, note: &str| (d, n.to_string(), note.to_string());
        assert_eq!(t, vec![row(0, "lead", ""), row(1, "worker", ""), row(1, "waiting", ""), row(0, "review", "set up by lead"), row(0, "manual", "set up by lead")]);
        assert_eq!(session_tree_age(40.0), "40s");
        assert_eq!(session_tree_age(720.0), "12m");
        assert_eq!(session_tree_age(3.0 * 3600.0), "3h");
        assert_eq!(session_tree_age(2.0 * 86400.0 * 2.0), "4d");
    }
}
