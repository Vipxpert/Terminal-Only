// /llm_harness/rust/crates/harness-core/src/engine/r2/output.rs
// harness.py 6634-6771: how long output is held, the experimental context mode, and paging a run's output under the host's limit (spool, @MORE).

use super::pyutil::*;
use super::stubs::*;
use super::CURRENT_SESSION;
use crate::engine::common::*;
use serde_json::{json, Value};
use std::path::Path;

/// How long a run's output is held before what it has is written (LLM_HARNESS_HOLD_MAX_S overrides it, for tests).
pub fn hold_max_s() -> f64 {
    let v = env_or("LLM_HARNESS_HOLD_MAX_S");
    if v.is_empty() {
        return HOLD_MAX_S;
    }
    v.trim().parse::<f64>().unwrap_or(HOLD_MAX_S)
}

pub const OUTPUT_DEFER: [&str; 2] = ["=== SYNTAX CARD", "=== WORKFLOW AND RULES"];

pub fn experimental_context_path() -> String {
    join(&[&home_dir(), "experimental_context.json"])
}

/// The experimental context mode, OFF by default, switched per machine with --experimental-context on|off (menu 7).
pub fn experimental_context() -> bool {
    // Comment (decision): owner 2026-12-13: still experimental, so not the default; a switch to try it, the classic behaviour otherwise
    if let Some(env) = env("LLM_HARNESS_EXPERIMENTAL_CONTEXT") {
        if !env.is_empty() {
            return matches!(env.to_lowercase().as_str(), "1" | "on" | "true" | "yes");
        }
    }
    let v = load_json(Path::new(&experimental_context_path()), json!({}));
    truthy(vget(&v, "on"))
}

/// User-only command: harness.py --experimental-context [on | off].
pub fn experimental_context_cli() {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let i = args.iter().position(|a| a == "--experimental-context").unwrap_or(0);
    let word = if args.len() > i + 1 && !args[i + 1].starts_with("--") { args[i + 1].to_lowercase() } else { String::new() };
    if !matches!(word.as_str(), "" | "on" | "off") {
        println!("usage: harness.py --experimental-context [on | off]");
        return;
    }
    if !word.is_empty() {
        makedirs(&home_dir());
        let _ = save_json(Path::new(&experimental_context_path()), &json!({"on": word == "on", "at": now()}));
    }
    let on = experimental_context();
    println!(
        "EXPERIMENTAL CONTEXT MODE IS {} on this machine (every project): {}",
        if on { "ON" } else { "OFF" },
        if experimental_context() {
            "agent-mode outputs are held and kept under the host's limit (the brief in parts, results cut for @MORE) and the user's notes print on each prompt's first run"
        } else {
            "the classic behaviour; --experimental-context on tries the new one"
        }
    );
}

pub fn spool_path() -> String {
    let hs = host_session_id();
    let base = if !hs.is_empty() {
        hs
    } else {
        CURRENT_SESSION.lock().unwrap().clone().filter(|s| !s.is_empty()).unwrap_or_else(|| "chat".into())
    };
    let key = regex::Regex::new(r"[^\w.-]+").unwrap().replace_all(&base, "-").into_owned();
    join(&[&home_dir(), "spool", &(key + ".json")])
}

/// One run's output kept under budget (see harness.py page_output). -> (the text to show, the spool left).
pub fn page_output(text: &str, spool: &str, budget: Option<usize>, force: bool, part: bool) -> (String, String) {
    let budget = budget.unwrap_or(OUTPUT_BUDGET) as i64;
    let mut text = text.to_string();
    let mut spool = spool.to_string();
    let mut note_at: Option<usize> = None;
    if clen(&text) as i64 > budget || force {
        let (mut kept, mut moved): (Vec<String>, Vec<String>) = (vec![], vec![]);
        let mut deferring = false;
        for ln in splitlines_keep(&text, true) {
            if ln.starts_with("=== ") {
                deferring = OUTPUT_DEFER.iter().any(|p| ln.starts_with(p));
                if deferring && note_at.is_none() {
                    note_at = Some(kept.len());
                }
            }
            if deferring { moved.push(ln.to_string()) } else { kept.push(ln.to_string()) }
        }
        if !moved.is_empty() {
            let mj = moved.concat();
            // Comment (invariant): a second handshake (menu 1 again, @HANDSHAKE) defers the same sections; the spool keeps one copy, also of a brief part of which is still waiting (2026-12-30: the whole-block comparison queued it whole again)
            spool = crate::engine::r1::tee::drop_had(&mj, &spool, &Default::default(), false) + &spool;
            kept.insert(note_at.unwrap_or(0), format!("=== BRIEF HELD BACK: the syntax card and the workflow ({} characters) would push this output past the host's limit (about 30,000 characters, past which only a short preview reaches you), so they come in parts with your next runs; the standing rules are in this output's footer ===\n", clen(&mj)));
            text = kept.concat();
        }
    }
    let foot = text.rfind("\n=== THIS SESSION:");
    let room = budget - clen(&text) as i64 - 400;
    // Comment (decision): a part rides only on a script run's own footer; a hook command (--new-turn) or a handshake has none, and its output goes elsewhere (the host's hook context)
    if part && !spool.is_empty() && room > 1500 && note_at.is_none() && foot.is_some() {
        let foot = foot.unwrap() + 1;
        let mut p = cprefix(&spool, room as usize).to_string();
        if clen(&p) < clen(&spool) && p.contains('\n') {
            p.truncate(p.rfind('\n').unwrap() + 1);
        }
        spool = spool[p.len()..].to_string();
        // Comment (decision): owner, 2026-12-30 (S-12485 to S-12493): right after a compaction the notes and the session lists came whole twice in a row, since the part riding on a run was put in front of that run's own footer, which prints them again; a riding part this same output already holds is left out
        // Comment (constraint): leader, PM-818: only inside one output, never because an earlier run printed it, since a run the host moved to the background reaches the chat only as "it ended"; what waits for a later run is never shortened
        let p = crate::engine::r1::tee::drop_had(&p, &text, &Default::default(), false);
        if p.trim().is_empty() {
            return (text, spool);
        }
        let head = format!(
            "=== BRIEF, CONTINUED (held back to keep each output under the host's limit; {}) ===\n",
            if !spool.is_empty() { format!("{} characters still come with your next runs", clen(&spool)) } else { "this is its last part".into() }
        );
        text = format!("{}{}{}{}{}", &text[..foot], head, p, if p.ends_with('\n') { "" } else { "\n" }, &text[foot..]);
    }
    (text, spool)
}

pub const MORE_PART: usize = 18000;

/// A finished run's output still over budget after page_output: its results are cut at a line so the footer always arrives whole. -> (the text to show, the cut rest, or None).
pub fn cut_results(text: &str, budget: Option<usize>) -> (String, Option<String>) {
    // Comment (decision): owner 2026-12-13: what changes must reach the chat without relying on it noticing a lost output; past the host's limit Claude Code shows a 2 KB preview of the whole output, footer included, so the results give way instead
    let budget = budget.unwrap_or(OUTPUT_BUDGET) as i64;
    if clen(text) as i64 <= budget {
        return (text.to_string(), None);
    }
    let Some(foot) = text.rfind("\n=== THIS SESSION:") else {
        return (text.to_string(), None);
    };
    let (head, tail) = (&text[..foot + 1], &text[foot + 1..]);
    // Comment (decision): a chat's first run of a prompt carries the full standing rules, about 24,000 characters in the footer alone (a rewound chat's first output reached 86 KB, 2026-12-13); the results then give way entirely rather than push the whole output past the host's limit
    let room = (budget - clen(tail) as i64 - 600).max(0) as usize;
    let mut keep = cprefix(head, room).to_string();
    if keep.contains('\n') {
        keep.truncate(keep.rfind('\n').unwrap() + 1);
    }
    if keep.trim().is_empty() {
        keep = head.split('\n').next().unwrap_or("").to_string() + "\n";
    }
    let rest = head.get(keep.len()..).unwrap_or("").to_string();
    let note = format!("=== OUTPUT CUT: this run's results go on for {} more characters ({} lines), saved for this chat; send @MORE in your next script for the next part (past the host's limit, about 30,000 characters, an output reaches you only as a short preview) ===\n", clen(&rest), rest.matches('\n').count());
    (keep + &note + tail, Some(rest))
}

/// A finished output still over budget once its results are cut: the last standing rules of its footer move to the spool. -> (the text to show, the moved rules or "").
pub fn split_footer_rules(text: &str, budget: Option<usize>) -> (String, String) {
    let budget = budget.unwrap_or(OUTPUT_BUDGET) as i64;
    if clen(text) as i64 <= budget {
        return (text.to_string(), String::new());
    }
    let foot = text.rfind("\n=== THIS SESSION:");
    let from = foot.unwrap_or(0);
    let start = text[from..].find("\n=== L1 CONTRACT").map(|i| i + from);
    let (Some(_), Some(start)) = (foot, start) else {
        return (text.to_string(), String::new());
    };
    let body = text[start + 1..].find('\n').map(|i| i + start + 1 + 1).unwrap_or(0);
    let end = text[body..].find("\n=== ").map(|i| i + body + 1).unwrap_or(text.len());
    let mut lines: Vec<&str> = splitlines_keep(&text[body..end], true);
    let over = clen(text) as i64 - budget + 400;
    let mut moved: Vec<&str> = vec![];
    while lines.len() > 3 && (moved.iter().map(|l| clen(l)).sum::<usize>() as i64) < over {
        moved.insert(0, lines.pop().unwrap());
    }
    if moved.is_empty() {
        return (text.to_string(), String::new());
    }
    let late = moved.concat();
    let note = format!("=== RULES CONTINUED: the last {} standing rule line(s) ({} characters) did not fit under the host's limit; they lead your next run's output (BRIEF, CONTINUED): read them before acting ===\n", moved.len(), clen(&late));
    (format!("{}{}{}{}", &text[..body], lines.concat(), note, &text[end..]), "=== STANDING RULES, CONTINUED (the end of the L1 CONTRACT above) ===\n".to_string() + &late)
}

/// @MORE: the next part, up to MORE_PART characters at a line, of the results cut_results saved for this chat.
pub fn print_more() {
    let path = spool_path();
    let mut data = load_json(Path::new(&path), json!({}));
    if !data.is_object() {
        data = json!({});
    }
    let out = more_part(&mut data);
    let _ = save_json(Path::new(&path), &data);
    println!("{}", out.strip_suffix('\n').unwrap_or(&out));
}

/// What @MORE prints, from this chat's saved spool data, which it updates to what is left.
pub fn more_part(data: &mut Value) -> String {
    use crate::engine::r1::tee::{drop_had, seen_parts};
    let at_line = |s: &str, n: usize| {
        let mut p = cprefix(s, n).to_string();
        if clen(&p) < clen(s) && p.contains('\n') {
            p.truncate(p.rfind('\n').unwrap() + 1);
        }
        p
    };
    // Comment (decision): owner, 2026-12-30: one @MORE gave PM-631 whole several times, and 385814 characters of old cut results waited while the rules the chat needed stayed behind them; what the chat was given whole since its last full rules print is left out, and the rules, notes and goal still held back come first
    let seen = seen_parts(data);
    // Comment (constraint): leader, PM-818: a part is left out only as a repeat inside this @MORE's own output, or when the chat is known to have read it (note_printed); what waits for a later @MORE is never shortened
    let more = vtext(vget(data, "more"));
    // Comment (constraint): a held brief (the syntax card, the workflow) leads the held text with no heading and keeps riding on the runs' footers as before (brief_size_held_output); the rules, notes and footer lines moved on follow under their heading lines, and only those come first here
    let all = vtext(vget(data, "text"));
    let at = ["=== FOOTER, CONTINUED", "=== STANDING RULES, CONTINUED"].iter().filter_map(|h| if all.starts_with(h) { Some(0) } else { all.find(&format!("\n{h}")).map(|i| i + 1) }).min().unwrap_or(all.len());
    let brief = all[..at].to_string();
    let held = all[at..].to_string();
    let (mut out, mut room, mut given) = (String::new(), MORE_PART, String::new());
    if !held.is_empty() {
        let h = at_line(&held, MORE_PART);
        let left = held[h.len()..].to_string();
        given = drop_had(&h, "", &seen, true);
        if !given.trim().is_empty() {
            out.push_str(&format!(
                "\n=== BRIEF, CONTINUED (held back to keep each output under the host's limit, and given before the cut results; {}) ===\n{}{}",
                if !left.is_empty() { format!("{} characters still come with your next runs", clen(&left)) } else { "this is its last part".into() },
                given,
                if given.ends_with('\n') { "" } else { "\n" }
            ));
        }
        room = room.saturating_sub(clen(&h));
        data["text"] = Value::String(brief + &left);
    }
    if more.is_empty() {
        data["more"] = Value::String(String::new());
        out.push_str("\n=== MORE: nothing waits; no run's results were cut ===\n");
        return out;
    }
    let part = if room >= 2000 { at_line(&more, room) } else { String::new() };
    let left = more[part.len()..].to_string();
    data["more"] = Value::String(left.clone());
    let part = drop_had(&part, &given, &seen, true);
    out.push_str(&format!(
        "\n=== MORE ({}) ===\n{}\n",
        if !left.is_empty() { format!("{} characters still wait: send @MORE again", clen(&left)) } else { "this is the last part".into() },
        part.trim_end_matches('\n')
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // r2/output.rs compared the whole deferred brief with the spool, so a brief deferred again while part of an earlier copy still waited was queued whole once more
    #[test]
    fn a_brief_deferred_again_queues_only_what_does_not_wait_yet() {
        let text = "=== RUN ===\n=== SYNTAX CARD\n  @PROBE one\n[L1-A] a\n[L1-B] b\n=== THIS SESSION: s ===\n";
        let (_, spool) = page_output(text, "[L1-B] b\n", Some(40), false, true);
        assert_eq!(spool.matches("[L1-B] b").count(), 1, "{spool}");
        assert!(spool.contains("[L1-A] a") && spool.contains("@PROBE one"), "{spool}");
    }

    #[test]
    fn page_output_moves_brief_and_feeds_parts() {
        let big = "x".repeat(30);
        let text = format!("head\n=== SYNTAX CARD\n{big}\n=== THIS SESSION: s\n");
        let (shown, spool) = page_output(&text, "", Some(40), false, true);
        assert!(shown.contains("=== BRIEF HELD BACK"));
        assert!(spool.starts_with("=== SYNTAX CARD\n"));
        let text2 = "a\n=== THIS SESSION: s\n";
        let (shown2, spool2) = page_output(text2, "one\ntwo\n", Some(5000), false, true);
        assert!(shown2.starts_with("a\n=== BRIEF, CONTINUED (held back to keep each output under the host's limit; this is its last part) ===\none\ntwo\n=== THIS SESSION"));
        assert_eq!(spool2, "");
    }

    #[test]
    fn cut_results_keeps_footer() {
        let text = format!("{}\n=== THIS SESSION: s\nfoot\n", "r\n".repeat(500));
        let (shown, rest) = cut_results(&text, Some(700));
        assert!(shown.ends_with("=== THIS SESSION: s\nfoot\n"));
        assert!(shown.contains("=== OUTPUT CUT"));
        assert!(rest.unwrap().len() > 0);
        assert_eq!(cut_results("short", Some(700)).1, None);
    }

    #[test]
    fn split_footer_rules_moves_last_lines() {
        let rules: String = (0..10).map(|i| format!("[L1-{i}] {}\n", "y".repeat(50))).collect();
        let text = format!("res\n=== THIS SESSION: s\n=== L1 CONTRACT (x) ===\n{rules}=== END ===\n");
        let (shown, late) = split_footer_rules(&text, Some(500));
        assert!(shown.contains("=== RULES CONTINUED"));
        assert!(late.starts_with("=== STANDING RULES, CONTINUED"));
        assert!(late.contains("[L1-9]"));
    }

    #[test]
    fn print_more_pages_cut_output_and_drains_spool() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let base = std::env::temp_dir().join(format!("more_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let prev_home = std::env::var("LLM_HARNESS_HOME").ok();
        let prev_sid = std::env::var("LLM_HARNESS_HOST_SESSION").ok();
        unsafe {
            std::env::set_var("LLM_HARNESS_HOME", &base);
            std::env::set_var("LLM_HARNESS_HOST_SESSION", "more-unit-sid");
        }

        let sp = spool_path();
        makedirs(&dirname(&sp));
        let big: String = (0..600).map(|i| format!("line-{i:04} {}\n", "z".repeat(40))).collect();
        let _ = save_json(Path::new(&sp), &json!({"more": big}));

        // First @MORE drains one MORE_PART chunk and leaves remainder in spool
        print_more();
        let after1 = load_json(Path::new(&sp), json!({}));
        let rem1 = after1.get("more").and_then(|v| v.as_str()).unwrap_or("");
        assert!(!rem1.is_empty() && rem1.len() < big.len(), "expected partial drain: {} vs {}", rem1.len(), big.len());

        // Subsequent @MORE calls drain the spool completely
        let mut guard = 0;
        while !load_json(Path::new(&sp), json!({})).get("more").and_then(|v| v.as_str()).unwrap_or("").is_empty() && guard < 10 {
            print_more();
            guard += 1;
        }
        assert_eq!(load_json(Path::new(&sp), json!({})).get("more").and_then(|v| v.as_str()).unwrap_or(""), "");

        match prev_home {
            Some(v) => unsafe { std::env::set_var("LLM_HARNESS_HOME", v); },
            None => unsafe { std::env::remove_var("LLM_HARNESS_HOME"); },
        }
        match prev_sid {
            Some(v) => unsafe { std::env::set_var("LLM_HARNESS_HOST_SESSION", v); },
            None => unsafe { std::env::remove_var("LLM_HARNESS_HOST_SESSION"); },
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
