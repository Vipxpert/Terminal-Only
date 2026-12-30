// /llm_harness/rust/crates/harness-core/src/engine/r3/opsexpand.rs
// harness.py 17546-17798: pruning emptied folders, expanding folder @RENAME / @DELETE_FILE and @TEXT_REPLACE into per-file ops, @SIDE and read-only checks, @REDO, the saved runs, the state and goal, and the GOAL footer lines.

use super::stubs::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;

/// After files left their folders, remove each emptied folder above them, up to the workspace root; a folder holding only __pycache__ counts as empty. -> (removed folders, [(folder, error)]).
pub fn prune_emptied_parents(paths: &[String]) -> (Vec<String>, Vec<(String, std::io::Error)>) {
    let (mut gone, mut kept) = (vec![], vec![]);
    for p in paths {
        let mut d = dirname(p);
        while !d.is_empty() {
            if !isdir(&d) {
                d = dirname(&d);
                continue;
            }
            let names: Vec<String> = std::fs::read_dir(&d).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
            if !names.is_empty() && !names.iter().all(|n| n == "__pycache__" && isdir(&join(&[&d, n]))) {
                break;
            }
            let res = (|| -> std::io::Result<()> {
                for n in &names {
                    std::fs::remove_dir_all(join(&[&d, n]))?;
                }
                std::fs::remove_dir(&d)
            })();
            match res {
                Ok(()) => gone.push(d.clone()),
                Err(e) => {
                    kept.push((d.clone(), e));
                    break;
                }
            }
            d = dirname(&d);
        }
    }
    (gone, kept)
}

pub fn report_pruned(result: &(Vec<String>, Vec<(String, std::io::Error)>)) {
    let (gone, kept) = result;
    if !gone.is_empty() {
        let mut g2: Vec<String> = gone.clone();
        g2.sort();
        g2.dedup();
        println!("\n  [FOLDERS REMOVED] {} (emptied)", g2.iter().map(|d| format!("/{d}")).collect::<Vec<_>>().join(", "));
    }
    for (d, e) in kept {
        let who = lock_holders(d);
        let hint = if !who.is_empty() {
            format!("held open by {}", who.join(", "))
        } else if e.kind() == std::io::ErrorKind::PermissionDenied {
            "something has it open (a terminal, editor or watcher whose working folder is inside it): close it and remove the folder by hand, or install psutil to name the holder".into()
        } else {
            py_oserror(e, d)
        };
        println!("  [FOLDER KEPT] /{d} could not be removed: {hint}");
    }
}

/// os.walk(top), top-down: (folder, subfolder names, file names) per folder, symbolic links to folders listed but not entered.
fn walk(top: &str) -> Vec<(String, Vec<String>, Vec<String>)> {
    let mut out = vec![];
    let mut stack = vec![top.to_string()];
    while let Some(root) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        let (mut dirs, mut files) = (vec![], vec![]);
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let p = e.path();
            if p.is_dir() {
                dirs.push(name);
            } else {
                files.push(name);
            }
        }
        for d in dirs.iter().rev() {
            let p = join(&[&root, d]);
            if !std::fs::symlink_metadata(&p).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
                stack.push(p);
            }
        }
        out.push((root, dirs, files));
    }
    out
}

fn norm(s: &str) -> String {
    s.trim().replace('\\', "/").trim_matches('/').to_string()
}

fn fsize(p: &str) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

fn blocked(op: &Value, why: String) -> Value {
    let mut o = op.clone();
    o["blocked"] = json!(why);
    o
}

fn ops_of(p: &Value) -> Vec<Value> {
    vget(p, "ops").as_array().cloned().unwrap_or_default()
}

/// @RENAME on a folder becomes one rename per file. Refused whole when the destination exists, the folder holds a symbolic link, or the move would be into itself.
pub fn expand_rename_ops(p: &mut Value) {
    let mut out = vec![];
    for op in ops_of(p) {
        let src = norm(&vtext(vget(&op, "file")));
        let dst = norm(&vtext(vget(&op, "to")));
        if op["type"] != "rename" || truthy(vget(&op, "malformed")) || truthy(vget(&op, "blocked")) || src.is_empty() || !isdir(&src) || isfile(&src) {
            out.push(op);
            continue;
        }
        let mut why = String::new();
        if safe_rel(&src, false).is_none() || safe_rel(if dst.is_empty() { "." } else { &dst }, false).is_none() {
            why = "a folder inside the repository, away from git and harness internals, is needed on both sides".into();
        // Comment (constraint): os.path.normcase turns "/" into "\" on Windows, which made the "into itself" test miss and let a folder move into itself; compare lowercased forward-slash paths instead
        } else if src == dst {
            why = "the source and the destination are the same folder".into();
        } else if src.to_lowercase() == dst.to_lowercase() {
            why = "this would only change the case, which is the same folder on Windows and macOS; rename it through an intermediate name".into();
        } else if dst.to_lowercase().starts_with(&format!("{}/", src.to_lowercase())) {
            why = "a folder cannot be moved into itself".into();
        } else if Path::new(&dst).exists() && (isfile(&dst) || std::fs::read_dir(&dst).map(|mut r| r.next().is_some()).unwrap_or(false)) {
            why = format!("/{dst} already exists and is not empty; move into a free path, or move its files one by one");
        }
        let mut files: Vec<String> = vec![];
        for (root, dirs, fs) in walk(&src) {
            for name in dirs.iter().chain(fs.iter()) {
                let p = join(&[&root, name]);
                if std::fs::symlink_metadata(&p).map(|m| m.file_type().is_symlink()).unwrap_or(false) && why.is_empty() {
                    why = format!("it holds a symbolic link ({}); move those by hand", p.replace('\\', "/"));
                }
            }
            files.extend(fs.iter().map(|f| join(&[&root, f]).replace('\\', "/")));
        }
        if why.is_empty() && files.is_empty() {
            why = format!("/{src} holds no files");
        }
        if why.is_empty() && files.iter().map(|f| fsize(f)).sum::<u64>() > 50 * 1024 * 1024 {
            why = format!("/{src} holds more than 50 MB, too much for the undo journal");
        }
        if !why.is_empty() {
            out.push(blocked(&op, format!("folder rename refused: {why}. Nothing was moved")));
            continue;
        }
        files.sort();
        for f in files {
            let to = format!("{dst}{}", &f[src.len()..]);
            out.push(json!({"type": "rename", "file": f, "to": to, "scope": "TOP", "label": format!("Rename (in /{src}) to /{to}"), "folder": src}));
        }
    }
    p["ops"] = json!(out);
}

const COPY_SKIP_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "__pycache__",
    ".llm_harness",
    ".terminal-only",
    ".venv",
    "venv",
    "dist",
    ".next",
];

/// Resolve a cross-project name in `@NEW_FILE ... from <project>:/<path>` or `=== NEW FROM ===`:
/// checks `@ATTACH` (`folders.json`, both `inspect` and `normal` modes), `@PEER` (`peers.json`),
/// and registered projects (`projects.json`), returning a diagnostic summary of known sources on miss.
pub(crate) fn resolve_copy_source_root_from(
    project: &str,
    folders_file: &str,
    peers_file: &str,
    projs_file: &str,
) -> Result<String, String> {
    let want = project.trim();
    if want.is_empty() {
        return Err("empty source project name".to_string());
    }
    let mut attached_seen: Vec<String> = Vec::new();
    let fdoc = load_json(Path::new(folders_file), json!({"folders": {}}));
    if let Some(folders) = fdoc.get("folders").and_then(Value::as_object) {
        for (name, rec) in folders {
            let p = vtext(vget(rec, "path"));
            let mode = vtext(vget(rec, "mode"));
            let tag = if mode.is_empty() { name.clone() } else { format!("{name} ({mode})") };
            attached_seen.push(tag);
            if name.eq_ignore_ascii_case(want) && !p.is_empty() && isdir(&p) {
                return Ok(p);
            }
        }
    }
    attached_seen.sort();

    let mut peers_seen: Vec<String> = Vec::new();
    let pdoc = load_json(Path::new(peers_file), json!({"peers": {}}));
    let peers_map = pdoc.get("peers").and_then(Value::as_object).or_else(|| pdoc.as_object());
    if let Some(peers) = peers_map {
        for (name, rec) in peers {
            if name == "peers" {
                continue;
            }
            let p = rec.as_str().map(String::from).unwrap_or_else(|| vtext(vget(rec, "path")));
            peers_seen.push(name.clone());
            if name.eq_ignore_ascii_case(want) && !p.is_empty() && isdir(&p) {
                return Ok(p);
            }
        }
    }
    peers_seen.sort();

    let mut projs_seen: Vec<String> = Vec::new();
    let projs = load_json(Path::new(projs_file), json!({}));
    let list: Vec<String> = match &projs {
        Value::Object(o) => o.keys().cloned().collect(),
        Value::Array(a) => a.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
        _ => Vec::new(),
    };
    for p in list {
        if !isdir(&p) {
            continue;
        }
        let base = Path::new(&p).file_name().and_then(|s| s.to_str()).unwrap_or("");
        if !base.is_empty() {
            projs_seen.push(base.to_string());
        }
        if base.eq_ignore_ascii_case(want) {
            return Ok(p);
        }
    }
    projs_seen.sort();
    projs_seen.dedup();
    Err(format!(
        "unknown source project '{}' (attached: [{}], peers: [{}], registered: [{}])",
        want,
        attached_seen.join(", "),
        peers_seen.join(", "),
        projs_seen.join(", ")
    ))
}

fn resolve_copy_source_root(project: &str) -> Result<String, String> {
    resolve_copy_source_root_from(
        project,
        &crate::engine::r3::directives::folders_path(),
        &crate::engine::r3::peers::peers_path(),
        &join(&[&home_dir(), "projects.json"]),
    )
}

fn split_copy_source(src: &str) -> (Option<String>, String) {
    let s = src.trim();
    if let Some((proj, rest)) = s.split_once("::") {
        if !proj.is_empty() && !proj.contains('/') && !proj.contains('\\') {
            return (Some(proj.trim().to_string()), norm(rest));
        }
    }
    if let Some((proj, rest)) = s.split_once(':') {
        // Avoid treating Windows drive letters like C:\... as a project prefix.
        if proj.len() > 1 && !proj.contains('/') && !proj.contains('\\') {
            return (Some(proj.trim().to_string()), norm(rest));
        }
    }
    (None, norm(s))
}

fn slice_copy_text(text: &str, first: &str, stop: &str) -> Result<String, String> {
    if first.is_empty() {
        return Ok(text.to_string());
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let hits: Vec<usize> = lines.iter().enumerate().filter(|(_, l)| l.trim_start().starts_with(first)).map(|(i, _)| i).collect();
    if hits.len() != 1 {
        return Err(format!("copy start '{}' matched {} lines, expected 1", first, hits.len()));
    }
    let start = hits[0];
    let end = if stop.is_empty() {
        lines.len()
    } else {
        match lines[start + 1..].iter().position(|l| l.trim_start().starts_with(stop)) {
            Some(off) => start + 1 + off,
            None => return Err(format!("copy stop '{}' not found after '{}'", stop, first)),
        }
    };
    Ok(lines[start..end].join("\n"))
}

/// Resolve `@HUNK` `=== NEW FROM ===` (`<project>:/<path>[#<scope>] [| <first> | <stop>]`),
/// `@NEW_FILE /<dst> from <project>:/<src> [| replace]` (files or folders), and same-workspace folder copies
/// into standard per-file ops so every destination file gets @SCOPE and @UNDO coverage.
/// Inspect a sibling git repo root and return a warning when it is not on `main`/`master`
/// or has uncommitted changes, so cross-repo copies never silently pull feature-branch/dirty code.
pub(crate) fn sibling_repo_warning(proj: &str, src_root: &str) -> Option<String> {
    let br_out = std::process::Command::new("git")
        .args(["-C", src_root, "rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .ok()?;
    if !br_out.status.success() {
        return None;
    }
    let branch = String::from_utf8_lossy(&br_out.stdout).trim().to_string();
    let st_out = std::process::Command::new("git")
        .args(["-C", src_root, "status", "--porcelain"])
        .output()
        .ok();
    let dirty = st_out
        .filter(|o| o.status.success())
        .map_or(false, |o| !String::from_utf8_lossy(&o.stdout).trim().is_empty());
    let non_main = !branch.is_empty() && branch != "main" && branch != "master";
    if !non_main && !dirty {
        return None;
    }
    let mut notes = Vec::new();
    if non_main {
        notes.push(format!("on branch '{}' (not main/master)", branch));
    }
    if dirty {
        notes.push("has uncommitted changes".to_string());
    }
    Some(format!(
        "  [WARNING] copying from sibling project '{}' ({}): {} -- verify this is the version you intend to copy",
        proj,
        src_root,
        notes.join(", ")
    ))
}

fn warn_sibling_once(proj: &str, src_root: &str, warned: &mut std::collections::HashSet<String>) {
    let key = format!("{}::{}", proj, src_root);
    if warned.insert(key) {
        if let Some(msg) = sibling_repo_warning(proj, src_root) {
            print(&msg);
        }
    }
}

pub fn expand_copy_from_ops(p: &mut Value) {
    let mut out = vec![];
    let mut warned_siblings: std::collections::HashSet<String> = std::collections::HashSet::new();
    for op in ops_of(p) {
        if truthy(vget(&op, "malformed")) || truthy(vget(&op, "blocked")) {
            out.push(op);
            continue;
        }
        if op["type"] == "hunk" && truthy(vget(&op, "new_from")) {
            let spec = vtext(vget(&op, "new_from"));
            let mut parts: Vec<&str> = spec.split('|').map(str::trim).collect();
            let head = parts.first().copied().unwrap_or("");
            let first = parts.get(1).copied().unwrap_or("");
            let stop = parts.get(2).copied().unwrap_or("");
            let (raw_src, scope_opt) = match head.split_once('#') {
                Some((f, s)) => (f.trim(), Some(s.trim())),
                None => (head.trim(), None),
            };
            let (proj_opt, rel_src) = split_copy_source(raw_src);
            if rel_src.is_empty() || rel_src.split('/').any(|seg| seg == "..") {
                out.push(blocked(&op, format!("invalid NEW FROM source '{}'", spec)));
                continue;
            }
            let src_root = match &proj_opt {
                Some(proj) => match resolve_copy_source_root(proj) {
                    Ok(r) => {
                        warn_sibling_once(proj, &r, &mut warned_siblings);
                        r
                    }
                    Err(e) => {
                        out.push(blocked(&op, format!("NEW FROM: {e}")));
                        continue;
                    }
                },
                None => abspath("."),
            };
            let src_abs = join(&[&src_root, &rel_src]);
            if !isfile(&src_abs) {
                out.push(blocked(&op, format!("NEW FROM source '{}' does not exist", raw_src)));
                continue;
            }
            let Ok(bytes) = std::fs::read(&src_abs) else {
                out.push(blocked(&op, format!("could not read NEW FROM source '{}'", raw_src)));
                continue;
            };
            let (decoded, _) = crate::engine::r1::decode_bytes(&bytes);
            let extracted = if let Some(sc) = scope_opt.filter(|s| !s.is_empty()) {
                let flines: Vec<String> = decoded.split('\n').map(String::from).collect();
                let (lo, hi, err) = crate::engine::r1::scope::resolve_code_scope(&flines, sc);
                if let Some(e) = err {
                    out.push(blocked(&op, format!("NEW FROM scope '{}' in '{}': {}", sc, raw_src, e)));
                    continue;
                }
                flines[lo..hi.min(flines.len())].join("\n").trim_end_matches('\n').to_string()
            } else {
                match slice_copy_text(&decoded, first, stop) {
                    Ok(b) => b.trim_end_matches('\n').to_string(),
                    Err(e) => {
                        out.push(blocked(&op, e));
                        continue;
                    }
                }
            };
            let mut next = op.clone();
            next["replace"] = json!(extracted);
            if let Some(obj) = next.as_object_mut() {
                obj.remove("new_from");
            }
            out.push(next);
            continue;
        }
        // Same-workspace `@NEW_FILE /dst from /src_folder` (non-replace) when source is an existing directory
        let op = if op["type"] == "new_file" && truthy(vget(&op, "copy_from")) {
            let cf = vtext(vget(&op, "copy_from"));
            let rel_cf = norm(&cf);
            let src_abs = join(&[&abspath("."), &rel_cf]);
            if !rel_cf.is_empty() && isdir(&src_abs) && !isfile(&src_abs) {
                json!({
                    "type": "copy_from",
                    "src": cf,
                    "file": vtext(vget(&op, "file")),
                    "replace": false,
                    "copy_first": vget(&op, "copy_first").clone(),
                    "copy_stop": vget(&op, "copy_stop").clone(),
                    "scope": "TOP",
                    "label": vtext(vget(&op, "label"))
                })
            } else {
                op
            }
        } else {
            op
        };
        if op["type"] != "copy_from" {
            out.push(op);
            continue;
        }
        let raw_src = vtext(vget(&op, "src"));
        let dst = norm(&vtext(vget(&op, "file")));
        let replace = vget(&op, "replace").as_bool().unwrap_or(false);
        let first = vtext(vget(&op, "copy_first"));
        let stop = vtext(vget(&op, "copy_stop"));
        if safe_rel(if dst.is_empty() { "." } else { &dst }, false).is_none() || dst.is_empty() {
            out.push(blocked(&op, "copy destination must be a path inside this workspace, away from git and harness internals".into()));
            continue;
        }
        let (proj_opt, rel_src) = split_copy_source(&raw_src);
        if rel_src.is_empty() || rel_src.split('/').any(|seg| seg == "..") {
            out.push(blocked(&op, format!("invalid copy source '{}'", raw_src)));
            continue;
        }
        let src_root = match &proj_opt {
            Some(proj) => match resolve_copy_source_root(proj) {
                Ok(r) => {
                    warn_sibling_once(proj, &r, &mut warned_siblings);
                    r
                }
                Err(e) => {
                    out.push(blocked(&op, e));
                    continue;
                }
            },
            None => abspath("."),
        };
        let src_abs = join(&[&src_root, &rel_src]);
        if isfile(&src_abs) {
            let Ok(bytes) = std::fs::read(&src_abs) else {
                out.push(blocked(&op, format!("could not read copy source '{}'", raw_src)));
                continue;
            };
            let (decoded, _) = crate::engine::r1::decode_bytes(&bytes);
            let body = match slice_copy_text(&decoded, &first, &stop) {
                Ok(b) => b,
                Err(e) => {
                    out.push(blocked(&op, e));
                    continue;
                }
            };
            out.push(json!({
                "type": "new_file",
                "file": dst,
                "scope": "TOP",
                "label": format!("Copy from {}{}", raw_src, if replace { " (replace)" } else { "" }),
                "replace": body,
                "overwrite": replace,
                "from_copy": true
            }));
            continue;
        }
        if !isdir(&src_abs) {
            out.push(blocked(&op, format!("copy source '{}' does not exist", raw_src)));
            continue;
        }
        if !first.is_empty() {
            out.push(blocked(&op, "line slicing (| <first> | <stop>) only applies to single-file @COPY_FROM, not folders".into()));
            continue;
        }
        let mut files: Vec<(String, String)> = Vec::new();
        let mut total_bytes: u64 = 0;
        let mut sym_err = String::new();
        let mut stack = vec![(src_abs.clone(), String::new())];
        while let Some((cur_abs, cur_rel)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&cur_abs) else { continue };
            let mut entries: Vec<_> = rd.flatten().collect();
            entries.sort_by_key(|e| e.file_name());
            for e in entries {
                let name = e.file_name().to_string_lossy().into_owned();
                let full = join(&[&cur_abs, &name]);
                if std::fs::symlink_metadata(&full).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
                    sym_err = format!("source folder holds a symbolic link ({}); copy those by hand", full.replace('\\', "/"));
                    break;
                }
                let next_rel = if cur_rel.is_empty() { name.clone() } else { format!("{cur_rel}/{name}") };
                if isdir(&full) {
                    if !COPY_SKIP_DIRS.contains(&name.as_str()) {
                        stack.push((full, next_rel));
                    }
                } else {
                    total_bytes += fsize(&full);
                    files.push((full, next_rel));
                }
            }
            if !sym_err.is_empty() {
                break;
            }
        }
        if !sym_err.is_empty() {
            out.push(blocked(&op, format!("folder copy refused: {sym_err}")));
            continue;
        }
        if files.is_empty() {
            out.push(blocked(&op, format!("copy source '{}' holds no files", raw_src)));
            continue;
        }
        if total_bytes > 50 * 1024 * 1024 {
            out.push(blocked(&op, format!("copy source '{}' exceeds 50 MB undo-journal cap", raw_src)));
            continue;
        }
        files.sort_by(|a, b| a.1.cmp(&b.1));
        for (full, sub_rel) in files {
            let dst_file = format!("{dst}/{sub_rel}");
            let Ok(bytes) = std::fs::read(&full) else {
                out.push(blocked(&op, format!("could not read '{}'", full)));
                continue;
            };
            let (decoded, _) = crate::engine::r1::decode_bytes(&bytes);
            out.push(json!({
                "type": "new_file",
                "file": dst_file,
                "scope": "TOP",
                "label": format!("Copy from {}/{}{}", raw_src, sub_rel, if replace { " (replace)" } else { "" }),
                "replace": decoded,
                "overwrite": replace,
                "from_copy": true
            }));
        }
    }
    p["ops"] = json!(out);
}

#[cfg(test)]
mod copy_from_tests {
    use super::*;
    static CWD_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn copy_from_file_dir_slice_and_replace() {
        let _guard = CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let base = std::env::temp_dir().join(format!("copy-from-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let ws = base.join("ws");
        std::fs::create_dir_all(ws.join("src_dir/sub")).unwrap();
        std::fs::create_dir_all(ws.join("src_dir/target")).unwrap();
        std::fs::write(ws.join("src_dir/a.txt"), "line1\nSTART\nmid\nSTOP\nend\n").unwrap();
        std::fs::write(ws.join("src_dir/sub/b.txt"), "hello b\n").unwrap();
        std::fs::write(ws.join("src_dir/target/skip.bin"), "ignored").unwrap();
        let prev = std::env::current_dir().unwrap();
        std::env::set_current_dir(&ws).unwrap();

        let mut p = json!({"ops": [{"type": "copy_from", "src": "/src_dir", "file": "/dst_dir", "replace": true}]});
        expand_copy_from_ops(&mut p);
        let ops = ops_of(&p);
        assert_eq!(ops.len(), 2, "copies a.txt and sub/b.txt while skipping target/");
        assert_eq!(ops[0]["file"], json!("dst_dir/a.txt"));
        assert_eq!(ops[0]["overwrite"], json!(true));
        assert_eq!(ops[1]["file"], json!("dst_dir/sub/b.txt"));

        let mut p2 = json!({"ops": [{"type": "copy_from", "src": "/src_dir/a.txt", "file": "/sliced.txt", "replace": false, "copy_first": "START", "copy_stop": "STOP"}]});
        expand_copy_from_ops(&mut p2);
        let ops2 = ops_of(&p2);
        assert_eq!(ops2.len(), 1);
        assert_eq!(ops2[0]["replace"], json!("START\nmid"));
        assert_eq!(ops2[0]["overwrite"], json!(false));

        std::fs::write(ws.join("src_dir/mod.rs"), "pub fn alpha() -> i32 {\n    1\n}\n\npub fn beta() -> i32 {\n    42\n}\n").unwrap();
        let mut p3 = json!({"ops": [{"type": "hunk", "file": "/dst.rs", "scope": "beta", "label": "snap", "find": "old", "replace": "", "new_from": "/src_dir/mod.rs#beta", "line_edits": false}]});
        expand_copy_from_ops(&mut p3);
        let ops3 = ops_of(&p3);
        assert_eq!(ops3.len(), 1);
        assert!(ops3[0].get("new_from").is_none());
        assert_eq!(ops3[0]["replace"], json!("pub fn beta() -> i32 {\n    42\n}"));

        std::env::set_current_dir(prev).unwrap();
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn translate_shell_read_runs_converts_simple_cat_and_ls() {
        let _guard = CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let base = std::env::temp_dir().join(format!("translate-run-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("sub")).unwrap();
        std::fs::write(base.join("a.txt"), "hello\n").unwrap();
        let prev = std::env::current_dir().unwrap();
        std::env::set_current_dir(&base).unwrap();

        let mut p = json!({
            "runs": [
                {"cmd": "Get-Content a.txt"},
                {"cmd": "Get-ChildItem -Recurse sub"},
                {"cmd": "cat a.txt | wc -l"}
            ],
            "probes": [],
            "list_dir": [],
            "list_rec": []
        });
        translate_shell_read_runs(&mut p);
        assert_eq!(vget(&p, "runs").as_array().unwrap().len(), 1, "piped command stays in runs");
        assert_eq!(vget(&p, "probes"), &json!(["/a.txt | Lines | all"]));
        assert_eq!(vget(&p, "list_rec"), &json!(["/sub"]));

        std::env::set_current_dir(prev).unwrap();
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn sibling_repo_warning_flags_non_main_and_dirty() {
        let base = std::env::temp_dir().join(format!("sibling-warn-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let root = base.to_string_lossy().to_string();
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .args(["-C", &root])
                .args(args)
                .output()
                .unwrap()
        };
        assert!(git(&["init", "-b", "main"]).status.success());
        assert!(git(&["config", "user.email", "t@example.com"]).status.success());
        assert!(git(&["config", "user.name", "Test"]).status.success());
        std::fs::write(base.join("a.txt"), "v1\n").unwrap();
        assert!(git(&["add", "a.txt"]).status.success());
        assert!(git(&["commit", "-m", "init"]).status.success());

        assert!(sibling_repo_warning("sib", &root).is_none(), "clean main should not warn");

        std::fs::write(base.join("a.txt"), "v2\n").unwrap();
        let w_dirty = sibling_repo_warning("sib", &root).expect("dirty main should warn");
        assert!(w_dirty.contains("uncommitted changes"), "{w_dirty}");

        assert!(git(&["checkout", "-b", "feat/test"]).status.success());
        let w_both = sibling_repo_warning("sib", &root).expect("dirty feature branch should warn");
        assert!(w_both.contains("feat/test") && w_both.contains("uncommitted changes"), "{w_both}");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn cross_path_run_tip_flags_parent_escape_reads_only() {
        let tip = cross_path_run_tip("Get-Content ..\\..\\llm_harness\\README.md").expect("should flag parent escape read");
        assert!(tip.contains("@ATTACH"), "{tip}");
        assert!(cross_path_run_tip("cargo test --manifest-path ../../Cargo.toml").is_none(), "build command should not trigger reader tip");
        assert!(cross_path_run_tip("Get-Content README.md").is_none(), "local read has no parent escape");
    }

    #[test]
    fn inspect_attached_copy_resolves_both_colons_and_lists_known_sources() {
        let base = std::env::temp_dir().join(format!("attach-copy-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let sib = base.join("sib_repo");
        std::fs::create_dir_all(sib.join("sub/.git")).unwrap();
        std::fs::create_dir_all(sib.join("sub/target")).unwrap();
        std::fs::write(sib.join("sub/lib.rs"), "pub fn ok() {}\n").unwrap();
        std::fs::write(sib.join("sub/.git/HEAD"), "ref: main\n").unwrap();
        std::fs::write(sib.join("sub/target/junk"), "x").unwrap();

        let folders_file = base.join("folders.json");
        let peers_file = base.join("peers.json");
        let projs_file = base.join("projects.json");
        std::fs::write(
            &folders_file,
            json!({"folders": {"llm_harness": {"path": sib.to_string_lossy(), "mode": "inspect"}}}).to_string(),
        )
        .unwrap();
        std::fs::write(&peers_file, json!({"peers": {}}).to_string()).unwrap();
        std::fs::write(&projs_file, json!({}).to_string()).unwrap();

        let root = resolve_copy_source_root_from(
            "llm_harness",
            &folders_file.to_string_lossy(),
            &peers_file.to_string_lossy(),
            &projs_file.to_string_lossy(),
        )
        .expect("inspect-mode attachment must resolve");
        assert_eq!(root, sib.to_string_lossy());

        assert_eq!(split_copy_source("llm_harness:/sub"), (Some("llm_harness".into()), "sub".into()));
        assert_eq!(split_copy_source("llm_harness::/sub"), (Some("llm_harness".into()), "sub".into()));

        let miss = resolve_copy_source_root_from(
            "typo_proj",
            &folders_file.to_string_lossy(),
            &peers_file.to_string_lossy(),
            &projs_file.to_string_lossy(),
        )
        .unwrap_err();
        assert!(miss.contains("attached: [llm_harness (inspect)]"), "{miss}");

        let _guard = CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = std::env::current_dir().unwrap();
        std::env::set_current_dir(&sib).unwrap();
        let mut p = json!({"ops": [{"type": "copy_from", "src": "/sub", "file": "/out_sub", "replace": true}]});
        expand_copy_from_ops(&mut p);
        let ops = ops_of(&p);
        assert_eq!(ops.len(), 1, "must skip .git and target");
        assert_eq!(ops[0]["file"], json!("out_sub/lib.rs"));
        assert_eq!(ops[0]["overwrite"], json!(true));
        std::env::set_current_dir(prev).unwrap();

        let _ = std::fs::remove_dir_all(&base);
    }
}

/// Detect shell file-read/list `@RUN` commands that reach outside `@WORKSPACE` via parent traversal (`../..` or `..\..`)
/// and return a `[TIP]` pointing to `@ATTACH <alias> inspect <path>` or `@NEW_FILE ... from <project>:/<src>`.
pub(crate) fn cross_path_run_tip(cmd: &str) -> Option<String> {
    let low = cmd.to_ascii_lowercase();
    let has_parent_escape = low.contains("../..") || low.contains("..\\..");
    let is_reader = [
        "get-content",
        "get-childitem",
        "select-string",
        "cat ",
        "ls ",
        "dir ",
        "find ",
        "grep ",
        "rg ",
    ]
    .iter()
    .any(|kw| low.contains(kw));
    if has_parent_escape && is_reader {
        Some("  [TIP] this @RUN reads/lists outside @WORKSPACE via parent traversal: use '@ATTACH <alias> inspect <path>' (then @PROBE <alias>::/<file>) or '@NEW_FILE /<dst> from <project>:/<src>' instead of raw shell.".to_string())
    } else {
        None
    }
}

/// Auto-translate simple single-line shell file-read (`cat`, `Get-Content`, `type`) and
/// directory-listing (`ls`, `dir`, `Get-ChildItem`) `@RUN` commands into native `@PROBE` / `@LIST_DIR` / `@LIST_RECURSIVE`
/// with a `[TIP]` so the AI's turn isn't wasted; complex piped/multi-line shell reads still run with a gentle `[TIP]`.
pub fn translate_shell_read_runs(p: &mut Value) {
    let runs = match vget(p, "runs").as_array() {
        Some(a) if !a.is_empty() => a.clone(),
        _ => return,
    };
    let mut kept: Vec<Value> = Vec::new();
    let mut add_probes: Vec<Value> = Vec::new();
    let mut add_list_dir: Vec<Value> = Vec::new();
    let mut add_list_rec: Vec<Value> = Vec::new();
    for r in runs {
        let cmd = py_str(vget(&r, "cmd")).trim().to_string();
        let has_shell_ops = cmd.contains('\n') || ["|", "&", ";", ">", "<", "`", "$("].iter().any(|op| cmd.contains(op));
        if !has_shell_ops {
            let toks: Vec<String> = cmd
                .split_whitespace()
                .map(|t| t.trim_matches(|c| c == '"' || c == '\'').to_string())
                .filter(|t| !t.is_empty())
                .collect();
            if let Some(first) = toks.first() {
                let prog = first.to_ascii_lowercase();
                if matches!(prog.as_str(), "cat" | "get-content" | "gc" | "type") {
                    let args: Vec<&str> = toks[1..].iter().map(String::as_str).filter(|a| !a.starts_with('-')).collect();
                    if args.len() == 1 {
                        let rel_raw = norm(args[0]);
                        if let Some(rel) = safe_rel(&rel_raw, false).filter(|s| !s.is_empty() && isfile(s)) {
                            println!("  [TIP] ran '@RUN {cmd}' as '@PROBE /{rel} | Lines | all' instead of raw shell — use @PROBE directly next time.");
                            add_probes.push(json!(format!("/{rel} | Lines | all")));
                            continue;
                        }
                    }
                } else if matches!(prog.as_str(), "ls" | "dir" | "get-childitem" | "gci") {
                    let recursive = toks[1..].iter().any(|a| {
                        let al = a.to_ascii_lowercase();
                        al == "-r" || al == "-recurse" || al == "-la" && false || (a.starts_with('-') && !a.starts_with("--") && a.contains('R'))
                    });
                    let args: Vec<&str> = toks[1..].iter().map(String::as_str).filter(|a| !a.starts_with('-')).collect();
                    if args.len() <= 1 {
                        let raw_dir = args.first().copied().unwrap_or(".");
                        let rel_raw = norm(raw_dir);
                        let target = if rel_raw.is_empty() || rel_raw == "." {
                            Some(String::new())
                        } else {
                            safe_rel(&rel_raw, false).filter(|s| isdir(s))
                        };
                        if let Some(rel) = target {
                            let display = if rel.is_empty() { "/".to_string() } else { format!("/{rel}") };
                            let directive = if recursive { "@LIST_RECURSIVE" } else { "@LIST_DIR" };
                            println!("  [TIP] ran '@RUN {cmd}' as '{directive} {display}' instead of raw shell — use {directive} directly next time.");
                            if recursive {
                                add_list_rec.push(json!(display));
                            } else {
                                add_list_dir.push(json!(display));
                            }
                            continue;
                        }
                    }
                }
            }
        }
        if let Some(tip) = cross_path_run_tip(&cmd) {
            println!("{tip}");
        } else {
            let low = cmd.to_ascii_lowercase();
            if low.contains("get-content") || low.contains("get-childitem") || low.contains("select-string") {
                println!("  [TIP] this @RUN reads/lists files with shell commands — prefer @PROBE / @FIND / @GREP / @LIST_DIR (or <name>::/<path> for @ATTACHed folders) next time.");
            }
        }
        kept.push(r);
    }
    p["runs"] = json!(kept);
    let append_to = |p: &mut Value, key: &str, items: Vec<Value>| {
        if items.is_empty() {
            return;
        }
        let mut arr = vget(p, key).as_array().cloned().unwrap_or_default();
        arr.extend(items);
        p[key] = json!(arr);
    };
    append_to(p, "probes", add_probes);
    append_to(p, "list_dir", add_list_dir);
    append_to(p, "list_rec", add_list_rec);
}

/// @DELETE_FILE on a folder or glob becomes one delete per file.
pub fn expand_delete_ops(p: &mut Value) {
    let mut out = vec![];
    for op in ops_of(p) {
        let target = norm(&vtext(vget(&op, "file")));
        if op["type"] != "delete" || truthy(vget(&op, "malformed")) || truthy(vget(&op, "blocked")) || target.is_empty() || isfile(&target) {
            out.push(op);
            continue;
        }
        let is_dir = isdir(&target);
        let mut files: Vec<String> = if is_dir {
            let mut v: Vec<String> = walk(&target).into_iter().flat_map(|(r, _, fs)| fs.into_iter().map(move |f| join(&[&r, &f]).replace('\\', "/"))).collect();
            v.sort();
            v
        } else if target.contains(['*', '?', '[']) {
            glob_files(&target)
        } else {
            out.push(op);
            continue;
        };
        files.retain(|f| safe_rel(f, false).is_some());
        if files.is_empty() {
            out.push(blocked(&op, format!("nothing to delete: /{target} holds or matches no file")));
            continue;
        }
        let size: u64 = files.iter().map(|f| fsize(f)).sum();
        if size > 50 * 1024 * 1024 {
            out.push(blocked(&op, format!("/{target} holds {} MB, too much for the undo bin; delete it with @RUN only if losing it for good is fine", size / 1048576)));
            continue;
        }
        for f in files {
            out.push(json!({"type": "delete", "file": f, "scope": "TOP", "label": format!("Delete file (in /{target})"), "folder": if is_dir { json!(target) } else { Value::Null }}));
        }
    }
    p["ops"] = json!(out);
}

/// Check each @TEXT_REPLACE's total match count against its expect, then turn it into one edit per file it touches.
pub fn expand_text_ops(p: &mut Value) {
    let mut out: Vec<Value> = vec![];
    let mut renames: HashMap<String, String> = HashMap::new();
    let mut sim: HashMap<String, Vec<String>> = HashMap::new();
    let strip = |s: &str| s.trim().replace('\\', "/").trim_start_matches('/').to_string();
    for mut op in ops_of(p) {
        if op["type"] == "rename" && !truthy(vget(&op, "malformed")) && !truthy(vget(&op, "blocked")) {
            renames.insert(strip(&vtext(&op["to"])), strip(&vtext(&op["file"])));
        }
        if op["type"] != "text" || truthy(vget(&op, "malformed")) || truthy(vget(&op, "blocked")) {
            out.push(op);
            continue;
        }
        let file = vtext(vget(&op, "file"));
        let (path, scope) = match file.split_once('#') { Some((a, b)) => (a.to_string(), b.trim().to_string()), None => (file.clone(), String::new()) };
        let target = strip(&path);
        let mut src_of: HashMap<String, String> = HashMap::new();
        let files: Vec<String> = if !target.is_empty() && isfile(&target) {
            vec![target.clone()]
        } else if renames.get(&target).map(|r| isfile(r)).unwrap_or(false) {
            // Comment (order): counting happens before anything runs, while the file still sits at its old path; the edit itself runs after the rename, in script order
            src_of.insert(target.clone(), renames[&target].clone());
            vec![target.clone()]
        } else {
            let named: Vec<String> = if target.contains(['*', '?', '[']) { glob_files(&target) } else { repo_files(".").into_iter().filter(|f| path_in(f, if target.is_empty() { "**" } else { &target })).collect() };
            let depth = if vget(&op, "depth").is_null() { None } else { Some(py_int(&op["depth"])) };
            named.into_iter().filter(|f| within_depth(f, &literal_base(&target), depth.map(|d| d as usize))).collect()
        };
        let find = vtext(vget(&op, "find"));
        let (mut hits, mut per_file): (Vec<(String, usize, usize)>, Vec<(String, usize, usize, usize, Vec<String>)>) = (vec![], vec![]);
        for f in &files {
            let src = src_of.get(f).cloned().unwrap_or_else(|| f.clone());
            if safe_rel(&src, false).is_none() || fsize(&src) > 2_000_000 {
                continue;
            }
            // Comment (order): edits run in script order, so a @TEXT_REPLACE counts against the file as the earlier @TEXT_REPLACE lines of this script leave it, not as it sat before the script
            let lines: Vec<String> = match sim.get(&src) {
                Some(l) => l.clone(),
                None => {
                    let raw = read_bytes(&src).unwrap_or_default();
                    if raw[..raw.len().min(4096)].contains(&0) {
                        continue;
                    }
                    decode_bytes(&raw).0.split('\n').map(String::from).collect()
                }
            };
            let (mut lo, mut hi) = (0usize, lines.len());
            if !scope.is_empty() {
                let (l, h, note) = resolve_scope(f, &lines, Some(&scope));
                if note.is_some() {
                    continue;
                }
                lo = l;
                hi = h;
            }
            let found = crate::engine::r1::execute::text_hits(&lines, lo, hi, &find);
            if !found.is_empty() {
                hits.extend(found.iter().map(|(i, c)| (f.clone(), *i, *c)));
                per_file.push((f.clone(), lo, hi, found.iter().map(|(_, c)| c).sum(), lines));
            }
        }
        let total: usize = hits.iter().map(|h| h.2).sum();
        let expect = py_int(vget(&op, "expect"));
        if total as i64 != expect {
            let mut where_ = hits.iter().take(12).map(|(f, i, _)| format!("/{f}:{}", i + 1)).collect::<Vec<_>>().join(", ");
            if hits.len() > 12 {
                where_ += " ...";
            }
            op["blocked"] = json!(format!("found {total} occurrence(s), expected {expect}{}; nothing was replaced. Check with @GREP and resend with the right scope or expect", if hits.is_empty() { String::new() } else { format!(": {where_}") }));
            out.push(op);
            continue;
        }
        let replace = vtext(vget(&op, "replace"));
        for (f, lo, hi, count, lines) in per_file {
            sim.insert(src_of.get(&f).cloned().unwrap_or_else(|| f.clone()), crate::engine::r1::execute::text_replaced(&lines, lo, hi, &find, &replace));
            out.push(json!({"type": "text_file", "file": f, "scope": format!("TEXT{}", if scope.is_empty() { String::new() } else { format!(" {scope}") }), "label": format!("{} ({count} here)", vtext(vget(&op, "label"))),
                // Comment (invariant): a whole-file replace has no range to keep, so its end is unbounded; the range was measured before the script ran, and an earlier hunk that adds lines above the target pushed it past the stored end and made it mismatch
                "find": find, "replace": replace, "lo": lo, "hi": if scope.is_empty() { 1_000_000_000usize } else { hi }, "count": count}));
        }
    }
    p["ops"] = json!(out);
}

fn changes(p: &Value) -> bool {
    let t = |k: &str| truthy(vget(p, k));
    let peer = vtext(vget(p, "peer"));
    let role = vget(p, "role");
    t("ops") || t("notes") || t("goal") || t("git") || t("undo") || t("git_init") || !vget(p, "scope").is_null() || t("scope_end") || t("session_end") || t("msgs") || t("brake_ack") || t("verdicts") || t("campaigns")
        || (!peer.is_empty() && peer.to_lowercase() != "list") || t("steward") || t("takeover") || t("release") || t("borrow") || t("reclaim") || t("unclaim") || !(role.is_null() || *role == "list") || t("milestone")
}

/// A @SIDE script may only read, search and @RUN: no file, note, goal, git or undo actions.
pub fn side_allowed(p: &Value) -> bool {
    !changes(p)
}

pub fn side_run_path(raw_txt: &str) -> String {
    let k = payload_key(raw_txt);
    join(&[&runs_dir(), &format!("side_{}.json", cprefix(&k, 16))])
}

/// @REDO <n>, optionally followed by corrections: script n's saved text, corrected, replaces the @REDO block. -> (text, error).
pub fn expand_redo(raw: &str) -> (String, Option<String>) {
    // Comment (decision): leader, PM-796: footers and @MORE print a run as S-<n>, so chats copy '@REDO S-<n>'; it is the same as '@REDO <n>'
    static REDO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^@REDO\s+(?:[Ss]-)?\d+\s*$").unwrap());
    static HEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^@(SCRIPT|SESSION|WORKSPACE)\b").unwrap());
    static CLOSE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^=== \[END [A-Z ]+\] ===$").unwrap());
    let lines: Vec<&str> = raw.split('\n').collect();
    let Some(i) = lines.iter().position(|l| REDO.is_match(l.trim())) else { return (raw.to_string(), None) };
    let num: i64 = lines[i].split_whitespace().nth(1).and_then(|n| n.trim_start_matches(['S', 's']).trim_start_matches('-').parse().ok()).unwrap_or(0);
    let run = find_run(num);
    // Comment (decision): owner, 2026-12-30: a chat that moved to another worktree (another computer, a swarm worker's folder) sent @REDO of a script it ran in the first one and was told no text was saved; the text is in that worktree's runs, and running it here would apply it to the wrong files, so the refusal names the folder it needs
    if run.is_none() {
        if let Some((_, folder)) = find_run_elsewhere(num) {
            return (raw.to_string(), Some(redo_elsewhere(num, &folder)));
        }
    }
    let payload = run.as_ref().map(|r| vtext(vget(r, "payload"))).unwrap_or_default();
    if payload.is_empty() {
        return (raw.to_string(), Some(format!("@REDO {num}: no saved text for script {num} (only scripts run by a harness that keeps script text, and only the newest {RUNS_KEEP} runs)")));
    }
    let mut text = payload.split('\n').filter(|l| !HEAD.is_match(l.trim())).collect::<Vec<_>>().join("\n");
    let mut j = i + 1;
    // Comment (invariant): the refusals that offer @REDO put '@WORKSPACE <path>' on line 2, so header lines right after @REDO belong to the new script and the corrections go on after them; they ended the block, and the corrections were dropped as stray lines while the uncorrected script ran again (2026-12-27)
    let mut heads: Vec<String> = vec![];
    while j < lines.len() && (HEAD.is_match(lines[j].trim()) || lines[j].trim().is_empty()) {
        heads.push(lines[j].to_string());
        j += 1;
    }
    // Comment (decision): two chats guessed the closing marker (=== [END REDO] ===, === END ===) because the refusals that offer @REDO named only its first two markers (2026-12-19); any '=== [END <word>] ===' but the hunk's own closes a correction now, and the refusal shows the whole shape
    // Comment (constraint): the bare === OLD === / === NEW === / === END === are a hunk's own markers and appear inside the text a correction quotes, so only the bracketed forms mark a correction
    let opener: Vec<String> = TXT_OLD_MS.iter().filter(|m| **m != TXT_OLD).map(|m| m.to_string()).collect();
    let middle: Vec<String> = TXT_NEW_MS.iter().filter(|m| **m != TXT_NEW).map(|m| m.to_string()).collect();
    let closer = |s: &str| CLOSE.is_match(s) && !END_MS.iter().any(|m| *m == s);
    while j < lines.len() {
        let cur = lines[j].trim();
        if cur.starts_with("@DROP ") || cur.starts_with("@DROP\t") {
            let rest = cur["@DROP".len()..].trim();
            if rest.starts_with("@FILE ") || rest.starts_with("@FILE\t") {
                let target = rest["@FILE".len()..].trim().trim_start_matches('/');
                let mut kept: Vec<&str> = Vec::new();
                let mut in_hunk = false;
                let mut dropping = false;
                let mut found = 0usize;
                for l in text.split('\n') {
                    let t = l.trim();
                    if !in_hunk && t.starts_with('@') && !t.starts_with("@HUNK") {
                        if let Some(after) = t.strip_prefix("@FILE").filter(|s| s.starts_with(char::is_whitespace)) {
                            let path = after.trim().trim_start_matches('/');
                            if path == target {
                                dropping = true;
                                found += 1;
                                continue;
                            }
                        }
                        dropping = false;
                    }
                    if TXT_OLD_MS.iter().any(|m| *m == t) {
                        in_hunk = true;
                    } else if END_MS.iter().any(|m| *m == t) {
                        in_hunk = false;
                    }
                    if !dropping {
                        kept.push(l);
                    }
                }
                if found == 0 {
                    return (raw.to_string(), Some(format!("@REDO {num}: @DROP @FILE /{target} matched no @FILE block in script {num}")));
                }
                text = kept.join("\n");
                j += 1;
                continue;
            }
            if rest.starts_with("@RUN ") || rest.starts_with("@RUN\t") {
                let prefix = rest["@RUN".len()..].trim();
                let mut kept: Vec<&str> = Vec::new();
                let mut in_hunk = false;
                let mut dropping_block = false;
                let mut found = 0usize;
                let src_lines: Vec<&str> = text.split('\n').collect();
                let mut idx = 0usize;
                while idx < src_lines.len() {
                    let l = src_lines[idx];
                    let t = l.trim();
                    if dropping_block {
                        if t == "@END_RUN_BLOCK" {
                            dropping_block = false;
                        }
                        idx += 1;
                        continue;
                    }
                    if TXT_OLD_MS.iter().any(|m| *m == t) {
                        in_hunk = true;
                    } else if END_MS.iter().any(|m| *m == t) {
                        in_hunk = false;
                    }
                    if !in_hunk {
                        if let Some(cmd) = t.strip_prefix("@RUN_ALWAYS").or_else(|| t.strip_prefix("@RUN")).filter(|s| s.starts_with(char::is_whitespace)) {
                            if cmd.trim().starts_with(prefix) {
                                found += 1;
                                idx += 1;
                                continue;
                            }
                        }
                        if t.starts_with("@RUN_BLOCK") {
                            let next_body = src_lines.get(idx + 1).map(|s| s.trim()).unwrap_or("");
                            if t.contains(prefix) || next_body.starts_with(prefix) {
                                dropping_block = true;
                                found += 1;
                                idx += 1;
                                continue;
                            }
                        }
                    }
                    kept.push(l);
                    idx += 1;
                }
                if found == 0 {
                    return (raw.to_string(), Some(format!("@REDO {num}: @DROP @RUN {prefix} matched no @RUN line in script {num}")));
                }
                text = kept.join("\n");
                j += 1;
                continue;
            }
            return (raw.to_string(), Some(format!("@REDO {num}: @DROP expects '@DROP @FILE /<path>' or '@DROP @RUN <prefix>'")));
        }
        if !opener.iter().any(|o| o == cur) {
            break;
        }
        let k = (j + 1..lines.len()).find(|x| middle.iter().any(|m| m == lines[*x].trim()));
        let e = k.and_then(|k| (k + 1..lines.len()).find(|x| closer(lines[*x].trim())));
        let (Some(k), Some(e)) = (k, e) else {
            return (raw.to_string(), Some(format!("@REDO {num}: a correction is three marker lines, each alone on its line: --- [OLD TEXT] ---, then the old text, +++ [NEW TEXT] +++, then the new text, === [END TEXT] ===")));
        };
        let old = lines[j + 1..k].join("\n");
        let new = lines[k + 1..e].join("\n");
        let n = text.matches(&old).count();
        if n != 1 {
            return (raw.to_string(), Some(format!("@REDO {num}: a correction's old text is found {n} times in script {num}, not once: '{}'", cprefix(&old, 80))));
        }
        text = text.replacen(&old, &new, 1);
        j = e + 1;
    }
    let mut outl: Vec<String> = lines[..i].iter().map(|s| s.to_string()).collect();
    outl.extend(heads);
    outl.push(text);
    outl.extend(lines[j..].iter().map(|s| s.to_string()));
    (outl.join("\n"), None)
}

/// Keep only the newest RUNS_KEEP saved runs matching the pattern: numbered runs by name, side runs by modification time.
pub fn prune_runs(folder: &str, pattern: &str, by_time: bool) {
    let mut files = py_glob(&join(&[folder, pattern]));
    if by_time {
        let mt = |p: &String| std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        files.sort_by(|a, b| mt(a).partial_cmp(&mt(b)).unwrap_or(std::cmp::Ordering::Equal).then(a.cmp(b)));
    } else {
        files.sort();
    }
    let n = files.len().saturating_sub(RUNS_KEEP);
    for stale in &files[..n] {
        let _ = std::fs::remove_file(stale);
    }
}

/// Keep a run's output (without its footer) for replay; only the newest RUNS_KEEP runs are kept.
pub fn save_run(p: &Value, raw_txt: &str, body: &str) {
    let d = runs_dir();
    makedirs(&d);
    let id = vtext(vget(p, "id"));
    if truthy(vget(p, "side")) {
        let _ = save_json(Path::new(&side_run_path(raw_txt)), &json!({"id": id, "key": payload_key(raw_txt), "output": body}));
        prune_runs(&d, "side_*.json", true);
        return;
    }
    let num = py_int(vget(p, "num"));
    for old in py_glob(&join(&[&d, &format!("{num:06}_*.json")])) {
        let _ = std::fs::remove_file(old);
    }
    static BAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^A-Za-z0-9_-]").unwrap());
    let name = format!("{num:06}_{}.json", BAD.replace_all(&id, "_"));
    let mut file = crate::engine::r3::ctxview::run_facts(&vtext(vget(p, "session")));
    for (k, v) in [("id", json!(id)), ("key", json!(payload_key(raw_txt))), ("output", json!(body)), ("payload", json!(raw_txt))] {
        file[k] = v;
    }
    let _ = save_json(Path::new(&join(&[&d, &name])), &file);
    // Comment (constraint): numbered runs and side runs are pruned separately; sorted together, every name that starts with a digit sorts before "side_" and a flood of side runs would delete all the numbered runs first, breaking @REDO and replay
    prune_runs(&d, "[0-9]*_*.json", false);
}

static MSG_ID: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)^p?m-\d+$").unwrap());

/// The message @MORE <id> reprints: (its header, its text), only one sent to or by this session.
fn find_message(local: &Value, peer: &Value, id: &str, me: &str) -> Option<(String, String)> {
    let want = id.to_uppercase();
    let all = |s: &Value| vget(s, "msgs").as_array().cloned().unwrap_or_default();
    let low = me.to_lowercase();
    if want.starts_with("PM-") {
        let m = all(peer).into_iter().find(|m| vtext(vget(m, "id")).to_uppercase() == want)?;
        let (from, to) = (vtext(vget(&m, "from_session")), vtext(vget(&m, "to_session")));
        if from.to_lowercase() != low && to.to_lowercase() != low {
            return None;
        }
        return Some((format!("{want} from {from} to {to} ({})", vtext(vget(vget(&m, "receipt"), "state"))), vtext(vget(&m, "text"))));
    }
    let m = all(local).into_iter().find(|m| vtext(vget(m, "id")).to_uppercase() == want)?;
    let from = vtext(vget(&m, "from"));
    let to: Vec<String> = vget(&m, "receipts").as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
    if from != me && !to.iter().any(|t| t == me) {
        return None;
    }
    let state = vtext(vget(vget(vget(&m, "receipts"), me), "state"));
    Some((format!("{want} from {from} to {}{}", to.join(", "), if state.is_empty() { String::new() } else { format!(" ({state})") }), vtext(vget(&m, "text"))))
}

#[cfg(test)]
mod message_more_tests {
    use super::*;

    #[test]
    fn more_with_a_message_id_prints_that_message_whole_to_its_own_sessions_only() {
        let local = serde_json::json!({"msgs": [{"id": "M-007", "from": "lead", "text": "full text", "receipts": {"dev": {"state": "delivered"}}}]});
        let peer = serde_json::json!({"msgs": [{"id": "PM-184", "from_session": "cli-redesign", "to_session": "rust-direct", "text": "whole\ntext", "receipt": {"state": "queued"}}]});
        assert_eq!(find_message(&local, &peer, "pm-184", "RUST-DIRECT"), Some(("PM-184 from cli-redesign to rust-direct (queued)".to_string(), "whole\ntext".to_string())));
        assert_eq!(find_message(&local, &peer, "M-007", "dev").map(|m| m.0), Some("M-007 from lead to dev (delivered)".to_string()));
        assert_eq!(find_message(&local, &peer, "M-007", "lead").map(|m| m.1), Some("full text".to_string()));
        assert_eq!(find_message(&local, &peer, "M-007", "other"), None);
        assert_eq!(find_message(&local, &peer, "PM-184", "other"), None);
        assert_eq!(find_message(&local, &peer, "PM-999", "rust-direct"), None);
        assert!(MSG_ID.is_match("PM-184") && MSG_ID.is_match("m-7") && !MSG_ID.is_match("S-7") && !MSG_ID.is_match("runs"));
    }
}

pub fn find_run(num: i64) -> Option<Value> {
    let found = py_glob(&join(&[&runs_dir(), &format!("{num:06}_*.json")]));
    found.first().map(|f| load_json(Path::new(f), Value::Null)).filter(|v| !v.is_null())
}

/// Another checkout's state folder as it stands (terminal-only, else the older llm_harness).
// Comment (constraint): never git_state_subdir here: it renames an old llm_harness folder, and this folder is another checkout's state
fn state_dir_as_is(git_dir: &str) -> Option<String> {
    [crate::storage::STATE_DIR, crate::storage::OLD_STATE_DIR].iter().map(|n| join(&[git_dir, n])).find(|d| isdir(d))
}

/// Script num as another checkout of this project saved it: (the saved run, the folder it ran in, or "" when that is not on file).
// Comment (constraint): a start stays fast and no folder on a network drive is looked into: this reads only the common git folder (its state folder and worktrees/<name>/gitdir), with no git call and nothing inside the other checkouts' own folders
pub fn find_run_elsewhere(num: i64) -> Option<(Value, String)> {
    use crate::engine::r1::consts::{gv, HARNESS_DIR, SHARED_DIR};
    let (own, shared) = (gv(&HARNESS_DIR), gv(&SHARED_DIR));
    if shared.is_empty() || normcase(&abspath(&own)) == normcase(&abspath(&shared)) && !isdir(&join(&[&dirname(&abspath(&shared)), "worktrees"])) {
        return None;
    }
    let common = dirname(&abspath(&shared));
    let main = if basename(&common) == ".git" { dirname(&common) } else { String::new() };
    let mut places = vec![(abspath(&shared), main)];
    let wts = join(&[&common, "worktrees"]);
    let mut names: Vec<String> = std::fs::read_dir(&wts).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    names.sort();
    for n in names {
        let gd = join(&[&wts, &n]);
        if let Some(sd) = state_dir_as_is(&gd) {
            let folder = std::fs::read_to_string(join(&[&gd, "gitdir"])).map(|t| dirname(t.trim())).unwrap_or_default();
            places.push((sd, folder));
        }
    }
    places.into_iter().filter(|(sd, _)| normcase(&abspath(sd)) != normcase(&abspath(&own))).find_map(|(sd, folder)| {
        let found = py_glob(&join(&[&sd, "runs", &format!("{num:06}_*.json")]));
        found.first().map(|f| load_json(Path::new(f), Value::Null)).filter(|v| !v.is_null()).map(|v| (v, folder))
    })
}

/// The refusal of @REDO num whose script another checkout ran: the folder it needs and the script that reruns it there.
fn redo_elsewhere(num: i64, folder: &str) -> String {
    if folder.is_empty() {
        return format!("@REDO {num}: script {num} ran in another checkout of this project whose folder is not on file, and @REDO runs a script only in the folder it ran in: send @REDO {num} from that folder");
    }
    format!("@REDO {num}: script {num} ran in another worktree of this project, {folder}, and @REDO runs a script in the folder it ran in, so its files are not changed here; send it as its own script with that folder on line 2:\n  @SCRIPT [R: redo {num}]\n  @WORKSPACE {folder}\n  @REDO {num}")
}

/// The session a saved script ran under, and its first line that does something.
fn saved_script(payload: &str) -> (String, String) {
    let line = |d: &str| payload.lines().find_map(|l| l.trim().strip_prefix(d).map(|r| r.trim().to_string()));
    let me = line("@SESSION ").and_then(|r| r.split('|').next().map(|n| n.trim().to_string())).unwrap_or_default();
    let does = payload.lines().map(str::trim).find(|l| l.starts_with('@') && !["@SCRIPT", "@SESSION", "@WORKSPACE", "@SCOPE", "@NOTE_", "@MSG_ACK"].iter().any(|d| l.starts_with(d)));
    (me, cprefix(does.unwrap_or("(nothing but its header)"), 110).to_string())
}

/// The part of a saved output that @MORE S-<n> | <part> asks for, cut at lines. -> (text, number of parts), or None past the end.
fn saved_part(text: &str, part: usize, size: usize) -> Option<(String, usize)> {
    let (mut parts, mut cur, mut len) = (Vec::new(), String::new(), 0);
    for l in splitlines_keep(text.trim_matches('\n'), true) {
        let n = clen(l);
        if len > 0 && len + n > size {
            parts.push(std::mem::take(&mut cur));
            len = 0;
        }
        cur.push_str(l);
        len += n;
    }
    parts.push(cur);
    let all = parts.len();
    (part >= 1 && part <= all).then(|| (parts.swap_remove(part - 1), all))
}

/// @MORE runs | @MORE S-<n> [| <part>]: this chat's finished runs, or what one of them printed.
// Comment (decision): 2026-12-22: a host moves a slow run to the background and keeps its output in a file the guard refuses, so a chat ran its tests again or guessed; the harness already saved every finished run for @REDO and replay, which auto-shell never reached
pub fn print_saved_run(which: &str, me: &str) {
    let (name, part) = which.split_once('|').map_or((which.trim(), "1"), |(n, p)| (n.trim(), p.trim()));
    if name.eq_ignore_ascii_case("runs") {
        let mut files = py_glob(&join(&[&runs_dir(), "[0-9]*_*.json"]));
        files.sort();
        let mine: Vec<String> = files.iter().rev().filter_map(|f| {
            let r = load_json(Path::new(f), Value::Null);
            let (who, does) = saved_script(&vtext(vget(&r, "payload")));
            if who != me {
                return None;
            }
            let ago = std::fs::metadata(f).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map_or(0, |d| d.as_secs() / 60);
            let num = basename(f).split('_').next().and_then(|n| n.parse::<i64>().ok())?;
            Some(format!("  S-{num} | ended {ago}m ago | {} characters | {does}", clen(&vtext(vget(&r, "output")))))
        }).take(12).collect();
        println!("\n=== RUNS OF THIS CHAT THAT ENDED (newest first; @MORE S-<n> prints what one printed; a run still going or stopped is not here) ===");
        println!("{}", if mine.is_empty() { "  none saved".to_string() } else { mine.join("\n") });
        return;
    }
    // Comment (decision): PM-184 (2026-12-23): a message printed in full in a run whose output never reached the chat came back as its first words only; @MORE <id> prints it whole again
    if MSG_ID.is_match(name) {
        let local = load_json(Path::new(&crate::engine::r3::peers::messages_path()), serde_json::json!({}));
        let peer = load_json(Path::new(&crate::engine::r3::peers::peer_messages_path()), serde_json::json!({}));
        match find_message(&local, &peer, name, me) {
            Some((head, text)) => {
                println!("\n=== MESSAGE {head}, in full ===");
                println!("{}", text.trim_end_matches('\n'));
            }
            None => println!("\n=== MORE: no message {} sent to or by this session ===", name.to_uppercase()),
        }
        return;
    }
    let num = name.trim_start_matches(['S', 's']).trim_start_matches('-').parse::<i64>();
    let (Ok(num), Ok(part)) = (num, part.parse::<usize>()) else {
        println!("\n=== MORE: '{which}' is neither 'runs', a run such as S-6519 (with '| 2' for its second part), nor a message such as PM-184 or M-012 ===");
        return;
    };
    let Some((run, from)) = find_run(num).map(|r| (r, None)).or_else(|| find_run_elsewhere(num).map(|(r, f)| (r, Some(f)))) else {
        println!("\n=== MORE: no saved output for S-{num}: it is still running, was stopped, went to the desk tab, or is older than the newest {RUNS_KEEP} runs; @MORE runs lists this chat's ===");
        return;
    };
    let text = vtext(vget(&run, "output"));
    let where_ = match from.as_deref() {
        Some("") => "; it ran in another checkout of this project".to_string(),
        Some(f) => format!("; it ran in {f}"),
        None => String::new(),
    };
    match saved_part(&text, part, crate::engine::r2::output::MORE_PART) {
        Some((t, all)) => {
            println!("\n=== OUTPUT OF S-{num}, as it ended (part {part} of {all}{}{where_}) ===", if part < all { format!("; @MORE S-{num} | {} for the next", part + 1) } else { String::new() });
            println!("{}", t.trim_end_matches('\n'));
        }
        None => println!("\n=== MORE: S-{num} has no part {part} ==="),
    }
}

pub const LOOP_AT: i64 = 3;

/// True for a script that did and read nothing: no changes, no searches, no probes, no help.
pub fn idle_script(p: &Value) -> bool {
    let t = |k: &str| truthy(vget(p, k));
    // Comment (decision): leader PM-467: LOOP CHECK told a chat the user may be pasting in a loop after runs of @MORE, @PING, @MSG_ACK or @L1_REFRESH, which read messages, acknowledge them or print what was cut; a run that does any of these did something
    let acts = t("ping") || t("msg_acks") || t("wait_msgs") || t("unsends") || t("msg_redirect") || t("more") || t("l1_refresh") || t("context") || t("handshake") || t("handshake_of");
    read_only(p) && !(acts || t("probes") || t("xrefs") || t("greps") || t("finds") || t("list_dir") || t("list_rec") || t("helps") || t("git_status") || t("verdict_lists"))
}

/// True when a script only reads: no file, note, goal, git, undo or @RUN actions.
pub fn read_only(p: &Value) -> bool {
    !(changes(p) || truthy(vget(p, "runs")))
}

/// Numbering and shell from the machine-local state file; the goal from .llm_harness/goal.md, which travels with the project.
pub fn load_state() -> Value {
    let mut st = json!({"last_num": 0, "last_id": "", "committed_through": 0, "goal": "", "shell": ""});
    let sp = g(&STATE_PATH);
    let wnd = g(&WORKSPACE_NOTES_DIR);
    if g(&MODE) == "git" && !isfile(&sp) && isfile(&join(&[&wnd, "state.json"])) {
        carry_state(&wnd, true);
        println!("  (carried numbering and undo history from the memory folder into git mode)");
    }
    if let Some(o) = load_json(Path::new(&sp), json!({})).as_object() {
        for (k, v) in o {
            st[k] = v.clone();
        }
    }
    let gp = g(&GOAL_PATH);
    if isfile(&gp) {
        st["goal"] = json!(read_text(&gp).unwrap_or_default().trim());
    } else if truthy(vget(&st, "goal")) {
        write_goal(&vtext(&st["goal"]));
    }
    st
}

/// Keep the pinned goal in the project tree beside notes.md, so moves, clones and pulls carry it.
pub fn write_goal(text: &str) {
    makedirs(&g(&WORKSPACE_NOTES_DIR));
    let _ = std::fs::write(g(&GOAL_PATH), format!("{}\n", text.trim()));
}

/// Python's import-time @footer_rule registrations of the GOAL lines; main calls it once at startup, after register_footer_rules_r3a.
pub fn register_footer_rules_r3b() {
    footer_rule("GOAL", &["goal-set"], _foot_goal);
    footer_rule("GOAL (not set)", &["goal-missing"], _foot_goal_missing);
}

pub fn _foot_goal(_why: &str) -> Value {
    json!(format!("GOAL: {}", py_str(vget(&foot_state(), "goal"))))
}

pub fn _foot_goal_missing(_why: &str) -> Value {
    json!("GOAL: not set -> pin the user's long-term goal with @GOAL <text> in the next script")
}

#[cfg(test)]
mod saved_run_tests {
    use super::*;

    #[test]
    fn a_saved_output_comes_whole_in_parts_cut_at_lines() {
        let text: String = (0..90).map(|i| format!("line {i:02}\n")).collect();
        let (first, all) = saved_part(&text, 1, 100).unwrap();
        assert!(all > 1 && clen(&first) <= 100 && first.ends_with('\n'));
        assert_eq!((1..=all).map(|n| saved_part(&text, n, 100).unwrap().0).collect::<String>(), text.trim_end(), "nothing but the last line end is lost");
        assert!(saved_part(&text, all + 1, 100).is_none() && saved_part(&text, 0, 100).is_none());
        let long = "x".repeat(300);
        assert_eq!(saved_part(&long, 1, 100), Some((long.clone(), 1)), "one line longer than a part is not cut");
        assert_eq!(saved_part("", 1, 100), Some((String::new(), 1)));
    }

    #[test]
    fn a_saved_script_names_its_chat_and_what_it_did() {
        let s = "@SESSION me | an aim | tags: rust\n@WORKSPACE /x\n@MSG_ACK PM-1\n@RUN cargo test\n";
        assert_eq!(saved_script(s), ("me".to_string(), "@RUN cargo test".to_string()));
        assert_eq!(saved_script("@SESSION me\n").1, "(nothing but its header)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ops_bits() {
        let p = json!({"ops": [], "notes": [], "scope": null, "runs": [], "role": "list", "peer": "LIST"});
        assert!(side_allowed(&p) && read_only(&p) && idle_script(&p));
        assert!(!read_only(&json!({"runs": ["x"], "scope": null})));
        assert!(!read_only(&json!({"borrow": "owner", "scope": null})) && !read_only(&json!({"reclaim": true, "scope": null})));
        assert!(!side_allowed(&json!({"scope": {"aim": "x"}})));
        assert!(!idle_script(&json!({"scope": null, "greps": ["x"]})));
        assert!(idle_script(&json!({"scope": null})), "a run with nothing but its header is footer only");
        for (k, v) in [("ping", json!(true)), ("msg_acks", json!(["PM-1"])), ("wait_msgs", json!(["PM-1"])), ("more", json!(true)), ("more", json!("S-12")), ("l1_refresh", json!(true)), ("context", json!(true))] {
            assert!(!idle_script(&json!({"scope": null, k: v})), "a run of {k} does something, so LOOP CHECK does not count it");
        }
        let d = std::env::temp_dir().join(format!("r3prune-{}", super::super::util::uuid4_hex()));
        crate::storage::make_dirs(d.join("a/b/__pycache__")).unwrap();
        let base = d.to_string_lossy().into_owned();
        let (gone, kept) = prune_emptied_parents(&[format!("{base}/a/b/f.txt")]);
        assert!(kept.is_empty());
        assert_eq!(gone[0], format!("{base}/a/b"));
        assert!(!d.join("a").exists());
        let _ = std::fs::remove_dir_all(&d);
        let w = std::env::temp_dir().join(format!("r3walk-{}", super::super::util::uuid4_hex()));
        crate::storage::make_dirs(w.join("x/y")).unwrap();
        std::fs::write(w.join("x/y/z.txt"), "1").unwrap();
        std::fs::write(w.join("top.txt"), "1").unwrap();
        let n: usize = walk(&w.to_string_lossy()).iter().map(|(_, _, f)| f.len()).sum();
        assert_eq!(n, 2);
        let _ = std::fs::remove_dir_all(&w);
    }

    /// @REDO of a script another worktree of the project ran names the folder it ran in; this folder's own runs come first, and find_run (replay of an identical paste) stays this folder's own.
    #[test]
    fn redo_finds_other_worktree_run() {
        use crate::engine::r1::consts::{gset, gv, HARNESS_DIR, SHARED_DIR};
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let base = std::env::temp_dir().join(format!("redo-wt-{}", super::super::util::uuid4_hex()));
        let common = base.join("proj").join(".git");
        let mine = common.join("worktrees").join("me").join("terminal-only");
        let other = common.join("worktrees").join("other");
        let other_folder = base.join("proj.other");
        crate::storage::make_dirs(mine.join("runs")).unwrap();
        crate::storage::make_dirs(other.join("terminal-only").join("runs")).unwrap();
        crate::storage::make_dirs(common.join("terminal-only").join("runs")).unwrap();
        std::fs::write(other.join("gitdir"), format!("{}\n", other_folder.join(".git").to_string_lossy())).unwrap();
        std::fs::write(other.join("terminal-only").join("runs").join("000042_S-42.json"), json!({"payload": "@SESSION w | x\n@RUN ls"}).to_string()).unwrap();
        std::fs::write(common.join("terminal-only").join("runs").join("000043_S-43.json"), json!({"payload": "@RUN pwd"}).to_string()).unwrap();
        let (prev_h, prev_s) = (gv(&HARNESS_DIR), gv(&SHARED_DIR));
        gset(&HARNESS_DIR, &mine.to_string_lossy());
        gset(&SHARED_DIR, &common.join("terminal-only").to_string_lossy());
        let (_, err42) = expand_redo("@REDO 42");
        let (_, err43) = expand_redo("@REDO 43");
        let (_, err44) = expand_redo("@REDO 44");
        let local = find_run(42);
        std::fs::write(mine.join("runs").join("000042_S-42.json"), json!({"payload": "@RUN mine"}).to_string()).unwrap();
        let (txt_own, err_own) = expand_redo("@REDO 42");
        gset(&HARNESS_DIR, &prev_h);
        gset(&SHARED_DIR, &prev_s);
        let _ = std::fs::remove_dir_all(&base);
        let wt = other_folder.to_string_lossy().into_owned();
        let main = base.join("proj").to_string_lossy().into_owned();
        assert!(err42.as_deref().is_some_and(|e| e.contains(&wt) && e.contains(&format!("@WORKSPACE {wt}")) && e.contains("@REDO 42")), "a run of another worktree names its folder and the line that reruns it there: {err42:?}");
        assert!(err43.as_deref().is_some_and(|e| e.contains(&format!("@WORKSPACE {main}"))), "a run of the main checkout names the main checkout: {err43:?}");
        assert!(err44.as_deref().is_some_and(|e| e.contains("no saved text")), "a number no checkout saved is still refused as before: {err44:?}");
        assert!(local.is_none(), "find_run stays this folder's own, since an identical re-paste replays only this folder's run");
        assert!(err_own.is_none() && txt_own.contains("@RUN mine"), "this folder's own run of that number comes first: {txt_own} {err_own:?}");
    }

    /// '@REDO S-<n>', the number as footers and @MORE print it, is @REDO <n>.
    #[test]
    fn redo_takes_the_number_as_footers_print_it() {
        use crate::engine::r1::consts::{gset, gv, HARNESS_DIR};
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let base = std::env::temp_dir().join(format!("redo-s-{}", super::super::util::uuid4_hex()));
        let mine = base.join("terminal-only");
        crate::storage::make_dirs(mine.join("runs")).unwrap();
        std::fs::write(mine.join("runs").join("000042_S-42.json"), json!({"payload": "@RUN mine"}).to_string()).unwrap();
        let prev = gv(&HARNESS_DIR);
        gset(&HARNESS_DIR, &mine.to_string_lossy());
        let got: Vec<(String, String, Option<String>)> = ["@REDO S-42", "@REDO s-42", "@REDO 42"].iter().map(|l| { let (t, e) = expand_redo(l); (l.to_string(), t, e) }).collect();
        gset(&HARNESS_DIR, &prev);
        let _ = std::fs::remove_dir_all(&base);
        for (line, txt, err) in got {
            assert!(err.is_none() && txt.contains("@RUN mine"), "{line} runs script 42 again: {txt} {err:?}");
        }
    }
}
