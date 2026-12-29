// /llm_harness/rust/crates/harness-core/src/engine/r4/signals.rs
//! harness.py L20255-20683: open debug ledgers, why a rule is briefed, the advisory rule catalog, and the signal table: every condition the harness decides, grouped in sections, each with its _sig_ check, and the LISTEN and WOKE footer lines.

use super::stubs::*;
use crate::engine::common::now;
use crate::engine::r1::{account_problem, active_campaigns, decode_bytes, foot_memo, git_blockers, git_policy, gv, links_due, load_json, parked_rows, read_bytes, run_git, truthy, unpushed_age, upstream_status, AccountProblem, FootText, ACTIVE_S, FAIL_KINDS, HARNESS_DIR, MODE, RULES_PATH, RUN_FAILED, WORKSPACE_NOTES_DIR};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::LazyLock;

fn join(a: &str, b: &str) -> String {
    Path::new(a).join(b).to_string_lossy().to_string()
}

fn cur() -> Option<String> {
    CURRENT_SESSION.lock().unwrap().clone().filter(|s| !s.is_empty())
}

fn on(v: &Value, k: &str) -> bool {
    v.get(k).map_or(false, truthy)
}

fn when(c: bool, text: &str) -> String {
    if c { text.to_string() } else { String::new() }
}

fn pct_s(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), String::from)
}

fn session_rec() -> Value {
    cur().and_then(|c| load_json(&sessions_path(), json!({})).get(&c).cloned()).filter(truthy).unwrap_or(json!({}))
}

/// Debug ledgers (docs/debug/bug_*.txt) not yet marked RESOLVED.
pub fn open_ledgers() -> Vec<String> {
    let dir = Path::new("docs").join("debug");
    let mut names: Vec<String> = std::fs::read_dir(&dir).map(|rd| rd.filter_map(Result::ok).map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.len() >= 8 && n.starts_with("bug_") && n.ends_with(".txt")).collect()).unwrap_or_default();
    names.sort();
    let mut out = Vec::new();
    for n in names {
        let p = dir.join(&n).to_string_lossy().to_string();
        if let Ok(raw) = read_bytes(&p) {
            if !decode_bytes(&raw).0.contains("RESOLVED") {
                out.push(p.replace('\\', "/"));
            }
        }
    }
    out
}

/// Why a rule with a brief is printed in full this run ('' while the brief is enough); the harness decides, never the AI.
pub fn brief_reason(conds: &[&str]) -> String {
    LAYER_SIGNALS.iter().filter(|(c, _)| conds.contains(c)).map(|(c, _)| layer_signal_reason(c)).find(|w| !w.is_empty()).unwrap_or_default()
}

static CATALOG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^- \*\*L1 Expandable\W*\[([^\]]+)\]`?\s*\(([^)]*)\)[`:*\s]*(.*)$").unwrap());

/// The advisory rules a chat may expand or discard, from the L1 Expandable lines of workflow_commands.txt: {id: (signals, text)}, in first-seen order.
pub fn rule_catalog(rules_text: Option<&str>) -> Vec<(String, (Vec<String>, String))> {
    let owned;
    let text = match rules_text {
        Some(t) => t,
        None => match std::fs::read_to_string(&*RULES_PATH) {
            Ok(t) => {
                owned = t.replace("\r\n", "\n").replace('\r', "\n");
                &owned
            }
            Err(_) => return Vec::new(),
        },
    };
    let mut out: Vec<(String, (Vec<String>, String))> = Vec::new();
    for m in CATALOG_RE.captures_iter(text) {
        let id = m[1].trim().to_string();
        let sigs: Vec<String> = m[2].split(',').map(str::trim).filter(|c| !c.is_empty()).map(str::to_lowercase).collect();
        let body = m[3].trim().trim_matches('`').trim().to_string();
        match out.iter_mut().find(|e| e.0 == id) {
            Some(e) => e.1 = (sigs, body),
            None => out.push((id, (sigs, body))),
        }
    }
    out
}

pub const CONTEXT_FORMAT: &str = "terminal-only-context/2";

// Comment (decision): owner 2026-12-09 (README "Layered rules"): standing rules, cases, advisory rules, knowledge and skills are one mechanism, the layered rule: layers (text, retain) and exits (a registered signal the code detects, or words the AI reports; next, back, first, discard or a named layer); the code makes every move and the AI only reports. These are the signals the harness itself detects; an imported rule may wait only for these or for tag:<official tag>
// Comment (decision): owner 2026-12-12: every condition the harness decides is one signal in this table, read the same way by standing rule briefs, advisory rules, layered skills, notes and footer lines; brief_reason and rule_signal each held some of them before
// Comment (decision): owner 2026-12-12: the list grows long and the names are short, so each signal sits in a group (signal_section, a header in this table), its check is named _sig_<name>, and the footer lines it drives are @footer_rule("<TAG>", ...) with _foot_ functions: grep a footer tag or a signal name to land on its code; python3 tests/signal_map.py prints the whole map, with lines, from the code itself
pub type SignalCheck = fn() -> String;

/// The table Python fills at import through signal_section and @signal; _SIG_SECTION is its `section` field.
#[derive(Default)]
pub struct SignalTable {
    pub signals: Vec<(&'static str, &'static str)>,
    pub checks: HashMap<&'static str, SignalCheck>,
    pub group: HashMap<&'static str, Option<&'static str>>,
    pub sections: Vec<(&'static str, &'static str)>,
    section: Option<&'static str>,
}

/// Start a group of signals in the table below: the signals registered after it belong to it, until the next section.
pub fn signal_section(t: &mut SignalTable, group: &'static str, about: &'static str) {
    if !t.sections.iter().any(|s| s.0 == group) {
        t.sections.push((group, about));
    }
    t.section = Some(group);
}

/// Register one signal the harness decides: its name (used by rules, notes and footer lines), what it means, its group (the section above it) and its check, _sig_<name>, which says why it holds now ('' while it does not).
pub fn signal(t: &mut SignalTable, name: &'static str, desc: &'static str, check: SignalCheck) {
    match t.signals.iter_mut().find(|s| s.0 == name) {
        Some(s) => s.1 = desc,
        None => t.signals.push((name, desc)),
    }
    t.checks.insert(name, check);
    t.group.insert(name, t.section);
}

pub fn _sig_failed() -> String {
    when(RUN_FAILED.load(Ordering::SeqCst), "this run had a failure")
}

pub fn _sig_failed_code() -> String {
    when(FAIL_KINDS.lock().unwrap().contains("code"), "this run: a command failed or a change's check rolled it back")
}

pub fn _sig_failed_git() -> String {
    when(FAIL_KINDS.lock().unwrap().contains("git"), "this run: a git step failed or was refused")
}

pub fn _sig_failed_scope() -> String {
    when(FAIL_KINDS.lock().unwrap().contains("scope"), "this run: a change or scope was refused for where it writes")
}

pub fn _sig_ledger() -> String {
    let n = open_ledgers().len();
    if n > 0 { format!("{} open debug ledger{}", n, if n == 1 { "" } else { "s" }) } else { String::new() }
}

pub fn _sig_sessions() -> String {
    let reg = load_json(&sessions_path(), json!({}));
    let o = reg.as_object().cloned().unwrap_or_default();
    when(o.len() > 1 || o.values().any(|r| on(r, "waiting") || on(r, "inherited") || on(r, "delegated") || on(r, "brake")), "multiple sessions or active handoff/wait state")
}

pub fn _sig_has_session() -> String {
    foot_session().filter(|s| foot_reg().get(s).is_some()).map_or(String::new(), |s| format!("this chat has session {}", s))
}

pub fn _sig_waits_for_message() -> String {
    when(on(&foot_mine(), "waiting_msg"), "this session waits for a message")
}

fn as_float(v: Option<&Value>) -> f64 {
    match v.filter(|x| truthy(x)) {
        Some(Value::String(s)) => s.trim().parse().unwrap_or_else(|_| panic!("ValueError: could not convert string to float: '{}'", s)),
        Some(x) => x.as_f64().unwrap_or(0.0),
        None => 0.0,
    }
}

pub fn _sig_not_listening() -> String {
    let (reg, cur) = (foot_reg(), foot_session().filter(|c| !c.is_empty()));
    let Some(cur) = cur.filter(|c| agent_mode() && reg.get(c).is_some()) else { return String::new() };
    let mine = reg.get(&cur).filter(|m| truthy(m)).cloned().unwrap_or(json!({}));
    let t = now();
    let active_others = reg.as_object().map_or(0, |o| o.iter().filter(|(n, r)| **n != cur && r.is_object() && !on(r, "unclaimed") && (t - as_float(r.get("last_active"))) < ACTIVE_S as f64).count());
    let has_waits = on(&mine, "waiting_msg") || on(&mine, "waiting") || on(&mine, "delegated");
    if !(active_others > 0 || has_waits) || inbox_listening(&cur) {
        return String::new();
    }
    if active_others > 0 { format!("{} active sibling session(s)", active_others) } else { "open waits on this session".to_string() }
}

pub fn _foot_listen(why: &str) -> FootText {
    let w = foot_mine().get("waiting_msg").filter(|w| truthy(w)).cloned().unwrap_or(json!({}));
    let soft = on(&w, "soft");
    if !(soft || gloss_due("LISTEN")) {
        return FootText::One(String::new());
    }
    FootText::One(format!("LISTEN: no '@WAIT_MSG inbox' runs for this chat ({}), so once your turn ends no message can wake you{}: before you end the turn, send a script holding only '@WAIT_MSG inbox' as a background command (Claude Code: run_in_background; Antigravity: leave it running in the background and end the turn); it ends, and so wakes you, when a message comes", why, if soft { ", not even the reply you expect" } else { "" }))
}

pub fn _sig_listener_woke() -> String {
    if crate::engine::r2::advisors::INBOX_WAITED.load(std::sync::atomic::Ordering::SeqCst) {
        return String::new();
    }
    let cur = foot_session().filter(|c| !c.is_empty());
    when(cur.map_or(false, |c| Path::new(&inbox_woke_path(&c)).is_file() || !crate::engine::r2::team::team_answers(&c).is_empty()), "its listener ended, or the user answered its team proposal")
}

pub fn _foot_woke(_why: &str) -> FootText {
    let me = foot_session().unwrap_or_default();
    let text = inbox_woke_take(&me);
    let mut parts = crate::engine::r2::team::team_answers_take(&me).into_iter().map(|a| format!("TEAM: {a}")).collect::<Vec<_>>();
    if !text.is_empty() {
        parts.push(format!("WOKE: your background '@WAIT_MSG inbox' ended at {}; start it again before your turn ends", text));
    }
    FootText::One(parts.join(" | "))
}

pub fn _sig_waits_on_files() -> String {
    when(on(&foot_mine(), "waiting"), "this session waits on another chat's files")
}

pub fn _sig_reply_owed() -> String {
    let (reg, cur) = (foot_reg(), foot_session());
    let Some(cur) = cur.filter(|c| reg.get(c).is_some()) else { return String::new() };
    when(unanswered_reply_waits(&reg).iter().any(|(_, to, _)| *to == cur), "another chat waits for this one's reply")
}

pub fn _sig_deadlock() -> String {
    let (reg, cur) = (foot_reg(), foot_session());
    let Some(cur) = cur.filter(|c| reg.get(c).is_some()) else { return String::new() };
    when(find_deadlocks(&reg).iter().any(|(names, _)| names.contains(&cur)), "chats wait on each other in a circle")
}

pub fn _sig_clash_unsettled() -> String {
    let n = foot_memo("clashes", unsettled_clashes).len();
    if n > 0 { format!("{} unsettled clash(es)", n) } else { String::new() }
}

pub fn _sig_work_inherited() -> String {
    when(on(&foot_mine(), "inherited"), "this chat holds inherited work")
}

pub fn _sig_work_delegated() -> String {
    when(on(&foot_mine(), "delegated"), "this chat handed work to other chats")
}

pub fn _sig_is_advisor() -> String {
    let g = foot_advisor().filter(|g| !g.is_empty());
    when(g.is_some() && g == foot_session(), "this chat is the project's advisor")
}

pub fn _sig_has_advisor() -> String {
    let Some(g) = foot_advisor().filter(|g| !g.is_empty()) else { return String::new() };
    if Some(&g) == foot_session().as_ref() {
        return String::new();
    }
    let reg = foot_reg();
    let terr = advisor_territory(reg.get(&g).unwrap_or(&Value::Null));
    format!("{} is the {}", g, if terr.is_empty() { "project's advisor".to_string() } else { format!("advisor of {}", terr.join(", ")) })
}

pub fn _sig_contracts_bind() -> String {
    let n = foot_contracts().len();
    if n > 0 { format!("{} contract(s) cover this chat's files", n) } else { String::new() }
}

pub fn _sig_split_from() -> String {
    let mine = foot_mine();
    let Some(p) = mine.get("created_by").filter(|p| truthy(p)) else { return String::new() };
    let ps = pct_s(p);
    if p.as_str().map(String::from) != foot_session() && p.as_str().map_or(false, |k| foot_reg().get(k).map_or(false, Value::is_object)) {
        format!("{} split this session off", ps)
    } else {
        String::new()
    }
}

pub fn _sig_work_lent() -> String {
    when(on(&foot_mine(), "lent"), "this session's work is lent")
}

pub fn _sig_work_borrowed() -> String {
    when(on(&foot_mine(), "borrowed"), "this chat borrows another session's work")
}

pub fn _sig_braked() -> String {
    when(on(&foot_mine(), "brake"), "this chat's work is braked")
}

pub fn _sig_recent_milestones() -> String {
    when(!recent_milestones(&foot_mine()).is_empty(), "milestones recorded this week")
}

pub fn _sig_other_sessions() -> String {
    let (reg, cur) = (foot_reg(), foot_session());
    let n = reg.as_object().map_or(0, |o| o.keys().filter(|k| Some(*k) != cur.as_ref()).count());
    if n > 0 { format!("{} other session{}", n, if n == 1 { "" } else { "s" }) } else { String::new() }
}

pub fn _sig_dirty() -> String {
    if gv(&MODE) != "git" {
        return String::new();
    }
    if !git_blockers().is_empty() {
        return "in-progress git operation".into();
    }
    let (_, st_out, _) = run_git(&["status", "--porcelain", "-uall"]);
    // Comment (decision): the token counts change on every paste, so a modified tokens.json alone does not keep the rules expanded; -uall lists an untracked .llm_harness folder file by file, otherwise it shows as one folder line and a lone tokens.json inside it would keep the rules expanded for good
    let tokens = format!("{}/tokens.json", gv(&WORKSPACE_NOTES_DIR));
    if st_out.lines().any(|l| !l.trim().is_empty() && !l.chars().skip(3).collect::<String>().trim().trim_matches('"').ends_with(&tokens)) {
        return "uncommitted changes in workspace".into();
    }
    let (_, br, _) = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]);
    if git_policy().get("protected").and_then(Value::as_array).map_or(false, |p| p.contains(&json!(br))) {
        return format!("on protected branch {}", br);
    }
    let (rc_up, ahead_out, _) = run_git(&["rev-list", "--count", "@{u}..HEAD"]);
    let ahead = ahead_out.trim();
    if rc_up == 0 && (if ahead.is_empty() { 0 } else { ahead.parse::<i64>().unwrap_or_else(|_| panic!("ValueError: invalid literal for int(): '{}'", ahead)) }) > 0 {
        return "unpushed commits on branch".into();
    }
    String::new()
}

pub fn _sig_no_git() -> String {
    when(gv(&MODE) != "git", "this project does not use git")
}

pub fn _sig_git_policy() -> String {
    when(gv(&MODE) == "git" && Path::new(&join(&gv(&WORKSPACE_NOTES_DIR), "git.json")).is_file() && truthy(&git_policy()), "this project has a git policy")
}

pub fn _sig_git_account() -> String {
    match account_problem() {
        Some(AccountProblem::Gone { pinned, .. }) => format!("pinned account {} is not signed in", pinned),
        Some(AccountProblem::Signin { host }) => format!("the fetch could not sign in to {}", host),
        None => String::new(),
    }
}

pub fn _sig_unpushed_old() -> String {
    foot_memo("unpushed", unpushed_age).map_or(String::new(), |u| format!("{} unpushed commit(s), the oldest {} old", u.0, u.2))
}

pub fn _sig_upstream_ahead() -> String {
    foot_memo("upstream", upstream_status).filter(truthy).map_or(String::new(), |st| format!("{} has {} new commit(s)", pct_s(&st["up"]), st["behind"].as_i64().unwrap_or(0)))
}


/// True once a pull lies behind the chat: not in this run, and before the user's current prompt began where the host counts prompts, so the chat had the rest of that prompt to read what came in and tell the user.
fn pull_is_behind(pulled_at: f64, this_run: bool, prompt_began: Option<f64>) -> bool {
    pulled_at > 0.0 && !this_run && prompt_began.map_or(true, |b| b > pulled_at)
}

pub fn _sig_caught_up() -> String {
    let this_run = crate::engine::r1::footer_git::pulled_now();
    if this_run && FAIL_KINDS.lock().unwrap().contains("git") {
        // Comment (decision): a pull that was refused or failed brought nothing in, so the procedure behind "I'm back" is not done
        crate::engine::r1::footer_git::note_pull(None);
        return String::new();
    }
    let at = session_rec().get("pulled_at").and_then(Value::as_f64).unwrap_or(0.0);
    let began = if crate::engine::r3::agent_mode() {
        let hid = crate::engine::r3::host_session_id();
        Some(load_json(&crate::engine::r3::agent_turn_path(), json!({}))["hosts"][hid.as_str()]["turn_at"].as_f64().unwrap_or(0.0)).filter(|_| !hid.is_empty())
    } else {
        None
    };
    if !pull_is_behind(at, this_run, began) || !_sig_upstream_ahead().is_empty() {
        return String::new();
    }
    "the pull was done in an earlier prompt and nothing more waits upstream".into()
}

pub fn _sig_solo_others() -> String {
    let n = foot_memo("solo-others", solo_foreign_commits).len();
    if n > 0 { format!("{} commit(s) made elsewhere at the same time", n) } else { String::new() }
}

pub fn _sig_work_mode_unset() -> String {
    // Comment (decision): owner 2026-12-14: every project, existing or new, must have solo or collaboration chosen, always by the user
    when(gv(&MODE) == "git" && !gv(&HARNESS_DIR).is_empty() && solo_state().get("on").is_none(), "no work mode chosen")
}

pub fn _sig_parked_work() -> String {
    let n = foot_memo("parked", parked_rows).len();
    if n > 0 { format!("{} parked branch(es)", n) } else { String::new() }
}

pub fn _sig_install_stale() -> String {
    when(install_stale(), "this workspace's harness.py differs from the installed one")
}

pub fn _sig_claude_code() -> String {
    if agent_mode() {
        return when(host_name() == "claude-code", "this chat runs in Claude Code");
    }
    let rec = session_rec();
    if valid_link(rec.get("link").and_then(Value::as_str)) {
        return String::new();
    }
    when(rec.get("host") == Some(&json!("claude-code")), "this chat runs in Claude Code")
}

// Comment (decision): @ASK_USER was reachable only through the [L1-Commands] list, which showed it while the switch was on; that list is gone, so the switch expands the rule that names it
pub fn _sig_auto() -> String {
    when(auto_on(), "the user switched the AUTO line on")
}

pub fn _sig_codex_hooks_off() -> String {
    let hid = codex_hooks_off();
    if hid.is_empty() { String::new() } else { format!("Codex session {} reached no hook", hid) }
}

pub fn _sig_idle_loop() -> String {
    let n = if cur().is_some() { session_rec().get("idle_runs").and_then(Value::as_i64).unwrap_or(0) } else { 0 };
    if n >= LOOP_AT { format!("{} footer-only scripts in a row", n) } else { String::new() }
}

fn trusted_now() -> Option<Value> {
    Some(trust_for(cur().as_deref().unwrap_or(""))).filter(truthy)
}

pub fn _sig_trusted() -> String {
    when(trusted_now().is_some(), "the user trusts this chat")
}

pub fn _sig_checkpoint() -> String {
    match trusted_now() {
        Some(t) if on(&t, "checkpoint") => format!("its work goes to branch {}", pct_s(&t["checkpoint"]["branch"])),
        _ => String::new(),
    }
}

pub fn trust_record() -> Value {
    let all = load_json(&trust_path(), json!({}));
    all.get(&trust_key()).filter(|r| truthy(r)).cloned().unwrap_or(json!({}))
}

pub fn _sig_trust_elsewhere() -> String {
    // Comment (decision): a rewind, /clear or new chat gets a new host session id and trust never follows it by itself (trust is the user's switch, given at their terminal to one chat), so the chat is told why it is untrusted and hands the user the command to move trust, never moves it
    if trusted_now().is_some() {
        return String::new();
    }
    let (hid, raw) = (host_session_id(), trust_record());
    let Some(me) = cur() else { return String::new() };
    let other_host = raw.get("host_session_id").map_or(false, |h| !h.is_null() && *h != json!(hid));
    if !(!hid.is_empty() && raw.get("session") == Some(&json!(me)) && other_host) {
        return String::new();
    }
    if raw.get("until").map_or(false, |u| !u.is_null()) && as_float(raw.get("until")) <= now() {
        return String::new();
    }
    format!("session {} was trusted in an earlier chat", me)
}

pub fn _sig_untrusted() -> String {
    let me = cur();
    if trusted_now().is_some() || !(agent_mode() && me.is_some()) || trust_record().get("session") == me.as_ref().map(|m| json!(m)).as_ref() {
        return String::new();
    }
    "this chat is not trusted".into()
}

/// True when the user is Terminal-Only's owner: the installed harness comes from a source checkout on this machine (LLM_HARNESS_SOURCE, or the source_dir.txt the launcher writes), a folder holding harness.py and git. Machine state only, so no project's files can claim it.
pub fn harness_owner() -> bool {
    let src = install_source();
    !src.is_empty() && crate::engine::r4b::install::is_harness_folder(&src) && Path::new(&join(&src, ".git")).exists()
}

pub fn _sig_owner() -> String {
    // Comment (decision): owner 2026-12-15: the owner asked each chat, in every project, for its story and the harness friction it hit, and to work trusted, every time by hand; a chat on the owner's machine now does both unasked
    if agent_mode() && cur().is_some() && harness_owner() { format!("this machine's harness is installed from {}", install_source()) } else { String::new() }
}

pub fn _sig_goal_set() -> String {
    when(on(&foot_state(), "goal"), "a goal is pinned")
}

pub fn _sig_goal_missing() -> String {
    when(!on(&foot_state(), "goal"), "no goal is pinned")
}

pub fn _sig_link_due() -> String {
    let n = links_due().len();
    if n > 0 { format!("{} link{} need{} review or a change", n, if n == 1 { "" } else { "s" }, if n == 1 { "s" } else { "" }) } else { String::new() }
}

pub fn _sig_campaign_running() -> String {
    let n = active_campaigns().len();
    if n > 0 { format!("{} campaign(s) running", n) } else { String::new() }
}

pub fn _sig_knowledge_unseen() -> String {
    let st = foot_memo("kb", kb_hint_state);
    when(truthy(&st) && (!on(&st, "prev") || st["prev"].get("active") != st.get("active")), "the project's technologies on file are new to this chat")
}

pub fn _sig_knowledge_new() -> String {
    let st = foot_memo("kb", kb_hint_state);
    let n = if truthy(&st) { st["new"].as_array().map(Vec::len).or_else(|| st["new"].as_object().map(|o| o.len())).unwrap_or(0) } else { 0 };
    if n > 0 { format!("{} new knowledge entr{}", n, if n == 1 { "y" } else { "ies" }) } else { String::new() }
}

static TABLE: LazyLock<SignalTable> = LazyLock::new(|| {
    let t = &mut SignalTable::default();
    // ---- run: what happened in this run (reset each run) ----
    signal_section(t, "run", "what happened in this run (reset each run)");
    signal(t, "failed", "this run had any failure", _sig_failed);
    signal(t, "failed-code", "a command failed or a change's check rolled it back", _sig_failed_code);
    signal(t, "failed-git", "a git step failed or was refused", _sig_failed_git);
    signal(t, "failed-scope", "a change or scope was refused for where it writes", _sig_failed_scope);
    // ---- debug: open debugging work ----
    signal_section(t, "debug", "open debugging work");
    signal(t, "ledger", "a debug ledger is not yet marked RESOLVED", _sig_ledger);
    // ---- sessions: this chat's session and its ties to other chats (sessions.json) ----
    signal_section(t, "sessions", "this chat's session and its ties to other chats (sessions.json)");
    signal(t, "sessions", "several sessions, or a handoff, wait, delegation or brake", _sig_sessions);
    signal(t, "has-session", "this chat has a harness session", _sig_has_session);
    signal(t, "waits-for-message", "this session waits for a message (@WAIT_MSG), broken only by typing BREAK at the terminal", _sig_waits_for_message);
    signal(t, "not-listening", "an auto-shell chat in a project with active sibling sessions or open waits runs no background @WAIT_MSG inbox, so no message can wake it once its turn ends", _sig_not_listening);
    signal(t, "listener-woke", "this chat's background @WAIT_MSG inbox ended since its last run; the host shows only that it completed", _sig_listener_woke);
    signal(t, "waits-on-files", "this session waits for files or a scope another chat holds", _sig_waits_on_files);
    signal(t, "reply-owed", "another chat is blocked until this one replies to its message", _sig_reply_owed);
    signal(t, "deadlock", "this chat is in a circle of chats waiting on each other", _sig_deadlock);
    signal(t, "clash-unsettled", "blocked work or a deadlock outlasted several relayed scripts in the chat flow without being settled", _sig_clash_unsettled);
    signal(t, "work-inherited", "files and tasks were handed to this chat to finish and return", _sig_work_inherited);
    signal(t, "work-delegated", "this chat handed files to other chats, which return them", _sig_work_delegated);
    signal(t, "is-advisor", "this chat is the project's advisor", _sig_is_advisor);
    signal(t, "has-advisor", "another chat is the advisor of this chat's work", _sig_has_advisor);
    signal(t, "contracts-bind", "an advisor's contract covers this chat's files", _sig_contracts_bind);
    signal(t, "split-from", "a live session split this one off", _sig_split_from);
    signal(t, "work-lent", "another chat holds this session's work", _sig_work_lent);
    signal(t, "work-borrowed", "this chat holds another session's work", _sig_work_borrowed);
    signal(t, "braked", "another chat or the user braked this chat's work", _sig_braked);
    signal(t, "recent-milestones", "chats that held this session's work recorded milestones in the past week", _sig_recent_milestones);
    signal(t, "other-sessions", "other sessions are registered in this project", _sig_other_sessions);
    // ---- git: the project's repository and its policy ----
    signal_section(t, "git", "the project's repository and its policy");
    signal(t, "dirty", "uncommitted changes, unpushed commits, a git operation in progress or a protected branch", _sig_dirty);
    signal(t, "no-git", "this project does not use git", _sig_no_git);
    signal(t, "git-policy", "this project has a git policy (protected branches, branch names)", _sig_git_policy);
    signal(t, "git-account", "the pinned git account is no longer signed in, or the fetch could not sign in without a pin", _sig_git_account);
    signal(t, "unpushed-old", "this checkout has commits its upstream lacks, the oldest more than a day old", _sig_unpushed_old);
    signal(t, "upstream-ahead", "the upstream has commits this checkout lacks (as of the last fetch)", _sig_upstream_ahead);
    signal(t, "caught-up", "this chat's last pull ended in an earlier prompt than this one, and the upstream has nothing more", _sig_caught_up);
    signal(t, "solo-others", "solo mode is on and the upstream got commits made elsewhere while this machine held unpushed work, not shown yet", _sig_solo_others);
    signal(t, "work-mode-unset", "a git project with no solo or collaboration choice made on this machine", _sig_work_mode_unset);
    signal(t, "parked-work", "a remote branch holds commits no branch in this checkout has (likely work pushed from another machine)", _sig_parked_work);
    // ---- install: the installed harness against this workspace's copy ----
    signal_section(t, "install", "the installed harness against this workspace's copy");
    signal(t, "install-stale", "this workspace's harness.py differs from the installed one", _sig_install_stale);
    // ---- chat: the host this chat runs in, the user's switches and how the chat behaves ----
    signal_section(t, "chat", "the host this chat runs in, the user's switches and how the chat behaves");
    signal(t, "claude-code", "this chat runs in Claude Code", _sig_claude_code);
    signal(t, "auto", "the user switched the AUTO line on", _sig_auto);
    signal(t, "codex-hooks-off", "this Codex chat's hooks have not run yet (not approved in /hooks), so nothing guards it", _sig_codex_hooks_off);
    signal(t, "idle-loop", "this chat's last scripts in a row did nothing but print the footer", _sig_idle_loop);
    // ---- trust: whether the user lets this chat apply its own work (trust.json) ----
    signal_section(t, "trust", "whether the user lets this chat apply its own work (trust.json)");
    signal(t, "trusted", "the user trusts this chat to apply its own edits and commits", _sig_trusted);
    signal(t, "checkpoint", "this chat's trusted work goes to a checkpoint branch", _sig_checkpoint);
    signal(t, "trust-elsewhere", "the user trusted this session in an earlier host chat, and trust did not follow to this one", _sig_trust_elsewhere);
    signal(t, "untrusted", "an auto-shell chat the user has not trusted (and whose session's trust is not held by an earlier chat)", _sig_untrusted);
    signal(t, "owner", "the user is Terminal-Only's owner: the installed harness comes from their own source checkout", _sig_owner);
    // ---- project: the project's goal and its links to other repositories ----
    signal_section(t, "project", "the project's goal and its links to other repositories");
    signal(t, "goal-set", "the user pinned a long-term goal for this project", _sig_goal_set);
    signal(t, "goal-missing", "no long-term goal is pinned for this project yet", _sig_goal_missing);
    signal(t, "link-due", "a link to another repository that this chat's scope uses needs review or a change", _sig_link_due);
    signal(t, "campaign-running", "a verdict campaign is active in this project", _sig_campaign_running);
    // ---- knowledge: the shared knowledge library and what this chat has seen of it ----
    signal_section(t, "knowledge", "the shared knowledge library and what this chat has seen of it");
    signal(t, "knowledge-unseen", "this chat has not been told which of the library's technologies this project uses, or that list changed", _sig_knowledge_unseen);
    signal(t, "knowledge-new", "entries were added to the library, for this project's technologies, since this chat last looked", _sig_knowledge_new);
    // ---- end of the signal table ----
    std::mem::take(t)
});

/// LAYER_SIGNALS: signal name -> what it means, in table order.
pub static LAYER_SIGNALS: LazyLock<Vec<(&'static str, &'static str)>> = LazyLock::new(|| TABLE.signals.clone());
/// SIGNAL_CHECKS: signal name -> its _sig_ check.
pub static SIGNAL_CHECKS: LazyLock<HashMap<&'static str, SignalCheck>> = LazyLock::new(|| TABLE.checks.clone());
/// SIGNAL_GROUP: signal name -> its section.
pub static SIGNAL_GROUP: LazyLock<HashMap<&'static str, Option<&'static str>>> = LazyLock::new(|| TABLE.group.clone());
/// SIGNAL_SECTIONS: section -> what it covers, in table order.
pub static SIGNAL_SECTIONS: LazyLock<Vec<(&'static str, &'static str)>> = LazyLock::new(|| TABLE.sections.clone());

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn a_pull_counts_from_the_next_prompt_on() {
        assert!(!pull_is_behind(0.0, false, Some(50.0)), "never pulled");
        assert!(!pull_is_behind(40.0, true, None), "the run that pulls");
        assert!(!pull_is_behind(40.0, false, Some(30.0)), "a later run of the prompt that pulled: the rest of the procedure is still open");
        assert!(pull_is_behind(40.0, false, Some(50.0)), "the user's next prompt");
        assert!(pull_is_behind(40.0, false, None), "a manual chat: its next script is its next prompt");
    }

    #[test]
    fn signal_table_and_catalog_match_python() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let rules = std::fs::read_to_string(format!("{}/workflow_commands.txt", root)).unwrap_or_default().replace("\r\n", "\n");
        let sample = format!("{}\n- **L1 Expandable [R-x]` (Sessions, , Dirty)`: `do x`\n- **L1 Expandable [R-x] (a) again\n", rules);
        std::fs::write(std::env::temp_dir().join("r4_catalog.txt"), &sample).unwrap();
        let py = format!("import sys, json, tempfile, os; sys.path.insert(0, {:?} + '/archive'); import harness as h\nt = open(os.path.join(tempfile.gettempdir(), 'r4_catalog.txt'), encoding='utf-8').read()\nprint(json.dumps([list(h.LAYER_SIGNALS.items()), list(h.SIGNAL_GROUP.items()), list(h.SIGNAL_SECTIONS.items()), [[k, list(v)] for k, v in h.rule_catalog(t).items()], h.CONTEXT_FORMAT]))", root);
        let Ok(out) = Command::new("python3").arg("-c").arg(&py).output() else { return };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        // Comment (constraint): harness.py is frozen, so signals added since are compared without it
        let ours: Vec<_> = LAYER_SIGNALS.iter().filter(|(n, _)| *n != "caught-up").cloned().collect();
        assert_eq!(json!(ours), want[0], "LAYER_SIGNALS");
        let groups: Vec<Value> = ours.iter().map(|(n, _)| json!([n, SIGNAL_GROUP[n]])).collect();
        assert_eq!(json!(groups), want[1], "SIGNAL_GROUP");
        assert_eq!(json!(*SIGNAL_SECTIONS), want[2], "SIGNAL_SECTIONS");
        let cat: Vec<Value> = rule_catalog(Some(&sample)).into_iter().map(|(k, (s, b))| json!([k, [s, b]])).collect();
        assert_eq!(json!(cat), want[3], "rule_catalog");
        assert_eq!(json!(CONTEXT_FORMAT), want[4]);
        assert!(SIGNAL_CHECKS.len() == LAYER_SIGNALS.len());
    }
}
