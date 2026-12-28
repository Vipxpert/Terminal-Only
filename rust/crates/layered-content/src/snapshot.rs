// /llm_harness/rust/crates/layered-content/src/snapshot.rs
//! Stateless waiting-exit snapshot: groups active word exits by aspect across a set of skills/rules.

use crate::engine::{py_iter, view};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};

/// One waiting word exit of an aspect group: `(rule_key, skill, rule, 1-based exit number, exit)`.
pub type AspectItem = (String, Value, Value, usize, Value);

/// Snapshot of all waiting word exits across active skills/rules.
#[derive(Clone, Default)]
pub struct WaitingSnapshot {
    pub aspect_groups: Vec<(String, Vec<AspectItem>)>,
    pub grouped_exits: HashSet<(String, usize)>,
    pub by_rule_waiting: Vec<(String, Value, Value, Vec<Value>)>,
    pub rule_words: BTreeMap<String, (Value, Value, Vec<Value>)>,
}

/// Build a `WaitingSnapshot` purely from `skills`, `positions` (`rule_key -> pos`), and a rule-applicability predicate.
pub fn waiting_snapshot(
    skills: &[Value],
    positions: &Map<String, Value>,
    rule_applies: &dyn Fn(&Value) -> bool,
) -> WaitingSnapshot {
    let mut by_aspect: Vec<(String, Vec<AspectItem>)> = Vec::new();
    let mut grouped: HashSet<(String, usize)> = HashSet::new();
    let mut by_rule_waiting: Vec<(String, Value, Value, Vec<Value>)> = Vec::new();
    let mut rule_words: BTreeMap<String, (Value, Value, Vec<Value>)> = BTreeMap::new();
    for sk in skills {
        let sk_id = sk.get("id").and_then(Value::as_str).unwrap_or("");
        for r in py_iter(sk.get("rules")) {
            if !rule_applies(&r) {
                continue;
            }
            let r_id = r.get("id").and_then(Value::as_str).unwrap_or("");
            let key = if sk_id.is_empty() {
                r_id.to_string()
            } else {
                format!("{sk_id}/{r_id}")
            };
            let pos = positions.get(&key);
            let (_, words) = view(&r, pos);
            if words.is_empty() {
                continue;
            }
            rule_words.insert(key.clone(), (sk.clone(), r.clone(), words.clone()));
            let mut ungrouped = Vec::new();
            for (idx, e) in words.iter().enumerate() {
                let n = idx + 1;
                if let Some(asp) = e.get("aspect").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                    grouped.insert((key.clone(), n));
                    let item = (key.clone(), sk.clone(), r.clone(), n, e.clone());
                    match by_aspect.iter_mut().find(|(a, _)| a == asp) {
                        Some((_, list)) => list.push(item),
                        None => by_aspect.push((asp.to_string(), vec![item])),
                    }
                } else {
                    ungrouped.push(e.clone());
                }
            }
            if !ungrouped.is_empty() {
                by_rule_waiting.push((key, sk.clone(), r, ungrouped));
            }
        }
    }
    WaitingSnapshot {
        aspect_groups: by_aspect,
        grouped_exits: grouped,
        by_rule_waiting,
        rule_words,
    }
}
