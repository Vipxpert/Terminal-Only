// /llm_harness/rust/crates/harness-core/src/engine/r3/switches.rs
// harness.py 16000-16256: the per-project switches on this machine: compaction-aware L1 and its host mode, proof-mode state, --compact, --auto (and the AUTO verdict and line), --steward, --step, and the work mode (solo / collab) with its foreign-commit check.

use super::stubs::*;
use super::enforce::*;
use super::glossary::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;

pub static PROOF_TITLE: Mutex<Option<String>> = Mutex::new(None);

fn cur_session() -> String {
    CURRENT_SESSION.lock().unwrap().clone().unwrap_or_default()
}

fn hdir() -> String {
    g(&HARNESS_DIR)
}

/// Which compaction-awareness mode this chat's host gets. -> (mode, host, known).
pub fn compact_mode_info() -> (String, String, bool) {
    let link = std::panic::catch_unwind(|| vtext(vget(vget(&load_json(Path::new(&sessions_path()), json!({})), &cur_session()), "link"))).unwrap_or_default();
    let host = Regex::new(r"(?i)^https?://([^/\s:]+)").unwrap().captures(link.trim()).map(|c| c[1].to_lowercase()).unwrap_or_default();
    if host.is_empty() {
        return ("anchor".into(), String::new(), true);
    }
    // Comment (workaround): Python read knowledge/compactor.txt beside its own file; the Rust program reads it in the folder its rules come from (RULES_DIR: beside the harness, or the repository root for a development build), since beside the bare executable no knowledge folder sits, and every chat got anchor mode
    let text = std::fs::read_to_string(join(&[&crate::engine::r1::consts::RULES_DIR, "knowledge", "compactor.txt"])).unwrap_or_default();
    let hrx = Regex::new(r"(?m)^host:\s*(\S+)").unwrap();
    let mrx = Regex::new(r"(?m)^mode:\s*(\w+)").unwrap();
    for block in Regex::new(r"(?m)^## ").unwrap().split(&text).skip(1) {
        if let (Some(h), Some(md)) = (hrx.captures(block), mrx.captures(block)) {
            let hh = h[1].to_lowercase();
            if host == hh || host.ends_with(&format!(".{hh}")) {
                let m = md[1].to_lowercase();
                return (if m == "anchor" || m == "proof" { m } else { "anchor".into() }, host, true);
            }
        }
    }
    ("anchor".into(), host, false)
}

/// Keep proof-mode state on the running session: a None value drops the key.
pub fn proof_store(kw: &[(&str, Option<Value>)]) -> Result<(), String> {
    let cs = cur_session();
    if cs.is_empty() {
        return Ok(());
    }
    let _lock = state_lock("proof_store")?;
    let mut reg = load_json(Path::new(&sessions_path()), json!({}));
    if let Some(rec) = reg.get_mut(&cs).and_then(|r| r.as_object_mut()) {
        for (k, v) in kw {
            match v {
                None => {
                    rec.remove(*k);
                }
                Some(v) => {
                    rec.insert(k.to_string(), v.clone());
                }
            }
        }
        let _ = save_json(Path::new(&sessions_path()), &reg);
    }
    Ok(())
}

pub fn compact_path() -> String {
    join(&[&hdir(), "compact.json"])
}

/// Compaction-aware L1 is ON by default; --compact off opts out for this project on this machine.
pub fn compact_on() -> bool {
    if hdir().is_empty() {
        return true;
    }
    let data = load_json(Path::new(&compact_path()), Value::Null);
    match data.as_object() {
        Some(o) if o.contains_key("on") => truthy(&o["on"]),
        _ => true,
    }
}

/// The word after a user switch flag ('' when none), and the workspace error; prints the usage and returns None when either is wrong.
fn switch_word(flag: &str, words: &[&str], usage: &str) -> Option<String> {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let i = args.iter().position(|a| a == flag).unwrap_or(0);
    let word = args.get(i + 1).filter(|a| !a.starts_with("--")).map(|a| a.to_lowercase()).unwrap_or_default();
    let word = match (flag, word.as_str()) {
        ("--work-mode", "on") => "solo".to_string(),
        ("--work-mode", "off") => "collab".to_string(),
        _ => word,
    };
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() || !words.contains(&word.as_str()) {
        println!("{usage}{}", if err.is_empty() { String::new() } else { format!(" | {err}") });
        return None;
    }
    Some(word)
}

fn save_switch(path: &str, on: bool) {
    makedirs(&hdir());
    let _ = save_json(Path::new(path), &json!({"on": on}));
}

/// User-only command: harness.py --workspace <folder> --compact [on | off].
pub fn compact_cli() {
    let Some(word) = switch_word("--compact", &["", "on", "off"], "usage: harness.py --workspace <project folder> --compact [on | off]") else { return };
    if !word.is_empty() {
        save_switch(&compact_path(), word == "on");
    }
    println!("COMPACTION-AWARE L1 IS {} for {} on this machine: normal chat turns omit unchanged standing rules and keep [L1-Compact] visible; @L1_REFRESH restores full L1.", if compact_on() { "ON" } else { "OFF" }, abspath("."));
}

/// User-only command: harness.py --workspace <folder> --auto [on | off].
pub fn auto_cli() {
    let Some(word) = switch_word("--auto", &["", "on", "off"], "usage: harness.py --workspace <project folder> --auto [on | off]") else { return };
    if !word.is_empty() {
        save_switch(&auto_path(), word == "on");
    }
    println!("THE AUTO STATUS LINE IS {} for {} on this machine: the last footer line says AUTO: CONTINUE (a pure read) or AUTO: PAUSE (<reason>), decided by code. Nothing is sent anywhere, the switch is kept outside the project, and a script cannot change it.", if auto_on() { "ON" } else { "OFF" }, abspath("."));
}

/// Decides this run's AUTO line from the parsed script and what the run printed, never from the AI's prose.
pub fn auto_verdict(p: &Value, out: &str) -> Result<(), String> {
    if !auto_on() {
        return Ok(());
    }
    let me = vtext(vget(p, "session"));
    let mut why = if truthy(vget(p, "ask_user")) {
        format!("the AI asks for you: {}", cprefix(&vtext(&p["ask_user"]), 200))
    } else if me.is_empty() {
        "no @SESSION line".into()
    } else if truthy(vget(p, "repeatable")) {
        "a @REPEATABLE script".into()
    } else if idle_script(p) {
        "the script did nothing".into()
    } else if !read_only(p) || RUN_FAILED.load(std::sync::atomic::Ordering::SeqCst) {
        "the script changed something, ran a command or touched git or sessions".into()
    } else if _AUTO_BAD.is_match(out) {
        "the run refused or flagged something".into()
    } else {
        String::new()
    };
    if !me.is_empty() {
        let _lock = state_lock("auto_verdict")?;
        let mut reg = load_json(Path::new(&sessions_path()), json!({}));
        if !reg[&me].is_object() {
            reg[&me] = json!({});
        }
        let rec = &mut reg[&me];
        if why.is_empty() && truthy(vget(rec, "brake")) {
            why = "this session is braked".into();
        }
        let mut n = if why.is_empty() { py_int(vget(rec, "auto_reads")) + 1 } else { 0 };
        if n >= AUTO_MAX {
            why = format!("{AUTO_MAX} read-only scripts in a row");
            n = 0;
        }
        rec["auto_reads"] = json!(n);
        let _ = save_json(Path::new(&sessions_path()), &reg);
    }
    *AUTO_LINE.lock().unwrap() = if why.is_empty() { "=== AUTO: CONTINUE ===".into() } else { format!("=== AUTO: PAUSE ({why}) ===") };
    Ok(())
}

/// The part a split script is at: CURRENT_PART holds its @PART text ("1/2").
// Comment (workaround): Python kept CURRENT_PART as a (part, total) tuple; r2 keeps the @PART text, so it is read as "<part>/<total>" here
fn part_unfinished() -> bool {
    let p = CURRENT_PART.lock().unwrap().clone().unwrap_or_default();
    let nums: Vec<i64> = p.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).collect();
    nums.len() >= 2 && nums[0] < nums[1]
}

/// The last footer line while the switch is on; a run that never reached the verdict pauses. state Null = Python's None.
pub fn print_auto_line(state: &Value) {
    if state.is_null() || !auto_on() || part_unfinished() {
        return;
    }
    let mut line = AUTO_LINE.lock().unwrap();
    println!("{}", if line.is_empty() { "=== AUTO: PAUSE (this run ended early: a replay, a refusal or an undo) ===" } else { line.as_str() });
    line.clear();
}

pub fn steward_path() -> String {
    join(&[&hdir(), "steward.json"])
}

fn switch_on(path: String) -> bool {
    if hdir().is_empty() {
        return false;
    }
    truthy(vget(&load_json(Path::new(&path), json!({})), "on"))
}

/// True when the user switched project stewardship on for this project on this machine (--steward on).
pub fn steward_on() -> bool {
    switch_on(steward_path())
}

/// User-only command: harness.py --workspace <folder> --steward [on | off].
pub fn steward_cli() {
    let Some(word) = switch_word("--steward", &["", "on", "off"], "usage: harness.py --workspace <project folder> --steward [on | off]") else { return };
    if !word.is_empty() {
        save_switch(&steward_path(), word == "on");
    }
    let on = steward_on();
    println!("PROJECT STEWARDSHIP IS {} for {} on this machine: the backlog and review rule [L1-Steward] {}. The switch is kept outside the project, so other machines and other projects are not affected, and a script cannot change it.", if on { "ON" } else { "OFF" }, abspath("."), if on { "is printed in every footer" } else { "is not printed" });
}

pub const PACE_LEVELS: &[&str] = &["autonomous", "milestone", "step"];

pub fn global_pace_path() -> String {
    join(&[&home_dir(), "pace.json"])
}

pub fn pace_path() -> String {
    join(&[&hdir(), "pace.json"])
}

pub fn step_path() -> String {
    join(&[&hdir(), "step.json"])
}

fn read_pace_file(path: &str) -> Option<String> {
    if path.is_empty() || !isfile(path) {
        return None;
    }
    let v = load_json(Path::new(path), json!({}));
    let lvl = v.get("level").and_then(|x| x.as_str()).unwrap_or("").trim().to_lowercase();
    if PACE_LEVELS.contains(&lvl.as_str()) { Some(lvl) } else { None }
}

fn save_pace_file(path: &str, level: &str) {
    if path.is_empty() {
        return;
    }
    makedirs(&dirname(path));
    let _ = save_json(Path::new(path), &json!({"level": level, "at": now()}));
}

/// Global default pace across all projects on this machine (`autonomous` by default).
pub fn global_pace_level() -> String {
    read_pace_file(&global_pace_path()).unwrap_or_else(|| "autonomous".into())
}

/// Explicit per-project pace override on this machine, or `Some("step")` when legacy `step.json` is on.
pub fn project_pace_override() -> Option<String> {
    if hdir().is_empty() {
        return None;
    }
    if let Some(lvl) = read_pace_file(&pace_path()) {
        return Some(lvl);
    }
    if switch_on(step_path()) {
        return Some("step".into());
    }
    None
}

/// Effective pace level for this project: project override if set, else global default (`autonomous`).
pub fn pace_level() -> String {
    project_pace_override().unwrap_or_else(global_pace_level)
}

/// True when the effective pace for this project is `step`.
pub fn step_on() -> bool {
    // Comment (decision): owner 2026-12-12 & 2026-12-26: continuous autonomous pace is the default; step mode is the stop-after-each-request level
    pace_level() == "step"
}

fn pace_desc(level: &str) -> &'static str {
    match level {
        "step" => "the AI stops after each request and names the next step",
        "milestone" => "the AI goes on across slices within the current milestone, then stops once the milestone is verified and committed",
        _ => "continuous unattended pace — the AI goes on through verifiable slices by itself, logs gaps, and stops only for your decisions",
    }
}

/// User-only command: --pace [autonomous | milestone | step | default] [--global].
pub fn pace_cli() {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let global = args.iter().any(|a| a == "--global");
    let i = args.iter().position(|a| a == "--pace").unwrap_or(0);
    let word = if args.len() > i + 1 && !args[i + 1].starts_with("--") {
        args[i + 1].trim().to_lowercase()
    } else {
        String::new()
    };
    let valid = ["", "autonomous", "milestone", "step", "default"];
    if !valid.contains(&word.as_str()) {
        println!("usage: --workspace <project folder> --pace [autonomous | milestone | step | default] [--global]");
        return;
    }
    if global {
        if !word.is_empty() {
            let lvl = if word == "default" { "autonomous" } else { word.as_str() };
            save_pace_file(&global_pace_path(), lvl);
        }
        let g = global_pace_level();
        println!("GLOBAL DEFAULT PACE IS {} on this machine (every project without its own override): {}.", g.to_uppercase(), pace_desc(&g));
        return;
    }
    if !word.is_empty() {
        if word == "default" {
            let _ = std::fs::remove_file(pace_path());
            let _ = std::fs::remove_file(step_path());
        } else {
            save_pace_file(&pace_path(), &word);
            save_switch(&step_path(), word == "step");
        }
    }
    let eff = pace_level();
    let src = match project_pace_override() {
        Some(_) => "project override".to_string(),
        None => format!("inherits global default ({})", global_pace_level()),
    };
    println!(
        "PACE IS {} for {} on this machine ({}): {}. Use --pace default to inherit the global default, or --pace <level> --global to change the global default.",
        eff.to_uppercase(),
        abspath("."),
        src,
        pace_desc(&eff)
    );
}

/// User-only command: --workspace <folder> --step [on | off] (alias for --pace step / default).
pub fn step_cli() {
    let Some(word) = switch_word("--step", &["", "on", "off"], "usage: --workspace <project folder> --step [on | off]") else { return };
    if !word.is_empty() {
        save_switch(&step_path(), word == "on");
        if word == "on" {
            save_pace_file(&pace_path(), "step");
        } else {
            let _ = std::fs::remove_file(pace_path());
        }
    }
    let on = step_on();
    println!("STEP MODE IS {} for {} on this machine (effective pace: {}): {}. The switch is kept outside the project, so other machines and other projects are not affected, and a script cannot change it.", if on { "ON" } else { "OFF" }, abspath("."), pace_level(), if on { "the AI stops after each request and names the next step" } else { "the AI goes on through the backlog by itself and stops only for your decisions" });
}

#[cfg(test)]
mod pace_tests {
    use super::*;
    use crate::engine::{gset, gv};

    #[test]
    fn pace_global_and_project_override() {
        // Comment (invariant): LLM_HARNESS_HOME is the whole process's; without this lock the test took the home from under another one, and both failed now and then
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let base = std::env::temp_dir().join(format!("pace_test_{}", std::process::id()));
        let home = base.join("home");
        let h = base.join("proj_state");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&h).unwrap();

        let prev_home = std::env::var("LLM_HARNESS_HOME").ok();
        let prev_hdir = gv(&HARNESS_DIR);
        unsafe { std::env::set_var("LLM_HARNESS_HOME", &home); }
        gset(&HARNESS_DIR, &h.to_string_lossy());

        // 1. Default global pace is autonomous
        assert_eq!(global_pace_level(), "autonomous");
        assert_eq!(project_pace_override(), None);
        assert_eq!(pace_level(), "autonomous");
        assert!(!step_on());

        // 2. Changing global default propagates to project without override
        save_pace_file(&global_pace_path(), "milestone");
        assert_eq!(global_pace_level(), "milestone");
        assert_eq!(pace_level(), "milestone");

        // 3. Per-project override wins over global default without mutating global
        save_pace_file(&pace_path(), "step");
        assert_eq!(project_pace_override().as_deref(), Some("step"));
        assert_eq!(pace_level(), "step");
        assert!(step_on());
        assert_eq!(global_pace_level(), "milestone");

        // 4. Clearing project override falls back to global default
        let _ = std::fs::remove_file(pace_path());
        assert_eq!(project_pace_override(), None);
        assert_eq!(pace_level(), "milestone");

        // 5. Legacy step.json (on: true) still maps to step
        save_switch(&step_path(), true);
        assert_eq!(project_pace_override().as_deref(), Some("step"));
        assert_eq!(pace_level(), "step");
        assert!(step_on());

        gset(&HARNESS_DIR, &prev_hdir);
        match prev_home {
            Some(v) => unsafe { std::env::set_var("LLM_HARNESS_HOME", v); },
            None => unsafe { std::env::remove_var("LLM_HARNESS_HOME"); },
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}

use crate::session::WorkMode;

pub const SOLO_FETCH_EVERY: i64 = 1800;

pub fn solo_path() -> String {
    join(&[&hdir(), "solo.json"])
}

/// Single-state work_mode from `.llm_harness/git.json` (plus local `seen_commits` from solo.json); with no choice saved, LLM_HARNESS_WORK_MODE (solo or collab) stands in for one.
pub fn solo_state() -> Value {
    if hdir().is_empty() {
        return json!({});
    }
    let mut st = load_json(Path::new(&solo_path()), json!({}));
    if !st.is_object() {
        st = json!({});
    }
    // Comment (decision): work_mode is single-state in git-tracked .llm_harness/git.json so it travels across machines and worktrees; solo.json holds only ephemeral local seen_commits.
    if let Some(m) = st.as_object_mut() {
        m.remove("on");
        m.remove("at");
    }
    if let Some(wm) = work_mode() {
        st["on"] = json!(wm != WorkMode::Collab);
    }
    st
}

/// The step this project is set to, else the one LLM_HARNESS_WORK_MODE names, else None.
pub fn work_mode() -> Option<WorkMode> {
    crate::session::read_work_mode(Path::new(".")).or_else(|| WorkMode::from_word(&env("LLM_HARNESS_WORK_MODE").unwrap_or_default()))
}

/// Whether only the user works here, and on this computer alone: then no run asks GitHub, or compares with its copy, unless told to pull or push.
pub fn one_machine() -> bool {
    // Comment (decision): owner 2026-12-29, about a project on a small board: "the microcontroller project is solo dev and single machine and it still do all that?"
    !hdir().is_empty() && work_mode() == Some(WorkMode::OneMachine)
}

/// True when the user switched solo mode on for this project on this machine.
pub fn solo_on() -> bool {
    // Comment (decision): owner 2026-12-14: git fetches and ssh cost time on every run; a solo user can skip routine upstream checks, but switching modes is always the user's confirmation, never the harness's guess
    truthy(vget(&solo_state(), "on"))
}

/// User-only command: harness.py --workspace <folder> --work-mode [solo | collab], the terminal's form of @WORK_MODE.
pub fn solo_cli() {
    // Comment (decision): owner 2026-12-14: one command with one vocabulary, not --solo on/off beside @WORK_MODE solo/collab; on and off are still taken because the settings menu flips every switch with them
    let Some(word) = switch_word("--work-mode", &["", "one-machine", "solo", "collab"], "usage: harness.py --workspace <project folder> --work-mode [one-machine | solo | collab]") else { return };
    if !word.is_empty() {
        let wm = WorkMode::from_word(&word).unwrap_or(if word == "on" { WorkMode::Solo } else { WorkMode::Collab });
        let _ = crate::session::write_work_mode(Path::new("."), wm);
    }
    let Some(now_is) = work_mode() else {
        println!("WORK MODE IS NOT SET for {} (its git.json): {} (--work-mode <word> here, @WORK_MODE <word> in a script)", abspath("."), WorkMode::WORDS);
        return;
    };
    let (name, what) = match now_is {
        WorkMode::OneMachine => ("ONE MACHINE", "just you, on this computer only: no run asks GitHub anything unless you or a chat pulls or pushes".to_string()),
        WorkMode::Solo => ("SOLO", format!("just you, on several computers: the upstream is checked every {} minutes instead of every minute, and commits pushed from elsewhere while this machine holds unpushed work suggest collaboration mode each time", SOLO_FETCH_EVERY / 60)),
        WorkMode::Collab => ("COLLABORATION", "other people too: the upstream is checked every minute".to_string()),
    };
    println!("WORK MODE IS {} for {} (its git.json): {}. The switch is kept in the project's git-tracked git.json so other machines and worktrees inherit it, and only you change it (here, in the run.cmd menu, or with @WORK_MODE in a script you run or approve).", name, abspath("."), what);
}

/// In solo mode: commits the upstream gained from elsewhere while this machine held unpushed work, not shown yet. -> [{"sha", "who"}, ...].
pub fn solo_foreign_commits() -> Vec<Value> {
    // Comment (decision): owner 2026-12-14: one person may commit under several names and emails, so who committed proves nothing; work done elsewhere at the same time as this machine's (one machine at a time is what solo means) is the sign, shown each time new such commits arrive and hidden right after
    let st = solo_state();
    if !truthy(vget(&st, "on")) || g(&MODE) != "git" || one_machine() {
        return vec![];
    }
    let (rc, up, _) = upstream_ref();
    if rc != 0 {
        return vec![];
    }
    let up = up.trim().to_string();
    let stamps: Vec<i64> = run_git(&["log", "--format=%ct", &format!("{up}..HEAD")]).1.split_whitespace().filter_map(|x| if x.chars().all(|c| c.is_ascii_digit()) { x.parse().ok() } else { None }).collect();
    let Some(since) = stamps.iter().min().copied() else { return vec![] };
    let seen: HashSet<String> = strs(vget(&st, "seen_commits")).into_iter().collect();
    let mut found = vec![];
    for line in run_git(&["log", "--format=%H\t%ct\t%an", &format!("HEAD..{up}")]).1.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() != 3 || parts[1].is_empty() || !parts[1].chars().all(|c| c.is_ascii_digit()) || seen.contains(parts[0]) || parts[1].parse::<i64>().unwrap_or(0) < since {
            continue;
        }
        found.push(json!({"sha": parts[0], "who": parts[2]}));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_bits() {
        *CURRENT_PART.lock().unwrap() = Some("1/2".into());
        assert!(part_unfinished());
        *CURRENT_PART.lock().unwrap() = Some("2/2".into());
        assert!(!part_unfinished());
        *CURRENT_PART.lock().unwrap() = None;
        assert!(!part_unfinished());
    }
}
