// /llm_harness/rust/crates/harness-core/src/engine/r3/split.rs
// harness.py 13977-14150: waking a worker whose run ended, routing leader/worker messages, @SPLIT (create_session), the handoff facts and giving back unfinished delegated work.

use super::stubs::*;
use super::swarmlife::*;
use super::swarmrun::*;
use super::peers::*;
use super::enforce::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::LazyLock;

fn obj(v: Value) -> Value {
    if v.is_object() { v } else { json!({}) }
}

/// Take a ' | behind ok' part off a directive's parts (in any place after the name, so a '| wait none' or '| run <host>' stays the last part): true when it was there.
pub fn take_behind_ok(parts: &mut Vec<String>) -> bool {
    let n = parts.len();
    let first = parts.first().cloned();
    parts.retain(|x| !x.trim().eq_ignore_ascii_case("behind ok"));
    if parts.first() != first.as_ref() {
        parts.insert(0, first.unwrap_or_default());
    }
    parts.len() != n
}

/// The [WORKER HELD] line for a wake held because this folder lacks the upstream commits in `st`.
pub fn held_line(name: &str, what: &str, st: &Value) -> String {
    format!("  [WORKER HELD] {name}: {what}: {} has {} commit(s) this folder lacks, so work was done elsewhere; send @GIT_PULL in a script of its own first (messages and brakes act before a pull in the same script) and read them, then send this again; when the pull really cannot happen yet, add ' | behind ok' to this line", st["up"].as_str().unwrap_or("the upstream"), st["behind"])
}

// Comment (decision): PM-265 (owner, 2026-12-24: 'Why does "I'm back" lead to an assumption of nothing change?'): a leader back after a night away woke its workers on a checkout 41 commits behind, so they planned on old code; while this folder (the leader's, the run's own cwd) lacks upstream commits no worker is started or woken, and ' | behind ok' is the way past it for a pull that really cannot happen yet
/// The [WORKER HELD] line when this folder lacks commits of its upstream and the line did not say ' | behind ok'; None lets the wake go on.
pub fn wake_held(name: &str, what: &str, behind_ok: bool) -> Option<String> {
    if behind_ok {
        return None;
    }
    crate::engine::r1::footer_git::upstream_status().map(|st| held_line(name, what, &st))
}

/// What a wake answers before it tries a start: Some(true) when the worker's run is already going, Some(false) when it is not running at all, None when a start is needed.
// Comment (decision): leader PM-482: a message woke an ended worker, then the same run's swarm_resume_due woke it again, found the new run alive and got false, so the leader read 'could not be resumed' about a worker that had started; a run already going is a wake done
pub fn wake_before(state: &str, alive: bool) -> Option<bool> {
    match (state, alive) {
        ("running", true) => Some(true),
        ("running", false) => None,
        _ => Some(false),
    }
}

/// After the leader messages a worker, or resumes a paused one (with its own prompt): a worker whose run has ended is resumed on its own host session. -> True when a run was started. `behind_ok` skips the hold on a folder that lacks upstream commits (callers that checked it themselves pass true).
pub fn swarm_wake(me: &str, name: &str, prompt: Option<&str>, behind_ok: bool) -> bool {
    // Comment (decision): a headless run answers one prompt and exits (docs/plan.md open question, settled here), so the leader's message would wait unread until the worker ran again; the harness resumes the worker's own host session instead of keeping a process alive
    let mut roster = obj(load_json(Path::new(&swarm_path()), json!({})));
    let mut w = obj(vget(&roster, name).clone());
    if w["state"] == "paused" {
        println!("  [WORKER PAUSED] {name} reads this once you resume it with @BRAKE {name} | resume");
        return false;
    }
    if let Some(done) = wake_before(w["state"].as_str().unwrap_or(""), pid_alive(py_int(vget(&w, "pid")))) {
        return done;
    }
    if let Some(l) = wake_held(name, "the message is stored, but its ended run is not resumed", behind_ok) {
        println!("{l}");
        return false;
    }
    let key = norm_real_path(&vtext(vget(&w, "worktree")));
    let mut sid = vtext(vget(vget(&load_json(Path::new(&trust_path()), json!({})), &key), "host_session_id"));
    let mut unclaimed = false;
    if sid.is_empty() {
        sid = swarm_host_conversation(&w).unwrap_or_default();
        unclaimed = !sid.is_empty();
    }
    if sid.is_empty() {
        println!("  [WORKER NOT RESUMED] {name}: {}", swarm_unclaimed_dead(name).unwrap_or_else(|| "it has no host session to resume".into()));
        return false;
    }
    let host = vtext(vget(&w, "host"));
    let over = std::env::var("LLM_HARNESS_SWARM_RESUME_CMD").ok().filter(|v| !v.is_empty());
    let template: Vec<String> = match &over {
        Some(o) => shlex_split(o, true).unwrap_or_default(),
        None => SWARM_RESUME.get(host.as_str()).map(|t| t.iter().map(|s| s.to_string()).collect()).unwrap_or_default(),
    };
    if template.is_empty() {
        println!("  [WORKER NOT RESUMED] {name}: no resume command is known for {}", py_str(vget(&w, "host")));
        return false;
    }
    let model = vtext(vget(&w, "model"));
    let template = swarm_lean(&swarm_with_model(template, &host, Some(model.as_str()).filter(|m| !m.is_empty()), over.is_none()), &host);
    let (new_sid, note) = swarm_compact(&mut w, &sid, None, Some(name));
    if new_sid != sid {
        swarm_compact_move(name, &w, &sid, &new_sid);
        sid = new_sid;
    }
    if let Some(note) = note.filter(|n| !n.is_empty()) {
        println!("  [WORKER {}] {name}: {note}", if note.starts_with("shadow") { "COMPACTION MEASURED" } else if note.starts_with("compacted") { "COMPACTED" } else { "NOT COMPACTED" });
    }
    let why = if unclaimed { "to send its first harness script again" } else if prompt.is_none() { "to read the message" } else { "to go on with its task" };
    let tpl = if unclaimed { SWARM_UNCLAIMED_PROMPT } else { prompt.filter(|p| !p.is_empty()).unwrap_or(SWARM_RESUME_PROMPT) };
    let prompt = super::util::py_format(tpl, &[("leader", me), ("name", name)]);
    let mut cmd: Vec<String> = std::iter::once(host_cli_path(&template[0]).unwrap_or_else(|| template[0].clone()))
        .chain(template[1..].iter().map(|a| if a == "{prompt}" { prompt.clone() } else if a == "{session}" { sid.clone() } else { a.clone() }))
        .collect();
    if host == "antigravity" && over.is_none() && truthy(vget(&w, "host_log")) {
        cmd.splice(1..1, ["--log-file".to_string(), vtext(&w["host_log"])]);
    }
    let (pid, err) = swarm_spawn_host(name, if over.is_some() { "" } else { &host }, &cmd, &vtext(&w["worktree"]), &swarm_env(me, name), &vtext(&w["log"]));
    let Some(pid) = pid else {
        println!("  [WORKER NOT RESUMED] {name}: {err}");
        return false;
    };
    w["pid"] = json!(pid);
    w["resumed"] = json!(now());
    w["watch_pid"] = launch_json(swarm_watch_open(Some(name), &w));
    roster[name] = w;
    let _ = save_json(Path::new(&swarm_path()), &roster);
    println!("  [WORKER RESUMED] {name} (process {pid}) on its host session, {why}");
    true
}

/// The folder a message from me to `to` goes to when they are a swarm leader and one of its running workers (either way), or two running workers of one leader, or None.
pub fn swarm_route(me: &str, to: &str) -> Option<String> {
    let roster = obj(load_json(Path::new(&swarm_path()), json!({})));
    let cwd = std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    route_in(&roster, me, to, &cwd)
}

fn route_in(roster: &Value, me: &str, to: &str, cwd: &str) -> Option<String> {
    let live = |w: &Value| w["state"] == "running" || w["state"] == "paused";
    let w = vget(roster, to);
    if truthy(w) && w["leader"] == me && live(w) {
        return w.get("worktree").filter(|v| !v.is_null()).map(vtext);
    }
    let mine = vget(roster, me);
    let here = truthy(mine) && mine["state"] == "running" && _norm_ws(cwd) == _norm_ws(&vtext(vget(mine, "worktree")));
    if here && mine["leader"] == to {
        return mine.get("leader_ws").filter(|v| !v.is_null()).map(vtext);
    }
    // Comment (decision): PM-133 (2026-12-23): two workers of one leader that share an interface had to relay every question through the leader; a running worker now reaches a running or paused sibling in its own worktree, where the sibling's footer reads it
    if here && to != me && truthy(w) && truthy(&mine["leader"]) && w["leader"] == mine["leader"] && live(w) {
        return w.get("worktree").filter(|v| !v.is_null()).map(vtext);
    }
    None
}

#[cfg(test)]
mod route_tests {
    use super::*;

    #[test]
    fn a_worker_reaches_its_leader_and_its_siblings_but_no_other_leaders_workers() {
        let r = json!({
            "a": {"leader": "lead", "state": "running", "worktree": "/w/a", "leader_ws": "/lead"},
            "b": {"leader": "lead", "state": "paused", "worktree": "/w/b", "leader_ws": "/lead"},
            "c": {"leader": "other", "state": "running", "worktree": "/w/c", "leader_ws": "/other"},
            "d": {"leader": "lead", "state": "closed", "worktree": "/w/d", "leader_ws": "/lead"}
        });
        assert_eq!(route_in(&r, "lead", "a", "/lead").as_deref(), Some("/w/a"), "leader to its worker");
        assert_eq!(route_in(&r, "a", "lead", "/w/a").as_deref(), Some("/lead"), "worker to its leader");
        assert_eq!(route_in(&r, "a", "b", "/w/a").as_deref(), Some("/w/b"), "worker to a sibling");
        assert_eq!(route_in(&r, "a", "c", "/w/a"), None, "another leader's worker");
        assert_eq!(route_in(&r, "a", "d", "/w/a"), None, "a closed sibling");
        assert_eq!(route_in(&r, "a", "b", "/elsewhere"), None, "only from the worker's own worktree");
        assert_eq!(route_in(&r, "b", "a", "/w/b"), None, "a paused worker sends nothing");
        assert_eq!(route_in(&r, "a", "a", "/w/a"), None);
    }
}

static RUN_PART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^run\s+\S+$").unwrap());
static ROLE_PART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)^(.+?)\s+as\s+([\w+-]+)(?:\s+on\s+(.+))?$").unwrap());
static NAME_BAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^A-Za-z0-9_.-]+").unwrap());

fn path_list(s: &str) -> Vec<String> {
    s.split(',').map(|x| x.trim()).filter(|x| !x.is_empty()).map(|x| x.replace('\\', "/").trim_start_matches('/').to_string()).collect()
}

fn approved_member_paths(member: &Value) -> Vec<String> {
    let ps = strs(vget(member, "paths"));
    if !ps.is_empty() { ps } else { strs(vget(member, "files")) }
}

/// Why `me` cannot grant `paths` to `name` directly from the owner's team approval, or None when it may.
// Comment (decision): owner 2026-12-30: a leader with no file rights cannot hold a worker's files to hand them over with @DELEGATE, so approved files go to the approved member directly from the approval — only the approved files, only for the approved name, and only while no other chat holds them
pub fn approved_grant_problem(
    reg: &Value,
    me: &str,
    name: &str,
    member: Option<&Value>,
    paths: &[String],
    holders: &[(String, Vec<String>)],
) -> Option<String> {
    let Some(m) = member else {
        return Some(format!("the user has not approved {name} with these files"));
    };
    let approved = approved_member_paths(m);
    if approved.is_empty() {
        return Some(format!("the user approved {name} with no files: propose the team again with its files first"));
    }
    let extra = crate::engine::r2::team::unapproved_files(&json!({"paths": approved}), paths);
    if !extra.is_empty() {
        return Some(format!("the user approved {name} without {}: propose the team again with {name}'s changed line, then open it once the user approved", extra.join(", ")));
    }
    let target = vget(reg, name);
    if truthy(vget(target, "brake")) {
        return Some(format!("session {name} is braked and cannot take work on"));
    }
    if let Some(why) = super::duty_claim_problem(name, target) {
        return Some(why);
    }
    let allowed = session_write_limit(target, Some(reg), Some(name));
    let out = outside_paths(paths, allowed.as_deref());
    if !out.is_empty() {
        let rlabel = session_roles(target, Some(reg), Some(name)).join("+");
        let a = allowed.unwrap_or_default();
        return Some(if a.is_empty() {
            format!("session {name} holds [{rlabel}], which holds no files: hand the work to a worker")
        } else {
            format!("session {} holds [{}], which claims only {}: hand {} to a worker", name, rlabel, a.join(", "), out.iter().take(4).cloned().collect::<Vec<_>>().join(", "))
        });
    }
    let mine_held = strs(vget(vget(vget(reg, me), "scope"), "paths"));
    for p in paths {
        if !mine_held.contains(p) {
            if let Some(w) = mine_held.iter().find(|e| scope_path_covers(p, e) || !scope_overlap(&[p.clone()], &[(*e).clone()]).is_empty()) {
                return Some(format!("/{p} is only part of your scope entry '{w}': narrow your scope with @SCOPE so it lists /{p} on its own, then split it"));
            }
        }
    }
    let probe = [json!({"name": name, "mode": "new", "paths": paths})];
    let clashes = crate::engine::r2::team::held_conflicts(me, &probe, holders);
    if !clashes.is_empty() {
        return Some(format!("another session holds approved files ({}): release or reclaim them first", clashes.join("; ")));
    }
    None
}

/// Apply the registry mutation that assigns `paths` to `name` directly from the owner's team approval (removing any of them `me` happened to hold).
fn apply_approved_grant(reg: &mut Value, me: &str, name: &str, aim: &str, paths: &[String], pending: &[String]) {
    let mine = { let s = vget(vget(reg, me), "scope"); if truthy(s) { s.clone() } else { json!({}) } };
    let held = strs(vget(&mine, "paths"));
    let from_me: Vec<String> = paths.iter().filter(|p| held.contains(p)).cloned().collect();
    if !from_me.is_empty() && reg.get(me).is_some_and(Value::is_object) {
        let left: Vec<String> = held.iter().filter(|e| !from_me.contains(e)).cloned().collect();
        reg[me]["scope"] = if left.is_empty() { Value::Null } else { let mut m = mine; m["paths"] = json!(left); m };
        let inh: Vec<Value> = vget(&reg[me], "inherited").as_array().cloned().unwrap_or_default().into_iter()
            .map(|d| if d.is_object() { let mut d2 = d.clone(); d2["paths"] = json!(strs(vget(&d, "paths")).into_iter().filter(|p| !from_me.contains(p)).collect::<Vec<_>>()); d2 } else { d })
            .collect();
        reg[me]["inherited"] = json!(inh);
        if !pending.is_empty() {
            let mut s: std::collections::BTreeSet<String> = strs(vget(&reg[me], "handed_over")).into_iter().collect();
            s.extend(pending.iter().cloned());
            reg[me]["handed_over"] = json!(s.into_iter().collect::<Vec<_>>());
        }
    }
    let mut theirs = { let t = vget(&reg[name], "scope"); if truthy(t) { t.clone() } else { json!({"aim": format!("approved via {}: {}", me, cprefix(aim, 60)), "paths": []}) } };
    let orig = strs(vget(&theirs, "paths"));
    let mut tp = orig.clone();
    tp.extend(paths.iter().filter(|p| !orig.contains(p)).cloned());
    theirs["paths"] = json!(tp);
    reg[name]["scope"] = theirs;
    let cur = CURRENT_SCRIPT.lock().unwrap().clone();
    let nowv = json!({"paths": paths, "task": aim, "script": cur, "time": now(), "approved": true});
    let mut a = nowv.clone();
    a["from"] = json!(me);
    if !reg[name].get("inherited").is_some_and(Value::is_array) {
        reg[name]["inherited"] = json!([]);
    }
    reg[name]["inherited"].as_array_mut().unwrap().push(a);
    if reg.get(me).is_some_and(Value::is_object) {
        let mut b = nowv;
        b["to"] = json!(name);
        if !reg[me].get("delegated").is_some_and(Value::is_array) {
            reg[me]["delegated"] = json!([]);
        }
        reg[me]["delegated"].as_array_mut().unwrap().push(b);
    }
}

/// Assign `paths` to `name` directly from the owner's team approval, logging the event and printing confirmation.
fn grant_approved_files(reg: &mut Value, me: &str, name: &str, aim: &str, paths: &[String]) {
    let held = strs(vget(vget(vget(reg, me), "scope"), "paths"));
    let from_me: Vec<String> = paths.iter().filter(|p| held.contains(p)).cloned().collect();
    let pending: Vec<String> = if from_me.is_empty() {
        Vec::new()
    } else {
        own_uncommitted(me).into_iter().filter(|r| from_me.iter().any(|p| path_in(r, p))).collect()
    };
    apply_approved_grant(reg, me, name, aim, paths, &pending);
    let slashed: String = paths.iter().map(|p| format!("/{p}")).collect::<Vec<_>>().join(", ");
    log_event(json!({"session": me, "kind": "delegation", "to": name, "paths": paths, "text": format!("granted {} from the user's team approval to do: {}. They are in your scope now{}; when done, @RETURN {} | <what was done>", slashed, aim, if pending.is_empty() { "" } else { " (with the uncommitted work in them)" }, me)}));
    println!("  [APPROVED SCOPE] {} -> {}: {} (from the user's team approval)", slashed, name, aim);
}

/// @SPLIT <name> | <aim> | <paths, or nothing> | <brief>: set up a session no chat holds yet (UNCLAIMED). Call inside state_lock.
pub fn create_session(reg: &mut Value, me: &str, kind: &str, arg: &str) {
    let mut parts: Vec<String> = arg.split('|').map(|x| x.trim().to_string()).collect();
    let behind_ok = take_behind_ok(&mut parts);
    // Comment (decision): '| run <host>' as the last part opens the session as a swarm worker that host runs (decision 8 of docs/plan.md); it is taken off before the brief is joined, so it never reaches the worker's brief
    let (mut run_host, mut run_model): (Option<String>, Option<String>) = (None, None);
    if parts.len() > 4 && RUN_PART.is_match(parts.last().unwrap()) {
        let (h, m) = swarm_host_model(parts.pop().unwrap().split_whitespace().nth(1).unwrap_or(""));
        (run_host, run_model) = (Some(h), m);
    }
    // Comment (decision): a closed worker comes back only by the word reopen, never by 'run' on its old name, so a leader that means the old chat can never open an empty one unnoticed (owner's team review, 2026-12-22)
    let reopen = run_host.is_none() && parts.len() > 4 && parts.last().is_some_and(|p| p.eq_ignore_ascii_case("reopen"));
    if reopen {
        parts.pop();
        let roster = obj(load_json(Path::new(&swarm_path()), json!({})));
        run_host = Some(vtext(vget(vget(&roster, &parts[0]), "host"))).filter(|h| !h.is_empty()).or(Some("claude-code".into()));
    }
    // Comment (decision): owner 2026-12-12: a split may give the new session its role, '<name> as <role>', so the chat that claims it starts as that role; changing it later is the user's
    let (mut role, mut role_set, mut worker_limit, mut territory, mut raw_role, mut lens_info, mut watch_only, mut adv_domain): (Option<String>, Value, Option<Vec<String>>, Vec<String>, Option<String>, Option<(String, String, String, String)>, bool, String) = (None, Value::Null, None, vec![], None, None, false, String::new());
    if let Some(m) = parts.first().and_then(|p| ROLE_PART.captures(p)).map(|c| (c[1].to_string(), c[2].to_lowercase(), c.get(3).map(|x| x.as_str().to_string()))) {
        parts[0] = m.0;
        territory = path_list(&m.2.unwrap_or_default());
        (role, role_set, worker_limit, lens_info) = parse_role_spec(&m.1, None);
        (watch_only, adv_domain) = role_spec_flags(&m.1);
        raw_role = Some(m.1);
    }
    let name = crate::engine::r2::names::clean_session_name(parts.first().map(|s| s.as_str()).unwrap_or(""));
    let need = 4;
    let form = "@SPLIT <name> [as <role>] | <aim> | <paths, or nothing for a session with no files> | <brief>";
    if parts.len() < need || name.is_empty() || parts[1].is_empty() || parts[3..].join(" | ").trim().is_empty() {
        println!("  [SESSION REFUSED] the form is {form}");
        return;
    }
    let returning = vget(reg, &name).clone();
    let returns = run_host.is_some() && name != me && crate::engine::r2::carry::returning_worker(&returning, me);
    if (reg.get(&name).is_some() && !returns) || name == me {
        println!("  [SESSION REFUSED] a session named {name} already exists; pick another name");
        return;
    }
    let (aim, brief) = (parts[1].clone(), parts[need - 1..].join(" | "));
    let paths = path_list(&parts[2]);
    let approved = run_host.as_ref().and_then(|_| crate::engine::r2::team::approved_member(me, &name));
    // Comment (decision): PM-343 (8): an approved team member takes the role the owner approved for it, also when the split opens no worker; a different 'as <role>' is refused, since the owner approved that one
    let member = approved.clone().or_else(|| crate::engine::r2::team::approved_member(me, &name));
    let member_role = member.as_ref().map(|m| vtext(vget(m, "role"))).unwrap_or_default();
    if let Some(r) = raw_role.as_ref().filter(|r| !member_role.is_empty() && !r.eq_ignore_ascii_case(&member_role)) {
        println!("  [SESSION REFUSED] {name} is a member of the approved team as {member_role}, so it opens as {member_role}, not as {r}: send '@SPLIT {name} | <aim> | <paths> | <brief>' with no 'as', or ask the owner to change the team. Nothing changed.");
        return;
    }
    let mut known = approved.as_ref().map(|m| strs(vget(m, "prefetch"))).unwrap_or_default();
    if returns {
        known.extend(strs(vget(&returning, "prefetch")).into_iter().filter(|l| !known.contains(l)).collect::<Vec<_>>());
    }
    super::prefetch::prefetch_approved(&name, &known);
    // Comment (decision): the user had to ask whether two workers were prefetched, and they were not (2026-12-22): a worker starts at once, so a reminder after it opened would come too late, and the block is asked for before anything is made
    if run_host.is_some() && !paths.is_empty() && !super::prefetch::prefetch_given(&name) {
        println!("  [WORKER REFUSED] {name} was not opened: it takes files but no reads. Add '@PREFETCH {name}', the @PROBE/@GREP/@XREF lines you already know it needs, and '@END_PREFETCH' to this script (an empty block when there are none). Nothing changed.");
        return;
    }
    if let Some(raw) = &raw_role {
        let roles: serde_json::Map<String, Value> = l1_roles(None).into_iter().map(|(n, lim, b)| (n, json!([lim, b]))).collect();
        let mut cand = json!({"scope": {"paths": paths}, "territory": territory, "role": role, "roles": role_set, "advisor_watch": watch_only, "advisor_domain": adv_domain});
        if let Some(l) = &worker_limit {
            cand["worker_limit"] = json!(l);
        }
        let problem = match &role {
            None => Some(format!("no role named {raw} (roles: {})", roles.keys().cloned().collect::<Vec<_>>().join(", "))),
            Some(r) => role_grant_problem(reg, me, r, false, &role_set).or_else(|| role_problem(reg, &name, &cand, r, &Value::Object(roles.clone()), &role_set, worker_limit.as_deref(), watch_only, &adv_domain)),
        };
        if let Some(p) = problem {
            println!("  [SESSION REFUSED] {name} was not created: {p}");
            return;
        }
    }
    let mut wt: Option<Value> = None;
    if let Some(h) = &run_host {
        if let Some(l) = wake_held(&name, if reopen { "not reopened, nothing changed" } else { "not opened, nothing changed" }, behind_ok) {
            println!("{l}");
            return;
        }
        let problem = swarm_gate(reg, me, &name, h, &paths).or_else(|| run_model.as_deref().and_then(|m| swarm_model_problem(h, m)));
        let made = if problem.is_none() { Some(if reopen { swarm_reopen(me, &name) } else { swarm_worktree(me, &name) }) } else { None };
        match (problem, made) {
            (Some(p), _) | (None, Some(Err(p))) => {
                println!("  [WORKER REFUSED] {name} was not opened: {p}. Nothing changed.");
                return;
            }
            (None, Some(Ok(v))) => wt = Some(v),
            _ => {}
        }
    }
    let cur = CURRENT_SCRIPT.lock().unwrap().clone();
    reg[&name] = json!({"aim": aim, "unclaimed": true, "brief": brief, "created_by": me, "last_active": now(), "last_script": cur, "split_untold": cur});
    if let Some(m) = &member {
        crate::engine::r2::team::member_facts(m, &mut reg[&name]);
    }
    if returns {
        crate::engine::r2::carry::restore_worker(&returning, &mut reg[&name]);
    }
    if let Some(r) = &role {
        let rec = &mut reg[&name];
        rec["role"] = json!(r);
        rec["roles"] = role_set.clone();
        if !territory.is_empty() {
            rec["territory"] = json!(territory);
        }
        if let Some(l) = &worker_limit {
            rec["worker_limit"] = json!(l);
        }
        if watch_only {
            rec["advisor_watch"] = json!(true);
        }
        if !adv_domain.is_empty() {
            rec["advisor_domain"] = json!(adv_domain);
        }
        if let Some(l) = &lens_info {
            rec["lens"] = json!(l.0);
        }
    }
    if let Some(l) = lens_info.as_ref().filter(|_| !truthy(vget(&reg[&name], "job"))) {
        reg[&name]["job"] = json!(l.0);
    }
    // Comment (decision): PM-285/PM-291: a session opened with no role would start held by the role gate; it gets its role from '<name> as <role>' or from the approved team member's role word, as it is, and is refused here otherwise
    if super::duty::gate_job(&reg[&name]).is_empty() {
        reg.as_object_mut().unwrap().remove(&name);
        if returns {
            reg[&name] = returning;
        }
        if let Some(w) = wt.as_ref().filter(|_| !reopen) {
            swarm_worktree_remove(w);
        }
        println!("  [SESSION REFUSED] {name} was not created: a new session needs its role, so give it one with '@SPLIT {name} as <role> | <aim> | <paths> | <brief>' (a role of @ROLE list, or of the approved team). Nothing changed.");
        return;
    }
    if !paths.is_empty() {
        let mine_held = strs(vget(vget(vget(reg, me), "scope"), "paths"));
        let me_holds_all = paths.iter().all(|p| mine_held.contains(p));
        if me_holds_all {
            hand_over_work(reg, me, &format!("{name} | {} | {aim}", paths.join(", ")));
        } else if member.is_some() {
            let cl = crate::engine::r2::team::claims();
            let passed: std::collections::BTreeSet<&str> = cl.passed.iter().map(|(s, _, _)| s.as_str()).collect();
            let mut holders = cl.counting;
            if let Some(o) = reg.as_object() {
                for (s, r) in o {
                    if s != me && s != &name && !passed.contains(s.as_str()) {
                        let ps = strs(vget(vget(r, "scope"), "paths"));
                        if !ps.is_empty() {
                            holders.push((s.clone(), ps));
                        }
                    }
                }
            }
            match approved_grant_problem(reg, me, &name, member.as_ref(), &paths, &holders) {
                Some(why) => println!("  [DELEGATE REFUSED] {why}"),
                None => grant_approved_files(reg, me, &name, &aim, &paths),
            }
        } else {
            hand_over_work(reg, me, &format!("{name} | {} | {aim}", paths.join(", ")));
        }
        if !truthy(vget(&reg[&name], "inherited")) {
            reg.as_object_mut().unwrap().remove(&name);
            if returns {
                reg[&name] = returning;
            }
            if let Some(w) = wt.as_ref().filter(|_| !reopen) {
                swarm_worktree_remove(w);
            }
            println!("  [SPLIT REFUSED] {name} was not created, since the files could not move (see the line above)");
            return;
        }
        // Comment (decision): only the waits on the moved files follow the split; waits that belong to the tasks this chat keeps stay here
        if let Some(mine) = reg.get_mut(me).filter(|m| m.is_object()) {
            let waits = vget(mine, "waiting").as_array().cloned().unwrap_or_default();
            let (moving, keep): (Vec<Value>, Vec<Value>) = waits.into_iter().partition(|w| {
                let wp = vtext(vget(w, "path"));
                paths.iter().any(|p| path_in(&wp, p) || path_in(p, &wp))
            });
            if !moving.is_empty() {
                mine["waiting"] = json!(keep);
                reg[&name]["waiting"] = json!(moving);
            }
        }
    } else {
        // Comment (decision): a split that hands over no files still hands over its part, so this chat is told "don't do" for it too (docs/specs/duty-split.md)
        let d = json!({"to": name, "paths": [], "task": aim, "time": crate::engine::common::now()});
        match reg[me]["delegated"].as_array_mut() {
            Some(a) => a.push(d),
            None => reg[me]["delegated"] = json!([d]),
        }
    }
    super::prefetch::prefetch_store(&name, &mut reg[&name]);
    let facts = handoff_facts(&reg[&name], me, &paths);
    reg[&name]["handoff"] = facts;
    reg[&name]["owner"] = json!(session_owner_id());
    reg[&name]["last_machine"] = json!(session_machine_id());
    if let Some(w) = &wt {
        if returns {
            crate::engine::r2::sessions::remove_portable_session(&name);
        }
        swarm_launch(reg, me, &name, &aim, &brief, run_host.as_deref().unwrap_or(""), run_model.as_deref(), w);
        return;
    }
    write_portable_session(&name, &reg[&name], "unclaimed", _session_dirty_count(&paths) as i64);
    // Comment (decision): the user pasted a split's output into a new chat that had no handshake (2026-12-08), and that chat, knowing no script form, sent a bare two-line script; the split now carries the new chat's first script, wrapped for this machine's shell (unindented, so its closing line still ends it), whose @HANDSHAKE prints the card and the rules, so that output alone starts the chat; it speaks to each of the two chats it is pasted into by role, since a bare 'this chat' read in the new chat named the wrong one (user, 2026-12-08)
    NEW_UNCLAIMED.lock().unwrap().push(json!(name));
    let with = if paths.is_empty() { String::new() } else { format!(" with {}", paths.iter().map(|p| format!("/{p}")).collect::<Vec<_>>().join(", ")) };
    println!("  [SESSION CREATED] {name} (UNCLAIMED): {aim}{with}. The user pastes this output into two chats, and each does only its own part:");
    let state = load_json(Path::new(&g(&STATE_PATH)), json!({}));
    println!("{}", first_script_card(&name, &aim, "@SPLIT", &machine_shell(vget(&state, "shell").as_str()), &abspath(".")));
    if let Some(vtip) = verdict_handover_tip(me, &name, &load_json(Path::new(&join(&[&g(&HARNESS_DIR), "verdicts.json"])), json!({}))) {
        println!("{vtip}");
    }
    // Comment (decision): a split only warns, since this chat goes on and can still send what is missing; a split with no files is a fresh task whose brief may be just the aim
    let gaps = if paths.is_empty() { vec![] } else { brief_gaps(&brief) };
    if !gaps.is_empty() {
        println!("  [BRIEF THIN] the brief names no {}; the new chat sees nothing else: send @MESSAGE {name} | Decisions: ... Left: ... | wait none", gaps.join(" and no "));
    }
    let _ = kind;
}

/// The sessions split off from `me` in an earlier script than `cur` that it was not told of yet.
fn untold_splits(reg: &Value, me: &str, cur: &Value) -> Vec<String> {
    let all = reg.as_object().into_iter().flatten();
    all.filter(|(n, r)| *n != me && vtext(vget(r, "created_by")) == me && r.get("split_untold").is_some_and(|s| s != cur)).map(|(n, _)| n.clone()).collect()
}

/// The announcement of one session split off from `me`, with the notes of `me` that it can not see.
fn split_line(me: &str, name: &str, rec: &Value, notes: &[Value]) -> String {
    use crate::engine::r4::notes::note_for;
    const SHOWN: usize = 12;
    let state = if truthy(vget(rec, "unclaimed")) { "UNCLAIMED, waiting for its chat" } else { "taken by its chat" };
    let lacks: Vec<&Value> = notes.iter().filter(|n| note_for(n, Some(me)) && !note_for(n, Some(name))).collect();
    let mut say = format!("SPLIT OFF (told once): {name} was split from this session ({state}) | its aim: {}", vtext(vget(rec, "aim")));
    if lacks.is_empty() {
        say += " | it sees every note this chat sees";
    } else {
        let one = |n: &&Value| {
            let text = vtext(vget(n, "text"));
            let head: String = text.split(" || ").next().unwrap_or("").chars().take(110).collect();
            // Comment (constraint): a pin replaces the note's whole audience, so a note others see is pinned to them and the new session; an own to-do has one holder, so it moves
            let to = if truthy(vget(n, "own")) { name.to_string() } else { strs(vget(n, "for")).into_iter().chain([name.to_string()]).collect::<Vec<_>>().join(", ") };
            format!("{head} -> '@NOTE_PIN {} {to}'", vtext(vget(n, "id")))
        };
        let mut items: Vec<String> = lacks.iter().take(SHOWN).map(one).collect();
        if lacks.len() > SHOWN {
            items.push(format!("and {}", lacks[SHOWN..].iter().map(|n| vtext(vget(n, "id"))).collect::<Vec<_>>().join(", ")));
        }
        say += &format!(" | NOTES IT DOES NOT SEE: {} | send the line of each note its work needs, without asking the user (your own to-do moves there with it)", items.join("; "));
    }
    say + &format!(" | then send what only this conversation holds and its work needs (the user's decisions in their words, findings, open questions) with '@MESSAGE {name} | ... | wait none', and tell the user in one line what you handed over")
}

/// The announcements of the sessions split off from `me` since its last output, each given once.
// Comment (decision): owner 2026-12-28: "Annouce to the original session that the new session is splitted on its next output"; a chat had split off mcp-catalog-vi with a short brief, and only the user's question "Did you hand it over essential notes?" made it pin the note that held the work
pub fn split_announce(me: &str) -> Vec<String> {
    let path = crate::engine::r2::sessions::sessions_path();
    let cur = CURRENT_SCRIPT.lock().map(|c| json!(*c)).unwrap_or(Value::Null);
    if me.is_empty() || untold_splits(&load_json(Path::new(&path), json!({})), me, &cur).is_empty() {
        return Vec::new();
    }
    let Ok(_lock) = crate::engine::state_lock("split_told") else { return Vec::new() };
    let mut reg = load_json(Path::new(&path), json!({}));
    let names = untold_splits(&reg, me, &cur);
    let notes = crate::engine::r4::notes_store::load_workspace_notes(None).map(|n| n.0).unwrap_or_default();
    let lines = names.iter().map(|n| split_line(me, n, &reg[n.as_str()], &notes)).collect();
    for n in &names {
        if let Some(r) = reg[n.as_str()].as_object_mut() {
            r.remove("split_untold");
        }
    }
    if save_json(Path::new(&path), &reg).is_err() {
        return Vec::new();
    }
    lines
}

#[cfg(test)]
mod announce_tests {
    use super::*;

    #[test]
    fn a_split_is_announced_in_a_later_script_with_the_notes_the_new_session_lacks() {
        let reg = json!({"lead": {}, "kid": {"created_by": "lead", "split_untold": 7, "unclaimed": true, "aim": "the catalog"}, "old": {"created_by": "lead"}, "other": {"created_by": "x", "split_untold": 7}});
        assert!(untold_splits(&reg, "lead", &json!(7)).is_empty(), "not in the split's own output");
        assert_eq!(untold_splits(&reg, "lead", &json!(8)), ["kid"]);
        let notes = [
            json!({"id": "N001", "text": "for all", "for": null, "own": false}),
            json!({"id": "N042", "text": "Todo: the catalog || long detail", "for": ["lead"], "own": true}),
            json!({"id": "N041", "text": "how it is built", "for": ["lead", "qa"], "own": false}),
            json!({"id": "N050", "text": "not the lead's", "for": ["qa"], "own": true}),
        ];
        let say = split_line("lead", "kid", &reg["kid"], &notes);
        assert!(say.contains("Todo: the catalog -> '@NOTE_PIN N042 kid'") && !say.contains("long detail"), "{say}");
        assert!(say.contains("'@NOTE_PIN N041 lead, qa, kid'"), "those who saw it still do: {say}");
        assert!(!say.contains("N001") && !say.contains("N050"), "{say}");
        assert!(split_line("lead", "kid", &reg["kid"], &notes[..1]).contains("it sees every note this chat sees"));
    }
}

/// How a split's first script invokes the installed `llm_harness` program for `shell` (never `python` with archived `harness.py`).
// Comment (decision): owner 2026-12-29 (backlog): harness.py is archived, so @SPLIT's first script calls the installed llm_harness program with --engine; literal single-quoted path matches hooks.rs's strict runner check on both PowerShell and POSIX shells
fn split_program_call(shell: &str) -> String {
    let sh = shell.trim().to_lowercase();
    let is_ps = matches!(sh.as_str(), "powershell" | "pwsh");
    let is_bare = sh == "bare";
    let bin_name = if is_ps || sh == "cmd" || (is_bare && cfg!(windows)) { "llm_harness.exe" } else { "llm_harness" };
    let harness = crate::engine::r2::delegate::installed_harness();
    let dir = Path::new(&harness).parent().map(Path::to_path_buf).unwrap_or_default();
    let exe = dir.join("bin").join(bin_name).to_string_lossy().into_owned();
    if is_ps || is_bare {
        format!("& '{}' --engine", if is_ps { exe.replace('/', "\\") } else { exe })
    } else {
        format!("'{}' --engine", exe)
    }
}

/// The first script a @SPLIT or @HANDSHAKE card prints for a new chat, calling the installed `llm_harness` program.
fn split_first_script(shell: &str, session: &str, aim: &str, workspace: &str) -> String {
    let sh = if shell.trim().is_empty() {
        if cfg!(windows) { "powershell".to_string() } else { "bash".to_string() }
    } else {
        shell.trim().to_lowercase()
    };
    let body = [
        format!("@SCRIPT [P: take session {session}]"),
        format!("@SESSION {session} | {aim}"),
        format!("@WORKSPACE {workspace}"),
        "@HANDSHAKE".to_string(),
    ];
    let call = split_program_call(&sh);
    if sh == "bare" {
        let mut lines = vec!["@'".to_string()];
        lines.extend(body);
        lines.push(format!("'@ | {call}"));
        return lines.join("\n");
    }
    if matches!(sh.as_str(), "powershell" | "pwsh") {
        let mut lines = vec!["$OutputEncoding = [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); @'".to_string()];
        lines.extend(body);
        lines.push(format!("'@ | {call}"));
        return lines.join("\n");
    }
    let mut lines = vec![format!("{call} << 'HARNESS_EOF'")];
    lines.extend(body);
    lines.push("HARNESS_EOF".to_string());
    lines.join("\n")
}

/// What the user pastes into a new chat that takes session name: which of the two chats does what, and the first script for this shell.
pub fn first_script_card(name: &str, aim: &str, sent: &str, shell: &str, workspace: &str) -> String {
    [
        format!("  -> IF YOU ARE THE CHAT THAT SENT THE {sent}: go on with your own session and never send the script below"),
        format!("  -> IF YOU ARE A NEW CHAT reading this pasted output (no harness rules in your context yet): you take session {name}; send exactly the first script below and nothing else; it prints the syntax card, the workflow and rules and the brief, so you need no separate handshake"),
        format!("  --- FIRST SCRIPT FOR THE NEW CHAT (session {name}) ---"),
        split_first_script(shell, name, aim, workspace),
        "  --- END OF FIRST SCRIPT ---".to_string(),
    ]
    .join("\n")
}

/// @HANDSHAKE <session>: the first script of a session no chat has claimed yet, printed again with the reads kept for it; a claimed session is refused, naming the chat that holds it.
pub fn handshake_card(reg: &Value, name: &str, shell: &str, workspace: &str) -> String {
    // Comment (decision): PM-223 (2026-12-23): a split's output scrolls away or is lost, and the only way back to its first script was a new split; the card is rebuilt from the record, so it needs nothing the split printed
    let rec = vget(reg, name);
    if !rec.is_object() {
        return format!("\n  [HANDSHAKE REFUSED] no session named {name} in this workspace (@SESSIONS lists them); nothing was printed");
    }
    if !truthy(vget(rec, "unclaimed")) {
        let (link, host, sid) = (vtext(vget(rec, "link")), vtext(vget(rec, "host")), vtext(vget(rec, "host_session_id")));
        let by = if !link.is_empty() {
            format!("the chat at {link}")
        } else if !sid.is_empty() {
            format!("{} session {sid}", if host.is_empty() { "agent" } else { &host })
        } else {
            format!("the chat that sent {}", vget_or(rec, "last_script", "?"))
        };
        return format!("\n  [HANDSHAKE REFUSED] {name} is claimed, held by {by}: its first script was spent when that chat took it, so it is not printed again; a new chat goes on with that work by @TAKEOVER {name}");
    }
    let aim = vtext(vget(rec, "aim"));
    let kept = super::prefetch::read_only(vget(rec, "prefetch").as_array().into_iter().flatten().filter_map(Value::as_str));
    let reads = if kept.is_empty() { "  (no reads are kept for it)".to_string() } else { format!("  [PREFETCH] {name}: {} read(s) kept for it run with this first script: {}", kept.len(), kept.join("; ")) };
    format!("\n=== HANDSHAKE AGAIN: {name} (UNCLAIMED): {aim} ===\n  The user pastes this output into the new chat that takes {name}:\n{}\n{reads}", first_script_card(name, &aim, "@HANDSHAKE", shell, workspace))
}

/// Return a handover tip on `@SPLIT` when the parent session has no `@VERDICT` recorded yet,
/// so split children inherit verified module conclusions instead of re-reading from scratch.
pub(crate) fn verdict_handover_tip(parent: &str, child: &str, verdicts: &Value) -> Option<String> {
    let has_verdict = verdicts
        .as_object()
        .map_or(false, |m| m.values().any(|rec| vtext(vget(rec, "session")) == parent));
    if has_verdict || parent.is_empty() {
        return None;
    }
    Some(format!(
        "  -> [VERDICT TIP] session '{parent}' has no @VERDICT stamped yet: stamp verified modules with '@VERDICT /<path> | <verdict> | <note>' so '{child}' inherits your conclusions instead of re-reading."
    ))
}

#[cfg(test)]
mod handshake_tests {
    use super::*;

    #[test]
    fn verdict_handover_tip_prompts_only_when_parent_has_no_verdicts() {
        let empty = json!({});
        let tip = verdict_handover_tip("mcp-gateway", "layered-content-finish", &empty).expect("should tip when empty");
        assert!(tip.contains("@VERDICT") && tip.contains("layered-content-finish"), "{tip}");
        let stamped = json!({"/a.go": {"session": "mcp-gateway", "verdict": "verified"}});
        assert!(verdict_handover_tip("mcp-gateway", "layered-content-finish", &stamped).is_none());
    }

    #[test]
    fn an_unclaimed_sessions_first_script_prints_again_and_a_claimed_one_names_its_holder() {
        let reg = json!({"w1": {"unclaimed": true, "aim": "fix it", "prefetch": ["@PROBE /a.rs | TOC", "@RUN rm x"]}, "w2": {"aim": "b", "host": "claude-code", "host_session_id": "abc"}, "w3": {"unclaimed": true, "aim": "c"}});
        let card = handshake_card(&reg, "w1", "bare", "/p");
        assert!(card.contains("@SESSION w1 | fix it") && card.contains("@WORKSPACE /p\n@HANDSHAKE\n") && card.contains("SENT THE @HANDSHAKE"), "{card}");
        assert!(card.contains("1 read(s) kept for it run with this first script: @PROBE /a.rs | TOC") && !card.contains("@RUN rm x"), "{card}");
        assert!(handshake_card(&reg, "w3", "bare", "/p").contains("no reads are kept"));
        let held = handshake_card(&reg, "w2", "bare", "/p");
        assert!(held.contains("[HANDSHAKE REFUSED] w2 is claimed, held by claude-code session abc") && !held.contains("FIRST SCRIPT"), "{held}");
        assert!(handshake_card(&reg, "nope", "bare", "/p").contains("no session named nope"));
        let named = crate::engine::r1::payload::parse_payload("@HANDSHAKE w1\n@HANDSHAKE w2");
        let bare = crate::engine::r1::payload::parse_payload("@HANDSHAKE");
        assert_eq!((named.get("handshake_of"), named.get("handshake")), (Some(&json!(["w1", "w2"])), None));
        assert_eq!((bare.get("handshake_of"), bare.get("handshake")), (None, Some(&json!(true))));
    }

    #[test]
    fn split_first_script_calls_installed_llm_harness_not_python_harness_py() {
        for sh in ["powershell", "pwsh", "bash", "zsh", "bare"] {
            let card = first_script_card("qa-1", "check safety", "@SPLIT", sh, "/p/wt");
            assert!(card.contains("llm_harness") && card.contains("--engine"), "{sh}: {card}");
            assert!(!card.contains("harness.py") && !card.contains("python"), "{sh}: {card}");
            if matches!(sh, "powershell" | "pwsh") {
                assert!(card.contains("llm_harness.exe' --engine") && card.contains("'@ | & '"), "{sh}: {card}");
            } else if sh != "bare" {
                assert!(card.contains("llm_harness' --engine << 'HARNESS_EOF'"), "{sh}: {card}");
            }
        }
    }
}

/// What the harness itself can see at a handoff (@UNCLAIM, @SPLIT): the branch and commit, uncommitted files in the handed-over paths, the waits and the last check.
pub fn handoff_facts(rec: &Value, src: &str, paths: &[String]) -> Value {
    let mut facts: Vec<String> = vec![];
    let mut out = json!({"by": src});
    let (rc, branch, _) = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]);
    if rc == 0 {
        out["branch"] = json!(branch);
        out["head"] = json!(run_git(&["rev-parse", "HEAD"]).1);
        facts.push(format!("branch {branch} at {}", run_git(&["log", "-1", "--format=%h %s"]).1));
        let st = run_git(&["status", "--porcelain", "--untracked-files=all"]).1;
        let dirty: Vec<String> = st
            .split('\n')
            .filter(|l| l.chars().count() > 3)
            .map(|l| l.chars().skip(3).collect::<String>().split(" -> ").last().unwrap_or("").trim_matches('"').to_string())
            .filter(|p| !crate::storage::in_memory_dir(p) && (paths.is_empty() || paths.iter().any(|x| p == x || p.starts_with(&format!("{}/", x.trim_end_matches('/'))) || scope_path_covers(p, x))))
            .collect();
        let more = if dirty.len() > 10 { format!(" and {} more", dirty.len() - 10) } else { String::new() };
        facts.push(format!("uncommitted{}: {}", if paths.is_empty() { "" } else { " in its paths" }, if dirty.is_empty() { "none".to_string() } else { dirty[..dirty.len().min(10)].join(", ") + &more }));
    }
    facts.push(format!("paths: {}", if paths.is_empty() { "none".to_string() } else { paths.join(", ") }));
    let waits: Vec<String> = vget(rec, "waiting").as_array().map(|a| a.iter().map(|w| format!("{} held by {}", py_str(&w["path"]), py_str(&w["owner"]))).collect()).unwrap_or_default();
    facts.push(format!("waiting on: {}", if waits.is_empty() { "nothing".to_string() } else { waits[..waits.len().min(6)].join(", ") }));
    let ev = evidence_text(&check_evidence(src)).trim().to_string();
    let shown = if ev.starts_with('[') { let c: Vec<char> = ev.chars().collect(); c[1..c.len().saturating_sub(1).max(1)].iter().collect() } else if ev.is_empty() { "none".to_string() } else { ev };
    facts.push(format!("last check by {src}: {shown}"));
    out["text"] = json!(facts.join(" | "));
    out
}

/// A session that ends with delegated work still in hand gives it back unfinished: the delegating chats are told, and the files are free. Call inside state_lock.
pub fn release_unfinished(reg: &mut Value, me: &str) {
    let inherited = vget(vget(reg, me), "inherited").as_array().cloned().unwrap_or_default();
    for i in inherited {
        let src = vtext(vget(&i, "from"));
        if let Some(s) = reg.get_mut(&src).filter(|s| s.is_object()) {
            let kept: Vec<Value> = vget(s, "delegated").as_array().cloned().unwrap_or_default().into_iter().filter(|d| d["to"] != me).collect();
            s["delegated"] = json!(kept);
            let ps = strs(&i["paths"]);
            log_event(json!({"session": me, "kind": "delegation dropped", "to": src, "paths": i["paths"], "text": format!("ended without finishing {} ({}); the files are free, claim them again with @SCOPE to continue", ps.iter().map(|p| format!("/{p}")).collect::<Vec<_>>().join(", "), py_str(&i["task"]))}));
        }
    }
}

#[cfg(test)]
mod held_tests {
    use super::*;

    fn v(s: &str) -> Vec<String> {
        s.split('|').map(|x| x.trim().to_string()).collect()
    }

    #[test]
    fn behind_ok_comes_off_in_any_place_and_the_last_part_stays_last() {
        let mut p = v("w1 | resume | behind ok");
        assert!(take_behind_ok(&mut p));
        assert_eq!(p, v("w1 | resume"));
        let mut p = v("w1 | hello | Behind OK | wait none");
        assert!(take_behind_ok(&mut p));
        assert_eq!(p, v("w1 | hello | wait none"));
        let mut p = v("w | aim | | brief | run claude-code | behind ok");
        assert!(take_behind_ok(&mut p));
        assert!(RUN_PART.is_match(p.last().unwrap()));
        let mut p = v("w1 | we are behind ok then");
        assert!(!take_behind_ok(&mut p));
        assert_eq!(p, v("w1 | we are behind ok then"));
    }

    #[test]
    fn a_worker_whose_run_is_already_going_counts_as_woken() {
        assert_eq!(wake_before("running", true), Some(true), "a second wake in one run finds the first one's process: no 'could not be resumed'");
        assert_eq!(wake_before("running", false), None, "an ended run is started");
        assert_eq!(wake_before("closed", true), Some(false));
        assert_eq!(wake_before("paused", false), Some(false));
    }

    #[test]
    fn a_wake_is_held_while_the_folder_lacks_commits_and_not_once_pulled() {
        let _s = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        use crate::engine::r1::footer_git::{upstream_forget, upstream_seen_set};
        upstream_seen_set(Some(json!({"up": "origin/main", "behind": 3})));
        let l = wake_held("w1", "not resumed, it stays paused", false).expect("held");
        assert!(l.starts_with("  [WORKER HELD] w1: not resumed, it stays paused: origin/main has 3 commit(s) this folder lacks"), "{l}");
        assert!(l.contains("send @GIT_PULL in a script of its own first") && l.contains("add ' | behind ok' to this line"), "{l}");
        assert_eq!(wake_held("w1", "x", true), None, "behind ok lets it through");
        upstream_seen_set(None);
        assert_eq!(wake_held("w1", "x", false), None, "nothing is held once pulled");
        upstream_forget();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_form() {
        let mut reg = json!({"me": {}});
        push_capture();
        create_session(&mut reg, "me", "split", "x | aim");
        create_session(&mut reg, "me", "split", "me | aim | | brief");
        let out = pop_capture();
        assert!(out.contains("[SESSION REFUSED] the form is @SPLIT <name> [as <role>]"));
        assert!(out.contains("a session named me already exists"));
        let c = ROLE_PART.captures("w1 as qa on src, docs").unwrap();
        assert_eq!((&c[1], &c[2], &c[3]), ("w1", "qa", "src, docs"));
        assert!(RUN_PART.is_match("Run codex") && !RUN_PART.is_match("run"));
        assert_eq!(path_list(" \\a\\b, /c ,"), vec!["a/b", "c"]);
    }

    #[test]
    fn approved_member_gets_its_approved_files_without_leader_file_rights() {
        let mut reg = json!({
            "lead": {"role": "leader", "roles": ["leader"]},
            "w1": {"aim": "fix a", "job": "developer", "unclaimed": true},
            "w-adv": {"aim": "advise", "role": "advisor", "roles": ["advisor"], "unclaimed": true},
        });
        let approved = json!({"name": "w1", "role": "developer", "paths": ["src/a.rs", "docs/**"]});
        let paths = vec!["src/a.rs".to_string(), "docs/x.md".to_string()];
        assert_eq!(approved_grant_problem(&reg, "lead", "w1", Some(&approved), &paths, &[]), None);
        let extra = approved_grant_problem(&reg, "lead", "w1", Some(&approved), &["src/b.rs".to_string()], &[]).unwrap();
        assert!(extra.contains("without src/b.rs"), "{extra}");
        assert!(approved_grant_problem(&reg, "lead", "w2", None, &["src/a.rs".to_string()], &[]).is_some());
        assert!(approved_grant_problem(&reg, "lead", "w1", Some(&json!({"name": "w1"})), &["src/a.rs".to_string()], &[]).is_some());
        assert!(approved_grant_problem(&reg, "lead", "w1", Some(&json!({"name": "w1", "paths": []})), &["src/a.rs".to_string()], &[]).is_some());
        let held = vec![("other".to_string(), vec!["src/a.rs".to_string()])];
        let clash = approved_grant_problem(&reg, "lead", "w1", Some(&approved), &["src/a.rs".to_string()], &held).unwrap();
        assert!(clash.contains("src/a.rs of w1 is held by other"), "{clash}");
        let tree_only = json!({"name": "w1", "paths": ["docs/trees/tree_master.txt"]});
        let hold_tree = vec![("other".to_string(), vec!["docs/trees/tree_master.txt".to_string()])];
        assert_eq!(approved_grant_problem(&reg, "lead", "w1", Some(&tree_only), &["docs/trees/tree_master.txt".to_string()], &hold_tree), None);
        let adv_approved = json!({"name": "w-adv", "paths": ["src/a.rs"]});
        assert!(approved_grant_problem(&reg, "lead", "w-adv", Some(&adv_approved), &["src/a.rs".to_string()], &[]).is_some());
        apply_approved_grant(&mut reg, "lead", "w1", "fix a", &paths, &[]);
        assert_eq!(strs(vget(vget(&reg["w1"], "scope"), "paths")), paths);
        assert!(truthy(vget(&reg["w1"], "inherited")));
        assert!(vget(&reg["lead"], "scope").is_null());
    }
}
