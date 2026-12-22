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
        // Comment (compat): workflow_commands.txt formats standing rules as markdown bullets:
        // `- **L1 Rule — `[L1-Scope]`:** `body...``
        if line.starts_with("- **L1 Rule") {
            if let Some(start) = line.find("[L1-") {
                if let Some(rel_end) = line[start..].find(']') {
                    flush(&mut rules, &mut cur_id, &mut cur_lines);
                    let id = line[start..=start + rel_end].to_string();
                    let after = &line[start + rel_end + 1..];
                    let body = after
                        .find(":**")
                        .map(|i| after[i + 3..].trim().trim_matches('`').to_string())
                        .unwrap_or_else(|| after.trim().to_string());
                    rules.push(StandingRule { id, body });
                    continue;
                }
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
    } else if !rules.is_empty() {
        out.push_str(&format!(
            "[L1-Compact] {} unchanged standing rules omitted\n",
            rules.len()
        ));
    }
    out
}

/// Compose the `[L1-Role]` body for an explicit role set (e.g. `["leader", "worker"]`).
///
/// Comment (decision): when `worker` is combined with `leader` or `advisor`, the standalone
/// leader/advisor no-write prefixes ("orchestration-only role (no file reads or writes):" and
/// "read-only epistemic role (zero file writes):") contradict the worker capability and caused
/// hybrid chats to refuse edits (backlog 2026-12-20); strip those prefixes when `worker` is held.
pub fn render_role_rule(roles: &[&str], role_defs: &[(&str, &str)]) -> String {
    let has_worker = roles.iter().any(|r| *r == "worker");
    let parts: Vec<String> = roles
        .iter()
        .filter_map(|role| {
            let body = role_defs.iter().find(|(k, _)| k == role).map(|(_, v)| *v)?;
            let mut text = body.trim().to_string();
            if has_worker && *role == "leader" {
                for prefix in [
                    "orchestration-only role (no file reads or writes): ",
                    "orchestration-only role (no file reads or writes):",
                ] {
                    if let Some(stripped) = text.strip_prefix(prefix) {
                        text = stripped.trim_start().to_string();
                        break;
                    }
                }
            } else if has_worker && *role == "advisor" {
                for prefix in [
                    "read-only epistemic role (zero file writes): ",
                    "read-only epistemic role (zero file writes):",
                ] {
                    if let Some(stripped) = text.strip_prefix(prefix) {
                        text = stripped.trim_start().to_string();
                        break;
                    }
                }
            }
            Some(text)
        })
        .collect();
    let label = roles.join("+");
    let body = if parts.is_empty() {
        "role not defined in workflow_commands.txt".to_string()
    } else {
        parts.join(" | ")
    };
    format!("you hold [{label}]: {body}")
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

    #[test]
    fn hybrid_leader_worker_drops_no_write_clause() {
        let defs = [
            ("leader", "orchestration-only role (no file reads or writes): watch session states and spawn workers"),
            ("advisor", "read-only epistemic role (zero file writes): settle interfaces and @CONTRACT"),
            ("worker", "mutate and verify files inside your write scope (@SCOPE)"),
        ];
        let pure_leader = render_role_rule(&["leader"], &defs);
        assert!(pure_leader.contains("orchestration-only role (no file reads or writes):"));

        let hybrid_lw = render_role_rule(&["leader", "worker"], &defs);
        assert!(!hybrid_lw.contains("no file reads or writes"), "got: {hybrid_lw}");
        assert!(hybrid_lw.contains("watch session states and spawn workers"));
        assert!(hybrid_lw.contains("mutate and verify files inside your write scope"));

        let hybrid_aw = render_role_rule(&["advisor", "worker"], &defs);
        assert!(!hybrid_aw.contains("zero file writes"), "got: {hybrid_aw}");
        assert!(hybrid_aw.contains("settle interfaces and @CONTRACT"));
    }
}
