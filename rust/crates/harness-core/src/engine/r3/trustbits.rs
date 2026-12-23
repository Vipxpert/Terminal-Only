// /llm_harness/rust/crates/harness-core/src/engine/r3/trustbits.rs
// harness.py 17803-17980: the GOAL line, own to-do checks and the footer notes, agent mode and audience, the trust file (path, key, guarded paths, save), a checkpoint's commit refusal, the trust state, the TRUST NOT CARRIED OVER line, and a swarm worker's trust.

use super::stubs::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::LazyLock;

fn cur_session() -> String {
    CURRENT_SESSION.lock().unwrap().clone().unwrap_or_default()
}

/// The GOAL line, read from the state the caller holds (it may not be saved yet).
pub fn print_goal(state: &Value) {
    _FOOT_CTX.lock().unwrap().state = Some(state.clone());
    footer_rules_print(&["GOAL", "GOAL (not set)"]);
    _FOOT_CTX.lock().unwrap().state = None;
}

/// Remember the session aim an own to-do was last written under.
pub fn todo_aim_mark(note_id: &str) -> Result<(), String> {
    let cs = cur_session();
    if cs.is_empty() || g(&HARNESS_DIR).is_empty() {
        return Ok(());
    }
    let _lock = state_lock("todo_aim_mark")?;
    let mut reg = load_json(Path::new(&sessions_path()), json!({}));
    if let Some(rec) = reg.get_mut(&cs).filter(|r| r.is_object()) {
        let aim = vtext(vget(rec, "aim"));
        if !rec["todo_aim"].is_object() {
            rec["todo_aim"] = json!({});
        }
        rec["todo_aim"][note_id] = json!(aim);
        let _ = save_json(Path::new(&sessions_path()), &reg);
    }
    Ok(())
}

static TODO_RX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*todo\b").unwrap());

/// '[TODO NO EXIT] ...' while this chat's own 'Todo:' note does not say when it is done, '' otherwise.
pub fn todo_no_exit(note: &Value) -> String {
    // Comment (decision): a to-do that never says when it is done outlives its work: a later chat, or this one after a compaction, cannot tell whether to keep it; the chat writes the condition in words and removes the note once it holds (N021: the chat reports, the code moves)
    static DONE_WHEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bdone when\b").unwrap());
    let text = vtext(vget(note, "text"));
    if !TODO_RX.is_match(&text) || DONE_WHEN.is_match(&text) {
        return String::new();
    }
    let id = vtext(vget(note, "id"));
    format!("[TODO NO EXIT] {id} does not say when it is done, so no later chat can tell whether to keep it -> add 'Done when: <a condition you can check>' with @NOTE_EDIT {id}, and send @NOTE_REMOVE {id} once it holds")
}

/// '[TODO BEHIND] ...' while this chat's own 'Todo:' note was last written under another session aim, '' otherwise.
pub fn todo_behind(note: &Value) -> String {
    let cs = cur_session();
    if !TODO_RX.is_match(&vtext(vget(note, "text"))) || cs.is_empty() || g(&HARNESS_DIR).is_empty() {
        return String::new();
    }
    let rec = vget(&load_json(Path::new(&sessions_path()), json!({})), &cs).clone();
    let aim = vtext(vget(&rec, "aim"));
    let id = vtext(vget(note, "id"));
    // Comment (decision): a note written before this check existed has no mark; it takes the current aim silently, so old to-dos do not all start warning at once
    let Some(mark) = vget(&rec, "todo_aim").get(&id).map(vtext) else {
        let _ = todo_aim_mark(&id);
        return String::new();
    };
    // Comment (decision): the owner (2026-12-08) saw a chat pivot (Vercel to another host) and leave its to-do on the old plan for several turns, skimming the note line it sees every run; a separate line that stays until the note is edited is harder to skim past than a mark on that line
    if !aim.is_empty() && mark != aim {
        return format!("[TODO BEHIND] {id} was last written under the aim '{}'; this session's aim is now '{}' -> bring it in step in your next script with @NOTE_EDIT {id} <text> (resend it unchanged if it already fits)", cprefix(&mark, 120), cprefix(&aim, 120));
    }
    String::new()
}

/// The user's notes ride in every footer; each is a layered rule: a note with a condition shows only while it holds.
pub fn print_footer_notes(hide_pinned: bool, only_fired: bool) {
    let cs = cur_session();
    let session = if cs.is_empty() { None } else { Some(cs.as_str()) };
    let notes = load_workspace_notes(None).map(|r| r.0).unwrap_or_else(|e| {
        println!("=== NOTES NOT READ: {e}; fix or remove that line in notes.md (the harness leaves the file as it is) ===");
        Vec::new()
    });
    let mut hidden_pinned: Vec<String> = vec![];
    for note in &notes {
        let id = vtext(vget(note, "id"));
        let how = if vtext(vget(note, "text")).contains(" || ") { format!("brief, the rest via @RULE_GO note/{id} 1") } else { "in full".to_string() };
        if !note_for(note, session) {
            ctx("note", &id, "held back", &format!("pinned to other chats ({})", strs(vget(note, "for")).join(", ")));
            continue;
        }
        let (text, why) = note_view(note);
        let Some(text) = text else {
            ctx("note", &id, "held back", "its condition does not hold now");
            continue;
        };
        if only_fired && why.is_empty() {
            continue;
        }
        let cond = if why.is_empty() { String::new() } else { format!("; its condition holds now: {why}") };
        // Comment (decision): the AI writes every note, so only the [own] mark it sets on its own to-do says who it belongs to; without it a chat that takes this one over would read the AI's plan as the owner's instruction
        if truthy(vget(note, "own")) {
            println!("=== NOTE {id} (this chat's own to-do, written by the AI, not the user's{cond}): {text} ===");
            let behind = todo_behind(note);
            if !behind.is_empty() {
                println!("{behind}");
            }
            let no_exit = todo_no_exit(note);
            if !no_exit.is_empty() {
                println!("{no_exit}");
            }
            ctx("note", &id, "shown", &format!("this chat's own to-do, {how}"));
        } else if hide_pinned && why.is_empty() {
            hidden_pinned.push(id.clone());
            ctx("note", &id, "held back", "compact L1 keeps the user's notes out until @L1_REFRESH");
        } else {
            println!("=== NOTE {id} (the user's{}{cond}): {text} ===", if truthy(vget(note, "for")) { ", pinned to this chat" } else { "" });
            ctx("note", &id, "shown", &format!("the user's, {how}"));
        }
    }
    let machine = load_workspace_notes(Some(&machine_notes_path())).map(|r| r.0).unwrap_or_else(|e| {
        println!("=== MACHINE NOTES NOT READ: {e}; fix or remove that line in {} ===", machine_notes_path());
        Vec::new()
    });
    for note in &machine {
        if !machine_note_for(note, session) {
            continue;
        }
        let (text, why) = note_view(note);
        let Some(text) = text else { continue };
        if only_fired && why.is_empty() {
            continue;
        }
        let id = vtext(vget(note, "id"));
        let held = hide_pinned && why.is_empty();
        ctx("note", &id, if held { "held back" } else { "shown" }, if held { "machine note, compact L1 keeps it out until @L1_REFRESH" } else { "machine note pinned to this chat" });
        if held {
            hidden_pinned.push(id);
        } else {
            let f = vget(note, "for");
            let every = f.is_null() || *f == json!(["*"]);
            println!("=== NOTE {id} (the user's, pinned to every chat on this machine{}{}): {text} ===", if every { "" } else { " that existed when it was pinned" }, if why.is_empty() { String::new() } else { format!("; its condition holds now: {why}") });
        }
    }
    if !hidden_pinned.is_empty() {
        println!("=== USER NOTES: {} omitted during compact L1 ({}; @NOTE_LIST to view, restored on @L1_REFRESH) ===", hidden_pinned.len(), hidden_pinned.join(", "));
    }
}

pub fn rule_hash(body: &str) -> String {
    let b = body.trim().trim_matches('`').trim();
    sha1_hex(b.as_bytes())[..12].to_string()
}

fn env_set(k: &str) -> bool {
    env(k).map(|v| !v.trim().is_empty()).unwrap_or(false)
}

/// True when a host app (Claude Code first) runs the harness as its tool and sets LLM_HARNESS_AGENT.
pub fn agent_mode() -> bool {
    env_set("LLM_HARNESS_AGENT") || env_set("CLAUDE_CODE_SESSION_ID") || env_set("CODEX_SESSION_ID") || env_set("CODEX_THREAD_ID")
}

/// True when the footer prints the auto-shell variant of the standing rules and its turn ceiling.
pub fn agent_audience() -> bool {
    if agent_mode() {
        return true;
    }
    let cs = cur_session();
    let rec = if cs.is_empty() { json!({}) } else { vget(&load_json(Path::new(&sessions_path()), json!({})), &cs).clone() };
    if valid_link(vget(&rec, "link").as_str()) {
        return false;
    }
    truthy(vget(&rec, "host")) || ENDED_HOST.load(Ordering::SeqCst)
}

pub fn agent_allow_path() -> String {
    join(&[&g(&HARNESS_DIR), "agent_allow.json"])
}

pub const TRUST_GIT_KINDS: &[&str] = &["commit", "fold"];
pub const TRUST_GUARDED: &[&str] = &[".git", crate::storage::NEW_DIR, crate::storage::OLD_DIR, ".claude", ".opencode", ".codex", ".agents"];

/// The user's trust switches, kept per user outside every project, so no chat can edit its own.
pub fn trust_path() -> String {
    join(&[&home_dir(), "trust.json"])
}

pub fn trust_key() -> String {
    norm_real_path(".")
}

/// True for a path no auto-shell chat may change, trusted or not: git's own folder, the harness's state and the host's settings.
pub fn trust_guarded(path: &str) -> bool {
    let r = path.trim().replace('\\', "/").trim_start_matches('/').to_lowercase();
    TRUST_GUARDED.iter().any(|p| r == *p || r.starts_with(&format!("{p}/")))
}

/// Write one project's trust entry (None removes it), re-reading trust.json under the home lock.
// Comment (workaround): Python's home_lock raised out of this; its callers expect no result, so a lock that cannot be had leaves trust.json as it was
pub fn save_trust(key: &str, entry: Option<Value>) {
    // Comment (invariant): trust.json is shared by every project on the machine and each project's state_lock guards only that project, so saving a whole copy read earlier dropped another project's entry written in between (seen when two test suites switched trust at once)
    let path = trust_path();
    let Ok(_lock) = home_lock("save_trust") else { return };
    let mut data = load_json(Path::new(&path), json!({}));
    if !data.is_object() {
        data = json!({});
    }
    match entry {
        None => {
            data.as_object_mut().unwrap().remove(key);
        }
        Some(e) => data[key] = e,
    }
    let _ = save_json(Path::new(&path), &data);
}

/// Why a commit of this session must not land here: this folder is on another chat's trust checkpoint branch. -> the refusal text, or None.
pub fn checkpoint_commit_refusal(session: &str) -> Option<String> {
    // Comment (decision): in the owner's tools project a trusted chat's checkpoint was checked out in the shared folder, 19 commits of a manual chat landed on it unseen, and they were stranded when the folder went back to main (2026-12-10)
    let t = vget(&load_json(Path::new(&trust_path()), json!({})), &trust_key()).clone();
    let cp = vtext(vget(vget(&t, "checkpoint"), "branch"));
    if cp.is_empty() || t["session"] == session || run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1.trim() != cp {
        return None;
    }
    let ts = if truthy(vget(&t, "session")) { py_str(&t["session"]) } else { "?".into() };
    let me = if session.is_empty() { "?" } else { session };
    Some(format!("this folder is on {cp}, the trust checkpoint of chat {ts}, which the user has not reviewed yet, so a commit of session {me} here would land in that chat's work and be left behind when the folder goes back to main. Nothing was committed. -> tell the user: they keep or discard that checkpoint in --trust review (the folder then returns to main), or you work in a worktree of your own (@GIT_WORKTREE add <branch>); your changes stay uncommitted meanwhile"))
}

/// How the review notice names a checkpoint's trust: on for this chat, on only for an earlier chat, or off.
pub fn trust_state(t: &Value) -> String {
    let until_ok = vget(t, "until").is_null() || py_float(&t["until"]) > now();
    if !(truthy(vget(t, "session")) && until_ok) {
        return "trust is off".into();
    }
    let hid = host_session_id();
    let ths = vget(t, "host_session_id");
    if !hid.is_empty() && !ths.is_null() && *ths != hid.as_str() {
        return format!("trust is on for session {} in an earlier {} chat only, not this one", py_str(&t["session"]), if truthy(vget(t, "host")) { py_str(&t["host"]) } else { "host".into() });
    }
    format!("trust is still on for session {}", py_str(&t["session"]))
}

/// Python's import-time @footer_rule registration of TRUST NOT CARRIED OVER; main calls it once at startup, after register_footer_rules_r3b.
pub fn register_footer_rules_r3c() {
    footer_rule("TRUST NOT CARRIED OVER", &["trust-elsewhere"], _foot_trust_elsewhere);
}

/// Auto-shell footer when the user trusted this session in an earlier host chat.
pub fn _foot_trust_elsewhere(_why: &str) -> Value {
    let hid = host_session_id();
    let raw = trust_record();
    let sb = vtext(vget(vget(&raw, "sandbox"), "image"));
    let cs = cur_session();
    let gl = if gloss_due("TRUST NOT CARRIED OVER") { format!("; {}", vtext(&GLOSSARY["TRUST NOT CARRIED OVER"])) } else { String::new() };
    json!(format!("TRUST NOT CARRIED OVER: the user trusted session {cs} in an earlier {} chat ({}), and this chat is {}, so this chat's edits and commits go to the user again as in an untrusted chat; if they want this chat trusted: {}{gl}",
        if truthy(vget(&raw, "host")) { py_str(&raw["host"]) } else { "host".into() }, cprefix(&py_str(vget(&raw, "host_session_id")), 8), cprefix(&hid, 8),
        ready_command(&format!("--trust {cs}{}", if sb.is_empty() { String::new() } else { format!(" --sandbox {sb}") }))))
}

/// A swarm worker's trust entry, made by its leader's open; good only while the leader is still trusted and the worktree is on the worker's branch. -> the entry, or None.
pub fn worker_trust(t: &Value, hid: &str, session: &str) -> Option<Value> {
    // Comment (decision): the user's one trust grant covers the workers a trusted leader opens (decision 2 of docs/plan.md), so a worker never asks; it follows the leader's trust, so --trust off for the leader (or its end time) leaves every worker untrusted at once
    let wo = vget(t, "worker_of");
    let lead = vget(&load_json(Path::new(&trust_path()), json!({})), &vtext(vget(wo, "key"))).clone();
    if lead["session"] != *vget(wo, "session") || !truthy(vget(&lead, "host_session_id")) || (!vget(&lead, "until").is_null() && py_float(&lead["until"]) <= now()) {
        return None;
    }
    if t["session"] != session || run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1.trim() != vtext(vget(t, "branch")) {
        return None;
    }
    let mut t = t.clone();
    if vget(&t, "host_session_id").is_null() {
        // Comment (invariant): the token reaches only the process the harness launched (its environment); trust.json keeps its hash, so a chat reading that file cannot take the worker's trust, and the first run that shows it binds the entry to its host session id for good
        let tok = env("LLM_HARNESS_SWARM_TOKEN").unwrap_or_default();
        if hid.is_empty() || tok.is_empty() || sha256_hex(tok.as_bytes()) != vtext(vget(&t, "token_hash")) {
            return None;
        }
        t["host_session_id"] = json!(hid);
        save_trust(&trust_key(), Some(t.clone()));
    }
    Some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trust_bits() {
        assert!(trust_guarded("/.git/config") && trust_guarded(".Claude\\settings.json") && !trust_guarded("src/.gitkeep"));
        assert_eq!(rule_hash("  `abc`  "), sha1_hex(b"abc")[..12].to_string());
        assert_eq!(todo_no_exit(&json!({"id": "N1", "text": "Todo: x"})), "[TODO NO EXIT] N1 does not say when it is done, so no later chat can tell whether to keep it -> add 'Done when: <a condition you can check>' with @NOTE_EDIT N1, and send @NOTE_REMOVE N1 once it holds");
        assert_eq!(todo_no_exit(&json!({"id": "N1", "text": "Todo: x. Done when: y"})), "");
        assert_eq!(todo_no_exit(&json!({"id": "N1", "text": "a fact"})), "");
        assert_eq!(trust_state(&json!({})), "trust is off");
        assert_eq!(trust_state(&json!({"session": "s", "until": 1.0})), "trust is off");
    }
}
