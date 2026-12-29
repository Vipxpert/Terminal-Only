// /llm_harness/rust/crates/harness-core/src/engine/r4/kb_facts.rs
//! harness.py L22851-22965: what a project says it uses (a bounded walk for extensions, file names, manifests and import lines), the library parsed once per run, and where project and inbox knowledge live.

use super::knowledge::kb_entries;
use super::mode::{clone_role, is_harness_clone, roles_path};
use super::stubs::{home_dir, install_source};
use crate::engine::r1::pyos::{os_path_join, os_path_realpath, os_path_relpath, os_path_splitext};
use crate::engine::r1::{gv, load_json, _FOOTER_GIT, WORKSPACE_NOTES_DIR};
use crate::engine::r2::filecache::FileCache;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::sync::{LazyLock, Mutex};

pub const KB_SKIP_DIRS: &[&str] = &["node_modules", "venv", "__pycache__", "dist", "build", "target", "bin", "obj", "Library", "Temp", "Packages"];
pub const KB_MANIFESTS: &[&str] = &["package.json", "go.mod", "cargo.toml", "pom.xml", "pyproject.toml", "pipfile", "setup.py", "setup.cfg", "composer.json", "gemfile", "build.gradle", "build.gradle.kts", "environment.yml"];
pub const KB_CODE_EXTS: &[&str] = &[".py", ".js", ".mjs", ".cjs", ".ts", ".tsx", ".jsx", ".vue", ".go", ".rs", ".cs", ".java", ".kt", ".php", ".c", ".h", ".cpp", ".hpp"];

/// (extensions, file names, manifests as (path, lower-case text), imports as (path, line)).
pub type KbFacts = (BTreeSet<String>, BTreeSet<String>, Vec<(String, String)>, Vec<(String, String)>);

// Comment (workaround): r1's _FOOTER_GIT holds only git results, so the walk's result lives here and counts only while _FOOTER_GIT holds the marker key the walk put there (the same lifetime as Python's entry in that dict)
static KB_FACTS_CACHE: LazyLock<Mutex<HashMap<String, KbFacts>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// A listed file's size and time: from the listing itself, or from what a link points to.
fn file_meta(ent: &std::fs::DirEntry, path: &str) -> Option<std::fs::Metadata> {
    ent.metadata().ok().filter(|m| !m.file_type().is_symlink()).or_else(|| std::fs::metadata(path).ok())
}

fn first_lines(path: &str, n: usize) -> std::io::Result<Vec<String>> {
    let raw = std::fs::read(path)?;
    let text = String::from_utf8_lossy(&raw).replace("\r\n", "\n").replace('\r', "\n");
    Ok(text.split_inclusive('\n').take(n).map(|l| l.trim().to_lowercase()).collect())
}

/// What the project itself says it uses: (extensions, file names, manifests, imports); manifests are (path, lower-case text) pairs and imports (path, line) pairs, so a reason can name the file. A bounded walk: dependency, build and hidden folders are skipped, at most 3000 files, 300 code files (their first 120 lines) and manifests up to 200 KB; in a .csproj or .fsproj only the PackageReference lines count.
pub fn kb_project_facts(root: &str) -> KbFacts {
    // Comment (workaround): swarm_smoke_w17 (2026-12-14): one footer walked the project 4 times for the knowledge lines, 15 s on an SSHFS drive inside agy's sandbox; while the footer prints, the walk is done once
    let ck = format!("kb_facts\u{0}{}", os_path_realpath(root));
    let active = _FOOTER_GIT.lock().unwrap().as_ref().map(|c| c.contains_key(&ck));
    if active == Some(true) {
        if let Some(f) = KB_FACTS_CACHE.lock().unwrap().get(&ck) {
            return f.clone();
        }
    }
    let mut facts: KbFacts = (BTreeSet::new(), BTreeSet::new(), Vec::new(), Vec::new());
    let (mut seen, mut code) = (0usize, 0usize);
    // Comment (constraint): up to 300 source files were opened on every run for their import lines, 7 s on an SSHFS drive (2026-12-28); what a file said is kept until its size or time changes
    let _place = crate::engine::r1::footer_more::hang_place("reading the project's files to see which technologies it uses");
    let mut cache = FileCache::open("facts", &os_path_realpath(root));
    let mut stack: Vec<String> = vec![root.to_string()];
    'walk: while let Some(dirpath) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dirpath) else { continue };
        let (mut dirs, mut files): (Vec<String>, Vec<(String, std::fs::DirEntry)>) = (Vec::new(), Vec::new());
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            // Comment (constraint): the listing already says what an entry is; asking the drive about each one again costs a round trip apiece, so only a link is asked for what it points to
            let is_dir = match ent.file_type() {
                Ok(t) if !t.is_symlink() => t.is_dir(),
                _ => ent.path().is_dir(),
            };
            if is_dir { dirs.push(name) } else { files.push((name, ent)) }
        }
        let rel = os_path_relpath(&dirpath, root);
        let deep = rel.matches(std::path::MAIN_SEPARATOR).count() >= 3;
        dirs = if deep { Vec::new() } else { dirs.into_iter().filter(|d| !KB_SKIP_DIRS.contains(&d.as_str()) && !d.starts_with('.')).collect() };
        for (fname, ent) in &files {
            seen += 1;
            if seen > 3000 {
                break 'walk;
            }
            let (low, path) = (fname.to_lowercase(), os_path_join(&[&dirpath, fname]));
            let ext = os_path_splitext(&low).1;
            let shown = os_path_relpath(&path, root).replace(std::path::MAIN_SEPARATOR, "/");
            facts.1.insert(low.clone());
            if !ext.is_empty() {
                facts.0.insert(ext.clone());
            }
            if low.starts_with("requirements") || KB_MANIFESTS.contains(&low.as_str()) || ext == ".csproj" || ext == ".fsproj" {
                let Some(md) = file_meta(ent, &path) else { continue };
                if md.len() <= 200000 {
                    let body = cache.get(&shown, &md, || {
                        let raw = std::fs::read(&path).ok()?;
                        let mut body = String::from_utf8_lossy(&raw).replace("\r\n", "\n").replace('\r', "\n").to_lowercase();
                        if ext == ".csproj" || ext == ".fsproj" {
                            // Comment (constraint): a generated project file (Unity's lists the engine's assemblies) can name libraries the project never uses; only its PackageReference lines declare what it depends on
                            body = body.split('\n').filter(|l| l.contains("packagereference")).collect::<Vec<_>>().join("\n");
                        }
                        Some(json!(body))
                    });
                    let Some(Value::String(body)) = body else { continue };
                    facts.2.push((shown, body));
                }
            } else if KB_CODE_EXTS.contains(&ext.as_str()) && code < 300 {
                code += 1;
                let Some(md) = file_meta(ent, &path) else { continue };
                let lines = cache.get(&shown, &md, || first_lines(&path, 120).ok().map(|l| json!(l.into_iter().filter(|s| kb_import_line(s)).collect::<Vec<_>>())));
                let Some(Value::Array(lines)) = lines else { continue };
                facts.3.extend(lines.iter().filter_map(Value::as_str).map(|s| (shown.clone(), s.to_string())));
            }
        }
        for d in dirs.iter().rev() {
            stack.push(os_path_join(&[&dirpath, d]));
        }
    }
    cache.save();
    if let Some(c) = _FOOTER_GIT.lock().unwrap().as_mut() {
        c.insert(ck.clone(), (0, String::new(), String::new()));
        KB_FACTS_CACHE.lock().unwrap().insert(ck, facts.clone());
    }
    facts
}

/// A stripped, lower-case source line that imports something, in the languages the library covers.
pub fn kb_import_line(s: &str) -> bool {
    ["import ", "from ", "using ", "use ", "#include", "require", "const ", "package ", "@import"].iter().any(|p| s.starts_with(p)) || s.contains("require(")
}

/// kb_project_facts for one file: its extension, its name and, in a code file, its import lines among the first 120; a manifest's dependency list is left out, since it names every technology of the project and the project-wide [KNOWLEDGE] line covers those.
pub fn kb_file_facts(rel: &str) -> KbFacts {
    let low = crate::engine::r1::pyos::os_path_basename(rel).to_lowercase();
    let ext = os_path_splitext(&low).1;
    let mut imports = Vec::new();
    if KB_CODE_EXTS.contains(&ext.as_str()) {
        if let Ok(lines) = first_lines(rel, 120) {
            let shown = rel.replace('\\', "/").trim_start_matches('/').to_string();
            imports.extend(lines.into_iter().filter(|s| kb_import_line(s)).map(|s| (shown.clone(), s)));
        }
    }
    let exts: BTreeSet<String> = if ext.is_empty() { BTreeSet::new() } else { BTreeSet::from([ext]) };
    (exts, BTreeSet::from([low]), Vec::new(), imports)
}

/// _KB_LIBRARY: empty, or one element holding the library's entries as an array (parsed once per run).
pub static _KB_LIBRARY: Mutex<Vec<Value>> = Mutex::new(Vec::new());

/// The library's entries, parsed once per run.
pub fn kb_library() -> Vec<Value> {
    if _KB_LIBRARY.lock().unwrap().is_empty() {
        let e = kb_entries(None);
        _KB_LIBRARY.lock().unwrap().push(Value::Array(e));
    }
    _KB_LIBRARY.lock().unwrap()[0].as_array().cloned().unwrap_or_default()
}

/// Project-specific knowledge tracked inside the project (.llm_harness/knowledge, or the clone's home folder when CLONE_ROLE == 'user').
pub fn kb_project_dir() -> String {
    os_path_join(&[&gv(&WORKSPACE_NOTES_DIR), "knowledge"])
}

/// Whether this machine's user is an owner or contributor of Terminal-Only, allowed to contribute to global knowledge (llm_harness/knowledge via kb_inbox).
pub fn kb_can_contribute_global() -> bool {
    match std::env::var("LLM_HARNESS_KB_GLOBAL").as_deref() {
        Ok("1") => return true,
        Ok("0") => return false,
        _ => {}
    }
    if is_harness_clone(".") {
        return clone_role(".") == "contributor";
    }
    let roles = load_json(&roles_path(), json!({}));
    if roles.as_object().map_or(false, |o| o.values().any(|v| v == "contributor")) {
        return true;
    }
    let src = install_source();
    if !src.is_empty() && is_harness_clone(&src) {
        let Ok(cur) = std::env::current_dir() else { return false };
        if std::env::set_current_dir(&src).is_err() {
            return false;
        }
        let r = clone_role(".") == "contributor";
        let _ = std::env::set_current_dir(cur);
        return r;
    }
    false
}

/// Global knowledge entries added by a Terminal-Only owner or contributor wait here, under the harness home, until the harness repository's chat folds them into knowledge/<technology>.txt (LLM_HARNESS_KB_INBOX moves it).
pub fn kb_inbox_dir() -> String {
    std::env::var("LLM_HARNESS_KB_INBOX").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| os_path_join(&[&home_dir(), "kb_inbox"]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn project_facts_match_python() {
        let base = std::env::temp_dir().join("r4_kbfacts");
        let _ = std::fs::remove_dir_all(&base);
        let w = |p: &str, t: &str| {
            let f = base.join(p);
            crate::storage::make_dirs(f.parent().unwrap()).unwrap();
            std::fs::write(f, t).unwrap();
        };
        w("a.py", "import os\nfrom x import y\n  X = 1\nconst z = require('q')\n");
        w("package.json", "{\"Dependencies\": {\"React\": \"1\"}}\r\n");
        w("node_modules/x.js", "import a\n");
        w(".hidden/y.py", "import b\n");
        w("sub/requirements-dev.txt", "Flask==1\n");
        w("sub/p.csproj", "<Project>\n<PackageReference Include=\"Newtonsoft\" />\n<Reference Include=\"UnityEngine\" />\n</Project>\n");
        w("sub/main.RS", "use serde;\nfn main() {}\n");
        w("d1/d2/d3/top.go", "package main\n");
        w("d1/d2/d3/d4/deep.go", "package deep\n");
        w("Makefile", "all:\n");
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let b = base.to_string_lossy().to_string();
        let py = format!("import sys, json, os; sys.path.insert(0, {:?} + '/archive'); import harness as h\nr = {:?}\nf = h.kb_project_facts(r)\ng = h.kb_file_facts(os.path.join(r, 'a.py'))\nprint(json.dumps([[sorted(f[0]), sorted(f[1]), f[2], f[3]], [sorted(g[0]), sorted(g[1]), g[2], g[3]], [h.kb_import_line(s) for s in ('use x', 'x = require(1)', 'export y', '#include <a>')]]))", root, b);
        let Ok(out) = Command::new("python3").arg("-c").arg(&py).output() else { return };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let f = kb_project_facts(&b);
        assert_eq!(json!([f.0, f.1, f.2, f.3]), want[0], "kb_project_facts");
        let g = kb_file_facts(&os_path_join(&[&b, "a.py"]));
        assert_eq!(json!([g.0, g.1, g.2, g.3]), want[1], "kb_file_facts");
        assert_eq!(json!(["use x", "x = require(1)", "export y", "#include <a>"].map(kb_import_line)), want[2]);
    }
}
