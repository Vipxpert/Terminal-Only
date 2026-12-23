// /llm_harness/rust/crates/harness-core/src/hunk.rs
//! Whole-line hunk matching, `=== LINE EDITS ===` patching, `@TEXT_REPLACE`,
//! `<<U+hex>>` ASCII unescaping, and atomic file writes.

use regex::Regex;
use std::fs;
use std::path::Path;

/// Decode `<<U+XXXX>>` ASCII escape tokens back into Unicode scalar values,
/// matching the harness payload convention for shell-safe pipes.
pub fn unescape_unicode_tokens(input: &str) -> String {
    let re = Regex::new(r"<<U\+([0-9A-Fa-f]{4,6})>>").expect("valid static regex");
    re.replace_all(input, |caps: &regex::Captures| {
        u32::from_str_radix(&caps[1], 16)
            .ok()
            .and_then(char::from_u32)
            .map(|c| c.to_string())
            .unwrap_or_else(|| caps[0].to_string())
    })
    .into_owned()
}

/// Apply `=== LINE EDITS ===` instructions (`N: text`, `N-`, `N+ text`, `0+ text`)
/// against a slice of `OLD` lines (1-based indexing, matching `harness.py`).
pub fn apply_line_edits(old_lines: &[String], instructions: &[String]) -> Result<Vec<String>, String> {
    let n = old_lines.len();
    let mut prepend: Vec<String> = Vec::new();
    let mut replace: Vec<Option<String>> = vec![None; n];
    let mut delete: Vec<bool> = vec![false; n];
    let mut after: Vec<Vec<String>> = vec![Vec::new(); n];

    for raw in instructions {
        let line = raw.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("0+") {
            prepend.push(rest.strip_prefix(' ').unwrap_or(rest).to_string());
            continue;
        }
        let digits_end = line
            .bytes()
            .take_while(|b| b.is_ascii_digit())
            .count();
        if digits_end == 0 {
            return Err(format!("invalid line-edit instruction: {line}"));
        }
        let idx: usize = line[..digits_end]
            .parse()
            .map_err(|_| format!("invalid line number in: {line}"))?;
        if idx == 0 || idx > n {
            return Err(format!("line edit index {idx} out of range 1..={n}"));
        }
        let op = &line[digits_end..];
        let pos = idx - 1;
        if let Some(rest) = op.strip_prefix(':') {
            replace[pos] = Some(rest.strip_prefix(' ').unwrap_or(rest).to_string());
        } else if op == "-" {
            delete[pos] = true;
        } else if let Some(rest) = op.strip_prefix('+') {
            after[pos].push(rest.strip_prefix(' ').unwrap_or(rest).to_string());
        } else {
            return Err(format!("unknown line-edit operator in: {line}"));
        }
    }

    let mut out = prepend;
    for i in 0..n {
        if !delete[i] {
            if let Some(ref rep) = replace[i] {
                out.push(rep.clone());
            } else {
                out.push(old_lines[i].clone());
            }
        }
        out.extend(after[i].iter().cloned());
    }
    Ok(out)
}

/// Match `old_block` on whole-line boundaries inside `content` and replace the
/// unique match with `new_block`. Refuses 0 matches or >1 ambiguous matches.
pub fn apply_whole_line_hunk(
    content: &str,
    old_block: &str,
    new_block: &str,
) -> Result<String, String> {
    let eol = if content.contains("\r\n") { "\r\n" } else { "\n" };
    let norm = content.replace("\r\n", "\n");
    let trailing_nl = norm.ends_with('\n');
    let src_lines: Vec<&str> = norm.lines().collect();
    let old_norm = old_block.replace("\r\n", "\n");
    let old_lines: Vec<&str> = old_norm.lines().collect();
    let new_norm = new_block.replace("\r\n", "\n");
    let new_lines: Vec<&str> = if new_norm.is_empty() {
        Vec::new()
    } else {
        new_norm.lines().collect()
    };

    if old_lines.is_empty() {
        return Err("OLD block is empty".to_string());
    }

    // Support elided-middle hunks (`=== ... ===` separating head and tail anchors).
    if let Some(elide_pos) = old_lines.iter().position(|l| l.trim() == "=== ... ===") {
        let head = &old_lines[..elide_pos];
        let tail = &old_lines[elide_pos + 1..];
        if head.is_empty() || tail.is_empty() {
            return Err("elided hunk requires non-empty anchor lines before and after '=== ... ==='".to_string());
        }
        let mut head_hits = Vec::new();
        if src_lines.len() >= head.len() {
            for s in 0..=(src_lines.len() - head.len()) {
                if src_lines[s..s + head.len()] == *head {
                    head_hits.push(s);
                }
            }
        }
        if head_hits.is_empty() {
            return Err("MISMATCH: elided hunk head anchor not found".to_string());
        }
        if head_hits.len() > 1 {
            return Err(format!("AMBIGUOUS: elided hunk head matched {} times", head_hits.len()));
        }
        let start = head_hits[0];
        let search_from = start + head.len();
        let mut tail_hits = Vec::new();
        if src_lines.len() >= search_from + tail.len() {
            for s in search_from..=(src_lines.len() - tail.len()) {
                if src_lines[s..s + tail.len()] == *tail {
                    tail_hits.push(s);
                }
            }
        }
        if tail_hits.is_empty() {
            return Err("MISMATCH: elided hunk tail anchor not found after head".to_string());
        }
        if tail_hits.len() > 1 {
            return Err(format!("AMBIGUOUS: elided hunk tail matched {} times after head", tail_hits.len()));
        }
        let end = tail_hits[0] + tail.len();
        let mut out: Vec<&str> = Vec::with_capacity(src_lines.len() + new_lines.len());
        out.extend_from_slice(&src_lines[..start]);
        out.extend_from_slice(&new_lines);
        out.extend_from_slice(&src_lines[end..]);
        let mut joined = out.join(eol);
        if trailing_nl && !joined.is_empty() {
            joined.push_str(eol);
        }
        return Ok(joined);
    }

    let mut matches = Vec::new();
    if src_lines.len() >= old_lines.len() {
        for start in 0..=(src_lines.len() - old_lines.len()) {
            if src_lines[start..start + old_lines.len()] == old_lines[..] {
                matches.push(start);
            }
        }
    }

    match matches.len() {
        0 => Err("MISMATCH: OLD block not found on whole-line boundaries".to_string()),
        1 => {
            let start = matches[0];
            let mut out: Vec<&str> = Vec::with_capacity(src_lines.len() + new_lines.len());
            out.extend_from_slice(&src_lines[..start]);
            out.extend_from_slice(&new_lines);
            out.extend_from_slice(&src_lines[start + old_lines.len()..]);
            let mut joined = out.join(eol);
            if trailing_nl && !joined.is_empty() {
                joined.push_str(eol);
            }
            Ok(joined)
        }
        k => Err(format!(
            "AMBIGUOUS: OLD block matched {k} times; include more surrounding lines"
        )),
    }
}

/// Apply `@TEXT_REPLACE`: exact unique substring replacement (refuses 0 or >1 matches).
pub fn apply_text_replace(content: &str, old_text: &str, new_text: &str) -> Result<String, String> {
    if old_text.is_empty() {
        return Err("TEXT_REPLACE OLD text is empty".to_string());
    }
    let count = content.matches(old_text).count();
    match count {
        0 => Err("MISMATCH: @TEXT_REPLACE target not found".to_string()),
        1 => Ok(content.replacen(old_text, new_text, 1)),
        k => Err(format!(
            "AMBIGUOUS: @TEXT_REPLACE target matched {k} times; include more surrounding text"
        )),
    }
}

/// Write `data` atomically via a sibling temporary file + rename (with retry-with-backoff
/// and Windows replace-existing fallback for AV/indexer file locks).
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            crate::storage::make_dirs(parent).map_err(|e| format!("create_dir_all failed: {e}"))?;
        }
    }
    let tmp = path.with_extension(format!(
        "{}.tmp.{}",
        path.extension().and_then(|s| s.to_str()).unwrap_or("harness"),
        std::process::id()
    ));
    fs::write(&tmp, data).map_err(|e| format!("write temp failed: {e}"))?;
    let mut last_err = None;
    for attempt in 0..5 {
        match fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                #[cfg(windows)]
                if path.exists() {
                    let _ = fs::remove_file(path);
                    if fs::rename(&tmp, path).is_ok() {
                        return Ok(());
                    }
                }
                last_err = Some(e);
                if attempt < 4 {
                    std::thread::sleep(std::time::Duration::from_millis(15 * (attempt + 1)));
                }
            }
        }
    }
    let _ = fs::remove_file(&tmp);
    Err(format!("rename failed: {}", last_err.unwrap()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unescapes_em_dash() {
        assert_eq!(unescape_unicode_tokens("a — b"), "a \u{2014} b");
    }

    #[test]
    fn applies_line_edits() {
        let old = vec!["a".into(), "b".into(), "c".into()];
        let edits = vec!["0+ top".into(), "2: B".into(), "3-".into(), "2+ mid".into()];
        assert_eq!(
            apply_line_edits(&old, &edits).unwrap(),
            vec!["top", "a", "B", "mid"]
        );
    }

    #[test]
    fn applies_unique_whole_line_hunk_preserving_crlf() {
        let src = "one\r\ntwo\r\nthree\r\n";
        let out = apply_whole_line_hunk(src, "two", "TWO\nTWO_B").unwrap();
        assert_eq!(out, "one\r\nTWO\r\nTWO_B\r\nthree\r\n");
    }

    #[test]
    fn refuses_ambiguous_hunk() {
        let src = "x\ny\nx\n";
        assert!(apply_whole_line_hunk(src, "x", "z").unwrap_err().contains("AMBIGUOUS"));
    }

    #[test]
    fn applies_elided_middle_hunk() {
        let src = "a\nstart\nmid1\nmid2\nend\nb\n";
        let old = "start\n=== ... ===\nend";
        let out = apply_whole_line_hunk(src, old, "REPLACED").unwrap();
        assert_eq!(out, "a\nREPLACED\nb\n");
    }

    #[test]
    fn refuses_ambiguous_or_missing_elided_hunk() {
        let src = "start\nmid\nstart\nend\n";
        assert!(apply_whole_line_hunk(src, "start\n=== ... ===\nend", "X").unwrap_err().contains("AMBIGUOUS"));
        assert!(apply_whole_line_hunk(src, "nope\n=== ... ===\nend", "X").unwrap_err().contains("MISMATCH"));
    }

    #[test]
    fn applies_and_guards_text_replace() {
        assert_eq!(apply_text_replace("alpha beta gamma", "beta", "BETA").unwrap(), "alpha BETA gamma");
        assert!(apply_text_replace("a b a", "a", "x").unwrap_err().contains("AMBIGUOUS"));
        assert!(apply_text_replace("a b", "z", "x").unwrap_err().contains("MISMATCH"));
    }
}
