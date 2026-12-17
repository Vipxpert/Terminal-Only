// /llm_harness/rust/crates/harness-tree/src/symbols.rs
//! Lightweight multi-language symbol extraction and `@TREE sync` branch updater.

use harness_core::hunk::write_atomic;
use regex::Regex;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Extract top-level symbol names (`foo()`, `struct Bar`, `class Baz`) from a source file.
pub fn extract_symbols(rel_path: &str, content: &str) -> Vec<String> {
    let mut out = Vec::new();
    let ext = Path::new(rel_path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");

    let py_re = Regex::new(r"^(?:async\s+)?(def|class)\s+([A-Za-z_][A-Za-z0-9_]*)").unwrap();
    let rs_re = Regex::new(
        r"^(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:unsafe\s+)?(fn|struct|enum|trait)\s+([A-Za-z_][A-Za-z0-9_]*)",
    )
    .unwrap();
    let go_re = Regex::new(r"^func\s+(?:\([^)]*\)\s*)?([A-Za-z_][A-Za-z0-9_]*)").unwrap();
    let js_re = Regex::new(
        r"^(?:export\s+(?:default\s+)?)?(?:async\s+)?(function|class)\s+([A-Za-z_$][A-Za-z0-9_$]*)",
    )
    .unwrap();

    for raw in content.lines() {
        let line = raw.trim_end_matches('\r');
        match ext {
            "py" => {
                if let Some(c) = py_re.captures(line) {
                    let kind = &c[1];
                    let name = &c[2];
                    if kind == "def" {
                        out.push(format!("{name}()"));
                    } else {
                        out.push(format!("class {name}"));
                    }
                }
            }
            "rs" => {
                if let Some(c) = rs_re.captures(line) {
                    let kind = &c[1];
                    let name = &c[2];
                    if kind == "fn" {
                        out.push(format!("{name}()"));
                    } else {
                        out.push(format!("{kind} {name}"));
                    }
                }
            }
            "go" => {
                if let Some(c) = go_re.captures(line) {
                    out.push(format!("{}()", &c[1]));
                }
            }
            "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" => {
                if let Some(c) = js_re.captures(line) {
                    let kind = &c[1];
                    let name = &c[2];
                    if kind == "function" {
                        out.push(format!("{name}()"));
                    } else {
                        out.push(format!("class {name}"));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncSummary {
    pub added: usize,
    pub preserved: usize,
}

/// Sync a file's symbol children inside `tree_rel_path` while preserving existing `(description)` comments.
pub fn sync_file_symbols(
    workspace: &Path,
    rel_file: &str,
    tree_rel_path: &str,
) -> Result<SyncSummary, String> {
    let clean_file = rel_file.trim().trim_start_matches('/');
    let file_full = workspace.join(clean_file);
    let src = fs::read_to_string(&file_full)
        .map_err(|e| format!("cannot read '{}': {e}", file_full.display()))?;
    let syms = extract_symbols(clean_file, &src);

    let tree_full = workspace.join(tree_rel_path.trim_start_matches('/'));
    let tree_text = fs::read_to_string(&tree_full)
        .map_err(|e| format!("cannot read tree '{}': {e}", tree_full.display()))?;
    let fname = Path::new(clean_file)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| format!("invalid file name: {rel_file}"))?;

    let lines: Vec<String> = tree_text
        .lines()
        .map(|l| l.trim_end_matches('\r').to_string())
        .collect();

    // Find the line matching this file node.
    let mut file_idx: Option<usize> = None;
    let mut file_depth = 0usize;
    let mut file_prefix = String::new();
    for (i, line) in lines.iter().enumerate() {
        if let Some(pos) = line.find("|-- ").or_else(|| line.find("\\-- ")) {
            let rest = line[pos + 4..].trim();
            let node_name = rest.split(" (").next().unwrap_or(rest).trim();
            if node_name == fname {
                file_idx = Some(i);
                file_depth = pos / 4 + 1;
                let parent_guide = if line[pos..].starts_with("|-- ") {
                    "|   "
                } else {
                    "    "
                };
                file_prefix = format!("{}{parent_guide}", &line[..pos]);
                break;
            }
        }
    }
    let Some(idx) = file_idx else {
        return Err(format!("file /{clean_file} has no node in {tree_rel_path} yet"));
    };

    // Collect existing child symbol lines and their preserved descriptions.
    let mut end_idx = idx + 1;
    let mut old_descs: BTreeMap<String, String> = BTreeMap::new();
    while end_idx < lines.len() {
        let l = &lines[end_idx];
        if let Some(pos) = l.find("|-- ").or_else(|| l.find("\\-- ")) {
            let d = pos / 4 + 1;
            if d <= file_depth {
                break;
            }
            if d == file_depth + 1 {
                let rest = l[pos + 4..].trim();
                if let Some(p) = rest.find(" (") {
                    if rest.ends_with(')') {
                        old_descs.insert(rest[..p].trim().to_string(), rest[p + 2..rest.len() - 1].to_string());
                    }
                }
            }
            end_idx += 1;
        } else {
            break;
        }
    }

    let mut added = 0usize;
    let mut preserved = 0usize;
    let mut new_children = Vec::new();
    for (k, sym) in syms.iter().enumerate() {
        let conn = if k + 1 == syms.len() { "\\-- " } else { "|-- " };
        if let Some(desc) = old_descs.get(sym) {
            preserved += 1;
            new_children.push(format!("{file_prefix}{conn}{sym} ({desc})"));
        } else {
            added += 1;
            new_children.push(format!("{file_prefix}{conn}{sym}"));
        }
    }

    let mut out = Vec::with_capacity(lines.len() + new_children.len());
    out.extend_from_slice(&lines[..=idx]);
    out.extend(new_children);
    out.extend_from_slice(&lines[end_idx..]);
    let mut body = out.join("\n");
    body.push('\n');
    write_atomic(&tree_full, body.as_bytes())?;
    Ok(SyncSummary { added, preserved })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syncs_rust_symbols_preserving_existing_descriptions() {
        let dir = std::env::temp_dir().join(format!("harness-tree-sync-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::create_dir_all(dir.join("docs/trees")).unwrap();
        fs::write(
            dir.join("src/demo.rs"),
            "pub struct Item {}\npub fn alpha() {}\npub fn beta() {}\n",
        )
        .unwrap();
        fs::write(
            dir.join("docs/trees/tree_master.txt"),
            "/proj\n\\-- /src\n    \\-- demo.rs (demo module)\n        \\-- alpha() (existing doc)\n",
        )
        .unwrap();

        let sum = sync_file_symbols(&dir, "/src/demo.rs", "/docs/trees/tree_master.txt").unwrap();
        assert_eq!(sum.preserved, 1);
        assert_eq!(sum.added, 2);
        let updated = fs::read_to_string(dir.join("docs/trees/tree_master.txt")).unwrap();
        assert!(updated.contains("alpha() (existing doc)"));
        assert!(updated.contains("struct Item"));
        assert!(updated.contains("beta()"));

        let _ = fs::remove_dir_all(&dir);
    }
}
