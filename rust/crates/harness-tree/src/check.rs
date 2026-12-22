// /llm_harness/rust/crates/harness-tree/src/check.rs
//! `@TREE check`: compare documented file paths in a tree file against on-disk workspace files.

use crate::parser::parse_tree;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use walkdir::WalkDir;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TreeCheckReport {
    pub missing_on_disk: Vec<String>,
    pub undocumented: Vec<String>,
    pub non_canonical_lines: usize,
}

fn is_skipped(name: &str) -> bool {
    harness_core::storage::MEMORY_DIRS.contains(&name)
        || matches!(
        name,
        ".git"
            | "node_modules"
            | "target"
            | "__pycache__"
            | ".venv"
            | "venv"
            | "dist"
            | "build"
    )
}

#[cfg(test)]
mod skip_tests {
    #[test]
    fn both_memory_folder_names_are_skipped() {
        for n in harness_core::storage::MEMORY_DIRS {
            assert!(super::is_skipped(n), "{n}");
        }
        assert!(super::is_skipped(".git"));
        assert!(!super::is_skipped("src"));
    }
}

/// Extract documented workspace-relative file paths (`/dir/file.ext`) from a tree file.
pub fn documented_files(tree_text: &str) -> BTreeSet<String> {
    let lines = parse_tree(tree_text);
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut files = BTreeSet::new();

    for node in lines {
        while let Some((d, _)) = stack.last() {
            if *d >= node.depth {
                stack.pop();
            } else {
                break;
            }
        }
        if node.is_symbol {
            continue;
        }
        if node.depth == 0 {
            stack.push((0, String::new()));
            continue;
        }
        if node.is_dir {
            stack.push((node.depth, node.name.trim_start_matches('/').to_string()));
        } else {
            let mut parts: Vec<String> = stack
                .iter()
                .filter(|(_, s)| !s.is_empty())
                .map(|(_, s)| s.clone())
                .collect();
            parts.push(node.name.clone());
            files.insert(format!("/{}", parts.join("/")));
        }
    }
    files
}

/// Run `@TREE check` against `workspace` and `tree_rel_path`.
pub fn check_tree(workspace: &Path, tree_rel_path: &str) -> Result<TreeCheckReport, String> {
    let tree_full = workspace.join(tree_rel_path.trim_start_matches('/'));
    let text = fs::read_to_string(&tree_full)
        .map_err(|e| format!("cannot read tree file '{}': {e}", tree_full.display()))?;

    let non_canonical_lines = text
        .lines()
        .filter(|l| l.contains('\u{251c}') || l.contains('\u{2514}') || l.contains('\u{2502}'))
        .count();

    let docs = documented_files(&text);
    let mut missing = Vec::new();
    for rel in &docs {
        let p = workspace.join(rel.trim_start_matches('/'));
        if !p.exists() {
            missing.push(rel.clone());
        }
    }

    let mut on_disk = BTreeSet::new();
    for entry in WalkDir::new(workspace)
        .into_iter()
        .filter_entry(|e| {
            e.depth() == 0
                || !e.file_type().is_dir()
                || !is_skipped(&e.file_name().to_string_lossy())
        })
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(workspace)
            .unwrap_or(entry.path())
            .to_string_lossy()
            .replace('\\', "/");
        on_disk.insert(format!("/{rel}"));
    }

    let is_master = tree_rel_path.ends_with("tree_master.txt");
    let undocumented = if is_master {
        on_disk.difference(&docs).cloned().collect()
    } else {
        Vec::new()
    };

    Ok(TreeCheckReport {
        missing_on_disk: missing,
        undocumented,
        non_canonical_lines,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_missing_undocumented_and_unicode_glyphs() {
        let dir = std::env::temp_dir().join(format!("harness-tree-check-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("docs/trees")).unwrap();
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join("src/a.rs"), "fn a() {}\n").unwrap();
        fs::write(dir.join("src/extra.rs"), "fn b() {}\n").unwrap();
        fs::write(
            dir.join("docs/trees/tree_master.txt"),
            "/proj\n|-- /src\n|   |-- a.rs (ok)\n|   \\-- gone.rs (deleted)\n\\-- /docs\n    \\-- /trees\n        \\-- tree_master.txt (self)\n",
        )
        .unwrap();

        let rep = check_tree(&dir, "/docs/trees/tree_master.txt").unwrap();
        assert_eq!(rep.missing_on_disk, vec!["/src/gone.rs"]);
        assert_eq!(rep.undocumented, vec!["/src/extra.rs"]);
        assert_eq!(rep.non_canonical_lines, 0);

        let _ = fs::remove_dir_all(&dir);
    }
}
