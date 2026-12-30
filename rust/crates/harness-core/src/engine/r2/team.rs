// /llm_harness/rust/crates/harness-core/src/engine/r2/team.rs
//! Team evaluation, reusable-chat discovery, proposal preview, and single team record (docs/plan.md decision 3).
//! Shared by leader directives and user CLI alike; works in both auto-shell (@DESK) and manual terminal flows (N031).

use super::pyutil::*;
use crate::engine::common::*;
use crate::engine::HARNESS_DIR;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;

/// Idle threshold before an existing session counts as reusable for a team proposal (30 minutes).
pub const TEAM_IDLE_SECS: f64 = 1800.0;

/// Path of the single project team record (`team.json`), shared by leader proposals and user CLI adjustments.
// Comment (invariant): in the shared folder, since a leader works in a worktree while the user's page is open on the main folder; one file per worktree kept the proposal from the page
pub fn team_path() -> String {
    join(&[&g(&crate::engine::SHARED_DIR), "team.json"])
}

/// The member lines under an '@TEAM propose' or '@TEAM approve' line.
fn team_block(raw: &str) -> Vec<String> {
    raw.lines().skip(1).map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
}

/// One member line: '<new|reuse> <name> | <role> | <host> | <aim> | <file, file>', then any of '| why: <reason>', '| skills: <a, b>' and, last, '| prefetch: <read> ; <read>'.
fn parse_member_line(line: &str) -> Result<Value, String> {
    // Comment (constraint): prefetch is taken off first and stands last, since its reads are directives that hold '|' themselves
    let (head, reads) = PREFETCH_PART.find(line).map_or((line, ""), |m| (&line[..m.start()], &line[m.end()..]));
    let mut parts: Vec<&str> = head.split('|').map(str::trim).collect();
    let (mut why, mut skills) = (String::new(), Vec::new());
    while parts.len() > 5 {
        let last = parts[parts.len() - 1];
        match last.split_once(':').map(|(k, v)| (k.trim().to_lowercase(), v.trim())) {
            Some((k, v)) if k == "why" => why = v.to_string(),
            Some((k, v)) if k == "skills" => skills = split_paths(v),
            _ => break,
        }
        parts.pop();
    }
    let (reads, no_prefetch) = match reads.trim().split_once(',') {
        Some((n, why)) if n.trim().eq_ignore_ascii_case("none") => ("", why.trim().to_string()),
        _ => (reads, String::new()),
    };
    let prefetch: Vec<String> = reads.split(" ; ").map(|r| r.trim().to_string()).filter(|r| !r.is_empty()).collect();
    if let Some(bad) = prefetch.iter().find(|r| !["@PROBE ", "@GREP ", "@XREF "].iter().any(|d| r.starts_with(d))) {
        return Err(format!("the prefetch of '{}' takes only @PROBE, @GREP and @XREF reads, parted by ' ; ', not '{bad}'", parts[0]));
    }
    let (mode, name) = parts[0].split_once(char::is_whitespace).map(|(a, b)| (a.to_lowercase(), b.trim())).unwrap_or_default();
    let at = |i: usize| parts.get(i).copied().unwrap_or("");
    if !["new", "reuse"].contains(&mode.as_str()) || name.is_empty() || name.contains(char::is_whitespace) || at(3).is_empty() || parts.len() > 5 {
        return Err(format!("member line '{line}' is not '<new|reuse> <name> | <role> | <host> | <aim> | <files>', then optionally '| why: <reason>', '| skills: <names>' and last '| prefetch: <read> ; <read>'"));
    }
    if let Some(why) = privilege_as_role(at(1)) {
        return Err(format!("member '{name}': {why}"));
    }
    let files = split_paths(at(4));
    let or = |v: &str, d: &str| if v.is_empty() { d.to_string() } else { v.to_string() };
    Ok(json!({"name": name, "mode": mode, "role": or(at(1), "developer"), "host": or(at(2), "claude-code"), "aim": at(3), "paths": files, "files": files,
        "why": why, "skills": skills, "prefetch": prefetch, "no_prefetch": no_prefetch,
        "reuse_session": if mode == "reuse" { json!(name) } else { Value::Null }}))
}

/// Why a member's role word is refused: a privilege (worker, advisor) given as a role, naming the role to use; None for a role, 'leader' included, and for one in the owner's own words.
// Comment (decision): leader PM-312 and spec 1: a privilege is never recorded as a role, the same rule as rust-direct's gate (59ebb8f); 'leader' is a role with a delivery and an end of its own
pub fn privilege_as_role(role: &str) -> Option<String> {
    let parts: Vec<String> = role.split('+').map(|p| p.trim().to_lowercase()).collect();
    if parts.iter().any(|p| p == "worker") {
        return Some(format!("'{}' is a privilege, not a role: give the role it delivers as, such as developer for worker", role.trim()));
    }
    if parts.iter().any(|p| p == "advisor") {
        return Some(format!("'{}' is a privilege, not a role: give the role it advises as, such as ui-advisor, architect or ba", role.trim()));
    }
    None
}

static PREFETCH_PART: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)\|\s*prefetch\s*:").unwrap());

/// The proposal's members written as member lines, as the desk tab shows them and as the user's y answers them.
fn member_lines(prop: &Value) -> Vec<String> {
    let one = |v: String| v.replace(['|', '\n', '\r'], " ").trim().to_string();
    vget(prop, "members").as_array().cloned().unwrap_or_default().iter().map(|m| {
        let mode = if vtext(vget(m, "mode")) == "reuse" { "reuse" } else { "new" };
        let mut l = format!("{mode} {} | {} | {} | {} | {}", one(vtext(vget(m, "name"))), one(vtext(vget(m, "role"))), one(vtext(vget(m, "host"))), one(vtext(vget(m, "aim"))), strs(vget(m, "paths")).join(", "));
        let (why, skills, reads) = (one(vtext(vget(m, "why"))), strs(vget(m, "skills")), strs(vget(m, "prefetch")));
        if !why.is_empty() {
            l += &format!(" | why: {why}");
        }
        if !skills.is_empty() {
            l += &format!(" | skills: {}", one(skills.join(", ")));
        }
        if !reads.is_empty() {
            l += &format!(" | prefetch: {}", reads.join(" ; ").replace(['\n', '\r'], " "));
        } else if !vtext(vget(m, "no_prefetch")).is_empty() {
            l += &format!(" | prefetch: none, {}", one(vtext(vget(m, "no_prefetch"))));
        }
        l.trim().to_string()
    }).collect()
}

/// A script that approves a team, with the proposal's current members written under its '@TEAM approve' line, so the desk tab shows who is approved.
pub fn with_team_layout(raw: &str) -> String {
    let rec = load_team_record();
    let mut out: Vec<String> = Vec::new();
    let mut in_old = false;
    for l in raw.lines() {
        let t = l.trim();
        // Comment (invariant): member lines the chat wrote under its approve line are dropped: only the saved proposal says who is approved
        if in_old && (t == "@END_TEAM" || !t.starts_with('@')) {
            in_old = t != "@END_TEAM";
            continue;
        }
        in_old = false;
        out.push(l.to_string());
        let words: Vec<&str> = t.split_whitespace().collect();
        if words.len() == 3 && words[0] == "@TEAM" && words[1].eq_ignore_ascii_case("approve") {
            if let Some(prop) = vget(&rec, "proposals").get(words[2]) {
                out.extend(member_lines(prop));
                out.push("@END_TEAM".into());
                in_old = true;
            }
        }
    }
    out.join("\n") + "\n"
}

pub fn load_team_record_at(path: &Path) -> Value {
    let v = load_json(path, json!({"proposals": {}}));
    if v.is_object() && v.get("proposals").map_or(false, Value::is_object) {
        v
    } else {
        json!({"proposals": {}})
    }
}

pub fn save_team_record_at(path: &Path, data: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = crate::storage::make_dirs(parent);
    }
    save_json(path, data).map_err(|e| e.to_string())
}

pub fn load_team_record() -> Value {
    load_team_record_at(Path::new(&team_path()))
}

pub fn save_team_record(data: &Value) -> Result<(), String> {
    save_team_record_at(Path::new(&team_path()), data)
}

/// Top-level area key for a path (e.g. `rust/crates/a.rs` -> `rust`, `README.md` -> `README.md`).
fn area_key(path: &str) -> String {
    let norm = path.trim().replace('\\', "/").trim_start_matches('/').to_string();
    norm.split('/').next().unwrap_or("").to_lowercase()
}

/// Count distinct role/track cues mentioned in a requirement text.
fn role_cues(request: &str) -> Vec<&'static str> {
    let low = request.to_lowercase();
    let pairs: &[(&str, &[&str])] = &[
        ("frontend", &["frontend", "ui", "web", "css", "html", "vue", "react"]),
        ("backend", &["backend", "api", "server", "db", "database", "sql"]),
        ("docs", &["docs", "documentation", "readme", "spec", "prototype"]),
        ("tests", &["qa", "test suite", "integration test", "e2e"]),
        ("infra", &["ci", "docker", "deploy", "workflow", "release"]),
    ];
    let mut hits = Vec::new();
    for (label, words) in pairs {
        if words.iter().any(|w| low.contains(w)) {
            hits.push(*label);
        }
    }
    hits
}

/// Evaluate upfront whether a requirement should be handled solo or with a team proposal.
/// Returns `("solo" | "team", reason)`.
pub fn evaluate_requirement(request: &str, paths: &[String], reusable_chats: &[String]) -> (&'static str, String) {
    let req = request.trim();
    if req.is_empty() {
        return ("solo", "no requirement text given; handle normally in this session".into());
    }
    let areas: BTreeSet<String> = paths.iter().map(|p| area_key(p)).filter(|a| !a.is_empty()).collect();
    let cues = role_cues(req);
    let low = req.to_lowercase();
    let asks_team = ["team", "swarm", "parallel", "multiple agents", "workers"].iter().any(|w| low.contains(w));
    if asks_team {
        return ("team", "request explicitly asks for parallel/team execution; propose topology for one approval".into());
    }
    if areas.len() >= 2 && cues.len() >= 2 {
        let reuse_note = if reusable_chats.is_empty() { String::new() } else { format!(" ({} reusable chat(s) available)", reusable_chats.len()) };
        return ("team", format!("spans {} distinct areas ({}) and {} tracks ({}){reuse_note}", areas.len(), areas.into_iter().collect::<Vec<_>>().join(", "), cues.len(), cues.join(", ")));
    }
    if cues.len() >= 3 {
        return ("team", format!("spans {} distinct tracks ({}); parallel specialists may fit after approval", cues.len(), cues.join(", ")));
    }
    // Comment (decision): owner 2026-12-29: the check called a new crate beside two small fixes one single track, since all of it sat under rust/ and named no web/api/docs word; parts of the request that touch separate crates or packages, or a new component beside other work, are separate tracks
    let parts = request_parts(req);
    let units = work_units(paths);
    let new_part = NEW_COMPONENT.is_match(&low);
    if parts.len() >= 2 && (units.len() >= 2 || new_part) {
        let what = if units.len() >= 2 { format!("touching {} separate units ({})", units.len(), units.into_iter().collect::<Vec<_>>().join(", ")) } else { "one of them a new component".to_string() };
        return ("team", format!("{} separate parts ({}), {what}: each can be its own worker", parts.len(), parts.iter().map(|p| cprefix(p, 60)).collect::<Vec<_>>().join("; ")));
    }
    ("solo", "focused single-track requirement; handle normally in this session without spawning extra workers".into())
}

static NEW_COMPONENT: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"\bnew (crate|package|module|service|app|library|tool|program)\b").unwrap());

/// The parts a request lists: its items split at ';', line ends, '1)' or '2.' numbering, ' also ' and ' plus ', each of at least three words.
fn request_parts(request: &str) -> Vec<String> {
    static SPLIT: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"(?i);|\n|(?:^|\s)\(?\d{1,2}[).]\s|\s(?:and )?also\s|\splus\s").unwrap());
    SPLIT.split(request).map(|s| s.trim().trim_end_matches(['.', ',']).trim().to_string()).filter(|s| s.split_whitespace().count() >= 3).collect()
}

/// The crates, packages or folders the paths fall in: the first three folders under a crates/packages/apps/services folder, else the first two.
fn work_units(paths: &[String]) -> BTreeSet<String> {
    paths
        .iter()
        .filter_map(|p| {
            let norm = p.trim().replace('\\', "/").trim_start_matches('/').to_lowercase();
            let dirs: Vec<&str> = norm.split('/').collect();
            let dirs = &dirs[..dirs.len().saturating_sub(1)];
            let deep = dirs.get(1).is_some_and(|d| ["crates", "packages", "apps", "services", "libs"].contains(d));
            let n = if deep { 3 } else { 2 }.min(dirs.len());
            (n > 0).then(|| dirs[..n].join("/"))
        })
        .collect()
}

/// Discover existing chats eligible for reuse in a team proposal (decision 3: no scope/uncommitted handoff, no wait, no pending review, idle).
pub fn find_reusable_chats(reg: &Value, me: &str, review_pending_sessions: &BTreeSet<String>, now_ts: f64) -> Vec<String> {
    let Some(obj) = reg.as_object() else { return Vec::new() };
    let mut out = Vec::new();
    for (name, rec) in obj {
        if name == me || !rec.is_object() {
            continue;
        }
        if review_pending_sessions.contains(name) {
            continue;
        }
        if truthy(vget(rec, "scope")) {
            continue;
        }
        if vget(rec, "handed_over").as_array().map_or(false, |a| !a.is_empty()) {
            continue;
        }
        if truthy(vget(rec, "waiting")) || truthy(vget(rec, "waiting_msg")) {
            continue;
        }
        let unclaimed = truthy(vget(rec, "unclaimed"));
        let last = py_float(vget(rec, "last_active"));
        let idle = unclaimed || last <= 0.0 || (now_ts - last) >= TEAM_IDLE_SECS;
        if idle {
            out.push(name.clone());
        }
    }
    out.sort();
    out
}

/// Build a new team evaluation/proposal JSON record (not yet saved).
pub fn build_team_proposal(id: &str, leader: &str, request: &str, paths: &[String], members: Vec<Value>, reusable_chats: Vec<String>, ts: f64) -> Value {
    let (mode, reason) = evaluate_requirement(request, paths, &reusable_chats);
    let final_mode = if !members.is_empty() { "team" } else { mode };
    json!({
        "id": id,
        "leader": leader,
        "request": request.trim(),
        "mode": final_mode,
        "reason": reason,
        "status": if final_mode == "team" { "proposed" } else { "solo" },
        "members": members,
        "reusable_chats": reusable_chats,
        "created_at": ts,
        "updated_at": ts,
    })
}

/// Remove a member by name from a proposal before or during adjustment.
pub fn drop_team_member(proposal: &mut Value, name: &str) -> Result<(), String> {
    let Some(members) = proposal.get_mut("members").and_then(Value::as_array_mut) else {
        return Err("proposal has no members list".into());
    };
    let before = members.len();
    members.retain(|m| vtext(vget(m, "name")) != name);
    if members.len() == before {
        return Err(format!("member '{name}' not found in team proposal"));
    }
    proposal["updated_at"] = json!(now());
    Ok(())
}

/// Swap a member between `"new"` (headless worker) and `"reuse"` (existing manual chat member).
pub fn swap_team_member_mode(proposal: &mut Value, name: &str, new_mode: &str) -> Result<(), String> {
    if new_mode != "new" && new_mode != "reuse" {
        return Err(format!("invalid member mode '{new_mode}' (expected 'new' or 'reuse')"));
    }
    let Some(members) = proposal.get_mut("members").and_then(Value::as_array_mut) else {
        return Err("proposal has no members list".into());
    };
    let Some(m) = members.iter_mut().find(|m| vtext(vget(m, "name")) == name) else {
        return Err(format!("member '{name}' not found in team proposal"));
    };
    m["mode"] = json!(new_mode);
    proposal["updated_at"] = json!(now());
    Ok(())
}

/// Mark a team proposal approved; returns the approved member count.
pub fn approve_team_proposal(proposal: &mut Value) -> Result<usize, String> {
    let count = proposal.get("members").and_then(Value::as_array).map_or(0, |a| a.len());
    proposal["status"] = json!("approved");
    proposal["updated_at"] = json!(now());
    Ok(count)
}

/// The files among `paths` that the user's approval of `member` does not cover; a record that lists no files at all (written before they were saved) covers any.
pub fn unapproved_files(member: &Value, paths: &[String]) -> Vec<String> {
    let norm = |p: &str| p.trim().replace('\\', "/").trim_start_matches('/').to_lowercase();
    if member.get("paths").is_none() {
        return Vec::new();
    }
    let ok: Vec<String> = strs(vget(member, "paths")).iter().map(|p| norm(p)).collect();
    let covers = |a: &String, q: &str| {
        let base = a.trim_end_matches("**").trim_end_matches('/');
        let whole_folder = a.ends_with("**") || a.ends_with('/');
        a == q || q.starts_with(&format!("{a}#")) || (whole_folder && (base.is_empty() || q.starts_with(&format!("{base}/"))))
    };
    paths.iter().filter(|p| !ok.iter().any(|a| covers(a, &norm(p)))).cloned().collect()
}

/// What a proposal saves: its id, the members the user still has to answer, and, when it grows an approved team, that team's id and its approved names.
#[derive(Debug, PartialEq)]
struct Growth {
    id: String,
    members: Vec<Value>,
    extends: Option<(String, Vec<String>)>,
}

/// Where `me`'s proposal `id` goes: over an open one of that id, or, when that team is approved, beside it with only the added or changed members.
// Comment (decision): owner 2026-12-22: a leader grows its team for another review; writing over the approved proposal took the approval from the workers already open while the user had not answered yet
fn team_growth(rec: &Value, me: &str, id: &str, members: Vec<Value>) -> Result<Growth, String> {
    let props = vget(rec, "proposals");
    let old = vget(props, id);
    let (leader, status, parent) = (vtext(vget(old, "leader")), vtext(vget(old, "status")), vtext(vget(old, "extends")));
    if !leader.is_empty() && leader != me {
        return Err(format!("'{id}' is the team of session {leader}: use another id"));
    }
    if status != "approved" && parent.is_empty() {
        return Ok(Growth { id: id.into(), members, extends: None });
    }
    let root = if parent.is_empty() { id.to_string() } else { parent };
    let line = |m: &Value| member_lines(&json!({"members": [m]}));
    let members: Vec<Value> = members.into_iter().filter_map(|mut m| {
        let Some(a) = approved_member_in(rec, me, &vtext(vget(&m, "name"))) else { return Some(m) };
        // Comment (decision): a member written again without first reads keeps the approved ones, so repeating it as it was is no change to review
        if strs(vget(&m, "prefetch")).is_empty() && vtext(vget(&m, "no_prefetch")).is_empty() {
            for k in ["prefetch", "no_prefetch"] {
                m[k] = vget(&a, k).clone();
            }
        }
        (line(&a) != line(&m)).then_some(m)
    }).collect();
    if members.is_empty() {
        return Err(format!("every member of '{id}' is already approved as written, so there is nothing to review"));
    }
    let family = |k: &str, p: &Value| vtext(vget(p, "leader")) == me && (k == root || vtext(vget(p, "extends")) == root);
    let all = props.as_object().cloned().unwrap_or_default();
    let mut names: Vec<String> = all.iter().filter(|(k, p)| family(k, p) && vtext(vget(p, "status")) == "approved").flat_map(|(_, p)| vget(p, "members").as_array().cloned().unwrap_or_default()).map(|m| vtext(vget(&m, "name"))).collect();
    names.sort();
    names.dedup();
    let open = all.iter().find(|(k, p)| **k != root && family(k, p) && vtext(vget(p, "status")) == "proposed").map(|(k, _)| k.clone());
    let new_id = open.unwrap_or_else(|| (2..).map(|n| format!("{root}-{n}")).find(|k| !all.contains_key(k)).unwrap());
    Ok(Growth { id: new_id, members, extends: Some((root, names)) })
}

/// The user's answers to `leader`'s proposals that it has not been told: (proposal id, what to tell it).
fn untold_answers(rec: &Value, leader: &str) -> Vec<(String, String)> {
    let props = rec.get("proposals").and_then(Value::as_object);
    props.into_iter().flatten().filter(|(_, p)| vtext(vget(p, "leader")) == leader && truthy(vget(p, "tell_leader"))).filter_map(|(id, p)| {
        let say = match vtext(vget(p, "status")).as_str() {
            "approved" => format!("the user approved team proposal '{id}' and may have changed it: read '@TEAM show {id}' first, then open each new member with @SPLIT and tell each reused chat by @MESSAGE"),
            "rejected" => format!("the user rejected team proposal '{id}', so open none of its members"),
            _ => return None,
        };
        Some((id.clone(), say))
    }).collect()
}

/// What the user answered to session `me`'s team proposals, wherever they answered, as long as the chat has not been told.
// Comment (invariant): read from the shared team record, never from a message: the page writes its mail to the main folder, where a leader working in a worktree does not listen (owner approved 'rename-folder' on the page and nothing woke the leader, 2026-12-22)
pub fn team_answers(me: &str) -> Vec<String> {
    if me.is_empty() || g(&crate::engine::SHARED_DIR).is_empty() {
        return Vec::new();
    }
    untold_answers(&load_team_record(), me).into_iter().map(|(_, say)| say).collect()
}

/// team_answers, each told once: the proposals they belong to are marked as told.
pub fn team_answers_take(me: &str) -> Vec<String> {
    if team_answers(me).is_empty() {
        return Vec::new();
    }
    let Ok(_lock) = crate::engine::state_lock("team_told") else { return Vec::new() };
    let mut rec = load_team_record();
    let told = untold_answers(&rec, me);
    for (id, _) in &told {
        rec["proposals"][id.as_str()]["tell_leader"] = json!(false);
    }
    if save_team_record(&rec).is_err() {
        return Vec::new();
    }
    told.into_iter().map(|(_, say)| say).collect()
}

/// The member `name` of the newest approved proposal of `leader` in a team record that has one by that name.
fn approved_member_in(rec: &Value, leader: &str, name: &str) -> Option<Value> {
    let props = rec.get("proposals").and_then(Value::as_object)?;
    let mine = props.values().filter(|p| vtext(vget(p, "leader")) == leader && vtext(vget(p, "status")) == "approved");
    let found = mine.filter_map(|p| Some((py_float(vget(p, "updated_at")), p["members"].as_array()?.iter().find(|m| vtext(vget(m, "name")) == name)?.clone())));
    found.max_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, m)| m)
}

/// What the user approved for the worker `leader` opens as `name`: its role, skills and first reads.
pub fn approved_member(leader: &str, name: &str) -> Option<Value> {
    approved_member_in(&load_team_record(), leader, name)
}

/// Put an approved member's role and skills on its session record; `job` holds the role's words, since the record's `role` is its privilege.
pub fn member_facts(member: &Value, rec: &mut Value) {
    let (job, skills) = (vtext(vget(member, "role")), strs(vget(member, "skills")));
    if !job.is_empty() {
        rec["job"] = json!(job);
        if let Some(o) = rec.as_object_mut() {
            o.remove("duty");
            o.remove("job_hint");
        }
    }
    if !skills.is_empty() {
        rec["skills"] = json!(skills);
    }
}

/// Sessions that hold files now, over every checkout of the project, whose claim counts: (session, its scope entries).
pub fn file_holders() -> Vec<(String, Vec<String>)> {
    claims().counting
}

/// The file claims of every checkout of the project: those that count, those passed over (session, entries, why), and the folder whose registry records each holder.
pub struct Claims {
    pub counting: Vec<(String, Vec<String>)>,
    pub passed: Vec<(String, Vec<String>, String)>,
    pub folders: std::collections::BTreeMap<String, String>,
}

/// Why a claim no longer counts, or None when it counts. Only a swarm worker on the roster passes over: its own worktree folder is gone (so nothing uncommitted is left), it is neither paused nor running with a live process, it waits on nothing, is not braked, and its branch holds nothing the leader's checkout lacks.
// Comment (invariant): owner 2026-12-29: age alone never frees a file, and only the user releases a session; a fact that could not be read (None) keeps the claim counting, and the claim stays on record either way
pub fn claim_passed_over(rec: &Value, roster_entry: Option<&Value>, worktree_exists: Option<bool>, pid_alive: Option<bool>, unmerged: Option<u64>) -> Option<String> {
    let w = roster_entry.filter(|w| w.is_object())?;
    let (wt, br, state) = (vtext(vget(w, "worktree")), vtext(vget(w, "branch")), vtext(vget(w, "state")));
    if wt.is_empty() || br.is_empty() || state == "paused" {
        return None;
    }
    let pid = vget(w, "pid").as_i64().unwrap_or(0);
    if (pid > 0 && pid_alive != Some(false)) || (pid <= 0 && state == "running") {
        return None;
    }
    if ["waiting", "wait", "brake", "borrowed"].iter().any(|k| truthy(vget(rec, k))) {
        return None;
    }
    if worktree_exists != Some(false) || unmerged != Some(0) {
        return None;
    }
    Some(format!("its worktree {wt} is gone and its branch {br} holds nothing unmerged"))
}

/// Commits on `branch` that the checkout in `folder` lacks, or None when git could not tell (no such branch or folder).
fn unmerged_count(folder: &str, branch: &str) -> Option<u64> {
    if folder.is_empty() || !Path::new(folder).is_dir() {
        return None;
    }
    let out = std::process::Command::new("git").args(["-C", folder, "rev-list", "--count", &format!("HEAD..refs/heads/{branch}")]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// Why the claim of `name`, recorded in `folder`, passes over, with the facts read from the shared swarm roster and git; the cheap facts are read first, so git runs only for a worker whose folder is gone.
fn claim_passed_over_here(name: &str, rec: &Value, folder: &str, roster: &Value) -> Option<String> {
    let w = roster.get(name).filter(|w| w.is_object())?;
    let wt = vtext(vget(w, "worktree"));
    let exists = if wt.is_empty() { None } else { Some(Path::new(&wt).is_dir()) };
    if exists != Some(false) {
        return None;
    }
    let pid = vget(w, "pid").as_i64().unwrap_or(0);
    let alive = if pid > 0 { Some(super::state::pid_alive(pid)) } else { None };
    let lead = vtext(vget(w, "leader_ws"));
    let base = if !lead.is_empty() && Path::new(&lead).is_dir() { lead } else { folder.to_string() };
    let unmerged = unmerged_count(&base, &vtext(vget(w, "branch")));
    claim_passed_over(rec, Some(w), exists, alive, unmerged)
}

/// Every file claim of the project's checkouts, sorted into those that count and those of gone workers passed over.
pub fn claims() -> Claims {
    let here = std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    let mut regs = vec![(here, load_json(Path::new(&super::sessions::sessions_path()), json!({})))];
    regs.extend(crate::engine::r3::messages::sibling_checkouts().into_iter().map(|(f, state)| (f, load_json(Path::new(&join(&[&state, "sessions.json"])), json!({})))));
    let roster = load_json(Path::new(&super::swarm::swarm_path()), json!({}));
    let mut out = Claims { counting: Vec::new(), passed: Vec::new(), folders: Default::default() };
    for (folder, reg) in &regs {
        for (n, r) in reg.as_object().into_iter().flatten() {
            let paths = strs(vget(vget(r, "scope"), "paths"));
            if paths.is_empty() {
                continue;
            }
            out.folders.entry(n.clone()).or_insert_with(|| folder.clone());
            match claim_passed_over_here(n, r, folder, &roster) {
                Some(why) => out.passed.push((n.clone(), paths, why)),
                None => out.counting.push((n.clone(), paths)),
            }
        }
    }
    out
}

/// The line that releases `holder`, which the user runs: the desk's in auto-shell, the in-script directive in a manual chat.
pub fn release_line(holder: &str) -> String {
    format!("'@DESK --release {holder}' in auto-shell, '@RELEASE {holder}' in a manual chat")
}

/// True when `entry` names only `docs/trees/tree_master.txt` (with or without leading slash or `#Node` suffix).
fn is_tree_master_entry(entry: &str) -> bool {
    let base = super::scopes::scope_item(entry).0.replace('\\', "/");
    base.trim_start_matches('/').eq_ignore_ascii_case(crate::engine::r1::consts::TREE_MASTER)
}

/// One line per passed-over claim that overlaps a member's files: which claim, why, and where it stays on record.
pub fn passed_over_lines(leader: &str, members: &[Value], cl: &Claims) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (s, paths, why) in &cl.passed {
        for l in held_conflicts(leader, members, &[(s.clone(), paths.clone())]) {
            if seen.insert(l.clone()) {
                out.push(format!("  [OLD CLAIM PASSED OVER] {l}, which no longer counts: {why}; it stays on record in {} until the user releases it ({})", cl.folders.get(s).cloned().unwrap_or_default(), release_line(s)));
            }
        }
    }
    out
}

/// One refusal line per unique held-file conflict in `cl.counting`, naming the folder where it is recorded and how to release it.
pub fn conflict_lines(leader: &str, members: &[Value], cl: &Claims) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (s, p) in &cl.counting {
        let at = cl.folders.get(s).cloned().unwrap_or_default();
        for l in held_conflicts(leader, members, &[(s.clone(), p.clone())]) {
            if seen.insert(l.clone()) {
                out.push(format!("{l}, recorded in {at}; the user releases it with {}", release_line(s)));
            }
        }
    }
    out
}

/// File claims held by sessions other than the leader and the member itself that overlap proposed member scopes.
// Comment (decision): owner 2026-12-30: every session shares docs/trees/tree_master.txt, so the claim check passes over this file only (other shared files stay checked), and each held-file conflict is listed once even when a worker's claim is recorded in two checkouts
pub fn held_conflicts(leader: &str, members: &[Value], holders: &[(String, Vec<String>)]) -> Vec<String> {
    let mut why = Vec::new();
    let mut seen = BTreeSet::new();
    for m in members {
        let name = vtext(vget(m, "name"));
        let own = if vtext(vget(m, "mode")) != "reuse" { String::new() } else if vtext(vget(m, "reuse_session")).is_empty() { name.clone() } else { vtext(vget(m, "reuse_session")) };
        let paths: Vec<String> = strs(vget(m, "paths")).into_iter().filter(|p| !is_tree_master_entry(p)).collect();
        if paths.is_empty() {
            continue;
        }
        // Comment (invariant): a member's own session (a worker already open under its name, as a grown team re-proposes it) holds its own files
        for (s, held) in holders.iter().filter(|(s, _)| *s != leader && *s != own && *s != name) {
            let held_checked: Vec<String> = held.iter().filter(|p| !is_tree_master_entry(p)).cloned().collect();
            if held_checked.is_empty() {
                continue;
            }
            if let Some((f, _)) = super::scopes::scope_overlap(&paths, &held_checked).into_iter().next() {
                let line = format!("{f} of {name} is held by {s}");
                if seen.insert(line.clone()) {
                    why.push(line);
                }
            }
        }
    }
    why
}

/// Why an open proposal can no longer be approved as it stands, or None: a reused member is gone or busy since it was proposed, or a session other than its leader and the member holds a member's files.
// Comment (decision): owner N046 / leader PM-233: an outdated proposal takes no approval anywhere and is proposed again; whether its work is already on main stays the leader's call, so it is not checked here
pub fn proposal_outdated(prop: &Value, candidates: &[Value], holders: &[(String, Vec<String>)]) -> Option<String> {
    let leader = vtext(vget(prop, "leader"));
    let then = vget(prop, "candidates").as_array().cloned().unwrap_or_default();
    let find = |list: &[Value], n: &str| list.iter().find(|c| vtext(&c["session"]) == n || strs(&c["also"]).iter().any(|a| a == n)).cloned();
    let members = vget(prop, "members").as_array().cloned().unwrap_or_default();
    let mut why = Vec::new();
    for m in &members {
        let name = vtext(vget(m, "name"));
        let own = if vtext(vget(m, "mode")) != "reuse" { String::new() } else if vtext(vget(m, "reuse_session")).is_empty() { name.clone() } else { vtext(vget(m, "reuse_session")) };
        // Comment (invariant): leader PM-244: a reused chat is judged only against the proposal's own snapshot of chats: one that was not in it then, or a proposal without one, blocks nothing, and only a change since the proposal counts (a chat proposed while active in the last half hour stays as proposed)
        if let Some(t) = find(&then, &own).filter(|_| !own.is_empty()) {
            match find(candidates, &own) {
                None => why.push(format!("{own} is gone")),
                Some(c) if c["usable"] == false && t["usable"] != false => why.push(format!("{own} can no longer be woken")),
                Some(c) => {
                    if let Some(b) = c["busy"].as_str().filter(|b| t["busy"].as_str() != Some(*b)) {
                        why.push(format!("{own} is busy now: {b}"));
                    }
                }
            }
        }
    }
    why.extend(held_conflicts(&leader, &members, holders));
    if why.is_empty() { None } else { Some(why.join("; ")) }
}

/// The open proposals of a team record, newest first, each with its id and `outdated` (why it can no longer be approved, or null); the chat snapshot taken at proposing stays out.
fn open_in(rec: &Value, outdated: &dyn Fn(&Value) -> Option<String>) -> Vec<Value> {
    let at = |p: &Value| if py_float(vget(p, "updated_at")) > 0.0 { py_float(vget(p, "updated_at")) } else { py_float(vget(p, "created_at")) };
    let mut out: Vec<Value> = vget(rec, "proposals").as_object().into_iter().flatten()
        .filter(|(_, p)| p["mode"] == "team" && p["status"] == "proposed" && p["members"].as_array().is_some_and(|m| !m.is_empty()))
        .map(|(id, p)| {
            let mut v = p.clone();
            v["id"] = json!(id);
            v["outdated"] = json!(outdated(p));
            if let Some(o) = v.as_object_mut() {
                o.remove("candidates");
            }
            v
        })
        .collect();
    out.sort_by(|a, b| at(b).total_cmp(&at(a)));
    out
}

/// Every open proposal of the project, newest first, each marked whether it is outdated (--desk-web team, for the web page).
pub fn open_proposals() -> Vec<Value> {
    let holders = file_holders();
    let seen = std::cell::RefCell::new(std::collections::HashMap::<String, Vec<Value>>::new());
    open_in(&load_team_record(), &|p| {
        let leader = vtext(vget(p, "leader"));
        let c = seen.borrow_mut().entry(leader.clone()).or_insert_with(|| super::reuse::reuse_candidates(&leader)).clone();
        proposal_outdated(p, &c, &holders)
    })
}

/// The proposal ids a desk script would approve: its '@TEAM approve <id>' lines.
fn approves_in(script: &str) -> Vec<String> {
    script.lines().filter_map(|l| {
        let w: Vec<&str> = l.split_whitespace().collect();
        (w.len() == 3 && w[0] == "@TEAM" && w[1].eq_ignore_ascii_case("approve")).then(|| w[2].to_string())
    }).collect()
}

/// Cancel every waiting desk request of `leader` that would approve proposal `id`, now that it was answered or withdrawn elsewhere; returns how many.
// Comment (decision): leader PM-233: an answer in one place (page, desk tab, or the leader's withdraw) clears the proposal in the others at once, so a y in the desk tab never meets a proposal already answered
pub fn drop_desk_approvals(leader: &str, id: &str) -> usize {
    let mut n = 0;
    for mut item in super::deskfeed::desk_items(leader) {
        if !vget(&item, "_result").is_null() || truthy(vget(&item, "answered")) || !approves_in(&vtext(vget(&item, "script"))).iter().any(|i| i == id) {
            continue;
        }
        if let Some(m) = item.as_object_mut() {
            m.remove("_result");
        }
        // Comment (constraint): desk_act prints for the tab, and the caller's output may be the page's JSON
        push_capture();
        let did = super::deskact::desk_act(&item, "n", false, None, None);
        let _ = pop_capture();
        n += usize::from(did == "cancelled");
    }
    n
}

/// Put proposal `id` in its leader's desk tab for the user's y, with its members laid out, in place of any older request for it. -> the queued item.
// Comment (decision): owner 2026-12-23 (N046): a proposal stood open a day, seen only by opening the page, because the desk tab got it only when the leader also sent '@TEAM approve'; one action, confirmed once, in one place, so propose queues it itself, and an answer on the page or a withdraw clears it (drop_desk_approvals)
pub fn queue_proposal_for_desk(leader: &str, id: &str, ws: &str) -> Value {
    drop_desk_approvals(leader, id);
    super::desk::desk_queue(leader, &with_team_layout(&format!("@TEAM approve {id}\n")), ws)
}

/// Mark `me`'s open proposal `id` withdrawn.
fn withdraw_in(rec: &mut Value, me: &str, id: &str) -> Result<(), String> {
    let Some(p) = rec.get_mut("proposals").and_then(|o| o.get_mut(id)) else {
        return Err(format!("no proposal '{id}' found"));
    };
    let leader = vtext(vget(p, "leader"));
    if leader != me {
        return Err(format!("'{id}' is the proposal of {}, and only its leader withdraws it", if leader.is_empty() { "the web page".to_string() } else { format!("session {leader}") }));
    }
    let status = vtext(vget(p, "status"));
    if status != "proposed" {
        return Err(format!("'{id}' is {status}, so there is nothing to withdraw"));
    }
    p["status"] = json!("withdrawn");
    p["updated_at"] = json!(now());
    p["tell_leader"] = json!(false);
    Ok(())
}

/// Render a human-readable preview of a team evaluation or proposal (shared by desk UI and manual terminal).
pub fn format_team_preview(proposal: &Value) -> String {
    let mode = vtext(vget(proposal, "mode"));
    let req = vtext(vget(proposal, "request"));
    let reason = vtext(vget(proposal, "reason"));
    if mode != "team" {
        return format!(
            "=== TEAM EVALUATION (mode: solo) ===\n  Request: {req}\n  Why: {reason}\n  -> handle normally in this session (no extra workers needed)."
        );
    }
    let id = vtext(vget(proposal, "id"));
    let status = vtext(vget(proposal, "status"));
    let members = proposal.get("members").and_then(Value::as_array).cloned().unwrap_or_default();
    let reusable = strs(vget(proposal, "reusable_chats"));
    let mut out = vec![
        format!("=== TEAM PROPOSAL [{id}] (mode: team | status: {status}) ==="),
        format!("  Request: {req}"),
        format!("  Why: {reason}"),
        format!("  Members ({}):", members.len()),
    ];
    for (i, m) in members.iter().enumerate() {
        let name = vtext(vget(m, "name"));
        let mmode = match vtext(vget(m, "mode")).as_str() {
            "reuse" => "reuse (manual)",
            _ => "new",
        };
        let role = vtext(vget(m, "role"));
        let host = vtext(vget(m, "host"));
        let aim = vtext(vget(m, "aim"));
        let paths = strs(vget(m, "paths"));
        out.push(format!("    {}) {name} [{mmode}] role: {role}{}", i + 1, if host.is_empty() { String::new() } else { format!(" host: {host}") }));
        if !aim.is_empty() {
            out.push(format!("       aim: {aim}"));
        }
        if !paths.is_empty() {
            out.push(format!("       scope: {}", paths.join(", ")));
        }
        let (why, skills, reads) = (vtext(vget(m, "why")), strs(vget(m, "skills")), strs(vget(m, "prefetch")));
        if !why.is_empty() {
            out.push(format!("       why {}: {why}", if mmode == "new" { "new" } else { "reuse" }));
        }
        if !skills.is_empty() {
            out.push(format!("       skills: {}", skills.join(", ")));
        }
        if !reads.is_empty() {
            out.push(format!("       reads first ({}): {}", reads.len(), reads.join(" ; ")));
        } else if !vtext(vget(m, "no_prefetch")).is_empty() {
            out.push(format!("       reads first: none, {}", vtext(vget(m, "no_prefetch"))));
        }
    }
    let evaluated = vget(proposal, "candidates").as_array().cloned().unwrap_or_default();
    if !evaluated.is_empty() {
        out.push(format!("  Existing chats evaluated ({}):", evaluated.len()));
        out.extend(evaluated.iter().map(|c| format!("    - {}", super::reuse::candidate_line(c))));
    }
    out.push(format!(
        "  Reusable existing chats: {}",
        if reusable.is_empty() { "none".to_string() } else { reusable.join(", ") }
    ));
    out.join("\n")
}

/// True when any `@TEAM` entry requests `approve` (routed to the desk tab in auto-shell).
pub fn team_has_approve(p: &Value) -> bool {
    vget(p, "team")
        .as_array()
        .map_or(false, |arr| arr.iter().any(|v| v.as_str().map_or(false, |s| s.trim().to_lowercase().starts_with("approve"))))
}

/// Parsed `@TEAM` subcommand.
#[derive(Debug, PartialEq, Eq)]
pub enum TeamCmd {
    List,
    Show(String),
    Eval { request: String, paths: Vec<String> },
    Propose { id: String, request: String, paths: Vec<String> },
    Drop { id: String, member: String },
    Swap { id: String, member: String, mode: String },
    Approve(String),
    Withdraw(String),
}

fn split_paths(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|s| s.trim().replace('\\', "/").trim_start_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Parse the argument text of `@TEAM <subcmd> ...`.
pub fn parse_team_cmd(raw: &str) -> Result<TeamCmd, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("list") {
        return Ok(TeamCmd::List);
    }
    let (verb, rest) = trimmed.split_once(char::is_whitespace).map(|(a, b)| (a.to_lowercase(), b.trim())).unwrap_or_else(|| (trimmed.to_lowercase(), ""));
    let parts: Vec<&str> = rest.split('|').map(|s| s.trim()).collect();
    match verb.as_str() {
        "show" if !rest.is_empty() => Ok(TeamCmd::Show(rest.to_string())),
        "approve" if !rest.is_empty() => Ok(TeamCmd::Approve(rest.to_string())),
        "withdraw" if !rest.is_empty() => Ok(TeamCmd::Withdraw(rest.to_string())),
        "eval" if !parts[0].is_empty() => Ok(TeamCmd::Eval {
            request: parts[0].to_string(),
            paths: parts.get(1).map_or_else(Vec::new, |s| split_paths(s)),
        }),
        "propose" if parts.len() >= 2 && !parts[0].is_empty() && !parts[1].is_empty() => Ok(TeamCmd::Propose {
            id: parts[0].to_string(),
            request: parts[1].to_string(),
            paths: parts.get(2).map_or_else(Vec::new, |s| split_paths(s)),
        }),
        "drop" if parts.len() >= 2 && !parts[0].is_empty() && !parts[1].is_empty() => Ok(TeamCmd::Drop {
            id: parts[0].to_string(),
            member: parts[1].to_string(),
        }),
        "swap" if parts.len() >= 3 && !parts[0].is_empty() && !parts[1].is_empty() && !parts[2].is_empty() => Ok(TeamCmd::Swap {
            id: parts[0].to_string(),
            member: parts[1].to_string(),
            mode: parts[2].to_lowercase(),
        }),
        _ => Err("usage: @TEAM [list | show <id> | eval <req> [| <paths>] | propose <id> | <req> [| <paths>] | drop <id> | <member> | swap <id> | <member> | <new|reuse> | approve <id> | withdraw <id>]".into()),
    }
}

/// The names of the candidates a team could reuse now.
fn free_names(candidates: &[Value]) -> Vec<String> {
    candidates.iter().filter(|c| c["busy"].is_null() && c["usable"] == true).map(|c| vtext(&c["session"])).collect()
}

/// Execute all `@TEAM` lines in script payload `p` (shared by desk tab and manual terminal, N031).
pub fn team_directive(p: &Value) -> Result<(), String> {
    use std::io::IsTerminal;
    let me = vtext(vget(p, "session"));
    let entries = vget(p, "team").as_array().cloned().unwrap_or_default();
    if entries.is_empty() {
        return Ok(());
    }
    println!("\n=== TEAM ===");
    for raw_v in entries {
        let raw = vtext(&raw_v);
        let block = team_block(&raw);
        let cmd = match parse_team_cmd(raw.lines().next().unwrap_or("")) {
            Ok(c) => c,
            Err(e) => {
                println!("  [TEAM REFUSED] {e}");
                continue;
            }
        };
        match cmd {
            TeamCmd::List => {
                let rec = load_team_record();
                let props = rec.get("proposals").and_then(Value::as_object).cloned().unwrap_or_default();
                if props.is_empty() {
                    println!("  (no team proposals recorded; evaluate a requirement with '@TEAM eval <request> | <paths>')");
                } else {
                    for (id, prop) in props {
                        let mode = vtext(vget(&prop, "mode"));
                        let status = vtext(vget(&prop, "status"));
                        let n = prop.get("members").and_then(Value::as_array).map_or(0, |a| a.len());
                        println!("  [{id}] mode={mode} status={status} members={n} | {}", cprefix(&vtext(vget(&prop, "request")), 80));
                    }
                }
            }
            TeamCmd::Show(id) => {
                let rec = load_team_record();
                match rec.get("proposals").and_then(|o| o.get(&id)) {
                    Some(prop) => {
                        println!("{}", format_team_preview(prop));
                        if vtext(vget(prop, "status")) == "proposed" {
                            if let Some(why) = proposal_outdated(prop, &super::reuse::reuse_candidates(&vtext(vget(prop, "leader"))), &file_holders()) {
                                println!("  OUTDATED: {why}. It takes no approval: its leader proposes it again");
                            }
                        }
                    }
                    None => println!("  [TEAM REFUSED] no proposal '{id}' found"),
                }
            }
            TeamCmd::Eval { request, paths } => {
                let candidates = super::reuse::reuse_candidates(&me);
                let mut prop = build_team_proposal("EVAL", &me, &request, &paths, Vec::new(), free_names(&candidates), now());
                prop["candidates"] = json!(candidates);
                println!("{}", format_team_preview(&prop));
            }
            // Comment (decision): owner 2026-12-29 (N100): work is handed out from the chat they talk to, so a background worker proposes no team of its own either
            TeamCmd::Propose { .. } if super::carry::is_worker() => {
                println!("  [TEAM REFUSED] a background worker proposes no team and opens no workers: tell your leader with @MESSAGE what the work needs, and it asks the user. Nothing was saved.");
            }
            TeamCmd::Propose { id, request, paths } => {
                let members = match block.iter().map(|l| parse_member_line(l)).collect::<Result<Vec<Value>, String>>() {
                    Ok(m) => m,
                    Err(e) => {
                        println!("  [TEAM REFUSED] {e}. Nothing was saved.");
                        continue;
                    }
                };
                if members.is_empty() {
                    println!("  [TEAM REFUSED] a proposal needs its members, or the user has nothing to read, adjust and approve: under the @TEAM propose line write one line each, '<new|reuse> <name> | <role> | <host> | <aim> | <files>', then @END_TEAM. Nothing was saved.");
                    continue;
                }
                let Growth { id, members, extends } = match team_growth(&load_team_record(), &me, &id, members) {
                    Ok(g) => g,
                    Err(e) => {
                        println!("  [TEAM REFUSED] {e}. Nothing was saved.");
                        continue;
                    }
                };
                // Comment (decision): owner 2026-12-24, asked for the second time whether a team was given first reads: the part was optional and its leader left it out, so a proposal without them is refused here
                let unread: Vec<String> = members.iter().filter(|m| strs(&m["prefetch"]).is_empty() && vtext(&m["no_prefetch"]).is_empty()).map(|m| vtext(&m["name"])).collect();
                if !unread.is_empty() {
                    println!("  [TEAM REFUSED] no first reads for {}: end that member's line with '| prefetch: <read> ; <read>', the @PROBE, @GREP and @XREF lines it needs first, from what you already know, or with '| prefetch: none, <reason>'. Nothing was saved.", unread.join(", "));
                    continue;
                }
                let candidates = super::reuse::reuse_candidates(&me);
                // Comment (decision): the owner had to ask twice which existing chats were looked at before new ones were proposed (2026-12-22), so the harness asks instead of a rule the leader may forget
                let missed: Vec<String> = members.iter().filter(|m| m["mode"] == "new" && vtext(&m["why"]).is_empty()).filter_map(|m| {
                    super::reuse::overlooked(&candidates, &strs(&m["paths"])).map(|(c, f)| format!("new {} takes {f}, which {} worked on: {}", vtext(&m["name"]), vtext(&c["session"]), super::reuse::candidate_line(c)))
                }).collect();
                if !missed.is_empty() {
                    println!("  [TEAM REFUSED] a free chat already knows files of a new member. Propose it as reuse, or add '| why: <reason>' to the member's line. Nothing was saved.");
                    missed.iter().for_each(|l| println!("    - {l}"));
                    continue;
                }
                let cl = claims();
                passed_over_lines(&me, &members, &cl).iter().for_each(|l| println!("{l}"));
                // Comment (decision): owner 2026-12-29: the refusal said "Release or reclaim those claims first" while the holder's record sat in another folder, so each line names that folder and the exact line that releases it
                let conflicts = conflict_lines(&me, &members, &cl);
                if !conflicts.is_empty() {
                    println!("  [TEAM REFUSED] another session already holds files proposed for a member (approval would refuse this as outdated). Release or reclaim those claims first, or narrow the member's files. Nothing was saved.");
                    conflicts.iter().for_each(|l| println!("    - {l}"));
                    continue;
                }
                let _lock = crate::engine::state_lock("team_propose")?;
                let mut rec = load_team_record();
                let mut prop = build_team_proposal(&id, &me, &request, &paths, members, free_names(&candidates), now());
                prop["candidates"] = json!(candidates);
                // Comment (decision): a chat that proposed a team opens its workers itself, each with its @PREFETCH block, so the page's approval only tells it to; the page's own launch starts a worker with nothing read
                prop["leader_opens"] = json!(true);
                prop["tell_leader"] = json!(true);
                prop["reason"] = json!("proposed by the leader");
                if let Some((root, names)) = &extends {
                    prop["extends"] = json!(root);
                    prop["reason"] = json!(format!("adds to the approved team '{root}', whose members stay as approved: {}", names.join(", ")));
                }
                println!("{}", format_team_preview(&prop));
                if let Some(o) = rec.get_mut("proposals").and_then(Value::as_object_mut) {
                    o.insert(id.clone(), prop);
                }
                save_team_record(&rec)?;
                let ws = std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
                if super::stubs::agent_mode() && super::desk::desk_available() && super::deskopen::desk_open(&me, &ws).map_or(false, |v| truthy(&v)) {
                    queue_proposal_for_desk(&me, &id, &ws);
                    println!("  [TEAM SAVED] proposal '{id}' waits for the user's y in the desk tab 'chat {me}' and on the web page's session tree; an answer in one place clears the other. Send no '@TEAM approve' for it, and open no worker before the approval: it reaches you in a later footer");
                } else {
                    println!("  [TEAM SAVED] proposal '{id}': the web page shows it on the session tree, where the user can edit, approve or reject it; without the page, send '@TEAM approve {id}' alone in a script, which shows its members in the desk tab for the user's y. Open no worker before the approval");
                }
            }
            TeamCmd::Drop { id, member } => {
                let _lock = crate::engine::state_lock("team_drop")?;
                let mut rec = load_team_record();
                let Some(prop) = rec.get_mut("proposals").and_then(|o| o.get_mut(&id)) else {
                    println!("  [TEAM REFUSED] no proposal '{id}' found");
                    continue;
                };
                if vtext(vget(prop, "status")) == "approved" {
                    println!("  [TEAM REFUSED] '{id}' is approved as it stands, and only the user changes an approved team; a worker that is done is closed with '@SESSION_END {member}'");
                    continue;
                }
                match drop_team_member(prop, &member) {
                    Ok(()) => {
                        let preview = format_team_preview(prop);
                        save_team_record(&rec)?;
                        println!("{preview}");
                    }
                    Err(e) => println!("  [TEAM REFUSED] {e}"),
                }
            }
            TeamCmd::Swap { id, member, mode } => {
                let _lock = crate::engine::state_lock("team_swap")?;
                let mut rec = load_team_record();
                let Some(prop) = rec.get_mut("proposals").and_then(|o| o.get_mut(&id)) else {
                    println!("  [TEAM REFUSED] no proposal '{id}' found");
                    continue;
                };
                if vtext(vget(prop, "status")) == "approved" {
                    println!("  [TEAM REFUSED] '{id}' is approved as it stands: send '@TEAM propose {id} | <request>' with the changed member's line, which the user reviews while the approved team goes on");
                    continue;
                }
                match swap_team_member_mode(prop, &member, &mode) {
                    Ok(()) => {
                        let preview = format_team_preview(prop);
                        save_team_record(&rec)?;
                        println!("{preview}");
                    }
                    Err(e) => println!("  [TEAM REFUSED] {e}"),
                }
            }
            TeamCmd::Withdraw(id) => {
                let _lock = crate::engine::state_lock("team_withdraw")?;
                let mut rec = load_team_record();
                match withdraw_in(&mut rec, &me, &id) {
                    Err(e) => println!("  [TEAM REFUSED] {e}. Nothing changed."),
                    Ok(()) => {
                        save_team_record(&rec)?;
                        let n = drop_desk_approvals(&me, &id);
                        println!("  [TEAM WITHDRAWN] '{id}' left the web page{}; open none of its members", if n > 0 { format!(" and its {n} waiting approval(s) left the desk tab") } else { String::new() });
                    }
                }
            }
            TeamCmd::Approve(id) => {
                if super::stubs::agent_mode() {
                    println!("  [TEAM REFUSED] '@TEAM approve {id}' requires user confirmation at the desk tab (@DESK) or manual terminal. Nothing changed.");
                    continue;
                }
                let _lock = crate::engine::state_lock("team_approve")?;
                let mut rec = load_team_record();
                let Some(prop) = rec.get_mut("proposals").and_then(|o| o.get_mut(&id)) else {
                    println!("  [TEAM REFUSED] no proposal '{id}' found");
                    continue;
                };
                println!("{}", format_team_preview(prop));
                let status = vtext(vget(prop, "status"));
                if status != "proposed" {
                    println!("  [TEAM REFUSED] proposal '{id}' is {status}, so there is nothing to approve");
                    continue;
                }
                let cl = claims();
                let lead = vtext(vget(prop, "leader"));
                passed_over_lines(&lead, vget(prop, "members").as_array().map(Vec::as_slice).unwrap_or(&[]), &cl).iter().for_each(|l| println!("{l}"));
                if let Some(why) = proposal_outdated(prop, &super::reuse::reuse_candidates(&lead), &cl.counting) {
                    println!("  [TEAM REFUSED] proposal '{id}' is outdated: {why}. Nothing was approved: its leader proposes it again with '@TEAM propose {id} | <request>'");
                    continue;
                }
                // Comment (invariant): the user's y covers the members they were shown; an edit on the page in between is never approved unseen
                if !block.is_empty() && block != member_lines(prop) {
                    println!("  [TEAM REFUSED] proposal '{id}' was changed after this approval was shown (its members now stand above), so nothing was approved: send '@TEAM approve {id}' again");
                    continue;
                }
                if std::io::stdin().is_terminal() && env("LLM_HARNESS_DESK_SESSION").map_or(true, |s| s.is_empty()) {
                    let ans = super::stubs::ask_line(&format!("Approve team proposal '{id}'? [y/N]: ")).unwrap_or_default();
                    if !["y", "yes"].contains(&ans.trim().to_lowercase().as_str()) {
                        println!("  [CANCELLED] team proposal '{id}' not approved");
                        continue;
                    }
                }
                let n = approve_team_proposal(prop)?;
                save_team_record(&rec)?;
                drop_desk_approvals(&vtext(&rec["proposals"][id.as_str()]["leader"]), &id);
                println!("  [TEAM APPROVED] '{id}' approved ({n} member(s)): its leader opens each new member with '@SPLIT <name> | <aim> | <files> | <brief> | run <host>' and its @PREFETCH block, a closed worker with '| reopen' in place of the run part, and tells each reused chat by @MESSAGE");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod approved_member_tests {
    use super::*;

    #[test]
    fn only_answers_to_this_leader_that_it_was_not_told_count() {
        let p = |leader: &str, status: &str, tell: bool| json!({"leader": leader, "status": status, "tell_leader": tell});
        let rec = json!({"proposals": {"A": p("lead", "approved", true), "B": p("lead", "rejected", true), "C": p("lead", "proposed", true), "D": p("lead", "approved", false), "E": p("other", "approved", true)}});
        let ids: Vec<String> = untold_answers(&rec, "lead").into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids, ["A", "B"]);
        assert!(untold_answers(&json!({}), "lead").is_empty());
    }

    #[test]
    fn a_grown_team_reviews_only_what_is_new_and_keeps_its_approval() {
        let m = |name: &str, aim: &str| json!({"name": name, "mode": "new", "role": "worker", "host": "claude-code", "aim": aim, "paths": []});
        let p = |status: &str, ms: Vec<Value>| json!({"leader": "lead", "status": status, "updated_at": 1.0, "members": ms});
        let mut rec = json!({"proposals": {"T": p("approved", vec![m("w1", "a"), m("w2", "b")]), "O": p("proposed", vec![m("x", "a")])}});
        let g = team_growth(&rec, "lead", "T", vec![m("w1", "a"), m("w2", "changed"), m("w3", "c")]).unwrap();
        assert_eq!((g.id.as_str(), g.extends.clone()), ("T-2", Some(("T".to_string(), vec!["w1".to_string(), "w2".to_string()]))));
        assert_eq!(g.members.iter().map(|m| vtext(&m["name"])).collect::<Vec<_>>(), ["w2", "w3"]);
        rec["proposals"]["T-2"] = p("proposed", vec![m("w3", "c")]);
        rec["proposals"]["T-2"]["extends"] = json!("T");
        for id in ["T", "T-2"] {
            assert_eq!(team_growth(&rec, "lead", id, vec![m("w3", "d")]).unwrap().id, "T-2", "an open addition is written over, not doubled");
        }
        rec["proposals"]["T-2"]["status"] = json!("approved");
        let g = team_growth(&rec, "lead", "T", vec![m("w4", "d")]).unwrap();
        assert_eq!((g.id.as_str(), g.extends.unwrap().1.len()), ("T-3", 3));
        assert!(team_growth(&rec, "lead", "T", vec![m("w1", "a")]).unwrap_err().contains("already approved"));
        assert!(team_growth(&rec, "other", "T", vec![m("w9", "a")]).unwrap_err().contains("session lead"));
        assert_eq!(team_growth(&rec, "lead", "O", vec![m("y", "a")]).unwrap(), Growth { id: "O".into(), members: vec![m("y", "a")], extends: None });
    }

    #[test]
    fn a_worker_gets_no_files_beyond_the_approved_ones() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let m = json!({"name": "w1", "paths": ["docs/**", "src/a.rs", "web/"]});
        assert!(unapproved_files(&m, &s(&["/docs/x/y.md", "src/a.rs#run", "web\\i.css", "docs/**"])).is_empty());
        assert_eq!(unapproved_files(&m, &s(&["src/a.rs", "src/b.rs", "docs2/x.md", "**"])), ["src/b.rs", "docs2/x.md", "**"]);
        assert_eq!(unapproved_files(&json!({"paths": []}), &s(&["a.txt"])), ["a.txt"]);
        assert!(unapproved_files(&json!({"name": "old"}), &s(&["a.txt"])).is_empty());
    }

    #[test]
    fn a_split_finds_the_newest_approved_member_of_its_own_leader() {
        let p = |leader: &str, status: &str, at: f64, role: &str| json!({"leader": leader, "status": status, "updated_at": at, "members": [{"name": "w1", "role": role, "skills": ["web-ui"]}]});
        let rec = json!({"proposals": {"A": p("lead", "approved", 1.0, "old"), "B": p("lead", "approved", 2.0, "page developer"), "C": p("lead", "proposed", 3.0, "unapproved"), "D": p("other", "approved", 4.0, "foreign")}});
        let m = approved_member_in(&rec, "lead", "w1").unwrap();
        assert_eq!(m["role"], "page developer");
        assert!(approved_member_in(&rec, "lead", "w2").is_none() && approved_member_in(&json!({}), "lead", "w1").is_none());
        let mut s = json!({"role": "worker"});
        member_facts(&m, &mut s);
        assert_eq!(s, json!({"role": "worker", "job": "page developer", "skills": ["web-ui"]}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Comment (invariant): leader PM-250: the desk folder is <git common dir>/llm_harness/desk, one for every worktree of the repo, and desk_items reads it by session without looking at the item's ws, so the page's team-done, run from any checkout, reaches a leader whose requests were queued from its own checkout
    #[test]
    fn clearing_reaches_the_leaders_waiting_approvals_queued_from_another_checkout() {
        use crate::engine::common::load_json;
        use crate::engine::r1::consts::{gset, gv, SHARED_DIR};
        use crate::engine::r2::desk::{desk_queue, desk_result_path};
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("harness-team-clear-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let (prev_sd, prev_net, prev_home) = (gv(&SHARED_DIR), std::env::var("LLM_HARNESS_DESK_NETWORK").ok(), std::env::var("LLM_HARNESS_HOME").ok());
        gset(&SHARED_DIR, &root.join("common").join("llm_harness").to_string_lossy());
        unsafe {
            std::env::set_var("LLM_HARNESS_DESK_NETWORK", "0");
            std::env::set_var("LLM_HARNESS_HOME", root.join("home"));
        }
        let leader_ws = root.join("leader-checkout").to_string_lossy().into_owned();
        let mine = desk_queue("lead", "@SESSION lead | x\n@TEAM approve team-3", &leader_ws);
        let other = desk_queue("lead", "@SESSION lead | x\n@TEAM approve team-4", &leader_ws);
        let plain = desk_queue("lead", "@SESSION lead | x\n@LIST_DIR /", &leader_ws);
        let someone = desk_queue("w2", "@SESSION w2 | x\n@TEAM approve team-3", &leader_ws);
        let dropped = drop_desk_approvals("lead", "team-3");
        let answered = |i: &Value| !load_json(std::path::Path::new(&desk_result_path(i)), Value::Null).is_null();
        let seen = (answered(&mine), answered(&other), answered(&plain), answered(&someone));
        let again = drop_desk_approvals("lead", "team-3");
        gset(&SHARED_DIR, &prev_sd);
        unsafe {
            match prev_net { Some(v) => std::env::set_var("LLM_HARNESS_DESK_NETWORK", v), None => std::env::remove_var("LLM_HARNESS_DESK_NETWORK") }
            match prev_home { Some(v) => std::env::set_var("LLM_HARNESS_HOME", v), None => std::env::remove_var("LLM_HARNESS_HOME") }
        }
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(dropped, 1, "the leader's one waiting approval of team-3 is cancelled, though it was queued from another checkout");
        assert_eq!(seen, (true, false, false, false), "only that request is answered: another proposal's, a plain script and another chat's stay waiting");
        assert_eq!(again, 0, "an answered request is not cancelled twice");
    }

    #[test]
    fn a_proposal_waits_in_its_leaders_desk_tab_once_and_an_answer_elsewhere_clears_it() {
        use crate::engine::r1::consts::{gset, gv, SHARED_DIR};
        use crate::engine::r2::desk::desk_pending;
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("harness-team-desk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("common").join("llm_harness")).unwrap();
        let (prev_sd, prev_net, prev_home) = (gv(&SHARED_DIR), std::env::var("LLM_HARNESS_DESK_NETWORK").ok(), std::env::var("LLM_HARNESS_HOME").ok());
        gset(&SHARED_DIR, &root.join("common").join("llm_harness").to_string_lossy());
        unsafe {
            std::env::set_var("LLM_HARNESS_DESK_NETWORK", "0");
            std::env::set_var("LLM_HARNESS_HOME", root.join("home"));
        }
        let member = parse_member_line("new docs-dev | developer | claude-code | write the docs | docs/ | prefetch: none, new files").unwrap();
        let saved = save_team_record(&json!({"proposals": {"team-5": {"id": "team-5", "leader": "lead", "status": "proposed", "members": [member]}}}));
        let ws = root.join("leader-checkout").to_string_lossy().into_owned();
        queue_proposal_for_desk("lead", "team-5", &ws);
        let first: Vec<String> = desk_pending("lead").iter().map(|i| vtext(vget(i, "script"))).collect();
        queue_proposal_for_desk("lead", "team-5", &ws);
        let again = desk_pending("lead").len();
        let dropped = drop_desk_approvals("lead", "team-5");
        let after = desk_pending("lead").len();
        gset(&SHARED_DIR, &prev_sd);
        unsafe {
            match prev_net { Some(v) => std::env::set_var("LLM_HARNESS_DESK_NETWORK", v), None => std::env::remove_var("LLM_HARNESS_DESK_NETWORK") }
            match prev_home { Some(v) => std::env::set_var("LLM_HARNESS_HOME", v), None => std::env::remove_var("LLM_HARNESS_HOME") }
        }
        let _ = std::fs::remove_dir_all(&root);
        assert!(saved.is_ok(), "{saved:?}");
        assert_eq!(first.len(), 1, "the proposal waits in the leader's desk tab with no '@TEAM approve' script sent");
        assert!(first[0].contains("@TEAM approve team-5") && first[0].contains("docs-dev") && first[0].contains("@SESSION lead"), "with its members, as the leader's: {}", first[0]);
        assert_eq!(again, 1, "proposed again, it replaces its older request rather than waiting twice");
        assert_eq!((dropped, after), (1, 0), "an answer on the page (team-done) or a withdraw clears it from the desk tab");
    }

    #[test]
    fn evaluate_distinguishes_solo_and_team() {
        let (mode, _) = evaluate_requirement("fix typo in login button", &["src/login.rs".into()], &[]);
        assert_eq!(mode, "solo");

        let (mode, reason) = evaluate_requirement(
            "build new web ui and backend api with docs",
            &["web/app.ts".into(), "server/api.rs".into(), "docs/spec.md".into()],
            &["old-ui".into()],
        );
        assert_eq!(mode, "team");
        assert!(reason.contains("reusable chat"));

        let (mode, _) = evaluate_requirement("split this into a team running in parallel", &[], &[]);
        assert_eq!(mode, "team");

        let (mode, reason) = evaluate_requirement(
            "add a new crate harness-watch for the file watcher; fix the footer's missing space; fix the scope refusal wording",
            &["rust/crates/harness-watch/src/lib.rs".into(), "rust/crates/harness-core/src/engine/r4/footer_body.rs".into(), "rust/crates/harness-core/src/engine/r2/scopechange.rs".into()],
            &[],
        );
        assert_eq!(mode, "team", "a new crate beside two small fixes is not one track: {reason}");
        assert!(reason.contains("3 separate parts") && reason.contains("rust/crates/harness-watch"), "{reason}");
        let (mode, _) = evaluate_requirement("fix the footer's missing space; and the wording of its next line", &["rust/crates/harness-core/src/engine/r4/footer_body.rs".into()], &[]);
        assert_eq!(mode, "solo", "two small fixes in one place stay one track");
    }

    #[test]
    fn reusable_chats_filters_busy_waiting_and_pending_review() {
        let now_ts = 10_000.0;
        let reg = json!({
            "lead": {"last_active": now_ts},
            "held": {"scope": {"paths": ["a.rs"]}, "last_active": 100.0},
            "handoff": {"handed_over": ["b.rs"], "last_active": 100.0},
            "waiter": {"waiting": [{"path": "c.rs"}], "last_active": 100.0},
            "msgwait": {"waiting_msg": {"mids": ["M-1"]}, "last_active": 100.0},
            "reviewing": {"last_active": 100.0},
            "recent": {"last_active": now_ts - 60.0},
            "idle-ok": {"last_active": now_ts - TEAM_IDLE_SECS - 1.0},
            "unclaimed-ok": {"unclaimed": true, "last_active": now_ts},
        });
        let pending = BTreeSet::from(["reviewing".to_string()]);
        assert_eq!(find_reusable_chats(&reg, "lead", &pending, now_ts), vec!["idle-ok", "unclaimed-ok"]);
    }

    #[test]
    fn proposal_drop_swap_approve_and_preview() {
        let members = vec![
            json!({"name": "w-ui", "role": "worker", "mode": "new", "host": "claude", "aim": "build UI", "paths": ["web/"]}),
            json!({"name": "w-docs", "role": "advisor", "mode": "reuse", "aim": "update spec", "paths": ["docs/"]}),
        ];
        let mut p = build_team_proposal(
            "T-1",
            "lead",
            "build web ui and update docs",
            &["web/a.ts".into(), "docs/spec.md".into()],
            members,
            vec!["old-docs".into()],
            100.0,
        );
        swap_team_member_mode(&mut p, "w-ui", "reuse").unwrap();
        assert_eq!(p["members"][0]["mode"], "reuse");
        assert!(swap_team_member_mode(&mut p, "w-ui", "bad").is_err());
        drop_team_member(&mut p, "w-docs").unwrap();
        assert_eq!(approve_team_proposal(&mut p).unwrap(), 1);
        assert_eq!(p["status"], "approved");

        let txt = format_team_preview(&p);
        assert!(txt.contains("TEAM PROPOSAL [T-1]") && txt.contains("w-ui [reuse (manual)]") && txt.contains("old-docs"));

        let solo = build_team_proposal("T-2", "lead", "fix typo", &["a.rs".into()], vec![], vec![], 100.0);
        assert!(format_team_preview(&solo).contains("mode: solo"));
    }

    #[test]
    fn a_member_given_a_privilege_as_its_role_is_refused_with_the_role_to_use() {
        let e = parse_member_line("new w2 | worker | claude-code | build it | src/a.rs").unwrap_err();
        assert!(e.contains("w2") && e.contains("developer"), "{e}");
        assert!(parse_member_line("new w2 | Advisor | claude-code | design it | docs/a.md").unwrap_err().contains("ui-advisor"));
        assert!(parse_member_line("new w2 | leader+worker | claude-code | lead | src/a.rs").is_err(), "a privilege inside a combination is refused too");
        for ok in ["developer", "leader", "UI developer", "translator", "cli-leader+developer"] {
            assert!(parse_member_line(&format!("new w2 | {ok} | claude-code | do it | src/a.rs")).is_ok(), "{ok} is a role");
        }
    }

    #[test]
    fn a_member_line_keeps_its_reason_skills_and_reads() {
        let line = "new ui-dev | ui developer | claude-code | the page | desk/ui.html | why: no chat did the page | skills: vue, css | prefetch: @PROBE /desk/ui.html | Lines | 1-40 ; @GREP nodesList | in desk/**";
        let m = parse_member_line(line).unwrap();
        assert_eq!(m["prefetch"], json!(["@PROBE /desk/ui.html | Lines | 1-40", "@GREP nodesList | in desk/**"]));
        assert_eq!((&m["why"], &m["skills"]), (&json!("no chat did the page"), &json!(["vue", "css"])));
        assert_eq!(member_lines(&json!({"members": [m]})), [line], "what the user approves is the line as it was proposed");
        assert!(parse_member_line("new a | developer | claude-code | x | y | z").is_err());
        assert!(parse_member_line("new a | developer | claude-code | x | y | prefetch: @RUN rm").is_err(), "a prefetch only reads");
        let none = "new a | developer | claude-code | x | y | prefetch: none, it starts from nothing";
        let m = parse_member_line(none).unwrap();
        assert_eq!((&m["prefetch"], &m["no_prefetch"]), (&json!([]), &json!("it starts from nothing")));
        assert_eq!(member_lines(&json!({"members": [m]})), [none]);
        assert_eq!(parse_member_line("new a | developer | claude-code | x | y").unwrap()["no_prefetch"], "", "a line that says nothing gives no reason");
    }

    #[test]
    fn a_proposal_is_outdated_when_a_reused_chat_is_gone_or_busy_since_or_its_files_are_held() {
        let c = |s: &str, busy: Value, usable: bool| json!({"session": s, "also": [], "busy": busy, "usable": usable});
        let m = |name: &str, mode: &str, path: &str| json!({"name": name, "mode": mode, "reuse_session": if mode == "reuse" { json!(name) } else { Value::Null }, "paths": [path]});
        let recent = json!("it was active in the last half hour");
        let prop = json!({"leader": "lead", "members": [m("old", "reuse", "docs/a.md"), m("w1", "new", "src/x.rs")], "candidates": [c("old", recent.clone(), true)]});
        let same = vec![c("old", recent.clone(), true)];
        let own_files = vec![("lead".to_string(), vec!["src/x.rs".to_string()]), ("old".to_string(), vec!["docs/a.md".to_string()])];
        assert_eq!(proposal_outdated(&prop, &same, &own_files), None, "as proposed, with files held only by its leader and by the member itself");
        assert!(held_conflicts("lead", prop["members"].as_array().unwrap(), &own_files).is_empty());
        let stale = vec![("old-sess".into(), vec!["src/x.rs".into()])];
        assert_eq!(held_conflicts("lead", prop["members"].as_array().unwrap(), &stale), vec!["src/x.rs of w1 is held by old-sess"]);
        assert!(proposal_outdated(&prop, &[], &[]).unwrap().contains("old is gone"));
        assert!(proposal_outdated(&prop, &[c("old", Value::Null, false)], &[]).unwrap().contains("old can no longer be woken"));
        assert!(proposal_outdated(&prop, &[c("old", json!("it waits for another chat"), true)], &[]).unwrap().contains("old is busy now: it waits for another chat"));
        let held = vec![("infra".to_string(), vec!["src/".to_string()])];
        assert_eq!(proposal_outdated(&prop, &same, &held).unwrap(), "src/x.rs of w1 is held by infra");
        let unsnapped = json!({"leader": "lead", "members": [m("old", "reuse", "docs/a.md")]});
        assert_eq!(proposal_outdated(&unsnapped, &[], &[]), None, "a proposal without a snapshot blocks nothing for its reused chats");
        let unknown = json!({"leader": "lead", "members": [m("old", "reuse", "docs/a.md")], "candidates": [c("other", Value::Null, true)]});
        assert_eq!(proposal_outdated(&unknown, &[], &[]), None, "a chat that was not known when it was proposed is not gone");
        let mine = vec![("w1".to_string(), vec!["src/x.rs".to_string()])];
        assert_eq!(proposal_outdated(&prop, &same, &mine), None, "a member's own open session holds its own files");
    }

    #[test]
    fn tree_master_never_blocks_a_proposal_while_other_shared_files_still_do() {
        let m = |name: &str, paths: &[&str]| json!({"name": name, "mode": "new", "paths": paths});
        let hold_tree = vec![("other".to_string(), vec!["docs/trees/tree_master.txt".to_string()])];
        let hold_docs = vec![("other".to_string(), vec!["docs/".to_string()])];
        let hold_both = vec![("other".to_string(), vec!["docs/trees/tree_master.txt".to_string(), "src/a.rs".to_string()])];
        assert!(held_conflicts("lead", &[m("w1", &["docs/trees/tree_master.txt"])], &hold_tree).is_empty());
        assert!(held_conflicts("lead", &[m("w1", &["/docs/trees/tree_master.txt", "docs/trees/tree_master.txt#Node > Path"])], &hold_docs).is_empty());
        assert!(held_conflicts("lead", &[m("w1", &["docs/"])], &hold_tree).is_empty());
        assert_eq!(held_conflicts("lead", &[m("w1", &["docs/trees/tree_master.txt", "src/a.rs"])], &hold_both), vec!["src/a.rs of w1 is held by other"]);
        let hold_other_shared = vec![("other".to_string(), vec!["docs/backlog.md".to_string(), "CHANGELOG.md".to_string()])];
        assert_eq!(held_conflicts("lead", &[m("w1", &["docs/backlog.md"])], &hold_other_shared), vec!["docs/backlog.md of w1 is held by other"]);
        assert_eq!(held_conflicts("lead", &[m("w1", &["CHANGELOG.md"])], &hold_other_shared), vec!["CHANGELOG.md of w1 is held by other"]);
    }

    #[test]
    fn duplicate_claims_across_checkouts_list_each_held_file_once() {
        let members = vec![json!({"name": "w2", "mode": "new", "paths": ["r2/sessions.rs"]})];
        let dup_holders = vec![
            ("w1".to_string(), vec!["r2/sessions.rs".to_string()]),
            ("w1".to_string(), vec!["r2/sessions.rs".to_string()]),
        ];
        assert_eq!(held_conflicts("lead", &members, &dup_holders), vec!["r2/sessions.rs of w2 is held by w1"]);
        let prop = json!({"leader": "lead", "members": &members});
        assert_eq!(proposal_outdated(&prop, &[], &dup_holders).as_deref(), Some("r2/sessions.rs of w2 is held by w1"));
        let mut folders = std::collections::BTreeMap::new();
        folders.insert("w1".to_string(), "/proj".to_string());
        let cl = Claims {
            counting: dup_holders,
            passed: vec![
                ("w1".to_string(), vec!["r2/sessions.rs".to_string()], "gone".to_string()),
                ("w1".to_string(), vec!["r2/sessions.rs".to_string()], "gone".to_string()),
            ],
            folders,
        };
        assert_eq!(conflict_lines("lead", &members, &cl).len(), 1);
        assert_eq!(passed_over_lines("lead", &members, &cl).len(), 1);
    }

    #[test]
    fn an_old_claim_passes_over_only_when_its_worker_is_gone_and_left_nothing() {
        let w = |state: &str, pid: Value| json!({"leader": "lead", "state": state, "pid": pid, "worktree": "/w/port-r1", "branch": "swarm/lead/port-r1"});
        let idle = json!({"scope": {"paths": ["r1/run.rs"]}});
        let gone = w("running", json!(4242));
        let why = claim_passed_over(&idle, Some(&gone), Some(false), Some(false), Some(0)).expect("a gone worker with nothing left passes over");
        assert!(why.contains("/w/port-r1 is gone") && why.contains("swarm/lead/port-r1 holds nothing unmerged"), "{why}");
        assert!(claim_passed_over(&idle, Some(&w("closed", Value::Null)), Some(false), None, Some(0)).is_some(), "a closed worker with no process");
        assert_eq!(claim_passed_over(&idle, Some(&gone), Some(true), Some(false), Some(0)), None, "its worktree folder is still there");
        assert_eq!(claim_passed_over(&idle, Some(&gone), Some(false), Some(true), Some(0)), None, "its process still runs: a living session");
        assert_eq!(claim_passed_over(&idle, Some(&w("paused", Value::Null)), Some(false), None, Some(0)), None, "a paused worker");
        assert_eq!(claim_passed_over(&idle, Some(&gone), Some(false), Some(false), Some(2)), None, "its branch holds unmerged commits");
        for (k, v) in [("waiting", json!([{"path": "a"}])), ("wait", json!({"id": "M-1"})), ("brake", json!({"from": "x"}))] {
            let mut rec = idle.clone();
            rec[k] = v;
            assert_eq!(claim_passed_over(&rec, Some(&gone), Some(false), Some(false), Some(0)), None, "a session with {k}");
        }
        assert_eq!(claim_passed_over(&idle, Some(&gone), None, Some(false), Some(0)), None, "its folder could not be checked");
        assert_eq!(claim_passed_over(&idle, Some(&gone), Some(false), None, Some(0)), None, "its process could not be checked");
        assert_eq!(claim_passed_over(&idle, Some(&gone), Some(false), Some(false), None), None, "its branch could not be read");
        assert_eq!(claim_passed_over(&idle, Some(&w("running", Value::Null)), Some(false), None, Some(0)), None, "running with no process on record");
        assert_eq!(claim_passed_over(&idle, None, Some(false), Some(false), Some(0)), None, "not a worker on the roster");
        assert_eq!(claim_passed_over(&idle, Some(&json!({"state": "closed"})), Some(false), None, Some(0)), None, "no worktree or branch on record");
    }

    #[test]
    fn a_passed_over_claim_is_named_with_its_folder_and_the_line_that_releases_it() {
        let members = vec![json!({"name": "runs-developer", "mode": "new", "paths": ["r1/run.rs"]})];
        let cl = Claims { counting: vec![], passed: vec![("port-r1".into(), vec!["r1/".into()], "its worktree /w is gone".into())], folders: [("port-r1".to_string(), "/proj.readme".to_string())].into_iter().collect() };
        let lines = passed_over_lines("lead", &members, &cl);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("r1/run.rs of runs-developer is held by port-r1") && lines[0].contains("its worktree /w is gone") && lines[0].contains("/proj.readme") && lines[0].contains("'@DESK --release port-r1'"), "{}", lines[0]);
        assert!(passed_over_lines("lead", &[json!({"name": "x", "mode": "new", "paths": ["docs/a.md"]})], &cl).is_empty(), "a claim on other files is not mentioned");
    }

    #[test]
    fn open_proposals_come_newest_first_with_their_mark_and_without_the_snapshot() {
        let p = |status: &str, at: f64, members: Value| json!({"mode": "team", "status": status, "updated_at": at, "members": members, "candidates": []});
        let rec = json!({"proposals": {"A": p("proposed", 1.0, json!([{}])), "B": p("proposed", 3.0, json!([{}])), "C": p("approved", 5.0, json!([{}])), "D": p("proposed", 4.0, json!([]))}});
        let got = open_in(&rec, &|p| if p["updated_at"] == 3.0 { Some("x is gone".into()) } else { None });
        assert_eq!(got.iter().map(|v| vtext(&v["id"])).collect::<Vec<_>>(), ["B", "A"]);
        assert_eq!((&got[0]["outdated"], &got[1]["outdated"]), (&json!("x is gone"), &Value::Null));
        assert!(got.iter().all(|v| v.get("candidates").is_none()));
    }

    #[test]
    fn a_desk_request_is_known_by_the_proposal_it_approves_and_only_its_leader_withdraws() {
        assert_eq!(approves_in("@SESSION a | b\n@TEAM approve T-1\nnew w | worker | claude-code | x | y\n@END_TEAM\n  @TEAM approve T-2"), ["T-1", "T-2"]);
        assert!(approves_in("@TEAM propose T-1 | r\n@TEAM show T-1").is_empty());
        assert_eq!(parse_team_cmd("withdraw T-1"), Ok(TeamCmd::Withdraw("T-1".into())));
        let mut rec = json!({"proposals": {"T": {"leader": "lead", "status": "proposed", "tell_leader": true}, "A": {"leader": "lead", "status": "approved"}, "P": {"leader": "", "status": "proposed"}}});
        assert!(withdraw_in(&mut rec, "other", "T").unwrap_err().contains("only its leader"));
        assert!(withdraw_in(&mut rec, "lead", "P").unwrap_err().contains("the web page"));
        assert!(withdraw_in(&mut rec, "lead", "A").unwrap_err().contains("nothing to withdraw"));
        assert!(withdraw_in(&mut rec, "lead", "X").unwrap_err().contains("no proposal"));
        withdraw_in(&mut rec, "lead", "T").unwrap();
        assert_eq!((&rec["proposals"]["T"]["status"], &rec["proposals"]["T"]["tell_leader"]), (&json!("withdrawn"), &json!(false)));
    }

    #[test]
    fn team_record_round_trips() {
        let dir = std::env::temp_dir().join(format!("lh_team_test_{}", std::process::id()));
        let path = dir.join("team.json");
        let rec = json!({"proposals": {"T-1": {"leader": "lead", "status": "approved", "members": [{}]}}});
        save_team_record_at(&path, &rec).unwrap();
        let loaded = load_team_record_at(&path);
        assert_eq!(loaded["proposals"]["T-1"]["status"], "approved");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_team_cmd_variants_and_approve_detection() {
        assert_eq!(parse_team_cmd(""), Ok(TeamCmd::List));
        assert_eq!(parse_team_cmd("list"), Ok(TeamCmd::List));
        assert_eq!(parse_team_cmd("show T-1"), Ok(TeamCmd::Show("T-1".into())));
        assert_eq!(parse_team_cmd("approve T-1"), Ok(TeamCmd::Approve("T-1".into())));
        assert_eq!(
            parse_team_cmd("eval build web ui and api | web/, api/"),
            Ok(TeamCmd::Eval { request: "build web ui and api".into(), paths: vec!["web/".into(), "api/".into()] })
        );
        assert_eq!(
            parse_team_cmd("propose T-2 | add docs and tests | docs/, tests/"),
            Ok(TeamCmd::Propose { id: "T-2".into(), request: "add docs and tests".into(), paths: vec!["docs/".into(), "tests/".into()] })
        );
        assert_eq!(parse_team_cmd("drop T-2 | w-ui"), Ok(TeamCmd::Drop { id: "T-2".into(), member: "w-ui".into() }));
        assert_eq!(
            parse_team_cmd("swap T-2 | w-ui | reuse"),
            Ok(TeamCmd::Swap { id: "T-2".into(), member: "w-ui".into(), mode: "reuse".into() })
        );
        assert!(parse_team_cmd("bogus").is_err());
        assert!(team_has_approve(&json!({"team": ["approve T-1"]})));
        assert!(!team_has_approve(&json!({"team": ["eval fix typo"]})));
    }
}
