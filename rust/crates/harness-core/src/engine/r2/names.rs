// /llm_harness/rust/crates/harness-core/src/engine/r2/names.rs
//! Session names (docs/specs/team-and-roles.md 1c): the one place that cleans and checks a name, so `+` joins parts (`ui+backend-developer`) instead of each caller's copy of the old pattern turning it into `-`.

use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

/// The longest name kept; longer ones are refused, never cut, so two long names cannot end up the same.
pub const NAME_MAX: usize = 64;

/// A session name as the harness keeps it: each run of characters other than letters, digits, '_', '.', '-' and '+' becomes one '-', a '+' with '-' around it becomes a bare '+', a run of '+' becomes one, and '-' or '+' at either end go.
pub fn clean_session_name(s: &str) -> String {
    static BAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^A-Za-z0-9_.+-]+").unwrap());
    static JOIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[-+]*\+[-+]*").unwrap());
    let s = BAD.replace_all(s.trim(), "-");
    let s = JOIN.replace_all(&s, "+");
    s.trim_matches(|c| c == '-' || c == '+').to_string()
}

/// The cleaned name, or why it cannot be a session's name.
pub fn check_session_name(s: &str) -> Result<String, String> {
    let n = clean_session_name(s);
    if n.is_empty() {
        return Err(format!("'{}' has no letter or digit to make a session name from", s.trim()));
    }
    if n.chars().count() > NAME_MAX {
        return Err(format!("'{n}' is longer than {NAME_MAX} characters; a shorter name says the same"));
    }
    Ok(n)
}

/// One part of a name (an area word or a role): lowercase, with anything but letters and digits as '_', so '-' is left to split the area from the roles and '+' to join parts.
pub fn name_part(s: &str) -> String {
    static NON: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-z0-9]+").unwrap());
    NON.replace_all(&s.trim().to_lowercase(), "_").trim_matches('_').to_string()
}

fn texts(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => s.split([',', '+']).map(str::to_string).collect(),
        Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        _ => vec![],
    }
}

fn dedup(parts: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for p in parts.into_iter().map(|p| name_part(&p)).filter(|p| !p.is_empty()) {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

/// The roles a session record holds, in order: each job's role ('jobs', or an older 'job' as a list of one), else 'roles' without the bare privileges worker and advisor, which every session has and which say nothing of its work; 'worker' given as a role reads as 'developer'.
pub fn record_roles(rec: &Value) -> Vec<String> {
    let jobs: Vec<Value> = match (rec.get("jobs"), rec.get("job")) {
        (Some(Value::Array(a)), _) => a.clone(),
        (_, Some(j)) if j.is_object() => vec![j.clone()],
        // Comment (invariant): r3/roledirs.rs and r2/team.rs record the job as plain text ("job": "qa"), so today's sessions are checked by it
        (_, Some(Value::String(s))) if !s.trim().is_empty() => vec![serde_json::json!({"role": s})],
        _ => vec![],
    };
    // Comment (decision): docs/specs/team-and-roles.md 1: a privilege is never a role, and worker is pointed to developer; no role is refused or bent for being unknown
    let from_jobs = dedup(jobs.iter().flat_map(|j| if j.is_string() { texts(j) } else { texts(j.get("role").unwrap_or(&Value::Null)) }).map(|r| if name_part(&r) == "worker" { "developer".to_string() } else { r }));
    if !from_jobs.is_empty() {
        return from_jobs;
    }
    dedup(texts(rec.get("roles").unwrap_or(&Value::Null)).into_iter().filter(|r| !matches!(name_part(r).as_str(), "worker" | "advisor")))
}

/// The area a session record holds: free words, a list or a text split at ',' or '+'.
pub fn record_area(rec: &Value) -> Vec<String> {
    dedup(texts(rec.get("area").unwrap_or(&Value::Null)))
}

/// The name the record's area and roles give: '<area>-<role>', each side's parts joined with '-'; None while either is missing.
pub fn suggest_name(area: &[String], roles: &[String]) -> Option<String> {
    if area.is_empty() || roles.is_empty() {
        return None;
    }
    Some(format!("{}-{}", area.join("-"), roles.join("-")))
}

/// (area parts, role parts) of a name in the form '<area>-<role>': the roles follow its last '-'.
pub fn name_parts(name: &str) -> Option<(Vec<String>, Vec<String>)> {
    let (a, r) = name.rsplit_once('-')?;
    let split = |s: &str| dedup(s.split('+').map(str::to_string));
    let (a, r) = (split(a), split(r));
    if a.is_empty() || r.is_empty() { None } else { Some((a, r)) }
}

fn sorted_parts(v: &[String]) -> Vec<String> {
    let mut out = v.to_vec();
    out.sort();
    out
}

fn dash_splits(name: &str) -> Vec<(&str, &str)> {
    name.match_indices('-').filter_map(|(i, _)| {
        let (a, r) = (&name[..i], &name[i + 1..]);
        if a.is_empty() || r.is_empty() { None } else { Some((a, r)) }
    }).collect()
}

fn role_side_matches(role_side: &str, roles: &[String]) -> bool {
    let want = sorted_parts(roles);
    let raw: Vec<String> = role_side.split(['-', '+']).map(name_part).filter(|p| !p.is_empty()).collect();
    if raw.len() == roles.len() && sorted_parts(&dedup(raw)) == want {
        return true;
    }
    // Comment (decision): a multi-word role like ui_advisor may be spelled with '-' ('a-ui-advisor'), so the whole role side also counts when it equals the one role
    roles.len() == 1 && name_part(role_side) == roles[0]
}

fn area_side_matches(area_side: &str, area: &[String]) -> bool {
    let want = sorted_parts(area);
    let by_plus = sorted_parts(&dedup(area_side.split('+').map(str::to_string)));
    if by_plus == want {
        return true;
    }
    sorted_parts(&dedup(area_side.split(['-', '+']).map(str::to_string))) == want
}

/// Whether a name says the recorded area and roles, in any order of their parts, joined with '-' or '+'.
pub fn name_fits(name: &str, area: &[String], roles: &[String]) -> bool {
    if area.is_empty() || roles.is_empty() {
        return false;
    }
    dash_splits(name).into_iter().any(|(a, r)| area_side_matches(a, area) && role_side_matches(r, roles))
}

/// What the owner's n was given against: the area and roles at that time, so the check speaks again only once they change.
pub fn name_check_key(area: &[String], roles: &[String]) -> String {
    let mut a = area.to_vec();
    let mut r = roles.to_vec();
    a.sort();
    r.sort();
    format!("{}|{}", a.join("+"), r.join("+"))
}

/// Records the owner's n on the record of session `name`: the check stays quiet until its roles or area change (a recorded area replacing the one taken from the name counts as a change).
pub fn silence_name_check(rec: &mut Value, name: &str) {
    let roles = record_roles(rec);
    let key = name_check_key(&check_area(name, rec, &roles).0, &roles);
    if let Some(o) = rec.as_object_mut() {
        o.insert("name_check_off".into(), Value::String(key));
    }
}

/// The area a name is judged by: the recorded one (true), else the words of the name that are not its roles (false), so a session that recorded no area yet is still checked.
pub fn check_area(name: &str, rec: &Value, roles: &[String]) -> (Vec<String>, bool) {
    let recorded = record_area(rec);
    if !recorded.is_empty() {
        return (recorded, true);
    }
    (dedup(name.split(['-', '+']).map(str::to_string)).into_iter().filter(|w| !roles.contains(w)).collect(), false)
}

fn role_side_fits(name: &str, roles: &[String]) -> bool {
    if roles.is_empty() {
        return false;
    }
    // Comment (decision): owner 2026-12-29: a name that already holds every role joined with '-' or '+' (such as 'a-leader-developer' or 'a-leader+developer') fits and gives no NAME CHECK line
    dash_splits(name).into_iter().any(|(a, r)| !dedup(a.split(['-', '+']).map(str::to_string)).is_empty() && role_side_matches(r, roles))
}

/// The command that puts the rename question to the owner: '@SESSION_NAME <new> | <why>' in a script, answered y or n in the desk tab or on the page in auto-shell (`agent`) and at the terminal in manual chat.
pub fn rename_command(new: &str, agent: bool) -> String {
    format!("put '@SESSION_NAME {new} | <why>' in your next script (the owner answers y or n {})", if agent { "in the desk tab" } else { "at the terminal" })
}

fn rename_ask(rec: &Value) -> Option<&Value> {
    rec.get("rename").filter(|r| r.get("to").is_some_and(|t| t.is_string()))
}

/// The footer line telling a chat to ask the owner for a new name now, with the name and the command, or None: when the name says its roles (and its recorded area), while no role is recorded, after the owner's n for the same roles and area, and once the owner's y waits to be applied.
pub fn name_check_line(name: &str, rec: &Value, busy: bool, agent: bool) -> Option<String> {
    let roles = record_roles(rec);
    if roles.is_empty() {
        return None;
    }
    if let Some(r) = rename_ask(rec) {
        let to = r["to"].as_str().unwrap_or_default();
        return if r.get("approved").and_then(|v| v.as_bool()) == Some(true) {
            None
        } else {
            Some(format!("NAME CHECK: renaming '{name}' to '{to}' waits for the owner's y or n"))
        };
    }
    let (area, recorded) = check_area(name, rec, &roles);
    let fits = if recorded { name_fits(name, &area, &roles) } else { role_side_fits(name, &roles) };
    if fits || rec.get("name_check_off").and_then(|v| v.as_str()) == Some(name_check_key(&area, &roles).as_str()) {
        return None;
    }
    let area_words = if area.is_empty() { vec!["<area>".to_string()] } else { area.clone() };
    let suggested = suggest_name(&area_words, &roles)?;
    // Comment (decision): owner 2026-12-24 (PM-286): the line shows on every run until the owner answers, also while work is unmerged; only applying a y waits for the merge
    let wait = if busy { "; this session has unmerged work or a run in progress, so a y is applied once that work is merged" } else { "" };
    Some(format!(
        "NAME CHECK (shown on every run until the owner answers): the name '{name}' does not say this session's work (roles: {}; area: {}{}), so a wrong name drifts from the workflow: ask the owner now, without waiting to be told, to rename it to '{suggested}' (or a better <area>-<role> name): {}; a y renames it and '{name}' stays an alias that still receives messages, an n keeps '{name}' until the roles or the area change{wait}",
        roles.join(", "),
        area.join(", "),
        if recorded { "" } else { ", taken from the name until one is recorded" },
        rename_command(&suggested, agent)
    ))
}

/// The session that holds a name, as its own name or as one of its older names ('aliases'); an alias is never given to another session.
pub fn name_holder(reg: &Value, name: &str) -> Option<String> {
    let o = reg.as_object()?;
    if o.contains_key(name) {
        return Some(name.to_string());
    }
    o.iter()
        .find(|(_, r)| texts(r.get("aliases").unwrap_or(&Value::Null)).iter().any(|a| a.eq_ignore_ascii_case(name)))
        .map(|(k, _)| k.clone())
}

/// Every name a session answers to: its own and its older ones, so messages and waits addressed to an old name still reach it.
pub fn answers_to(rec: &Value, me: &str) -> Vec<String> {
    let mut v = vec![me.to_string()];
    v.extend(texts(rec.get("aliases").unwrap_or(&Value::Null)).into_iter().filter(|a| a != me));
    v
}

/// Moves a session's record in the registry to its new name: the old name joins its aliases, and the other records' hand-outs, inherited work and waits that name it follow.
pub fn rename_in_registry(reg: &mut Value, old: &str, new: &str) -> Result<String, String> {
    let new = check_session_name(new)?;
    if new == old {
        return Err(format!("the session is already named '{new}'"));
    }
    match name_holder(reg, &new) {
        Some(h) if h != old => return Err(format!("'{new}' is held by session {h} (as its name or an older one)")),
        _ => {}
    }
    let mut rec = reg.as_object_mut().and_then(|o| o.remove(old)).ok_or_else(|| format!("no session named '{old}'"))?;
    let mut aliases: Vec<String> = texts(rec.get("aliases").unwrap_or(&Value::Null)).into_iter().filter(|a| *a != new).collect();
    if !aliases.iter().any(|a| a == old) {
        aliases.push(old.to_string());
    }
    if let Some(o) = rec.as_object_mut() {
        o.insert("aliases".into(), serde_json::json!(aliases));
        o.remove("name_check_off");
        o.remove("rename");
    }
    let o = reg.as_object_mut().ok_or("the session registry is not an object")?;
    for orec in o.values_mut() {
        // Comment (invariant): the session tree hangs a session under its 'created_by', so a leader's rename must follow there too, or its running worker shows as split off by a session that has ended
        if orec.get("created_by").and_then(Value::as_str) == Some(old) {
            orec["created_by"] = Value::String(new.clone());
        }
        for (list, field) in [("inherited", "from"), ("delegated", "to"), ("waiting", "owner"), ("borrowed", "from")] {
            if let Some(a) = orec.get_mut(list).and_then(|v| v.as_array_mut()) {
                for item in a.iter_mut().filter(|i| i[field] == old) {
                    item[field] = Value::String(new.clone());
                }
            }
        }
        if orec.get("lent").and_then(|v| v.get("to")).and_then(Value::as_str) == Some(old) {
            orec["lent"]["to"] = Value::String(new.clone());
        }
        if orec.get("brake").and_then(|v| v.get("from")).and_then(Value::as_str) == Some(old) {
            orec["brake"]["from"] = Value::String(new.clone());
        }
    }
    o.insert(new.clone(), rec);
    Ok(new)
}

/// The chat's @SESSION_NAME: records the question on the session as 'rename': {to, why, at} (what the desk tab and the page show until the owner answers); refused when the name is held by another session, as its name or an older one.
pub fn ask_rename(reg: &mut Value, me: &str, new: &str, why: &str, at: f64) -> Result<String, String> {
    let want = check_session_name(new)?;
    if want == me {
        return Err(format!("the session is already named '{want}'"));
    }
    match name_holder(reg, &want) {
        Some(h) if h != me => return Err(format!("'{want}' is held by session {h} (as its name or an older one)")),
        _ => {}
    }
    let rec = reg.get_mut(me).ok_or_else(|| format!("no session named '{me}'"))?;
    rec["rename"] = serde_json::json!({"to": want, "why": why.trim(), "at": at});
    Ok(want)
}

/// What the owner's answer to the asked rename does: n drops the question and quiets the check for these roles and area; y renames now, or, while `busy`, marks it approved until the work is merged. Ok(Some(new)) when the record moved.
pub fn answer_name_question(reg: &mut Value, me: &str, yes: bool, busy: bool) -> Result<Option<String>, String> {
    let rec = reg.get_mut(me).ok_or_else(|| format!("no session named '{me}'"))?;
    let to = rename_ask(rec).and_then(|r| r["to"].as_str()).map(str::to_string).ok_or_else(|| format!("no rename of '{me}' waits for an answer"))?;
    if !yes {
        if let Some(o) = rec.as_object_mut() {
            o.remove("rename");
        }
        silence_name_check(rec, me);
        return Ok(None);
    }
    if busy {
        rec["rename"]["approved"] = Value::Bool(true);
        return Ok(None);
    }
    rename_in_registry(reg, me, &to).map(Some)
}

/// The approved name a session takes once it is no longer busy (then: apply_name_answer(me, true, false)).
pub fn due_rename(rec: &Value, busy: bool) -> Option<String> {
    let r = rename_ask(rec)?;
    if busy || r.get("approved").and_then(|v| v.as_bool()) != Some(true) {
        return None;
    }
    r["to"].as_str().map(str::to_string)
}

fn with_registry<T>(by: &str, f: impl FnOnce(&mut Value) -> Result<T, String>) -> Result<T, String> {
    let _lock = crate::engine::r2::state_lock(by)?;
    let path = crate::engine::r2::sessions_path();
    let mut reg = crate::engine::common::load_json(std::path::Path::new(&path), serde_json::json!({}));
    let out = f(&mut reg)?;
    let _ = crate::engine::common::save_json(std::path::Path::new(&path), &reg);
    Ok(out)
}

/// Records the chat's question on disk (ask_rename); returns the cleaned name to put to the owner.
pub fn record_rename_ask(me: &str, new: &str, why: &str) -> Result<String, String> {
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    with_registry("record_rename_ask", |reg| ask_rename(reg, me, new, why, at))
}

/// Applies the owner's answer on disk: the registry under the state lock, then, after a rename, the session's grants, history, notes and verdicts follow it (merge_sessions finds no record left under the old name, so it moves only those). Returns what to print.
pub fn apply_name_answer(me: &str, yes: bool, busy: bool) -> Result<String, String> {
    let renamed = with_registry("apply_name_answer", |reg| answer_name_question(reg, me, yes, busy))?;
    Ok(match renamed {
        Some(n) => {
            crate::engine::r3::merge_sessions(me, &n)?;
            let carried = carry_everything(me, &n);
            format!("[RENAMED] session {me} is now {n} (the owner's y; carried: {}); '{me}' stays its alias and still receives messages: send @SESSION {n} from now on", if carried.is_empty() { "the record, scope, grants, history, notes, verdicts and waits".to_string() } else { format!("the record, scope, grants, history, notes, verdicts, waits, {}", carried.join(", ")) })
        }
        None if yes => format!("[RENAME APPROVED] {me} takes its new name once its unmerged work is merged"),
        None => format!("[NAME KEPT] {me} keeps its name (the owner's n) until its roles or area change"),
    })
}

/// Moves this project's trust to the new name in trust.json's data: the entry of this folder (`here`) whose session is `old`, and every swarm worker's 'worker_of' that names `old` as its leader here. -> how many entries changed.
pub fn carry_trust(data: &mut Value, here: &str, old: &str, new: &str) -> usize {
    let mut n = 0;
    for (k, e) in data.as_object_mut().into_iter().flatten() {
        if k == here && e.get("session").and_then(Value::as_str) == Some(old) {
            e["session"] = Value::String(new.into());
            n += 1;
        }
        if let Some(w) = e.get_mut("worker_of").filter(|w| w.get("key").and_then(Value::as_str) == Some(here) && w.get("session").and_then(Value::as_str) == Some(old)) {
            w["session"] = Value::String(new.into());
            n += 1;
        }
    }
    n
}

/// Moves the contracts a session set ('by') or opened ('opener') to its new name. -> how many changed.
pub fn carry_contracts(cs: &mut Value, old: &str, new: &str) -> usize {
    let mut n = 0;
    for c in cs.as_object_mut().into_iter().flatten().map(|(_, c)| c).filter(|c| c.is_object()) {
        for f in ["by", "opener"] {
            if c.get(f).and_then(Value::as_str) == Some(old) {
                c[f] = Value::String(new.into());
                n += 1;
            }
        }
    }
    n
}

/// Moves a swarm worker's roster entry (swarm.json, keyed by worker name) and the 'leader' of its workers to the new name. -> whether anything changed.
pub fn carry_roster(roster: &mut Value, old: &str, new: &str) -> bool {
    let Some(o) = roster.as_object_mut() else { return false };
    let mut changed = false;
    if !o.contains_key(new) {
        if let Some(w) = o.remove(old) {
            o.insert(new.to_string(), w);
            changed = true;
        }
    }
    for w in o.values_mut() {
        if w.get("leader").and_then(Value::as_str) == Some(old) {
            w["leader"] = Value::String(new.into());
            changed = true;
        }
    }
    changed
}

/// What a rename cannot carry, named in the question before the owner answers: a swarm worker's git branch and worktree folder (git cannot rename them while its chat runs there) and its run log.
pub fn rename_leaves(old: &str, roster: &Value) -> Vec<String> {
    let Some(w) = roster.get(old).filter(|w| w.is_object()) else { return vec![] };
    let mut v = vec![];
    let br = w.get("branch").and_then(Value::as_str).unwrap_or_default();
    if !br.is_empty() {
        v.push(format!("its branch {br}"));
    }
    let wt = w.get("worktree").and_then(Value::as_str).unwrap_or_default();
    if !wt.is_empty() {
        v.push(format!("its folder {wt}"));
    }
    v.push(format!("its run log swarm/{old}.log"));
    v
}

/// The question put to the owner (terminal, desk tab or page): the rename, the reason, what moves and what keeps the old name.
pub fn rename_question(me: &str, to: &str, why: &str) -> String {
    let roster = crate::engine::common::load_json(std::path::Path::new(&crate::engine::r2::swarm_path()), serde_json::json!({}));
    let leaves = rename_leaves(me, &roster);
    format!(
        "Rename session {me} to {to}?{} Its record, scope, grants, history, notes, verdicts, waits, contracts, trust, git holder, listener and desk tab move to the new name, and '{me}' stays an alias that still receives messages.{}",
        if why.trim().is_empty() { String::new() } else { format!(" Why: {}.", why.trim()) },
        if leaves.is_empty() { String::new() } else { format!(" These keep the old name: {}.", leaves.join(", ")) }
    )
}

/// Readdresses the messages that wait for `old`: each receipt kept under the old name moves to the new one (unless the new one has its own), and a 'to' of the old name follows. -> how many messages changed.
pub fn carry_messages(store: &mut Value, old: &str, new: &str) -> usize {
    let mut n = 0;
    for m in store.get_mut("msgs").and_then(Value::as_array_mut).into_iter().flatten() {
        let mut hit = false;
        if let Some(rc) = m.get_mut("receipts").and_then(Value::as_object_mut) {
            if !rc.contains_key(new) {
                if let Some(r) = rc.remove(old) {
                    rc.insert(new.to_string(), r);
                    hit = true;
                }
            }
        }
        if m.get("to").and_then(Value::as_str) == Some(old) {
            m["to"] = Value::String(new.into());
            hit = true;
        }
        n += hit as usize;
    }
    n
}

/// Readdresses the bus events sent to `old`. -> how many changed.
pub fn carry_events(log: &mut Value, old: &str, new: &str) -> usize {
    let mut n = 0;
    for e in log.get_mut("events").and_then(Value::as_array_mut).into_iter().flatten() {
        if e.get("to").and_then(Value::as_str) == Some(old) {
            e["to"] = Value::String(new.into());
            n += 1;
        }
    }
    n
}

/// A run's @SESSION naming an older name of a renamed session: None when the name is no one's alias; Ok(new name) when the run comes from that session's own chat (`hid`, its host session id; two manual-chat runs, which have none, count as the same chat), which goes on under the new name; Err(why) for any other chat, which is refused the name.
pub fn alias_claim(reg: &Value, asked: &str, hid: &str) -> Option<Result<String, String>> {
    if asked.is_empty() {
        return None;
    }
    if let Some(left) = reg.get(asked) {
        // Comment (workaround): a run that was going when the owner answered y at the desk saves its session under the old name again (2026-12-29); that leftover has no trust and no role, so the same chat's next script would open a second session under it: it goes on under its new name instead
        let chat = |r: &Value| r.get("host_session_id").and_then(Value::as_str).unwrap_or_default() == hid;
        let renamed = reg.as_object()?.iter().find(|(k, r)| k.as_str() != asked && chat(r) && texts(r.get("aliases").unwrap_or(&Value::Null)).iter().any(|a| a == asked));
        return renamed.filter(|_| !hid.is_empty() && chat(left)).map(|(k, _)| Ok(k.clone()));
    }
    let holder = name_holder(reg, asked).filter(|h| h != asked)?;
    let theirs = reg[&holder].get("host_session_id").and_then(Value::as_str).unwrap_or_default();
    Some(if theirs == hid {
        Ok(holder)
    } else {
        Err(format!("'{asked}' is an older name of session {holder}, so no other chat may take it: choose another name, or continue that session's own chat"))
    })
}

/// True when `rec` is an empty leftover record of the same host session `hid` (no scope, no loans/delegations and no uncommitted files of its own), so removing it loses nothing.
pub fn is_empty_leftover(rec: &Value, hid: &str, has_uncommitted_files: bool) -> bool {
    if hid.is_empty() || has_uncommitted_files {
        return false;
    }
    if rec.get("host_session_id").and_then(Value::as_str).unwrap_or_default() != hid {
        return false;
    }
    let has_scope = rec.get("scope").and_then(|s| s.get("paths")).and_then(Value::as_array).is_some_and(|a| !a.is_empty());
    let has_lent = rec.get("lent").and_then(Value::as_object).is_some_and(|o| !o.is_empty());
    let has_list = |k: &str| rec.get(k).and_then(Value::as_array).is_some_and(|a| !a.is_empty());
    !(has_scope || has_lent || has_list("borrowed") || has_list("delegated") || has_list("inherited") || has_list("handed_over"))
}

/// When `alias_claim` redirects `asked` of host session `hid` to its renamed session, removes the leftover `asked` record if it belongs to `hid` and holds no files or scope of its own; never removes another chat's record. -> whether a leftover was removed.
pub fn clean_alias_leftover(reg: &mut Value, asked: &str, hid: &str, has_uncommitted_files: bool) -> bool {
    if asked.is_empty() || hid.is_empty() {
        return false;
    }
    let Some(Ok(holder)) = alias_claim(reg, asked, hid) else {
        return false;
    };
    if holder == asked {
        return false;
    }
    let drop_it = reg.get(asked).is_some_and(|r| is_empty_leftover(r, hid, has_uncommitted_files));
    if drop_it {
        if let Some(o) = reg.as_object_mut() {
            o.remove(asked);
            return true;
        }
    }
    false
}

/// Moves host-session mappings in agent_turn.json from `old` to `new` so the host's hook names the renamed session. -> how many entries changed.
pub fn carry_agent_hosts(data: &mut Value, old: &str, new: &str) -> usize {
    let mut n = 0;
    for h in data.get_mut("hosts").and_then(Value::as_object_mut).into_iter().flatten().map(|(_, h)| h) {
        if h.get("session").and_then(Value::as_str) == Some(old) {
            h["session"] = Value::String(new.into());
            n += 1;
        }
    }
    n
}

fn move_file(from: &str, to: &str) -> bool {
    std::path::Path::new(from).exists() && !std::path::Path::new(to).exists() && std::fs::rename(from, to).is_ok()
}

/// Carries the stores outside the session registry to the new name: trust.json (under the home lock), the contracts, the swarm roster, the shared git duty and the host mapping (under the state lock), the inbox listener and the desk tab. -> what was carried, for the [RENAMED] line.
pub fn carry_everything(old: &str, new: &str) -> Vec<String> {
    use crate::engine::common::{load_json, save_json};
    use std::path::Path;
    let mut done = vec![];
    if let Ok(_l) = crate::engine::r2::home_lock("carry_trust") {
        let p = crate::engine::r3::trust_path();
        let mut t = load_json(Path::new(&p), serde_json::json!({}));
        if carry_trust(&mut t, &crate::engine::r3::trust_key(), old, new) > 0 && save_json(Path::new(&p), &t).is_ok() {
            done.push("trust".to_string());
        }
    }
    if let Ok(_l) = crate::engine::r2::state_lock("carry_contracts") {
        let (a, b) = crate::engine::r2::contract_files();
        let mut n = 0;
        for p in [a, b] {
            let mut cs = load_json(Path::new(&p), serde_json::json!({}));
            let k = carry_contracts(&mut cs, old, new);
            if k > 0 && save_json(Path::new(&p), &cs).is_ok() {
                n += k;
            }
        }
        if n > 0 {
            done.push(format!("contracts ({n})"));
        }
        let mp = crate::engine::r3::messages_path();
        let mut store = load_json(Path::new(&mp), serde_json::json!({"seq": 0, "msgs": []}));
        let ep = crate::engine::r2::events_path();
        let mut log = load_json(Path::new(&ep), serde_json::json!({"events": []}));
        let (m, e) = (carry_messages(&mut store, old, new), carry_events(&mut log, old, new));
        if m > 0 && save_json(Path::new(&mp), &store).is_ok() {
            done.push(format!("queued messages ({m})"));
        }
        if e > 0 {
            let _ = save_json(Path::new(&ep), &log);
        }
        let sp = crate::engine::r2::swarm_path();
        let mut roster = load_json(Path::new(&sp), serde_json::json!({}));
        if carry_roster(&mut roster, old, new) && save_json(Path::new(&sp), &roster).is_ok() {
            done.push("swarm record".to_string());
        }
        if crate::engine::r2::githolder::on_rename(old, new) {
            done.push("git holder".to_string());
        }
        let ap = crate::engine::r3::agent_turn_path();
        let mut turns = load_json(Path::new(&ap), serde_json::json!({}));
        if carry_agent_hosts(&mut turns, old, new) > 0 {
            let _ = save_json(Path::new(&ap), &turns);
        }
    }
    if move_file(&crate::engine::r2::inbox_listener_path(old), &crate::engine::r2::inbox_listener_path(new)) {
        done.push("listener".to_string());
    }
    if move_file(&crate::engine::r2::desk_tab_path(old), &crate::engine::r2::desk_tab_path(new)) {
        done.push("desk tab".to_string());
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plus_joins_parts() {
        assert_eq!(clean_session_name("ui+backend-developer"), "ui+backend-developer");
        assert_eq!(clean_session_name("pbac + ux-advisor"), "pbac+ux-advisor");
        assert_eq!(clean_session_name("cli-leader++developer"), "cli-leader+developer");
        assert_eq!(clean_session_name("a-+-b"), "a+b");
    }

    #[test]
    fn old_cleaning_kept_for_everything_else() {
        assert_eq!(clean_session_name(" my sess! "), "my-sess");
        assert_eq!(clean_session_name("msg-redirect"), "msg-redirect");
        assert_eq!(clean_session_name("v1.2_x"), "v1.2_x");
        assert_eq!(clean_session_name("+ui-"), "ui");
        assert_eq!(clean_session_name("--a  b--"), "a-b");
    }

    #[test]
    fn roles_and_area_from_the_record() {
        let rec = serde_json::json!({"roles": ["worker", "advisor", "QA"], "area": "pbac, UX design"});
        assert_eq!(record_roles(&rec), vec!["qa"]);
        assert_eq!(record_area(&rec), vec!["pbac", "ux_design"]);
        let jobs = serde_json::json!({"roles": ["leader"], "jobs": [{"role": "worker"}, {"role": "Translator"}, {"role": "developer"}]});
        assert_eq!(record_roles(&jobs), vec!["developer", "translator"]);
        assert_eq!(record_roles(&serde_json::json!({"job": {"role": "UI advisor"}})), vec!["ui_advisor"]);
        assert!(record_roles(&serde_json::json!({"roles": ["worker", "advisor"]})).is_empty());
    }

    #[test]
    fn the_check_speaks_until_the_name_fits_or_the_owner_says_n() {
        let mut rec = serde_json::json!({"jobs": [{"role": "developer"}, {"role": "qa"}], "area": ["ui", "backend"]});
        let line = name_check_line("ui-developer", &rec, false, true).unwrap();
        assert!(line.contains("'ui-backend-developer-qa'") && line.contains("@SESSION_NAME ui-backend-developer-qa | <why>' in your next script (the owner answers y or n in the desk tab)"), "{line}");
        assert!(name_check_line("backend+ui-qa+developer", &rec, false, true).is_none());
        assert!(name_check_line("ui-developer", &rec, true, false).unwrap().contains("@SESSION_NAME ui-backend-developer-qa"));
        silence_name_check(&mut rec, "ui-developer");
        assert!(name_check_line("ui-developer", &rec, false, true).is_none());
        rec["jobs"] = serde_json::json!([{"role": "developer"}]);
        assert!(name_check_line("ui-developer", &rec, false, true).unwrap().contains("'ui-backend-developer'"));
        assert!(name_check_line("anything", &serde_json::json!({"roles": ["worker"]}), false, true).is_none());
        assert_eq!(name_parts("msg-redirect"), Some((vec!["msg".into()], vec!["redirect".into()])));
        assert_eq!(name_parts("solo"), None);
    }

    #[test]
    fn sessions_with_no_area_are_checked_by_their_name() {
        let dev = serde_json::json!({"job": {"role": "developer"}});
        let line = name_check_line("msg-redirect", &dev, true, false).unwrap();
        assert!(line.contains("'msg-redirect-developer'") && line.contains("@SESSION_NAME msg-redirect-developer") && line.contains("once that work is merged"), "{line}");
        assert!(name_check_line("solo", &dev, false, true).unwrap().contains("'solo-developer'"));
        assert!(name_check_line("ui-developer", &dev, false, true).is_none());
        assert!(name_check_line("developer", &dev, false, true).unwrap().contains("'<area>-developer'"));
        let today = serde_json::json!({"job": "developer", "roles": ["worker", "advisor"]});
        assert!(name_check_line("msg-redirect", &today, false, true).unwrap().contains("'msg-redirect-developer'"));
        assert_eq!(record_roles(&serde_json::json!({"job": "qa+docs"})), vec!["qa", "docs"]);
        assert_eq!(record_roles(&serde_json::json!({"jobs": ["qa", {"role": "worker"}]})), vec!["qa", "developer"]);
    }

    #[test]
    fn name_check_accepts_dash_or_plus_roles_and_proposes_without_plus() {
        let lead_dev = serde_json::json!({"jobs": [{"role": "leader"}, {"role": "developer"}]});
        assert!(name_check_line("a-leader-developer", &lead_dev, false, true).is_none(), "roles joined with '-' fit");
        assert!(name_check_line("a-leader+developer", &lead_dev, false, true).is_none(), "roles joined with '+' stay valid and fit");
        assert!(name_check_line("cli-redesign-developer-leader", &lead_dev, false, true).is_none());
        let line = name_check_line("a-leader", &lead_dev, false, true).unwrap();
        assert!(line.contains("'a-leader-developer'") && !line.contains("+developer"), "{line}");
        let bare = name_check_line("leader-developer", &lead_dev, false, true).unwrap();
        assert!(bare.contains("'<area>-leader-developer'"), "{bare}");
        let with_area = serde_json::json!({"jobs": [{"role": "leader"}, {"role": "developer"}], "area": ["ui", "backend"]});
        assert!(name_check_line("ui-backend-leader-developer", &with_area, false, true).is_none());
        assert!(name_check_line("ui+backend-leader+developer", &with_area, false, true).is_none());
        assert_eq!(check_session_name("a-leader+developer"), Ok("a-leader+developer".into()), "names with '+' stay valid");
    }

    #[test]
    fn a_rename_takes_its_workers_along_and_a_leftover_of_the_old_name_is_not_opened_again() {
        let mut reg = serde_json::json!({"lead": {"host_session_id": "h1"}, "w": {"created_by": "lead"}, "x": {"created_by": "other"}});
        rename_in_registry(&mut reg, "lead", "cli-leader").unwrap();
        assert_eq!((reg["w"]["created_by"].as_str(), reg["x"]["created_by"].as_str()), (Some("cli-leader"), Some("other")));
        reg["lead"] = serde_json::json!({"host_session_id": "h1"});
        assert_eq!(alias_claim(&reg, "lead", "h1"), Some(Ok("cli-leader".into())), "the leftover belongs to the renamed chat");
        assert_eq!(alias_claim(&reg, "lead", "h2"), None, "another chat is judged as before");
        assert_eq!(alias_claim(&reg, "w", "h1"), None);
    }

    #[test]
    fn rename_keeps_the_old_name_as_an_alias() {
        let mut reg = serde_json::json!({
            "msg-redirect": {"job": {"role": "developer"}, "aliases": ["mr"]},
            "lead": {"delegated": [{"to": "msg-redirect"}], "waiting": [{"owner": "msg-redirect"}]},
            "other": {"aliases": ["old-x"]}
        });
        assert!(ask_rename(&mut reg, "msg-redirect", "lead", "", 1.0).unwrap_err().contains("held by session lead"));
        assert!(ask_rename(&mut reg, "msg-redirect", "old-x", "", 1.0).unwrap_err().contains("held by session other"));
        assert!(answer_name_question(&mut reg, "msg-redirect", true, false).unwrap_err().contains("no rename"));
        assert_eq!(ask_rename(&mut reg, "msg-redirect", "msg + redirect-developer", "took on QA", 5.0).unwrap(), "msg+redirect-developer");
        assert_eq!(reg["msg-redirect"]["rename"], serde_json::json!({"to": "msg+redirect-developer", "why": "took on QA", "at": 5.0}));
        assert!(name_check_line("msg-redirect", &reg["msg-redirect"], false, true).unwrap().contains("waits for the owner"));
        assert_eq!(answer_name_question(&mut reg, "msg-redirect", true, true).unwrap(), None);
        assert_eq!(due_rename(&reg["msg-redirect"], true), None);
        assert_eq!(due_rename(&reg["msg-redirect"], false).as_deref(), Some("msg+redirect-developer"));
        assert!(name_check_line("msg-redirect", &reg["msg-redirect"], false, true).is_none());
        assert_eq!(answer_name_question(&mut reg, "msg-redirect", true, false).unwrap().as_deref(), Some("msg+redirect-developer"));
        let rec = &reg["msg+redirect-developer"];
        assert!(reg.get("msg-redirect").is_none() && rec.get("rename").is_none());
        assert_eq!(answers_to(rec, "msg+redirect-developer"), vec!["msg+redirect-developer", "mr", "msg-redirect"]);
        assert_eq!(name_holder(&reg, "msg-redirect").as_deref(), Some("msg+redirect-developer"));
        assert_eq!(reg["lead"]["delegated"][0]["to"], "msg+redirect-developer");
        assert_eq!(reg["lead"]["waiting"][0]["owner"], "msg+redirect-developer");
        assert!(rename_in_registry(&mut reg, "other", "msg-redirect").unwrap_err().contains("held by session msg+redirect-developer"));
        assert_eq!(rename_in_registry(&mut reg, "msg+redirect-developer", "msg-redirect").unwrap(), "msg-redirect");
        assert_eq!(answers_to(&reg["msg-redirect"], "msg-redirect"), vec!["msg-redirect", "mr", "msg+redirect-developer"]);
    }

    #[test]
    fn the_rename_carries_trust_contracts_and_the_roster() {
        let mut t = serde_json::json!({
            "D:/p": {"session": "old", "until": null},
            "D:/other": {"session": "old"},
            "D:/p.swarm/w": {"session": "w", "worker_of": {"key": "D:/p", "session": "old"}},
            "D:/q.swarm/w": {"session": "w", "worker_of": {"key": "D:/q", "session": "old"}}
        });
        assert_eq!(carry_trust(&mut t, "D:/p", "old", "new"), 2);
        assert_eq!(t["D:/p"]["session"], "new");
        assert_eq!(t["D:/other"]["session"], "old", "another project's session of the same name keeps its trust");
        assert_eq!(t["D:/p.swarm/w"]["worker_of"]["session"], "new");
        assert_eq!(t["D:/q.swarm/w"]["worker_of"]["session"], "old");
        let mut cs = serde_json::json!({"C001": {"by": "old", "opener": "lead"}, "C002": {"by": "ba", "opener": "old"}, "C003": 5});
        assert_eq!(carry_contracts(&mut cs, "old", "new"), 2);
        assert_eq!((cs["C001"]["by"].as_str(), cs["C002"]["opener"].as_str()), (Some("new"), Some("new")));
        let mut roster = serde_json::json!({"old": {"branch": "swarm/lead/old", "worktree": "D:/p.swarm/old", "leader": "lead"}, "w2": {"leader": "old"}});
        assert_eq!(rename_leaves("old", &roster), vec!["its branch swarm/lead/old", "its folder D:/p.swarm/old", "its run log swarm/old.log"]);
        assert!(carry_roster(&mut roster, "old", "new"));
        assert!(roster.get("old").is_none() && roster["new"]["branch"] == "swarm/lead/old" && roster["w2"]["leader"] == "new");
        assert!(rename_leaves("solo", &roster).is_empty());
    }

    #[test]
    fn queued_mail_follows_and_an_older_name_stays_with_its_chat() {
        let mut store = serde_json::json!({"seq": 2, "msgs": [
            {"id": "M-1", "to": "old", "receipts": {"old": {"state": "queued"}}},
            {"id": "M-2", "to": "*", "receipts": {"old": {"state": "done"}, "new": {"state": "queued"}}},
            {"id": "M-3", "to": "x", "receipts": {"x": {"state": "queued"}}}
        ]});
        assert_eq!(carry_messages(&mut store, "old", "new"), 1);
        assert_eq!(store["msgs"][0]["to"], "new");
        assert_eq!(store["msgs"][0]["receipts"]["new"]["state"], "queued");
        assert_eq!(store["msgs"][1]["receipts"]["new"]["state"], "queued", "a receipt the new name has is kept");
        let mut log = serde_json::json!({"events": [{"to": "old"}, {"to": "y"}, {"session": "old"}]});
        assert_eq!(carry_events(&mut log, "old", "new"), 1);
        let reg = serde_json::json!({"new": {"aliases": ["old"], "host_session_id": "h1"}, "m": {"aliases": ["mm"]}});
        assert_eq!(alias_claim(&reg, "old", "h1"), Some(Ok("new".to_string())));
        assert!(alias_claim(&reg, "old", "h2").unwrap().unwrap_err().contains("older name of session new"));
        assert!(alias_claim(&reg, "old", "").unwrap().is_err());
        assert_eq!(alias_claim(&reg, "mm", ""), Some(Ok("m".to_string())), "manual chats have no host id");
        assert_eq!(alias_claim(&reg, "new", "h2"), None);
        assert_eq!(alias_claim(&reg, "fresh", "h2"), None);
    }

    #[test]
    fn no_says_no_until_roles_change() {
        let mut reg = serde_json::json!({"solo": {"job": {"role": "developer"}}});
        ask_rename(&mut reg, "solo", "solo-developer", "", 1.0).unwrap();
        assert_eq!(answer_name_question(&mut reg, "solo", false, false).unwrap(), None);
        assert!(reg["solo"].get("rename").is_none());
        assert!(name_check_line("solo", &reg["solo"], false, true).is_none());
        reg["solo"]["area"] = serde_json::json!("ui");
        assert!(name_check_line("solo", &reg["solo"], false, true).unwrap().contains("'ui-developer'"));
        reg["solo"]["area"] = serde_json::json!("solo");
        assert!(name_check_line("solo", &reg["solo"], false, true).is_none());
        reg["solo"].as_object_mut().unwrap().remove("area");
        reg["solo"]["job"]["role"] = serde_json::json!("qa");
        assert!(name_check_line("solo", &reg["solo"], false, true).unwrap().contains("'solo-qa'"));
    }

    #[test]
    fn check_refuses_empty_and_long() {
        assert_eq!(check_session_name(" Ops Lead "), Ok("Ops-Lead".into()));
        assert!(check_session_name("!!! +").is_err());
        assert!(check_session_name(&"a".repeat(NAME_MAX + 1)).is_err());
        assert!(check_session_name(&"a".repeat(NAME_MAX)).is_ok());
    }

    #[test]
    fn clean_alias_leftover_drops_only_empty_same_chat_record() {
        let mut reg = serde_json::json!({
            "cli-leader": {"host_session_id": "h1", "aliases": ["lead"]},
            "lead": {"host_session_id": "h1", "runs": 1}
        });
        assert!(!clean_alias_leftover(&mut reg, "lead", "h2", false), "another chat never drops it");
        assert!(reg.get("lead").is_some());
        assert!(!clean_alias_leftover(&mut reg, "lead", "h1", true), "a leftover with uncommitted files is kept");
        assert!(reg.get("lead").is_some());
        reg["lead"]["scope"] = serde_json::json!({"aim": "x", "paths": ["a.rs"]});
        assert!(!clean_alias_leftover(&mut reg, "lead", "h1", false), "a leftover with scope is kept");
        assert!(reg.get("lead").is_some());
        reg["lead"].as_object_mut().unwrap().remove("scope");
        assert!(clean_alias_leftover(&mut reg, "lead", "h1", false), "empty leftover of same chat is removed");
        assert!(reg.get("lead").is_none());

        let mut other = serde_json::json!({
            "cli-leader": {"host_session_id": "h1", "aliases": ["lead"]},
            "lead": {"host_session_id": "h2"}
        });
        assert!(!clean_alias_leftover(&mut other, "lead", "h1", false), "record of another chat is never removed");
        assert!(other.get("lead").is_some());
    }

    #[test]
    fn carry_agent_hosts_and_registry_loan_refs_follow_rename() {
        let mut turns = serde_json::json!({"hosts": {"h1": {"session": "old"}, "h2": {"session": "other"}}});
        assert_eq!(carry_agent_hosts(&mut turns, "old", "new"), 1);
        assert_eq!(turns["hosts"]["h1"]["session"], "new");
        assert_eq!(turns["hosts"]["h2"]["session"], "other");

        let mut reg = serde_json::json!({
            "old": {"job": "developer"},
            "peer": {"borrowed": [{"from": "old", "paths": ["a.rs"]}], "lent": {"to": "old"}, "brake": {"from": "old"}}
        });
        rename_in_registry(&mut reg, "old", "new").unwrap();
        assert_eq!(reg["peer"]["borrowed"][0]["from"], "new");
        assert_eq!(reg["peer"]["lent"]["to"], "new");
        assert_eq!(reg["peer"]["brake"]["from"], "new");
    }
}
