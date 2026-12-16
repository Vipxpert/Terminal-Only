// /llm_harness/rust/crates/harness-core/src/state.rs
//! Typed `.llm_harness/` state models and 3-way `tokens.json` merge
//! (ported from `merge_tokens_text()` in `harness.py`).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionTokens {
    #[serde(default)]
    pub tokens: u64,
    #[serde(default)]
    pub pastes: u64,
    #[serde(default)]
    pub chars: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenBucket {
    #[serde(default)]
    pub tokens: u64,
    #[serde(default)]
    pub pastes: u64,
    #[serde(default)]
    pub chars: u64,
    #[serde(default)]
    pub sessions: BTreeMap<String, SessionTokens>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokensDoc {
    #[serde(default)]
    pub buckets: BTreeMap<String, TokenBucket>,
}

fn parse_tokens_doc(text: &str) -> Result<TokensDoc, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(TokensDoc::default());
    }
    let val: serde_json::Value =
        serde_json::from_str(trimmed).map_err(|e| format!("invalid JSON: {e}"))?;
    let obj = val
        .as_object()
        .ok_or_else(|| "tokens.json is not a JSON object".to_string())?;
    if obj.contains_key("buckets") {
        serde_json::from_value(val).map_err(|e| format!("invalid buckets shape: {e}"))
    } else {
        // Legacy flat tokens.json (pre-bucket format) -> wrap under "default"
        let bucket: TokenBucket =
            serde_json::from_value(val).map_err(|e| format!("invalid legacy tokens shape: {e}"))?;
        let mut buckets = BTreeMap::new();
        if bucket.tokens > 0 || bucket.pastes > 0 || bucket.chars > 0 || !bucket.sessions.is_empty()
        {
            buckets.insert("default".to_string(), bucket);
        }
        Ok(TokensDoc { buckets })
    }
}

fn merge_counter(base: u64, ours: u64, theirs: u64) -> u64 {
    let delta = theirs.saturating_sub(base);
    ours.max(ours.saturating_add(delta))
}

/// Three-way merge of `tokens.json`: distinct `<account>@<machine>` buckets stay
/// separate without conflict, while same-bucket/session deltas since `base` merge
/// additively. Matches `harness.py:merge_tokens_text()`.
pub fn merge_tokens_text(base: &str, ours: &str, theirs: &str) -> Result<String, String> {
    let bb = parse_tokens_doc(base)?.buckets;
    let ob = parse_tokens_doc(ours)?.buckets;
    let tb = parse_tokens_doc(theirs)?.buckets;

    let keys: BTreeSet<&String> = bb.keys().chain(ob.keys()).chain(tb.keys()).collect();
    let mut merged = BTreeMap::new();

    for bkey in keys {
        match (ob.get(bkey), tb.get(bkey)) {
            (None, None) => continue,
            (None, Some(t)) => {
                merged.insert(bkey.clone(), t.clone());
            }
            (Some(o), None) => {
                merged.insert(bkey.clone(), o.clone());
            }
            (Some(o), Some(t)) => {
                let b = bb.get(bkey).cloned().unwrap_or_default();
                let skeys: BTreeSet<&String> = b
                    .sessions
                    .keys()
                    .chain(o.sessions.keys())
                    .chain(t.sessions.keys())
                    .collect();
                let mut ms = BTreeMap::new();
                for skey in skeys {
                    match (o.sessions.get(skey), t.sessions.get(skey)) {
                        (None, None) => continue,
                        (None, Some(ts)) => {
                            ms.insert(skey.clone(), ts.clone());
                        }
                        (Some(os), None) => {
                            ms.insert(skey.clone(), os.clone());
                        }
                        (Some(os), Some(ts)) => {
                            let bs = b.sessions.get(skey).cloned().unwrap_or_default();
                            ms.insert(
                                skey.clone(),
                                SessionTokens {
                                    tokens: merge_counter(bs.tokens, os.tokens, ts.tokens),
                                    pastes: merge_counter(bs.pastes, os.pastes, ts.pastes),
                                    chars: merge_counter(bs.chars, os.chars, ts.chars),
                                },
                            );
                        }
                    }
                }
                merged.insert(
                    bkey.clone(),
                    TokenBucket {
                        tokens: merge_counter(b.tokens, o.tokens, t.tokens),
                        pastes: merge_counter(b.pastes, o.pastes, t.pastes),
                        chars: merge_counter(b.chars, o.chars, t.chars),
                        sessions: ms,
                    },
                );
            }
        }
    }

    let doc = TokensDoc { buckets: merged };
    serde_json::to_string_pretty(&doc).map_err(|e| format!("serialize error: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_distinct_buckets_and_same_bucket_deltas() {
        let base = r#"{"buckets":{"a@pc1":{"tokens":10,"pastes":1,"chars":40,"sessions":{"s1":{"tokens":10,"pastes":1,"chars":40}}}}}"#;
        let ours = r#"{"buckets":{"a@pc1":{"tokens":15,"pastes":2,"chars":60,"sessions":{"s1":{"tokens":15,"pastes":2,"chars":60}}}}}"#;
        let theirs = r#"{"buckets":{"a@pc1":{"tokens":14,"pastes":2,"chars":56,"sessions":{"s1":{"tokens":14,"pastes":2,"chars":56}}},"b@pc2":{"tokens":5,"pastes":1,"chars":20,"sessions":{}}}}"#;
        let out = merge_tokens_text(base, ours, theirs).unwrap();
        let doc: TokensDoc = serde_json::from_str(&out).unwrap();
        assert_eq!(doc.buckets["a@pc1"].tokens, 19);
        assert_eq!(doc.buckets["a@pc1"].pastes, 3);
        assert_eq!(doc.buckets["a@pc1"].sessions["s1"].chars, 76);
        assert_eq!(doc.buckets["b@pc2"].tokens, 5);
    }
}
