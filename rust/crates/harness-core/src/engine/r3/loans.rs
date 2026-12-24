// /llm_harness/rust/crates/harness-core/src/engine/r3/loans.rs
// harness.py 16257-16441: loans of a session's work (shift_paths, loan_scripts, return_loan, @BORROW / @RECLAIM), a handover brief's gaps, and @UNCLAIM.

use super::stubs::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::LazyLock;

/// Move scope entries from one session to another; the giver's uncommitted work in them is recorded as handed over. Call inside state_lock. -> that uncommitted work.
pub fn shift_paths(reg: &mut Value, frm: &str, to: &str, paths: &[String], aim: Option<&str>) -> Vec<String> {
    let has_frm = reg.get(frm).is_some();
    let pending: Vec<String> = if has_frm { own_uncommitted(frm).into_iter().filter(|r| paths.iter().any(|p| path_in(r, p))).collect() } else { vec![] };
    if has_frm {
        let fsc = vget(&reg[frm], "scope").clone();
        let left: Vec<Value> = vget(&fsc, "paths").as_array().cloned().unwrap_or_default().into_iter().filter(|e| !paths.iter().any(|p| *e == p.as_str())).collect();
        reg[frm]["scope"] = if left.is_empty() {
            Value::Null
        } else {
            let mut s = if fsc.is_object() { fsc } else { json!({}) };
            s["paths"] = json!(left);
            s
        };
        if !pending.is_empty() {
            let set: BTreeSet<String> = strs(vget(&reg[frm], "handed_over")).into_iter().chain(pending.iter().cloned()).collect();
            reg[frm]["handed_over"] = json!(set.into_iter().collect::<Vec<_>>());
        }
    }
    if reg.get(to).is_some() {
        let mut tsc = vget(&reg[to], "scope").clone();
        if !truthy(&tsc) {
            let a = aim.map(|s| s.to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| vtext(vget(&reg[to], "aim")));
            tsc = json!({"aim": a, "paths": []});
        }
        let mut cur = strs(vget(&tsc, "paths"));
        for p in paths {
            if !cur.contains(p) {
                cur.push(p.clone());
            }
        }
        tsc["paths"] = json!(cur);
        reg[to]["scope"] = tsc;
    }
    pending
}

/// The scripts a session ran that changed any of these files (from the history journal).
pub fn loan_scripts(holder: &str, paths: &[String]) -> Vec<String> {
    let mut files = py_glob(&join(&[&g(&HISTORY_DIR), "*.json"]));
    files.sort();
    files
        .into_iter()
        .filter(|hp| {
            let e = load_json(Path::new(hp), Value::Null);
            e.is_object() && e["session"] == holder && vget(&e, "files").as_object().map(|o| o.keys().any(|r| paths.iter().any(|p| path_in(r, p)))).unwrap_or(false)
        })
        .map(|hp| splitext_stem(&hp))
        .collect()
}

fn splitext_stem(p: &str) -> String {
    let b = basename(p);
    match b.rfind('.') {
        Some(i) if i > 0 => b[..i].to_string(),
        _ => b.to_string(),
    }
}

/// A borrowed session's work goes back to its owner. force is the owner's @RECLAIM after the user's answer. Call inside state_lock.
pub fn return_loan(reg: &mut Value, holder: &str, owner: &str, result: &str, force: bool) -> bool {
    let hrec = vget(reg, holder).clone();
    let Some(loan) = vget(&hrec, "borrowed").as_array().and_then(|a| a.iter().find(|b| b["from"] == owner).cloned()) else { return false };
    if result.is_empty() {
        println!("  [RETURN REFUSED] say what was done: @RETURN {owner} | <result>");
        return false;
    }
    let paths = strs(vget(&loan, "paths"));
    let pending: Vec<String> = own_uncommitted(holder).into_iter().filter(|r| paths.iter().any(|p| path_in(r, p))).collect();
    if !pending.is_empty() && !force && !result.to_lowercase().contains("handover") {
        println!("  [RETURN REFUSED] this session's changes in them are not committed yet: {}", pending.iter().take(8).map(|p| format!("/{p}")).collect::<Vec<_>>().join(", "));
        println!("  -> commit them first, or put the word 'handover' in the result to leave them to {owner}.");
        return false;
    }
    let lent_aim = vtext(vget(vget(vget(reg, owner), "lent"), "aim"));
    shift_paths(reg, holder, owner, &paths, if lent_aim.is_empty() { None } else { Some(&lent_aim) });
    if reg.get(holder).is_some() {
        let kept: Vec<Value> = vget(&reg[holder], "borrowed").as_array().cloned().unwrap_or_default().into_iter().filter(|b| b["from"] != owner).collect();
        reg[holder]["borrowed"] = json!(kept);
    }
    if let Some(o) = reg.get_mut(owner).and_then(|r| r.as_object_mut()) {
        o.remove("lent");
        let mut rl = o.get("returned_loans").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        rl.push(json!({"holder": holder, "paths": paths, "time": now()}));
        o.insert("returned_loans".into(), json!(rl));
    }
    let scripts = loan_scripts(holder, &paths);
    let files = paths.iter().map(|p| format!("/{p}")).collect::<Vec<_>>().join(", ");
    let tail = if scripts.is_empty() { String::new() } else { format!(" | its scripts on them: {}", scripts[scripts.len().saturating_sub(10)..].join(", ")) };
    log_event(json!({"session": holder, "kind": "loan returned", "to": owner, "paths": paths, "text": format!("{} your work ({files}), back in your scope: {result}{tail}", if force { "had to give back" } else { "gave back" })}));
    if force {
        log_event(json!({"session": owner, "kind": "loan reclaimed", "to": holder, "paths": paths, "text": format!("took its work back ({files}) by the user's answer at the terminal; you no longer hold those files")}));
    }
    println!("  [RETURNED] {files} -> {owner} (back in its scope): {result}");
    true
}

fn agreed(ans: &str) -> bool {
    ["", "y", "yes"].contains(&ans.trim().to_lowercase().as_str())
}

/// @BORROW <session> / @RECLAIM: hold another session's work for a while, or ask for lent work back; only the user's answer at the terminal moves files.
pub fn borrow_directive(p: &Value) -> Result<(), String> {
    let me = vtext(vget(p, "session"));
    let reclaim = truthy(vget(p, "reclaim"));
    let word = if reclaim { "RECLAIM" } else { "BORROW" };
    if truthy(vget(p, "side")) || truthy(vget(p, "repeatable")) || me.is_empty() {
        println!("  [{word} REFUSED] it needs a numbered script with an @SESSION line (not @SIDE or @REPEATABLE). Nothing changed.");
        return Ok(());
    }
    let reg = load_json(Path::new(&sessions_path()), json!({}));
    let ago = |name: &str| {
        let age = now() - py_float(vget(vget(&reg, name), "last_active"));
        if age < 7200.0 { format!("{}m ago", (age / 60.0).floor() as i64) } else { format!("{}h ago", (age / 3600.0).floor() as i64) }
    };
    if reclaim {
        let lent = vget(vget(&reg, &me), "lent").clone();
        if !truthy(&lent) {
            println!("  [RECLAIM REFUSED] nothing of session {me} is lent out. Nothing changed.");
            return Ok(());
        }
        let holder = vtext(vget(&lent, "to"));
        let files = strs(vget(&lent, "paths")).iter().take(6).map(|p| format!("/{p}")).collect::<Vec<_>>().join(", ");
        let ans = ask_console(&format!("\nSession {me} asks for its work back from {holder} ({files}; {holder} was last active {}).\n  What this is: the files this chat lent out return to its scope.\n  If you agree (Enter): they come back now, including the other chat's uncommitted changes in them; n only asks the other chat to give them back.\nPress Enter to take it back now, with {holder}'s uncommitted changes in those files, or type n to only ask {holder} to return it: ", ago(&holder)), true);
        let Some(ans) = ans else {
            crate::engine::common::print("  [RECLAIM NOT DONE] it needs you at a terminal to answer. Nothing changed; ask the user in Talk instead.");
            return Ok(());
        };
        let _lock = state_lock("borrow_directive")?;
        let mut reg = load_json(Path::new(&sessions_path()), json!({}));
        if agreed(&ans) {
            if !return_loan(&mut reg, &holder, &me, "taken back by the owner (@RECLAIM)", true) {
                let lent = reg[&me].as_object_mut().and_then(|o| o.remove("lent")).unwrap_or(json!({}));
                let aim = vtext(vget(&lent, "aim"));
                shift_paths(&mut reg, &holder, &me, &strs(vget(&lent, "paths")), if aim.is_empty() { None } else { Some(&aim) });
                crate::engine::common::print(&format!("  [RECLAIMED] {me} holds its work again ({holder} no longer had it on record)"));
            }
        } else {
            log_event(json!({"session": me, "kind": "message", "to": holder, "text": format!("asks for its work back: finish what you are on, then @RETURN {me} | <what was done>")}));
            crate::engine::common::print(&format!("  [SENT] {holder} is asked to return {me}'s work"));
        }
        let _ = save_json(Path::new(&sessions_path()), &reg);
        return Ok(());
    }
    static BAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^A-Za-z0-9_.-]+").unwrap());
    let src = BAD.replace_all(&vtext(vget(p, "borrow")), "-").trim_matches('-').to_string();
    if src.is_empty() || src == me || reg.get(&src).is_none() {
        let mut names: Vec<String> = reg.as_object().map(|o| o.keys().filter(|n| **n != me).cloned().collect()).unwrap_or_default();
        names.sort();
        crate::engine::common::print(&format!("  [BORROW REFUSED] expected @BORROW <another session>; sessions: {}. Nothing changed.", if names.is_empty() { "none".to_string() } else { names.join(", ") }));
        return Ok(());
    }
    let srec = reg[&src].clone();
    if truthy(vget(&srec, "unclaimed")) {
        crate::engine::common::print(&format!("  [BORROW REFUSED] {src} is unclaimed: name it in a new chat's @SESSION line to take it whole. Nothing changed."));
        return Ok(());
    }
    let lent = vget(&srec, "lent").clone();
    let holder = vtext(vget(&lent, "to"));
    if !holder.is_empty() && holder == me {
        crate::engine::common::print(&format!("  [BORROW REFUSED] this session already holds {src}'s work. Nothing changed."));
        return Ok(());
    }
    let paths = if !holder.is_empty() { strs(vget(&lent, "paths")) } else { strs(vget(vget(&srec, "scope"), "paths")) };
    if paths.is_empty() {
        crate::engine::common::print(&format!("  [BORROW REFUSED] {src} holds no files to lend. Nothing changed."));
        return Ok(());
    }
    let files = paths.iter().take(6).map(|p| format!("/{p}")).collect::<Vec<_>>().join(", ");
    // Comment (decision): a loan moves files to this chat like @SCOPE and @SPLIT do, so the role's folder limits hold here too, checked before the user is asked: a leader holds no files and a qa only its folders
    let mine = if truthy(vget(&reg, &me)) { reg[&me].clone() } else { json!({}) };
    let allowed = session_write_limit(&mine, Some(&reg), Some(&me));
    let beyond = match &allowed { Some(a) => outside_paths(&paths, Some(a)), None => vec![] };
    if !beyond.is_empty() {
        let rlabel = session_roles(&mine, Some(&reg), Some(&me)).join("+");
        crate::engine::common::print(&format!("  [BORROW REFUSED] this session holds [{rlabel}], and {src}'s work includes {}. Nothing changed; a session whose write scope covers those files borrows them instead.", beyond.iter().take(6).map(|p| format!("/{p}")).collect::<Vec<_>>().join(", ")));
        return Ok(());
    }
    // Comment (decision): a loan has one owner and at most one holder; borrowing work that is already lent moves the loan from its holder to this chat, so the work always returns to its owner and loans never chain
    let q = if !holder.is_empty() {
        format!("\nSession {me} asks to take over the loan of {src}'s work from {holder} ({files}; {holder} was last active {}; the work stays {src}'s).\n  What this is: a loan lets one chat work on another session's files while they still belong to their owner; this moves the loan to this chat.\nPress Enter to move the loan to {me}, or type n to only ask {holder} to return it to {src}: ", ago(&holder))
    } else {
        format!("\nSession {me} asks to borrow {src}'s work ({files}; {src} was last active {}; it stays {src}'s and comes back with @RETURN or @RECLAIM).\n  What this is: lending lets this chat work on that session's files while the files still belong to the original session.\n  If you agree: this chat can edit those files until it returns them or the owner asks for them back.\nPress Enter to lend it, or type n to leave it: ", ago(&src))
    };
    let Some(ans) = ask_console(&q, true) else {
        crate::engine::common::print("  [BORROW NOT DONE] it needs you at a terminal to answer. Nothing changed; ask the user in Talk instead.");
        return Ok(());
    };
    let _lock = state_lock("borrow_directive")?;
    let mut reg = load_json(Path::new(&sessions_path()), json!({}));
    if !agreed(&ans) {
        if !holder.is_empty() {
            log_event(json!({"session": me, "kind": "message", "to": holder, "text": format!("asks you to give {src}'s work back: finish what you are on, then @RETURN {src} | <what was done>")}));
            println!("  [SENT] {holder} is asked to return {src}'s work");
        } else {
            println!("  [BORROW NOT DONE] you answered no; {src} keeps its work");
        }
        return Ok(());
    }
    if reg.get(&me).is_none() {
        reg[&me] = json!({});
    }
    let cur = CURRENT_SCRIPT.lock().unwrap().clone();
    if !holder.is_empty() {
        shift_paths(&mut reg, &holder, &me, &paths, None);
        if reg.get(&holder).is_some() {
            let kept: Vec<Value> = vget(&reg[&holder], "borrowed").as_array().cloned().unwrap_or_default().into_iter().filter(|b| b["from"] != src.as_str()).collect();
            reg[&holder]["borrowed"] = json!(kept);
        }
        let ln = &mut reg[&src]["lent"];
        let mut hs = strs(vget(ln, "holders"));
        hs.push(holder.clone());
        ln["holders"] = json!(hs);
        ln["to"] = json!(me);
        log_event(json!({"session": me, "kind": "loan moved", "to": holder, "paths": paths, "text": format!("the user moved the loan of {src}'s work ({files}) to {me}; you no longer hold those files")}));
    } else {
        let aim = vget(vget(&reg[&src], "scope"), "aim").clone();
        shift_paths(&mut reg, &src, &me, &paths, None);
        reg[&src]["lent"] = json!({"to": me, "paths": paths, "since": cur, "time": now(), "aim": aim, "holders": []});
    }
    let mut b = vget(&reg[&me], "borrowed").as_array().cloned().unwrap_or_default();
    b.push(json!({"from": src, "paths": paths, "since": cur}));
    reg[&me]["borrowed"] = json!(b);
    let srec_now = if truthy(vget(&reg, &src)) { reg[&src].clone() } else { json!({}) };
    reg[&me]["handoff"] = handoff_facts(&srec_now, &src, &paths);
    log_event(json!({"session": me, "kind": "loan", "to": src, "paths": paths, "text": format!("holds your work now ({files}) by the user's answer at the terminal; it stays yours: when you are back, do not change those files, and @RECLAIM asks for them")}));
    let _ = save_json(Path::new(&sessions_path()), &reg);
    println!("  [BORROWED] {me} now holds {src}'s work ({files}); it stays {src}'s: @RETURN {src} | <what was done> gives it back");
    Ok(())
}

/// What a handover brief leaves out of the two parts a new chat cannot rediscover from the code: the decisions taken and what is left.
pub fn brief_gaps(brief: &str) -> Vec<String> {
    static DEC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)decid|decision|chose|choice").unwrap());
    static LEFT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(left|todo|to do|remaining|remains|next|open)\b").unwrap());
    let mut gaps = vec![];
    if !DEC.is_match(brief) {
        gaps.push("decisions".to_string());
    }
    if !LEFT.is_match(brief) {
        gaps.push("what is left".to_string());
    }
    gaps
}

/// @UNCLAIM <brief>: this chat hands its own session to whichever chat comes next.
pub fn unclaim_directive(p: &mut Value) -> Result<(), String> {
    let me = vtext(vget(p, "session"));
    let brief = vtext(vget(p, "unclaim")).trim().to_string();
    if truthy(vget(p, "side")) || truthy(vget(p, "repeatable")) || me.is_empty() {
        println!("  [UNCLAIM REFUSED] it needs a numbered script with an @SESSION line (not @SIDE or @REPEATABLE). Nothing changed.");
        return Ok(());
    }
    if brief.is_empty() {
        println!("  [UNCLAIM REFUSED] say what the next chat needs: @UNCLAIM <brief> (the goal, the decisions, what is done, the code locations and what is left). Nothing changed.");
        return Ok(());
    }
    // Comment (decision): refused rather than warned, because after @UNCLAIM this chat sends nothing more under the name, so a warning would come too late to act on; refusing changes nothing and the chat resends
    let gaps = brief_gaps(&brief);
    if !gaps.is_empty() {
        println!("  [UNCLAIM REFUSED] the brief names no {}, and the next chat sees nothing else: add 'Decisions: ...' and 'Left: ...' (write 'Decisions: none' when there were none). Nothing changed.", gaps.join(" and no "));
        return Ok(());
    }
    {
        let _lock = state_lock("unclaim_directive")?;
        let mut reg = load_json(Path::new(&sessions_path()), json!({}));
        if !reg[&me].is_object() {
            reg[&me] = json!({});
        }
        if truthy(vget(&reg[&me], "lent")) {
            println!("  [UNCLAIM REFUSED] this session's work is lent to {}; take it back with @RECLAIM first. Nothing changed.", py_str(vget(&reg[&me]["lent"], "to")));
            return Ok(());
        }
        // Comment (decision): the address is cleared but marked as asked, so the chat that unclaims is not asked again in this run; the claim step clears the mark, so the next chat records its own address
        let held = strs(vget(vget(&reg[&me], "scope"), "paths"));
        let owner = { let o = session_owner_id(); if o.is_empty() { let r = vtext(vget(&reg[&me], "owner")); r } else { o } };
        {
            let rec = &mut reg[&me];
            rec["unclaimed"] = json!(true);
            rec["brief"] = json!(brief);
            rec["created_by"] = json!(me);
            rec["owner"] = json!(owner);
            rec["last_machine"] = json!(session_machine_id());
            rec["link"] = Value::Null;
            rec["link_asked"] = json!(true);
        }
        super::prefetch::prefetch_store(&me, &mut reg[&me]);
        let facts = handoff_facts(&reg[&me], &me, &held);
        reg[&me]["handoff"] = facts;
        let _ = save_json(Path::new(&sessions_path()), &reg);
        write_portable_session(&me, &reg[&me], "unclaimed", _session_dirty_count(&held) as i64);
        crate::engine::r2::carry::hand_over_workers(&reg, &me);
    }
    crate::engine::r2::githolder::on_end(&me, None);
    p["unclaimed_now"] = json!(true);
    if crate::engine::r2::carry::is_worker() {
        println!("  [HANDED OVER] {me}'s brief and reads wait for its leader, whose own @UNCLAIM takes them to another computer with the team; commit your work, tell your leader with @MESSAGE, and stop. A message from the leader wakes this chat, which then goes on as {me}.");
        return Ok(());
    }
    println!("  [UNCLAIMED] session {me} waits for the next chat, with its files, uncommitted work, notes and messages; this chat must send nothing more under that name. A new chat takes it by starting with @SESSION {me} | <aim>, and gets the brief once. Another computer sees it once this branch is pushed and pulled there.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loan_bits() {
        assert_eq!(brief_gaps("did x"), vec!["decisions", "what is left"]);
        assert!(brief_gaps("Decisions: none. Left: the tests").is_empty());
        let mut reg = json!({"a": {"scope": {"aim": "x", "paths": ["src/a.rs", "src/b.rs"]}}, "b": {"aim": "y"}});
        let paths = vec!["src/a.rs".to_string()];
        let pending = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| shift_paths(&mut reg.clone(), "zz", "b", &paths, None)));
        assert!(pending.is_ok());
        let _ = &mut reg;
        assert_eq!(splitext_stem("/h/0012.json"), "0012");
    }
}
