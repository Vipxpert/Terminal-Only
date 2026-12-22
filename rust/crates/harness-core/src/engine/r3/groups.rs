// /llm_harness/rust/crates/harness-core/src/engine/r3/groups.rs
//! @GROUP: named sets of sessions that share a topic. A question gets one answerer, the others a copy that wakes nobody; only the user pins a representative or changes another chat's membership.

use super::messages::{record_message, sibling_checkouts};
use super::peermsg::*;
use super::peers::_norm_ws;
use super::trustbits::agent_mode;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use crate::engine::{arg_value, ask_line, enter_workspace, SHARED_DIR};
use serde_json::{json, Value};
use std::path::Path;

/// How a copy of a group question starts; @WAIT_MSG inbox does not wake for it.
pub const GROUP_COPY: &str = "[group copy]";
/// A member counts as live this long after its last script, or while its inbox wait runs.
const LIVE_S: f64 = 1800.0;
const FORMS: &str = "'@GROUP list', 'show <name>', 'new <name> | <topic>', 'join <name>', 'leave <name>', 'tell <name> | <text>', 'ask <name> | <question> [| files: <a, b>]', 'poll <name> | <question>', 'vote <name> | <poll> | <agree, disagree or other> | <reason>', 'tally <name> | <poll>'; with the user's y: 'pin <name> | <session>', 'unpin <name>', 'add <name> | <session>', 'remove <name> | <session>', 'delete <name>'";
const USER_VERBS: [&str; 5] = ["pin", "unpin", "add", "remove", "delete"];

/// The one record of a project's groups, in the folder all its worktrees share.
pub fn groups_path() -> String {
    join(&[&g(&SHARED_DIR), "groups.json"])
}

pub fn load_groups() -> Value {
    let d = load_json(Path::new(&groups_path()), json!({}));
    if d.is_object() { d } else { json!({}) }
}

fn save_groups(d: &Value) -> Result<(), String> {
    save_json(Path::new(&groups_path()), d).map(|_| ()).map_err(|e| format!("groups.json could not be written: {e}"))
}

fn verb_of(entry: &str) -> String {
    entry.split_whitespace().next().unwrap_or("list").to_lowercase()
}

/// Whether the script changes what only the user may change in a group, so it goes to their desk tab.
pub fn group_needs_user(p: &Value) -> bool {
    strs(vget(p, "group")).iter().any(|e| USER_VERBS.contains(&verb_of(e).as_str()))
}

/// A session of this project as a group sees it, in whichever checkout it works.
#[derive(Clone, Debug, Default)]
struct Seat {
    name: String,
    ws: String,
    live: bool,
    last: f64,
    holds: Vec<String>,
    contracts: Vec<String>,
    advisor: bool,
}

impl Seat {
    fn is(&self, name: &str, ws: &str) -> bool {
        self.name.eq_ignore_ascii_case(name) && _norm_ws(&self.ws) == _norm_ws(ws)
    }
}

fn here() -> String {
    std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Every session of the project's checkouts, from their registries.
fn seats() -> Vec<Seat> {
    let mut all = vec![(here(), dirname(&sessions_path()))];
    all.extend(sibling_checkouts());
    let mut out = vec![];
    for (n, (ws, state)) in all.into_iter().enumerate() {
        let reg = load_json(Path::new(&join(&[&state, "sessions.json"])), json!({}));
        let cs = if n == 0 { load_contracts(Some(&reg)) } else { load_json(Path::new(&join(&[&state, "contracts.json"])), json!({})) };
        for (name, rec) in reg.as_object().into_iter().flatten() {
            let last = py_float(vget(rec, "last_active"));
            let beat = load_json(Path::new(&join(&[&state, "listeners", &format!("{name}.json")])), json!({}));
            let mut roles = strs(vget(rec, "roles"));
            roles.push(vtext(vget(rec, "role")));
            out.push(Seat {
                name: name.clone(),
                ws: ws.clone(),
                live: now() - last < LIVE_S || now() - py_float(vget(&beat, "at")) < 30.0,
                last,
                holds: held_paths(rec),
                contracts: cs.as_object().into_iter().flatten().filter(|(_, c)| vget(c, "by").as_str() == Some(name.as_str())).flat_map(|(_, c)| strs(vget(c, "paths"))).collect(),
                advisor: roles.iter().any(|r| r.contains("advisor")),
            });
        }
    }
    out
}

/// The one member that answers, and why; None for a group with nobody else in it.
// Comment (decision): owner 2026-12-22: the files a question names decide, never a guessed topic; the pinned representative and then a fallback answer only when no single owner is known, and the reason is always said, since a changing fallback would else go unseen
fn answerer<'a>(who: &'a [Seat], files: &[String], rep: Option<(&str, &str)>) -> Option<(&'a Seat, String)> {
    let clean = |f: &String| f.replace('\\', "/").trim_start_matches('/').to_string();
    let owners: Vec<&Seat> = who.iter().filter(|s| files.iter().map(clean).any(|f| s.holds.iter().chain(&s.contracts).any(|h| scope_path_covers(&f, h)))).collect();
    if let [one] = owners[..] {
        return Some((one, format!("it holds or advises the files named{}", if one.live { "" } else { "; it is idle, so it answers when it next runs" })));
    }
    let lead = match (files.is_empty(), owners.is_empty()) {
        (true, _) => "no files were named",
        (_, true) => "no member holds the files named",
        _ => "several members hold the files named",
    };
    let pinned = rep.and_then(|(n, w)| who.iter().find(|s| s.is(n, w)));
    if let Some(s) = pinned.filter(|s| s.live) {
        return Some((s, format!("{lead}, and it is the representative the user pinned")));
    }
    let off = if rep.is_some() { ", the pinned representative is not live" } else { "" };
    let held: Vec<String> = who.iter().flat_map(|s| s.holds.clone()).collect();
    let latest = |v: Vec<&'a Seat>| v.into_iter().max_by(|a, b| a.last.partial_cmp(&b.last).unwrap_or(std::cmp::Ordering::Equal));
    if let Some(s) = latest(who.iter().filter(|s| s.live && s.advisor && !s.contracts.is_empty() && !held.is_empty() && territory_overlap(&s.contracts, &held)).collect()) {
        return Some((s, format!("{lead}{off}, and it is the advisor that set the contracts on the group's files")));
    }
    if let Some(s) = latest(who.iter().filter(|s| s.live).collect()) {
        return Some((s, format!("{lead}{off}, and it is the live member active last")));
    }
    pinned.or_else(|| latest(who.iter().collect())).map(|s| (s, format!("{lead} and no member is live, so it answers when it next runs")))
}

/// Leave a message in the member's own mailbox, in this checkout or another. -> its id
fn post(me: &str, to: &Seat, text: &str, sid: &str) -> Result<String, String> {
    let sid = Some(sid).filter(|s| !s.is_empty());
    if _norm_ws(&to.ws) == _norm_ws(&here()) {
        return Ok(record_message(me, &[to.name.clone()], text, sid, false).0);
    }
    record_peer_message(&here(), me, &to.ws, "redirect", &to.name, text, sid).map(|r| r.0)
}

fn label(name: &str, ws: &str) -> String {
    if _norm_ws(ws) == _norm_ws(&here()) { name.to_string() } else { format!("{name} (in {})", folder_of(ws)) }
}

fn member_at(grp: &Value, name: &str, ws: &str) -> Option<usize> {
    grp["members"].as_array()?.iter().position(|m| vtext(&m["session"]).eq_ignore_ascii_case(name) && _norm_ws(&vtext(&m["ws"])) == _norm_ws(ws))
}

fn note(grp: &mut Value, line: String) {
    let mut log = grp["log"].as_array().cloned().unwrap_or_default();
    log.push(json!({"at": now(), "text": line}));
    grp["log"] = json!(log[log.len().saturating_sub(50)..].to_vec());
}

fn show(grp: &Value, all: &[Seat]) {
    let rep = vget(grp, "rep");
    println!("  [{}] {}", vtext(&grp["name"]), vtext(&grp["topic"]));
    for m in grp["members"].as_array().into_iter().flatten() {
        let (n, w) = (vtext(&m["session"]), vtext(&m["ws"]));
        let state = match all.iter().find(|s| s.is(&n, &w)) {
            None => "closed",
            Some(s) if s.live => "live",
            _ => "idle",
        };
        let pinned = vget(rep, "session") == &m["session"] && vget(rep, "ws") == &m["ws"];
        println!("    - {} ({state}){}", label(&n, &w), if pinned { ", representative pinned by the user" } else { "" });
    }
    if grp["members"].as_array().map_or(true, |a| a.is_empty()) {
        println!("    (no members)");
    }
    for q in grp["polls"].as_array().into_iter().flatten().filter(|q| !truthy(vget(q, "sent"))) {
        println!("    poll {}", tally(q));
    }
}

fn tally(q: &Value) -> String {
    let votes = q["votes"].as_array().cloned().unwrap_or_default();
    let of = |a: &str| votes.iter().filter(|v| v["answer"] == a).map(|v| format!("{}{}", label(&vtext(&v["session"]), &vtext(&v["ws"])), if truthy(&v["why"]) { format!(": {}", vtext(&v["why"])) } else { String::new() })).collect::<Vec<_>>();
    let missing: Vec<String> = q["voters"].as_array().into_iter().flatten().filter(|m| !votes.iter().any(|v| v["session"] == m["session"] && v["ws"] == m["ws"])).map(|m| label(&vtext(&m["session"]), &vtext(&m["ws"]))).collect();
    let part = |t: &str, v: Vec<String>| if v.is_empty() { String::new() } else { format!("; {t} ({}): {}", v.len(), v.join(", ")) };
    format!("{} '{}'{}{}{}{}", vtext(&q["id"]), vtext(&q["text"]), part("agree", of("agree")), part("disagree", of("disagree")), part("other", of("other")), part("no answer", missing))
}

/// Execute the script's @GROUP lines.
pub fn group_directive(p: &Value) -> Result<(), String> {
    let entries = strs(vget(p, "group"));
    if entries.is_empty() {
        return Ok(());
    }
    println!("\n=== GROUPS ===");
    let _lock = state_lock("group")?;
    let sid = if truthy(vget(p, "id")) { vtext(&p["id"]) } else { String::new() };
    for e in entries {
        if let Err(why) = one(&vtext(vget(p, "session")), &e, &sid) {
            println!("  [GROUP REFUSED] {why}");
        }
    }
    Ok(())
}

/// User-only command, which the web page calls: --workspace <folder> --group '<pin, unpin, add, remove or delete> <name> [| <session> [| <folder>]]'.
pub fn group_cli() -> Result<(), String> {
    let args = sys_argv();
    let entry = args.iter().position(|a| a == "--group").and_then(|i| args.get(i + 1)).cloned().unwrap_or_default();
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() || !USER_VERBS.contains(&verb_of(&entry).as_str()) {
        println!("usage: llm_harness --workspace <project folder> --group '<pin, unpin, add, remove or delete> <group> [| <session> [| <folder>]]'{}", if err.is_empty() { String::new() } else { format!(" | {err}") });
        return Ok(());
    }
    let _lock = state_lock("group_cli")?;
    if let Err(why) = one("the user", &entry, "") {
        println!("  [GROUP REFUSED] {why}");
    }
    Ok(())
}

fn folder_of(ws: &str) -> String {
    Path::new(ws).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()
}

fn one(me: &str, entry: &str, sid: &str) -> Result<(), String> {
    use std::io::IsTerminal;
    let verb = verb_of(entry);
    let rest = entry.trim().split_once(char::is_whitespace).map_or("", |x| x.1);
    let parts: Vec<String> = rest.split('|').map(|x| x.trim().to_string()).collect();
    let at = |n: usize| parts.get(n).cloned().unwrap_or_default();
    let (name, key, ws) = (at(0), at(0).to_lowercase(), here());
    let mut doc = load_groups();
    let all = seats();
    if verb == "list" {
        if doc.as_object().map_or(true, |o| o.is_empty()) {
            println!("  (no groups; '@GROUP new <name> | <topic>' makes one)");
        }
        doc.as_object().into_iter().flatten().for_each(|(_, v)| show(v, &all));
        return Ok(());
    }
    if !["show", "new", "join", "leave", "tell", "ask", "poll", "vote", "tally"].contains(&verb.as_str()) && !USER_VERBS.contains(&verb.as_str()) {
        return Err(format!("'{verb}' is not one of {FORMS}"));
    }
    if name.is_empty() || name.len() > 40 || !name.chars().all(|c| c.is_alphanumeric() || "-_.".contains(c)) {
        return Err(format!("a group needs a name of letters, digits, '-', '_' or '.', up to 40: {FORMS}"));
    }
    if me.is_empty() {
        return Err("@GROUP needs an @SESSION line".into());
    }
    let mine = json!({"session": me, "ws": ws});
    if verb == "new" {
        if doc.get(&key).is_some() {
            return Err(format!("group '{name}' exists already; '@GROUP join {name}' joins it"));
        }
        if at(1).is_empty() {
            return Err("a new group needs its topic: '@GROUP new <name> | <topic>'".into());
        }
        let mut grp = json!({"name": name, "topic": parts[1..].join(" | "), "members": [mine], "rep": null, "polls": [], "log": [], "by": me, "at": now()});
        note(&mut grp, format!("{me} made the group"));
        doc[&key] = grp;
        save_groups(&doc)?;
        println!("  [GROUP] {me} made group '{name}' and is in it; tell the user in one line");
        return Ok(());
    }
    let Some(mut grp) = doc.get(&key).cloned() else {
        return Err(format!("no group '{name}' ('@GROUP list' shows them)"));
    };
    if verb == "show" {
        show(&grp, &all);
        for l in grp["log"].as_array().into_iter().flatten().rev().take(5) {
            println!("    {}", vtext(&l["text"]));
        }
        return Ok(());
    }
    if USER_VERBS.contains(&verb.as_str()) {
        if agent_mode() {
            return Err(format!("only the user may {verb} here, in their desk tab or their own terminal; nothing changed"));
        }
        let who = at(1);
        let found: Vec<(String, String)> = if verb == "add" {
            all.iter().filter(|s| s.name.eq_ignore_ascii_case(&who) && (at(2).is_empty() || folder_of(&s.ws).eq_ignore_ascii_case(&at(2)))).map(|s| (s.name.clone(), s.ws.clone())).collect()
        } else {
            grp["members"].as_array().into_iter().flatten().map(|m| (vtext(&m["session"]), vtext(&m["ws"]))).filter(|(n, w)| n.eq_ignore_ascii_case(&who) && (at(2).is_empty() || folder_of(w).eq_ignore_ascii_case(&at(2)))).collect()
        };
        let target = match (&verb[..], &found[..]) {
            ("unpin" | "delete", _) => None,
            (_, [t]) => Some(t.clone()),
            (_, []) => return Err(format!("no {} '{who}'", if verb == "add" { "session" } else { "member" })),
            _ => return Err(format!("'{who}' works in several folders: add '| <folder>' for one of {}", found.iter().map(|(n, w)| label(n, w)).collect::<Vec<_>>().join(", "))),
        };
        if std::io::stdin().is_terminal() && env("LLM_HARNESS_DESK_SESSION").map_or(true, |s| s.is_empty()) {
            let ans = ask_line(&format!("Group '{name}': {verb} {who}? [y/N]: ")).unwrap_or_default();
            if !["y", "yes"].contains(&ans.trim().to_lowercase().as_str()) {
                println!("  [CANCELLED] group '{name}' stays as it is");
                return Ok(());
            }
        }
        let done = match (&verb[..], target) {
            ("delete", _) => {
                doc.as_object_mut().map(|o| o.remove(&key));
                save_groups(&doc)?;
                println!("  [GROUP] '{name}' deleted by the user");
                return Ok(());
            }
            ("pin", Some((n, w))) => {
                grp["rep"] = json!({"session": n, "ws": w});
                format!("the user pinned {} as the representative", label(&n, &w))
            }
            ("add", Some((n, w))) => {
                if member_at(&grp, &n, &w).is_some() {
                    return Err(format!("{} is in '{name}' already", label(&n, &w)));
                }
                grp["members"].as_array_mut().map(|a| a.push(json!({"session": n, "ws": w})));
                format!("the user added {}", label(&n, &w))
            }
            ("remove", Some((n, w))) => {
                drop_member(&mut grp, &n, &w);
                format!("the user removed {}", label(&n, &w))
            }
            _ => {
                grp["rep"] = Value::Null;
                "the user unpinned the representative".to_string()
            }
        };
        println!("  [GROUP] '{name}': {done}");
        note(&mut grp, done);
        doc[&key] = grp;
        return save_groups(&doc);
    }
    let inside = member_at(&grp, me, &ws).is_some();
    if verb == "join" {
        if inside {
            println!("  [GROUP] {me} is in '{name}' already");
            return Ok(());
        }
        grp["members"].as_array_mut().map(|a| a.push(mine));
        note(&mut grp, format!("{me} joined"));
        doc[&key] = grp.clone();
        save_groups(&doc)?;
        println!("  [GROUP] {me} joined '{name}'; tell the user in one line");
        show(&grp, &all);
        return Ok(());
    }
    if !inside {
        return Err(format!("{me} is not in '{name}'; '@GROUP join {name}' first"));
    }
    if verb == "leave" {
        drop_member(&mut grp, me, &ws);
        note(&mut grp, format!("{me} left"));
        doc[&key] = grp;
        save_groups(&doc)?;
        println!("  [GROUP] {me} left '{name}'; tell the user in one line");
        return Ok(());
    }
    let others: Vec<Seat> = all.iter().filter(|s| !s.is(me, &ws) && member_at(&grp, &s.name, &s.ws).is_some()).cloned().collect();
    let rep = Some((vtext(vget(&grp["rep"], "session")), vtext(vget(&grp["rep"], "ws")))).filter(|r| !r.0.is_empty());
    let rep = rep.as_ref().map(|(n, w)| (n.as_str(), w.as_str()));
    if verb == "vote" || verb == "tally" {
        let Some(i) = grp["polls"].as_array().and_then(|a| a.iter().position(|q| vtext(&q["id"]).eq_ignore_ascii_case(&at(1)))) else {
            return Err(format!("no poll '{}' in '{name}' ('@GROUP show {name}' lists the open ones)", at(1)));
        };
        let mut q = grp["polls"][i].clone();
        if truthy(vget(&q, "sent")) {
            return Err(format!("poll {} was summed up already: {}", at(1), tally(&q)));
        }
        if verb == "vote" {
            let answer = at(2).to_lowercase();
            let why = parts.get(3..).map(|r| r.join(" | ")).unwrap_or_default();
            if !["agree", "disagree", "other"].contains(&answer.as_str()) || (answer != "agree" && why.is_empty()) {
                return Err("a vote is '@GROUP vote <name> | <poll> | agree', or 'disagree' or 'other' with '| <reason>'".into());
            }
            let Some(voter) = q["voters"].as_array().and_then(|a| a.iter().find(|v| vtext(&v["session"]).eq_ignore_ascii_case(me) && _norm_ws(&vtext(&v["ws"])) == _norm_ws(&ws))).cloned() else {
                return Err(format!("{me} was not asked in poll {}", at(1)));
            };
            let mut votes = q["votes"].as_array().cloned().unwrap_or_default();
            votes.retain(|v| v["session"] != voter["session"] || v["ws"] != voter["ws"]);
            votes.push(json!({"session": voter["session"], "ws": voter["ws"], "answer": answer, "why": why}));
            q["votes"] = json!(votes);
            println!("  [GROUP] {me} answered {} in poll {} of '{name}'", at(2).to_lowercase(), at(1));
        }
        let full = q["votes"].as_array().map(|a| a.len()) == q["voters"].as_array().map(|a| a.len());
        if full || verb == "tally" {
            let sum = tally(&q);
            let everyone: Vec<Seat> = all.iter().filter(|s| member_at(&grp, &s.name, &s.ws).is_some()).cloned().collect();
            if let Some((r, why)) = answerer(&everyone, &[], rep) {
                let text = format!("[group {name}] poll of {} is in; you sum it up as the representative ({why}): {sum}. Say what is agreed and who disagreed or did not answer; votes give no extra weight over evidence, and what only the user may decide goes to the user.", vtext(&q["by"]["session"]));
                for s in everyone.iter().filter(|s| s.is(&r.name, &r.ws) || s.is(&vtext(&q["by"]["session"]), &vtext(&q["by"]["ws"]))) {
                    if s.is(me, &ws) {
                        println!("  [GROUP] {text}");
                    } else {
                        println!("  [SENT] the result to {} [{}]", label(&s.name, &s.ws), post(me, s, &text, sid)?);
                    }
                }
            }
            q["sent"] = json!(true);
        }
        grp["polls"][i] = q;
        doc[&key] = grp;
        return save_groups(&doc);
    }
    let files: Vec<String> = parts.last().filter(|l| parts.len() > 2 && l.to_lowercase().starts_with("files:")).map(|l| l[6..].split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()).unwrap_or_default();
    let text = parts[1..parts.len() - (verb == "ask" && !files.is_empty()) as usize].join(" | ");
    if text.is_empty() {
        return Err(format!("nothing to {verb}: '@GROUP {verb} {name} | <text>'"));
    }
    if others.is_empty() {
        return Err(format!("nobody else is in '{name}', so nothing was sent"));
    }
    if verb == "tell" {
        for s in &others {
            println!("  [SENT] to {} [{}]", label(&s.name, &s.ws), post(me, s, &format!("[group {name}] {text} (a notice: no answer needed)"), sid)?);
        }
    } else if verb == "poll" {
        let n = grp["polls"].as_array().and_then(|a| a.last()).and_then(|q| vtext(&q["id"])[1..].parse::<u64>().ok()).unwrap_or(0) + 1;
        let voters: Vec<Value> = others.iter().map(|s| json!({"session": s.name, "ws": grp["members"][member_at(&grp, &s.name, &s.ws).unwrap_or(0)]["ws"]})).collect();
        let mut polls = grp["polls"].as_array().cloned().unwrap_or_default();
        polls.push(json!({"id": format!("P{n}"), "text": text, "by": mine, "at": now(), "voters": voters, "votes": []}));
        grp["polls"] = json!(polls[polls.len().saturating_sub(20)..].to_vec());
        doc[&key] = grp;
        save_groups(&doc)?;
        for s in &others {
            println!("  [SENT] poll P{n} to {} [{}]", label(&s.name, &s.ws), post(me, s, &format!("[group {name}] poll P{n} from {me}: {text}. Answer with '@GROUP vote {name} | P{n} | agree', or 'disagree' or 'other' with '| <reason>'"), sid)?);
        }
        println!("  [GROUP] the result comes by message once all have answered; '@GROUP tally {name} | P{n}' sums it up earlier");
    } else {
        let Some((a, why)) = answerer(&others, &files, rep) else { return Err(format!("nobody in '{name}' can answer")) };
        let who = label(&a.name, &a.ws);
        let about = if files.is_empty() { String::new() } else { format!(" (files: {})", files.join(", ")) };
        println!("  [SENT] {who} answers for '{name}': {why} [{}]", post(me, a, &format!("[group {name}] {me} asks, and you answer for the group ({why}): {text}{about}. Answer with '@MESSAGE {me} | re <this message's id> <answer>', with your evidence and any member you know disagrees; settle only what can be undone, and leave to the user what is theirs."), sid)?);
        for s in others.iter().filter(|s| !s.is(&a.name, &a.ws)) {
            println!("  [SENT] a copy, which asks for nothing, to {} [{}]", label(&s.name, &s.ws), post(me, s, &format!("{GROUP_COPY} [group {name}] {me} asked {who} ({why}): {text}{about}. Nothing is asked of you; only if you disagree or know better, send '@MESSAGE {me} | re <this message's id> <reason>'."), sid)?);
        }
        println!("  [GROUP] the answer comes by message ('@WAIT_MSG inbox' waits for it); tell the user who answers and why");
    }
    Ok(())
}

fn drop_member(grp: &mut Value, name: &str, ws: &str) {
    if let Some(i) = member_at(grp, name, ws) {
        grp["members"].as_array_mut().map(|a| a.remove(i));
    }
    if vtext(vget(&grp["rep"], "session")).eq_ignore_ascii_case(name) && _norm_ws(&vtext(vget(&grp["rep"], "ws"))) == _norm_ws(ws) {
        grp["rep"] = Value::Null;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seat(name: &str, live: bool, last: f64, holds: &[&str], contracts: &[&str]) -> Seat {
        let v = |a: &[&str]| a.iter().map(|x| x.to_string()).collect();
        Seat { name: name.into(), ws: "/w".into(), live, last, holds: v(holds), contracts: v(contracts), advisor: !contracts.is_empty() }
    }

    #[test]
    fn who_answers() {
        let who = [seat("api", true, 1.0, &["api/**"], &[]), seat("ui", true, 3.0, &["ui/**"], &[]), seat("arch", true, 2.0, &[], &["api/**", "ui/**"]), seat("old", false, 9.0, &["docs/**"], &[])];
        let pick = |w: &[Seat], f: &[&str], rep: Option<(&str, &str)>| {
            let files: Vec<String> = f.iter().map(|x| x.to_string()).collect();
            answerer(w, &files, rep).map(|(s, y)| (s.name.clone(), y)).unwrap()
        };
        assert_eq!(pick(&who[..2], &["/api/a.rs"], Some(("ui", "/w"))).0, "api", "the holder of a named file comes before the representative");
        assert_eq!(pick(&who, &["/docs/a.md"], None).0, "old");
        let (n, why) = pick(&who, &["/api/a.rs"], Some(("ui", "/w")));
        assert!(n == "ui" && why.contains("several members") && why.contains("pinned"), "{n}: {why}");
        assert_eq!(pick(&who, &[], None).0, "arch", "an advisor with contracts on the group's files");
        let (n, why) = pick(&who[..2], &["/none.md"], Some(("old", "/w")));
        assert!(n == "ui" && why.contains("no member holds") && why.contains("active last"), "{n}: {why}");
        let (n, why) = pick(&who, &[], Some(("old", "/w")));
        assert!(n == "arch" && why.contains("the pinned representative is not live"), "{n}: {why}");
        assert!(pick(&who[3..], &[], None).1.contains("no member is live"));
        assert!(answerer(&[], &[], None).is_none());
    }

    #[test]
    fn user_verbs() {
        assert!(group_needs_user(&json!({"group": ["join a", "PIN a | b"]})));
        assert!(!group_needs_user(&json!({"group": ["leave a", "ask a | pin it?"]})) && !group_needs_user(&json!({})));
    }
}
