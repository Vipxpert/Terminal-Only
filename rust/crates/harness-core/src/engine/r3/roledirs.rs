// /llm_harness/rust/crates/harness-core/src/engine/r3/roledirs.rs
// harness.py 16749-16933: @ROLE and --session-role, @TAKEOVER, @STEWARD and --merge.

use super::stubs::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::LazyLock;

fn roles_value() -> Value {
    Value::Object(l1_roles(None).into_iter().map(|(n, lim, b)| (n, json!([lim, b]))).collect())
}

fn yes(ans: &str) -> bool {
    ["", "y", "yes"].contains(&ans.trim().to_lowercase().as_str())
}

fn clean(s: &str) -> String {
    crate::engine::r2::names::clean_session_name(s)
}

/// Sets role, roles and the role's optional keys on a session record (a None drops the key).
fn set_role(rec: &mut Value, want: &str, role_set: &Value, worker_limit: &Option<Vec<String>>, watch_only: bool, adv_domain: &str, lens: &Option<(String, String, String, String)>) {
    rec["role"] = json!(want);
    rec["roles"] = role_set.clone();
    let items: [(&str, Option<Value>); 4] = [
        ("worker_limit", worker_limit.as_ref().map(|w| json!(w))),
        ("advisor_watch", if watch_only { Some(json!(true)) } else { None }),
        ("advisor_domain", if adv_domain.is_empty() { None } else { Some(json!(adv_domain)) }),
        ("lens", lens.as_ref().map(|l| json!(l.0))),
    ];
    let o = rec.as_object_mut().unwrap();
    // Comment (decision): a role given anew starts open, whatever the last one ended as; plain privileges leave the role's name as it is
    o.remove("duty");
    if let Some(l) = lens {
        o.insert("job".into(), json!(l.0));
        o.remove("job_hint");
    }
    for (k, v) in items {
        match v {
            Some(v) => {
                o.insert(k.into(), v);
            }
            None => {
                o.remove(k);
            }
        }
    }
}

/// The role name in words the harness does not define, or None when they cannot be one ('+' joins privileges, so an unknown part there is a mistake, never a name).
fn own_wording(spec: &str) -> Option<String> {
    let s = spec.split_whitespace().collect::<Vec<_>>().join(" ");
    let ok = !s.is_empty() && s.chars().count() <= 60 && !s.starts_with('-') && !s.contains('+') && !s.chars().any(|c| c.is_control()) && s.chars().any(|c| c.is_alphabetic());
    ok.then_some(s)
}

/// Gives a session a role by name alone: its privileges and file limits stay.
fn set_job_only(rec: &mut Value, job: &str) {
    // Comment (invariant): a qa or pm lens also makes the advisor part watch-only, so that is kept on its own key before the lens name goes, or naming a role would widen what the session may do
    let watch = session_is_watch_advisor(rec);
    if !rec.is_object() {
        *rec = json!({});
    }
    let o = rec.as_object_mut().unwrap();
    for k in ["duty", "job_hint", "lens"] {
        o.remove(k);
    }
    if watch {
        o.insert("advisor_watch".into(), json!(true));
    }
    o.insert("job".into(), json!(job));
}

/// '@ROLE <a role of workflow_commands.txt's L1 Duty lines>': a session with no role picks it and keeps its privileges; changing one already picked is the user's (asked at the terminal in a manual chat, @DESK in auto-shell).
fn pick_job(me: &str, job: &str, d: &DutyDef, own: bool) -> Result<(), String> {
    let _lock = state_lock("role_directive")?;
    let mut reg = load_json(Path::new(&sessions_path()), json!({}));
    if !reg[me].is_object() {
        reg[me] = json!({});
    }
    // Comment (decision): PM-363: the stand-in only satisfies the gate; it is no pick, so a session's first @ROLE is always its own, and no terminal question waits on it
    let had = super::duty::recorded_job(&reg[me]);
    if had.eq_ignore_ascii_case(job) && !duty_closed(&reg[me]) {
        println!("  [ROLE] {me} already has the role {job}; nothing changed");
        return Ok(());
    }
    if !had.is_empty() {
        let ask = format!("'@DESK --session-role {me} {job}' sent in a script (it opens in the user's desk tab, where they run it with y)");
        if agent_mode() {
            println!("  [ROLE REFUSED] {me} picked the role {had} earlier, and changing a picked role is the user's: {ask}. Nothing changed.");
            return Ok(());
        }
        let ans = ask_console(&format!("\nThe AI asks to change session {me}'s role from {had} to {job}.\nPress Enter or y to agree, or type n to keep {had}: "), true);
        if !ans.as_deref().is_some_and(yes) {
            println!("  [ROLE REFUSED] {me} keeps the role {had}: changing a picked role is the user's ({}). Nothing changed.", if ans.is_none() { ask } else { "you answered no".to_string() });
            return Ok(());
        }
    }
    set_job_only(&mut reg[me], job);
    if let Some(o) = reg[me].as_object_mut() {
        if own {
            o.insert("job_text".into(), json!(d.text));
        } else {
            o.remove("job_text");
        }
    }
    let _ = save_json(Path::new(&sessions_path()), &reg);
    println!("  [ROLE] {me} {} the role {job}: {} | its privileges stay as they were; changing the role later is the user's", if had.is_empty() { "picked" } else { "now has (by your answer at the terminal)" }, d.text);
    Ok(())
}

/// @ROLE <name or a+b>: this session picks its role set, once; @ROLE list describes them. Changing a picked role is the user's.
pub fn role_directive(p: &Value) -> Result<(), String> {
    // Comment (decision): owner 2026-12-12 & 2026-12-16: 3 orthogonal primitives (worker, advisor, leader) + 2 scopes (worker_scope, advisor_scope); a default session holds [worker, advisor] until narrowed
    let me = vtext(vget(p, "session"));
    let raw_want = if truthy(vget(p, "role")) { vtext(&p["role"]) } else { "list".into() };
    let roles = roles_value();
    let role_list = l1_roles(None);
    if raw_want == "list" {
        println!("  [ROLES] default session holds [worker, advisor] on its project (or pure [worker] when an advisor already owns its territory); @ROLE <name or a+b> narrows it once, and a later change is the user's:");
        for (n, lim, b) in &role_list {
            println!("    {n}{}: {b}", if lim.is_empty() { String::new() } else { format!(" ({lim})") });
        }
        for (n, rspec, t, lim, b) in l1_lenses_full(None) {
            println!("    lens {n} = {rspec} ({t}{}): {b}", if lim.is_empty() { String::new() } else { format!("; {lim}") });
        }
        return Ok(());
    }
    if truthy(vget(p, "side")) || truthy(vget(p, "repeatable")) || me.is_empty() {
        println!("  [ROLE REFUSED] it needs a numbered script with an @SESSION line (not @SIDE or @REPEATABLE). Nothing changed.");
        return Ok(());
    }
    // Comment (decision): PM-310 (owner via the leader, 2026-12-24): a role says what is owed and privileges what is allowed, so a chat's pick of a role keeps the privileges it holds, developer and the lens roles too, and only the owner's own change narrows them; a role in its own words names what it delivers and when it ends, and is never bent into a preset; leader stays on the privilege path, since it is a privilege as well
    {
        let (head, rest) = match raw_want.split_once('|') {
            Some((a, b)) => (a.trim().to_string(), Some(b.to_string())),
            None => (raw_want.trim().to_string(), None),
        };
        let defs = l1_duties(None);
        // Comment (invariant): PM-363: here the stand-in counts, as it does at the gate, so the suites' sessions keep the privilege path; only pick_job's 'already has a role' ignores it
        let has_job = !super::duty::gate_job(vget(&load_json(Path::new(&sessions_path()), json!({})), &me)).is_empty();
        // Comment (decision): PM-314: a chat that followed the old wording sent '@ROLE worker', then was refused '@ROLE leader' as a change of a picked role and locked itself out; while a session has no role a privilege word changes nothing, and its first pick of a role, leader included, is its own
        if !has_job && rest.is_none() && !head.is_empty() && head.split('+').all(|w| matches!(w.trim(), "worker" | "advisor")) {
            println!("  [ROLE REFUSED] '{head}' is a privilege, not a role, so while {me} has no role it changes nothing: pick the role your aim calls for, '@ROLE developer' for the code a worker builds, or another of @ROLE list, or one in your own words '@ROLE <name> | delivers <what> | ends when <when>'. Nothing changed.");
            return Ok(());
        }
        if head.eq_ignore_ascii_case("leader") && !has_job && rest.is_none() {
            let d = duty_def("leader", &defs).cloned().unwrap_or(DutyDef { name: "leader".into(), accepted: false, text: "delivers the user's whole request, landed where they expect it; ends when every part is landed or owned by another session".into() });
            return pick_job(&me, "leader", &d, false);
        }
        // Comment (decision): owner 2026-12-23 (docs/specs/team-and-roles.md 1): a session can have several roles at once; until 2026-12-29 '@ROLE leader+developer' was refused, so a chat that leads and builds stood in the registry as something else
        if let (true, None, Some(d)) = (head.contains('+'), rest.as_ref(), whole_duty(&head, &defs)) {
            return pick_job(&me, &d.name.clone(), &d, false);
        }
        if !head.eq_ignore_ascii_case("leader") || !has_job {
            if let (Some(d), None) = (duty_def(&head, &defs).cloned(), rest.as_ref()) {
                return pick_job(&me, &head, &d, false);
            }
            if let Some(rest) = rest {
                let part = |w: &str| rest.split('|').map(str::trim).find(|x| x.to_lowercase().starts_with(w)).map(|x| x[w.len()..].trim().to_string()).filter(|x| !x.is_empty());
                return match (own_wording(&head), part("delivers"), part("ends when")) {
                    (Some(name), Some(what), Some(when)) => pick_job(&me, &name, &DutyDef { name: name.clone(), accepted: true, text: format!("delivers {what}; ends when {when}") }, true),
                    _ => {
                        println!("  [ROLE REFUSED] a role in your own words names what it delivers and when it ends: '@ROLE <name> | delivers <what> | ends when <when>'. Nothing changed.");
                        Ok(())
                    }
                };
            }
        }
    }
    let (want, role_set, worker_limit, lens) = parse_role_spec(&raw_want, Some(&roles));
    let (watch_only, adv_domain) = role_spec_flags(&raw_want);
    let Some(want) = want else {
        let names: Vec<String> = role_list.iter().map(|r| r.0.clone()).collect();
        println!("  [ROLE REFUSED] no role named {raw_want}; roles: {} (or '+' combinations like leader+advisor), the roles of @ROLE list, or one in your own words: '@ROLE <name> | delivers <what> | ends when <when>'. Nothing changed.", if names.is_empty() { "none (workflow_commands.txt defines none)".to_string() } else { names.join(", ") });
        return Ok(());
    };
    let rs_label = strs(&role_set).join("+");
    let cur_label;
    let had;
    {
        let _lock = state_lock("role_directive")?;
        let mut reg = load_json(Path::new(&sessions_path()), json!({}));
        if !reg[&me].is_object() {
            reg[&me] = json!({});
        }
        let rec = reg[&me].clone();
        let closed = duty_closed(&rec);
        let cur = if closed || truthy(vget(&rec, "role")) || truthy(vget(&rec, "roles")) { Some(session_roles(&rec, None, None)) } else { None };
        let same = !closed && cur.as_ref().map(|c| json!(c) == role_set).unwrap_or(false) && rec["worker_limit"] == json!(worker_limit) && truthy(vget(&rec, "advisor_watch")) == watch_only && vtext(vget(&rec, "advisor_domain")) == adv_domain;
        let (job, new_job) = (vtext(vget(&rec, "job")), lens.as_ref().map(|l| l.0.clone()).unwrap_or_default());
        // Comment (decision): a session with no role yet may name one that keeps its privileges; any other change of a picked role stays the user's
        let first_job = same && job.is_empty() && !new_job.is_empty();
        if same && (new_job.is_empty() || new_job == job) {
            println!("  [ROLE] {me} already holds [{rs_label}]; nothing changed");
            return Ok(());
        }
        let mut cand = rec.clone();
        let terr = if truthy(vget(p, "territory")) { p["territory"].clone() } else { vget(&rec, "territory").clone() };
        cand["territory"] = if truthy(&terr) { terr } else { json!([]) };
        cand["advisor_watch"] = json!(watch_only);
        cand["advisor_domain"] = json!(adv_domain);
        let problem = role_grant_problem(&reg, &me, &want, true, &role_set).or_else(|| role_problem(&reg, &me, &cand, &want, &roles, &role_set, worker_limit.as_deref(), watch_only, &adv_domain));
        if let Some(pb) = problem {
            println!("  [ROLE REFUSED] {pb}. Nothing changed.");
            return Ok(());
        }
        if let Some(c) = cur.as_ref().filter(|_| !first_job) {
            let cl = c.join("+");
            // Comment (decision): owner 2026-12-16 (N015/N031): in manual chat (not agent_mode), confirm role changes directly at the user's terminal with ask_console instead of forcing @DESK --session-role (which is auto-shell only)
            if !agent_mode() {
                let ans = ask_console(&format!("\nThe AI asks to change session {me}'s role from [{cl}] to [{rs_label}] ({raw_want}).\nPress Enter or y to agree, or type n to keep [{cl}]: "), true);
                let Some(ans) = ans else {
                    println!("  [ROLE REFUSED] {me} picked [{cl}] earlier, and changing a picked role is the user's: '@DESK --session-role {me} {raw_want}' sent in a script (it opens in the user's desk tab, where they run it with y), or confirm '@ROLE {raw_want}' interactively at your terminal. Nothing changed.");
                    return Ok(());
                };
                if !yes(&ans) {
                    println!("  [ROLE REFUSED] you answered no; {me} stays [{cl}]. Nothing changed.");
                    return Ok(());
                }
            } else {
                println!("  [ROLE REFUSED] {me} picked [{cl}] earlier, and changing a picked role is the user's: '@DESK --session-role {me} {raw_want}' sent in a script (it opens in the user's desk tab, where they run it with y). Nothing changed.");
                return Ok(());
            }
        }
        let recm = &mut reg[&me];
        set_role(recm, &want, &role_set, &worker_limit, watch_only, &adv_domain, &lens);
        // Comment (decision): PM-287: leader is a privilege and a role with its own duty, so '@ROLE leader' records both
        if want == "leader" && super::duty::gate_job(recm).is_empty() {
            recm["job"] = json!("leader");
        }
        if truthy(vget(p, "territory")) {
            recm["territory"] = p["territory"].clone();
        }
        let _ = save_json(Path::new(&sessions_path()), &reg);
        had = cur.is_some();
        cur_label = cur.map(|c| c.join("+")).unwrap_or_default();
    }
    let changed_note = if had { format!(" (changed from [{cur_label}] by your answer at the terminal)") } else { String::new() };
    let lens_note = match &lens {
        Some(l) => format!(" | the {} lens: keep the {} tag in this session's @SESSION line ('| tags: ..., {}')", l.0, l.2, l.2),
        None => String::new(),
    };
    println!("  [ROLE] {me} now holds [{rs_label}]{changed_note}: its definition stays in the rules print as [L1-Role], and changing it is the user's{lens_note}");
    Ok(())
}

/// What the terminal asks the owner: the one rename question (names::rename_question), then how to answer.
pub fn rename_console_prompt(question: &str, me: &str) -> String {
    format!("\n{question}\nPress Enter or y to rename, or type n to keep {me}: ")
}

/// What the desk tab shows for the rename: the one rename question above the command a y runs.
pub fn rename_desk_script(question: &str, args: &str) -> String {
    let lines: Vec<String> = question.lines().map(|l| format!("# {l}")).collect();
    format!("{}\n@DESK {args}", lines.join("\n"))
}

/// Keeps the one rename question on the session's rename record, where the page reads it. -> the question.
// Comment (decision): leader PM-403: the terminal, the desk tab and the page say the same words, which name what moves and what keeps the old name, so the question is made once here from names::rename_question and kept with the record
pub fn keep_rename_question(me: &str, to: &str, why: &str) -> String {
    let q = crate::engine::r2::names::rename_question(me, to, why);
    if let Ok(_lock) = state_lock("rename_question") {
        let mut reg = load_json(Path::new(&sessions_path()), json!({}));
        if reg.get(me).is_some_and(|r| r.get("rename").is_some()) {
            reg[me]["rename"]["question"] = json!(q);
            let _ = save_json(Path::new(&sessions_path()), &reg);
        }
    }
    q
}

// Comment (decision): 2026-12-29: uncommitted files no longer hold back an approved rename, since the registry record, scope, undo journal (uncommitted-file ownership), trust, notes, contracts, messages and git holder all move with it; waiting on own_uncommitted deadlocked a session whose commit was refused under its old name
fn rename_busy(_me: &str) -> bool {
    false
}

/// @SESSION_NAME <new> | <why>: the chat asks the owner to rename its session (docs/specs/team-and-roles.md 1c); manual chat asks at the terminal, auto-shell in the desk tab, where y runs '--session-name <me> yes' and n keeps the name.
pub fn session_name_directive(p: &Value) -> Result<(), String> {
    let me = vtext(vget(p, "session"));
    let raw = vtext(vget(p, "session_name"));
    let (new, why) = match raw.split_once('|') { Some((n, w)) => (n.trim().to_string(), w.trim().to_string()), None => (raw.trim().to_string(), String::new()) };
    if me.is_empty() || new.is_empty() || why.is_empty() {
        println!("  [REFUSED] @SESSION_NAME needs this session's @SESSION line, the new name and why: '@SESSION_NAME <new name> | <why it fits the work>'. Nothing changed.");
        return Ok(());
    }
    let to = match crate::engine::r2::names::record_rename_ask(&me, &new, &why) {
        Ok(t) => t,
        Err(e) => { println!("  [REFUSED] @SESSION_NAME {new}: {e}. Nothing changed."); return Ok(()); }
    };
    let busy = rename_busy(&me);
    let question = keep_rename_question(&me, &to, &why);
    if !agent_mode() {
        let ans = ask_console(&rename_console_prompt(&question, &me), true);
        match ans {
            Some(a) => match crate::engine::r2::names::apply_name_answer(&me, yes(&a), busy) {
                Ok(s) => {
                    if s.starts_with("[RENAMED]") {
                        *CURRENT_SESSION.lock().unwrap() = Some(to.clone());
                    }
                    println!("  {s}");
                }
                Err(e) => println!("  [REFUSED] @SESSION_NAME {to}: {e}. Nothing changed."),
            },
            None => println!("  [RENAME ASKED] renaming {me} to {to} waits for the owner's y or n at a terminal ('--session-name {me} yes' or 'no'); the footer says so until then"),
        }
        return Ok(());
    }
    let ws = std::env::current_dir().map(|d| d.display().to_string()).unwrap_or_default();
    let args = format!("--session-name {me} yes");
    if !desk_available() || !desk_open(&me, &ws).map(|v| truthy(&v)).unwrap_or(false) {
        println!("  [RENAME ASKED] renaming {me} to {to} waits for the owner: no desk tab here, so the owner answers with the harness command --workspace '{ws}' --session-name {me} yes (or no)");
        return Ok(());
    }
    name_session(p);
    let mut item = desk_cmd_item(&me, &ws, &json!(["--session-name", me, "yes"]), &args);
    item["script"] = json!(rename_desk_script(&question, &args));
    crate::engine::r2::deskreview::keep_recommendation(&mut item, p, "");
    let _ = save_json(Path::new(&crate::engine::r2::desk::desk_item_path(&item)), &item);
    // Comment (decision): PM-345: one action is confirmed once, so an n pressed after the wait below must count too; the item is kept on the question and read again on the session's next run (rename_when_due)
    if let Ok(_lock) = state_lock("session_name_directive") {
        let mut reg = load_json(Path::new(&sessions_path()), json!({}));
        if reg.get(&me).is_some_and(|r| r.get("rename").is_some()) {
            reg[&me]["rename"]["desk_item"] = item.clone();
            let _ = save_json(Path::new(&sessions_path()), &reg);
        }
    }
    println!("  [DESK] renaming {me} to {to} ({why}) went to the tab 'chat {me}': the owner's y renames it, n keeps the name");
    let wait = std::env::var("LLM_HARNESS_DESK_WAIT").ok().and_then(|v| v.parse::<f64>().ok()).unwrap_or(900.0);
    // Comment (decision): a desk item runs one command and its n only cancels, so the n is recorded here; an n given after this wait leaves the question open, and the footer's NAME CHECK line keeps asking
    match desk_wait(&item, wait, Some(&ws)) {
        None => println!("  -> the owner has not answered yet; never send @SESSION_NAME again for it, the footer says when it is answered"),
        Some(r) if vget(&r, "state").as_str() == Some("ran") => {
            let reg = load_json(Path::new(&sessions_path()), json!({}));
            if reg.get(&to).is_some() {
                *CURRENT_SESSION.lock().unwrap() = Some(to.clone());
                println!("  [DESK] the owner answered y: session {me} is now {to}; send @SESSION {to} from now on");
            } else {
                println!("  [DESK] the owner answered y, and the desk command finished, but session {me} did not move to {to} yet; check the desk tab output");
            }
        }
        Some(_) => match crate::engine::r2::names::apply_name_answer(&me, false, busy) {
            Ok(s) => println!("  {s}"),
            Err(e) => println!("  [REFUSED] {e}"),
        },
    }
    Ok(())
}

/// User-only command: harness.py --workspace <folder> --session-name <session> yes|no, the owner's answer to the chat's @SESSION_NAME.
pub fn session_name_cli() -> Result<(), String> {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let i = args.iter().position(|a| a == "--session-name").unwrap_or(0);
    let rest: Vec<String> = args.iter().skip(i + 1).take(2).filter(|a| !a.starts_with("--")).cloned().collect();
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() {
        println!("{err}");
        return Ok(());
    }
    if rest.len() != 2 || !matches!(rest[1].to_lowercase().as_str(), "yes" | "no" | "y" | "n") {
        println!("  usage: --session-name <session> yes|no (the answer to the session's @SESSION_NAME)");
        return Ok(());
    }
    match crate::engine::r2::names::apply_name_answer(&rest[0], rest[1].to_lowercase().starts_with('y'), rename_busy(&rest[0])) {
        Ok(s) => println!("  {s}"),
        Err(e) => println!("  [REFUSED] {e}. Nothing changed."),
    }
    Ok(())
}

/// A rename the owner approved while the session was busy, taken on its first run with no unmerged work.
pub fn rename_when_due(me: &str) {
    let reg = load_json(Path::new(&sessions_path()), json!({}));
    let ask = vget(vget(&reg, me), "rename");
    let item = vget(ask, "desk_item");
    if item.is_object() && !truthy(vget(ask, "approved")) {
        let r = load_json(Path::new(&desk_result_path(item)), Value::Null);
        // Comment (decision): only the owner's n counts as an answer; an item taken back or left to expire leaves the question open
        if vget(&r, "state").as_str() == Some("cancelled") {
            match crate::engine::r2::names::apply_name_answer(me, false, rename_busy(me)) {
                Ok(s) => println!("  {s}"),
                Err(e) => println!("  [REFUSED] {e}"),
            }
            return;
        }
    }
    if crate::engine::r2::names::due_rename(vget(&reg, me), rename_busy(me)).is_some() {
        match crate::engine::r2::names::apply_name_answer(me, true, false) {
            Ok(s) => println!("  {s}"),
            Err(e) => println!("  [RENAME HELD] {e}"),
        }
    }
}

/// User-only command: harness.py --workspace <folder> --session-role <session> <role or a+b>.
pub fn session_role_cli() -> Result<(), String> {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let i = args.iter().position(|a| a == "--session-role").unwrap_or(0);
    let rest: Vec<String> = args.iter().skip(i + 1).take(2).filter(|a| !a.starts_with("--")).cloned().collect();
    let err = enter_workspace(arg_value("--workspace").as_deref());
    let roles = roles_value();
    // Comment (decision): PM-436 (owner via the leader, 2026-12-24): with PM-416 the owner sets lenses, and '<role> on <globs>' was a chat's way to an advisor territory, so none was left; the owner's spec carries it now, split off only when every part after 'on' is a path, so a role in own words such as 'translator on call' stays one
    let mut rest = rest;
    let mut terr: Vec<String> = Vec::new();
    if rest.len() == 2 {
        if let Some(c) = regex::Regex::new(r"(?i)^\s*(\S.*?)\s+on\s+(\S.*)$").unwrap().captures(&rest[1].clone()) {
            let globs: Vec<String> = c[2].split(',').map(|x| x.trim().replace('\\', "/").trim_start_matches('/').to_string()).filter(|x| !x.is_empty()).collect();
            if !globs.is_empty() && globs.iter().all(|g| g.contains('/') || g.contains('*') || g.contains('.')) {
                rest[1] = c[1].trim().to_string();
                terr = globs;
            }
        }
    }
    let raw_want = if rest.len() == 2 { rest[1].to_lowercase() } else { String::new() };
    let (want, role_set, worker_limit, lens) = parse_role_spec(&raw_want, Some(&roles));
    let (watch_only, adv_domain) = role_spec_flags(&raw_want);
    let joined = if raw_want.contains('+') { whole_duty(&raw_want, &l1_duties(None)).map(|d| d.name) } else { None };
    let own = if want.is_none() && err.is_empty() && rest.len() == 2 { joined.clone().or_else(|| own_wording(&rest[1])) } else { None };
    if let Some(job) = own {
        let name = &rest[0];
        let _lock = state_lock("session_role_cli")?;
        let mut reg = load_json(Path::new(&sessions_path()), json!({}));
        if reg.get(name).is_none() {
            let mut names: Vec<String> = reg.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
            names.sort();
            println!("SESSION ROLE NOT CHANGED: no session named {name} here; sessions: {}", if names.is_empty() { "none".to_string() } else { names.join(", ") });
            return Ok(());
        }
        let keeps = session_roles(&reg[name.as_str()], Some(&reg), Some(name)).join("+");
        set_job_only(&mut reg[name.as_str()], &job);
        let _ = save_json(Path::new(&sessions_path()), &reg);
        let defined: Vec<String> = l1_lenses(None).into_iter().map(|l| l.0).collect();
        println!("SESSION ROLE: {name} is now '{job}', {}; its privileges stay [{keeps}] (roles the harness defines: {})", if joined.is_some() { "several roles at once" } else { "a role in your own words" }, defined.join(", "));
        return Ok(());
    }
    let Some(want) = want.filter(|_| err.is_empty()) else {
        let names: Vec<String> = roles.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
        let lenses: Vec<String> = l1_lenses(None).into_iter().map(|l| l.0).collect();
        println!("usage: harness.py --workspace <project folder> --session-role <session> <{}> (or '+' combination like leader+advisor) or a lens <{}>{}", names.join("|"), lenses.join("|"), if err.is_empty() { String::new() } else { format!(" | {err}") });
        return Ok(());
    };
    let name = rest[0].clone();
    let was;
    {
        let _lock = state_lock("session_role_cli")?;
        let mut reg = load_json(Path::new(&sessions_path()), json!({}));
        if reg.get(&name).is_none() {
            let mut names: Vec<String> = reg.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
            names.sort();
            println!("SESSION ROLE NOT CHANGED: no session named {name} here; sessions: {}", if names.is_empty() { "none".to_string() } else { names.join(", ") });
            return Ok(());
        }
        let mut cand = reg[&name].clone();
        cand["advisor_watch"] = json!(watch_only);
        cand["advisor_domain"] = json!(adv_domain);
        if !terr.is_empty() {
            cand["territory"] = json!(terr);
        }
        if let Some(pb) = role_problem(&reg, &name, &cand, &want, &roles, &role_set, worker_limit.as_deref(), watch_only, &adv_domain) {
            println!("SESSION ROLE NOT CHANGED: {pb}");
            return Ok(());
        }
        let rec = reg[&name].clone();
        was = session_roles(&rec, Some(&reg), Some(&name)).join("+");
        set_role(&mut reg[&name], &want, &role_set, &worker_limit, watch_only, &adv_domain, &lens);
        if !terr.is_empty() {
            reg[&name]["territory"] = json!(terr);
        }
        let _ = save_json(Path::new(&sessions_path()), &reg);
    }
    println!("SESSION ROLE: {name} now holds [{}] (it held [{was}]){}; its chat reads the new definition as [L1-Role] in its next rules print", strs(&role_set).join("+"), if terr.is_empty() { String::new() } else { format!(", its advisor territory {}", terr.join(", ")) });
    Ok(())
}

fn ago_text(last: f64) -> String {
    let age = now() - last;
    if age < 7200.0 { format!("{}m ago", (age / 60.0).floor() as i64) } else { format!("{}h ago", (age / 3600.0).floor() as i64) }
}

/// @TAKEOVER <session>: this chat asks to absorb another chat's work, the same as the user's --merge; only the user's answer at the terminal does it.
pub fn takeover_directive(p: &Value) -> Result<(), String> {
    let src = clean(&vtext(vget(p, "takeover")));
    let me = vtext(vget(p, "session"));
    if truthy(vget(p, "side")) || truthy(vget(p, "repeatable")) || me.is_empty() {
        crate::engine::common::print("  [TAKEOVER REFUSED] it needs a numbered script with an @SESSION line (not @SIDE or @REPEATABLE). Nothing changed.");
        return Ok(());
    }
    let reg = load_json(Path::new(&sessions_path()), json!({}));
    if src.is_empty() || src == me || reg.get(&src).is_none() {
        let mut names: Vec<String> = reg.as_object().map(|o| o.keys().filter(|n| **n != me).cloned().collect()).unwrap_or_default();
        names.sort();
        crate::engine::common::print(&format!("  [TAKEOVER REFUSED] expected @TAKEOVER <another session>; sessions: {}. Nothing changed.", if names.is_empty() { "none".to_string() } else { names.join(", ") }));
        return Ok(());
    }
    let when = ago_text(py_float(vget(&reg[&src], "last_active")));
    // Comment (decision): a script can ask but never decide: another chat's work moves only on the user's own answer at the terminal, so no terminal means no change
    let Some(ans) = ask_console(&format!("\nSession {me} asks to take over what session {src} holds (its write scope, grants, notes, verdicts and unread messages; {src} was last active {when}).\n  What this is: a take-over moves everything that other chat holds (its claimed files, notes, messages) to this chat, so this chat continues its work; use it when that chat is finished or lost.\n  If you agree: the other session is merged into this one and its work is now this chat's.\nPress Enter to agree, or type n to leave it as it is: "), true) else {
        crate::engine::common::print("  [TAKEOVER NOT DONE] it needs you at a terminal to answer. Nothing changed; ask the user in Talk instead.");
        return Ok(());
    };
    if yes(&ans) {
        let src_rec = reg[&src].clone();
        merge_sessions(&src, &me)?;
        crate::engine::common::print(&format!("  [TAKEOVER] session {me} now holds what {src} held (your answer at the terminal)"));
        carry_role(&src, &src_rec, &me)?;
    } else {
        crate::engine::common::print(&format!("  [TAKEOVER NOT DONE] you answered no; {src} keeps its work"));
    }
    Ok(())
}

/// Remove a session record from sessions.json and wake any sessions waiting on its scope. Returns Some(freed_paths) if found.
pub fn release_session_record(sess: &str) -> Result<Option<Vec<String>>, String> {
    let _lock = state_lock("release_session_record")?;
    let mut reg = load_json(Path::new(&sessions_path()), json!({}));
    if reg.get(sess).is_none() {
        return Ok(None);
    }
    let freed = strs(vget(vget(&reg[sess], "scope"), "paths"));
    reg.as_object_mut().unwrap().remove(sess);
    wake_waiters(&mut reg, sess, &freed);
    remove_portable_session(sess);
    let _ = save_json(Path::new(&sessions_path()), &reg);
    log_event(json!({"session": sess, "kind": "session released by the user"}));
    Ok(Some(freed))
}

/// @RELEASE <session>: ask the user to release a dead or stale session and free its scope (manual terminal confirmation; auto-shell uses @DESK --release <session>, N015/N031).
pub fn release_directive(p: &Value) -> Result<(), String> {
    let target = clean(&vtext(vget(p, "release")));
    let me = vtext(vget(p, "session"));
    if truthy(vget(p, "side")) || truthy(vget(p, "repeatable")) || me.is_empty() {
        crate::engine::common::print("  [RELEASE REFUSED] it needs a numbered script with an @SESSION line (not @SIDE or @REPEATABLE). Nothing changed.");
        return Ok(());
    }
    if target == me {
        crate::engine::common::print("  [RELEASE REFUSED] to end your own session use @SESSION_END (or @SCOPE_END to free only your scope). Nothing changed.");
        return Ok(());
    }
    let reg = load_json(Path::new(&sessions_path()), json!({}));
    // Comment (decision): owner 2026-12-29: a holder recorded in another folder of the project could not be released from here; it is looked up there (enforce::session_folders, as --release does) and asked for with the same question, and two folders holding the name change nothing
    let mut there: Option<String> = None;
    if target.is_empty() || reg.get(&target).is_none() {
        let found = if target.is_empty() { Vec::new() } else { crate::engine::r3::enforce::session_folders(&target) };
        if found.len() > 1 {
            crate::engine::common::print(&format!("  [RELEASE REFUSED] session {target} is not recorded in this folder but in {} others: {}; nothing changed, since releasing one could end the other: release it from the folder it belongs to.", found.len(), found.join(", ")));
            return Ok(());
        }
        let Some(f) = found.into_iter().next() else {
            let mut names: Vec<String> = reg.as_object().map(|o| o.keys().filter(|n| **n != me).cloned().collect()).unwrap_or_default();
            names.sort();
            crate::engine::common::print(&format!("  [RELEASE REFUSED] expected @RELEASE <another session>; sessions: {}. Nothing changed.", if names.is_empty() { "none".to_string() } else { names.join(", ") }));
            return Ok(());
        };
        there = Some(f);
    }
    // Comment (decision): N031 dual auto-shell + manual parity: in auto-shell route through @DESK --release <session> instead of failing silently on non-TTY stdin
    if agent_mode() {
        let at = there.as_ref().map(|f| format!(" (it is recorded in the folder {f}, where --release finds it)")).unwrap_or_default();
        crate::engine::common::print(&format!("  [RELEASE REFUSED] auto-shell cannot release another session directly -> send '@DESK --release {target}' in a script so it opens in the user's desk tab for one y{at}. Nothing changed."));
        return Ok(());
    }
    let Some(folder) = there else { return ask_release_here(&me, &target) };
    let home = std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    let err = enter_workspace(Some(&folder));
    if !err.is_empty() {
        crate::engine::common::print(&format!("  [RELEASE REFUSED] session {target} is recorded in the folder {folder}, which could not be entered: {err}. Nothing changed."));
        return Ok(());
    }
    crate::engine::common::print(&format!("  session {target} is recorded in the folder {folder}, not here, so it is released there"));
    let done = ask_release_here(&me, &target);
    // Comment (order): the rest of this script runs in its own project, so the workspace is entered again whatever the answer was
    let _ = enter_workspace(Some(&home));
    done
}

/// The release question for `target` as this folder records it, and the release on the owner's Enter or y.
fn ask_release_here(me: &str, target: &str) -> Result<(), String> {
    let reg = load_json(Path::new(&sessions_path()), json!({}));
    let (me, target) = (me.to_string(), target.to_string());
    let when = ago_text(py_float(vget(&reg[&target], "last_active")));
    let paths = strs(vget(vget(&reg[&target], "scope"), "paths"));
    let scope_desc = if paths.is_empty() { "no active scope".to_string() } else { format!("scope: {}", paths.iter().take(6).cloned().collect::<Vec<_>>().join(", ")) };
    let Some(ans) = ask_console(&format!("\nSession {me} asks to release session {target} ({scope_desc}; {target} was last active {when}).\n  What this is: releasing ends {target} and frees every file it holds so blocked chats can proceed; use it when that chat is finished or its lock is stale.\nPress Enter to release {target}, or type n to leave it as it is: "), true) else {
        crate::engine::common::print(&format!("  [RELEASE NOT DONE] it needs you at a terminal to answer. Nothing changed; run: --release {target}"));
        return Ok(());
    };
    if yes(&ans) {
        let _ = release_session_record(&target)?;
        crate::engine::common::print(&format!("  [RELEASED] session {target} ended and its scope freed (your answer at the terminal)"));
    } else {
        crate::engine::common::print(&format!("  [RELEASE NOT DONE] you answered no; {target} keeps its scope"));
    }
    Ok(())
}

/// @STEWARD [on | off]: the AI asks to switch the opt-in backlog-and-review rule; only the user's answer at the terminal changes it.
pub fn steward_directive(p: &Value) {
    let word = vtext(vget(p, "steward")).to_lowercase();
    if !["on", "off", "status"].contains(&word.as_str()) {
        print("  [STEWARD REFUSED] expected @STEWARD on, @STEWARD off or @STEWARD alone. Nothing changed.");
        return;
    }
    if truthy(vget(p, "side")) || truthy(vget(p, "repeatable")) {
        print("  [STEWARD REFUSED] a @SIDE or @REPEATABLE script cannot change it. Nothing changed.");
        return;
    }
    let cur = steward_on();
    if word == "status" {
        print(&format!("  [STEWARD] project stewardship is {} for this project on this machine", if cur { "ON" } else { "OFF" }));
        return;
    }
    if (word == "on") == cur {
        print(&format!("  [STEWARD] it is already {} here; nothing to ask", word.to_uppercase()));
        return;
    }
    // Comment (decision): a script can ask but never decide: the switch changes only on the user's own answer at the terminal, so no terminal means no change
    let Some(ans) = ask_console(&format!("\nThe AI asks to switch project stewardship {} for this project on this machine ({}).\n  What this is: stewardship adds a rule that makes the AI keep a backlog file and review the work before calling it done.\n  If you agree: the setting is saved for this project on this machine only, and you can switch it back.\nPress Enter to agree, or type n to leave it as it is: ", word.to_uppercase(), if word == "on" { "it keeps docs/backlog.md and reviews before calling work done" } else { "the backlog and review rule leaves the footer" }), true) else {
        print("  [STEWARD NOT CHANGED] it needs you at a terminal to answer. Nothing changed; ask the user in Talk instead.");
        return;
    };
    if yes(&ans) {
        makedirs(&g(&HARNESS_DIR));
        let _ = save_json(Path::new(&steward_path()), &json!({"on": word == "on"}));
        print(&format!("  [STEWARD {}] project stewardship is now {} for this project on this machine (your answer at the terminal)", word.to_uppercase(), word.to_uppercase()));
    } else {
        print(&format!("  [STEWARD NOT CHANGED] you answered no; it stays {}", if cur { "ON" } else { "OFF" }));
    }
}

/// User-only command: --merge <from_session> <into_session>.
pub fn merge_session_cli() -> Result<(), String> {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let i = args.iter().position(|a| a == "--merge").unwrap_or(0);
    let src = args.get(i + 1).map(|a| clean(a)).unwrap_or_default();
    let dst = args.get(i + 2).map(|a| clean(a)).unwrap_or_default();
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() || src.is_empty() || dst.is_empty() || src == dst {
        println!("usage: harness.py --workspace <project folder> --merge <from_session> <into_session>{}", if err.is_empty() { String::new() } else { format!(" | {err}") });
        return Ok(());
    }
    let src_rec = vget(&load_json(Path::new(&sessions_path()), json!({})), &src).clone();
    merge_sessions(&src, &dst)?;
    carry_role(&src, &src_rec, &dst)
}

/// PM-343 (7): a take-over gives a taker with no role the role the other session had, with its words; a taker with its own role keeps it and hears what the other one owed.
fn carry_role(src: &str, src_rec: &Value, me: &str) -> Result<(), String> {
    let job = vtext(vget(src_rec, "job"));
    if job.is_empty() || job.split('+').all(|w| matches!(w.trim(), "worker" | "advisor")) {
        return Ok(());
    }
    let defs = l1_duties(None);
    let own_text = vtext(vget(src_rec, "job_text"));
    let text = if own_text.is_empty() { duty_def(&job, &defs).map(|d| d.text.clone()).unwrap_or_default() } else { own_text.clone() };
    let _lock = state_lock("carry_role")?;
    let mut reg = load_json(Path::new(&sessions_path()), json!({}));
    if reg.get(me).is_none() {
        return Ok(());
    }
    let mine = vtext(vget(&reg[me], "job"));
    if mine.is_empty() || mine.split('+').all(|w| matches!(w.trim(), "worker" | "advisor")) {
        set_job_only(&mut reg[me], &job);
        if let Some(o) = reg[me].as_object_mut() {
            if own_text.is_empty() { o.remove("job_text"); } else { o.insert("job_text".into(), json!(own_text)); }
        }
        let _ = save_json(Path::new(&sessions_path()), &reg);
        println!("  [ROLE] {me} takes {src}'s role {job}: {text} | it is YOUR ROLE in the rules print from now on");
    } else if !mine.eq_ignore_ascii_case(&job) {
        println!("  [ROLE KEPT] {me} keeps its role {mine}; {src} had the role {job}, which owed: {text} -> what of it is still open is yours to finish or to hand on");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_terminal_the_desk_tab_and_the_page_ask_the_same_rename_question() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let q = crate::engine::r2::names::rename_question("dev-1", "page-developer", "it builds the page");
        assert!(q.contains("Rename session dev-1 to page-developer?") && q.contains("Why: it builds the page.") && q.contains("stays an alias"), "{q}");
        assert!(rename_console_prompt(&q, "dev-1").starts_with(&format!("\n{q}\n")), "the terminal");
        let desk = rename_desk_script(&q, "--session-name dev-1 yes");
        assert!(desk.ends_with("\n@DESK --session-name dev-1 yes") && q.lines().all(|l| desk.contains(&format!("# {l}\n"))), "the desk tab: {desk}");
        let src = include_str!("roledirs.rs");
        assert!(!src.contains(&["The AI asks to rename", " session"].concat()), "no second wording at the terminal");
    }

    #[test]
    fn a_role_in_the_owners_words_changes_the_name_only() {
        assert_eq!(own_wording("  UI   developer ").as_deref(), Some("UI developer"));
        for bad in ["", "--x", "leader+boss", "123", &"x".repeat(61)] {
            assert_eq!(own_wording(bad), None, "{bad}");
        }
        let mut rec = json!({"role": "advisor", "roles": ["advisor", "worker"], "worker_limit": ["tests/"], "lens": "qa", "job": "qa", "job_hint": "qa", "duty": {"state": "handed"}});
        set_job_only(&mut rec, "UI developer");
        assert_eq!(rec, json!({"role": "advisor", "roles": ["advisor", "worker"], "worker_limit": ["tests/"], "advisor_watch": true, "job": "UI developer"}));
        assert!(!duty_closed(&rec), "a new role starts open");
    }

    #[test]
    fn roledir_bits() {
        let mut rec = json!({"lens": "pm", "advisor_watch": true});
        set_role(&mut rec, "worker", &json!(["worker"]), &None, false, "", &None);
        assert_eq!(rec, json!({"role": "worker", "roles": ["worker"]}));
        push_capture();
        steward_directive(&json!({"steward": "maybe"}));
        let out = pop_capture();
        assert!(out.contains("[STEWARD REFUSED] expected @STEWARD on"));
        assert_eq!(clean(" x y "), "x-y");

        push_capture();
        release_directive(&json!({"release": "old", "session": "me", "side": true})).unwrap();
        let r1 = pop_capture();
        assert!(r1.contains("[RELEASE REFUSED] it needs a numbered script"));

        push_capture();
        release_directive(&json!({"release": "me", "session": "me"})).unwrap();
        let r2 = pop_capture();
        assert!(r2.contains("[RELEASE REFUSED] to end your own session use @SESSION_END"));

        push_capture();
        release_directive(&json!({"release": "no-such-session-xyz", "session": "me"})).unwrap();
        let r3 = pop_capture();
        assert!(r3.contains("[RELEASE REFUSED] expected @RELEASE <another session>"));
    }

    #[test]
    fn session_name_directive_always_prints_what_it_did_or_why_not() {
        assert!(!rename_busy("any-session"), "uncommitted files move with the rename and never hold it back");
        for payload in [
            json!({"session": "", "session_name": "new-name | fits"}),
            json!({"session": "me", "session_name": "new-name"}),
            json!({"session": "me", "session_name": " | fits"}),
        ] {
            push_capture();
            session_name_directive(&payload).unwrap();
            let out = pop_capture();
            assert!(out.contains("[REFUSED] @SESSION_NAME"), "expected refusal line for {payload}, got: {out}");
        }
    }
}
