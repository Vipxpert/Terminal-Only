// /llm_harness/rust/crates/harness-rules/src/verdicts.rs
//! Campaign `@VERDICT` persistence and staleness checking (`verdicts.json` in the project's memory folder).

use harness_core::hunk::write_atomic;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdict {
    pub word: String,
    pub reason: String,
    pub fingerprint: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerdictStore {
    pub verdicts: BTreeMap<String, Verdict>,
}

/// Deterministic FNV-1a 64-bit content fingerprint (hex) for staleness detection without extra crates.
pub fn fingerprint_text(text: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in text.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

impl VerdictStore {
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("serialize verdicts failed: {e}"))?;
        write_atomic(path, json.as_bytes())
    }

    pub fn set(&mut self, target: &str, word: &str, reason: &str, content: &str) {
        self.verdicts.insert(
            target.to_string(),
            Verdict {
                word: word.to_string(),
                reason: reason.to_string(),
                fingerprint: fingerprint_text(content),
            },
        );
    }

    pub fn is_stale(&self, target: &str, current_content: &str) -> bool {
        match self.verdicts.get(target) {
            Some(v) => v.fingerprint != fingerprint_text(current_content),
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_verdicts_and_detects_staleness() {
        let mut store = VerdictStore::default();
        store.set("/harness.py#list_dir", "ported", "ported to probe.rs", "def list_dir(): pass");
        assert!(!store.is_stale("/harness.py#list_dir", "def list_dir(): pass"));
        assert!(store.is_stale("/harness.py#list_dir", "def list_dir(): return []"));
    }
}
