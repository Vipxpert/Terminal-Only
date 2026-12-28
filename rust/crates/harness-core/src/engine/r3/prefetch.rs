// /llm_harness/rust/crates/harness-core/src/engine/r3/prefetch.rs
//! @PREFETCH: read-only lines a chat attaches to a @SPLIT or @UNCLAIM. They wait on that session's record and join the first script of the chat that claims it. A block for a session already running goes to passreads.

use crate::engine::r1::payload::parse_payload;

/// What a @PREFETCH may hold, as the message that leaves any other line out names it.
pub const PREFETCH_READS: &str = "@PROBE, @GREP, @FIND, @LIST_DIR, @LIST_RECURSIVE, @XREF, @KB (not @KB add), @TREE check, @GIT_STATUS, @GIT_COMPARE, @SESSIONS, @HISTORY, @NOTE_LIST, @CONTRACTS, @VERDICTS (not @VERDICTS clear) and @HELP";

/// Whether a line may stand in a @PREFETCH: it only reads.
pub fn is_readonly_prefetch_line(line: &str) -> bool {
    let t = line.trim();
    let Some(rest) = t.strip_prefix('@') else { return false };
    let (word, arg) = rest.split_once(char::is_whitespace).map_or((rest, ""), |(w, a)| (w, a.trim()));
    // Comment (decision): PM-223 (2026-12-23): each handler was read and prints only: the listings (@SESSIONS, @HISTORY, @NOTE_LIST, @CONTRACTS) read the registry and the notes, @HELP prints card lines, and @GIT_COMPARE's trial merge adds loose objects at most, never a ref or a file of the work tree; '@KB add' writes the library, so it stays out; the whole directive word is matched, so @SESSIONS lets no @SESSION_END through
    match word {
        "PROBE" | "GREP" | "FIND" | "LIST_DIR" | "LIST_RECURSIVE" | "XREF" => !arg.is_empty(),
        "KB" => !arg.is_empty() && !arg.split_whitespace().next().is_some_and(|w| w.eq_ignore_ascii_case("add")),
        "TREE" => arg.split_whitespace().next() == Some("check"),
        "GIT_STATUS" => arg.is_empty(),
        "GIT_COMPARE" | "SESSIONS" | "HISTORY" | "NOTE_LIST" | "CONTRACTS" | "HELP" => true,
        // Comment (decision): PM-234 (2026-12-23): list_verdicts only lists, except its 'clear' and 'prune-deleted' forms, which mutate verdicts.json; the same test as the handler's keeps the two in step
        "VERDICTS" => {
            let al = arg.to_lowercase();
            !(al == "clear" || al.starts_with("clear ") || al == "prune-deleted" || al == "prune")
        }
        _ => false,
    }
}

use serde_json::{json, Value};
use std::sync::Mutex;

// Comment (decision): held here between the script's session step and its split or unclaim step, which get no payload to read them from
static WAITING: Mutex<Vec<(String, Vec<String>)>> = Mutex::new(Vec::new());

/// Keep this script's prefetch blocks for the sessions it sets up; a block that names no session belongs to its one split, or to the session it unclaims.
pub fn prefetch_hold(p: &Value) {
    let Some(blocks) = p["prefetch"].as_array().filter(|b| !b.is_empty()) else { return };
    let me = p["session"].as_str().unwrap_or("").to_string();
    let mut heirs: Vec<String> = p["msgs"].as_array().into_iter().flatten().filter(|m| matches!(m[0].as_str(), Some("split" | "new session"))).filter_map(|m| m[1].as_str()?.split('|').next()?.split_whitespace().next().map(String::from)).collect();
    if !p["unclaim"].is_null() {
        heirs.push(me);
    }
    let mut told: Vec<String> = p["msgs"].as_array().into_iter().flatten().filter(|m| matches!(m[0].as_str(), Some("message" | "delegate"))).filter_map(|m| Some(m[1].as_str()?.split('|').next()?.trim().to_string())).filter(|t| t != "*").collect();
    told.sort();
    told.dedup();
    let mut waiting = WAITING.lock().unwrap();
    waiting.clear();
    let mut passing = vec![];
    for b in blocks {
        let (named, why) = b["session"].as_str().unwrap_or("").split_once('|').map_or((b["session"].as_str().unwrap_or("").trim(), ""), |(n, w)| (n.trim(), w.trim()));
        let to = match (named.is_empty(), heirs.as_slice(), told.as_slice()) {
            (true, [one], _) | (true, [], [one]) => one.clone(),
            _ => named.to_string(),
        };
        let lines = read_only(b["lines"].as_array().into_iter().flatten().filter_map(|l| l.as_str()));
        if heirs.contains(&to) {
            waiting.push((to, lines));
        } else if to.is_empty() {
            println!("  [PREFETCH IGNORED] no session named: name the one the reads are for (this script sets up or writes to: {})", if heirs.is_empty() && told.is_empty() { "none".to_string() } else { heirs.iter().chain(&told).cloned().collect::<Vec<_>>().join(", ") });
        } else {
            passing.push((to, why.to_string(), lines));
        }
    }
    super::passreads::hold(passing);
}

/// Whether this script carries a prefetch block for session name; an empty one counts, as a choice to send no reads.
pub fn prefetch_given(name: &str) -> bool {
    WAITING.lock().unwrap().iter().any(|(n, _)| n == name)
}

/// Put the reads the user approved for session name before those of this script's own block, and say which ones the block adds to them.
pub fn prefetch_approved(name: &str, approved: &[String]) {
    // Comment (decision): the user approved these reads in the team preview, so the block a leader writes later can add to them but never drops one unseen (owner's team review, 2026-12-22)
    let approved = read_only(approved.iter().map(String::as_str));
    if approved.is_empty() {
        return;
    }
    let mut waiting = WAITING.lock().unwrap();
    let extra: Vec<String> = waiting.iter().filter(|(n, _)| n == name).flat_map(|(_, l)| l.clone()).filter(|l| !approved.contains(l)).collect();
    waiting.retain(|(n, _)| n != name);
    if !extra.is_empty() {
        println!("  [PREFETCH ADDED] {name}: {} read(s) beyond the approved proposal: {}", extra.len(), extra.join("; "));
    }
    waiting.push((name.to_string(), approved.into_iter().chain(extra).collect()));
}

/// Put the lines held for session name on its record; say so when a session with files gets no block at all.
pub fn prefetch_store(name: &str, rec: &mut Value) {
    if !prefetch_given(name) && rec["scope"]["paths"].as_array().is_some_and(|p| !p.is_empty()) {
        println!("  [NO PREFETCH] {name} starts without the reads this chat already knows it needs: next time put '@PREFETCH {name}', @PROBE/@GREP/@XREF lines and '@END_PREFETCH' in the same script");
    }
    if prefetch_given(name) {
        // Comment (invariant): a block, even an empty one, is a choice, so the harness makes no fallback for a record that has the key
        rec["prefetch"] = json!([]);
    }
    let mut waiting = WAITING.lock().unwrap();
    let lines: Vec<String> = waiting.iter().filter(|(n, _)| n == name).flat_map(|(_, l)| l.clone()).collect();
    waiting.retain(|(n, _)| n != name);
    if !lines.is_empty() {
        println!("  [PREFETCH] {name}: {} read(s) wait for the chat that claims it, in its first run", lines.len());
        rec["prefetch"] = json!(lines);
    }
}

/// Add the lines waiting on a record just claimed to the script that claims it.
pub fn prefetch_run(rec: &mut Value, p: &mut Value) {
    let Some(waiting) = rec.as_object_mut().and_then(|r| r.remove("prefetch")) else { return };
    // Comment (constraint): the record is a file other chats can write, so the lines are checked again before they run
    let lines = read_only(waiting.as_array().into_iter().flatten().filter_map(|l| l.as_str()));
    if lines.is_empty() {
        return;
    }
    println!("=== PREFETCHED: {} read(s) chosen by the chat that set this session up run with this script: {} ===", lines.len(), lines.join("; "));
    join_reads(&lines, p);
}

/// Add read-only lines to a script as if it had sent them itself.
pub fn join_reads(lines: &[String], p: &mut Value) {
    if lines.is_empty() {
        return;
    }
    for (key, v) in parse_payload(&format!("@SCRIPT [P: prefetch]\n{}\n", lines.join("\n"))) {
        match v {
            Value::Array(more) if !more.is_empty() => match p[&key].as_array_mut() {
                Some(have) => have.extend(more),
                None => p[&key] = Value::Array(more),
            },
            Value::Bool(true) if key == "git_status" => p[&key] = json!(true),
            _ => {}
        }
    }
}

pub fn read_only<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<String> {
    lines.map(str::trim).filter(|l| is_readonly_prefetch_line(l)).map(String::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_listings_and_help_may_wait_but_no_line_that_writes() {
        for l in ["@SESSIONS", "@SESSIONS tree lead", "@HISTORY", "@HISTORY w1", "@NOTE_LIST", "@NOTE_LIST todo", "@CONTRACTS", "@GIT_COMPARE", "@GIT_COMPARE main HEAD", "@HELP", "@HELP PROBE", "@GIT_STATUS", "@KB rust", "@TREE check /docs/trees/tree_master.txt", "  @PROBE /a.rs | TOC", "@LIST_DIR /src", "@VERDICTS", "@VERDICTS find login flow", "@VERDICTS /src/a.rs"] {
            assert!(is_readonly_prefetch_line(l), "{l}");
        }
        for l in ["@KB add rust", "@KB ADD rust", "@KB", "@NOTE_ADD x", "@CONTRACT a | b", "@TREE sync /a.rs", "@RUN ls", "@GIT_STATUS x", "@GIT_STATUSX", "@SESSIONSX", "@SESSION_END w1", "@HELPER", "@GIT_COMMIT x", "@PROBE", "PROBE /a.rs", "", "@VERDICTS clear", "@VERDICTS CLEAR login flow", "@VERDICT /a.rs | ported"] {
            assert!(!is_readonly_prefetch_line(l), "{l}");
        }
        let mut p = json!({});
        join_reads(&["@SESSIONS".into(), "@HISTORY w1".into(), "@NOTE_LIST".into(), "@CONTRACTS".into(), "@GIT_COMPARE main".into(), "@HELP PROBE".into()], &mut p);
        assert_eq!(p["helps"], json!(["SESSIONS", "HISTORY w1", "PROBE"]), "{p}");
        assert_eq!((&p["notes"][0]["action"], &p["contracts"], &p["git_compare"]), (&json!("list"), &json!([{"action": "list"}]), &json!(["main"])), "{p}");
    }

    #[test]
    fn reads_wait_on_the_split_and_join_the_claiming_script_once() {
        prefetch_hold(&json!({"session": "lead", "unclaim": null, "msgs": [["split", "w1 as qa | aim | a.rs | brief"]],
            "prefetch": [{"session": "", "lines": ["@PROBE /a.rs | Lines | 1-5", "@GIT_STATUS", "@RUN rm x"]}, {"session": "other", "lines": ["@FIND a"]}]}));
        let mut rec = json!({"unclaimed": true});
        prefetch_store("w1", &mut rec);
        assert_eq!(rec["prefetch"], json!(["@PROBE /a.rs | Lines | 1-5", "@GIT_STATUS"]), "a line that changes something never waits");
        let mut p = json!({"probes": ["/own.rs | Lines | 1-2"], "git_status": false, "runs": []});
        prefetch_run(&mut rec, &mut p);
        assert_eq!(p["probes"], json!(["/own.rs | Lines | 1-2", "/a.rs | Lines | 1-5"]));
        assert_eq!((&p["git_status"], &p["runs"]), (&json!(true), &json!([])));
        assert!(rec.get("prefetch").is_none(), "it runs once");
        prefetch_hold(&json!({"session": "me", "unclaim": "brief", "msgs": [], "prefetch": [{"session": "", "lines": ["@FIND b"]}]}));
        let mut mine = json!({});
        prefetch_store("me", &mut mine);
        assert_eq!(mine["prefetch"], json!(["@FIND b"]), "a bare block goes with @UNCLAIM");
        prefetch_hold(&json!({"session": "lead", "unclaim": null, "msgs": [["split", "w2 | aim | a.rs | brief"]], "prefetch": [{"session": "", "lines": ["@FIND c", "@PROBE /a.rs | TOC"]}]}));
        prefetch_approved("w2", &["@PROBE /a.rs | TOC".into(), "@GREP x | in src".into(), "@RUN rm x".into()]);
        prefetch_approved("w3", &["@XREF f".into()]);
        assert!(prefetch_given("w3"), "approved reads stand in for a block");
        let mut both = json!({});
        prefetch_store("w2", &mut both);
        assert_eq!(both["prefetch"], json!(["@PROBE /a.rs | TOC", "@GREP x | in src", "@FIND c"]));
        let mut bad = json!({"prefetch": ["@RUN rm x"]});
        let mut q = json!({"runs": []});
        prefetch_run(&mut bad, &mut q);
        assert_eq!(q, json!({"runs": []}));
    }
}
