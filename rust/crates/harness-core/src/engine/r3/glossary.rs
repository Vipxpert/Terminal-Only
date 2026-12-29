// /llm_harness/rust/crates/harness-core/src/engine/r3/glossary.rs
// harness.py 15731-15997: @MILESTONE, the handshake's states line, the AUTO switch, the L1 anchor and compact turns, the footer glossary (explain once per rules window), the working set and restore line, @HELP TAG, and --compacted.

use super::stubs::*;
use super::enforce::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{LazyLock, Mutex};

/// @MILESTONE <what is done>: a borrower records a finished step on the session whose work it holds.
pub fn milestone_directive(p: &Value) -> Result<(), String> {
    let me = vtext(vget(p, "session"));
    let mut text = vtext(vget(p, "milestone")).trim().to_string();
    if truthy(vget(p, "side")) || truthy(vget(p, "repeatable")) || me.is_empty() {
        println!("  [MILESTONE REFUSED] it needs a numbered script with an @SESSION line (not @SIDE or @REPEATABLE). Nothing recorded.");
        return Ok(());
    }
    if text.is_empty() {
        println!("  [MILESTONE REFUSED] say what is done: @MILESTONE <what is done>. Nothing recorded.");
        return Ok(());
    }
    let (target, ev);
    {
        let _lock = state_lock("milestone_directive")?;
        let mut reg = load_json(Path::new(&sessions_path()), json!({}));
        let owners: Vec<String> = vget(vget(&reg, &me), "borrowed").as_array().cloned().unwrap_or_default().iter().map(|b| vtext(vget(b, "from"))).filter(|f| reg.get(f).is_some()).collect();
        let mut t = if owners.len() == 1 { Some(owners[0].clone()) } else { None };
        if owners.len() > 1 {
            if let Some((head, rest)) = text.split_once('|') {
                if owners.contains(&head.trim().to_string()) && !rest.trim().is_empty() {
                    t = Some(head.trim().to_string());
                    text = rest.trim().to_string();
                }
            }
        }
        let Some(tg) = t else {
            println!("  [MILESTONE REFUSED] {}. Nothing recorded.", if owners.is_empty() { "this session borrows no work".to_string() } else { format!("it borrows from several sessions ({}): write @MILESTONE <owner> | <what is done>", owners.join(", ")) });
            return Ok(());
        };
        ev = check_evidence(&me);
        let mut log = vget(&reg[&tg], "milestones").as_array().cloned().unwrap_or_default();
        log.push(json!({"by": me, "script": *CURRENT_SCRIPT.lock().unwrap(), "text": cprefix(&text, 300), "time": now(), "evidence": ev}));
        let start = log.len().saturating_sub(20);
        reg[&tg]["milestones"] = json!(log[start..].to_vec());
        let _ = save_json(Path::new(&sessions_path()), &reg);
        target = tg;
    }
    println!("  [MILESTONE] recorded on {target}'s session: {}{}", cprefix(&text, 120), evidence_text(&ev));
    Ok(())
}

/// One handshake line with the switches that change how the harness behaves on this machine for this project.
pub fn harness_states_line() -> String {
    let e = |k: &str| env(k).unwrap_or_default();
    let copy = if !e("LLM_HARNESS_NO_COPY").is_empty() || !e("LLM_HARNESS_NO_PROMPT").is_empty() {
        "off"
    } else if e("LLM_HARNESS_COPY").to_lowercase() == "auto" {
        "always at once"
    } else if e("LLM_HARNESS_COPY").to_lowercase() == "ask" {
        "always asks"
    } else {
        "at once while the terminal is in front, otherwise asks"
    };
    let fetch = env("LLM_HARNESS_FETCH").unwrap_or_else(|| "60".into()).trim().to_lowercase();
    format!(
        "=== HARNESS STATES (this machine, this project): stewardship {} | auto-copy of the output: {copy} | upstream fetch: {}{} ==={}",
        if steward_on() { "on" } else { "off" },
        if fetch == "off" { "off".to_string() } else { format!("at most every {fetch} s") },
        if auto_on() { " | AUTO status line ON" } else { "" },
        if step_on() { " | step mode ON" } else { "" }
    )
}

pub fn auto_path() -> String {
    join(&[&g(&HARNESS_DIR), "auto.json"])
}

/// True when the user switched the AUTO status line on for this project on this machine (--auto on); anything unreadable counts as off.
pub fn auto_on() -> bool {
    if g(&HARNESS_DIR).is_empty() {
        return false;
    }
    truthy(vget(&load_json(Path::new(&auto_path()), json!({})), "on"))
}

pub static L1_REFRESH: Mutex<bool> = Mutex::new(false);
/// The words given with @L1_REFRESH (how the compaction was detected, and how sure), '' for a bare @L1_REFRESH; Python kept them in L1_REFRESH itself.
// Comment (invariant): L1_REFRESH became a bool in the port, which dropped the chat's reason, so every refresh printed 'no reason/certainty specified'
pub static L1_REFRESH_WHY: Mutex<String> = Mutex::new(String::new());
pub static PING_ONLY: Mutex<bool> = Mutex::new(false);
pub const COMPACT_MAX_TURNS: i64 = 50;
pub const COMPACT_MAX_TURNS_AGENT: i64 = 80;

/// Loose periodic safety ceiling (default 50 clean turns in chat mode, 80 in auto-shell) before full L1 reprints automatically.
pub fn compact_max_turns() -> i64 {
    let default = if agent_audience() { COMPACT_MAX_TURNS_AGENT } else { COMPACT_MAX_TURNS };
    match env("LLM_HARNESS_COMPACT_MAX_TURNS").filter(|v| !v.is_empty()) {
        None => default.max(2),
        Some(v) => v.trim().parse::<i64>().map(|n| n.max(2)).unwrap_or(default),
    }
}

fn cur_session() -> String {
    CURRENT_SESSION.lock().unwrap().clone().unwrap_or_default()
}

/// Footer-only anchor (<num>-<6hex>), compact-turn counter, and pending host-hook compaction reason on CURRENT_SESSION.
pub fn session_l1_anchor(state: Option<&Value>, rotate: bool, bump_turn: bool, pop_compacted: bool) -> Result<(String, i64, String), String> {
    let cs = cur_session();
    if cs.is_empty() || g(&HARNESS_DIR).is_empty() {
        return Ok((String::new(), 0, String::new()));
    }
    transcript_compaction_once();
    let _lock = state_lock("session_l1_anchor")?;
    let mut reg = load_json(Path::new(&sessions_path()), json!({}));
    let Some(rec) = reg.get_mut(&cs).filter(|r| r.is_object()) else { return Ok((String::new(), 0, String::new())) };
    let mut changed = false;
    let hook_reason = rec.get("compacted_reason").map(vtext).unwrap_or_default();
    if pop_compacted && rec.get("compacted_reason").is_some() {
        rec.as_object_mut().unwrap().remove("compacted_reason");
        changed = true;
    }
    if rotate || !truthy(vget(rec, "l1_anchor")) {
        let num = state.map(|s| py_int(vget(s, "last_num"))).unwrap_or(0);
        let raw = format!("{cs}|{num}|{:.6}|{}|{}", now(), std::process::id(), vtext(vget(rec, "l1_anchor")));
        rec["l1_anchor"] = json!(format!("{num}-{}", &sha256_hex(raw.as_bytes())[..6]));
        rec["l1_compact_turns"] = json!(0);
        rec.as_object_mut().unwrap().remove("l1_token");
        changed = true;
    } else if bump_turn {
        rec["l1_compact_turns"] = json!(py_int(vget(rec, "l1_compact_turns")) + 1);
        changed = true;
    }
    let out = (vtext(vget(rec, "l1_anchor")), py_int(vget(rec, "l1_compact_turns")), hook_reason);
    if changed {
        let _ = save_json(Path::new(&sessions_path()), &reg);
    }
    Ok(out)
}

// Comment (decision): the owner's design (2026-12-06): footer lines that repeat on every run (checkpoint, trust, install state, this chat's scope, the session list, the reread hint) explain themselves once per rules window, the stretch between two full rules prints that the L1 anchor marks; after that they print their tag and specifics only, and a full print (refresh, compaction, a new chat) explains them again, so an explanation a summary dropped comes back with the rules; refusals and failures always print in full
pub static GLOSSARY: LazyLock<Value> = LazyLock::new(|| {
    json!({
        "CHECKPOINT": "the user reviews it when back and keeps, discards or rolls it back, so commit each verified step with a clear message, without asking the user first (each commit queues a --trust review in their desk tab by itself, and that review is their confirmation): each commit is a point they can return to",
        "TRUSTED BY THE USER": "instead of handing the user a script (commit only verified work, as always); the harness still refuses push, a rebase or conflicting pull (@GIT_PULL brings in the user's own upstream commits: a fast-forward, or '@GIT_PULL merge' when clean), branches, tags, accounts, remotes and changes to .git, .llm_harness, .claude, .opencode, .codex and .agents, and the questions only the terminal can answer (@TAKEOVER, @ATTACH, @PEER) wait for the user with no time limit: tell them what waits; a command that needs the user's own console (ssh or sudo asking for a password, a device on their network, a program outside the sandbox) goes to them as '@DESK --run <command>', never handed to them to type",
        "INSTALL STALE (held)": "the user's keep in --trust review (k; c to go on trusting; p to push too) installs it",
        "INSTALL STALE": "run.cmd here (run.sh on Linux and macOS) installs it and opens the menu; a chat hands the user @RUN cmd.exe /c run.cmd --install-only (sh run.sh --install-only), or sends '@DESK --run' with that command when it is trusted or in auto-shell, since its @RUN then runs in the sandbox, where cmd.exe is not",
        "TRUST NOT CARRIED OVER": "a rewind, /clear or new chat gets a new host id and trust never moves by itself: tell the user in one line and pass on the --trust offer as the line names it (through @DESK when there is a desk), never move it yourself",
        "OTHER SESSIONS": "@SESSIONS lists each one's aim, write scope and chat address",
        "[REVISIT]": "the file or definitions were read before and are unchanged since: reread only what is no longer verbatim in your context; a reference you need whole and no longer hold verbatim -> reread it whole in one probe: @PROBE /<file> | Lines | all",
    })
});
pub const GLOSSARY_STATE: &[&str] = &["CHECKPOINT", "TRUSTED BY THE USER", "INSTALL STALE (held)", "INSTALL STALE", "TRUST NOT CARRIED OVER", "OTHER SESSIONS"];

/// Python's _GLOSSARY_RUN dict: this output's explained and shown tags, and the cached rules window.
#[derive(Default, Clone)]
pub struct GlossaryRun {
    pub long: Vec<String>,
    pub seen: Vec<String>,
    pub win_key: Option<(String, bool)>,
    pub win: (String, BTreeSet<String>),
}
pub static _GLOSSARY_RUN: Mutex<Option<GlossaryRun>> = Mutex::new(None);

fn gloss_keys() -> Vec<String> {
    let mut k: Vec<String> = GLOSSARY.as_object().unwrap().keys().cloned().collect();
    k.sort();
    k
}

/// (anchor, keys): the current rules window and the footer explanations already given in it; ('', empty) when every explanation must print.
pub fn glossary_window() -> (String, BTreeSet<String>) {
    let key = (cur_session(), *L1_REFRESH.lock().unwrap());
    {
        let run = _GLOSSARY_RUN.lock().unwrap();
        if let Some(r) = run.as_ref().filter(|r| r.win_key.as_ref() == Some(&key)) {
            return r.win.clone();
        }
    }
    let (mut win, mut done) = (String::new(), BTreeSet::new());
    // Comment (order): the footer's first session lines ask for the window before print_footer_body reads compacted_reason, so a compaction the transcript shows is marked here, before anything decides what to print
    transcript_compaction_once();
    if !key.0.is_empty() && !g(&HARNESS_DIR).is_empty() && compact_on() && !key.1 {
        let rec = vget(&load_json(Path::new(&sessions_path()), json!({})), &key.0).clone();
        let anc = vtext(vget(&rec, "l1_anchor"));
        let gl = vget(&rec, "glossary");
        if !anc.is_empty() && !truthy(vget(&rec, "compacted_reason")) {
            done = if vget(gl, "anchor") == anc.as_str() { strs(vget(gl, "keys")).into_iter().collect() } else { BTreeSet::new() };
            win = anc;
        }
    }
    let mut run = _GLOSSARY_RUN.lock().unwrap();
    let r = run.get_or_insert_with(GlossaryRun::default);
    r.win_key = Some(key);
    r.win = (win, done);
    r.win.clone()
}

/// True when a footer line should carry its explanation: the first time in this rules window and in this output.
pub fn gloss_due(key: &str) -> bool {
    {
        let mut run = _GLOSSARY_RUN.lock().unwrap();
        let r = run.get_or_insert_with(GlossaryRun::default);
        r.seen.push(key.to_string());
        if r.long.iter().any(|k| k == key) {
            return false;
        }
    }
    let (win, done) = glossary_window();
    if !win.is_empty() && done.contains(key) {
        return false;
    }
    _GLOSSARY_RUN.lock().unwrap().get_or_insert_with(GlossaryRun::default).long.push(key.to_string());
    true
}

/// Set by a run that waited for messages: its output may sit unread in a background file.
pub static LINES_UNREAD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// True when a long footer line must print in full: its first time in this prompt, whenever its text differs from the last full print, and after a compaction or @L1_REFRESH.
pub fn line_due(rid: &str, text: &str) -> bool {
    let mark = crate::engine::r4::host::prompt_mark();
    let key = format!("LINE {rid}#{}", &sha256_hex(format!("{mark}|{text}").as_bytes())[..12]);
    // Comment (decision): PM-356 (owner, 2026-12-24): a refresh gives back the exact text, never 'in full earlier', so on @L1_REFRESH and after a host compaction every line is due
    let due = gloss_due(&key) || crate::engine::r4::footer_body::refresh_now();
    if due {
        LINE_TEXTS.lock().unwrap().push((key, text.to_string()));
    }
    due
}

// Comment (invariant): PM-184 (2026-12-23): a long line counts as shown only once its output reached the chat; a cut sends part of a run to @MORE, and a message printed in full there came back on every later run as its first words only
static LINE_TEXTS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
static CUT_KEYS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Output a cut kept from the chat (it waits for @MORE): the long lines this run printed in full in it count as not shown, so the next run prints them whole again.
pub fn lines_cut(rest: &str) {
    let keys: Vec<String> = LINE_TEXTS.lock().unwrap().iter().filter(|(_, t)| cut_off(t, rest)).map(|(k, _)| k.clone()).collect();
    if keys.is_empty() {
        return;
    }
    if let Some(r) = _GLOSSARY_RUN.lock().unwrap().as_mut() {
        r.long.retain(|k| !keys.contains(k));
    }
    CUT_KEYS.lock().unwrap().extend(keys);
}

/// Whether a line's text went, whole or in part, into what a cut kept back.
fn cut_off(text: &str, rest: &str) -> bool {
    let lines: Vec<String> = text.lines().map(str::trim).filter(|l| l.chars().count() >= 20).map(|l| l.chars().take(80).collect()).collect();
    if lines.is_empty() {
        return !text.trim().is_empty() && rest.contains(text.trim());
    }
    lines.iter().any(|l| rest.contains(l.as_str()))
}

/// After the run's output went out: the lines a cut kept back leave the session's saved window, which glossary_commit wrote before the output was paged. -> the keys taken back.
pub fn settle_cut_lines() -> Vec<String> {
    let keys = std::mem::take(&mut *CUT_KEYS.lock().unwrap());
    LINE_TEXTS.lock().unwrap().clear();
    let cs = cur_session();
    if keys.is_empty() || cs.is_empty() || g(&HARNESS_DIR).is_empty() {
        return keys;
    }
    let Ok(_lock) = state_lock("settle_cut_lines") else { return keys };
    let mut reg = load_json(Path::new(&sessions_path()), json!({}));
    if let Some(rec) = reg.get_mut(&cs).filter(|r| r.is_object()) {
        if drop_saved_keys(rec, &keys) {
            let _ = save_json(Path::new(&sessions_path()), &reg);
        }
    }
    keys
}

fn drop_saved_keys(rec: &mut Value, keys: &[String]) -> bool {
    let Some(have) = rec.get_mut("glossary").and_then(|g| g.get_mut("keys")).and_then(Value::as_array_mut) else { return false };
    let n = have.len();
    have.retain(|k| !k.as_str().is_some_and(|k| keys.iter().any(|c| c == k)));
    have.len() != n
}

/// Whether a cut kept a message's full text from the chat: its line key ('message <id>') is among the cut ones.
pub fn kept_back(id: &str, cut: &[String]) -> bool {
    let head = format!("LINE message {id}#");
    cut.iter().any(|k| k.starts_with(&head))
}

/// The keys kept after a run: a LINE key replaces the older one of the same line; with 'unread', the run's own LINE keys are left out.
// Comment (invariant): only the newest full text of a line counts as shown, so a line that went from A to B and back to A prints in full again, instead of pointing the chat at B
fn merge_keys(done: BTreeSet<String>, long: &[String], unread: bool) -> BTreeSet<String> {
    let mut keys = done;
    for k in long {
        if let Some((line, _)) = k.strip_prefix("LINE ").and_then(|r| r.rsplit_once('#')) {
            keys.retain(|o| o.strip_prefix("LINE ").and_then(|r| r.rsplit_once('#')).map_or(true, |(l, _)| l != line));
            if unread {
                continue;
            }
        }
        keys.insert(k.clone());
    }
    keys
}

/// After the footer: keep which explanations this rules window has given, and which tags this run showed.
// Comment (workaround): Python's state_lock raised out of this; r2's callers expect no result, so a lock that cannot be had keeps nothing
pub fn glossary_commit() {
    let run = _GLOSSARY_RUN.lock().unwrap().take().unwrap_or_default();
    let cs = cur_session();
    if run.seen.is_empty() || cs.is_empty() || g(&HARNESS_DIR).is_empty() {
        return;
    }
    let win = run.win.0.clone();
    let Ok(_lock) = state_lock("glossary_commit") else { return };
    let mut reg = load_json(Path::new(&sessions_path()), json!({}));
    let Some(rec) = reg.get_mut(&cs).filter(|r| r.is_object()) else { return };
    let anc = vtext(vget(rec, "l1_anchor"));
    // Comment (invariant): explanations given before the anchor turned over in this run (a full print the earlier footer lines could not foresee) do not count for the new window
    // Comment (invariant): the kept keys are read again here, under the lock: a listener that ran for an hour held the keys of its start, and would put back lines other runs have replaced since
    let gl = vget(rec, "glossary");
    let done: BTreeSet<String> = if !win.is_empty() && anc == win && vget(gl, "anchor") == anc.as_str() { strs(vget(gl, "keys")).into_iter().collect() } else { BTreeSet::new() };
    let keys = merge_keys(done, &run.long, LINES_UNREAD.load(std::sync::atomic::Ordering::SeqCst));
    let seen: BTreeSet<String> = run.seen.iter().cloned().collect();
    let gl = json!({"anchor": anc, "keys": keys.into_iter().collect::<Vec<_>>(), "last": seen.into_iter().collect::<Vec<_>>()});
    if rec.get("glossary") != Some(&gl) {
        rec["glossary"] = gl;
        let _ = save_json(Path::new(&sessions_path()), &reg);
    }
}

/// Note a case opened ('cases'), knowledge entries read or written ('kb') or command syntax printed ('syntax') since the last full rules print.
pub fn working_set_add(kind: &str, names: &[String]) -> Result<(), String> {
    let cs = cur_session();
    if cs.is_empty() || g(&HARNESS_DIR).is_empty() || names.is_empty() {
        return Ok(());
    }
    let _lock = state_lock("working_set_add")?;
    let mut reg = load_json(Path::new(&sessions_path()), json!({}));
    let Some(rec) = reg.get_mut(&cs).filter(|r| r.is_object()) else { return Ok(()) };
    let mut ws = if rec["working_set"].is_object() { rec["working_set"].clone() } else { json!({}) };
    let have = strs(vget(&ws, kind));
    let add: Vec<String> = names.iter().filter(|n| !have.contains(n)).cloned().collect();
    // Comment (invariant): the working set empties at every full rules print, while kb_held keeps every entry this session read or added, so kb_touch can name them again in a later rules window
    let held = strs(vget(rec, "kb_held"));
    let keep: Vec<String> = if kind == "kb" { names.iter().filter(|n| !held.contains(n)).cloned().collect() } else { vec![] };
    if !ws[kind].is_array() {
        ws[kind] = json!([]);
    }
    if !add.is_empty() || !keep.is_empty() {
        let mut all = have;
        all.extend(add);
        ws[kind] = json!(all);
        rec["working_set"] = ws;
        if !keep.is_empty() {
            let mut h = held;
            h.extend(keep);
            let start = h.len().saturating_sub(200);
            rec["kb_held"] = json!(h[start..].to_vec());
        }
        let _ = save_json(Path::new(&sessions_path()), &reg);
    }
    Ok(())
}

#[cfg(test)]
mod refresh_tests {
    use super::*;

    #[test]
    fn on_a_refresh_every_line_is_due_again() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        *L1_REFRESH.lock().unwrap() = true;
        let (a, b) = (line_due("pm356-test", "the same text"), line_due("pm356-test", "the same text"));
        *L1_REFRESH.lock().unwrap() = false;
        crate::engine::r4::footer_body::REFRESHING.store(false, std::sync::atomic::Ordering::Relaxed);
        assert!(a && b, "a refresh never says 'in full earlier'");
    }
}

/// After a full rules print: the footer tags and the cases and knowledge entries used since the last full print, which a summary may have dropped; the working set then starts over.
pub fn restore_line(_anchor: &str) -> Result<(), String> {
    let cs = cur_session();
    if cs.is_empty() || g(&HARNESS_DIR).is_empty() {
        return Ok(());
    }
    let (gl, ws, held, mut cases_held);
    {
        let _lock = state_lock("restore_line")?;
        let mut reg = load_json(Path::new(&sessions_path()), json!({}));
        let Some(rec) = reg.get_mut(&cs).filter(|r| r.is_object()) else { return Ok(()) };
        gl = vget(rec, "glossary").clone();
        ws = vget(rec, "working_set").clone();
        held = strs(vget(rec, "kb_held"));
        // Comment (decision): PM-443 (owner via the leader, 2026-12-24): what a session reached comes back at every refresh until it exits, is discarded or the session ends; knowledge was held (kb_held) and layered rules keep their positions, but a case opened by name lived only in the working set, which each full print clears, so it dropped off at the second refresh
        cases_held = strs(vget(rec, "cases_held"));
        for c in strs(vget(&ws, "cases")) {
            if !cases_held.contains(&c) {
                cases_held.push(c);
            }
        }
        if truthy(&ws) {
            rec["working_set"] = json!({});
            rec["cases_held"] = json!(cases_held);
            let _ = save_json(Path::new(&sessions_path()), &reg);
        }
    }
    let pos = crate::engine::r4::rule_ops::layer_positions(None);
    cases_held.retain(|c| !pos.get(&format!("case/{c}")).is_some_and(|p| truthy(vget(p, "off")) || (p.get("why").is_some() && vtext(vget(p, "at")) == "trigger")));
    // Comment (decision): a state line (checkpoint, trust, install, session list) that this full print does not show no longer applies, and restoring its meaning told an untrusted new chat about trust (trust_home_race_test); only event tags such as [REVISIT] come back
    let long = _GLOSSARY_RUN.lock().unwrap().as_ref().map(|r| r.long.clone()).unwrap_or_default();
    let last: BTreeSet<String> = strs(vget(&gl, "last")).into_iter().collect();
    let tags: Vec<String> = last.into_iter().filter(|k| GLOSSARY.get(k).is_some() && !GLOSSARY_STATE.contains(&k.as_str()) && !long.contains(k)).collect();
    let mut parts: Vec<String> = vec![];
    if !tags.is_empty() {
        parts.push(format!("tags: {}", tags.iter().map(|k| format!("{k} = {}", vtext(&GLOSSARY[k]))).collect::<Vec<_>>().join("; ")));
    }
    let cases = strs(vget(&ws, "cases"));
    if !cases.is_empty() {
        parts.push(format!("cases opened: {} (@HELP CASE <name>)", cases.join(", ")));
    }
    let kb = strs(vget(&ws, "kb"));
    if !kb.is_empty() {
        parts.push(format!("knowledge read or added: {} (@KB <id>)", kb[..kb.len().min(12)].join(", ")));
    }
    let held_all = held.clone();
    let earlier: Vec<String> = held.into_iter().filter(|i| !kb.contains(i)).collect();
    if !earlier.is_empty() {
        // Comment (decision): the owner (2026-12-08) wants knowledge back by relevance: an entry held from an earlier window returns only when a file of its technology was read or changed since the last full print; the rest is a count, and kb_touch names them again once a file of theirs is touched
        let lib = kb_library();
        let tech_of = |id: &str| lib.iter().find(|e| e["id"] == id).map(|e| vtext(&e["tech"]));
        let touched = strs(vget(&ws, "kb_touched"));
        let back: Vec<String> = earlier.iter().filter(|i| tech_of(i).map(|t| touched.contains(&t)).unwrap_or(false)).cloned().collect();
        let rest = earlier.len() - back.len();
        if !back.is_empty() {
            parts.push(format!("knowledge held from earlier for what the files worked on use: {} (@KB <id>)", back[..back.len().min(12)].join(", ")));
        }
        if rest > 0 {
            parts.push(format!("{rest} more entr{} held from earlier, for technologies no file touched since the last full print (named again when one is)", if rest == 1 { "y" } else { "ies" }));
        }
    }
    // Comment (decision): PM-356 (owner, 2026-12-24): 'the purpose of a refresh is to give back the exact text that would get lost', so a refresh prints the layers reached and the knowledge entries in full instead of naming them
    if crate::engine::r4::footer_body::refresh_now() {
        let layers = crate::engine::r4::layer_print::reached_layers_text();
        let lib = kb_library();
        let mut ids: Vec<String> = kb.clone();
        ids.extend(held_all.into_iter().filter(|i| !kb.contains(i)));
        let mut entries: Vec<String> = ids.iter().map(|id| match lib.iter().find(|e| e["id"] == id.as_str()) {
            Some(e) => {
                let fields: Vec<String> = e.as_object().map(|o| o.iter().filter(|(k, v)| !["tech", "id", "file", "detect", "cls"].contains(&k.as_str()) && v.is_string() && !vtext(v).is_empty()).map(|(k, v)| format!("{k}: {}", vtext(v))).collect()).unwrap_or_default();
                format!("  KB {} ({}): {}", vtext(&e["id"]), vtext(&e["tech"]), fields.join(" | "))
            }
            // Comment (decision): PM-443: an entry whose library is not there printed nothing under a header saying it is given back; it is named, with where it was looked for
            None => format!("  KB {id}: its text is missing: no entry with this id in the knowledge library (looked in {})", crate::engine::r4::knowledge::knowledge_dir()),
        }).collect();
        let defs = crate::engine::r4b::cases::l1_cases(None);
        let case_lines: Vec<String> = cases_held.iter().filter(|c| !layers.iter().any(|l| l.contains(&format!(" case/{c},")))).map(|c| match defs.iter().find(|d| d.0 == c.to_lowercase()) {
            Some(d) => format!("  === CASE case/{} (opened by this session{}): {} | its exit: the situation is handled (@RULE_GO case/{} <n> | <why>) ===", d.0, if d.2.is_empty() { String::new() } else { format!(", when {}", d.2) }, d.3.trim(), d.0),
            None => format!("  === CASE case/{c}: its text is missing: no case of that name in workflow_commands.txt next to the harness ==="),
        }).collect();
        entries.splice(0..0, case_lines);
        if !parts.is_empty() || !layers.is_empty() || !entries.is_empty() {
            println!("[L1-Restore] given back in full, since this is a refresh: the layered rules, cases and notes at the layer this session reached, and the knowledge it used{}", if tags.is_empty() { String::new() } else { format!(" | tags: {}", tags.iter().map(|k| format!("{k} = {}", vtext(&GLOSSARY[k]))).collect::<Vec<_>>().join("; ")) });
            for l in layers.iter().chain(entries.iter()) {
                println!("{l}");
            }
        }
    } else if !parts.is_empty() {
        println!("[L1-Restore] what this session used before this full print, which a summary may have dropped: {} | reread only what the current work still needs; this list starts over now, so what is not reread drops off", parts.join(" | "));
    }
    Ok(())
}

/// @HELP TAG [name]: what a footer tag means.
pub fn print_tag(name: &str) {
    if name.is_empty() {
        println!("\n=== TAGS (each footer line explains itself once per full rules print, then shows its tag and specifics only) ===");
        for k in gloss_keys() {
            println!("  {k}: {}", vtext(&GLOSSARY[&k]));
        }
        return;
    }
    let want = name.trim().trim_matches(|c| "[]=: ".contains(c)).to_uppercase();
    let hits: Vec<String> = gloss_keys().into_iter().filter(|k| k.trim_matches(|c| c == '[' || c == ']').to_uppercase().starts_with(&want)).collect();
    println!("\n=== TAG {} ===", name.trim());
    for k in &hits {
        println!("  {k}: {}", vtext(&GLOSSARY[k]));
    }
    if hits.is_empty() {
        println!("  no stored explanation for that tag; tags: {} | a rule tag ([L1-...]) prints with @HELP L1-<name>, a case with @HELP CASE <name>", gloss_keys().join(", "));
    }
}

/// Host-hook / user command: harness.py --workspace <folder> --compacted [<session>] [<reason>].
pub fn compacted_cli() -> Result<(), String> {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let i = args.iter().position(|a| a == "--compacted").unwrap_or(0);
    let mut rest: Vec<String> = vec![];
    let mut j = i + 1;
    while j < args.len() {
        if ["--workspace", "--shell", "--host"].contains(&args[j].as_str()) {
            j += 2;
            continue;
        }
        if args[j].starts_with("--") {
            j += 1;
            continue;
        }
        rest.push(args[j].clone());
        j += 1;
    }
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() {
        println!("usage: harness.py --workspace <project folder> --compacted [--host <host session id>] [<session>] [<reason>] | {err}");
        return Ok(());
    }
    let host = arg_value("--host").filter(|h| !h.is_empty());
    let (names, reason);
    {
        let _lock = state_lock("compacted_cli")?;
        let mut reg = load_json(Path::new(&sessions_path()), json!({}));
        let all: Vec<String> = reg.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
        // Comment (decision): a host hook knows only its own chat's id; marking every session made the other chats in the project lose their anchors and reprint all the rules, so --host marks just the sessions that chat ran
        let (n, r): (Vec<String>, String) = if let Some(h) = &host {
            (all.iter().filter(|n| reg[n.as_str()].is_object() && reg[n.as_str()]["host_session_id"] == h.as_str()).cloned().collect(), rest.join(" ").trim().to_string())
        } else if !rest.is_empty() && reg.get(&rest[0]).is_some() {
            (vec![rest[0].clone()], rest[1..].join(" ").trim().to_string())
        } else if !rest.is_empty() {
            (all.clone(), rest.join(" ").trim().to_string())
        } else {
            (all.clone(), String::new())
        };
        let r = if r.is_empty() { "host compaction hook (--compacted) | High".to_string() } else { r };
        mark_compacted(&mut reg, &n, &r);
        if !n.is_empty() {
            let _ = save_json(Path::new(&sessions_path()), &reg);
        }
        names = n;
        reason = r;
    }
    // Comment (decision): PM-356 cause (2): the hook runs in the main folder while the chat's session lives in a worktree's registry, so it marked nothing and still said the next run would restore the rules; the other checkouts are searched for the host id too
    let mut elsewhere: Vec<String> = vec![];
    if let Some(h) = &host {
        // Comment (invariant): every checkout's state lock is the one state.lock in the shared folder, so holding it keeps a run in a worktree from saving its registry over this mark
        let _lock = state_lock("compacted_cli elsewhere")?;
        for (folder, state) in crate::engine::r3::messages::sibling_checkouts() {
            let path = Path::new(&state).join("sessions.json");
            let mut sreg = load_json(&path, json!({}));
            let hit: Vec<String> = sreg.as_object().map(|o| o.iter().filter(|(_, r)| r.is_object() && r["host_session_id"] == h.as_str()).map(|(k, _)| k.clone()).collect()).unwrap_or_default();
            if hit.is_empty() {
                continue;
            }
            mark_compacted(&mut sreg, &hit, &reason);
            if save_json(&path, &sreg).is_ok() {
                elsewhere.push(format!("{} in {folder}", hit.join(", ")));
            }
        }
    }
    if names.is_empty() && elsewhere.is_empty() {
        let none = match &host { Some(h) => format!("no session in this project's checkouts runs in host session {h}"), None => "no session matched".to_string() };
        println!("COMPACTED: nothing was marked: {none} ({reason}); no run restores the rules by itself, so the chat sends '@L1_REFRESH <how it noticed> | High' in its next script.");
    } else {
        let mut all = vec![];
        if !names.is_empty() {
            all.push(names.join(", "));
        }
        all.extend(elsewhere);
        println!("COMPACTED: marked {} ({reason}); the next run of each restores full L1 and reports the reason.", all.join("; "));
    }
    Ok(())
}

/// A compaction the host's hook did not record: the chat's own transcript (noted by the prompt hook) got a summary line since this session's last look, so the session is marked as the hook would mark it. Reads only the bytes added since that look.
// Comment (decision): 2026-12-29: the compactions before S-10883 and S-10925 left no mark in any checkout (the hook did not run, or failed where only the host's hidden stderr saw it), and the chat worked 11 scripts without its rules; the transcript is the chat's own record, so a missing hook no longer loses them
pub fn transcript_compaction() {
    let cs = cur_session();
    let host = crate::engine::r3::agentrun::host_session_id();
    if cs.is_empty() || host.is_empty() || g(&HARNESS_DIR).is_empty() {
        return;
    }
    let Some(path) = crate::engine::r3::said::noted_transcript(&host) else { return };
    let Ok(len) = std::fs::metadata(&path).map(|m| m.len()) else { return };
    let Ok(_lock) = state_lock("transcript_compaction") else { return };
    let mut reg = load_json(Path::new(&sessions_path()), json!({}));
    let Some(rec) = reg.get_mut(&cs).filter(|r| r.is_object() && r["host_session_id"] == host.as_str()) else { return };
    let pos = py_int(vget(rec, "transcript_pos"));
    // Comment (invariant): a first look, another transcript or a shorter file starts at the end, so a summary from before this session's rules print never counts
    let fresh = vtext(vget(rec, "transcript_seen")) != path || pos < 0 || pos as u64 > len;
    if !fresh && pos as u64 == len {
        return;
    }
    let found = !fresh && read_from(&path, pos as u64).is_some_and(|t| SUMMARY.is_match(&t));
    rec["transcript_seen"] = json!(path);
    rec["transcript_pos"] = json!(len);
    if found && !truthy(vget(rec, "compacted_reason")) {
        mark_compacted(&mut reg, &[cs], "the chat's transcript shows a compaction that the host hook did not record | High");
    }
    let _ = save_json(Path::new(&sessions_path()), &reg);
}

static SUMMARY: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r#""isCompactSummary"\s*:\s*true"#).unwrap());

/// transcript_compaction, at most once per session in a run.
fn transcript_compaction_once() {
    static DONE: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let cs = cur_session();
    if cs.is_empty() || DONE.lock().unwrap().contains(&cs) {
        return;
    }
    DONE.lock().unwrap().push(cs);
    transcript_compaction();
}

/// The text of a file from a byte position to its end, or None when it cannot be read.
fn read_from(path: &str, pos: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    f.seek(SeekFrom::Start(pos)).ok()?;
    let mut buf = vec![];
    f.read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// Marks sessions of a registry as compacted: their anchors go, so their next run prints the rules in full and says why.
fn mark_compacted(reg: &mut Value, names: &[String], reason: &str) {
    for nm in names {
        if let Some(o) = reg.get_mut(nm).and_then(Value::as_object_mut) {
            o.remove("l1_anchor");
            o.remove("l1_token");
            o.remove("turn_seen");
            o.insert("l1_compact_turns".into(), json!(0));
            o.insert("compacted_reason".into(), json!(reason));
            o.insert("compacted_at".into(), json!(now()));
            o.insert("context_from".into(), json!(now()));
            o.insert("compacted_by_hook".into(), json!(true));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glossary_bits() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(gloss_keys().first().map(|s| s.as_str()), Some("CHECKPOINT"));
        push_capture();
        print_tag("revisit");
        print_tag("nope");
        let out = pop_capture();
        assert!(out.contains("=== TAG revisit ===\n  [REVISIT]: the file or definitions were read before"));
        assert!(out.contains("no stored explanation for that tag; tags: CHECKPOINT, INSTALL STALE, INSTALL STALE (held), OTHER SESSIONS, TRUST NOT CARRIED OVER, TRUSTED BY THE USER, [REVISIT]"));
        std::env::set_var("LLM_HARNESS_COMPACT_MAX_TURNS", "1");
        let a = std::panic::catch_unwind(compact_max_turns);
        std::env::remove_var("LLM_HARNESS_COMPACT_MAX_TURNS");
        let _ = a;
    }

    #[test]
    fn a_long_line_a_cut_kept_from_the_chat_prints_in_full_again() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        *_GLOSSARY_RUN.lock().unwrap() = None;
        let (kept, shown) = ("A long message printed in full in this run\nand then cut to @MORE before the chat saw it", "Another message, which reached the chat whole, every word of it");
        assert!(line_due("message PM-1", kept) && line_due("message PM-2", shown));
        assert!(!line_due("message PM-1", kept), "a run prints a line in full once");
        lines_cut(&format!("results\n  [PM-1] from lead:x: {kept}\n"));
        assert!(line_due("message PM-1", kept), "a line a cut kept back prints in full again");
        assert!(!line_due("message PM-2", shown), "a line that went out stays shown");
        let cut = settle_cut_lines();
        assert!(kept_back("PM-1", &cut) && !kept_back("PM-2", &cut) && !kept_back("PM-1", &[]));
        let mut rec = json!({"glossary": {"keys": ["LINE message PM-1#abc", "OTHER"]}});
        assert!(drop_saved_keys(&mut rec, &["LINE message PM-1#abc".to_string()]));
        assert_eq!(rec["glossary"]["keys"], json!(["OTHER"]));
        assert!(!drop_saved_keys(&mut json!({}), &["x".to_string()]));
        assert!(cut_off("short one", "a short one here") && !cut_off("short one", "nothing"));
        *_GLOSSARY_RUN.lock().unwrap() = None;
    }
}
