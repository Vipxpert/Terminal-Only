// /llm_harness/rust/crates/harness-core/src/engine/r2/contracts.rs
// harness.py 7792-7905: contract pins and binding, @CONTRACT / @CONTRACT_CLOSE / @CONTRACTS, --contract-close, and the session line text.

use super::advisors::*;
use super::pyutil::*;
use super::scopes::*;
use super::sessions::*;
use super::state::*;
use super::stubs::*;
use super::unfinished::*;
use crate::engine::common::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;

/// The pins an advisor with <territory> may not set: one outside every territory glob, except tests/<p> when src/<p> lies inside ([] for an advisor of the whole project).
pub fn contract_pin_outside(pins: &[String], territory: &[String]) -> Vec<String> {
    // Comment (decision): owner 2026-12-15: a contract binds without the user's y, so its advisor may pin only inside the territory the user gave it; the tests twin of a src path is allowed so a qa kept to tests/ is not blind to the contract it tests
    let bases: Vec<String> = territory.iter().map(|t| literal_base(&scope_item(t).0)).collect();
    if territory.is_empty() || bases.iter().any(|b| b.is_empty()) {
        return vec![];
    }
    let mut out = vec![];
    for p in pins {
        let pb = literal_base(&scope_item(p).0);
        let mut cands = vec![pb.clone()];
        if let Some(rest) = pb.strip_prefix("tests/") {
            cands.push(format!("src/{rest}"));
        }
        if !bases.iter().any(|b| cands.iter().any(|c| c == b || c.starts_with(&format!("{b}/")))) {
            out.push(p.clone());
        }
    }
    out
}

/// [(id, contract)] binding session <me>: the open contracts with a pin over the files it holds or watches, its own left out.
pub fn contracts_for(reg: &Value, me: Option<&str>, cs: Option<&Value>) -> Vec<(String, Value)> {
    let rec = me.map(|m| vget(reg, m)).filter(|r| r.is_object()).cloned().unwrap_or_else(|| json!({}));
    let mut targets = held_paths(&rec);
    if session_is_watch_advisor(&rec) {
        for p in advisor_territory(&rec) {
            if !targets.contains(&p) {
                targets.push(p);
            }
        }
    }
    let cs = match cs {
        Some(c) => c.clone(),
        None => load_contracts(Some(reg)),
    };
    let mut items: Vec<(String, Value)> = cs.as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
    items.sort_by(|a, b| a.0.cmp(&b.0));
    items
        .into_iter()
        .filter(|(_, c)| {
            let by = vget(c, "by");
            let not_mine = match me { Some(m) => by.as_str() != Some(m), None => !by.is_null() };
            let paths: Vec<String> = vget(c, "paths").as_array().map(|a| a.iter().map(vstr).collect()).unwrap_or_default();
            not_mine && !targets.is_empty() && territory_overlap(&targets, &paths)
        })
        .collect()
}

/// One contract as the footer and @CONTRACTS show it, always with the advisor that set it, never as the user's.
pub fn contract_line(k: &str, c: &Value, reg: &Value) -> String {
    let by = { let b = vtext(vget(c, "by")); if b.is_empty() { "?".to_string() } else { b } };
    let who = if vget(reg, &by).is_object() {
        by.clone()
    } else {
        let op = vtext(vget(c, "opener"));
        format!("{} (ended: ask {}, then the user)", by, if op.is_empty() { "the user" } else { &op })
    };
    let paths: Vec<String> = vget(c, "paths").as_array().map(|a| a.iter().map(vstr).collect()).unwrap_or_default();
    format!("CONTRACT {}, set by advisor {}, for {}{}: {}", k, who, paths.join(", "), if vget(c, "kind").as_str() == Some("standing") { " (standing)" } else { "" }, vtext(vget(c, "text")))
}

fn base_set(paths: &[String]) -> BTreeSet<String> {
    paths.iter().map(|p| literal_base(&scope_item(p).0)).collect()
}

/// One @CONTRACT, @CONTRACT_CLOSE or @CONTRACTS -> the text it prints; a change is saved here.
pub fn contract_op(reg: &Value, cs: &mut Value, me: Option<&str>, op: &Value) -> String {
    let rec = me.map(|m| vget(reg, m)).filter(|r| r.is_object()).cloned().unwrap_or_else(|| json!({}));
    let action = vtext(vget(op, "action"));
    if action == "list" {
        let mut items: Vec<(String, Value)> = cs.as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
        items.sort_by(|a, b| a.0.cmp(&b.0));
        let body = items.iter().map(|(k, c)| format!("  {}", contract_line(k, c, reg))).collect::<Vec<_>>().join("\n");
        return format!("\n=== CONTRACTS (set by advisors; a note of the user's outranks any) ===\n{}", if body.is_empty() { "  no open contracts".to_string() } else { body });
    }
    if action == "bad" {
        return "  [CONTRACT REFUSED] the form is '@CONTRACT [standing] <glob>, ... | <text>'. Nothing changed.".into();
    }
    if action == "close" {
        let id = vtext(vget(op, "id"));
        let c = vget(cs, &id).clone();
        let by = vget(&c, "by").clone();
        let allowed = [by.clone(), vget(&c, "opener").clone(), vget(vget(reg, &vtext(&by)), "created_by").clone()];
        let me_in = me.map(|m| allowed.iter().any(|a| a.as_str() == Some(m))).unwrap_or(false);
        if !truthy(&c) || me.map(|m| m.is_empty()).unwrap_or(true) || !me_in {
            let why = if !truthy(&c) {
                format!("no open contract {id}")
            } else {
                format!("{} is {}'s: only it, the session that opened that work ({}) or the user closes it ('@DESK --contract-close {}' sent in a script); ask {} by @MESSAGE", id, vstr(&by), vget_or(&c, "opener", "None"), id, vstr(&by))
            };
            return format!("  [CONTRACT REFUSED] {why}. Nothing changed.");
        }
        if let Some(o) = cs.as_object_mut() {
            o.remove(&id);
        }
        save_contracts(cs);
        return format!("  [CONTRACT CLOSED] {id}");
    }
    let me_s = me.unwrap_or("");
    if me_s.is_empty() || !session_has_advisor(&rec, Some(reg), me) {
        return format!("  [CONTRACT REFUSED] only an advisor sets a contract, and this session holds [{}] (no advisor_scope): a decision its files need goes to the advisor of those files by @MESSAGE. Nothing changed.", session_roles(&rec, Some(reg), me).join(", "));
    }
    let paths: Vec<String> = vget(op, "paths").as_array().map(|a| a.iter().map(vstr).collect()).unwrap_or_default();
    let text = vtext(vget(op, "text"));
    let outside = contract_pin_outside(&paths, &advisor_territory(&rec));
    if paths.is_empty() || text.is_empty() || !outside.is_empty() {
        let why = if !outside.is_empty() {
            format!("{} lies outside this advisor's territory ({})", outside.join(", "), advisor_territory(&rec).join(", "))
        } else {
            "it needs at least one glob and a text".to_string()
        };
        return format!("  [CONTRACT REFUSED] {why}. Nothing changed.");
    }
    let kind = if truthy(vget(op, "standing")) { "standing" } else { "delivery" };
    if kind == "standing" {
        let bases = base_set(&paths);
        let mut used = 0usize;
        if let Some(o) = cs.as_object() {
            for c in o.values() {
                let cp: Vec<String> = vget(c, "paths").as_array().map(|a| a.iter().map(vstr).collect()).unwrap_or_default();
                if vget(c, "kind").as_str() == Some("standing") && !bases.is_disjoint(&base_set(&cp)) {
                    used += clen(&vtext(vget(c, "text")));
                }
            }
        }
        if used + clen(&text) > CONTRACT_STANDING_CAP {
            return format!("  [CONTRACT REFUSED] standing contracts on {} would hold {} characters, past the cap of {}: fold the old ones into one shorter contract (close them, then set it) first. Nothing changed.", bases.into_iter().collect::<Vec<_>>().join(", "), used + clen(&text), CONTRACT_STANDING_CAP);
        }
    }
    let parent = vtext(vget(&rec, "created_by"));
    let opener = if vget(reg, &parent).is_object() { parent } else { me_s.to_string() };
    let cid = next_contract_id(cs);
    cs[cid.as_str()] = json!({"by": me_s, "paths": paths, "text": text, "kind": kind, "opener": opener, "at": now()});
    save_contracts(cs);
    format!("  [CONTRACT SET] {} ({}): it binds every session holding files under {}, shown in its footer with your name; {}", cid, kind, paths.join(", "), if kind == "standing" { "it stays until it is closed".to_string() } else { format!("it closes when {opener} ends, the session that opened this work, not when you do") })
}

/// @CONTRACT [standing] <globs> | <text>, @CONTRACT_CLOSE <id>, @CONTRACTS (owner, 2026-12-15).
pub fn contract_directive(p: &Value) -> Result<(), String> {
    for op in vget(p, "contracts").as_array().cloned().unwrap_or_default() {
        let msg = {
            let _lock = state_lock("contract_directive")?;
            let reg = load_json(Path::new(&sessions_path()), json!({}));
            let mut cs = load_contracts(Some(&reg));
            let sess = vget(p, "session").as_str().map(String::from);
            contract_op(&reg, &mut cs, sess.as_deref(), &op)
        };
        println!("{msg}");
    }
    Ok(())
}

/// User-only command: harness.py --workspace <folder> --contract-close <id> closes any contract, whoever set it; a script can never run it.
pub fn contract_close_cli() -> Result<(), String> {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let i = args.iter().position(|a| a == "--contract-close").unwrap_or(0);
    let cid = args.get(i + 1).filter(|a| !a.starts_with("--")).cloned().unwrap_or_default().to_uppercase();
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() || cid.is_empty() {
        println!("usage: harness.py --workspace <project folder> --contract-close <contract id>{}", if !err.is_empty() { format!(" | {err}") } else { String::new() });
        return Ok(());
    }
    let found = {
        let _lock = state_lock("contract_close_cli")?;
        let mut cs = load_contracts(None);
        let found = cs.as_object_mut().and_then(|o| o.remove(&cid)).map(|v| truthy(&v)).unwrap_or(false);
        if found {
            save_contracts(&cs);
        }
        found
    };
    println!("{}", if found { format!("CONTRACT CLOSED BY THE USER: {cid}") } else { format!("CONTRACT NOT CLOSED: no open contract {cid} here") });
    Ok(())
}

/// The contracts binding this chat's work (contracts_for).
pub fn foot_contracts() -> Vec<(String, Value)> {
    contracts_for(&foot_reg(), foot_session().as_deref(), None)
}

/// The advisor of this chat's work (advisor_for), or None.
pub fn foot_advisor() -> Option<String> {
    advisor_for(&foot_reg(), foot_session().as_deref().unwrap_or(""))
}

pub fn recent_milestones(rec: &Value) -> Vec<Value> {
    let ms: Vec<Value> = vget(rec, "milestones").as_array().cloned().unwrap_or_default().into_iter().filter(|m| now() - py_float(vget(m, "time")) < 7.0 * 86400.0).collect();
    let n = ms.len();
    ms.into_iter().skip(n.saturating_sub(3)).collect()
}

pub fn session_describe(rec: &Value, own: bool, reg: Option<&Value>, name: Option<&str>) -> String {
    let age = now() - py_float(vget(rec, "last_active"));
    let when = if age < 7200.0 {
        format!("{}m ago", (age / 60.0).floor() as i64)
    } else if age < 3.0 * 86400.0 {
        format!("{}h ago", (age / 3600.0).floor() as i64)
    } else {
        format!("{}d ago, IDLE (no script for days: the user may end it, or a chat may @TAKEOVER it)", (age / 86400.0).floor() as i64)
    };
    let sc = vget(rec, "scope");
    let paths: Vec<String> = if truthy(sc) { vget(sc, "paths").as_array().map(|a| a.iter().map(vstr).collect()).unwrap_or_default() } else { vec![] };
    // Comment (decision): this chat's own path list printed on every run; it prints in full once per rules window and whenever it changes, then as a count
    let short = own && !paths.is_empty() && !super::footlines::refresh_now() && !gloss_due(&format!("LINE scope#{}", &sha256_hex(paths.join("\n").as_bytes())[..8]));
    let aim = { let a = vtext(vget(sc, "aim")); if a.is_empty() { "no aim".to_string() } else { a } };
    let scope = scope_text(&aim, &paths, truthy(sc), short);
    let rs = session_roles(rec, reg, name);
    let wlim = session_write_limit(rec, reg, name);
    let rtxt = format!("{}{}", role_text(rec), format_roles_with_write_perm(&rs, wlim.as_deref()));
    let brake = if truthy(vget(rec, "brake")) { format!(" | BRAKED by {}", vstr(vget(vget(rec, "brake"), "from"))) } else { String::new() };
    let (me_owner, me_machine) = (session_owner_id(), session_machine_id());
    let owner = vtext(vget(rec, "owner"));
    let own_txt = if !owner.is_empty() && (me_owner.is_empty() || owner.to_lowercase() != me_owner.to_lowercase()) { format!(" | owner: {owner}") } else { String::new() };
    let lm = vtext(vget(rec, "last_machine"));
    let mach_txt = if !lm.is_empty() && lm != me_machine { format!(" | on {lm}") } else { String::new() };
    let link = if valid_link(vget(rec, "link").as_str()) {
        format!(" | chat: {}", vstr(&rec["link"]))
    } else if truthy(vget(rec, "host_session_id")) {
        let h = vtext(vget(rec, "host"));
        format!(" | host: {} session {}", if h.is_empty() { "agent" } else { &h }, vstr(&rec["host_session_id"]))
    } else {
        String::new()
    };
    let head = if truthy(vget(rec, "unclaimed")) {
        format!("UNCLAIMED, set up by {}, brief: {} | ", vget_or(rec, "created_by", "?"), cprefix(&vtext(vget(rec, "brief")), 200))
    } else {
        String::new()
    };
    let raim = { let a = vtext(vget(rec, "aim")); if a.is_empty() { "not set".to_string() } else { a } };
    format!("{}aim: {}{}{}{} | write scope: {} | last {}, {}{}{}", head, raim, rtxt, own_txt, mach_txt, scope, vget_or(rec, "last_script", "?"), when, brake, link)
}

/// `| role: <job> (<state>)` for a session line, or `| NO ROLE: ...` while none is recorded: the role is what the session is for, and it comes before the privileges, which only say what it may do (docs/specs/team-and-roles.md 1).
pub fn role_text(rec: &Value) -> String {
    let job = crate::engine::r3::gate_job(rec);
    if job.is_empty() {
        let hint = vtext(vget(rec, "job_hint"));
        return format!(" | NO ROLE: pick one with @ROLE {}", if hint.is_empty() { "<role>" } else { hint.as_str() });
    }
    format!(" | role: {job} ({})", crate::engine::r3::duty_state(rec))
}

/// The write scope on a session line: its aim and paths, or, when `short` (shown earlier in this rules window and no refresh since), the aim and a count.
pub fn scope_text(aim: &str, paths: &[String], has_scope: bool, short: bool) -> String {
    if short {
        format!("{} ({} path{}, listed in full earlier in this rules window)", aim, paths.len(), if paths.len() == 1 { "" } else { "s" })
    } else if has_scope {
        format!("{} ({})", aim, paths.join(", "))
    } else {
        "none".to_string()
    }
}

/// Format `| may: ...` (the privileges) for `THIS SESSION:` with an explicit write-permission suffix when restricted (stays visible even under compact L1).
pub fn format_roles_with_write_perm(roles: &[String], write_limit: Option<&[String]>) -> String {
    if roles.is_empty() {
        return String::new();
    }
    match write_limit {
        Some(lim) if lim.is_empty() => format!(" | may: {} (read-only)", roles.join(", ")),
        Some(lim) => format!(" | may: {} ({} only)", roles.join(", "), lim.join(", ")),
        None => format!(" | may: {}", roles.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contract_line_text() {
        let c = json!({"by": "ba", "paths": ["docs/a", "docs/b"], "kind": "standing", "text": "keep it", "opener": "lead"});
        assert_eq!(contract_line("C001", &c, &json!({"ba": {}})), "CONTRACT C001, set by advisor ba, for docs/a, docs/b (standing): keep it");
        assert_eq!(contract_line("C001", &c, &json!({})), "CONTRACT C001, set by advisor ba (ended: ask lead, then the user), for docs/a, docs/b (standing): keep it");
    }

    #[test]
    fn contract_op_list_and_bad() {
        let mut cs = json!({});
        assert_eq!(contract_op(&json!({}), &mut cs, Some("x"), &json!({"action": "list"})), "\n=== CONTRACTS (set by advisors; a note of the user's outranks any) ===\n  no open contracts");
        assert!(contract_op(&json!({}), &mut cs, Some("x"), &json!({"action": "bad"})).starts_with("  [CONTRACT REFUSED] the form"));
        assert_eq!(contract_op(&json!({}), &mut cs, Some("x"), &json!({"action": "close", "id": "C009"})), "  [CONTRACT REFUSED] no open contract C009. Nothing changed.");
    }

    #[test]
    fn format_roles_with_write_perm_cases() {
        assert_eq!(format_roles_with_write_perm(&[], None), "");
        assert_eq!(
            format_roles_with_write_perm(&["worker".into(), "advisor".into()], None),
            " | may: worker, advisor"
        );
        assert_eq!(
            format_roles_with_write_perm(&["advisor".into()], Some(&[])),
            " | may: advisor (read-only)"
        );
        assert_eq!(
            format_roles_with_write_perm(&["advisor".into(), "worker".into()], Some(&["docs/".into()])),
            " | may: advisor, worker (docs/ only)"
        );
    }
}
