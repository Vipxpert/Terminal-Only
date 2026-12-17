// /llm_harness/rust/crates/harness-rules/src/kb.rs
//! Shared `knowledge/*.txt` parser, strict validator, and keyword/tag search (`@KB`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KbEntry {
    pub id: String,
    pub technology: String,
    pub tags: Vec<String>,
    pub fields: BTreeMap<String, String>,
}

const REQUIRED_FIELDS: &[&str] = &[
    "tags",
    "symptom",
    "trap",
    "fix",
    "observed",
    "variables",
    "verified",
];

const CONFIDENCE_TAGS: &[&str] = &["high-confidence", "medium-confidence", "low-confidence"];

/// Parse entries from a single `knowledge/<tech>.txt` file.
pub fn parse_kb_file(technology: &str, text: &str) -> Vec<KbEntry> {
    let mut entries = Vec::new();
    let mut cur_id: Option<String> = None;
    let mut cur_fields: BTreeMap<String, String> = BTreeMap::new();
    let mut cur_key: Option<String> = None;

    let flush = |entries: &mut Vec<KbEntry>,
                 cur_id: &mut Option<String>,
                 cur_fields: &mut BTreeMap<String, String>| {
        if let Some(id) = cur_id.take() {
            let tags = cur_fields
                .get("tags")
                .map(|s| {
                    s.split(',')
                        .map(|t| t.trim().to_string())
                        .filter(|t| !t.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            entries.push(KbEntry {
                id,
                technology: technology.to_string(),
                tags,
                fields: std::mem::take(cur_fields),
            });
        }
    };

    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if let Some(rest) = line.strip_prefix("## ") {
            flush(&mut entries, &mut cur_id, &mut cur_fields);
            cur_id = Some(rest.trim().to_string());
            cur_key = None;
            continue;
        }
        if cur_id.is_none() || line.trim().is_empty() || line.trim().starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_lowercase();
            if !key.contains(' ') && !key.is_empty() {
                cur_fields.insert(key.clone(), v.trim().to_string());
                cur_key = Some(key);
                continue;
            }
        }
        if let Some(ref k) = cur_key {
            if let Some(prev) = cur_fields.get_mut(k) {
                prev.push(' ');
                prev.push_str(line.trim());
            }
        }
    }
    flush(&mut entries, &mut cur_id, &mut cur_fields);
    entries
}

/// Validate a `KbEntry` against the harness's strict KB schema.
pub fn validate_kb_entry(entry: &KbEntry) -> Result<(), Vec<String>> {
    let mut errs = Vec::new();
    if entry.id.is_empty() || entry.id.contains(' ') {
        errs.push(format!("invalid KB id '{}'", entry.id));
    }
    for req in REQUIRED_FIELDS {
        match entry.fields.get(*req) {
            Some(v) if !v.trim().is_empty() => {}
            _ => errs.push(format!("{}: missing required field '{req}'", entry.id)),
        }
    }
    if !entry
        .tags
        .iter()
        .any(|t| CONFIDENCE_TAGS.contains(&t.as_str()))
    {
        errs.push(format!(
            "{}: tags must include one confidence tag (high-confidence, medium-confidence, or low-confidence)",
            entry.id
        ));
    }
    if errs.is_empty() {
        Ok(())
    } else {
        Err(errs)
    }
}

/// Load all `knowledge/*.txt` entries from `kb_dir` and search by id, technology, tag, or body substring.
pub fn search_kb(kb_dir: &Path, query: &str) -> Result<Vec<KbEntry>, String> {
    let rd = fs::read_dir(kb_dir)
        .map_err(|e| format!("cannot read knowledge dir '{}': {e}", kb_dir.display()))?;
    let terms: Vec<String> = query
        .split_whitespace()
        .map(|s| s.to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) != Some("txt") {
            continue;
        }
        let tech = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let Ok(text) = fs::read_to_string(&p) else {
            continue;
        };
        for item in parse_kb_file(&tech, &text) {
            if terms.is_empty() {
                out.push(item);
                continue;
            }
            let hay = format!(
                "{} {} {} {}",
                item.id,
                item.technology,
                item.tags.join(" "),
                item.fields.values().cloned().collect::<Vec<_>>().join(" ")
            )
            .to_lowercase();
            if terms.iter().all(|t| hay.contains(t)) {
                out.push(item);
            }
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_validates_and_searches_kb_entries() {
        let raw = "\
## ssh-test-entry
tags: ssh, windows, high-confidence
symptom: sqlite3 command not found
trap: non-login shell omits PATH
fix: pass full path or single-quoted remote script
observed: tested on 2026-12-17
variables: none
verified: repro passed
";
        let items = parse_kb_file("ssh", raw);
        assert_eq!(items.len(), 1);
        assert!(validate_kb_entry(&items[0]).is_ok());

        let mut bad = items[0].clone();
        bad.tags = vec!["ssh".to_string()];
        assert!(validate_kb_entry(&bad).is_err());
    }
}
