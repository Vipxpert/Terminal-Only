// /llm_harness/rust/crates/harness-tree/src/parser.rs
//! Parse and query `docs/trees/*.txt` architecture trees and normalize box-drawing glyphs.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeLine {
    pub line_no: usize,
    pub depth: usize,
    pub name: String,
    pub description: Option<String>,
    pub raw: String,
    pub is_dir: bool,
    pub is_symbol: bool,
}

/// Normalize Unicode box-drawing characters (`├──`, `└──`, `│`) into pure ASCII (`|--`, `\--`, `|`).
pub fn normalize_tree_glyphs(text: &str) -> (String, usize) {
    let mut changes = 0usize;
    let mut out = Vec::new();
    for line in text.lines() {
        let mut s = line.trim_end_matches('\r').to_string();
        let orig = s.clone();
        s = s
            .replace("\u{251c}\u{2500}\u{2500}", "|--")
            .replace("\u{2514}\u{2500}\u{2500}", "\\--")
            .replace('\u{2502}', "|");
        if s != orig {
            changes += 1;
        }
        out.push(s);
    }
    let mut joined = out.join("\n");
    if text.ends_with('\n') || !joined.is_empty() {
        joined.push('\n');
    }
    (joined, changes)
}

/// Parse a tree file into structured `TreeLine` entries.
pub fn parse_tree(text: &str) -> Vec<TreeLine> {
    let mut out = Vec::new();
    for (idx, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let (depth, body) = if let Some(pos) = line
            .find("|-- ")
            .or_else(|| line.find("\\-- "))
            .or_else(|| line.find("\u{251c}\u{2500}\u{2500} "))
            .or_else(|| line.find("\u{2514}\u{2500}\u{2500} "))
        {
            let prefix_chars = line[..pos].chars().count();
            let rest = if line[pos..].starts_with("|-- ") || line[pos..].starts_with("\\-- ") {
                &line[pos + 4..]
            } else {
                // Unicode 3-char connector + space = 10 bytes
                &line[pos + "\u{251c}\u{2500}\u{2500} ".len()..]
            };
            (prefix_chars / 4 + 1, rest.trim())
        } else if trimmed.starts_with('/') {
            (0, trimmed)
        } else {
            continue;
        };

        let (name, description) = match body.find(" (") {
            Some(p) if body.ends_with(')') => (
                body[..p].trim().to_string(),
                Some(body[p + 2..body.len() - 1].to_string()),
            ),
            _ => (body.to_string(), None),
        };
        let is_dir = name.starts_with('/');
        let is_symbol = name.ends_with("()") || name.starts_with("class ") || name.starts_with("struct ") || name.starts_with("enum ") || name.starts_with("trait ");
        out.push(TreeLine {
            line_no: idx + 1,
            depth,
            name,
            description,
            raw: line.to_string(),
            is_dir,
            is_symbol,
        });
    }
    out
}

/// Query a subtree starting at `node_path` (e.g. `/llm_harness > /rust` or `/rust`) up to `max_depth` relative levels.
pub fn probe_tree(text: &str, node_path: &str, max_depth: Option<usize>) -> Result<Vec<String>, String> {
    let lines = parse_tree(text);
    let target_parts: Vec<String> = node_path
        .split('>')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if target_parts.is_empty() {
        return Ok(lines.into_iter().map(|l| l.raw).collect());
    }

    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut start_idx: Option<usize> = None;
    let mut start_depth = 0usize;

    for (i, node) in lines.iter().enumerate() {
        while let Some((d, _)) = stack.last() {
            if *d >= node.depth {
                stack.pop();
            } else {
                break;
            }
        }
        stack.push((node.depth, node.name.clone()));

        let cur_names: Vec<&str> = stack.iter().map(|(_, n)| n.as_str()).collect();
        let matched = if target_parts.len() == 1 {
            node.name == target_parts[0]
        } else {
            cur_names.len() >= target_parts.len()
                && cur_names[cur_names.len() - target_parts.len()..]
                    .iter()
                    .zip(target_parts.iter())
                    .all(|(a, b)| a == b)
        };
        if matched {
            start_idx = Some(i);
            start_depth = node.depth;
            break;
        }
    }

    let Some(idx) = start_idx else {
        return Err(format!("tree node not found: {node_path}"));
    };

    let mut out = vec![lines[idx].raw.clone()];
    for node in lines.iter().skip(idx + 1) {
        if node.depth <= start_depth {
            break;
        }
        if let Some(lim) = max_depth {
            if node.depth - start_depth > lim {
                continue;
            }
        }
        out.push(node.raw.clone());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_unicode_glyphs_and_queries_subtree() {
        let raw = "/proj\n\u{251c}\u{2500}\u{2500} /src (source)\n\u{2502}   \u{2514}\u{2500}\u{2500} main.rs (entry)\n\u{2514}\u{2500}\u{2500} README.md\n";
        let (norm, count) = normalize_tree_glyphs(raw);
        assert_eq!(count, 3);
        assert!(norm.contains("|-- /src (source)"));
        assert!(norm.contains("\\-- main.rs (entry)"));

        let sub = probe_tree(&norm, "/proj > /src", Some(1)).unwrap();
        assert_eq!(sub.len(), 2);
        assert!(sub[1].contains("main.rs"));
    }
}
