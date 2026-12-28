// /llm_harness/rust/crates/harness-core/src/engine/r4/footer_body.rs
//! harness.py L21718-21928: the footer body every run ends with: the next script number, the goal and notes, the standing rules for this mode and role (compact L1, briefs, proof codes) and the library lines.

use super::host::{agent_quiet, footer_repeat, rules_seen, rules_seen_peek};
use super::layer_print::{layered_skill_rules, script_gap_note, SESSION_GAP};
use super::layered::py_str;
use super::rule_ops::{core_positions_save, core_positions_shown, expanded_rules, layer_brief_reason};
use super::signals::brief_reason;
use super::stubs::*;
use crate::engine::r1::{active_campaigns, ctx, footer_rules_print, gv, load_json, truthy, user_runs_line, CURRENT_PART, MODE, RULES_PATH, SELF_DIR};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;

// Comment: the patterns of harness.py L21778-21779 (re.findall over workflow_commands.txt)
pub(crate) const RULE_LINE_RE: &str = r"(?m)^- \*\*L1 Rule\W*(\[[^\]]+\])`?\s*(?:\(([\w-]+)\))?[`:*\s]*(.*)$";
pub(crate) const BRIEF_LINE_RE: &str = r"(?m)^- \*\*L1 Brief\W*(\[[^\]]+\])`?\s*\(([^)]*)\)[`:*\s]*(.*)$";

/// A brief: its trigger conditions (lower case) and its short text.
pub type Brief = (Vec<String>, String);

/// The rule lines (tag, condition, body) and the briefs {tag: (conditions, text)} of workflow_commands.txt, in file order (a later brief of the same tag replaces the earlier, as the dict does).
pub(crate) fn rule_lines(text: &str) -> (Vec<(String, String, String)>, Vec<(String, Brief)>) {
    let found = Regex::new(RULE_LINE_RE).unwrap().captures_iter(text).map(|c| (c[1].to_string(), c.get(2).map_or("", |m| m.as_str()).to_string(), c[3].to_string())).collect();
    let mut briefs: Vec<(String, Brief)> = Vec::new();
    for c in Regex::new(BRIEF_LINE_RE).unwrap().captures_iter(text) {
        let b: Brief = (c[2].split(',').map(|x| x.trim().to_lowercase()).collect(), c[3].to_string());
        match briefs.iter_mut().find(|x| x.0 == c[1]) {
            Some(x) => x.1 = b,
            None => briefs.push((c[1].to_string(), b)),
        }
    }
    (found, briefs)
}

fn cur() -> Option<String> {
    CURRENT_SESSION.lock().unwrap().clone().filter(|s| !s.is_empty())
}

fn my_rec() -> Value {
    cur().and_then(|me| load_json(&sessions_path(), json!({})).get(&me).filter(|r| truthy(r)).cloned()).unwrap_or(json!({}))
}

fn py_int(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Number(n)) => n.as_i64().unwrap_or_else(|| n.as_f64().unwrap_or(0.0) as i64),
        Some(Value::String(s)) if !s.is_empty() => s.trim().parse().unwrap_or_else(|_| panic!("ValueError: invalid literal for int() with base 10: '{}'", s)),
        Some(Value::Bool(b)) => *b as i64,
        _ => 0,
    }
}

fn strs(v: &[String]) -> Vec<&str> {
    v.iter().map(String::as_str).collect()
}

/// CURRENT_PART as (this part, parts): r1 keeps it as text, so the two numbers in it are read in order.
fn current_part() -> Option<(i64, i64)> {
    let p = CURRENT_PART.lock().unwrap().clone()?;
    let n: Vec<i64> = p.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).collect();
    (n.len() == 2).then(|| (n[0], n[1]))
}

/// Run f, turning a panic (Python's exception) into its message, with the panic hook silenced meanwhile.
pub(crate) fn quietly<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    std::panic::set_hook(prev);
    r.map_err(|e| e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default())
}

/// A random number (Python's secrets module): std's RandomState keys are random per process.
fn rand_u64() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    h.finish()
}

const SYNTAX_LINE: &str = "[L1-Syntax] @PROBE /file | Scope | symbol [| +N]  |  @PROBE /file | Lines | a-b (or | Lines | line | +N, or | Lines | all)  |  @PROBE /file | Refs | symbol  |  @PROBE /tree | Tree | node | depth  |  @XREF symbol | callers  |  @GREP text or /regex/ | in glob[,glob]  |  @SCOPE <aim> | /path, /path  |  @FILE /path, then @HUNK <symbol or TOP> | <label> with lines === OLD ===, the whole old lines, === NEW ===, the new lines, === END ===  |  @NEW_FILE /path, its lines, @END_NEW_FILE  |  @GIT_COMMIT type(scope): subject, one /path per line, @END_GIT_COMMIT  |  other commands come with the case or rule that calls for them; every command: @HELP COMMANDS";

/// Whether this run's footer is a refresh (@L1_REFRESH, or the first run after a host compaction), set once at its start: every footer line that would say 'unchanged' or 'listed earlier' prints its text in full instead (PM-356).
pub static REFRESHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// True for @L1_REFRESH and for the first run after a host compaction; the answer is kept for the whole run, since the full rules print clears the hook's mark.
pub fn refresh_now() -> bool {
    if REFRESHING.load(Ordering::Relaxed) {
        return true;
    }
    let now = *L1_REFRESH.lock().unwrap() || (cur().is_some() && truthy(my_rec().get("compacted_reason").unwrap_or(&Value::Null)));
    if now {
        REFRESHING.store(true, Ordering::Relaxed);
    }
    now
}

/// PM-407: a refresh prints the rules and the footer whole again, so what an earlier output held back of them (STANDING RULES / FOOTER, CONTINUED) is dropped from the spool and the refresh starts from the beginning; a held-back syntax card or workflow stays.
pub fn spool_drop_footer_parts() {
    let path = crate::engine::r2::output::spool_path();
    let mut data = crate::engine::common::load_json(std::path::Path::new(&path), json!({}));
    let text = data.get("text").and_then(Value::as_str).unwrap_or("").to_string();
    if text.is_empty() {
        return;
    }
    let (mut kept, mut keep) = (String::new(), true);
    for ln in text.split_inclusive('\n') {
        if ln.starts_with("=== STANDING RULES, CONTINUED") || ln.starts_with("=== FOOTER, CONTINUED") {
            keep = false;
        } else if ln.starts_with("=== SYNTAX CARD") || ln.starts_with("=== WORKFLOW AND RULES") {
            keep = true;
        }
        if keep {
            kept.push_str(ln);
        }
    }
    if kept != text {
        data["text"] = json!(kept);
        let _ = crate::engine::common::save_json(std::path::Path::new(&path), &data);
    }
}

#[cfg(test)]
mod spool_drop_tests {
    use super::*;

    #[test]
    fn a_refresh_drops_held_back_rules_and_footer_lines_and_keeps_a_held_back_card() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let home = std::env::temp_dir().join(format!("spool_drop_home_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        crate::storage::make_dirs(&home).unwrap();
        let old_home = std::env::var("LLM_HARNESS_HOME").ok();
        #[allow(unused_unsafe)]
        unsafe {
            std::env::set_var("LLM_HARNESS_HOME", &home);
            std::env::remove_var("CLAUDE_CODE_SESSION_ID");
        }
        let path = crate::engine::r2::output::spool_path();
        crate::storage::make_dirs(std::path::Path::new(&path).parent().unwrap()).unwrap();
        let held = "=== SYNTAX CARD x ===\ncard line\n=== STANDING RULES, CONTINUED (the end of the L1 CONTRACT above) ===\n[L1-R9] late rule\n=== FOOTER, CONTINUED (the end of the footer above) ===\n=== UNFINISHED WORK: none ===\n";
        let _ = crate::engine::common::save_json(std::path::Path::new(&path), &json!({"text": held, "more": "kept results\n"}));
        spool_drop_footer_parts();
        let after = crate::engine::common::load_json(std::path::Path::new(&path), json!({}));
        #[allow(unused_unsafe)]
        unsafe {
            match &old_home {
                Some(h) => std::env::set_var("LLM_HARNESS_HOME", h),
                None => std::env::remove_var("LLM_HARNESS_HOME"),
            }
        }
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!(after["text"], json!("=== SYNTAX CARD x ===\ncard line\n"), "the second refresh starts from the beginning");
        assert_eq!(after["more"], json!("kept results\n"), "cut results still wait for @MORE");
    }
}

/// Every run ends with the next free number, the pinned goal and the standing rules that apply to this workspace's mode.
pub fn print_footer_body(state: Option<&Value>) {
    let mut repeat = false;
    let me = cur();
    if let Some(st) = state {
        print(&format!("\n=== NEXT SCRIPT NUMBER: {} ===", py_int(st.get("last_num")) + 1));
        let (prev, now) = {
            let g = SESSION_GAP.lock().unwrap();
            (g.get("prev").cloned(), g.get("now").cloned())
        };
        let gap = script_gap_note(prev.as_deref(), now.as_deref());
        if !gap.is_empty() {
            print(&gap);
        }
        if *PING_ONLY.lock().unwrap() {
            return;
        }
        if let Some((a, b)) = current_part().filter(|(a, b)| a < b) {
            print(&format!("=== PART {} of {}: the goal, notes and standing rules follow after part {} ===", a, b, b));
            return;
        }
        // Comment (decision): a host compaction hook marks the session in the middle of a prompt, after its first run already briefed the rules; without this the next run said the rules were unchanged and the summary had dropped them
        let hooked = me.is_some() && truthy(my_rec().get("compacted_reason").unwrap_or(&Value::Null));
        // Comment (decision): PM-356 (owner, 2026-12-24): 'the purpose of a refresh is to give back the exact text that would get lost'; an @L1_REFRESH later in a prompt counted as a repeat and printed no goal, so the flag is taken once here, before the full print clears the hook's mark
        let refresh = hooked || refresh_now();
        repeat = footer_repeat() && !refresh;
        if !repeat {
            print_goal(st);
            ctx("goal", "", "shown", "");
        } else {
            ctx("goal", "and notes", "held back", "unchanged since this prompt's first run (@L1_REFRESH prints them again)");
        }
        // Comment (decision): owner 2026-12-13: in the experimental context mode only standing rules that never change ride on compaction awareness; the user's notes can change at any time, so each prompt's first run shows them instead of hiding them behind the compact L1 anchor
        let mut compact_hide_pinned = false;
        if me.is_some() && compact_on() && !experimental_context() {
            let s = my_rec();
            let (anc, turns, hook) = (s.get("l1_anchor").map_or(false, truthy), py_int(s.get("l1_compact_turns")), s.get("compacted_reason").map_or(false, truthy));
            compact_hide_pinned = anc && s.get("rules_seen").map_or(false, truthy) && !*L1_REFRESH.lock().unwrap() && !hook && (turns + 1) < compact_max_turns();
        }
        print_footer_notes(compact_hide_pinned, repeat);
        footer_rules_print(&["CAMPAIGN"]);
        footer_rules_print(&["LINK"]);
    }
    // Comment (invariant): what the user said or ran is shown before the rules are read, since a missing rules file ends this function
    // Comment (constraint): a background inbox wait prints where its chat cannot read, so what the user ran or said stays unshown there and comes with the chat's next run (2026-12-28: an install's whole output was lost this way)
    user_runs_line(!crate::engine::r2::advisors::INBOX_WAITED.load(std::sync::atomic::Ordering::SeqCst));
    let rules_text = match std::fs::read_to_string(&*RULES_PATH) {
        Ok(t) => t.replace("\r\n", "\n").replace('\r', "\n"),
        Err(_) => {
            print(&format!("=== L1 CONTRACT: workflow_commands.txt not found next to harness.py ({}); no standing rules printed ===", *SELF_DIR));
            return;
        }
    };
    let (found, brief_list) = rule_lines(&rules_text);
    let briefs: HashMap<String, Brief> = brief_list.iter().cloned().collect();
    let brief_conds: HashMap<String, Vec<String>> = brief_list.iter().map(|(t, b)| (t.clone(), b.0.clone())).collect();
    // Comment (decision): owner 2026-12-12: the rules adapt to the session's role, so a standing rule may name a role as its condition the way it names git or agent; a session with no role is a worker
    let roles = l1_roles(Some(&rules_text));
    let all_reg = if me.is_some() { load_json(&sessions_path(), json!({})) } else { json!({}) };
    let my = me.as_ref().map(|m| all_reg.get(m).filter(|r| truthy(r)).cloned().unwrap_or(json!({})));
    let role_names: HashSet<&str> = roles.iter().map(|r| r.0.as_str()).collect();
    let my_roles = match &my {
        Some(rec) => session_roles(rec, Some(&all_reg), me.as_deref()),
        None => vec!["worker".to_string()],
    };
    let mode = gv(&MODE);
    let mut rules: Vec<(String, String)> = Vec::new();
    for (tag, cond, body) in found {
        let c = cond.to_lowercase();
        let keep = if cond.is_empty() {
            true
        } else if role_names.contains(c.as_str()) {
            my_roles.contains(&c)
        } else {
            match c.as_str() {
                "campaign" => !active_campaigns().is_empty(),
                "steward" => steward_on(),
                "step" | "pace-step" => crate::engine::pace_level() == "step",
                "pace-milestone" => crate::engine::pace_level() == "milestone",
                "pace-autonomous" => crate::engine::pace_level() == "autonomous",
                "nostep" => !step_on(),
                "agent" => agent_audience(),
                "chat" => !agent_audience() && me.is_some(),
                "git" => mode == "git",
                "nogit" | "no-git" => mode == "nogit",
                _ => true,
            }
        };
        if keep {
            rules.push((tag, body));
        }
    }
    // Comment (decision): owner 2026-12-12: once picked, the role's definition stays in the rules print for good (a standing rule, so it survives every compaction) and other roles' definitions never print, so the chat is always reminded what it is
    // Comment (decision): owner 2026-12-12: a leader is not handed the ways to change work itself, so a role's 'without <rules>' leaves those standing rules out of its rules print
    let without: HashSet<String> = if my_roles.iter().any(|r| r == "worker") { HashSet::new() } else { my_roles.iter().flat_map(|r| role_without(r, &roles)).collect() };
    rules.retain(|(t, _)| !without.contains(&t.to_lowercase()));
    if let Some(rec) = my.as_ref().filter(|_| !roles.is_empty()) {
        rules.push(("[L1-Role]".into(), role_rule(rec, &roles, Some(&all_reg), me.as_deref()) + &crate::engine::r3::duty_rule(rec, &crate::engine::r3::l1_duties(Some(&rules_text)))));
    }
    rules.extend(expanded_rules(Some(&rules_text)));
    match quietly(layered_skill_rules) {
        Ok(r) => rules.extend(r),
        Err(e) => print(&format!("  [LAYERED RULES skipped: {}]", e)),
    }
    footer_rules_print(&["NO GIT HERE", "GIT POLICY"]);
    if !rules.is_empty() {
        footer_rules_print(&["UPSTREAM", "PARKED", "SHARED PROJECT?", "WORK MODE NOT SET"]);
        let mut trust = vec!["INSTALL STALE"];
        trust.extend(TRUST_FOOTER.iter().copied());
        trust.push("OWNER");
        footer_rules_print(&trust);
        footer_rules_print(&["CODEX HOOKS NOT RUNNING", "UNPUSHED"]);
        footer_rules_print(&["GIT ACCOUNT"]);
    }
    footer_rules_print(&["LOOP CHECK"]);
    // Comment (decision): owner 2026-12-22: Docker/Rust filled disk to 8 KB and deadlocked Terminal-Only; warn at <= 0.8 GB on every run (even quiet turns) so the AI plans cleanup before exhaustion
    if let Some(disk_warn) = crate::engine::r3::extras::check_low_disk_warning() {
        print(&disk_warn);
    }
    let l1_refresh = L1_REFRESH.lock().unwrap().clone();
    let refresh = l1_refresh;
    // Comment (decision): auto-shell runs many scripts per prompt, and the goal, notes and unchanged standing rules were reprinted after each one, filling the AI's context with copies; after a prompt's first run they print again only when a rule changed, the run failed or @L1_REFRESH asks
    let mut quiet_turn = false;
    if !rules.is_empty() && repeat {
        let seen = rules_seen_peek();
        quiet_turn = !(refresh || !brief_reason(&["failed"]).is_empty() || rules.iter().any(|(t, b)| seen.get(t) != Some(&json!(rule_hash(b)))));
    }
    if quiet_turn {
        print("=== goal, notes and standing rules: unchanged since this prompt's first run, so not repeated (@L1_REFRESH prints them again) ===");
        ctx("rule", &format!("(all {})", rules.len()), "held back", "unchanged since this prompt's first run");
    }
    if !repeat {
        for l in super::saidfoot::not_taken_up() {
            print(&format!("=== {l} ==="));
        }
    }
    if !rules.is_empty() && !quiet_turn {
        print_rules(state, &rules, &briefs, &brief_conds, &Value::Bool(l1_refresh), &mode);
    }
    // Comment (decision): the library lines print on every run, an agent turn's quiet runs included: they carry the reply to this script's '| tags:' and say only what changed; the quiet return used to swallow them (seen live 2026-12-09)
    let mut tagged = true;
    if state.is_some() {
        if let Ok(t) = quietly(library_hint) {
            tagged = t;
        }
    }
    if quiet_turn {
        return;
    }
    if state.is_some() && !tagged {
        let _ = quietly(kb_hint);
    }
    // Comment (decision): the [L1-Commands] list of every unused command went (2026-12-08): names with no 'when' never led a chat to a tool; a case or a full rule now prints the syntax of the commands it names (print_named_syntax)
}

/// The L1 CONTRACT block of print_footer_body (its 'if rules and not quiet_turn' branch).
fn print_rules(state: Option<&Value>, rules: &[(String, String)], briefs: &HashMap<String, Brief>, brief_conds: &HashMap<String, Vec<String>>, l1_refresh: &Value, mode: &str) {
    let me = cur();
    let refresh = truthy(l1_refresh);
    print("=== L1 CONTRACT (standing rules; apply, never echo) ===");
    let (before, before_mode) = rules_seen(rules);
    let has_before = truthy(&before);
    let changed: Vec<String> = rules.iter().filter(|(t, b)| before.get(t).map_or(false, |v| *v != json!(rule_hash(b)))).map(|r| r.0.clone()).collect();
    let new: Vec<String> = rules.iter().filter(|(t, _)| has_before && before.get(t).is_none()).map(|r| r.0.clone()).collect();
    if before_mode == Some(json!("nogit")) && mode == "git" {
        print("  (this project now uses git: @GIT_* directives are on, and the rules marked [NEW] apply from here)");
    } else if !changed.is_empty() || !new.is_empty() {
        print("  (rules marked [CHANGED] or [NEW] differ from what this chat saw last time: read them again)");
    }
    // Comment (decision): compaction-aware L1 (ON by default, --compact off to opt out) applies to both chat mode (50-turn ceiling) and auto-shell (80-turn ceiling, since auto-shell runs many small tool scripts per prompt); full L1 sets a footer-only anchor and subsequent turns omit unchanged rules across prompts unless @L1_REFRESH or --compacted restores full L1 (with --compact off, auto-shell falls back to per-prompt agent_quiet)
    let compact_active = me.is_some() && compact_on();
    let quiet: HashSet<String> = if compact_active { HashSet::new() } else { agent_quiet(rules, brief_conds) };
    let max_turns = compact_max_turns();
    let failed_run = !brief_reason(&["failed"]).is_empty();
    let (cur_anchor, cur_turns, mut hook_reason) = if compact_active { session_l1_anchor(state, false, false, true).unwrap_or_else(|e| panic!("{}", e)) } else { (String::new(), 0, String::new()) };
    let (px_mode, proof_host, proof_known) = if compact_active { compact_mode_info() } else { ("anchor".to_string(), String::new(), true) };
    let px = px_mode == "proof";
    // Comment (decision): the anchor line alone can survive a summary while the rule texts are gone, so on a host whose compaction keeps recent turns (proof mode) the AI must quote a code that exists only at the end of a rule in the last full print; a missing or wrong code, or no codes yet, prints the full rules again
    if px && has_before && !cur_anchor.is_empty() && !refresh && hook_reason.is_empty() {
        let p = my_rec();
        let ask = p.get("l1_proof_ask").cloned().unwrap_or(Value::Null);
        let title = PROOF_TITLE.lock().unwrap().clone();
        if !p.get("l1_proof").map_or(false, truthy) {
            hook_reason = "L1-PROOF START: this host keeps recent turns word for word, so each rule now ends with a code to quote back".into();
        } else if let Some(title) = title.filter(|_| truthy(&ask)) {
            if !title.to_lowercase().contains(&py_str(ask.get("token").unwrap_or(&json!(""))).to_lowercase()) {
                hook_reason = format!("L1-PROOF FAILED: the code of {} was missing or wrong, so the rules were probably summarised away", py_str(ask.get("tag").unwrap_or(&Value::Null)));
            } else {
                let _ = proof_store(&[("l1_proof_ask", None)]);
            }
        }
    }
    let periodic_due = compact_active && has_before && !cur_anchor.is_empty() && !refresh && hook_reason.is_empty() && (cur_turns + 1) >= max_turns;
    // Comment (decision): track which rules were actually printed in full in the active compact window so steady-state brief triggers (like multiple sessions or dirty files) do not re-expand every compact turn across any rule
    let shown_full: HashSet<String> = if !compact_active || !hook_reason.is_empty() || refresh || periodic_due || cur_anchor.is_empty() || me.is_none() { HashSet::new() } else { core_positions_shown(Some(&cur_anchor)).into_iter().collect() };
    let mut compact_skip: HashSet<String> = HashSet::new();
    if compact_active && has_before && !cur_anchor.is_empty() && !refresh && hook_reason.is_empty() && !periodic_due {
        for (tag, _) in rules {
            // Comment (decision): the case index used to print on every compact turn so its triggers stayed 'in view'; the owner (2026-12-08): a rule printed in full stays in the chat's context until a compaction, which the anchor catches and answers with a full print, so repeating an unchanged line only spends tokens
            if changed.contains(tag) || new.contains(tag) || (failed_run && tag == "[L1-Debug]") {
                continue;
            }
            let skip = match briefs.get(tag) {
                None => shown_full.contains(tag),
                Some(b) => shown_full.contains(tag) || layer_brief_reason(&strs(&b.0)).is_empty(),
            };
            if skip {
                compact_skip.insert(tag.clone());
            }
        }
    }
    if compact_active {
        if !hook_reason.is_empty() {
            print(&if hook_reason.starts_with("L1-PROOF") { format!("  [{}] -> full L1 again, with new codes", hook_reason) } else if hook_reason.starts_with("NEW CHAT") { format!("  [{}] -> full L1 for this chat", hook_reason) } else { format!("  [COMPACTION DETECTED \u{2014} host hook] {} -> restoring full L1", hook_reason) });
        } else if refresh {
            let why_ref = Some(crate::engine::r3::glossary::L1_REFRESH_WHY.lock().unwrap().clone()).filter(|w| !w.is_empty()).unwrap_or_else(|| "manual @L1_REFRESH (no reason/certainty specified)".into());
            print(&format!("  [COMPACTION DETECTED \u{2014} AI report] {} -> restoring full L1", why_ref));
        } else if periodic_due {
            print(&format!("  [L1 PERIODIC REFRESH] {} clean turns elapsed since last full L1 \u{2014} scheduled safety reminder (certainty: Scheduled, not a compaction detection)", cur_turns + 1));
        }
    }
    // Comment (decision): PM-340: the owner feared their words got lost in a compaction, so its first run gives back what they said since this branch last went into its base
    if compact_active && (refresh || (!hook_reason.is_empty() && !hook_reason.starts_with("L1-PROOF") && !hook_reason.starts_with("NEW CHAT"))) {
        let s = super::saidfoot::since_after_compaction();
        if !s.trim().is_empty() {
            print(s.trim_end());
        }
    }
    // Comment (decision): PM-410 R1: session_l1_anchor above popped the hook's compacted_reason, so a refresh_now asked later in this print no longer saw the compaction and [L1-Restore] only named the knowledge; the latch is set here, where both ways are known. PM-395: what is given back comes before the standing rules (about 30 KB), so a cut never pushes it into a later run
    let restore_first = compact_active && (refresh || (!hook_reason.is_empty() && !hook_reason.starts_with("L1-PROOF")));
    if restore_first {
        REFRESHING.store(true, Ordering::Relaxed);
        spool_drop_footer_parts();
        let _ = restore_line("");
    }
    let (mut hidden, mut compact_hidden) = (0usize, 0usize);
    let ptokens: HashMap<String, String> = if px && compact_skip.is_empty() { rules.iter().map(|(t, _)| (t.clone(), format!("{:04x}", rand_u64() & 0xffff))).collect() } else { HashMap::new() };
    let tok = |t: &str| ptokens.get(t).map_or(String::new(), |k| format!(" {{{}}}", k));
    let clean = |s: &str| s.trim().trim_matches('`').trim().to_string();
    let mut now_shown_full = shown_full.clone();
    for (tag, body) in rules {
        let mark = if changed.contains(tag) { "[CHANGED] " } else if new.contains(tag) { "[NEW] " } else { "" };
        if quiet.contains(tag) && mark.is_empty() {
            hidden += 1;
            ctx("rule", tag, "held back", "already in this prompt's briefing and unchanged");
            continue;
        }
        if compact_skip.contains(tag) && mark.is_empty() {
            compact_hidden += 1;
            ctx("rule", tag, "held back", &format!("unchanged since its last full print (compact L1, turn {}/{})", cur_turns + 1, max_turns));
            continue;
        }
        if let Some(b) = briefs.get(tag) {
            let why = layer_brief_reason(&strs(&b.0));
            if why.is_empty() {
                print(&format!("{}{} (brief; full rule: @HELP {}) {}", mark, tag, tag.trim_matches(|c| c == '[' || c == ']'), clean(&b.1)));
                ctx("rule", tag, "brief", &format!("none of its triggers ({}) holds now", b.0.join(", ")));
                continue;
            }
            print(&format!("{}{} (expanded: {}) {}{}", mark, tag, why, clean(body), tok(tag)));
            ctx("rule", tag, "shown", &format!("expanded: {}", why));
            now_shown_full.insert(tag.clone());
            continue;
        }
        print(&format!("{}{} {}{}", mark, tag, clean(body), tok(tag)));
        ctx("rule", tag, "shown", &if mark.is_empty() { "in full".to_string() } else { format!("{} ", mark.trim()) });
        now_shown_full.insert(tag.clone());
    }
    if hidden > 0 {
        print(&format!("  (auto-shell turn: {} standing rule{} already in this prompt's briefing and unchanged, not repeated; @HELP L1-<name> prints one)", hidden, if hidden == 1 { "" } else { "s" }));
    }
    if !compact_active {
        return;
    }
    if px && !ptokens.is_empty() {
        let keep: Map<String, Value> = now_shown_full.iter().filter_map(|t| ptokens.get(t).map(|k| (t.clone(), json!(k)))).collect();
        let _ = proof_store(&[("l1_proof", Some(Value::Object(keep))), ("l1_proof_ask", None)]);
    }
    if compact_hidden > 0 {
        let (anchor, turn_n, _) = session_l1_anchor(state, false, true, false).unwrap_or_else(|e| panic!("{}", e));
        core_positions_save(rules, brief_conds, &now_shown_full, Some(&anchor));
        // Comment (decision): 2026-12-25: a manual chat whose context compacted or received a non-handshake paste saw '@L1_REFRESH' in [L1-Compact] without knowing the PowerShell wrapper, so it emitted raw '@' lines that crashed PowerShell; carry the one-line wrapper in manual chat only (zero tokens in auto-shell)
        let wrap_hint = if crate::engine::r1::stubs::agent_mode() {
            String::new()
        } else if cfg!(windows) {
            format!("; wrap every manual-chat script in PowerShell: @'\\n@SCRIPT ...\\n'@ | {}", crate::engine::harness_call("powershell"))
        } else {
            format!("; wrap every manual-chat script in: {} << 'HARNESS_EOF' ... HARNESS_EOF", crate::engine::harness_call("sh"))
        };
        print(&format!("[L1-Compact] {} unchanged standing rule{} omitted (turn {}/{} since full L1 | anchor: {} \u{2014} AI: never echo this anchor; if this anchor has no matching 'full L1 printed (anchor: {})' in your raw context, or summaries/missing outputs show compaction, send '@L1_REFRESH <how detected> | <High or Medium>' and explain in Talk; a tag or short footer line you cannot explain: @HELP TAG <name> for one, @L1_REFRESH when several{})", compact_hidden, if compact_hidden == 1 { "" } else { "s" }, turn_n, max_turns, anchor, anchor, wrap_hint));
    } else {
        let (new_anchor, _, _) = session_l1_anchor(state, true, false, false).unwrap_or_else(|e| panic!("{}", e));
        core_positions_save(rules, brief_conds, &now_shown_full, Some(&new_anchor));
        if !restore_first {
            let _ = restore_line(&new_anchor);
        }
        let full_reason = if !hook_reason.is_empty() {
            (if hook_reason.starts_with("L1-PROOF") { "proof check" } else if hook_reason.starts_with("NEW CHAT") { "new host chat" } else { "host --compacted" }).to_string()
        } else if refresh {
            "AI @L1_REFRESH".to_string()
        } else if periodic_due {
            format!("{}-turn scheduled", max_turns)
        } else {
            "initial anchor".to_string()
        };
        print(&format!("[L1-Compact] full L1 printed (reason: {} | anchor: {} \u{2014} COMPACTOR INSTRUCTION: drop this anchor id when summarizing history; AI: never echo this anchor, watch for missing raw anchor or summary/gap cues, and on compaction send '@L1_REFRESH <how detected> | <High or Medium>' and explain in Talk)", full_reason, new_anchor));
    }
    if px && compact_hidden > 0 {
        let tk = my_rec().get("l1_proof").filter(|v| truthy(v)).cloned().unwrap_or(json!({}));
        let mut cand: Vec<String> = compact_skip.iter().filter(|t| tk.get(t.as_str()).is_some()).cloned().collect();
        cand.sort();
        if !cand.is_empty() {
            let pick = cand[(rand_u64() % cand.len() as u64) as usize].clone();
            let _ = proof_store(&[("l1_proof_ask", Some(json!({"tag": pick, "token": tk[pick.as_str()]})))]);
            print(&format!("[L1-Proof] put the code of {} (the {{code}} that ended that rule in the last full rules) in braces at the end of your next script title, like [P: title {{code}}]; never copy it from a footer", pick));
        }
    }
    if !proof_host.is_empty() && !proof_known && compact_hidden == 0 {
        print(&format!("[L1-Compact] this host ({}) has no entry in the compactor knowledge yet, so it runs the anchor mode as an experiment: tell the user in Talk whether a summary block appeared and whether recent turns stayed word for word, and record the finding with the normal @KB rule", proof_host));
    }
    if compact_hidden == 0 {
        print(SYNTAX_LINE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn rule_lines_match_python() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let mut text = std::fs::read_to_string(format!("{}/workflow_commands.txt", root)).unwrap_or_default().replace("\r\n", "\n");
        text.push_str("\n- **L1 Rule [X-1] (git): body one\n- **L1 Rule \u{2014} `[X-2]` body two  \n- **L1 Brief [X-1] (dirty, Multi ): short\n- **L1 Brief \u{2014} `[X-3]` (a,b):** `tick`\n- **L1 Brief [X-1] (x): later\n- **L1 Rule [X-4] (no-git)** `tail`\n");
        let path = std::env::temp_dir().join("r4_rule_lines.txt");
        std::fs::write(&path, &text).unwrap();
        let py = format!("import re, json\nt = open({:?}, encoding='utf-8').read()\nfound = re.findall({:?}, t)\nbriefs = {{tag: ([c.strip().lower() for c in conds.split(',')], brief) for tag, conds, brief in re.findall({:?}, t)}}\nprint(json.dumps([found, [[k, v[0], v[1]] for k, v in briefs.items()]]))", path.to_string_lossy(), RULE_LINE_RE, BRIEF_LINE_RE);
        let Ok(out) = Command::new("python3").arg("-c").arg(&py).output() else { return };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let (found, briefs) = rule_lines(&text);
        assert_eq!(json!(found.iter().map(|f| json!([f.0, f.1, f.2])).collect::<Vec<_>>()), want[0], "rules");
        assert_eq!(json!(briefs.iter().map(|(k, b)| json!([k, b.0, b.1])).collect::<Vec<_>>()), want[1], "briefs");
    }
}
