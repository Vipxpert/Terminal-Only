// /llm_harness/rust/crates/harness-core/src/engine/r3/roles.rs
// harness.py 16444-16748: roles and lenses: reading them from workflow_commands.txt, a session's role set, write limit and advisor authority, parsing a role spec, and why a role cannot be taken or given.

use super::stubs::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::LazyLock;

// Comment (decision): owner 2026-12-12: no 'guide' is left in the harness; only session records stored before @ROLE still hold it, and session_role reads them as advisor

fn rules_text_or_file(rules_text: Option<&str>) -> Option<String> {
    match rules_text {
        Some(t) => Some(t.to_string()),
        None => std::fs::read_to_string(g(&RULES_PATH)).ok(),
    }
}

/// [(name, limits, definition)] from the '- **L1 Role ... `[name]` (limits):** `<definition>`' lines of workflow_commands.txt's Roles section.
pub fn l1_roles(rules_text: Option<&str>) -> Vec<(String, String, String)> {
    static RX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^- \*\*L1 Role\W*\[([\w-]+)\]`?\s*(?:\(([^)]*)\))?:\*\*\s*`(.*)`\s*$").unwrap());
    let Some(text) = rules_text_or_file(rules_text) else { return vec![] };
    RX.captures_iter(&text).map(|c| (c[1].to_lowercase(), c.get(2).map(|m| m.as_str()).unwrap_or("").trim().to_lowercase(), c[3].trim().to_string())).collect()
}

fn low_list(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().map(|x| py_str(x).to_lowercase()).collect()).unwrap_or_default()
}

/// The primary role name a session record holds: worker when none was picked; 'guide', stored before @ROLE, reads as advisor.
pub fn session_role(rec: &Value) -> String {
    if truthy(vget(rec, "role")) {
        let r = py_str(&rec["role"]).to_lowercase();
        return if r == "guide" { "advisor".into() } else { r };
    }
    let rs = vget(rec, "roles");
    if rs.as_array().map(|a| !a.is_empty()).unwrap_or(false) {
        let low: Vec<String> = rs.as_array().unwrap().iter().map(py_str).filter(|x| !x.trim().is_empty()).map(|x| x.to_lowercase()).collect();
        if low.iter().any(|x| x == "leader") {
            return "leader".into();
        }
        if low == ["advisor"] {
            return "advisor".into();
        }
        if low.iter().any(|x| x == "qa") {
            return "qa".into();
        }
        return low.first().cloned().unwrap_or_default();
    }
    "worker".into()
}

/// True when rec wears advisor in watch/read-only mode (pm, qa, leader+advisor).
pub fn session_is_watch_advisor(rec: &Value) -> bool {
    truthy(vget(rec, "advisor_watch")) || rec["role"] == "qa" || rec["lens"] == "qa" || rec["lens"] == "pm"
}

/// True when rec holds contract-owning advisor authority (not watch-only).
pub fn session_owns_advisor_scope(rec: &Value, reg: Option<&Value>, name: Option<&str>) -> bool {
    session_roles(rec, reg, name).iter().any(|r| r == "advisor") && !session_is_watch_advisor(rec)
}

/// True when another session in reg explicitly holds contract-owning advisor covering me's files (or the whole project).
pub fn explicit_advisor_covers(reg: &Value, me: Option<&str>, rec: &Value) -> bool {
    let Some(o) = reg.as_object() else { return false };
    let held = held_paths(rec);
    for (n, r) in o {
        if Some(n.as_str()) == me || !r.is_object() {
            continue;
        }
        if !(truthy(vget(r, "role")) || truthy(vget(r, "roles"))) {
            continue;
        }
        if session_is_watch_advisor(r) {
            continue;
        }
        let rs = if r["roles"].is_array() { low_list(&r["roles"]) } else { vec![session_role(r)] };
        if !rs.iter().any(|x| x == "advisor") {
            continue;
        }
        let t = advisor_territory(r);
        if t.is_empty() || (!held.is_empty() && !scope_overlap(&held, &t).is_empty()) {
            return true;
        }
    }
    false
}

/// The effective role set of a session (subset of worker, advisor, leader; legacy qa kept as [advisor, worker]).
pub fn session_roles(rec: &Value, reg: Option<&Value>, name: Option<&str>) -> Vec<String> {
    if rec["roles"].as_array().map(|a| !a.is_empty()).unwrap_or(false) {
        let mut out: Vec<String> = vec![];
        for x in rec["roles"].as_array().unwrap() {
            let xl = py_str(x).to_lowercase();
            let k = if xl == "guide" { "advisor".to_string() } else { xl };
            if k == "qa" {
                for p in ["advisor", "worker"] {
                    if !out.iter().any(|o| o == p) {
                        out.push(p.into());
                    }
                }
            } else if !k.is_empty() && !out.contains(&k) {
                out.push(k);
            }
        }
        return if out.is_empty() { vec!["worker".into()] } else { out };
    }
    if truthy(vget(rec, "role")) {
        let r = session_role(rec);
        if r == "qa" {
            return vec!["advisor".into(), "worker".into()];
        }
        return vec![r];
    }
    // Comment (decision): owner 2026-12-16: a new or pre-role session defaults to [worker, advisor] on its project (2 roles in one session, no split needed), unless an explicit advisor already owns its territory, in which case it aligns to a true pure [worker]
    if let Some(r) = reg {
        if explicit_advisor_covers(r, name, rec) {
            return vec!["worker".into()];
        }
    }
    vec!["worker".into(), "advisor".into()]
}

/// Allowed write folders for rec: None (unrestricted worker), [] (no file writes), or the narrowed worker_scope folders.
pub fn session_write_limit(rec: &Value, reg: Option<&Value>, name: Option<&str>) -> Option<Vec<String>> {
    let rs = session_roles(rec, reg, name);
    if !rs.iter().any(|r| r == "worker") {
        return Some(vec![]);
    }
    if rec["worker_limit"].is_array() {
        return Some(strs(&rec["worker_limit"]));
    }
    if rec["role"] == "qa" {
        return Some(vec!["tests/".into(), "docs/debug/".into()]);
    }
    None
}

/// Pure leader cannot read project files; worker and advisor can.
pub fn session_can_read(rec: &Value, reg: Option<&Value>, name: Option<&str>) -> bool {
    session_roles(rec, reg, name).iter().any(|r| r == "advisor" || r == "worker")
}

/// Whether this session holds contract-owning advisor authority.
pub fn session_has_advisor(rec: &Value, reg: Option<&Value>, name: Option<&str>) -> bool {
    session_owns_advisor_scope(rec, reg, name)
}

/// The folders a role's limits let it claim: None with no such limit, [] for 'no files', ['docs/'] for 'docs/ only', and the listed folders for 'only <folder>/, <folder>/'.
pub fn limit_paths(lim: &str) -> Option<Vec<String>> {
    // Comment (decision): owner 2026-12-15: a role's write area is data in workflow_commands.txt, so a qa or any later role kept to some folders needs no code of its own; 'docs/ only' stays as the advisor's older wording
    let low = lim.to_lowercase();
    let parts: Vec<&str> = low.split(';').map(|p| p.trim()).collect();
    if parts.contains(&"no files") {
        return Some(vec![]);
    }
    if parts.contains(&"docs/ only") {
        return Some(vec!["docs/".into()]);
    }
    let only = parts.iter().find(|p| p.starts_with("only ")).map(|p| p[5..].to_string())?;
    Some(only.split(',').map(|x| x.trim()).filter(|x| !x.is_empty()).map(|x| x.trim_start_matches('/').to_string()).collect())
}

/// The entries of paths a role kept to the folders allowed may not claim: every one when allowed is [], none when it is None.
pub fn outside_paths(paths: &[String], allowed: Option<&[String]>) -> Vec<String> {
    let Some(allowed) = allowed else { return vec![] };
    let fixed = |x: &str| scope_item(x).0.replace('\\', "/").trim_start_matches('/').to_string();
    paths.iter().filter(|x| { let f = fixed(x); !allowed.iter().any(|a| f == a.trim_end_matches('/') || f.starts_with(a.as_str())) }).cloned().collect()
}

/// [(name, role_spec, tag, limit_str, definition)] from the '- **L1 Lens - `[name]` (<role_spec>; <tag>[; <limit>]):** `<def>`' lines.
pub fn l1_lenses_full(rules_text: Option<&str>) -> Vec<(String, String, String, String, String)> {
    static RX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^- \*\*L1 Lens\W*\[([\w-]+)\]`?\s*\(([\w+-]+)\s*;\s*([\w-]+)(?:\s*;\s*([^)]+))?\):\*\*\s*`(.*)`\s*$").unwrap());
    let Some(text) = rules_text_or_file(rules_text) else { return vec![] };
    RX.captures_iter(&text).map(|c| (c[1].to_lowercase(), c[2].to_lowercase(), c[3].to_lowercase(), c.get(4).map(|m| m.as_str()).unwrap_or("").trim().to_lowercase(), c[5].trim().to_string())).collect()
}

/// [(name, role, tag, definition)]; role is the primary role of the lens.
pub fn l1_lenses(rules_text: Option<&str>) -> Vec<(String, String, String, String)> {
    l1_lenses_full(rules_text).into_iter().map(|(n, r, t, _, b)| (n, r.split('+').next().unwrap_or("").to_string(), t, b)).collect()
}

fn roles_map_of(roles_map: Option<&Value>) -> Value {
    match roles_map {
        Some(m) => m.clone(),
        None => Value::Object(l1_roles(None).into_iter().map(|(n, lim, b)| (n, json!([lim, b]))).collect()),
    }
}

/// Resolve a role name, lens name, or '+'-joined role set -> (primary_role, roles_list, worker_limit, lens) or all None if unknown. roles_map: {name: [limit, definition]}.
pub fn parse_role_spec(spec: &str, roles_map: Option<&Value>) -> (Option<String>, Value, Option<Vec<String>>, Option<(String, String, String, String)>) {
    let none = (None, Value::Null, None, None);
    let raw = spec.trim().to_lowercase();
    let rm = roles_map_of(roles_map);
    if raw.is_empty() {
        return none;
    }
    if let Some((ln, rspec, ltag, llim, ldef)) = l1_lenses_full(None).into_iter().find(|x| x.0 == raw && rm.get(&raw).is_none()) {
        let parts: Vec<String> = rspec.split('+').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
        let wlim = if !parts.iter().any(|p| p == "worker") { Some(vec![]) } else { limit_paths(&llim) };
        let primary = if parts.iter().any(|p| p == "leader") { "leader".to_string() } else if parts.iter().any(|p| p == "advisor") { "advisor".into() } else { parts[0].clone() };
        return (Some(primary.clone()), json!(parts), wlim, Some((ln, primary, ltag, ldef)));
    }
    if raw.contains('+') {
        let parts: Vec<String> = raw.split('+').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
        if parts.is_empty() || parts.iter().any(|p| rm.get(p).is_none()) {
            return none;
        }
        let mut dedup: Vec<String> = vec![];
        for p in &parts {
            if p == "qa" {
                for q in ["advisor", "worker"] {
                    if !dedup.iter().any(|d| d == q) {
                        dedup.push(q.into());
                    }
                }
            } else if !dedup.contains(p) {
                dedup.push(p.clone());
            }
        }
        let wlim = if parts.iter().any(|p| p == "qa") { Some(vec!["tests/".to_string(), "docs/".into()]) } else if dedup.iter().any(|d| d == "worker") { None } else { Some(vec![]) };
        let primary = if dedup.iter().any(|d| d == "leader") { "leader" } else if dedup == ["advisor"] { "advisor" } else { "worker" };
        return (Some(primary.into()), json!(dedup), wlim, None);
    }
    if rm.get(&raw).is_none() {
        return none;
    }
    if raw == "qa" {
        return (Some("qa".into()), json!(["advisor", "worker"]), Some(vec!["tests/".into(), "docs/".into()]), None);
    }
    let lim = vtext(&rm[&raw][0]);
    (Some(raw.clone()), json!([raw]), limit_paths(&lim), None)
}

/// (watch_only, advisor_domain) for a role, lens, or '+'-joined role spec.
pub fn role_spec_flags(spec: &str) -> (bool, String) {
    let raw = spec.trim().to_lowercase();
    if let Some((ln, _, _, llim, _)) = l1_lenses_full(None).into_iter().find(|x| x.0 == raw) {
        let watch_only = llim.to_lowercase().split(';').any(|p| p.trim() == "watch");
        let domain = if !watch_only && (ln == "ba" || ln == "architect") { ln } else { String::new() };
        return (watch_only, domain);
    }
    if raw.contains('+') {
        let parts: Vec<&str> = raw.split('+').map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
        if parts.contains(&"leader") && parts.contains(&"advisor") {
            return (true, String::new());
        }
    }
    (false, String::new())
}

/// The primary role a name stands for: a role itself, or a lens's primary role; an unknown name is returned as it is.
pub fn lens_role(name: &str) -> String {
    if l1_roles(None).iter().any(|(n, _, _)| n == name) {
        return name.to_string();
    }
    l1_lenses(None).into_iter().find(|(n, _, _, _)| n == name).map(|(_, r, _, _)| r).unwrap_or_else(|| name.to_string())
}

/// The limits workflow_commands.txt gives a role ('' for none).
pub fn role_limit(role: &str) -> String {
    l1_roles(None).into_iter().find(|(n, _, _)| n == role).map(|(_, l, _)| l).unwrap_or_default()
}

/// The standing rules a role's limits leave out of its rules print, as lower-case tags like [l1-debug].
pub fn role_without(role: &str, roles: &[(String, String, String)]) -> BTreeSet<String> {
    let lim = roles.iter().find(|(n, _, _)| n == role).map(|(_, l, _)| l.clone()).unwrap_or_default();
    lim.split(';').filter(|part| part.trim().starts_with("without ")).flat_map(|part| part.trim()[8..].split(',').map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty()).map(|t| format!("[{t}]")).collect::<Vec<_>>()).collect()
}

/// Why session name cannot take role(s) want now (None when it can). roles: {name: [limit, definition]}.
pub fn role_problem(reg: &Value, name: &str, rec: &Value, want: &str, roles: &Value, role_set: &Value, worker_limit: Option<&[String]>, watch_only: bool, domain: &str) -> Option<String> {
    let rs: Vec<String> = if role_set.as_array().map(|a| !a.is_empty()).unwrap_or(false) { strs(role_set) } else { vec![want.to_string()] };
    let lim = vtext(vget(vget(roles, want), "0")).to_string();
    let lim = if lim.is_empty() { roles.get(want).and_then(|v| v.get(0)).map(vtext).unwrap_or_default() } else { lim };
    let o = reg.as_object().cloned().unwrap_or_default();
    if lim.contains("one per project") {
        if let Some(other) = o.iter().find(|(n, r)| *n != name && (truthy(vget(r, "role")) || truthy(vget(r, "roles"))) && session_roles(r, None, None).iter().any(|x| x == want)).map(|(n, _)| n) {
            return Some(format!("{other} is already the project's {want} (one per project)"));
        }
    }
    let terr: Vec<String> = vget(rec, "territory").as_array().map(|a| a.iter().map(py_str).collect()).unwrap_or_default();
    let is_watch = watch_only || session_is_watch_advisor(rec);
    let my_dom = if !domain.is_empty() { domain.to_string() } else { vtext(vget(rec, "advisor_domain")) };
    let takes_terr = rs.iter().any(|r| r == "advisor");
    if !terr.is_empty() && !takes_terr {
        return Some(format!("the {want} takes no territory ('on <glob>, ...' is for a role holding advisor)"));
    }
    if takes_terr && !is_watch {
        // Comment (decision): owner 2026-12-16: watch-only advisors (pm, qa) never lock territory; ba (behavioral) and architect (structural) may coexist on overlapping paths while same-domain or generic advisors remain mutually exclusive
        let same_domain_clash = |r: &Value| {
            let other_dom = vtext(vget(r, "advisor_domain"));
            if !my_dom.is_empty() && !other_dom.is_empty() && my_dom != other_dom {
                return false;
            }
            terr.is_empty() || advisor_territory(r).is_empty() || territory_overlap(&terr, &advisor_territory(r))
        };
        let other = o.iter().find(|(n, r)| *n != name && r.is_object() && (truthy(vget(r, "role")) || truthy(vget(r, "roles"))) && session_owns_advisor_scope(r, None, None) && same_domain_clash(r)).map(|(n, _)| n.clone());
        if let Some(other) = other {
            let ot = advisor_territory(&o[&other]);
            if terr.is_empty() && ot.is_empty() {
                return Some(format!("{other} is already the project's advisor (one per project)"));
            }
            return Some(format!("{other} is already the advisor of {} (one per territory): give this one a territory that does not overlap, '@ROLE advisor on <glob>, ...' or '@SPLIT <name> as advisor on <glob>, ... | ...'", if ot.is_empty() { "the whole project".to_string() } else { ot.join(", ") }));
        }
    }
    let allowed: Option<Vec<String>> = match worker_limit {
        Some(w) => Some(w.to_vec()),
        // Comment (decision): 'no files' is the pure leader's; in a set with worker it would also refuse the files that worker part may hold (leader+worker+advisor, 2026-12-22)
        None => if !rs.iter().any(|r| r == "worker") { Some(vec![]) } else if rs.len() > 1 { None } else { limit_paths(&lim) },
    };
    let out = outside_paths(&strs(vget(vget(rec, "scope"), "paths")), allowed.as_deref());
    let held = |out: &[String]| out.iter().take(4).map(|p| format!("/{p}")).collect::<Vec<_>>().join(", ");
    if !out.is_empty() && allowed.as_deref() == Some(&[][..]) {
        return Some(format!("{name} holds files ({}), and the {want} holds none, its workers change them: commit and release them, or hand them over, first, or take {}+worker, which keeps them", held(&out), rs.join("+")));
    }
    if !out.is_empty() {
        let al = allowed.unwrap_or_default();
        return Some(format!("{name} holds {} ({}), and the {want} claims only {}: commit and release them, or hand them over, first", if al == ["docs/"] { "code files".to_string() } else { format!("files outside {}", al.join(", ")) }, held(&out), al.join(", ")));
    }
    None
}

/// Split an optional trailing `' on <globs>'` territory from a role spec, only when every comma-separated part after `'on'` looks like a path or glob (so a role in own words like `'translator on call'` stays intact).
pub fn split_role_territory(spec: &str) -> (String, Vec<String>) {
    static ON_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*(\S.*?)\s+on\s+(\S.*)$").unwrap());
    if let Some(c) = ON_RE.captures(spec) {
        let globs: Vec<String> = c[2]
            .split(',')
            .map(|x| x.trim().replace('\\', "/").trim_start_matches('/').to_string())
            .filter(|x| !x.is_empty())
            .collect();
        if !globs.is_empty() && globs.iter().all(|g| g.contains('/') || g.contains('*') || g.contains('.')) {
            return (c[1].trim().to_string(), globs);
        }
    }
    (spec.trim().to_string(), Vec::new())
}

/// Why `--session-role <name> <spec>` would be refused against `reg` and `roles`, or None when it can be taken.
/// Shared by `--session-role` and `@DESK --session-role` preflight so a refusal for held files (or a project/territory conflict) comes before the owner is asked to press y.
// Comment (decision): owner 2026-12-30: '--session-role <session> leader' was refused for held files only after the owner pressed y; one function checks the same role_problem rule before the desk tab asks
pub fn session_role_problem(reg: &Value, name: &str, spec: &str, roles: &Value) -> Option<String> {
    let (spec_clean, terr) = split_role_territory(spec);
    let raw_want = spec_clean.to_lowercase();
    let (want, role_set, worker_limit, _lens) = parse_role_spec(&raw_want, Some(roles));
    let want = want?;
    let (watch_only, adv_domain) = role_spec_flags(&raw_want);
    let Some(rec) = reg.get(name) else {
        let mut names: Vec<String> = reg.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
        names.sort();
        return Some(format!("no session named {name} here; sessions: {}", if names.is_empty() { "none".to_string() } else { names.join(", ") }));
    };
    let mut cand = if rec.is_object() { rec.clone() } else { json!({}) };
    cand["advisor_watch"] = json!(watch_only);
    cand["advisor_domain"] = json!(adv_domain);
    if !terr.is_empty() {
        cand["territory"] = json!(terr);
    }
    role_problem(reg, name, &cand, &want, roles, &role_set, worker_limit.as_deref(), watch_only, &adv_domain)
}

/// Preflight check for `@DESK --session-role <session> <role>` before it reaches the desk tab: returns the same refusal `session_role_cli` would print after y, or None when it can be queued.
pub fn desk_session_role_problem(argv: &[String], current_session: &str) -> Option<String> {
    let i = argv.iter().position(|a| a == "--session-role")?;
    let tail: Vec<String> = argv.iter().skip(i + 1).take_while(|a| !a.starts_with("--")).cloned().collect();
    if tail.len() < 2 {
        return None;
    }
    let name = &tail[0];
    let spec = tail[1..].join(" ");
    let mut reg = load_json(std::path::Path::new(&sessions_path()), json!({}));
    // Comment (order): a brand-new chat can send @SESSION and @DESK --session-role for itself in its first script before name_session writes its empty record to sessions.json
    if name == current_session && reg.get(name).is_none() {
        if let Some(o) = reg.as_object_mut() {
            o.insert(name.clone(), json!({}));
        }
    }
    let roles = Value::Object(l1_roles(None).into_iter().map(|(n, lim, b)| (n, json!([lim, b]))).collect());
    session_role_problem(&reg, name, &spec, &roles)
}

/// The [L1-Role] standing rule: active role set and its 2-scope boundaries.
pub fn role_rule(rec: &Value, roles: &[(String, String, String)], reg: Option<&Value>, name: Option<&str>) -> String {
    let defs = |r: &str| roles.iter().find(|(n, _, _)| n == r).map(|(_, _, b)| b.clone());
    let rs = session_roles(rec, reg, name);
    let rlabel = rs.join("+");
    let wlim = session_write_limit(rec, reg, name);
    let wdesc = match &wlim {
        Some(w) if w.is_empty() => "no file writes".to_string(),
        Some(w) => format!("write scope limited to {}", w.join(", ")),
        None => "write scope via @SCOPE".to_string(),
    };
    let terr = advisor_territory(rec);
    let tdesc = if terr.is_empty() { "project".to_string() } else { terr.join(", ") };
    let adesc = if rs.iter().any(|r| r == "advisor") && session_is_watch_advisor(rec) {
        format!("watch-only advisor ({tdesc}; reads & @CONTRACT visibility, no territory lock or @CONTRACT writes)")
    } else if rs.iter().any(|r| r == "advisor") {
        let dom = if truthy(vget(rec, "advisor_domain")) { format!(" [{}]", py_str(&rec["advisor_domain"])) } else { String::new() };
        format!("advisor_scope{dom}: {tdesc} (@CONTRACT allowed)")
    } else {
        "no advisor_scope (escalate design/contract needs to advisor or user)".to_string()
    };
    let rdesc = if !session_can_read(rec, reg, name) { " | no file reads (session states & orchestration only)" } else { "" };
    let explicit = truthy(vget(rec, "role")) || truthy(vget(rec, "roles"));
    if explicit {
        let r = session_role(rec);
        let lens_name = if truthy(vget(rec, "lens")) { py_str(&rec["lens"]) } else if r == "qa" { "qa".into() } else { String::new() };
        let lens_body = if lens_name.is_empty() { String::new() } else { l1_lenses_full(None).into_iter().find(|x| x.0 == lens_name).map(|x| x.4).unwrap_or_default() };
        let can_write = !matches!(&wlim, Some(w) if w.is_empty());
        let can_read = rdesc.is_empty();
        let body = if !lens_body.is_empty() { lens_body } else { join_role_bodies(&rs, can_read, can_write, &defs) };
        return format!("you hold [{rlabel}] ({wdesc}; {adesc}{rdesc}; changing it is the user's): {}", if body.is_empty() { "role not defined in workflow_commands.txt".to_string() } else { body });
    }
    format!("default role set [{rlabel}] ({wdesc}; {adesc}): one session wears both worker and advisor on its project by default (no split needed); these are privileges, what you may do, and no role: the role, what you owe, is picked with @ROLE (below)")
}

// Comment (decision): hybrid leader+worker or leader+advisor roles inherit reads/writes from their companion role, so drop leader's standalone "orchestration-only role (no file reads or writes): " lead-in to avoid contradicting the header permissions.
fn join_role_bodies(rs: &[String], can_read: bool, can_write: bool, defs: &dyn Fn(&str) -> Option<String>) -> String {
    if rs.len() == 1 {
        return defs(&rs[0]).unwrap_or_default();
    }
    rs.iter()
        .filter_map(|x| {
            let mut d = defs(x)?;
            if x == "leader" && (can_read || can_write) {
                if let Some(rest) = d.strip_prefix("orchestration-only role (no file reads or writes): ") {
                    d = if can_write {
                        format!("orchestration: {rest}")
                    } else {
                        format!("orchestration (no file writes): {rest}")
                    };
                }
            }
            Some(d)
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

/// Why this chat may not give role on its own (None when it may).
pub fn role_grant_problem(reg: &Value, me: &str, role: &str, own: bool, role_set: &Value) -> Option<String> {
    // Comment (decision): owner 2026-12-15: only a leader spawns a leader or another role, and a promotion needs the owner's approval; in auto-shell every @SPLIT already waits for the owner's y in the desk, so this binds what a chat does alone (its own @ROLE, a leader's unattended splits)
    let rs: Vec<String> = if role_set.as_array().map(|a| !a.is_empty()).unwrap_or(false) { strs(role_set) } else { vec![role.to_string()] };
    if rs == ["worker"] || !agent_mode() {
        return None;
    }
    let mine = if truthy(vget(reg, me)) { reg[me].clone() } else { json!({}) };
    let mine_rs = session_roles(&mine, Some(reg), Some(me));
    if own && rs.iter().any(|r| r == "leader") {
        return Some(format!("becoming the leader is the user's: '@DESK --session-role {me} {}' sent in a script (the user runs it with y in the desk tab)", rs.join("+")));
    }
    if !own && !mine_rs.iter().any(|r| r == "leader") {
        return Some(format!("only a leader gives a new session a role other than worker, and {me} holds [{}]: split it as a worker, or leave it to a @SPLIT the user approves in the desk tab", mine_rs.join("+")));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lead_keeps_its_files_only_with_the_worker_role() {
        let reg = json!({"c": {"scope": {"paths": ["src/a.rs"]}}});
        let roles = json!({"worker": ["", "w"], "advisor": ["", "a"], "leader": ["no files; no reads", "l"]});
        let ask = |spec: &str| {
            let (want, set, limit, _) = parse_role_spec(spec, Some(&roles));
            role_problem(&reg, "c", &reg["c"], &want.unwrap(), &roles, &set, limit.as_deref(), role_spec_flags(spec).0, "")
        };
        for spec in ["leader", "leader+advisor"] {
            let why = ask(spec).unwrap_or_default();
            assert!(why.contains("holds files (/src/a.rs)") && why.contains(&format!("take {spec}+worker")), "{spec}: {why}");
        }
        for spec in ["leader+worker", "leader+worker+advisor"] {
            assert_eq!(ask(spec), None, "{spec}");
        }
    }

    #[test]
    fn session_role_problem_matches_role_problem_before_desk_asks() {
        let reg = json!({
            "lead": {"scope": {"paths": ["src/a.rs"]}},
            "free": {},
            "adv": {"role": "advisor", "roles": ["advisor"], "territory": ["docs/"]},
        });
        let roles = json!({
            "worker": ["", "w"],
            "advisor": ["docs/ only", "a"],
            "leader": ["no files; no reads", "l"],
        });
        let why = session_role_problem(&reg, "lead", "leader", &roles).expect("refused for held files");
        assert!(why.contains("lead holds files (/src/a.rs)") && why.contains("take leader+worker"), "{why}");
        let why_la = session_role_problem(&reg, "lead", "leader+advisor", &roles).expect("refused for held files");
        assert!(why_la.contains("lead holds files (/src/a.rs)") && why_la.contains("take leader+advisor+worker"), "{why_la}");
        assert_eq!(session_role_problem(&reg, "lead", "leader+worker", &roles), None);
        assert_eq!(session_role_problem(&reg, "free", "leader", &roles), None);
        assert_eq!(session_role_problem(&reg, "lead", "developer", &roles), None);
        assert_eq!(session_role_problem(&reg, "lead", "translator on call", &roles), None);
        let terr = session_role_problem(&reg, "free", "advisor on docs/specs/", &roles).expect("territory overlap");
        assert!(terr.contains("adv is already the advisor"), "{terr}");
        let miss = session_role_problem(&reg, "ghost", "leader", &roles).expect("unknown session");
        assert!(miss.contains("no session named ghost"), "{miss}");
        assert_eq!(split_role_territory("advisor on src/, docs/"), ("advisor".to_string(), vec!["src/".to_string(), "docs/".to_string()]));
        assert_eq!(split_role_territory("translator on call"), ("translator on call".to_string(), Vec::<String>::new()));
    }

    #[test]
    fn role_bits() {
        let t = "x\n- **L1 Role \u{2014} `[worker]`:** `writes code`\n- **L1 Role \u{2014} `[advisor]` (one per project; docs/ only):** `advises`\n- **L1 Lens - `[ba]` (advisor; behavior):** `behaviour`\n- **L1 Lens - `[pm]` (leader+advisor; plan; watch):** `plans`\n";
        assert_eq!(l1_roles(Some(t)), vec![("worker".into(), "".into(), "writes code".into()), ("advisor".into(), "one per project; docs/ only".into(), "advises".into())]);
        assert_eq!(l1_lenses_full(Some(t))[1], ("pm".into(), "leader+advisor".into(), "plan".into(), "watch".into(), "plans".into()));
        assert_eq!(l1_lenses(Some(t))[1].1, "leader");
        assert_eq!(limit_paths("one per project; docs/ only"), Some(vec!["docs/".to_string()]));
        assert_eq!(limit_paths("only tests/, /docs/"), Some(vec!["tests/".to_string(), "docs/".into()]));
        assert_eq!(limit_paths("no files"), Some(vec![]));
        assert_eq!(limit_paths(""), None);
        assert_eq!(session_roles(&json!({}), None, None), vec!["worker", "advisor"]);
        assert_eq!(session_roles(&json!({"role": "qa"}), None, None), vec!["advisor", "worker"]);
        assert_eq!(session_roles(&json!({"roles": ["Guide", "qa"]}), None, None), vec!["advisor", "worker"]);
        assert_eq!(session_role(&json!({"roles": ["worker", "leader"]})), "leader");
        let fake_def = |r: &str| match r {
            "leader" => Some("orchestration-only role (no file reads or writes): watch session states".to_string()),
            "worker" => Some("mutate and verify files".to_string()),
            "advisor" => Some("read-only epistemic role (zero file writes): probe codebase".to_string()),
            _ => None,
        };
        let lw = join_role_bodies(&["leader".into(), "worker".into()], true, true, &fake_def);
        assert!(!lw.contains("no file reads or writes"), "hybrid leader+worker must not claim no reads/writes: {lw}");
        assert!(lw.starts_with("orchestration: watch session states | mutate and verify files"), "got: {lw}");
        let la = join_role_bodies(&["leader".into(), "advisor".into()], true, false, &fake_def);
        assert!(!la.contains("no file reads or writes"), "hybrid leader+advisor must not claim no reads: {la}");
        assert!(la.starts_with("orchestration (no file writes): watch session states | read-only epistemic role"), "got: {la}");
        let pure_l = join_role_bodies(&["leader".into()], false, false, &fake_def);
        assert!(pure_l.starts_with("orchestration-only role (no file reads or writes):"), "pure leader keeps full warning: {pure_l}");
        assert_eq!(session_write_limit(&json!({"role": "leader"}), None, None), Some(vec![]));
        assert_eq!(session_write_limit(&json!({"role": "qa"}), None, None), Some(vec!["tests/".to_string(), "docs/debug/".into()]));
        assert!(session_is_watch_advisor(&json!({"lens": "pm"})) && !session_is_watch_advisor(&json!({})));
        let allowed = vec!["docs/".to_string()];
        assert_eq!(outside_paths(&["docs/a.md".into(), "src/x.rs".into()], Some(&allowed)), vec!["src/x.rs"]);
        assert!(outside_paths(&["src/x.rs".into()], None).is_empty());
        let roles = vec![("advisor".to_string(), "without l1-debug, L1-Script".to_string(), "b".to_string())];
        assert_eq!(role_without("advisor", &roles).into_iter().collect::<Vec<_>>(), vec!["[l1-debug]", "[l1-script]"]);
    }
}
