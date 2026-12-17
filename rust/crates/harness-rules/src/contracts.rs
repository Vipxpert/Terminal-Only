// /llm_harness/rust/crates/harness-rules/src/contracts.rs
//! Standing `@CONTRACT` store with advisor succession (an active advisor may supersede
//! an ended advisor's contract in one step instead of hitting the length cap).

use harness_core::hunk::write_atomic;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contract {
    pub id: String,
    pub advisor: String,
    pub target_glob: String,
    pub body: String,
    pub active: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractStore {
    pub next_id: u32,
    pub contracts: Vec<Contract>,
}

impl ContractStore {
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("serialize contracts failed: {e}"))?;
        write_atomic(path, json.as_bytes())
    }

    pub fn add(&mut self, advisor: &str, target_glob: &str, body: &str) -> Contract {
        self.next_id += 1;
        let c = Contract {
            id: format!("C{:03}", self.next_id),
            advisor: advisor.to_string(),
            target_glob: target_glob.trim().to_string(),
            body: body.trim().to_string(),
            active: true,
        };
        self.contracts.push(c.clone());
        c
    }

    /// Close a standing contract if owned by `caller` OR if its original advisor is no longer
    /// in `live_sessions` (advisor succession).
    pub fn close_or_supersede(
        &mut self,
        id: &str,
        caller: &str,
        caller_is_advisor: bool,
        live_sessions: &BTreeSet<String>,
    ) -> Result<(), String> {
        let Some(c) = self
            .contracts
            .iter_mut()
            .find(|c| c.active && c.id.eq_ignore_ascii_case(id.trim()))
        else {
            return Err(format!("active contract '{id}' not found"));
        };
        let owner_ended = !live_sessions.contains(&c.advisor);
        if c.advisor == caller || (caller_is_advisor && owner_ended) {
            c.active = false;
            Ok(())
        } else {
            Err(format!(
                "contract {} belongs to live advisor '{}'; only that advisor or a successor after it ends can close it",
                c.id, c.advisor
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_successor_advisor_to_close_ended_advisor_contract() {
        let mut st = ContractStore::default();
        let c = st.add("proj-advisor", "rust/crates/harness-desk/**", "Use web-ui.md");
        assert_eq!(c.id, "C001");

        let mut live = BTreeSet::new();
        live.insert("proj-advisor".to_string());
        live.insert("ui-advisor".to_string());
        // Live original advisor cannot be overridden by another advisor.
        assert!(st
            .close_or_supersede("C001", "ui-advisor", true, &live)
            .is_err());

        // Once original advisor ends, successor advisor can close/supersede C001 cleanly.
        live.remove("proj-advisor");
        st.close_or_supersede("C001", "ui-advisor", true, &live)
            .unwrap();
        assert!(!st.contracts[0].active);
    }
}
