// /llm_harness/rust/crates/harness-core/src/engine/r4b/cases.rs
// harness.py 24107-24303: cases (the L1 Case lines, their signals and index), the syntax card cut into entries, a case's or a rule's named syntax, auto-opened cases, and @HELP.

use super::stubs::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use crate::engine::r3::*;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::LazyLock;

fn rules_text_or_file(rules_text: Option<&str>) -> Option<String> {
    match rules_text {
        Some(t) => Some(t.to_string()),
        None => std::fs::read_to_string(g(&RULES_PATH)).ok(),
    }
}

/// [(name, parent, trigger, body)] from the '- **L1 Case ... `[name]` (parent) when <trigger>:** `<body>`' lines of workflow_commands.txt.
pub fn l1_cases(rules_text: Option<&str>) -> Vec<(String, String, String, String)> {
    // Comment (decision): owner 2026-12-19: a condition the harness decides by itself (a footer state it computed) is never shown to the AI as words to report; a case that only signals open has no 'when' part, so its trigger is '' and it is offered nowhere
    static RX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^- \*\*L1 Case\W*\[([\w-]+)\]`?\s*\(([\w-]+)(?:;\s*(?:opens|closes) on:[^;)]*)*\)(?:\s+when (.+?))?:\*\*\s*`(.*)`\s*$").unwrap());
    let Some(text) = rules_text_or_file(rules_text) else { return vec![] };
    RX.captures_iter(&text).map(|c| (c[1].to_lowercase(), c[2].to_lowercase(), c.get(3).map(|m| m.as_str()).unwrap_or("").trim().to_string(), c[4].trim().to_string())).collect()
}

/// {case: [signals]} from the '; opens on: <signal>, ...' part of a case line's parenthesis, in file order.
pub fn case_signals(rules_text: Option<&str>) -> Vec<(String, Vec<String>)> {
    case_marks(rules_text, "opens on:")
}

/// {case: [signals]} from the '; closes on: <signal>, ...' part: the facts that prove a case's last step is done, so the harness takes it back to its condition by itself.
pub fn case_closes(rules_text: Option<&str>) -> Vec<(String, Vec<String>)> {
    case_marks(rules_text, "closes on:")
}

/// {case: [signals]} from one marked part ('opens on:' or 'closes on:') of a case line's parenthesis, in file order.
fn case_marks(rules_text: Option<&str>, mark: &str) -> Vec<(String, Vec<String>)> {
    static RX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^- \*\*L1 Case\W*\[([\w-]+)\]`?\s*\([\w-]+;([^)]*)\)").unwrap());
    let Some(text) = rules_text_or_file(rules_text) else { return vec![] };
    let mut out: Vec<(String, Vec<String>)> = vec![];
    for c in RX.captures_iter(&text) {
        let name = c[1].to_lowercase();
        let Some(part) = c[2].split(';').find_map(|p| p.trim().strip_prefix(mark)) else { continue };
        let sigs: Vec<String> = part.split(',').map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect();
        match out.iter_mut().find(|(n, _)| *n == name) {
            Some(e) => e.1 = sigs,
            None => out.push((name, sigs)),
        }
    }
    out
}

/// The one footer line that names every top-level case by its trigger.
pub fn case_index(cases: &[(String, String, String, String)]) -> String {
    // Comment (decision): the owner's design (2026-12-06): rules that matter only in some situations are listed as 'when <trigger>' with a name, and the body (with its own sub-cases, so expansion can go in stages) prints only on @HELP CASE <name>; a long rule whose clauses are hidden by a brief or by compact L1 was the reason features like @UNCLAIM and the review playbook went unused
    let top: Vec<String> = cases.iter().filter(|(_, p, t, _)| p == "top" && !t.is_empty()).map(|(n, _, t, _)| format!("{n}: {t}")).collect();
    if top.is_empty() { String::new() } else { format!("when one of these holds, first send @HELP CASE <name> and follow what it prints (a case may list sub-cases the same way): {}", top.join(" | ")) }
}

// Comment (decision): commands every chat already uses (the [L1-Syntax] reads, the script frame and @RUN) are left out of a case's syntax, or a case that only says "never ... in @RUN" would print @RUN's card line
pub const SYNTAX_LINE_DIRECTIVES: &[&str] = &["@PROBE", "@XREF", "@GREP", "@HELP", "@SCRIPT", "@SESSION", "@WORKSPACE", "@RUN", "@SCOPE", "@FILE", "@HUNK", "@NEW_FILE", "@GIT_COMMIT"];

/// What the working set holds of one kind since the last full rules print ([] without a session).
pub fn working_set_get(kind: &str) -> Vec<String> {
    let cs = CURRENT_SESSION.lock().unwrap().clone().unwrap_or_default();
    if cs.is_empty() || g(&HARNESS_DIR).is_empty() {
        return vec![];
    }
    strs(vget(vget(vget(&load_json(Path::new(&sessions_path()), json!({})), &cs), "working_set"), kind))
}

fn names_in(s: &str) -> BTreeSet<String> {
    static RX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"@[A-Z][A-Z_0-9]*").unwrap());
    RX.find_iter(s).map(|m| m.as_str().to_string()).collect()
}

/// A card line's command part: before the first run of two or more spaces that is followed by a description (not by another command).
// Comment (workaround): regex crate has no lookaround; was re.split(r"\s{2,}(?![\s@])", s, maxsplit=1)[0]
fn command_part(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < c.len() {
        if c[i].is_whitespace() {
            let mut j = i;
            while j < c.len() && c[j].is_whitespace() {
                j += 1;
            }
            if j - i >= 2 && j < c.len() && c[j] != '@' {
                return c[..i].iter().collect();
            }
            i = j;
        } else {
            i += 1;
        }
    }
    s.to_string()
}

/// The syntax card cut into entries [(directives, lines)].
pub fn card_entries(shell: &str) -> Vec<(BTreeSet<String>, Vec<String>)> {
    push_capture();
    print_card(shell, &abspath("."));
    let text = pop_capture();
    let mut entries: Vec<(BTreeSet<String>, Vec<String>)> = vec![];
    for ln in text.split('\n') {
        let s = ln.trim();
        let names = if s.starts_with('(') { names_in(s) } else { BTreeSet::new() };
        if s.starts_with('@') || !names.is_empty() {
            let head = if !names.is_empty() { s.to_string() } else { command_part(s) };
            entries.push((names_in(&head), vec![ln.to_string()]));
        } else if ln.starts_with("  ") && !entries.is_empty() {
            entries.last_mut().unwrap().1.push(ln.to_string());
        } else {
            entries.push((BTreeSet::new(), vec![]));
        }
    }
    entries
}

/// The syntax-card lines for these directives, each entry once and in card order.
pub fn help_lines(keys: &[String], shell: &str) -> Vec<String> {
    card_entries(shell).into_iter().filter(|(n, _)| keys.iter().any(|k| n.contains(k))).flat_map(|(_, l)| l).collect()
}

/// After a case or a rule printed in full: the syntax of the commands it names, each once per rules window.
pub fn print_named_syntax(text: &str, shell: &str) {
    // Comment (decision): the owner's design (2026-12-08): a chat should meet a command where a situation calls for it, not in a list of every command; the [L1-Syntax] commands and the script frame are always in view, so they are left out
    static RX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"@[A-Z][A-Z_0-9]*").unwrap());
    let all: Vec<&str> = DIRECTIVES.split_whitespace().collect();
    let mut named: Vec<String> = vec![];
    for m in RX.find_iter(text) {
        let d = m.as_str();
        if !named.iter().any(|x| x == d) && all.contains(&d) && !SYNTAX_LINE_DIRECTIVES.contains(&d) {
            named.push(d.to_string());
        }
    }
    if named.is_empty() {
        return;
    }
    let entries = card_entries(shell);
    // Comment (invariant): only a command with a card line of its own can be printed or named as printed; @PLAYBOOK, @ASK_USER and the like have none (the text naming them shows their use, @HELP KB and @HELP PLAYBOOK list theirs), and naming them as already printed sent a chat looking for syntax it never saw
    let carded: BTreeSet<String> = entries.iter().flat_map(|(n, _)| n.iter().cloned()).collect();
    named.retain(|d| carded.contains(d));
    // Comment (decision): kept per rules window, not per chat: a full rules print (a new prompt window or a compaction) empties the working set, and that is exactly when the syntax has to come back
    let shown = working_set_get("syntax");
    let new: Vec<String> = named.iter().filter(|d| !shown.contains(d)).cloned().collect();
    let lines: Vec<String> = entries.iter().filter(|(n, _)| new.iter().any(|d| n.contains(d))).flat_map(|(_, l)| l.clone()).collect();
    if !lines.is_empty() {
        println!("  syntax of the commands named above (printed once per rules window):");
        println!("{}", lines.join("\n"));
        let _ = working_set_add("syntax", &new);
    }
    let seen: Vec<String> = named.iter().filter(|d| shown.contains(d)).cloned().collect();
    if !seen.is_empty() {
        println!("  syntax already printed in this rules window: {} (@HELP <name> prints one again)", seen.join(" "));
    }
}

/// @HELP CASE [name]: one case's full text, the syntax of the commands it names and the triggers of its sub-cases, or the list of top-level cases.
pub fn print_case(name: &str, shell: Option<&str>) {
    let cases = l1_cases(None);
    if name.is_empty() {
        let idx = case_index(&cases);
        println!("\n=== CASES ===\n  {}", if idx.is_empty() { "no cases in workflow_commands.txt".to_string() } else { idx });
        return;
    }
    let Some(hit) = cases.iter().find(|c| c.0 == name.to_lowercase()).cloned() else {
        let names: Vec<String> = cases.iter().map(|c| c.0.clone()).collect();
        println!("\n=== CASE {name} ===\n  no such case; cases: {}", if names.is_empty() { "none".to_string() } else { names.join(", ") });
        return;
    };
    println!("\n=== CASE {}: {} ===\n  {}", hit.0, if hit.2.is_empty() { "opened by the harness".to_string() } else { format!("when {}", hit.2) }, hit.3);
    let _ = working_set_add("cases", &[hit.0.clone()]);
    print_named_syntax(&hit.3, shell.unwrap_or(""));
    let kids: Vec<String> = cases.iter().filter(|(_, p, t, _)| *p == hit.0 && !t.is_empty()).map(|(n, _, t, _)| format!("{n}: {t}")).collect();
    if !kids.is_empty() {
        println!("  sub-cases (when one holds, send @HELP CASE <name>): {}", kids.join(" | "));
    }
}

/// After the footer: open each case whose 'opens on' signals hold and that is not open in this rules window yet.
pub fn cases_auto_open(state: &Value) {
    // Comment (decision): owner 2026-12-12 ("the AI doesn't hold the decision"): a case waited for the AI to send @HELP CASE even where the harness could tell it applied; a case line may now name signals of the signal table, and the harness opens it while one holds; the working set keeps it open until the next full rules print, so it prints once per rules window and comes back after a compaction
    let cs = CURRENT_SESSION.lock().unwrap().clone().unwrap_or_default();
    if cs.is_empty() || g(&HARNESS_DIR).is_empty() {
        return;
    }
    let sigs = case_signals(None);
    if sigs.is_empty() {
        return;
    }
    let opened = working_set_get("cases");
    for (name, conds) in sigs {
        if opened.contains(&name) {
            continue;
        }
        let why = brief_reason(&conds.iter().map(String::as_str).collect::<Vec<_>>());
        if why.is_empty() {
            continue;
        }
        println!("\n  [CASE OPENED] the harness opened case {name}, since {why}; it prints once per rules window (@HELP CASE {name} prints it again)");
        ctx("case", &name, "opened", &why);
        let shell = machine_shell(vget(state, "shell").as_str().filter(|s| !s.is_empty()));
        print_case(&name, Some(&shell));
    }
}

/// @HELP <directive>: the syntax-card lines for one directive, taken from the card itself so the two never disagree.
pub fn print_help(name: &str, shell: &str) {
    let n = name.trim();
    let key = format!("@{}", n.trim_start_matches('@').to_uppercase());
    if key == "@" {
        println!("\n=== HELP: what it covers ===\n  @HELP COMMANDS (every directive) | @HELP <directive> (its syntax, e.g. @HELP PROBE) | @HELP SCRIPT (the script format) | @HELP L1-<rule> (one standing rule in full, e.g. @HELP L1-Debug) | @HELP CASE [name] (a situational rule and its sub-cases) | @HELP LANGUAGES | @HELP KB <words> | @HELP PLAYBOOK [name] | @HELP SESSIONS | @HELP HISTORY [session]");
        return;
    }
    let re = |p: &str| Regex::new(p).unwrap();
    if let Some(c) = re(r"(?is)^@?kb(?:\s+(.*))?$").captures(n) {
        return print_kb(c.get(1).map(|m| m.as_str()).unwrap_or(""));
    }
    if let Some(c) = re(r"(?is)^@?playbook(?:\s+(.*))?$").captures(n) {
        return print_playbook(c.get(1).map(|m| m.as_str()).unwrap_or(""));
    }
    if let Some(c) = re(r"(?is)^@?case(?:\s+([\w-]+))?\s*$").captures(n) {
        return print_case(c.get(1).map(|m| m.as_str()).unwrap_or(""), Some(shell));
    }
    if let Some(c) = re(r"(?is)^@?tags?(?:\s+(.+?))?\s*$").captures(n) {
        return print_tag(c.get(1).map(|m| m.as_str()).unwrap_or(""));
    }
    if let Some(c) = re(r"(?is)^@?sessions\s+tree(?:\s+(\S+))?\s*$").captures(n) {
        return sessions_tree_listing(c.get(1).map(|m| m.as_str()));
    }
    if re(r"(?is)^@?sessions\s*$").is_match(n) {
        return sessions_listing();
    }
    if let Some(c) = re(r"(?is)^@?history(?:\s+(.*))?$").captures(n) {
        return history_listing(c.get(1).map(|m| m.as_str()).unwrap_or(""));
    }
    if key.starts_with("@L1-") {
        let rx = re(r"(?m)^- \*\*L1 Rule\W*(\[[^\]]+\])`?\s*(?:\(([\w-]+)\))?[`:*\s]*(.*)$");
        let text = std::fs::read_to_string(g(&RULES_PATH)).unwrap_or_default();
        let hits: Vec<String> = rx.captures_iter(&text).filter(|c| c[1].trim_matches(|ch| ch == '[' || ch == ']').to_uppercase() == key[1..]).map(|c| c[3].to_string()).collect();
        println!("\n=== HELP: {} (full rule) ===", &key[1..]);
        println!("  {}", hits.first().map(|b| b.trim().trim_matches('`').trim().to_string()).unwrap_or_else(|| "no such rule in workflow_commands.txt".into()));
        if let Some(b) = hits.first() {
            print_named_syntax(b, shell);
        }
        return;
    }
    if key == "@LANGUAGES" {
        return print_languages();
    }
    if key == "@COMMANDS" {
        println!("\n=== HELP: all commands ===\n  {}\n  syntax of any one: @HELP <name>", DIRECTIVES.split_whitespace().collect::<Vec<_>>().join(" "));
        return;
    }
    // Comment (decision): antigravity trial 2026-12-13: a chat asked for swarm help found no @SWARM directive and pieced the entry point together by guessing; the topic gives the leader's whole path
    if key == "@SWARM" {
        println!("\n=== HELP: SWARM (a leader chat opening headless workers; auto-shell, git mode) ===");
        println!("  1. @DESK --session-role <this session> leader   the user answers y in the desk tab; a session that holds files takes leader+worker, since a pure leader holds none");
        println!("  2. @DESK --trust <this session>       the user answers y in the desk tab; workers run under that trust");
        println!("  3. the host must pass its check: @DESK --swarm-hosts <host> installs, signs in and checks it");
        println!("  4. @SPLIT <worker> | <aim> | <paths, comma-separated, or empty> | <brief> | run <host>[:<model>]");
        println!("     hosts: {}; each worker gets its own worktree, branch and watcher window", CONFORMANCE_HOSTS.keys().cloned().collect::<Vec<_>>().join(", "));
        println!("  5. @MESSAGE <worker> | <text>         wakes a worker whose run has ended; @WAIT_MSG last | <secs> waits for its answer");
        println!("  6. @BRAKE <worker> | <reason>         pauses it; @BRAKE <worker> | resume resumes it; @BRAKE <worker> | model <model> goes on with another model (default = the host's own; not for antigravity)");
        println!("  7. @SESSION_END <worker>              closes it (| discard drops what its branch holds)");
        println!("  a worker that died before claiming its session: the [WORKER NOT RESUMED] or [NOT SENT] line shows its log's last lines");
        return;
    }
    // Comment (decision): a line used to match when it merely mentioned the directive, so @HELP LIST_RECURSIVE printed @ATTACH's line; a line now belongs to the directives in its command part (card_entries)
    let out = help_lines(&[key.clone()], shell);
    println!("\n=== HELP: {key} ===");
    println!("{}", if out.is_empty() { format!("  no directive named {key} in this workspace's mode -> @HELP COMMANDS lists every directive") } else { out.join("\n") });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_bits() {
        let t = "- **L1 Case \u{2014} `[plan]` (top) when a task needs a plan:** `do x @UNCLAIM`\n- **L1 Case \u{2014} `[deep]` (plan) when deep:** `y`\n- **L1 Case \u{2014} `[auto]` (top; opens on: idle-loop, deadlock):** `z`\n";
        let c = l1_cases(Some(t));
        assert_eq!(c[0], ("plan".into(), "top".into(), "a task needs a plan".into(), "do x @UNCLAIM".into()));
        assert_eq!(c[2].2, "");
        assert_eq!(case_signals(Some(t)), vec![("auto".to_string(), vec!["idle-loop".to_string(), "deadlock".into()])]);
        assert_eq!(case_index(&c), "when one of these holds, first send @HELP CASE <name> and follow what it prints (a case may list sub-cases the same way): plan: a task needs a plan");
        assert_eq!(command_part("@PROBE /f | Lines   read lines"), "@PROBE /f | Lines");
        assert_eq!(command_part("@A x  @B y  desc"), "@A x  @B y");
        assert_eq!(command_part("@A only"), "@A only");
    }
}
