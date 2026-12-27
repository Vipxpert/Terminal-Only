// /llm_harness/rust/crates/harness-core/src/engine/r1/tree_check.rs
//! harness.py L5498-5786: tree node hashes, the tree drift check (@PROBE ... | Check) and the unused-definition check (@PROBE ... | Unused).

use super::graph::{cbm_clean, ensure_graph_index, find_cbm, print_coverage_note, run_cbm, CODE_EXTS};
use super::header::project_name;
use super::io::{load_json, norm_nl, read_bytes, read_text, save_json, sha_of};
use super::pyos::{os_path_isfile, os_path_join, py_splitlines};
use super::readonly::{repo_files, word_occurs};
use super::scope::{block_bounds, def_info, norm_ws, tree_key, tree_nodes, ANCHOR_RE, SFC_BLOCK};
use super::stubs::{agent_mode, print, scope_path_covers, INSPECT_DIR};
use super::tree::tree_file_name;
use crate::engine::common::sha1_hex;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;

pub fn tree_hashes_path() -> String {
    os_path_join(&[crate::storage::project_dir_name(std::path::Path::new(".")), "tree_hashes.json"])
}

static ANCHOR_LEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(?:#|//|<!--|--|;|::)\s*#?\s*[-=*]*\s*").unwrap());

/// a == anchor, or a starts with anchor followed by ' ', '(' or ':'.
fn anchor_hit(a: &str, anchor: &str) -> bool {
    a == anchor || (a.starts_with(anchor) && matches!(a[anchor.len()..].chars().next(), Some(' ' | '(' | ':')))
}

/// Hash of the lines of one # Stage node using indentation-aware block_bounds so nested # Stage blocks inside functions hash their own scope cleanly; None when the anchor is missing.
pub fn stage_hash(body: &str, anchor: &str) -> Option<String> {
    // Comment (decision): stopping at the very next ANCHOR_RE broke nested/indented # Stage blocks inside large functions (2026-12-11); block_bounds(lines, n, True) respects indentation so outer stages include inner stages and stop at dedent or same-level siblings
    let lines: Vec<String> = body.split('\n').map(String::from).collect();
    for (n, l) in lines.iter().enumerate() {
        if !ANCHOR_RE.is_match(l) {
            continue;
        }
        if anchor_hit(&norm_ws(&ANCHOR_LEAD.replace(l, "")), anchor) {
            let (start, end) = block_bounds(&lines, n, true);
            return Some(sha1_hex(lines[start..end].join("\n").as_bytes()));
        }
    }
    None
}

/// The confirmed node hashes in .llm_harness/tree_hashes.json, or None when no baseline exists yet.
pub fn load_tree_hashes() -> Option<Map<String, Value>> {
    load_json(&tree_hashes_path(), Value::Null).get("nodes").and_then(Value::as_object).cloned()
}

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

fn no_memory_writes() -> bool {
    agent_mode() || !super::consts::gv(&INSPECT_DIR).is_empty()
}

/// Compare each node's code hash with the last confirmed one and list CHANGED (the code differs: review needed, not necessarily a wrong description) and UNCONFIRMED (never confirmed) nodes; 'Confirm all' or 'Confirm <part of a node>' records the current hashes as reviewed. A file node whose stages have their own nodes is left to them.
pub fn tree_hash_report(rel: &str, current: &[(String, String)], action: &str, descs: &HashMap<String, String>) {
    let mine: Vec<&(String, String)> = current.iter().filter(|(_, v)| !v.is_empty()).collect();
    let parents: HashSet<&str> = mine.iter().filter(|(k, _)| k.contains(" # ")).map(|(k, _)| k.split(" # ").next().unwrap()).collect();
    let mine: Vec<&(String, String)> = mine.into_iter().filter(|(k, _)| !parents.contains(k.as_str())).collect();
    let stored = load_tree_hashes();
    let action = action.trim();
    let (word, what) = action.split_once(' ').unwrap_or((action, ""));
    let what = what.trim();
    let record = |v: &str, k: &str| json!({"hash": v, "time": now(), "desc": descs.get(k)});
    if word.to_lowercase() == "confirm" {
        if no_memory_writes() {
            print("  [CONFIRM REFUSED] recording a confirmation writes project memory, so it is not done in auto-shell or inspect mode. Nothing changed.");
            return;
        }
        if what.is_empty() {
            print("  [CONFIRM] say which: '| Check | Confirm all' or '| Check | Confirm <part of a node's text>'. Nothing changed.");
            return;
        }
        let w = what.to_lowercase();
        let picked: Vec<&&(String, String)> = mine.iter().filter(|(k, _)| w == "all" || k.to_lowercase().contains(&w)).collect();
        if picked.is_empty() {
            print(&format!("  [CONFIRM] no node matches '{}'. Nothing changed.", what));
            return;
        }
        let mut nodes = stored.unwrap_or_default();
        for (k, v) in &picked {
            nodes.insert(k.clone(), record(v, k));
        }
        let _ = crate::storage::make_dirs(crate::storage::project_dir_name(std::path::Path::new(".")));
        save_json(&tree_hashes_path(), &json!({"nodes": nodes}));
        print(&format!("  [CONFIRMED] {} node(s) recorded as reviewed against their current code", picked.len()));
        return;
    }
    let Some(mut stored) = stored else {
        print("--- [TREE HASHES: no baseline yet] ---");
        print(&format!("  -> after checking the descriptions, record today's code as reviewed with: @PROBE /{} | Check | Confirm all", rel));
        return;
    };
    // Comment (decision): a node whose description line changed since it was confirmed counts as reviewed, however the description was edited (hunk, by hand or pulled from git), so its hash is refreshed; nothing is written in auto-shell or inspect mode, where the node is only left out of this run's CHANGED list
    let mut refreshed = 0;
    for (k, v) in &mine {
        let e = stored.get(k).cloned().unwrap_or(Value::Null);
        let old = e.get("desc").and_then(Value::as_str).filter(|d| !d.is_empty());
        if let (Some(old), Some(d)) = (old, descs.get(k).filter(|d| !d.is_empty())) {
            if old != d {
                stored.insert(k.clone(), record(v, k));
                refreshed += 1;
            }
        }
    }
    if refreshed > 0 {
        if !no_memory_writes() {
            let _ = crate::storage::make_dirs(crate::storage::project_dir_name(std::path::Path::new(".")));
            save_json(&tree_hashes_path(), &json!({"nodes": stored}));
        }
        print(&format!("  [REFRESHED] {} node(s): the description was edited since it was confirmed, so it counts as reviewed against the current code", refreshed));
    }
    let mut changed: Vec<&String> = mine.iter().filter(|(k, v)| stored.get(k).map_or(false, |e| e.get("hash").and_then(Value::as_str) != Some(v.as_str()))).map(|(k, _)| k).collect();
    let mut new: Vec<&String> = mine.iter().filter(|(k, _)| !stored.contains_key(k)).map(|(k, _)| k).collect();
    changed.sort();
    new.sort();
    print(&format!("--- [TREE HASHES: {} changed since confirmed, {} never confirmed] ---", changed.len(), new.len()));
    for k in changed.iter().take(30) {
        print(&format!("  CHANGED: {}", k));
    }
    for k in new.iter().take(30) {
        print(&format!("  UNCONFIRMED: {}", k));
    }
    if !changed.is_empty() || !new.is_empty() {
        print(&format!("  -> review each: edit its description with @HUNK, or leave it and run @PROBE /{} | Check | Confirm <part of the node's text>. CHANGED means review needed, not that the description is wrong.", rel));
    }
}

static TREE_NAME_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([A-Za-z_$][\w$]*)\(\)").unwrap());
static ARROW_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:->|\(\))\s*([A-Za-z_$][\w$]*)").unwrap());
static TREE_SCOPE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*#\s*tree-scope\s*:\s*(.+)$").unwrap());

fn put(v: &mut Vec<(String, String)>, k: String, val: String) {
    match v.iter_mut().find(|(o, _)| *o == k) {
        Some(slot) => slot.1 = val,
        None => v.push((k, val)),
    }
}

/// Drift check: tree nodes whose file, function/class name or # Stage anchor no longer exists in the code.
pub fn check_tree(rel: &str, lines: &[String], target: &str) {
    let proj = format!("/{}", project_name());
    let (mut texts, mut anchor_lines): (HashMap<String, String>, HashMap<String, Vec<String>>) = (HashMap::new(), HashMap::new());
    let mut stale: Vec<(usize, String, String)> = Vec::new();
    let (mut n_file, mut n_name, mut n_anchor) = (0, 0, 0);
    let (mut folders, mut files): (Vec<(usize, String)>, Vec<(usize, String)>) = (Vec::new(), Vec::new());
    let (mut documented, mut tree_dirs): (HashSet<String>, HashSet<String>) = (HashSet::new(), HashSet::new());
    let (mut current, mut descs): (Vec<(String, String)>, Vec<(String, String)>) = (Vec::new(), Vec::new());
    for (i, d, label) in tree_nodes(lines) {
        while folders.last().map_or(false, |f| f.0 >= d) {
            folders.pop();
        }
        while files.last().map_or(false, |f| f.0 >= d) {
            files.pop();
        }
        let head = label.split(" (").next().unwrap_or("").trim().to_string();
        let key = tree_key(&label);
        if key.starts_with('/') {
            if d == 0 && key != proj {
                stale.push((i, label.clone(), format!("root node should be {} (not a file or subpath)", proj)));
            }
            if key.contains(" & ") && key.split(" & ").any(|p| tree_file_name(p.trim().rsplit('/').next().unwrap_or(""), "")) {
                stale.push((i, label, "split '&'-combined files into separate bare-filename nodes under their /folder node".into()));
                continue;
            }
            let path = if key == proj || key.starts_with(&format!("{}/", proj)) { &key[proj.len()..] } else { key.as_str() };
            let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
            if d > 0 && !segs.is_empty() && tree_file_name(segs[segs.len() - 1], &segs[..segs.len() - 1].join("/")) && !Path::new(&segs.join("/")).is_dir() {
                stale.push((i, label, "file node should be a bare filename under its /folder node, not a leading-/ path".into()));
                continue;
            }
            let base = if segs.len() != 1 || folders.is_empty() { segs.join("/") } else { format!("{}/{}", folders.last().unwrap().1, segs[0]) };
            let base = base.trim_matches('/').to_string();
            folders.push((d, base.clone()));
            tree_dirs.insert(base);
            continue;
        }
        let here = folders.last().map_or(String::new(), |f| f.1.clone());
        if key.contains(" & ") && key.split(" & ").any(|p| tree_file_name(p.trim().trim_start_matches('/').rsplit('/').next().unwrap_or(""), &here)) {
            stale.push((i, label, "split '&'-combined files into separate nodes (or ' / ' pair)".into()));
            continue;
        }
        let parts: Vec<&str> = key.split(" / ").map(str::trim).collect();
        if !parts.is_empty() && parts.iter().all(|p| tree_file_name(p, &here)) {
            let paths: Vec<String> = parts.iter().map(|p| format!("{}/{}", here, p).trim_start_matches('/').to_string()).collect();
            files.push((d, paths[0].clone()));
            documented.extend(paths.iter().cloned());
            let hs: Vec<Option<String>> = paths.iter().map(|p| sha_of(p)).collect();
            if hs.iter().all(|h| h.as_deref().map_or(false, |x| !x.is_empty())) {
                let k = format!("{} | {}", rel, paths.join(" / "));
                put(&mut current, k.clone(), hs.into_iter().flatten().collect::<Vec<_>>().join("+"));
                put(&mut descs, k, sha1_hex(label.as_bytes()));
            }
            for p in &paths {
                n_file += 1;
                if !os_path_isfile(p) {
                    stale.push((i, label.clone(), format!("file not found: /{}", p)));
                }
            }
            continue;
        }
        let Some(fpath) = files.last().map(|f| f.1.clone()).filter(|f| os_path_isfile(f)) else { continue };
        let body = texts.entry(fpath.clone()).or_insert_with(|| read_text(&fpath).unwrap_or_else(|e| panic!("OSError: {}", e))).clone();
        if head.starts_with('#') {
            let anchor = norm_ws(head.trim_start_matches('#').trim_start_matches(|c| matches!(c, '*' | '-' | '=' | ' ')).trim());
            n_anchor += 1;
            let al = anchor_lines.entry(fpath.clone()).or_insert_with(|| body.split('\n').filter(|l| ANCHOR_RE.is_match(l)).map(|l| norm_ws(&ANCHOR_LEAD.replace(l, ""))).collect());
            if !anchor.is_empty() && !al.iter().any(|a| anchor_hit(a, &anchor)) {
                stale.push((i, label, format!("anchor not found in /{}: {}", fpath, anchor)));
            } else if !anchor.is_empty() {
                if let Some(h) = stage_hash(&body, &anchor) {
                    let k = format!("{} | {} # {}", rel, fpath, anchor);
                    put(&mut current, k.clone(), h);
                    put(&mut descs, k, sha1_hex(label.as_bytes()));
                }
            }
            continue;
        }
        let mut names: Vec<String> = TREE_NAME_RE.captures_iter(&head).map(|c| c[1].to_string()).collect();
        if let Some(m) = ARROW_NAME.captures(&head) {
            names.push(m[1].to_string());
        }
        let mut seen = HashSet::new();
        for name in names.into_iter().filter(|n| seen.insert(n.clone())) {
            n_name += 1;
            if !word_occurs(&body, &name) {
                stale.push((i, label.clone(), format!("name not found in /{}: {}", fpath, name)));
            }
        }
    }
    print(&format!("--- [Tree check: {} file(s), {} name(s), {} anchor(s) checked | {} stale] ---", n_file, n_name, n_anchor, stale.len()));
    for (i, label, why) in &stale {
        print(&format!("  L{}: {}\n      -> {}", i + 1, label.chars().take(110).collect::<String>(), why));
    }
    if !stale.is_empty() {
        print("  -> fix a stale node in the script that next touches its file; a tree-only cleanup needs the user's request.");
    }
    // Comment (decision): UNDOCUMENTED covers the project root and the folders the tree names, so a folder the tree never mentions cannot flood the list; vertical domain trees may add '# tree-scope: <glob>, ...' in their top lines to restrict UNDOCUMENTED to that domain only
    let scope_globs: Vec<String> = lines.iter().take(8).find_map(|l| TREE_SCOPE.captures(l)).map_or(Vec::new(), |m| m[1].split(',').filter(|g| !g.trim().is_empty()).map(|g| g.trim().replace('\\', "/").trim_start_matches('/').to_string()).collect());
    let mut undoc: Vec<String> = repo_files(".").into_iter().map(|x| x.replace('\\', "/")).filter(|f| !documented.contains(f) && if scope_globs.is_empty() { tree_dirs.contains(f.rsplit_once('/').map_or("", |x| x.0)) } else { scope_globs.iter().any(|g| scope_path_covers(f, g)) }).collect();
    undoc.sort();
    if !undoc.is_empty() {
        print(&format!("--- [UNDOCUMENTED: {} file(s) in documented folders have no tree node] ---", undoc.len()));
        for f in undoc.iter().take(30) {
            print(&format!("  /{}", f));
        }
        if undoc.len() > 30 {
            print(&format!("  ... +{} more", undoc.len() - 30));
        }
        print("  -> add a node for each in the script that next touches the tree; report only, nothing was changed.");
    }
    tree_hash_report(rel, &current, target, &descs.into_iter().collect());
}

/// A definition row: (name, kind, start line, end line, callers or None).
pub type DefRow = (String, String, usize, usize, Option<i64>);

static UNUSED_ROW_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s+(\S+)\s+(Function|Method|Class)\s+(\d+)-(\d+)\s+(\d+)\s+(\d+)\s*$").unwrap());
static UNUSED_HEAD_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\S.*\(([^()]+)\):\s*$").unwrap());
static UNUSED_FLAT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s+(\S+)\s+(Function|Method|Class)\s+(\S+)\s+(\d+)-(\d+)\s+(\d+)\s+(\d+)\s*$").unwrap());
static REF_TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^@(\d+)\+(.*)$").unwrap());
static REF_ROW: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s+(\d+)\s+(\S+)\s*$").unwrap());

fn num(s: &str) -> usize {
    s.parse().unwrap_or(0)
}

/// The rows of one file in a search_graph answer, or the reason it cannot be used (the part of graph_definitions after the call).
pub fn parse_search_graph(out: &str, rel: &str) -> Result<Vec<DefRow>, String> {
    let (mut rows, mut here, mut refs, mut in_refs): (Vec<DefRow>, Option<String>, HashMap<String, String>, bool) = (Vec::new(), None, HashMap::new(), false);
    let expand = |tok: &str, refs: &HashMap<String, String>| REF_TOKEN.captures(tok).map_or(tok.to_string(), |m| format!("{}{}", refs.get(&m[1]).map_or("", String::as_str), &m[2]));
    for ln in cbm_clean(out).split('\n') {
        if ln.starts_with("results_refs:") {
            in_refs = true;
            continue;
        }
        if in_refs {
            if let Some(r) = REF_ROW.captures(ln) {
                refs.insert(r[1].to_string(), r[2].to_string());
                continue;
            }
            in_refs = false;
        }
        if let Some(f) = UNUSED_FLAT_RE.captures(ln) {
            if expand(&f[3], &refs).replace('\\', "/") == rel {
                let name = expand(&f[1], &refs);
                rows.push((name.rsplit('.').next().unwrap_or("").to_string(), f[2].to_string(), num(&f[4]), num(&f[5]), Some(num(&f[6]) as i64)));
            }
            continue;
        }
        if let Some(h) = UNUSED_HEAD_RE.captures(ln) {
            here = Some(h[1].replace('\\', "/"));
            continue;
        }
        if let Some(m) = UNUSED_ROW_RE.captures(ln) {
            if here.as_deref() == Some(rel) {
                rows.push((m[1].to_string(), m[2].to_string(), num(&m[3]), num(&m[4]), Some(num(&m[5]) as i64)));
            }
        }
    }
    if out.contains("has_more: true") {
        return Err("search_graph returned a partial list".into());
    }
    Ok(rows)
}

/// [(name, kind, start, end, callers)] for one file from CBM's search_graph, or (None, reason) when the graph cannot answer.
pub fn graph_definitions(rel: &str) -> Result<Vec<DefRow>, String> {
    let exe = find_cbm().ok_or_else(|| "codebase-memory-mcp is not installed".to_string())?;
    let (project, err) = ensure_graph_index(&exe, false);
    let project = project.ok_or_else(|| err.unwrap_or_default())?;
    let pattern = format!("*{}", rel);
    let (rc, out, err) = run_cbm(&exe, &["search_graph", "--project", &project, "--file-pattern", &pattern, "--limit", "2000"], 120);
    if rc != Some(0) {
        let said = { let e = cbm_clean(&err); if e.is_empty() { cbm_clean(&out) } else { e } };
        return Err(format!("search_graph failed: {}", py_splitlines(&said).last().map_or("no output".to_string(), |l| l.to_string())));
    }
    parse_search_graph(&out, rel)
}

/// [(name, kind, start, end, None)] from the harness's own definition finder; callers unknown.
pub fn text_definitions(lines: &[String]) -> Vec<DefRow> {
    let mut rows = Vec::new();
    for (i, ln) in lines.iter().enumerate() {
        if let Some((name, _)) = def_info(ln) {
            if !SFC_BLOCK.is_match(ln) {
                rows.push((name, "Definition".into(), i + 1, block_bounds(lines, i, false).1, None));
            }
        }
    }
    rows
}

fn ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// pat.finditer(line) for r"(?<![\w$])(" + names longest first + r")(?![\w$])": each (name, end byte).
// Comment (workaround): regex crate has no lookaround/backreferences; each start is tried with every name in order, as the alternation would
pub fn word_hits(line: &str, names: &[String]) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < line.len() {
        let before_ok = !line[..pos].chars().next_back().map_or(false, ident);
        let hit = if before_ok { names.iter().find(|n| line[pos..].starts_with(n.as_str()) && !line[pos + n.len()..].chars().next().map_or(false, ident)) } else { None };
        match hit {
            Some(n) if !n.is_empty() => {
                out.push((n.clone(), pos + n.len()));
                pos += n.len();
            }
            _ => pos += line[pos..].chars().next().map_or(1, char::len_utf8),
        }
    }
    out
}

static SKIP_NAMES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(__\w+__|main|init)$").unwrap());
static CALL_AFTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*\(").unwrap());

/// Candidates for deletion: definitions in one file that nothing calls (call graph) and that no other line mentions (text).
pub fn check_unused(rel: &str, lines: &[String]) {
    let (mut rows, mut source) = (graph_definitions(rel), "call graph + text".to_string());
    if matches!(&rows, Ok(r) if r.is_empty()) && !text_definitions(lines).is_empty() {
        rows = Err("the graph listed no definitions for this file, though it has some".into());
    }
    let rows = match rows {
        Ok(r) => r,
        Err(why) => {
            source = format!("text only (graph unavailable: {})", why);
            text_definitions(lines)
        }
    };
    let cands: Vec<&DefRow> = rows.iter().filter(|r| !SKIP_NAMES.is_match(&r.0) && r.4.map_or(true, |c| c == 0)).collect();
    let mut names: Vec<String> = cands.iter().map(|r| r.0.clone()).collect::<HashSet<_>>().into_iter().collect();
    names.sort_by(|a, b| b.len().cmp(&a.len()).then(a.cmp(b)));
    let mut hits: HashMap<String, Vec<(String, usize, bool)>> = names.iter().map(|n| (n.clone(), Vec::new())).collect();
    if !names.is_empty() {
        for f in repo_files(".") {
            if std::fs::metadata(&f).map_or(true, |m| m.len() > 1000000) {
                continue;
            }
            let Ok(raw) = read_bytes(&f) else { continue };
            if raw[..raw.len().min(4096)].contains(&0) {
                continue;
            }
            let is_code = CODE_EXTS.iter().any(|e| f.ends_with(e));
            for (i, ln) in norm_nl(&String::from_utf8_lossy(&raw)).split('\n').enumerate() {
                let info = def_info(ln);
                for (name, end) in word_hits(ln, &names) {
                    if info.as_ref().map_or(false, |x| x.0 == name) {
                        continue;
                    }
                    let call = is_code && CALL_AFTER.is_match(&ln[end..]);
                    hits.get_mut(&name).unwrap().push((f.clone(), i + 1, call));
                }
            }
        }
    }
    let mut found = Vec::new();
    for (name, kind, a, b, _) in &cands {
        let outside: Vec<(String, usize, bool)> = hits.get(name).into_iter().flatten().filter(|h| !(h.0 == rel && *a <= h.1 && h.1 <= *b)).cloned().collect();
        let calls: Vec<(String, usize, bool)> = outside.iter().filter(|h| h.2).cloned().collect();
        if source.starts_with("text") && !outside.is_empty() {
            continue;
        }
        let decorated = *a >= 2 && lines[a - 2].trim().starts_with('@');
        let rank = if !calls.is_empty() { 2 } else if !outside.is_empty() { 1 } else { 0 };
        found.push((rank, *a, name.clone(), kind.clone(), outside, calls, decorated));
    }
    print(&format!("--- [Unused check: /{} | source: {} | {} definition(s), {} candidate(s), strongest first] ---", rel, source, rows.len(), found.len()));
    if source.starts_with("call") {
        print_coverage_note(Some(rel));
    }
    found.sort_by(|x, y| (x.0, x.1, &x.2, &x.3).cmp(&(y.0, y.1, &y.2, &y.3)));
    let where_ = |xs: &[(String, usize, bool)]| xs.iter().take(3).map(|x| format!("/{}:{}", x.0, x.1)).collect::<Vec<_>>().join(", ");
    for (_, a, name, kind, outside, calls, decorated) in &found {
        let mut notes = vec![if source.starts_with("text") {
            "no other mentions".to_string()
        } else if !calls.is_empty() {
            format!("no callers in the graph, but called by name {}x (e.g. {}): the graph likely missed it, treat as live", calls.len(), where_(calls))
        } else if !outside.is_empty() {
            format!("no callers; mentioned {}x but never as a call ({}): check for string or dynamic use", outside.len(), where_(outside))
        } else {
            "no callers; no other mentions".to_string()
        }];
        if *decorated {
            notes.push("decorated, so a framework may call it".into());
        }
        print(&format!("  L{} {}() {} -> {}", a, name, kind, notes.join("; ")));
    }
    if !found.is_empty() {
        print("  -> candidates only: confirm each in source (routes, decorators, getattr or string names, other languages over HTTP) before deleting.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    const PY: &str = r#"
import re
d = json.load(sys.stdin)
h.find_cbm = lambda: "cbm"
h.ensure_graph_index = lambda exe, force=False: ("proj", None)
h.run_cbm = lambda exe, args, timeout: (0, d["graph"], "")
names = sorted(set(d["names"]), key=len, reverse=True)
pat = re.compile(r"(?<![\w$])(" + "|".join(re.escape(n) for n in names) + r")(?![\w$])")
print(json.dumps({
    "stage": [h.stage_hash(d["body"], a) for a in d["anchors"]],
    "text": [list(r) for r in h.text_definitions(d["body"].split("\n"))],
    "graph": [[list(r) for r in h.graph_definitions(f)[0] or []] for f in d["files"]],
    "hits": [[[m.group(1), m.end()] for m in pat.finditer(l)] for l in d["lines"]]}))
"#;

    #[test]
    fn tree_check_parts_match_python() {
        let body = "# Stage: setup (load)\nimport os\n\ndef f():\n    # Stage: inner\n    return 1\n\nclass K:\n    pass\n";
        let graph = "level=info x\nsrc/a.py (src/a.py):\n  f  Function  3-5  0  1\n  K  Class  8-9  2  0\nother (b.py):\n  g  Function  1-2  0  0\nresults_refs:\n  1  src/\n  mod.h  Method  @1+a.py  10-12  0  3\n";
        let d = json!({"body": body, "anchors": ["setup", "inner", "setup (load)", "missing"], "graph": graph, "files": ["src/a.py", "b.py"],
                       "names": ["foo", "foobar", "$x", "a_b"], "lines": ["foo(1) + foobar + foox", "a_b.foo $x x$x", "xfoo foo"]});
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let pycode = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\n{}", root, PY);
        let Ok(mut child) = Command::new("python3").arg("-c").arg(&pycode).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else { return };
        child.stdin.take().unwrap().write_all(d.to_string().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let body_lines: Vec<String> = body.split('\n').map(String::from).collect();
        let mut names: Vec<String> = d["names"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        names.sort_by(|a, b| b.len().cmp(&a.len()));
        let got = json!({
            "stage": d["anchors"].as_array().unwrap().iter().map(|a| stage_hash(body, a.as_str().unwrap())).collect::<Vec<_>>(),
            "text": text_definitions(&body_lines).iter().map(|r| json!([r.0, r.1, r.2, r.3, r.4])).collect::<Vec<_>>(),
            "graph": d["files"].as_array().unwrap().iter().map(|f| parse_search_graph(graph, f.as_str().unwrap()).unwrap_or_default().iter().map(|r| json!([r.0, r.1, r.2, r.3, r.4])).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "hits": d["lines"].as_array().unwrap().iter().map(|l| word_hits(l.as_str().unwrap(), &names).into_iter().map(|(n, e)| json!([n, e])).collect::<Vec<_>>()).collect::<Vec<_>>()
        });
        for k in want.as_object().unwrap().keys() {
            assert_eq!(got[k], want[k], "field {}", k);
        }
    }
}
