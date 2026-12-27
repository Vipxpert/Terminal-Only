// /llm_harness/rust/crates/harness-core/src/engine/r1/tree.rs
//! harness.py L4883-5060 and L5410-5497: the table of contents, scope_around, tree node paths and verdict marks, campaigns, the code-structure tree, the branch skeleton, tree probes and tree_file_name.

use super::consts::*;
use super::footer_git::FootText;
use super::header::project_name;
use super::io::{load_json, read_text, save_json};
use super::payload::truthy;
use super::pyos::{os_path_isfile, os_path_join, os_path_splitext};
use super::scope::{block_bounds, def_info, indent_of, is_toc_line, norm_ws, resolve_code_scope, resolve_tree_scope, tree_key, tree_nodes, tree_path, ANCHOR_RE, CSS_EXTS, CSS_RULE, DATA_DEF, SFC_BLOCK, SKIPPABLE};
use super::search::{print_verdict_hidden, verdict_governor, verdict_items, verdict_passes, verdicts_path, vf_label, Vf};
use super::stubs::{print, state_lock, verdict_changes, CURRENT_SESSION};
use crate::engine::common::fnmatch;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::LazyLock;

static STYLE_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*</?style\b").unwrap());
static AT_BLOCK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*@\w[^{;]*\{\s*$").unwrap());

fn not_comment(l: &str) -> bool {
    let s = l.trim_start();
    !SKIPPABLE[1..].iter().any(|p| s.starts_with(p))
}

/// Per line, whether it is style sheet code: the whole of a .css, .scss or .less file, or the inside of <style> blocks in HTML and Vue files.
pub fn style_flags(rel: &str, lines: &[String]) -> Vec<bool> {
    let ext = os_path_splitext(rel).1.to_lowercase();
    let mut in_style = CSS_EXTS.contains(&ext.as_str());
    let mut out = Vec::new();
    for l in lines {
        if matches!(ext.as_str(), ".html" | ".htm" | ".vue") && STYLE_TAG.is_match(l) {
            in_style = !l.trim_start().starts_with("</");
        }
        out.push(in_style);
    }
    out
}

/// The scope name a TOC line stands for: a definition's or data constant's name, or a CSS rule's or @-block's own text; None for any other line.
pub fn toc_scope_name(line: &str, styled: bool) -> Option<String> {
    if let Some((name, _)) = def_info(line) {
        if !SFC_BLOCK.is_match(line) {
            return Some(name);
        }
    }
    if let Some(m) = DATA_DEF.captures(line) {
        return Some(m[1].to_string());
    }
    if (styled && CSS_RULE.is_match(line) && not_comment(line)) || AT_BLOCK.is_match(line) {
        let s = line.trim();
        let mut c: Vec<char> = s.chars().collect();
        c.pop();
        return Some(norm_ws(&c.into_iter().collect::<String>()));
    }
    None
}

/// The file's scope names, one per line: definitions, anchors, data constants, and CSS rules in style sheets and <style> blocks.
pub fn print_toc(lines: &[String], rel: &str) {
    let styled = style_flags(rel, lines);
    for (i, l) in lines.iter().enumerate() {
        let css = styled[i] && CSS_RULE.is_match(l) && not_comment(l);
        if is_toc_line(l) || css || DATA_DEF.is_match(l) {
            print(&format!("  L{}: {}", i + 1, l.trim_end().chars().take(110).collect::<String>()));
        }
    }
}

/// (name, start, end) of the smallest named scope that holds lines a..b and is narrower than lo..hi, or None.
pub fn scope_around(rel: &str, lines: &[String], a: usize, b: usize, lo: usize, hi: usize) -> Option<(String, usize, usize)> {
    let styled = style_flags(rel, lines);
    let mut best: Option<(String, usize, usize)> = None;
    for j in lo.max(a.saturating_sub(200))..hi.min(b + 1) {
        let Some(name) = toc_scope_name(&lines[j], styled[j]) else { continue };
        if name.is_empty() {
            continue;
        }
        let (s, e, note) = resolve_code_scope(lines, &name);
        if note.is_none() && s <= a && b < e && (s, e) != (lo, hi) && best.as_ref().map_or(true, |bb| e - s < bb.2 - bb.1) {
            best = Some((name, s, e));
        }
    }
    best
}

/// {line index: workspace path} for the folder and file nodes of a tree file, resolved the way the drift check does.
pub fn tree_node_paths(lines: &[String]) -> Vec<(usize, String)> {
    let proj = format!("/{}", project_name());
    let (mut out, mut folders): (Vec<(usize, String)>, Vec<(usize, String)>) = (Vec::new(), Vec::new());
    for (i, d, label) in tree_nodes(lines) {
        while folders.last().map_or(false, |f| f.0 >= d) {
            folders.pop();
        }
        let key = tree_key(&label);
        let here = folders.last().map_or(String::new(), |f| f.1.clone());
        if key.starts_with('/') {
            let path = if key == proj || key.starts_with(&format!("{}/", proj)) { &key[proj.len()..] } else { key.as_str() };
            let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
            let base = if segs.len() != 1 || folders.is_empty() { segs.join("/") } else { format!("{}/{}", here, segs[0]) };
            let base = base.trim_matches('/').to_string();
            folders.push((d, base.clone()));
            out.push((i, base));
            continue;
        }
        let parts: Vec<&str> = key.split(" / ").map(str::trim).collect();
        if !parts.is_empty() && parts.iter().all(|p| tree_file_name(p, &here)) {
            out.push((i, format!("{}/{}", here, parts[0]).trim_matches('/').to_string()));
        }
    }
    out
}

fn pystr(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        other => other.to_string(),
    }
}

/// The <<verdict: ...>> mark for a tree node: every chat's verdict on that path, with stale flags.
pub fn tree_verdict_mark(verdicts: &Value, path: Option<&str>) -> String {
    let Some(path) = path.filter(|p| !p.is_empty()) else { return String::new() };
    let recs: Vec<Value> = verdict_items(verdicts).into_iter().filter(|(_, p, _)| p == path).map(|(_, _, v)| v).collect();
    let marks: Vec<String> = recs.iter().map(|v| {
        let (new, changed, gone) = verdict_changes(v, path);
        let by = if recs.len() > 1 { format!(" by {}", v.get("session").filter(|s| truthy(s)).map_or("none".to_string(), pystr)) } else { String::new() };
        let camp = v.get("campaign").filter(|c| truthy(c)).map_or(String::new(), |c| format!(" (campaign {})", pystr(c)));
        let stale = if new.is_empty() && changed.is_empty() && gone.is_empty() { "" } else { ", STALE" };
        format!("{}{}{}{}", pystr(&v["verdict"]), by, camp, stale)
    }).collect();
    if marks.is_empty() { String::new() } else { format!("  <<verdict: {}>>", marks.join("; ")) }
}

pub fn active_campaigns() -> Map<String, Value> {
    load_json(&verdicts_path(), json!({})).get("campaigns").and_then(Value::as_object).cloned().unwrap_or_default()
}

static CAMPAIGN_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^A-Za-z0-9_.-]+").unwrap());

/// @CAMPAIGN <name> | <word> = <meaning>; ...  starts a sweep with its verdict legend; @CAMPAIGN_END <name> ends it and removes its verdicts.
pub fn apply_campaigns(p: &Value) {
    let Some(items) = p.get("campaigns").and_then(Value::as_array).filter(|a| !a.is_empty()) else { return };
    let _lock = state_lock("apply_campaigns");
    let mut data = load_json(&verdicts_path(), json!({"verdicts": {}}));
    if data.get("campaigns").is_none() {
        data["campaigns"] = json!({});
    }
    for it in items {
        let (kind, arg) = (it[0].as_str().unwrap_or(""), it[1].as_str().unwrap_or(""));
        let (name, legend) = arg.split_once('|').unwrap_or((arg, ""));
        // Comment (workaround): '@CAMPAIGN rust-port | Port harness.py to Rust | ported = ...' saved 'Port harness.py to Rust | ported' as the first word, so every 'ported' verdict was refused as outside the legend (2026-12-19); the text before the last | is the campaign's description
        let (about, legend) = legend.rsplit_once('|').unwrap_or(("", legend));
        let name = CAMPAIGN_NAME.replace_all(name.trim(), "-").trim_matches('-').to_string();
        if name.is_empty() {
            print(&format!("  [CAMPAIGN REFUSED] a campaign needs a name: {}", arg));
            continue;
        }
        if kind == "CAMPAIGN_END" {
            if data["campaigns"].get(&name).is_none() {
                print(&format!("  [CAMPAIGN] no active campaign named {}", name));
                continue;
            }
            let gone: Vec<String> = data["verdicts"].as_object().map_or(Vec::new(), |m| m.iter().filter(|(_, v)| v.get("campaign").and_then(Value::as_str) == Some(name.as_str())).map(|(k, _)| k.clone()).collect());
            if let Some(m) = data["verdicts"].as_object_mut() {
                for k in &gone {
                    m.remove(k);
                }
            }
            data["campaigns"].as_object_mut().map(|m| m.remove(&name));
            print(&format!("  [CAMPAIGN ENDED] {}: {} verdict(s) removed", name, gone.len()));
            continue;
        }
        let mut words = Map::new();
        for item in legend.split(';') {
            let (w, meaning) = item.split_once('=').unwrap_or((item, ""));
            if !w.trim().is_empty() {
                words.insert(w.trim().to_string(), json!(meaning.trim()));
            }
        }
        if words.is_empty() {
            print("  [CAMPAIGN REFUSED] expected '@CAMPAIGN <name> | <word> = <meaning>; <word> = <meaning>'");
            continue;
        }
        let shown = words.iter().map(|(k, v)| format!("{} = {}", k, pystr(v))).collect::<Vec<_>>().join("; ");
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        data["campaigns"][&name] = json!({"legend": words, "about": about.trim(), "started": now, "by": *CURRENT_SESSION.lock().unwrap()});
        print(&format!("  [CAMPAIGN] {}: {}", name, shown));
    }
    let _ = crate::storage::make_dirs(gv(&WORKSPACE_NOTES_DIR));
    save_json(&verdicts_path(), &data);
}

/// While a campaign runs, every footer names it with its legend and how many areas carry its verdicts.
pub fn _foot_campaign(_why: &str) -> FootText {
    let verdicts = load_json(&verdicts_path(), json!({"verdicts": {}})).get("verdicts").cloned().unwrap_or(json!({}));
    let vals: Vec<&Value> = verdicts.as_object().map_or(Vec::new(), |m| m.values().collect());
    let camps = active_campaigns();
    let mut names: Vec<&String> = camps.keys().collect();
    names.sort();
    FootText::Many(names.into_iter().map(|name| {
        let cv = &camps[name.as_str()];
        let n = vals.iter().filter(|v| v.get("campaign").and_then(Value::as_str) == Some(name.as_str())).count();
        let about = campaign_about(cv);
        let legend = legend_words(cv).iter().map(|(k, v)| format!("{} = {}", k, pystr(v))).collect::<Vec<_>>().join("; ");
        let what = format!("{}{}", if about.is_empty() { String::new() } else { format!("{} | ", about) }, legend);
        // Comment (decision): the count moves with each verdict and stands in both forms, so it does not make the unchanged legend print again
        if !crate::engine::r3::glossary::line_due(&format!("campaign {name}"), &what) {
            return format!("CAMPAIGN {} ({} area(s) with a verdict): its legend is unchanged, in full earlier", name, n);
        }
        format!("CAMPAIGN {} ({} area(s) with a verdict): {}", name, n, what)
    }).collect())
}

/// A campaign's verdict words and their meanings; a legend saved before descriptions were split off holds 'description | word' as its first word, read here as the word alone.
pub fn legend_words(cv: &Value) -> Vec<(String, Value)> {
    let mut out: Vec<(String, Value)> = Vec::new();
    for (k, v) in cv.get("legend").and_then(Value::as_object).into_iter().flatten() {
        let w = k.rsplit_once('|').map_or(k.as_str(), |x| x.1).trim().to_string();
        match out.iter_mut().find(|(o, _)| *o == w) {
            Some(slot) => slot.1 = v.clone(),
            None => out.push((w, v.clone())),
        }
    }
    out
}

/// A campaign's description: its own field, or the part an older legend kept in front of its first word.
pub fn campaign_about(cv: &Value) -> String {
    if let Some(a) = cv.get("about").filter(|a| truthy(a)) {
        return pystr(a);
    }
    cv.get("legend").and_then(Value::as_object).and_then(|m| m.keys().find(|k| k.contains('|')).map(|k| k.rsplit_once('|').unwrap().0.trim().to_string())).unwrap_or_default()
}

static LINE_RANGE_TAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\(L\d+-L\d+\)\s*$").unwrap());
static ARROW_HEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:->|\(\))\s*").unwrap());

pub fn _tree_norm_key(head: &str) -> String {
    let h = head.trim();
    if h.starts_with('#') {
        let h = LINE_RANGE_TAIL.replace(h, "");
        return format!("#{}", norm_ws(h.trim_start_matches('#').trim_start_matches(|c| matches!(c, '*' | '-' | '=' | ' ')).trim()).to_lowercase());
    }
    let h = ARROW_HEAD.replace(h, "");
    h.split('(').next().unwrap_or("").trim().to_string()
}

/// A node of _code_struct_tree: a definition or # Stage comment and the lines it spans.
#[derive(Debug, Clone)]
pub struct CodeNode {
    pub label: String,
    pub key: String,
    pub start: usize,
    pub end: usize,
    pub ind: i64,
    pub children: Vec<CodeNode>,
}

static IS_TYPE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(?:export\s+)?(?:default\s+)?(?:abstract\s+|public\s+|private\s+|protected\s+|internal\s+|static\s+|final\s+|sealed\s+|open\s+|data\s+)?(?:class|struct|interface|enum|trait|record|type)\b").unwrap());
static ANCHOR_LEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(?:#|//|<!--|--|;|::)\s*#?\s*[-=*]*\s*").unwrap());

fn basename(p: &str) -> String {
    p.rsplit(|c| c == '/' || (cfg!(windows) && c == '\\')).next().unwrap_or(p).to_string()
}

pub fn _code_struct_tree(rel: &str, lines: &[String], scope: &str) -> Result<CodeNode, String> {
    let (mut lo, mut hi) = (0, lines.len());
    if !scope.is_empty() {
        let (l, h, note) = resolve_code_scope(lines, scope);
        if let Some(n) = note.filter(|n| !n.is_empty()) {
            return Err(n);
        }
        (lo, hi) = (l, h);
    }
    // Comment: nodes live in an arena (Python's dicts share one stack); kids[k] are node k's children in order
    let mut arena = vec![CodeNode { label: basename(rel), key: String::new(), start: lo, end: hi, ind: -1, children: Vec::new() }];
    let mut kids: Vec<Vec<usize>> = vec![Vec::new()];
    let mut stack = vec![0usize];
    for i in lo..hi {
        let ln = &lines[i];
        let (label, end) = if let Some((name, _)) = def_info(ln) {
            let label = if IS_TYPE.is_match(ln) { format!("-> {}", name) } else if !name.starts_with('<') { format!("{}()", name) } else { name };
            (label, block_bounds(lines, i, false).1)
        } else if ANCHOR_RE.is_match(ln) {
            (format!("# {}", norm_ws(&ANCHOR_LEAD.replace(ln, ""))), block_bounds(lines, i, true).1)
        } else {
            continue;
        };
        let ind = indent_of(ln) as i64;
        let end = end.min(hi);
        while stack.len() > 1 && (i >= arena[*stack.last().unwrap()].end || ind <= arena[*stack.last().unwrap()].ind) {
            stack.pop();
        }
        let key = _tree_norm_key(&label);
        arena.push(CodeNode { label, key, start: i, end, ind, children: Vec::new() });
        kids.push(Vec::new());
        let k = arena.len() - 1;
        kids[*stack.last().unwrap()].push(k);
        stack.push(k);
    }
    fn build(k: usize, arena: &[CodeNode], kids: &[Vec<usize>]) -> CodeNode {
        let mut n = arena[k].clone();
        n.children = kids[k].iter().map(|&c| build(c, arena, kids)).collect();
        n
    }
    Ok(build(0, &arena, &kids))
}

/// docs/trees/*.txt, sorted, as glob.glob lists them (hidden names left out).
pub fn tree_txt_glob() -> Vec<String> {
    let dir = os_path_join(&["docs", "trees"]);
    let mut names: Vec<String> = std::fs::read_dir(&dir).map_or(Vec::new(), |rd| rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.') && fnmatch(n, "*.txt")).collect());
    names.sort();
    names.into_iter().map(|n| os_path_join(&[&dir, &n])).collect()
}

fn text_lines(t: &str) -> Vec<String> {
    read_text(t).unwrap_or_else(|e| panic!("OSError: {}", e)).split('\n').map(String::from).collect()
}

/// Normalize tree_node_paths() by stripping an unstripped depth-0 root (e.g. /llm_harness in Docker /work or a worktree) when it is not a real top-level directory.
pub fn strip_root_prefix_paths(lines: &[String], paths: Vec<(usize, String)>, is_dir: impl Fn(&str) -> bool) -> Vec<(usize, String)> {
    let norm = |p: &str| {
        let s = p.replace('\\', "/");
        let s = s.trim_start_matches('/');
        s.strip_prefix("./").unwrap_or(s).to_string()
    };
    let root_node = tree_nodes(lines)
        .into_iter()
        .find(|(_, d, _)| *d == 0)
        .map(|(i, _, label)| (i, tree_key(&label)))
        .filter(|(_, k)| k.starts_with('/') && !k[1..].contains('/') && !is_dir(&k[1..]));
    let root_prefix = root_node.and_then(|(ri, k)| {
        let rp = k[1..].to_string();
        let left_unstripped = paths.iter().any(|(pi, p)| *pi == ri && norm(p) == rp);
        if left_unstripped { Some(rp) } else { None }
    });
    let mut out = Vec::new();
    for (idx, p) in paths {
        let mut np = norm(&p);
        if let Some(ref rp) = root_prefix {
            if np == *rp {
                continue;
            }
            let prefix = format!("{rp}/");
            if np.starts_with(&prefix) {
                np = np[prefix.len()..].to_string();
            }
        }
        if !np.is_empty() {
            out.push((idx, np));
        }
    }
    out
}

/// Find the docs/trees/*.txt file that lists code file rel, or None.
pub fn tree_find_file(rel: &str) -> Option<String> {
    let target = rel.replace('\\', "/");
    let target = target.trim_start_matches('/');
    tree_txt_glob().into_iter().find(|t| tree_node_paths(&text_lines(t)).iter().any(|(_, p)| p == target)).map(|t| t.replace('\\', "/"))
}

// Comment (decision): keep tree_find_file() exact-match for @TREE /file probes; @TREE sync picks an exact match across all trees first, else the split tree owning the deepest matching parent folder.
/// Pick the docs/trees/*.txt file for `@TREE sync`: exact file match first, then longest multi-segment suffix match for subfolder-rooted split trees, then the tree listing the deepest matching parent folder, else None.
pub fn tree_find_sync_target_in(rel: &str, trees: &[(String, Vec<String>)], is_dir: impl Fn(&str) -> bool) -> Option<String> {
    let target = rel.replace('\\', "/");
    let target = target.trim_start_matches('/');
    let target = target.strip_prefix("./").unwrap_or(target);
    let mut best_file_suffix: Option<(usize, String)> = None;
    let mut best_dir: Option<(usize, bool, String)> = None;
    let norm = |p: &str| {
        let s = p.replace('\\', "/");
        let s = s.trim_start_matches('/');
        s.strip_prefix("./").unwrap_or(s).to_string()
    };
    for (name, lines) in trees {
        let raw_paths = tree_node_paths(lines);
        let stripped = strip_root_prefix_paths(lines, raw_paths.clone(), &is_dir);
        // Comment (workaround): PM-533 (2026-12-25): split trees rooted at a subfolder (e.g. /go_backend under apis/go_backend) have their root stripped when is_dir("go_backend") is false; check both raw and stripped paths so suffix matching still finds the right split tree instead of falling back to an alphabetically earlier tree with a shallow /apis stub
        let all_paths: Vec<String> = stripped
            .into_iter()
            .map(|(_, p)| p)
            .chain(raw_paths.into_iter().map(|(_, p)| norm(&p)))
            .filter(|p| !p.is_empty())
            .collect();
        if all_paths.iter().any(|p| p == target) {
            return Some(name.replace('\\', "/"));
        }
        for p in &all_paths {
            if p.contains('/') && target.ends_with(&format!("/{p}")) {
                let segs = p.split('/').count();
                if best_file_suffix.as_ref().map_or(true, |(bs, _)| segs > *bs) {
                    best_file_suffix = Some((segs, name.replace('\\', "/")));
                }
            }
        }
        let mut dir = target.rsplit_once('/').map_or("", |(d, _)| d);
        while !dir.is_empty() {
            if all_paths.iter().any(|p| p == dir) {
                let depth = dir.split('/').count();
                if best_dir.as_ref().map_or(true, |(bd, ex, _)| depth > *bd || (depth == *bd && !*ex)) {
                    best_dir = Some((depth, true, name.replace('\\', "/")));
                }
                break;
            }
            for p in &all_paths {
                if p.contains('/') && dir.ends_with(&format!("/{p}")) {
                    let segs = p.split('/').count();
                    if best_dir.as_ref().map_or(true, |(bd, _, _)| segs > *bd) {
                        best_dir = Some((segs, false, name.replace('\\', "/")));
                    }
                }
            }
            dir = dir.rsplit_once('/').map_or("", |(d, _)| d);
        }
    }
    best_file_suffix.map(|(_, name)| name).or_else(|| best_dir.map(|(_, _, name)| name))
}

/// Find the docs/trees/*.txt file for `@TREE sync` on disk (exact file match, then deepest matching parent folder).
pub fn tree_find_sync_target(rel: &str) -> Option<String> {
    let trees: Vec<(String, Vec<String>)> = tree_txt_glob().into_iter().map(|t| (t.clone(), text_lines(&t))).collect();
    tree_find_sync_target_in(rel, &trees, |d| std::path::Path::new(d).is_dir())
}

/// Build a nested tree skeleton from a code file's definitions and layered # Stage / # Step comments, ready to paste into docs/trees/*.txt.
pub fn tree_branch_skeleton(rel: &str, lines: &[String], scope: &str) -> Vec<String> {
    let root = match _code_struct_tree(rel, lines, scope) {
        Ok(r) => r,
        Err(e) => return vec![format!("--- [SCOPE NOT RESOLVED: {}] ---", e)],
    };
    let mut out = vec![root.label.clone()];
    fn emit(children: &[CodeNode], prefix: &str, out: &mut Vec<String>) {
        for (idx, ch) in children.iter().enumerate() {
            let branch = if idx == children.len() - 1 { T_END } else { T_MID };
            out.push(format!("{}{}{} (L{}-L{})", prefix, branch, ch.label, ch.start + 1, (ch.start + 1).max(ch.end)));
            emit(&ch.children, &format!("{}    ", prefix), out);
        }
    }
    emit(&root.children, "", &mut out);
    out
}

/// Print a tree node and its descendants down to a relative depth; deeper levels collapse to a count. With '| skip' or '| only <verdict words>' a node is left out when its covering verdict filters it and no node shown below it is kept.
pub fn probe_tree(lines: &[String], target: &str, depth: usize, vf: Option<&Vf>) {
    let (nodes, first, stop, limit, path) = if matches!(target.trim().to_uppercase().as_str(), "" | "TOP") {
        let nodes = tree_nodes(lines);
        let n = nodes.len();
        (nodes, 0, n, depth, "TOP".to_string())
    } else {
        let (_, _, note, pos) = resolve_tree_scope(lines, target);
        if let Some(n) = note.filter(|n| !n.is_empty()) {
            print(&format!("--- [NODE NOT RESOLVED: {}] ---", n));
            return;
        }
        let (nodes, first, stop) = pos.expect("resolve_tree_scope gives the nodes when it resolves");
        let limit = nodes[first].1 + depth;
        let path = tree_path(&nodes, first);
        (nodes, first, stop, limit, path)
    };
    let paths: HashMap<usize, String> = tree_node_paths(lines).into_iter().collect();
    let verdicts = load_json(&verdicts_path(), json!({"verdicts": {}})).get("verdicts").cloned().unwrap_or(Value::Null);
    let (mut entries, mut stack): (Vec<(usize, String, Option<String>)>, Vec<(usize, Option<String>)>) = (Vec::new(), Vec::new());
    for j in first..stop {
        let (i, d, _) = &nodes[j];
        while stack.last().map_or(false, |s| s.0 >= *d) {
            stack.pop();
        }
        let npath = paths.get(i).cloned().or_else(|| stack.last().and_then(|s| s.1.clone()));
        stack.push((*d, npath.clone()));
        if *d > limit {
            continue;
        }
        let mut e = j + 1;
        while e < stop && nodes[e].1 > *d {
            e += 1;
        }
        let hidden = if *d == limit { e - j - 1 } else { 0 };
        let text = format!("{}{}{}", lines[*i], if hidden > 0 { format!("  <<+{} hidden>>", hidden) } else { String::new() }, tree_verdict_mark(&verdicts, paths.get(i).map(String::as_str)));
        entries.push((*d, text, npath));
    }
    let mut rows: Vec<String> = entries.iter().map(|e| e.1.clone()).collect();
    let mut cut: HashMap<(String, String), usize> = HashMap::new();
    if let Some(vf) = vf {
        let govern = verdict_governor();
        let flags: Vec<(bool, Option<(String, String, bool)>)> = entries.iter().map(|(_, _, np)| {
            let g = np.as_ref().and_then(|p| govern.govern(p, None));
            (verdict_passes(vf, &g), g)
        }).collect();
        rows.clear();
        for (k, (d, text, _)) in entries.iter().enumerate() {
            let (mut ok, mut e) = (flags[k].0, k + 1);
            while !ok && e < entries.len() && entries[e].0 > *d {
                ok = flags[e].0;
                e += 1;
            }
            if ok {
                rows.push(text.clone());
            } else {
                let key = flags[k].1.as_ref().map_or((String::new(), String::new()), |g| (g.0.clone(), g.1.clone()));
                *cut.entry(key).or_insert(0) += 1;
            }
        }
    }
    print(&format!("--- [Tree: {} | depth {}{} | {} of {} nodes shown | <<+N hidden>> and <<verdict: ...>> are added by the harness and are not on disk] ---", path, depth, vf_label(vf), rows.len(), stop - first));
    print(&rows.join("\n"));
    if let Some(vf) = vf {
        print_verdict_hidden(vf, &cut, "node(s)");
    }
    if rows.len() < stop - first {
        print("  -> expand one node with: @PROBE /<this file> | Tree | <node path> | <depth>");
    }
}

static TREE_FILE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\w.\-]+\.[A-Za-z0-9]+$").unwrap());
static TREE_BARE_FILE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:[A-Z][A-Za-z]*file|LICENSE|README|CODEOWNERS|\.[\w.\-]+)$").unwrap());

/// True when a tree node names a file: a name with an extension, a well-known extensionless file (Dockerfile, Makefile, .gitignore...), or any existing file.
pub fn tree_file_name(p: &str, here: &str) -> bool {
    TREE_FILE_RE.is_match(p) || TREE_BARE_FILE_RE.is_match(p) || os_path_isfile(format!("{}/{}", here, p).trim_start_matches('/'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    const PY: &str = r#"
d = json.load(sys.stdin)
cj = lambda n: [n["label"], n["key"], n["start"], n["end"], [cj(c) for c in n["children"]]]
code, vue = d["code"], d["vue"]
root, err = h._code_struct_tree("x.py", code)
fl = h.style_flags("a.vue", vue)
print(json.dumps({
    "keys": [h._tree_norm_key(k) for k in d["keys"]], "struct": cj(root), "skel": h.tree_branch_skeleton("x.py", code),
    "flags": fl, "toc": [h.toc_scope_name(l, s) for l, s in zip(vue, fl)], "files": [h.tree_file_name(p, "") for p in d["files"]],
    "paths": sorted([i, p] for i, p in h.tree_node_paths(d["tree"]).items()),
    "legend": [list(h.legend_words(c).items()) for c in d["camps"]], "about": [h.campaign_about(c) for c in d["camps"]],
    "around": [list(h.scope_around("x.py", code, a, b) or []) for a, b in d["around"]]}))
"#;

    fn cj(n: &CodeNode) -> Value {
        json!([n.label, n.key, n.start, n.end, n.children.iter().map(cj).collect::<Vec<_>>()])
    }

    #[test]
    fn tree_helpers_match_python() {
        let code: Vec<String> = "# Stage: setup\nimport os\n\nclass A:\n    def f(self):\n        return 1\n\n    def g(self):\n        pass\n\ndef top():\n    # Stage: inner\n    x = 1\n    return x\n".split('\n').map(String::from).collect();
        let vue: Vec<String> = ["<template>", "<div>", "</template>", "<style>", ".a {", "  color: red;", "}", "@media x {", "</style>", "<script>", "const DATA = {", "export default {", "</script>"].iter().map(|s| s.to_string()).collect();
        // Comment (constraint): other tests change the working folder, which project_name() follows; a root that is never the project name keeps both sides on the same paths
        let proj = "zzroot";
        let tree: Vec<String> = vec![format!("/{}", proj), format!("{}/src", T_MID), format!("    {}main.rs (entry)", T_MID), format!("    {}/sub", T_END), format!("        {}a.py & b.py", T_END), format!("{}README", T_END)];
        let d = json!({
            "code": code, "vue": vue, "tree": tree,
            "keys": ["# Stage: setup (L1-L5)", "#** == Big  Step ", "-> Foo (x)", "()  bar(1)", "plain", ""],
            "files": ["main.rs", "Dockerfile", "README", ".gitignore", "folder", "x.tar.gz", "no ext"],
            "camps": [{"legend": {"a | ported": "x", "partial": "y"}}, {"about": "desc", "legend": {"w": "m"}}, {}],
            "around": [[5, 5], [12, 12], [0, 0], [4, 8]]
        });
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let pycode = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\n{}", root, PY);
        // Comment (constraint): the child would start in the process's working folder, which a suite port may have just deleted, and harness.py's project_name() then fails on getcwd
        let Ok(mut child) = Command::new("python3").arg("-c").arg(&pycode).current_dir(root).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else { return };
        child.stdin.take().unwrap().write_all(d.to_string().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let s = |k: &str| d[k].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect::<Vec<_>>();
        let fl = style_flags("a.vue", &vue);
        let got = json!({
            "keys": s("keys").iter().map(|k| _tree_norm_key(k)).collect::<Vec<_>>(),
            "struct": cj(&_code_struct_tree("x.py", &code, "").unwrap()),
            "skel": tree_branch_skeleton("x.py", &code, ""),
            "flags": fl,
            "toc": vue.iter().zip(&fl).map(|(l, f)| toc_scope_name(l, *f)).collect::<Vec<_>>(),
            "files": s("files").iter().map(|p| tree_file_name(p, "")).collect::<Vec<_>>(),
            "paths": tree_node_paths(&tree).into_iter().map(|(i, p)| json!([i, p])).collect::<Vec<_>>(),
            "legend": d["camps"].as_array().unwrap().iter().map(|c| legend_words(c).into_iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "about": d["camps"].as_array().unwrap().iter().map(campaign_about).collect::<Vec<_>>(),
            "around": d["around"].as_array().unwrap().iter().map(|p| {
                let (a, b) = (p[0].as_u64().unwrap() as usize, p[1].as_u64().unwrap() as usize);
                scope_around("x.py", &code, a, b, 0, code.len()).map_or(json!([]), |(n, s, e)| json!([n, s, e]))
            }).collect::<Vec<_>>()
        });
        for k in want.as_object().unwrap().keys() {
            assert_eq!(got[k], want[k], "field {}", k);
        }
    }

    #[test]
    fn tree_find_sync_target_prefers_exact_then_deepest_folder() {
        let trees = vec![
            (
                "docs/trees/tree_master.txt".to_string(),
                vec![
                    "/fake_root_no_dir".to_string(),
                    format!("    {T_MID}/workers"),
                    format!("        {T_END}runner.py (Main runner)"),
                ],
            ),
            (
                "docs/trees/tree_etl.txt".to_string(),
                vec![
                    "/fake_root_no_dir".to_string(),
                    format!("    {T_MID}/workers"),
                    format!("        {T_MID}/etl"),
                    format!("            {T_END}export_cli.py (CLI)"),
                ],
            ),
        ];
        assert_eq!(
            tree_find_sync_target_in("workers/runner.py", &trees, |_| false).as_deref(),
            Some("docs/trees/tree_master.txt")
        );
        assert_eq!(
            tree_find_sync_target_in("workers/etl/export_cli.py", &trees, |_| false).as_deref(),
            Some("docs/trees/tree_etl.txt")
        );
        assert_eq!(
            tree_find_sync_target_in(r"workers\etl\new_test.py", &trees, |_| false).as_deref(),
            Some("docs/trees/tree_etl.txt")
        );
        assert_eq!(
            tree_find_sync_target_in("workers/other.py", &trees, |_| false).as_deref(),
            Some("docs/trees/tree_master.txt")
        );
        assert_eq!(
            tree_find_sync_target_in("untracked/new.py", &trees, |_| false),
            None
        );
        // PM-533 regression: subfolder-rooted split tree (/go_backend) must beat an alphabetically earlier tree that only has a shallow /apis folder
        let split_trees = vec![
            (
                "docs/trees/tree_analytic_core_cache.txt".to_string(),
                vec![
                    "/halagames-tools".to_string(),
                    format!("    {T_MID}/apis"),
                    format!("        {T_END}other.py (Other)"),
                ],
            ),
            (
                "docs/trees/tree_go_backend.txt".to_string(),
                vec![
                    "/go_backend".to_string(),
                    format!("    {T_MID}/internal"),
                    format!("        {T_MID}/api"),
                    format!("            {T_END}layered_rules_patch_handlers.go (Handlers)"),
                ],
            ),
        ];
        assert_eq!(
            tree_find_sync_target_in("apis/go_backend/internal/api/layered_rules_patch_handlers.go", &split_trees, |d| d == "apis").as_deref(),
            Some("docs/trees/tree_go_backend.txt")
        );
        assert_eq!(
            tree_find_sync_target_in("apis/go_backend/internal/api/brand_new.go", &split_trees, |d| d == "apis").as_deref(),
            Some("docs/trees/tree_go_backend.txt")
        );
    }
}
