// /llm_harness/rust/crates/harness-core/src/engine/r1/readonly.rs
//! harness.py L4089-4170 (Stage: Read-only directives): the project's files, @LIST_DIR and @XREF's text search.

use super::consts::*;
use super::git::run_git;
use super::graph::{graph_mode, graph_xref};
use super::io::{norm_nl, read_bytes, safe_rel};
use super::pyos::{os_path_isfile, os_path_join, os_path_relpath, os_path_splitext, py_splitlines};
use super::scope::def_info;
use super::search::{depth_label, split_depth, within_depth};
use super::stubs::print;
use regex::Regex;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;

// Comment (decision): types that are never code a chat needs to see in a listing; .json and .sql are left out on purpose, since configs and migrations are code
pub const JUNK_EXTS: &[&str] = &[".png", ".jpg", ".jpeg", ".gif", ".bmp", ".ico", ".webp", ".tif", ".tiff", ".psd", ".svgz", ".mp4", ".mov", ".avi", ".mkv", ".webm", ".mp3", ".wav", ".ogg", ".flac", ".m4a", ".zip", ".7z", ".rar", ".tar", ".gz", ".tgz", ".bz2", ".xz", ".parquet", ".feather", ".arrow", ".avro", ".orc", ".db", ".sqlite", ".sqlite3", ".pkl", ".pickle", ".npy", ".npz", ".h5", ".exe", ".dll", ".so", ".dylib", ".pyc", ".pyo", ".class", ".jar", ".o", ".obj", ".lib", ".a", ".pdb", ".woff", ".woff2", ".ttf", ".otf", ".eot", ".pdf", ".log"];

/// os.walk(base) with SKIP_DIRS pruned: every file's path relative to the current folder, '/'-separated. A link to a folder is not entered, as os.walk does by default.
fn walk_files(dir: &str, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<(String, bool, bool)> = rd.filter_map(|e| e.ok()).map(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        let p = e.path();
        (name, p.is_dir(), std::fs::symlink_metadata(&p).map_or(false, |m| m.file_type().is_symlink()))
    }).collect();
    entries.sort();
    for (name, is_dir, is_link) in entries {
        let path = os_path_join(&[dir, &name]);
        if is_dir {
            if !is_link && !SKIP_DIRS.contains(&name.as_str()) {
                walk_files(&path, out);
            }
        } else {
            out.push(os_path_relpath(&path, ".").replace('\\', "/"));
        }
    }
}

/// Files under base: tracked plus untracked-but-not-ignored in git mode, else a walk that skips tool and build folders.
pub fn repo_files(base: &str) -> Vec<String> {
    repo_files_where(base, &|_| true)
}

/// repo_files of only the names `wanted` takes: no other file is looked at.
// Comment (constraint): git also names tracked files that are gone, so each name is looked up on disk, one round trip apiece on a network drive: a caller that needs a few of them says which first
pub fn repo_files_where(base: &str, wanted: &dyn Fn(&str) -> bool) -> Vec<String> {
    let (rc, out) = if gv(&MODE) == "git" { let (rc, o, _) = run_git(&["ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", base]); (rc, o) } else { (1, String::new()) };
    let mut files: Vec<String> = Vec::new();
    if rc == 0 {
        files = out.split('\0').filter(|p| !p.is_empty() && wanted(p) && os_path_isfile(p)).map(String::from).collect();
    } else {
        walk_files(base, &mut files);
        files.retain(|f| wanted(f));
    }
    files.into_iter().filter(|f| {
        let parts: Vec<&str> = f.split('/').collect();
        !parts[..parts.len() - 1].iter().any(|d| SKIP_DIRS.contains(d))
    }).collect::<BTreeSet<_>>().into_iter().collect()
}

static ALL_FLAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\|\s*all\s*").unwrap());

/// The '| all' flags of a listing (re r"\|\s*all\s*(?=\||$)"): the argument without them, and whether there was one.
// Comment (workaround): regex crate has no lookaround/backreferences; was r"\|\s*all\s*(?=\||$)"
pub fn strip_all_flag(arg: &str) -> (String, bool) {
    let mut out = String::new();
    let mut last = 0;
    let mut found = false;
    for m in ALL_FLAG.find_iter(arg) {
        let rest = &arg[m.end()..];
        if rest.is_empty() || rest.starts_with('|') || rest == "\n" {
            out.push_str(&arg[last..m.start()]);
            last = m.end();
            found = true;
        }
    }
    out.push_str(&arg[last..]);
    (out, found)
}

pub fn run_list(arg: &str, recursive: bool) {
    let (arg, show_all) = strip_all_flag(arg);
    let (arg, depth) = split_depth(&arg);
    let dp = safe_rel(&arg, true);
    let label = if recursive { "RECURSIVE" } else { "NON-RECURSIVE" };
    let Some(dp) = dp.filter(|d| Path::new(d).is_dir()) else {
        print(&format!("\n=== DIR LISTING ({}): /{} ({}){} ===", label, arg.trim().trim_start_matches('/'), crate::engine::r1::probe::not_found_label(arg.trim().trim_start_matches('/')), crate::engine::r1::probe::worker_hint_here(&arg)));
        return;
    };
    let shown_dp = if dp == "." { "" } else { dp.as_str() };
    print(&format!("\n=== DIR LISTING ({}): /{}{} ===", label, shown_dp, depth_label(depth)));
    let mut rows: Vec<String> = if recursive {
        repo_files(&dp).into_iter().filter(|r| within_depth(r, shown_dp, depth)).collect()
    } else {
        let mut names: Vec<String> = std::fs::read_dir(&dp).map_or(Vec::new(), |rd| rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect());
        names.sort();
        names.into_iter().filter(|x| x != ".git").map(|x| if Path::new(&os_path_join(&[&dp, &x])).is_dir() { format!("{}/", x) } else { x }).collect()
    };
    // Comment (decision): a listing is for finding code, so what .gitignore excludes and binary or media files are counted instead of listed, and '| all' lists them (the owner's request)
    let mut hidden: Vec<String> = Vec::new();
    if !show_all {
        let base = if dp == "." { String::new() } else { format!("{}/", dp.replace('\\', "/").trim_end_matches('/')) };
        let mut ignored: HashSet<String> = HashSet::new();
        if !recursive && gv(&MODE) == "git" && !rows.is_empty() {
            let paths: Vec<String> = rows.iter().map(|x| format!("{}{}", base, x)).collect();
            let mut a = vec!["check-ignore", "--"];
            a.extend(paths.iter().map(String::as_str));
            ignored = py_splitlines(&run_git(&a).1).into_iter().map(|l| l.to_string()).collect();
        }
        let mut keep = Vec::new();
        for x in rows {
            let junk = !x.ends_with('/') && JUNK_EXTS.contains(&os_path_splitext(&x).1.to_lowercase().as_str());
            if junk || ignored.contains(&format!("{}{}", base, x)) { hidden.push(x) } else { keep.push(x) }
        }
        rows = keep;
    }
    for x in rows.iter().take(LIST_CAP) {
        print(&format!("  {}", x));
    }
    if rows.len() > LIST_CAP {
        print(&format!("  ... +{} more (list a subfolder)", rows.len() - LIST_CAP));
    }
    if !hidden.is_empty() {
        let mut kinds: HashMap<String, usize> = HashMap::new();
        for h in &hidden {
            let k = os_path_splitext(h.trim_end_matches('/')).1.to_lowercase();
            *kinds.entry(if k.is_empty() { "ignored".to_string() } else { k }).or_insert(0) += 1;
        }
        let mut most: Vec<(String, usize)> = kinds.into_iter().collect();
        most.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        print(&format!("  ({} hidden, ignored by .gitignore or binary/media: {}; add '| all' to list them)", hidden.len(), most.iter().take(6).map(|(k, n)| format!("{} {}", k, n)).collect::<Vec<_>>().join(", ")));
    }
}

/// @XREF <symbol> is a text search; '| callers|callees|impact|tests|status|related' asks the intelligence provider boundary.
pub fn run_xref(arg: &str) {
    let (sym, mode) = arg.split_once('|').unwrap_or((arg, ""));
    let (sym, mode) = (sym.trim(), mode.trim().to_lowercase());
    if mode.is_empty() {
        if sym.eq_ignore_ascii_case("status") {
            return graph_xref("", "status");
        }
        return xref_text(sym, true);
    }
    if !super::graph::is_xref_intel_mode(&mode) {
        print(&format!("\n=== XREF: {} | {} ===", sym, mode));
        print(&format!("  [WARNING] unknown @XREF mode '{}' -> use callers, callees, impact, tests, status or related", mode));
        return;
    }
    graph_xref(sym, &mode);
}

fn ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// Whether needle stands in line as a whole word (no letter, digit, _ or $ on either side).
// Comment (workaround): regex crate has no lookaround/backreferences; was r"(?<![\w$])" + re.escape(sym) + r"(?![\w$])"
pub fn word_occurs(line: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    line.match_indices(needle).any(|(i, _)| !line[..i].chars().next_back().map_or(false, ident_char) && !line[i + needle.len()..].chars().next().map_or(false, ident_char))
}

/// Whole-word references to a symbol across the repo, definitions first.
pub fn xref_text(sym: &str, header: bool) {
    if header {
        print(&format!("\n=== XREF: {} ===", sym));
    }
    if sym.is_empty() {
        return;
    }
    let needle = sym.strip_suffix("()").unwrap_or(sym);
    let (mut defs, mut refs) = (Vec::new(), Vec::new());
    for rel in repo_files(".") {
        if std::fs::metadata(&rel).map_or(true, |m| m.len() > 1000000) {
            continue;
        }
        let Ok(raw) = read_bytes(&rel) else { continue };
        if raw[..raw.len().min(4096)].contains(&0) {
            continue;
        }
        for (i, l) in norm_nl(&String::from_utf8_lossy(&raw)).split('\n').enumerate() {
            if word_occurs(l, needle) {
                let row = format!("/{}:{}: {}", rel, i + 1, l.trim().chars().take(140).collect::<String>());
                if def_info(l).map_or(false, |(name, _)| name == needle) { defs.push(row) } else { refs.push(row) }
            }
        }
    }
    for row in &defs {
        print(&format!("  DEF  {}", row));
    }
    for row in refs.iter().take(XREF_CAP) {
        print(&format!("  ref  {}", row));
    }
    if refs.len() > XREF_CAP {
        print(&format!("  ... +{} more references (narrow the symbol)", refs.len() - XREF_CAP));
    }
    if defs.is_empty() && refs.is_empty() {
        print("  (no matches)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_flags_and_words() {
        assert_eq!(strip_all_flag("/src | all"), ("/src ".to_string(), true));
        assert_eq!(strip_all_flag("/src | ALL | depth 2"), ("/src | depth 2".to_string(), true));
        assert_eq!(strip_all_flag("/src | allx"), ("/src | allx".to_string(), false));
        assert!(word_occurs("x = foo(1)", "foo") && !word_occurs("foobar()", "foo") && !word_occurs("$foo", "foo") && !word_occurs("a_foo", "foo"));
        assert!(word_occurs("call foo", "foo") && !word_occurs("", "foo"));
    }
}
