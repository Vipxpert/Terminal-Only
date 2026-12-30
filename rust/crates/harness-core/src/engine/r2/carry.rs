// /llm_harness/rust/crates/harness-core/src/engine/r2/carry.rs
//! What a session takes along to another computer in its portable file (.llm_harness/sessions/<name>.json) beside its aim and brief: its role and what it owes, skills, tags, files, first reads, leader and team; and a leader's hand-over of its workers.

use super::pyutil::*;
use super::scopes::scope_overlap;
use super::sessions::{portable_session_path, portable_sessions_dir, session_machine_id, write_portable_session};
use super::state::pid_alive;
use super::swarm::swarm_path;
use super::team::{approved_member, load_team_record, save_team_record};
use crate::engine::common::*;
use crate::engine::r3::prefetch::read_only;
use serde_json::{json, Map, Value};
use std::path::Path;

const FACTS: [&str; 6] = ["job", "duty", "skills", "tags", "tags_aim", "chat_id"];

fn reads(v: &Value) -> Vec<String> {
    let l = strs(v);
    read_only(l.iter().map(String::as_str))
}

/// Whether this process serves a swarm worker, whose hand-over its leader carries.
pub fn is_worker() -> bool {
    env("LLM_HARNESS_SWARM_WORKER").is_some_and(|s| !s.is_empty())
}

/// The facts of session `name` that go into its portable file; `redact` leaves out free text, as the user's "Carry sessions" setting asks.
pub fn facts_out(name: &str, rec: &Value, status: &str, redact: bool) -> Map<String, Value> {
    let mut out = Map::new();
    for k in FACTS {
        if truthy(vget(rec, k)) && !(redact && k == "duty") {
            out.insert(k.into(), rec[k].clone());
        }
    }
    if truthy(vget(rec, "team_leader")) {
        out.insert("leader".into(), rec["team_leader"].clone());
    }
    if status != "unclaimed" {
        return out;
    }
    // Comment (decision): the key is `files`, never `scope`: a file in git must not lock paths on a computer where nobody works on them, so they only become a scope when a chat claims the session there
    let held = if truthy(vget(vget(rec, "scope"), "paths")) { vget(rec, "scope") } else { vget(rec, "carried_files") };
    if truthy(vget(held, "paths")) {
        out.insert("files".into(), json!({"aim": vtext(vget(held, "aim")), "paths": strs(vget(held, "paths"))}));
    }
    if !redact {
        let r = reads(vget(rec, "prefetch"));
        if !r.is_empty() {
            out.insert("prefetch".into(), json!(r));
        }
        let teams: Map<String, Value> = vget(&load_team_record(), "proposals").as_object().into_iter().flatten().filter(|(_, p)| vtext(vget(p, "leader")) == name && vget(p, "status") == "approved").map(|(k, p)| (k.clone(), p.clone())).collect();
        if !teams.is_empty() {
            out.insert("team".into(), Value::Object(teams));
        }
    }
    out
}

/// Put the facts of a portable file from another computer on the session's record here.
pub fn facts_in(m: &Value, rec: &mut Value) {
    for k in FACTS {
        // Comment (decision): leader, PM-881: an ID never changes once a chat has it, so a record that already has a chat_id keeps it; a record the carry itself creates (sessions.rs builds it without one) takes the carried ID
        if truthy(vget(m, k)) && !(k == "chat_id" && truthy(vget(rec, k))) {
            rec[k] = m[k].clone();
        }
    }
    if truthy(vget(m, "leader")) {
        rec["team_leader"] = m["leader"].clone();
    }
    let waits = vget(m, "status") == "unclaimed";
    let first = reads(vget(m, "prefetch"));
    for (k, v) in [("carried_files", vget(m, "files").clone()), ("carried_team", vget(m, "team").clone()), ("prefetch", json!(first))] {
        if waits && truthy(&v) {
            rec[k] = v;
        } else if let Some(o) = rec.as_object_mut() {
            o.remove(k);
        }
    }
}

/// The carried files nobody here holds, and the others with who holds them.
fn free_files(reg: &Value, sess: &str, paths: &[String]) -> (Vec<String>, Vec<(String, String)>) {
    let mut taken: Vec<(String, String)> = vec![];
    for (other, rec) in reg.as_object().into_iter().flatten().filter(|(n, _)| n.as_str() != sess) {
        for (mine, _) in scope_overlap(paths, &strs(vget(vget(rec, "scope"), "paths"))) {
            if !taken.iter().any(|(p, _)| *p == mine) {
                taken.push((mine, other.clone()));
            }
        }
    }
    (paths.iter().filter(|p| !taken.iter().any(|(t, _)| t == *p)).cloned().collect(), taken)
}

/// A session just claimed here takes the files and the team that came with it. -> whether portable files changed on disk.
pub fn claim(rec: &mut Value, reg: &Value, sess: &str) -> bool {
    let files = vpop(rec, "carried_files");
    let paths = strs(vget(&files, "paths"));
    if !paths.is_empty() {
        let (free, taken) = free_files(reg, sess, &paths);
        if !free.is_empty() {
            println!("=== FILES: {sess} holds here what it held before: {} ===", free.iter().map(|p| format!("/{}", p.trim_start_matches('/'))).collect::<Vec<_>>().join(", "));
            rec["scope"] = json!({"aim": vget(&files, "aim"), "paths": free});
        }
        if !taken.is_empty() {
            println!("=== FILES NOT TAKEN: another session holds them here: {} ===", taken.iter().map(|(p, o)| format!("/{} ({o})", p.trim_start_matches('/'))).collect::<Vec<_>>().join(", "));
        }
    }
    let leader = vtext(vget(rec, "team_leader"));
    if !leader.is_empty() {
        println!("=== TEAM MEMBER: {sess} worked in {leader}'s team ===");
    }
    claim_team(&vpop(rec, "carried_team"), sess);
    drop_worker_files(sess)
}

// Comment (decision): the team arrives as a proposal, not as approved: opening workers rests on the user's own answer, and anyone who can push to the repository can write this file
fn claim_team(team: &Value, sess: &str) {
    let mut all = load_team_record();
    let mut came = vec![];
    for (id, p) in team.as_object().into_iter().flatten() {
        let have = vget(vget(&all, "proposals"), id).clone();
        if !p["members"].is_array() || vget(&have, "members") == &p["members"] || (truthy(&have) && vtext(vget(&have, "leader")) != sess) {
            continue;
        }
        let mut q = p.clone();
        q["leader"] = json!(sess);
        q["status"] = json!("proposed");
        q["updated_at"] = json!(now());
        all["proposals"][id.as_str()] = q;
        came.push(id.clone());
    }
    if came.is_empty() {
        return;
    }
    match save_team_record(&all) {
        Ok(()) => println!("=== TEAM: {} came along as a proposal: the user approves it once on this computer ('@TEAM approve {}'), then its workers open under their own names with '| run <host>' ===", came.join(", "), came[0]),
        Err(e) => println!("  [TEAM NOT CARRIED] {}: {e}", came.join(", ")),
    }
}

/// A leader back on the computer it handed over from has its workers there still, so their portable files go.
fn drop_worker_files(sess: &str) -> bool {
    let here = session_machine_id();
    let mut gone = false;
    for ent in std::fs::read_dir(portable_sessions_dir()).into_iter().flatten().flatten() {
        let m = load_json(&ent.path(), Value::Null);
        if !here.is_empty() && vget(&m, "leader") == sess && vget(&m, "machine") == here.as_str() {
            gone |= std::fs::remove_file(ent.path()).is_ok();
        }
    }
    super::sessions::forget_carried();
    gone
}

/// A leader that hands over writes a portable file for each of its workers too. Their records here stay as they are.
pub fn hand_over_workers(reg: &Value, me: &str) {
    let roster = load_json(Path::new(&swarm_path()), json!({}));
    let mut sent = vec![];
    for (name, w) in roster.as_object().into_iter().flatten().filter(|(_, w)| vget(w, "leader") == me) {
        if !vget(reg, name).is_object() {
            continue;
        }
        if vget(w, "state") == "running" && pid_alive(py_int(vget(w, "pid"))) {
            println!("  [NOT CARRIED] {name} still runs: let it finish and send '@UNCLAIM <brief>' itself, then unclaim again");
            continue;
        }
        let mut rec = reg[name].clone();
        // Comment (invariant): a worker's own words live in its worktree's registry, and this checkout's copy still has the reads it was opened with, which it has run
        let own = vget(&load_json(Path::new(&crate::storage::state_file(&vtext(vget(w, "git_dir")), &["sessions.json"])), json!({})), name).clone();
        for k in FACTS.iter().chain(&["brief"]) {
            if truthy(vget(&own, k)) {
                rec[*k] = own[*k].clone();
            }
        }
        let mut first = reads(vget(&own, "prefetch"));
        if first.is_empty() {
            first = approved_member(me, name).map(|m| reads(vget(&m, "prefetch"))).unwrap_or_default();
        }
        rec["prefetch"] = json!(first);
        rec["team_leader"] = json!(me);
        if let Some(left) = crate::engine::r3::swarmlife::closed_worker_work(w) {
            println!("  [NOT CARRIED] {name}: {left}; bring it into this branch first, or it stays on this computer");
            rec["brief"] = json!(format!("{} NOT CARRIED OVER: {left}, on {}.", vtext(vget(&rec, "brief")), session_machine_id()));
        }
        write_portable_session(name, &rec, "unclaimed", 0);
        if isfile(&portable_session_path(name)) {
            sent.push(name.clone());
        }
    }
    if !sent.is_empty() {
        println!("  [TEAM HANDED OVER] {} go with it: on the other computer a chat claims each by name, or their leader opens them again", sent.join(", "));
    }
}

/// Whether leader `me` may open a worker under the name of this unclaimed record: it is that worker, come from another computer.
pub fn returning_worker(rec: &Value, me: &str) -> bool {
    truthy(vget(rec, "portable")) && truthy(vget(rec, "unclaimed")) && vget(rec, "team_leader") == me
}

/// Give a worker opened again what its record from the other computer still had.
pub fn restore_worker(old: &Value, rec: &mut Value) {
    for k in FACTS {
        if truthy(vget(old, k)) && !truthy(vget(rec, k)) {
            rec[k] = old[k].clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waiting_session_carries_its_work_and_a_running_one_only_its_role() {
        let rec = json!({"job": "qa", "skills": ["a"], "tags": ["rust"], "duty": {"owes": "a report"}, "team_leader": "lead", "scope": {"aim": "x", "paths": ["src/**"]}, "prefetch": ["@PROBE /a.rs | TOC", "@RUN rm x"]});
        let out = Value::Object(facts_out("w", &rec, "unclaimed", false));
        assert_eq!(out["files"], json!({"aim": "x", "paths": ["src/**"]}));
        assert_eq!(out["prefetch"], json!(["@PROBE /a.rs | TOC"]), "only reads travel");
        assert!(out.get("scope").is_none() && out["leader"] == "lead" && out["duty"]["owes"] == "a report");
        let red = facts_out("w", &rec, "unclaimed", true);
        assert!(!red.contains_key("duty") && !red.contains_key("prefetch") && red.contains_key("files"));
        let run = facts_out("w", &rec, "active", false);
        assert!(!run.contains_key("files") && !run.contains_key("prefetch") && run["job"] == "qa");
        let mut back = json!({"scope": null});
        let mut m = out.clone();
        m["status"] = json!("unclaimed");
        m["prefetch"] = json!(["@RUN rm x", "@PROBE /a.rs | TOC"]);
        facts_in(&m, &mut back);
        assert!(back["scope"].is_null() && back["carried_files"]["paths"] == json!(["src/**"]) && back["job"] == "qa", "nothing is locked before a claim");
        assert_eq!(back["prefetch"], json!(["@PROBE /a.rs | TOC"]), "a file someone pushed runs nothing");
        m["status"] = json!("active");
        facts_in(&m, &mut back);
        assert!(back.get("carried_files").is_none() && back.get("prefetch").is_none(), "claimed elsewhere, nothing waits here");
    }

    /// PM-854: a session's chat ID goes along to another computer, free text left out or not, and comes back on its record there.
    #[test]
    fn a_session_takes_its_chat_id_along() {
        let rec = json!({"job": "qa", "chat_id": "c0ffee"});
        for redact in [false, true] {
            let out = Value::Object(facts_out("w", &rec, "active", redact));
            assert_eq!(out["chat_id"], "c0ffee", "redact {redact}");
            let mut back = json!({});
            facts_in(&out, &mut back);
            assert_eq!(back["chat_id"], "c0ffee");
        }
    }

    /// PM-881: a record that already has a chat ID keeps it; the carried one gives way.
    #[test]
    fn a_record_keeps_its_own_chat_id() {
        let mut here = json!({"job": "qa", "chat_id": "mine"});
        facts_in(&json!({"job": "dev", "chat_id": "carried"}), &mut here);
        assert_eq!(here["chat_id"], "mine");
        assert_eq!(here["job"], "dev", "the other facts still come in");
    }

    /// PM-881: a record the carry creates takes the carried ID, never a fresh one first (sessions.rs builds the new record with no chat_id, then calls facts_in).
    #[test]
    fn a_record_the_carry_creates_takes_the_carried_chat_id() {
        let mut made = json!({"aim": "x", "portable": true, "unclaimed": true});
        assert!(crate::engine::r3::chatid::chat_id(&made).is_none(), "the new record has no ID of its own yet");
        facts_in(&json!({"chat_id": "carried", "status": "unclaimed"}), &mut made);
        assert_eq!(made["chat_id"], "carried");
    }

    #[test]
    fn files_someone_holds_here_are_left_to_them() {
        let reg = json!({"w": {"scope": {"paths": ["src/a.rs"]}}, "other": {"scope": {"paths": ["src/b.rs"]}}, "idle": {"carried_files": {"paths": ["src/a.rs"]}}});
        let (free, taken) = free_files(&reg, "w", &["src/a.rs".into(), "src/b.rs".into()]);
        assert_eq!(free, vec!["src/a.rs".to_string()]);
        assert_eq!(taken, vec![("src/b.rs".to_string(), "other".to_string())]);
    }

    #[test]
    fn only_its_own_worker_from_elsewhere_is_opened_again() {
        let r = json!({"portable": true, "unclaimed": true, "team_leader": "lead", "job": "qa"});
        assert!(returning_worker(&r, "lead") && !returning_worker(&r, "x"));
        assert!(!returning_worker(&json!({"unclaimed": true, "team_leader": "lead"}), "lead"));
        let mut n = json!({"tags": ["new"]});
        restore_worker(&json!({"job": "qa", "tags": ["old"]}), &mut n);
        assert_eq!(n, json!({"job": "qa", "tags": ["new"]}));
    }
}
