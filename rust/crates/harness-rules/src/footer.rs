// /llm_harness/rust/crates/harness-rules/src/footer.rs
//! `workflow_commands.txt` `[L1-*]` parser and compact L1 footer renderer.

use crate::contracts::Contract;
use crate::notes::Note;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StandingRule {
    pub id: String,
    pub body: String,
}

/// Parse `[L1-*]` standing rule blocks from `workflow_commands.txt`.
pub fn parse_standing_rules(text: &str) -> Vec<StandingRule> {
    let mut rules = Vec::new();
    let mut cur_id: Option<String> = None;
    let mut cur_lines: Vec<String> = Vec::new();

    let flush = |rules: &mut Vec<StandingRule>, id: &mut Option<String>, lines: &mut Vec<String>| {
        if let Some(name) = id.take() {
            rules.push(StandingRule {
                id: name,
                body: lines.join("\n").trim().to_string(),
            });
            lines.clear();
        }
    };

    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if line.starts_with("[L1-") {
            if let Some(end) = line.find(']') {
                flush(&mut rules, &mut cur_id, &mut cur_lines);
                cur_id = Some(line[..=end].to_string());
                let rest = line[end + 1..].trim();
                if !rest.is_empty() {
                    cur_lines.push(rest.to_string());
                }
                continue;
            }
        }
        if cur_id.is_some() {
            if line.starts_with("## ") {
                flush(&mut rules, &mut cur_id, &mut cur_lines);
            } else {
                cur_lines.push(line.to_string());
            }
        }
    }
    flush(&mut rules, &mut cur_id, &mut cur_lines);
    rules
}

/// Render either a full L1 contract footer (Turn 1 / `@L1_REFRESH`) or a compact summary line.
pub fn render_footer(
    session: &str,
    aim: &str,
    full_l1: bool,
    rules: &[StandingRule],
    notes: &[Note],
    contracts: &[Contract],
) -> String {
    let mut out = String::new();
    out.push_str(&format!("=== THIS SESSION: {session} | aim: {aim} ===\n"));
    for n in notes {
        out.push_str(&format!("=== NOTE {} ({}): {} ===\n", n.id, n.owner, n.body));
    }
    for c in contracts.iter().filter(|c| c.active) {
        out.push_str(&format!(
            "=== CONTRACT {} (by {}, for {}): {} ===\n",
            c.id, c.advisor, c.target_glob, c.body
        ));
    }
    out.push_str("=== L1 CONTRACT ===\n");
    if full_l1 {
        for r in rules {
            out.push_str(&format!("{} {}\n", r.id, r.body));
        }
    } else {
        out.push_str(&format!(
            "[L1-Compact] {} unchanged standing rules omitted\n",
            rules.len()
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_l1_rules_and_renders_full_vs_compact_footer() {
        let src = "[L1-Harness] Always use scripts.\n[L1-Git Gate] Test before commit.\n## Cases\nignored\n";
        let rules = parse_standing_rules(src);
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].id, "[L1-Harness]");

        let full = render_footer("s1", "build rust", true, &rules, &[], &[]);
        assert!(full.contains("[L1-Harness] Always use scripts."));
        let compact = render_footer("s1", "build rust", false, &rules, &[], &[]);
        assert!(compact.contains("[L1-Compact] 2 unchanged standing rules omitted"));
    }
}
