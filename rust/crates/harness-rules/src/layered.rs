// /llm_harness/rust/crates/harness-rules/src/layered.rs
//! Layered-rule state machine (`@RULE_GO`) with snapshot-resolved grouped aspects,
//! multi-match selection, and cross-skill fan-out without clobbering deeper open cursors.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExitTarget {
    Next,
    Back,
    First,
    Discard,
    Named(String),
    /// Cross-skill or same-skill fan-out (`skill/rule#layer`).
    FanOut(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleExit {
    pub aspect: Option<String>,
    pub condition: String,
    pub target: ExitTarget,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleLayer {
    pub name: String,
    pub text: String,
    pub exits: Vec<RuleExit>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayeredRule {
    pub id: String,
    pub layers: Vec<RuleLayer>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayeredState {
    /// Active layer index per rule id (`0` = waiting/trigger layer).
    pub cursors: BTreeMap<String, usize>,
    pub discarded: Vec<String>,
}

/// Snapshot of numbered options for a grouped aspect before any cursor moves in a script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AspectOption {
    pub option_num: usize,
    pub rule_id: String,
    pub exit: RuleExit,
}

impl LayeredState {
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create layered state dir: {e}"))?;
        }
        let body = serde_json::to_string_pretty(self)
            .map_err(|e| format!("cannot serialize layered state: {e}"))?;
        fs::write(path, body).map_err(|e| format!("cannot write layered state: {e}"))
    }

    /// Record a `@RULE_GO <target> <idx[, idx...]> [| <why>]` transition in persistent cursor state.
    pub fn record_rule_go(&mut self, spec: &str) -> String {
        let head = spec.split('|').next().unwrap_or(spec).trim();
        let mut parts = head.splitn(2, char::is_whitespace);
        let target = parts.next().unwrap_or("").trim();
        let rest = parts.next().unwrap_or("").trim();
        let indices: Vec<usize> = rest
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter_map(|t| t.trim().parse::<usize>().ok())
            .collect();
        if target.is_empty() {
            return "empty @RULE_GO".to_string();
        }
        if indices.is_empty() {
            let next = self.cursor(target) + 1;
            self.cursors.insert(target.to_string(), next);
            return format!("{target} -> layer {next}");
        }
        let mut moved = Vec::new();
        for idx in indices {
            let key = if moved.is_empty() {
                target.to_string()
            } else {
                format!("{target}#{idx}")
            };
            let prev = self.cursor(&key);
            // Never clobber an already deeper open cursor.
            let next = prev.max(idx);
            self.cursors.insert(key.clone(), next);
            moved.push(format!("{key}={next}"));
        }
        moved.join(", ")
    }

    pub fn cursor(&self, rule_id: &str) -> usize {
        self.cursors.get(rule_id).copied().unwrap_or(0)
    }

    /// Snapshot all currently waiting exits sharing `aspect` (1-based option numbering).
    pub fn snapshot_aspect(&self, rules: &[LayeredRule], aspect: &str) -> Vec<AspectOption> {
        let mut opts = Vec::new();
        for rule in rules {
            if self.discarded.contains(&rule.id) {
                continue;
            }
            let cur = self.cursor(&rule.id);
            let Some(layer) = rule.layers.get(cur) else {
                continue;
            };
            for ex in &layer.exits {
                if ex.aspect.as_deref() == Some(aspect) {
                    opts.push(AspectOption {
                        option_num: opts.len() + 1,
                        rule_id: rule.id.clone(),
                        exit: ex.clone(),
                    });
                }
            }
        }
        opts
    }

    /// Resolve one or more 1-based option numbers against a pre-captured aspect snapshot,
    /// so opening option 1 never shifts option 2's index mid-script.
    pub fn apply_aspect_choices(
        &mut self,
        rules: &[LayeredRule],
        aspect: &str,
        choices: &[usize],
    ) -> Result<Vec<String>, String> {
        let snap = self.snapshot_aspect(rules, aspect);
        let mut moved = Vec::new();
        for &n in choices {
            let opt = snap
                .iter()
                .find(|o| o.option_num == n)
                .ok_or_else(|| format!("aspect '{aspect}' has no option {n}"))?;
            self.apply_target(rules, &opt.rule_id, &opt.exit.target)?;
            moved.push(opt.rule_id.clone());
        }
        Ok(moved)
    }

    /// Apply a single exit target to `rule_id`. Fan-out targets open their target rules
    /// without clobbering any rule already open at a deeper layer.
    pub fn apply_target(
        &mut self,
        rules: &[LayeredRule],
        rule_id: &str,
        target: &ExitTarget,
    ) -> Result<(), String> {
        let rule = rules
            .iter()
            .find(|r| r.id == rule_id)
            .ok_or_else(|| format!("unknown rule '{rule_id}'"))?;
        let cur = self.cursor(rule_id);
        match target {
            ExitTarget::Next => {
                let next = (cur + 1).min(rule.layers.len().saturating_sub(1));
                self.cursors.insert(rule_id.to_string(), next);
            }
            ExitTarget::Back => {
                self.cursors.insert(rule_id.to_string(), cur.saturating_sub(1));
            }
            ExitTarget::First => {
                self.cursors.insert(rule_id.to_string(), 0);
            }
            ExitTarget::Discard => {
                self.cursors.remove(rule_id);
                if !self.discarded.contains(&rule_id.to_string()) {
                    self.discarded.push(rule_id.to_string());
                }
            }
            ExitTarget::Named(layer_name) => {
                let idx = rule
                    .layers
                    .iter()
                    .position(|l| l.name == *layer_name)
                    .ok_or_else(|| format!("rule '{rule_id}' has no layer '{layer_name}'"))?;
                self.cursors.insert(rule_id.to_string(), idx);
            }
            ExitTarget::FanOut(targets) => {
                for spec in targets {
                    let (tid, tlayer) = match spec.split_once('#') {
                        Some((r, l)) => (r.trim(), Some(l.trim())),
                        None => (spec.trim(), None),
                    };
                    let Some(target_rule) = rules.iter().find(|r| r.id == tid) else {
                        continue;
                    };
                    let want_idx = match tlayer {
                        Some(lname) => target_rule
                            .layers
                            .iter()
                            .position(|l| l.name == lname)
                            .unwrap_or(1.min(target_rule.layers.len().saturating_sub(1))),
                        None => 1.min(target_rule.layers.len().saturating_sub(1)),
                    };
                    let existing = self.cursor(tid);
                    // Never clobber a rule already open at a deeper layer.
                    if existing < want_idx {
                        self.cursors.insert(tid.to_string(), want_idx);
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_multi_match_aspect_snapshot_and_preserves_deeper_fanout() {
        let rules = vec![
            LayeredRule {
                id: "case/done".into(),
                layers: vec![
                    RuleLayer {
                        name: "trigger".into(),
                        text: "".into(),
                        exits: vec![RuleExit {
                            aspect: Some("user-intent".into()),
                            condition: "user says wrap up".into(),
                            target: ExitTarget::FanOut(vec!["wrap/review#open".into(), "wrap/push#open".into()]),
                        }],
                    },
                    RuleLayer {
                        name: "open".into(),
                        text: "review".into(),
                        exits: vec![],
                    },
                ],
            },
            LayeredRule {
                id: "case/advisor".into(),
                layers: vec![
                    RuleLayer {
                        name: "trigger".into(),
                        text: "".into(),
                        exits: vec![RuleExit {
                            aspect: Some("user-intent".into()),
                            condition: "user says UI feels off".into(),
                            target: ExitTarget::Next,
                        }],
                    },
                    RuleLayer {
                        name: "open".into(),
                        text: "advisor".into(),
                        exits: vec![],
                    },
                ],
            },
            LayeredRule {
                id: "wrap/review".into(),
                layers: vec![
                    RuleLayer { name: "trigger".into(), text: "".into(), exits: vec![] },
                    RuleLayer { name: "open".into(), text: "do review".into(), exits: vec![] },
                    RuleLayer { name: "deep".into(), text: "deep review".into(), exits: vec![] },
                ],
            },
            LayeredRule {
                id: "wrap/push".into(),
                layers: vec![
                    RuleLayer { name: "trigger".into(), text: "".into(), exits: vec![] },
                    RuleLayer { name: "open".into(), text: "do push".into(), exits: vec![] },
                ],
            },
        ];

        let mut st = LayeredState::default();
        // Pre-open wrap/review at deeper layer 2 — fan-out to #open (layer 1) must NOT clobber it.
        st.cursors.insert("wrap/review".into(), 2);

        let moved = st.apply_aspect_choices(&rules, "user-intent", &[1, 2]).unwrap();
        assert_eq!(moved, vec!["case/done", "case/advisor"]);
        assert_eq!(st.cursor("case/advisor"), 1);
        assert_eq!(st.cursor("wrap/review"), 2);
        assert_eq!(st.cursor("wrap/push"), 1);
    }
}
