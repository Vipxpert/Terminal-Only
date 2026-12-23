// /llm_harness/rust/crates/harness-tree/src/parser.rs
//! Parse `docs/trees/*.txt` architecture trees.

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


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_both_connector_styles_with_depth_and_description() {
        let unicode = "/proj\n\u{251c}\u{2500}\u{2500} /src (source)\n\u{2502}   \u{2514}\u{2500}\u{2500} main.rs (entry)\n\u{2514}\u{2500}\u{2500} README.md\n";
        let ascii = "/proj\n|-- /src (source)\n|   \\-- main.rs (entry)\n\\-- README.md\n";
        let look = |t: &str| parse_tree(t).into_iter().map(|l| (l.depth, l.name, l.description, l.is_dir)).collect::<Vec<_>>();
        assert_eq!(look(unicode), look(ascii));
        assert_eq!(look(ascii)[2], (2, "main.rs".to_string(), Some("entry".to_string()), false));
        assert!(look(ascii)[1].3);
    }
}
