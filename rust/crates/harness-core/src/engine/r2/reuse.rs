// /llm_harness/rust/crates/harness-core/src/engine/r2/reuse.rs
//! Which existing chats could take a part of a new team, answered by the owner's five questions
//! (docs/specs/team-and-roles.md, section 2), over every checkout of the project and the closed workers.

use super::pyutil::*;
use super::scopes::path_in;
use crate::engine::common::*;
use crate::engine::r3::messages::sibling_checkouts;
use crate::engine::r3::swarmlife::{closed_worker_chat, closed_worker_unreachable, closed_worker_work};
use serde_json::{json, Value};
use std::path::Path;

pub fn app_name(host: &str) -> String {
    match host {
        "" => "unknown",
        "claude-code" => "Claude Code",
        "antigravity" => "Antigravity",
        "codex" => "Codex",
        "opencode" => "OpenCode",
        h => h,
    }
    .to_string()
}

/// The files a session record says it worked on.
fn files_of(rec: &Value) -> Vec<String> {
    let mut out = strs(vget(vget(rec, "scope"), "paths"));
    out.extend(match vget(rec, "working_set") {
        Value::Object(m) => m.keys().cloned().collect(),
        v => strs(v),
    });
    out.sort();
    out.dedup();
    out
}

fn plain(p: &str) -> String {
    p.trim().trim_start_matches('/').trim_end_matches("/**").trim_end_matches("/*").trim_end_matches('/').to_string()
}

/// The first file both lists cover, or None.
pub fn shared_file(a: &[String], b: &[String]) -> Option<String> {
    a.iter().find(|x| b.iter().any(|y| { let (x, y) = (plain(x), plain(y)); !x.is_empty() && !y.is_empty() && (path_in(&x, &y) || path_in(&y, &x)) })).cloned()
}

/// What the evaluation needs from outside the records, passed in so tests need no git and no host.
pub struct Look<'a> {
    pub me: &'a str,
    pub my_chat: &'a str,
    pub machine: &'a str,
    pub now: f64,
    pub listens: &'a dyn Fn(&str) -> bool,
    pub unreachable: &'a dyn Fn(&str, &Value) -> Option<String>,
    pub work: &'a dyn Fn(&Value) -> Option<String>,
}

/// The candidates of all checkouts (folder, its sessions) and the worker list, one per chat.
pub fn evaluate(sources: &[(String, Value)], roster: &Value, look: &Look) -> Vec<Value> {
    let mut recs: Vec<(String, String, Value)> = vec![];
    for (folder, reg) in sources {
        for (n, r) in reg.as_object().into_iter().flatten().filter(|(_, r)| r.is_object()) {
            recs.push((folder.clone(), n.clone(), r.clone()));
        }
    }
    // Comment (constraint): a worker whose empty folder was removed at its close lives on only in the worker list, which kept its chat
    for (n, w) in roster.as_object().into_iter().flatten().filter(|(_, w)| w["state"] == "closed" && truthy(vget(w, "host_session_id"))) {
        if !recs.iter().any(|(_, m, r)| m == n && truthy(vget(r, "host_session_id"))) {
            recs.push((vtext(vget(w, "worktree")), n.clone(), json!({"host": vget(w, "host"), "host_session_id": vget(w, "host_session_id"), "last_machine": look.machine, "aim": vget(w, "aim"), "last_active": vget(w, "started")})));
        }
    }
    let sid = |r: &Value| vtext(vget(r, "host_session_id"));
    // Comment (order): records that know their chat come first, newest first, so a copy without a chat id folds into the real one and the newest name leads
    recs.sort_by(|a, b| sid(&a.2).is_empty().cmp(&sid(&b.2).is_empty()).then(py_float(vget(&b.2, "last_active")).total_cmp(&py_float(vget(&a.2, "last_active")))));
    let mut out: Vec<Value> = vec![];
    for (folder, name, r) in &recs {
        let chat = sid(r);
        if name == look.me || (!chat.is_empty() && chat == look.my_chat) {
            continue;
        }
        let same = out.iter_mut().find(|c| if chat.is_empty() { c["session"] == json!(name) || strs(&c["also"]).contains(name) } else { c["chat"] == json!(chat) });
        if let Some(c) = same {
            if c["session"] != json!(name) && !strs(&c["also"]).contains(name) {
                c["also"].as_array_mut().unwrap().push(json!(name));
            }
            let mut f = strs(&c["files"]);
            f.extend(files_of(r));
            f.sort();
            f.dedup();
            c["files"] = json!(f);
            if c["busy"].is_null() && c["closed_worker"] == false {
                c["busy"] = json!(busy(r, look, false));
            }
            continue;
        }
        let w = vget(roster, name);
        let closed = w["state"] == "closed" && !chat.is_empty();
        let running = truthy(w) && !closed && w["state"] != "closed";
        let machine = vtext(vget(r, "last_machine"));
        let away = !machine.is_empty() && machine != look.machine;
        // Comment (constraint): @SPLIT reopens only the leader's own closed worker; the list called another leader's one wakeable, so an approved team lost that member when it was opened (2026-12-24)
        let owner = vtext(vget(w, "leader"));
        let gone = if !closed || away { None } else if !owner.is_empty() && owner != look.me { Some(format!("it was {owner}'s worker, and only that session can reopen it")) } else { (look.unreachable)(name, w) };
        let wake = if chat.is_empty() {
            "only by the user, who opens the chat".to_string()
        } else if away {
            format!("only by the user, on {machine}")
        } else if closed {
            gone.as_ref().map_or("yes, with '| reopen'".into(), |g| format!("no: {g}"))
        } else if running || (look.listens)(name) {
            "yes".into()
        } else {
            "only by the user, who writes in it: it is not listening".into()
        };
        let is_busy = if running { Some(format!("it works for {}", vtext(vget(w, "leader")))) } else if closed { (look.work)(w) } else { busy(r, look, true) };
        out.push(json!({"session": name, "also": [], "chat": chat, "folder": folder, "app": app_name(&vtext(vget(r, "host"))),
            "kind": if !chat.is_empty() { "auto-shell" } else if vtext(vget(r, "host")).is_empty() { "manual" } else { "unknown" },
            "machine": if chat.is_empty() { "any".to_string() } else if machine.is_empty() { "unknown".into() } else { machine },
            "wake": wake, "usable": gone.is_none(), "busy": is_busy, "aim": vtext(vget(r, "aim")), "files": files_of(r), "closed_worker": closed,
            "idle_hours": ((look.now - py_float(vget(r, "last_active"))) / 3600.0).max(0.0).round()}));
    }
    out
}

/// Why an ordinary session is not free, or None.
fn busy(r: &Value, look: &Look, age: bool) -> Option<String> {
    let last = py_float(vget(r, "last_active"));
    if truthy(vget(r, "scope")) {
        Some("it holds files".into())
    } else if truthy(vget(r, "waiting")) || truthy(vget(r, "waiting_msg")) {
        Some("it waits for another chat".into())
    } else if truthy(vget(r, "delegated")) {
        Some("work it handed out is not back".into())
    } else if age && !truthy(vget(r, "unclaimed")) && last > 0.0 && look.now - last < super::team::TEAM_IDLE_SECS {
        Some("it was active in the last half hour".into())
    } else {
        None
    }
}

/// The candidates for a team of `me`, read from this machine's records.
pub fn reuse_candidates(me: &str) -> Vec<Value> {
    let own = load_json(Path::new(&super::sessions::sessions_path()), json!({}));
    let my_chat = vtext(vget(vget(&own, me), "host_session_id"));
    let mut sources = vec![(abspath("."), own)];
    for (folder, state) in sibling_checkouts() {
        sources.push((folder, load_json(Path::new(&join(&[&state, "sessions.json"])), json!({}))));
    }
    let roster = load_json(Path::new(&super::swarm::swarm_path()), json!({}));
    let machine = crate::engine::session_machine_id();
    evaluate(&sources, &roster, &Look { me, my_chat: &my_chat, machine: &machine, now: now(), listens: &|n| super::advisors::inbox_listening(n), unreachable: &closed_worker_unreachable, work: &closed_worker_work })
}

/// One candidate as a line of the preview.
pub fn candidate_line(c: &Value) -> String {
    let also = strs(&c["also"]);
    let h = py_float(&c["idle_hours"]);
    let age = if h >= 48.0 { format!("{} days ago", (h / 24.0).round()) } else { format!("{h}h ago") };
    format!("{}{} | {}, {}{} | wake: {} | free: {} | last {age}: {}",
        vtext(&c["session"]), if also.is_empty() { String::new() } else { format!(" (same chat: {})", also.join(", ")) }, vtext(&c["app"]), vtext(&c["kind"]),
        if c["kind"] == "manual" { String::new() } else { format!(" on {}", vtext(&c["machine"])) }, vtext(&c["wake"]),
        c["busy"].as_str().map_or("yes".to_string(), |b| format!("no, {b}")), cprefix(&vtext(&c["aim"]), 110))
}

/// The free, usable candidate whose files a new member would take, with one shared file.
pub fn overlooked<'a>(candidates: &'a [Value], paths: &[String]) -> Option<(&'a Value, String)> {
    candidates.iter().filter(|c| c["busy"].is_null() && c["usable"] == true).find_map(|c| shared_file(paths, &strs(&c["files"])).map(|f| (c, f)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look<'a>(work: &'a dyn Fn(&Value) -> Option<String>, gone: &'a dyn Fn(&str, &Value) -> Option<String>) -> Look<'a> {
        Look { me: "lead", my_chat: "me-1", machine: "pc", now: 100_000.0, listens: &|_| false, unreachable: gone, work }
    }

    fn sources() -> Vec<(String, Value)> {
        vec![
            ("/p.wt".into(), json!({"lead": {"host_session_id": "me-1"}, "copy": {"last_active": 1.0}, "dev": {"scope": {"paths": ["cli/**"]}}})),
            ("/p".into(), json!({
                "infra": {"host": "antigravity", "host_session_id": "a", "last_machine": "pc", "last_active": 99_000.0, "aim": "build"},
                "copy": {"host": "antigravity", "host_session_id": "a", "last_machine": "pc", "last_active": 10.0, "aim": "old"},
                "lead-old-name": {"host_session_id": "me-1"},
                "far": {"host": "codex", "host_session_id": "f", "last_machine": "laptop", "last_active": 10.0, "working_set": ["docs/a.md"]},
                "web": {"last_active": 10.0, "aim": "read"}})),
            ("/p.swarm/dev".into(), json!({"dev": {"host": "claude-code", "host_session_id": "d", "last_machine": "pc", "last_active": 20.0, "aim": "menu", "scope": {"paths": ["cli/**"]}}})),
        ]
    }

    fn get<'a>(c: &'a [Value], n: &str) -> &'a Value {
        c.iter().find(|x| x["session"] == n).unwrap_or(&Value::Null)
    }

    #[test]
    fn every_checkout_is_read_and_one_chat_counts_once() {
        let roster = json!({"dev": {"state": "closed", "leader": "lead", "host": "claude-code"}, "tidy": {"state": "closed", "host": "claude-code", "host_session_id": "t", "aim": "gone folder"}, "smoke": {"state": "closed"}});
        let c = evaluate(&sources(), &roster, &look(&|_| None, &|_, _| None));
        let mut names: Vec<String> = c.iter().map(|x| vtext(&x["session"])).collect();
        names.sort();
        assert_eq!(names, ["dev", "far", "infra", "tidy", "web"], "neither the leader's own chat nor a worker without a known chat is offered");
        assert_eq!(get(&c, "infra")["also"], json!(["copy"]));
        assert_eq!(get(&c, "infra")["busy"], json!("it was active in the last half hour"));
        assert_eq!((&get(&c, "dev")["wake"], &get(&c, "dev")["busy"]), (&json!("yes, with '| reopen'"), &Value::Null), "files still listed on a closed worker do not exclude it");
        let other = evaluate(&sources(), &json!({"dev": {"state": "closed", "leader": "someone", "host": "claude-code"}}), &look(&|_| None, &|_, _| None));
        assert_eq!((&get(&other, "dev")["wake"], &get(&other, "dev")["usable"]), (&json!("no: it was someone's worker, and only that session can reopen it"), &json!(false)));
        assert_eq!(get(&c, "far")["wake"], "only by the user, on laptop");
        assert_eq!((&get(&c, "web")["kind"], &get(&c, "web")["machine"]), (&json!("manual"), &json!("any")));
        let line = candidate_line(get(&c, "dev"));
        assert!(line.contains("Claude Code, auto-shell on pc") && line.contains("free: yes") && line.contains("menu"), "{line}");
    }

    #[test]
    fn a_new_member_on_a_free_candidates_files_is_noticed() {
        let roster = json!({"dev": {"state": "closed", "leader": "lead", "host": "claude-code"}});
        let paths = vec!["/cli/src/menu.rs".to_string()];
        let c = evaluate(&sources(), &roster, &look(&|_| None, &|_, _| None));
        assert_eq!(overlooked(&c, &paths).map(|(x, _)| vtext(&x["session"])).as_deref(), Some("dev"));
        assert!(overlooked(&c, &["client/a.rs".into()]).is_none(), "a longer folder name is another folder");
        let c = evaluate(&sources(), &roster, &look(&|_| Some("its branch holds 2 commits".into()), &|_, _| None));
        assert!(overlooked(&c, &paths).is_none(), "one with unmerged work is not free");
        let c = evaluate(&sources(), &roster, &look(&|_| None, &|_, _| Some("no history".into())));
        assert!(overlooked(&c, &paths).is_none() && vtext(&get(&c, "dev")["wake"]).starts_with("no: "), "nor one whose chat is gone");
        let c = evaluate(&sources(), &json!({"dev": {"state": "running", "leader": "x"}}), &look(&|_| None, &|_, _| None));
        assert_eq!(get(&c, "dev")["busy"], "it works for x");
    }
}
