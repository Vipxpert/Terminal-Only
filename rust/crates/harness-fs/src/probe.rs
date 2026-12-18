// /llm_harness/rust/crates/harness-fs/src/probe.rs
//! Read-only directory listing, glob search, grep, and line-range probes.

use globset::{Glob, GlobSet, GlobSetBuilder};
use regex::{Regex, RegexBuilder};
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrepMatch {
    pub rel_path: String,
    pub line_no: usize,
    pub line: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineProbe {
    pub total_lines: usize,
    pub start_line: usize,
    pub end_line: usize,
    pub lines: Vec<String>,
}

fn clean_rel(root: &Path, rel: &str) -> PathBuf {
    let trimmed = rel.trim().trim_start_matches('/');
    if trimmed.is_empty() || trimmed == "." {
        root.to_path_buf()
    } else {
        root.join(trimmed)
    }
}

fn is_skipped_dir(name: &str, include_all: bool) -> bool {
    if include_all {
        return false;
    }
    matches!(
        name,
        ".git" | "node_modules" | "target" | "__pycache__" | ".venv" | "venv"
    )
}

/// Non-recursive sorted directory listing (`/` suffix for subdirectories).
pub fn list_dir(root: &Path, rel_dir: &str, include_all: bool) -> Result<Vec<String>, String> {
    let target = clean_rel(root, rel_dir);
    let entries = fs::read_dir(&target)
        .map_err(|e| format!("cannot read directory '{}': {e}", target.display()))?;
    let mut out = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("dir entry error: {e}"))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if is_dir && is_skipped_dir(&name, include_all) {
            continue;
        }
        out.push(if is_dir { format!("{name}/") } else { name });
    }
    out.sort();
    Ok(out)
}

/// Recursive sorted listing of files under `rel_dir` (paths start with `/`).
pub fn list_recursive(root: &Path, rel_dir: &str, include_all: bool) -> Result<Vec<String>, String> {
    let target = clean_rel(root, rel_dir);
    if !target.exists() {
        return Err(format!("directory does not exist: '{}'", target.display()));
    }
    let mut out = Vec::new();
    for entry in WalkDir::new(&target)
        .into_iter()
        .filter_entry(|e| {
            e.depth() == 0
                || !e.file_type().is_dir()
                || !is_skipped_dir(&e.file_name().to_string_lossy(), include_all)
        })
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(root)
            .unwrap_or(entry.path())
            .to_string_lossy()
            .replace('\\', "/");
        out.push(format!("/{rel}"));
    }
    out.sort();
    Ok(out)
}

/// Find files matching a glob pattern under `root` (optionally scoped to `sub_dir`).
pub fn find_files(
    root: &Path,
    pattern: &str,
    sub_dir: Option<&str>,
) -> Result<Vec<String>, String> {
    let base = match sub_dir {
        Some(s) if !s.trim().is_empty() => clean_rel(root, s),
        _ => root.to_path_buf(),
    };
    let glob = Glob::new(pattern)
        .map_err(|e| format!("invalid glob '{pattern}': {e}"))?
        .compile_matcher();
    let mut matches = Vec::new();
    for entry in WalkDir::new(&base)
        .into_iter()
        .filter_entry(|e| {
            e.depth() == 0
                || !e.file_type().is_dir()
                || !is_skipped_dir(&e.file_name().to_string_lossy(), false)
        })
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(root)
            .unwrap_or(entry.path())
            .to_string_lossy()
            .replace('\\', "/");
        let fname = entry.file_name().to_string_lossy();
        if glob.is_match(&rel) || glob.is_match(fname.as_ref()) {
            matches.push(format!("/{rel}"));
        }
    }
    matches.sort();
    Ok(matches)
}

fn build_globset(globs: &[&str]) -> Result<Option<GlobSet>, String> {
    if globs.is_empty() {
        return Ok(None);
    }
    let mut builder = GlobSetBuilder::new();
    for g in globs {
        let trimmed = g.trim();
        if trimmed.is_empty() {
            continue;
        }
        let glob = Glob::new(trimmed).map_err(|e| format!("invalid filter glob '{trimmed}': {e}"))?;
        builder.add(glob);
    }
    builder
        .build()
        .map(Some)
        .map_err(|e| format!("globset build error: {e}"))
}

/// Search files for a literal or regex pattern.
pub fn grep_files(
    root: &Path,
    pattern: &str,
    is_regex: bool,
    case_insensitive: bool,
    globs: &[&str],
) -> Result<Vec<GrepMatch>, String> {
    let re: Regex = if is_regex {
        RegexBuilder::new(pattern)
            .case_insensitive(case_insensitive)
            .build()
            .map_err(|e| format!("invalid regex '{pattern}': {e}"))?
    } else {
        RegexBuilder::new(&regex::escape(pattern))
            .case_insensitive(case_insensitive)
            .build()
            .map_err(|e| format!("regex build error: {e}"))?
    };
    let globset = build_globset(globs)?;
    let mut out = Vec::new();
    for entry in WalkDir::new(root)
        .into_iter()
        .filter_entry(|e| {
            e.depth() == 0
                || !e.file_type().is_dir()
                || !is_skipped_dir(&e.file_name().to_string_lossy(), false)
        })
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(root)
            .unwrap_or(entry.path())
            .to_string_lossy()
            .replace('\\', "/");
        if let Some(ref gs) = globset {
            let fname = entry.file_name().to_string_lossy();
            if !gs.is_match(&rel) && !gs.is_match(fname.as_ref()) {
                continue;
            }
        }
        let Ok(bytes) = fs::read(entry.path()) else {
            continue;
        };
        if bytes.contains(&0) {
            continue; // skip binary files
        }
        let text = String::from_utf8_lossy(&bytes);
        for (idx, line) in text.lines().enumerate() {
            if re.is_match(line) {
                out.push(GrepMatch {
                    rel_path: format!("/{rel}"),
                    line_no: idx + 1,
                    line: line.to_string(),
                });
            }
        }
    }
    Ok(out)
}

/// Read a 1-based line range (`all`, `a-b`, or `line | +N`) from a file under `root`.
pub fn probe_lines(root: &Path, rel_path: &str, spec: &str) -> Result<LineProbe, String> {
    let full = clean_rel(root, rel_path);
    let text = fs::read_to_string(&full)
        .map_err(|e| format!("cannot read '{}': {e}", full.display()))?;
    let all_lines: Vec<String> = text
        .lines()
        .map(|l| l.trim_end_matches('\r').to_string())
        .collect();
    let total = all_lines.len();
    if total == 0 {
        return Ok(LineProbe {
            total_lines: 0,
            start_line: 0,
            end_line: 0,
            lines: Vec::new(),
        });
    }
    let s = spec.trim();
    let (start, end) = if s.eq_ignore_ascii_case("all") {
        (1usize, total)
    } else if let Some((a, b)) = s.split_once('|') {
        let center: usize = a
            .trim()
            .parse()
            .map_err(|_| format!("invalid line number in '{s}'"))?;
        let radius: usize = b
            .trim()
            .trim_start_matches('+')
            .parse()
            .map_err(|_| format!("invalid +N radius in '{s}'"))?;
        (center.saturating_sub(radius).max(1), (center + radius).min(total))
    } else if let Some((a, b)) = s.split_once('-') {
        let lo: usize = a
            .trim()
            .parse()
            .map_err(|_| format!("invalid start line in '{s}'"))?;
        let hi: usize = b
            .trim()
            .parse()
            .map_err(|_| format!("invalid end line in '{s}'"))?;
        (lo.max(1).min(total), hi.max(lo).min(total))
    } else {
        let one: usize = s.parse().map_err(|_| format!("invalid line spec '{s}'"))?;
        let clamped = one.max(1).min(total);
        (clamped, clamped)
    };
    Ok(LineProbe {
        total_lines: total,
        start_line: start,
        end_line: end,
        lines: all_lines[start - 1..end].to_vec(),
    })
}

/// Locate a named symbol (`def`, `class`, `fn`, `struct`, `enum`, `trait`, `impl`, `func`, `function`)
/// and return its enclosing block (indentation-based for `.py`, brace-balanced for C-like/Rust/Go/JS/TS).
pub fn probe_scope(
    root: &Path,
    rel_path: &str,
    symbol: &str,
    radius: usize,
) -> Result<LineProbe, String> {
    let full = clean_rel(root, rel_path);
    let text = fs::read_to_string(&full)
        .map_err(|e| format!("cannot read '{}': {e}", full.display()))?;
    let all_lines: Vec<String> = text
        .lines()
        .map(|l| l.trim_end_matches('\r').to_string())
        .collect();
    let total = all_lines.len();
    let sym = symbol.trim();
    if sym.eq_ignore_ascii_case("TOP") {
        let end = total.min(200);
        return Ok(LineProbe {
            total_lines: total,
            start_line: if total == 0 { 0 } else { 1 },
            end_line: end,
            lines: all_lines[..end].to_vec(),
        });
    }
    let pat = format!(
        r"^\s*(?:(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:unsafe\s+)?(?:extern\s+\S+\s+)?(?:fn|struct|enum|trait|impl|mod|type)|(?:async\s+)?def|class|func(?:\s*\([^)]*\))?|export\s+(?:default\s+)?(?:async\s+)?function|(?:async\s+)?function)\s+{}\b",
        regex::escape(sym)
    );
    let re = Regex::new(&pat).map_err(|e| format!("scope regex error: {e}"))?;
    let start_idx = all_lines
        .iter()
        .position(|l| re.is_match(l))
        .ok_or_else(|| format!("scope '{sym}' not found in {rel_path}"))?;

    let is_py = rel_path.ends_with(".py");
    let end_idx = if is_py {
        let base_indent = all_lines[start_idx]
            .bytes()
            .take_while(|b| *b == b' ' || *b == b'\t')
            .count();
        let mut last = start_idx;
        for (idx, line) in all_lines.iter().enumerate().skip(start_idx + 1) {
            if line.trim().is_empty() {
                continue;
            }
            let indent = line
                .bytes()
                .take_while(|b| *b == b' ' || *b == b'\t')
                .count();
            if indent <= base_indent {
                break;
            }
            last = idx;
        }
        last
    } else {
        let mut depth: i32 = 0;
        let mut seen_open = false;
        let mut last = start_idx;
        for (idx, line) in all_lines.iter().enumerate().skip(start_idx) {
            for ch in line.chars() {
                if ch == '{' {
                    depth += 1;
                    seen_open = true;
                } else if ch == '}' {
                    depth -= 1;
                }
            }
            last = idx;
            if seen_open && depth <= 0 {
                break;
            }
        }
        last
    };

    let lo = start_idx.saturating_sub(radius);
    let hi = (end_idx + radius).min(total.saturating_sub(1));
    Ok(LineProbe {
        total_lines: total,
        start_line: lo + 1,
        end_line: hi + 1,
        lines: all_lines[lo..=hi].to_vec(),
    })
}

/// Cross-reference search (`@XREF <symbol>`): whole-word matches across non-skipped workspace files.
pub fn xref_symbol(root: &Path, symbol: &str, cap: usize) -> Result<Vec<GrepMatch>, String> {
    let sym = symbol.trim();
    if sym.is_empty() {
        return Err("@XREF requires a symbol name".to_string());
    }
    let pat = format!(r"\b{}\b", regex::escape(sym));
    let mut hits = grep_files(root, &pat, true, false, &[])?;
    if cap > 0 && hits.len() > cap {
        hits.truncate(cap);
    }
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_finds_greps_and_probes_temp_dir() {
        let dir = std::env::temp_dir().join(format!("harness-fs-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("a.txt"), "alpha\nbeta\ngamma\n").unwrap();
        fs::write(dir.join("sub/b.rs"), "pub fn helper() {\n    println!(\"beta\");\n}\n\nfn other() {}\n").unwrap();
        fs::write(dir.join("sub/c.py"), "def greet():\n    return 'hi'\n\ndef bye():\n    return 'bye'\n").unwrap();

        let listed = list_dir(&dir, "/", false).unwrap();
        assert_eq!(listed, vec!["a.txt", "sub/"]);

        let rec = list_recursive(&dir, "/", false).unwrap();
        assert_eq!(rec, vec!["/a.txt", "/sub/b.rs", "/sub/c.py"]);

        let found = find_files(&dir, "*.rs", None).unwrap();
        assert_eq!(found, vec!["/sub/b.rs"]);

        let hits = grep_files(&dir, "beta", false, false, &[]).unwrap();
        assert_eq!(hits.len(), 2);

        let probed = probe_lines(&dir, "/a.txt", "2-3").unwrap();
        assert_eq!(probed.lines, vec!["beta", "gamma"]);

        let rs_scope = probe_scope(&dir, "/sub/b.rs", "helper", 0).unwrap();
        assert_eq!(rs_scope.start_line, 1);
        assert_eq!(rs_scope.end_line, 3);

        let py_scope = probe_scope(&dir, "/sub/c.py", "greet", 0).unwrap();
        assert_eq!(py_scope.start_line, 1);
        assert_eq!(py_scope.end_line, 2);

        let _ = fs::remove_dir_all(&dir);
    }
}
