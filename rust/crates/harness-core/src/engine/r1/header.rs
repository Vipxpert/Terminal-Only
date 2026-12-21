// /llm_harness.swarm-readme-intro-integrate/rust/crates/harness-core/src/engine/r1/header.rs
//! harness.py L206-260 (Stage: Line-1 header and tree glyphs): the '/<project>/<path>' first-line comment.

use super::consts::*;
use super::io::load_json;
use super::pyos::*;
use regex::Regex;
use serde_json::json;
use std::sync::{LazyLock, Mutex};

// Comment (decision): this table is how the harness learns a language's comment syntax: a line marker ('// ', '# ', '-- ') or, for formats that only have block comments (HTML, XML, CSS), an opening marker plus a closing suffix; the first-line header, its repair and its placement all read it, so a new language is one more entry here
pub const HDR_PREFIX: &[(&str, &str)] = &[
    (".py", "# "), (".sh", "# "), (".txt", "# "), (".yaml", "# "), (".yml", "# "), (".toml", "# "), (".ps1", "# "),
    (".go", "// "), (".js", "// "), (".mjs", "// "), (".cjs", "// "), (".jsx", "// "), (".ts", "// "), (".tsx", "// "),
    (".c", "// "), (".h", "// "), (".cpp", "// "), (".cc", "// "), (".cxx", "// "), (".hpp", "// "), (".hh", "// "),
    (".cs", "// "), (".java", "// "), (".kt", "// "), (".kts", "// "), (".rs", "// "), (".swift", "// "), (".dart", "// "), (".scala", "// "), (".php", "// "),
    (".sql", "-- "), (".lua", "-- "),
    (".vue", "<!-- "), (".html", "<!-- "), (".htm", "<!-- "), (".xml", "<!-- "), (".css", "/* "), (".scss", "/* "),
    (".cmd", ":: # "), (".bat", ":: # "),
];
pub const HDR_SUFFIX: &[(&str, &str)] = &[(".vue", " -->"), (".html", " -->"), (".htm", " -->"), (".xml", " -->"), (".css", " */"), (".scss", " */")];

/// dict.get on one of the tables above.
pub fn table_get(table: &[(&'static str, &'static str)], key: &str) -> Option<&'static str> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

pub static HDR_LIKE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:# |// |-- |:: # )/\S+$|^<!-- /\S+ -->$|^/\* /\S+ \*/$").unwrap());
pub static CODING_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[ \t\x0c]*#.*?coding[:=][ \t]*[-\w.]+").unwrap());
pub static _PROJECT: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn project_name() -> String {
    let mut p = _PROJECT.lock().unwrap();
    if p.is_empty() {
        let cfg = load_json(&gv(&CONFIG_PATH), json!({}));
        let name = cfg.get("project").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(String::from);
        p.push(name.unwrap_or_else(|| {
            let (rc, common, _) = crate::engine::r1::git::run_git(&["rev-parse", "--path-format=absolute", "--git-common-dir"]);
            name_from_common_dir(if rc == 0 { common.trim() } else { "" }, &os_path_abspath("."))
        }));
    }
    p[0].clone()
}

// Comment (decision): owner 2026-12-21: a worktree folder (llm_harness.swarm-<team>-<branch>) wrote its own folder name into every line-1 header it touched, so branches from different worktrees conflicted on line 1 of shared files when merged; the project is named after the main checkout, the folder holding git's common .git, and a folder with no git keeps its own name
/// The project name for line-1 headers: the folder of git's common .git dir (the main checkout, also from a worktree), else the current folder.
pub fn name_from_common_dir(common: &str, cwd: &str) -> String {
    let c = common.trim_end_matches(['/', '\\']);
    if !c.is_empty() && os_path_basename(c) == ".git" {
        let n = os_path_basename(&os_path_dirname(c));
        if !n.is_empty() {
            return n;
        }
    }
    os_path_basename(cwd)
}

/// Keep the '/<project>/<path>' comment as the first line, below a shebang or coding cookie when present.
pub fn ensure_line1_header(rel: &str, text: &str) -> (String, &'static str) {
    let ext = os_path_splitext(rel).1.to_lowercase();
    let prefix = match table_get(HDR_PREFIX, &ext) {
        Some(p) => p,
        None => return (text.to_string(), "N/A"),
    };
    if os_path_abspath(".") == *SELF_DIR {
        return (text.to_string(), "N/A");
    }
    let mut lines: Vec<String> = text.split('\n').map(String::from).collect();
    let hdr = format!("{}/{}/{}{}", prefix, project_name(), rel, table_get(HDR_SUFFIX, &ext).unwrap_or(""));
    let mut status = "Valid";
    if lines.len() > 1 && HDR_LIKE.is_match(&lines[0]) && lines[1].starts_with("#!") {
        lines.swap(0, 1);
        status = "Auto-Repaired";
    }
    let mut idx = if lines[0].starts_with("#!") { 1 } else { 0 };
    if ext == ".py" && idx < lines.len() && CODING_RE.is_match(&lines[idx]) {
        idx += 1;
    }
    // Comment (constraint): some formats must open with their own line, so the header goes below it: an HTML doctype (a comment above it puts old browsers into quirks mode), an XML declaration (it must be the very first thing in the file), and PHP's opening tag (a PHP file that starts with plain text is left alone, because a comment above the tag would be sent to the browser as text)
    if idx < lines.len()
        && (((ext == ".html" || ext == ".htm") && lines[idx].trim_start().to_lowercase().starts_with("<!doctype"))
            || (ext == ".xml" && lines[idx].starts_with("<?xml"))
            || (ext == ".php" && lines[idx].starts_with("<?php")))
    {
        idx += 1;
    }
    if ext == ".php" && !(idx > 0 && lines[idx - 1].starts_with("<?php")) {
        return (lines.join("\n"), "N/A");
    }
    if idx < lines.len() && lines[idx] == hdr {
        return (lines.join("\n"), status);
    }
    if idx < lines.len() && HDR_LIKE.is_match(&lines[idx]) {
        lines[idx] = hdr;
    } else {
        lines.insert(idx, hdr);
    }
    (lines.join("\n"), "Auto-Repaired")
}

pub fn is_tree_file(rel: &str) -> bool {
    rel.starts_with("docs/trees/") && rel.ends_with(".txt")
}

static TREE_MID_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^( *)\|-- +").unwrap());
static TREE_END_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^( *)[\\`]-- +").unwrap());

/// Tree files only: ASCII connectors -> box glyphs, vertical guide bars -> spaces.
pub fn sanitize_tree(rel: &str, text: &str) -> String {
    if !is_tree_file(rel) {
        return text.to_string();
    }
    let t = TREE_MID_RE.replace_all(text, |c: &regex::Captures| format!("{}{}", &c[1], T_MID));
    let t = TREE_END_RE.replace_all(&t, |c: &regex::Captures| format!("{}{}", &c[1], T_END));
    t.replace(&format!("{}   ", T_BAR), "    ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line1_header() {
        _PROJECT.lock().unwrap().clear();
        _PROJECT.lock().unwrap().push("p".into());
        assert_eq!(ensure_line1_header("a.rs", "fn x() {}"), ("// /p/a.rs\nfn x() {}".into(), "Auto-Repaired"));
        assert_eq!(ensure_line1_header("a.rs", "// /p/a.rs\nx"), ("// /p/a.rs\nx".into(), "Valid"));
        assert_eq!(ensure_line1_header("b.py", "# /old/b.py\n#!/usr/bin/env python3\nx"), ("#!/usr/bin/env python3\n# /p/b.py\nx".into(), "Auto-Repaired"));
        assert_eq!(ensure_line1_header("c.py", "# -*- coding: utf-8 -*-\nx"), ("# -*- coding: utf-8 -*-\n# /p/c.py\nx".into(), "Auto-Repaired"));
        assert_eq!(ensure_line1_header("i.html", "<!DOCTYPE html>\n<p>"), ("<!DOCTYPE html>\n<!-- /p/i.html -->\n<p>".into(), "Auto-Repaired"));
        assert_eq!(ensure_line1_header("x.php", "plain"), ("plain".into(), "N/A"));
        assert_eq!(ensure_line1_header("x.md", "t"), ("t".into(), "N/A"));
        assert_eq!(name_from_common_dir("/w/llm_harness/.git", "/w/llm_harness.swarm-a-b"), "llm_harness", "a worktree is named after its main checkout");
        assert_eq!(name_from_common_dir("/w/proj/.git/", "/w/proj"), "proj");
        assert_eq!(name_from_common_dir("", "/w/plain"), "plain", "no git: the folder's own name");
        assert_eq!(name_from_common_dir("/w/repo.git", "/w/x"), "x", "a bare common dir is not a checkout name");
        assert!(is_tree_file("docs/trees/tree_master.txt") && !is_tree_file("docs/tree.txt"));
        let t = sanitize_tree("docs/trees/t.txt", "/p\n    |-- a.py\n    \\-- b.py\n\u{2502}   x");
        assert_eq!(t, format!("/p\n    {}a.py\n    {}b.py\n    x", T_MID, T_END));
    }
}
