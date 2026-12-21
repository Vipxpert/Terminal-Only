// /port-r1/rust/crates/harness-core/src/engine/r1/edits.rs
//! harness.py L52-77: apply_line_edits.

use super::consts::LINE_M;
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

static LINE_EDIT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d+)([:+-])(.*)$").unwrap());

/// New lines from a hunk's verified OLD CODE plus 'N: text' (replace), 'N-' (delete) and 'N+ text' (insert after N; 0 = before line 1). -> (lines, error)
pub fn apply_line_edits(old: &[String], edits: &[String]) -> (Option<Vec<String>>, Option<String>) {
    let mut repl: BTreeMap<usize, String> = BTreeMap::new();
    let mut dels: BTreeSet<usize> = BTreeSet::new();
    let mut ins: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for raw in edits {
        if raw.trim().is_empty() {
            continue;
        }
        let m = match LINE_EDIT_RE.captures(raw) {
            Some(m) => m,
            None => return (None, Some(format!("line edit '{}' is not 'N: text', 'N-' or 'N+ text'", raw.trim()))),
        };
        let digits = &m[1];
        // Comment (constraint): Python's int() has no size limit; a number too large for usize is outside the OLD lines anyway, and its text (without leading zeros) is what %d would print
        let k_txt = { let t = digits.trim_start_matches('0'); if t.is_empty() { "0" } else { t } }.to_string();
        let k: usize = k_txt.parse().unwrap_or(usize::MAX);
        let op = &m[2];
        let rest = &m[3];
        let rest = rest.strip_prefix(' ').unwrap_or(rest).to_string();
        let lo = if op == "+" { 0 } else { 1 };
        if !(lo <= k && k <= old.len()) {
            return (None, Some(format!("line {} is outside the {} recited OLD CODE lines", k_txt, old.len())));
        }
        if op == "+" {
            ins.entry(k).or_default().push(rest);
        } else if repl.contains_key(&k) || dels.contains(&k) {
            return (None, Some(format!("line {} is edited twice", k)));
        } else if op == "-" {
            if !rest.trim().is_empty() {
                return (None, Some(format!("'{}-' deletes the line and takes no text", k)));
            }
            dels.insert(k);
        } else {
            repl.insert(k, rest);
        }
    }
    if repl.is_empty() && dels.is_empty() && ins.is_empty() {
        return (None, Some(format!("no line edits under {}", LINE_M)));
    }
    let mut out: Vec<String> = ins.get(&0).cloned().unwrap_or_default();
    for (i, line) in old.iter().enumerate() {
        let n_ = i + 1;
        if !dels.contains(&n_) {
            out.push(repl.get(&n_).cloned().unwrap_or_else(|| line.clone()));
        }
        if let Some(v) = ins.get(&n_) {
            out.extend(v.iter().cloned());
        }
    }
    (Some(out), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn line_edits() {
        let old = v(&["a", "b", "c"]);
        assert_eq!(apply_line_edits(&old, &v(&["2: B", "3-", "0+ top", "1+ x", "1+ y"])).0.unwrap(), v(&["top", "a", "x", "y", "B"]));
        assert_eq!(apply_line_edits(&old, &v(&["4: z"])).1.unwrap(), "line 4 is outside the 3 recited OLD CODE lines");
        assert_eq!(apply_line_edits(&old, &v(&["0: z"])).1.unwrap(), "line 0 is outside the 3 recited OLD CODE lines");
        assert_eq!(apply_line_edits(&old, &v(&["1: z", "1-"])).1.unwrap(), "line 1 is edited twice");
        assert_eq!(apply_line_edits(&old, &v(&["1- z"])).1.unwrap(), "'1-' deletes the line and takes no text");
        assert_eq!(apply_line_edits(&old, &v(&["x"])).1.unwrap(), "line edit 'x' is not 'N: text', 'N-' or 'N+ text'");
        assert_eq!(apply_line_edits(&old, &v(&["", " "])).1.unwrap(), "no line edits under === LINE EDITS ===");
        assert_eq!(apply_line_edits(&old, &v(&["2:  two"])).0.unwrap(), v(&["a", " two", "c"]));
    }
}
