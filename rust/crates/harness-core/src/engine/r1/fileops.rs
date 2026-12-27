// /llm_harness/rust/crates/harness-core/src/engine/r1/fileops.rs
//! harness.py L1338-1711 (Stage: Executing file operations, first part): the next-step texts, the tree reminders printed
//! after a change, and the scorecard's reports on removed definitions and comments and on a file sent again whole.

use super::checks::PreImage;
use super::consts::*;
use super::difflib::get_opcodes;
use super::header::{is_tree_file, project_name};
use super::io::{decode_bytes, load_json, read_bytes, read_text, save_json};
use super::payload::truthy;
use super::pyos::{os_path_basename, os_path_dirname, os_path_isfile, os_path_splitext};
use super::scope::{def_info, indent_of, norm_ws, tree_key, tree_nodes, tree_path, tree_split, ANCHOR_RE};
use super::stubs::{outside_paths, print, session_write_limit, sessions_path, tree_file_name, tree_node_paths, CURRENT_SESSION};
use crate::engine::common::fnmatch;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::MAIN_SEPARATOR_STR;
use std::sync::LazyLock;

fn rx(s: &str) -> Regex {
    Regex::new(s).unwrap()
}

pub static NEXT_STEPS: LazyLock<Vec<(&'static str, String)>> = LazyLock::new(|| {
    vec![
        ("MISMATCH", "rebuild ONLY that hunk from the on-disk excerpt printed below (never from memory) and resend it under the next script number; when OLD is one long line (a tree node description, a rule line) or starts or ends inside a line, send @TEXT_REPLACE /<path> with a short unique piece of it instead.".to_string()),
        ("AMBIGUOUS", "resend ONLY that hunk with 2-3 more distinguishing context lines or a narrower scope.".to_string()),
        ("MALFORMED", format!("a marker line is missing (if the fence was cut short, write {} for three backticks); resend that hunk and every hunk after it, or, when nothing in this script was applied, send @REDO <this script's number> (with @WORKSPACE <path> on line 2) and --- [OLD TEXT] --- / +++ [NEW TEXT] +++ / === [END TEXT] === corrections (or @DROP @FILE /<path>) instead of resending it whole.", SENT_BT3)),
        ("ROLLED BACK", "the file was restored to its pre-script state; resend every hunk for that file, corrected.".to_string()),
        ("REFUSED", "each refusal above names its reason (a path not written from the workspace root, a missing @SCOPE claim, another chat's scope, a wrong count, a brake): fix that and resend only those operations, or, when nothing in this script was applied, send @REDO <this script's number> (with @WORKSPACE <path> on line 2) and --- [OLD TEXT] --- / +++ [NEW TEXT] +++ / === [END TEXT] === corrections (or @DROP @FILE /<path> / @DROP @RUN <prefix>) instead of resending it whole.".to_string()),
    ]
});

fn head(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

fn lines_of(text: &str) -> Vec<String> {
    text.split('\n').map(String::from).collect()
}

fn or_empty(v: Value) -> Value {
    if truthy(&v) { v } else { json!({}) }
}

fn strs(info: &Value, key: &str) -> Vec<String> {
    info.get(key).and_then(Value::as_array).map_or(Vec::new(), |a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
}

fn word_in(name: &str, text: &str) -> bool {
    Regex::new(&format!(r"\b{}\b", regex::escape(name))).map_or(false, |r| r.is_match(text))
}

/// The last dotted part of a symbol, before any '(' : what a tree line names it by.
fn sym_name(s: &str) -> String {
    s.rsplit('.').next().unwrap_or("").split('(').next().unwrap_or("").trim().to_string()
}

/// sorted(glob.glob(os.path.join("docs", "trees", "*.txt"))): names starting with '.' are not matched, as in glob.
pub fn tree_txt_files() -> Vec<String> {
    let dir = format!("docs{}trees", MAIN_SEPARATOR_STR);
    let mut out: Vec<String> = std::fs::read_dir(&dir)
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.') && fnmatch(n, "*.txt")).map(|n| format!("{}{}{}", dir, MAIN_SEPARATOR_STR, n)).collect())
        .unwrap_or_default();
    out.sort();
    out
}

fn norm_rel(p: &str) -> String {
    let s = p.replace('\\', "/");
    let s = s.trim_start_matches('/');
    s.strip_prefix("./").unwrap_or(s).to_string()
}

fn strip_root_prefix(lines: &[String], paths: Vec<(usize, String)>, is_dir: impl Fn(&str) -> bool) -> HashSet<String> {
    super::tree::strip_root_prefix_paths(lines, paths, is_dir).into_iter().map(|(_, p)| p).collect()
}

fn tree_listed_paths() -> HashSet<String> {
    let mut out = HashSet::new();
    for t in tree_txt_files() {
        let lines = lines_of(&read_text(&t).unwrap_or_default());
        let paths = tree_node_paths(&lines);
        out.extend(strip_root_prefix(&lines, paths, |d| std::path::Path::new(d).is_dir()));
    }
    out
}

/// Names of the classes, functions and # Stage anchors in a file: the things the architecture tree mirrors.
pub fn structure_sig(text: &str) -> BTreeSet<String> {
    let mut sig = BTreeSet::new();
    for ln in text.split('\n') {
        if let Some((name, _)) = def_info(ln) {
            sig.insert(name);
        } else if ANCHOR_RE.is_match(ln) {
            sig.insert(norm_ws(ln.trim()));
        }
    }
    sig
}

/// A tree line with its box glyphs spelled the ASCII way a payload writes them, so it can be copied into a hunk's OLD as it is.
pub fn tree_ascii(line: &str) -> String {
    line.trim_end().replace(T_MID, "|-- ").replace(T_END, "\\-- ")
}

/// Where a file sits in the tree files, ready for a hunk: for a new file the parent node path and the sibling line it goes after; for a listed file its own node path. Empty when no tree file lists its folder.
pub fn tree_place_hint(rel: &str, new: bool) -> String {
    // Comment (decision): chats probed the tree two or three times per new file to find the scope and the exact line to anchor on, then wrote the box glyphs wrong; the reminder now hands both over, in the ASCII form a payload uses
    let folder = os_path_dirname(rel).replace('\\', "/");
    let name = os_path_basename(rel).to_lowercase();
    for t in tree_txt_files() {
        let lines = lines_of(&read_text(&t).unwrap_or_default());
        let nodes = tree_nodes(&lines);
        let at: HashMap<usize, usize> = nodes.iter().enumerate().map(|(k, n)| (n.0, k)).collect();
        let paths = tree_node_paths(&lines);
        let tf = format!("/{}", t.replace('\\', "/"));
        if !new {
            if let Some(k) = paths.iter().find(|(i, p)| p == rel && at.contains_key(i)).map(|(i, _)| at[i]) {
                return format!("\n     tree: {} node '{}'", tf, tree_path(&nodes, k));
            }
            continue;
        }
        for (i, p) in &paths {
            if *p != folder || !at.contains_key(i) {
                continue;
            }
            let (k, d) = (at[i], nodes[at[i]].1);
            let mut kids = Vec::new();
            for j in k + 1..nodes.len() {
                if nodes[j].1 <= d {
                    break;
                }
                if nodes[j].1 == d + 1 {
                    kids.push(j);
                }
            }
            let mut files: Vec<usize> = kids.iter().copied().filter(|&j| paths.iter().any(|(pi, _)| *pi == nodes[j].0)).collect();
            if files.is_empty() {
                files = kids;
            }
            let before: Vec<usize> = files.iter().copied().filter(|&j| tree_key(&nodes[j].2).to_lowercase() < name).collect();
            let anchor = before.last().copied().or(files.first().copied());
            let where_ = match anchor {
                Some(_) if !before.is_empty() => "after",
                Some(_) => "before",
                None => "as the first child",
            };
            let mut hint = format!("\n     tree: {}, @HUNK {} | ..., {}:", tf, tree_path(&nodes, k), where_);
            if let Some(a) = anchor {
                hint += &format!("\n       {}", tree_ascii(&lines[nodes[a].0]));
            }
            return hint;
        }
    }
    String::new()
}

/// Return [(line_idx, label, why)] for canonical tree-format violations (wrong root, leading-/ file paths, '&'-combined files).
pub fn _tree_format_issues(lines: &[String]) -> Vec<(usize, String, String)> {
    let nodes = tree_nodes(lines);
    let proj = format!("/{}", project_name());
    let mut issues: Vec<(usize, String, String)> = Vec::new();
    let mut folders: Vec<(usize, String)> = Vec::new();
    for (i, d, label) in &nodes {
        let (i, d) = (*i, *d);
        while folders.last().map_or(false, |f| f.0 >= d) {
            folders.pop();
        }
        let key = tree_key(label);
        if key.starts_with('/') {
            if d == 0 && key != proj {
                issues.push((i, label.clone(), format!("root node should be {} (not a file or subpath)", proj)));
            }
            if key.contains(" & ") && key.split(" & ").any(|p| tree_file_name(p.trim().rsplit('/').next().unwrap_or(""), "")) {
                issues.push((i, label.clone(), "split '&'-combined files into separate bare-filename nodes under their /folder node".into()));
                continue;
            }
            let path = if key == proj || key.starts_with(&format!("{}/", proj)) { key[proj.len()..].to_string() } else { key.clone() };
            let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
            if d > 0 && !segs.is_empty() && tree_file_name(segs[segs.len() - 1], &segs[..segs.len() - 1].join("/")) && !std::path::Path::new(&segs.join("/")).is_dir() {
                issues.push((i, label.clone(), "file node should be a bare filename under its /folder node, not a leading-/ path".into()));
                continue;
            }
            let base = if segs.len() != 1 || folders.is_empty() { segs.join("/") } else { format!("{}/{}", folders.last().unwrap().1, segs[0]) };
            folders.push((d, base.trim_matches('/').to_string()));
            continue;
        }
        let here = folders.last().map_or(String::new(), |f| f.1.clone());
        if key.contains(" & ") && key.split(" & ").any(|p| tree_file_name(p.trim().trim_start_matches('/').rsplit('/').next().unwrap_or(""), &here)) {
            issues.push((i, label.clone(), "split '&'-combined files into separate nodes (or ' / ' pair)".into()));
        }
    }
    issues
}

/// True when session's role limits allow editing docs/trees/tree_master.txt.
pub fn _tree_can_touch(session: Option<&str>) -> bool {
    let Some(s) = session.filter(|s| !s.is_empty()) else { return true };
    let reg = or_empty(load_json(&sessions_path(), json!({})));
    let rec = reg.get(s).filter(|r| truthy(r)).cloned().unwrap_or(json!({}));
    match session_write_limit(&rec, Some(&reg), Some(s)) {
        None => true,
        Some(allowed) => outside_paths(&[TREE_MASTER.to_string()], Some(&allowed)).is_empty(),
    }
}

// Comment (decision): scope symbol and anchor checks to rel's own tree branch(es) and exclude parenthesized descriptions on def heads so prose words or sibling files never create phantom pending entries (e.g. -Reset, -Loop).
fn file_branch_parts(rel: &str, trees: &[Vec<String>], is_dir: impl Fn(&str) -> bool) -> (Vec<String>, Vec<String>) {
    let target = norm_rel(rel);
    let mut anchors = Vec::new();
    let mut heads = Vec::new();
    for lines in trees {
        let paths = super::tree::strip_root_prefix_paths(lines, tree_node_paths(lines), &is_dir);
        for (file_idx, p) in paths {
            if p != target {
                continue;
            }
            let file_ind = indent_of(&lines[file_idx]);
            // Comment (decision): 2026-12-23 (PM-129, harness.py parity): a file node's own description ('m.py (Module with helper_one ...)', 'u.py (Uses # Stage: Tracked Stage)') describes its names and stages too, so a name it already mentions gives no reminder and a stage it names makes the file's stages tracked
            let (_, own) = tree_split(&lines[file_idx]);
            if let Some((_, desc)) = own.split_once(" (") {
                anchors.push(desc.to_string());
                heads.push(desc.to_string());
            }
            for ln in &lines[file_idx + 1..] {
                if ln.trim().is_empty() {
                    continue;
                }
                if indent_of(ln) <= file_ind {
                    break;
                }
                let (_, label) = tree_split(ln);
                if label.is_empty() {
                    continue;
                }
                let head = label.split(" (").next().unwrap_or("").trim().to_string();
                if label.trim_start().starts_with('#') || ANCHOR_RE.is_match(&label) {
                    anchors.push(STAGE_PREFIX.replace(&label, "").split(" (").next().unwrap_or("").trim().to_string());
                } else if !head.is_empty() {
                    heads.push(head);
                }
            }
        }
    }
    (anchors, heads)
}

#[cfg(test)]
mod stage_rename_tests {
    use super::*;

    // Comment (decision): PM-201 (2026-12-23): a renamed '# Stage' in a file whose stages its tree node lists must give a reminder with both names, as harness.py does; this pins the branch lookup and the check for each name on the real code
    #[test]
    fn a_renamed_stage_the_tree_tracks_is_reported_both_ways() {
        let tree = "# /llm_harness/docs/trees/tree_master.txt\n/llm_harness (fixture)\n\u{2514}\u{2500}\u{2500} a.py (Module)\n    \u{251c}\u{2500}\u{2500} # Stage: Alpha (L2-L2)\n    \u{2514}\u{2500}\u{2500} run() (runs)\n";
        let trees = vec![lines_of(tree)];
        let before = structure_sig("# /llm_harness/a.py\n# Stage: Alpha\ndef run():\n    pass\n");
        let after = structure_sig("# /llm_harness/a.py\n# Stage: Beta\ndef run():\n    pass\n");
        let branch = file_branch_parts("a.py", &trees, |_| false);
        assert!(before.contains("# Stage: Alpha") && after.contains("# Stage: Beta"), "{before:?} {after:?}");
        assert!(branch_documented("# Stage: Alpha", &branch), "the old stage is the tree's: {branch:?}");
        assert!(!branch_documented("# Stage: Beta", &branch), "the new one is not yet");
        assert!(branch_documented("run", &branch));
    }
}

fn branch_documented(sym: &str, branch: &(Vec<String>, Vec<String>)) -> bool {
    let (anchors, heads) = branch;
    if ANCHOR_RE.is_match(sym) {
        let stripped = STAGE_PREFIX.replace(sym, "");
        let name = stripped.split(" (").next().unwrap_or("").trim();
        return !name.is_empty() && anchors.iter().any(|a| !a.is_empty() && a.contains(name));
    }
    let name = sym_name(sym);
    !name.is_empty() && heads.iter().any(|h| word_in(&name, h))
}

// Comment (decision): added/removed items check exact normalized tree node paths from tree_node_paths() instead of bare basename regex matching, so unrelated same-named files or prose mentions never falsely clear or retain a pending entry.
fn prune_tree_pending_with(
    pending: &Map<String, Value>,
    branch_for: impl Fn(&str) -> (Vec<String>, Vec<String>),
    listed_paths: &HashSet<String>,
    exists: impl Fn(&str) -> bool,
) -> Map<String, Value> {
    let mut kept = Map::new();
    if pending.is_empty() {
        return kept;
    }
    for (rel, info) in pending {
        match info.get("kind").and_then(Value::as_str).unwrap_or("") {
            "format" => {
                if exists(rel) {
                    let iss = _tree_format_issues(&lines_of(&read_text(rel).unwrap_or_default()));
                    if !iss.is_empty() {
                        kept.insert(rel.clone(), json!({"kind": "format", "count": iss.len()}));
                    }
                }
            }
            "added" => {
                if exists(rel) && !listed_paths.contains(&norm_rel(rel)) {
                    kept.insert(rel.clone(), info.clone());
                }
            }
            "removed" => {
                if !exists(rel) && listed_paths.contains(&norm_rel(rel)) {
                    kept.insert(rel.clone(), info.clone());
                }
            }
            "symbols" => {
                if !exists(rel) {
                    continue;
                }
                let branch = branch_for(rel);
                let added: Vec<String> = strs(info, "added").into_iter().filter(|s| !branch_documented(s, &branch)).collect();
                let gone: Vec<String> = strs(info, "gone").into_iter().filter(|s| branch_documented(s, &branch)).collect();
                if !added.is_empty() || !gone.is_empty() {
                    kept.insert(rel.clone(), json!({"kind": "symbols", "added": added, "gone": gone}));
                }
            }
            _ => {}
        }
    }
    kept
}

/// Re-verify pending tree items against current on-disk docs/trees/*.txt and drop any already resolved.
pub fn _prune_session_tree_pending(pending: &Map<String, Value>) -> Map<String, Value> {
    if pending.is_empty() {
        return Map::new();
    }
    let needs_paths = pending.values().any(|info| matches!(info.get("kind").and_then(Value::as_str), Some("added" | "removed")));
    let needs_trees = pending.values().any(|info| info.get("kind").and_then(Value::as_str) == Some("symbols"));
    let trees: Vec<Vec<String>> = if needs_trees {
        tree_txt_files().iter().map(|t| lines_of(&read_text(t).unwrap_or_default())).collect()
    } else {
        Vec::new()
    };
    let listed_paths = if needs_paths { tree_listed_paths() } else { HashSet::new() };
    prune_tree_pending_with(pending, |r| file_branch_parts(r, &trees, |d| std::path::Path::new(d).is_dir()), &listed_paths, |r| os_path_isfile(r))
}

fn format_tree_pending_line(kept: &Map<String, Value>, has_scope: bool) -> String {
    if kept.is_empty() {
        return String::new();
    }
    let (mut parts, mut sync_cmds): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    // Comment (invariant): harness-core enables serde_json preserve_order (IndexMap), so sort keys explicitly to match harness.py's sorted(kept.items()).
    let mut entries: Vec<(&String, &Value)> = kept.iter().collect();
    entries.sort_by(|(a, _), (b, _)| a.cmp(b));
    for (rel, info) in entries {
        match info.get("kind").and_then(Value::as_str).unwrap_or("") {
            "format" => parts.push(format!("/{} ({} format issue(s))", rel, info.get("count").and_then(Value::as_i64).filter(|c| *c != 0).unwrap_or(1))),
            "added" => {
                parts.push(format!("/{} (file added)", rel));
                sync_cmds.push(format!("@TREE sync /{}", rel));
            }
            "removed" => parts.push(format!("/{} (file removed)", rel)),
            "symbols" => {
                let mut syms: Vec<String> = strs(info, "added").iter().take(4).map(|x| format!("+{}", x)).collect();
                syms.extend(strs(info, "gone").iter().take(4).map(|x| format!("-{}", x)));
                parts.push(format!("/{} ({})", rel, syms.join(", ")));
                sync_cmds.push(format!("@TREE sync /{}", rel));
            }
            _ => {}
        }
    }
    let hint = if sync_cmds.is_empty() { "update /docs/trees/ or run '@TREE check /docs/trees/<tree>.txt'".to_string() } else { format!("run '{}'", sync_cmds[..sync_cmds.len().min(3)].join("; ")) };
    // Comment (decision): only say "before @SCOPE_END" when this session actually holds a write scope, so unscoped reminders do not tell chats to end a scope they do not hold.
    let when = if has_scope { " before @SCOPE_END" } else { "" };
    format!("=== TREE SYNC PENDING (this session): {} -> {}{} ===", parts[..parts.len().min(6)].join(" | "), hint, when)
}

/// Auto-report any unsynced code/tree items belonging to this session so the AI does not need the user to ask.
pub fn session_tree_pending_line(session: Option<&str>) -> String {
    let Some(s) = session.filter(|s| !s.is_empty()) else { return String::new() };
    if !os_path_isfile(TREE_MASTER) || !_tree_can_touch(Some(s)) {
        return String::new();
    }
    let mut reg = or_empty(load_json(&sessions_path(), json!({})));
    let orig = match reg.get(s) {
        Some(rec) if truthy(rec) && rec.get("tree_pending").map_or(false, truthy) => rec["tree_pending"].as_object().cloned().unwrap_or_default(),
        _ => return String::new(),
    };
    let kept = _prune_session_tree_pending(&orig);
    if kept != orig {
        if let Some(rec) = reg.get_mut(s).and_then(Value::as_object_mut) {
            if kept.is_empty() {
                rec.remove("tree_pending");
            } else {
                rec.insert("tree_pending".into(), Value::Object(kept.clone()));
            }
        }
        save_json(&sessions_path(), &reg);
    }
    let has_scope = reg
        .get(s)
        .and_then(|rec| rec.get("scope"))
        .and_then(|sc| sc.get("paths"))
        .and_then(Value::as_array)
        .map_or(false, |a| !a.is_empty());
    format_tree_pending_line(&kept, has_scope)
}

static STAGE_PREFIX: LazyLock<Regex> = LazyLock::new(|| rx(r"(?i)^\W*#?\s*(?:Stage|Step)\b\s*:?\s*"));

/// Auto-check edited tree files for format errors, and record/remind when code changes need tree sync.
pub fn tree_sync_reminder(changed: &[String], pre: &HashMap<String, PreImage>) {
    // Comment (decision): owner 2026-12-16: catch broken tree formats immediately on edit and auto-report session tree drift in the footer so the user never has to ask about trees
    let mut fmt_warns: Vec<(String, Vec<(usize, String, String)>)> = Vec::new();
    for rel in changed {
        if is_tree_file(rel) && os_path_isfile(rel) {
            let iss = _tree_format_issues(&lines_of(&read_text(rel).unwrap_or_default()));
            if !iss.is_empty() {
                fmt_warns.push((rel.clone(), iss));
            }
        }
    }
    if !fmt_warns.is_empty() {
        print("\n=== TREE FORMAT WARNING ===");
        for (rel, iss) in &fmt_warns {
            for (idx, label, why) in iss.iter().take(8) {
                print(&format!("  /{}:L{}: {}\n      -> {}", rel, idx + 1, head(label, 100), why));
            }
        }
        print("  -> fix the tree format (run '@TREE fix /docs/trees/<tree>.txt' to auto-repair consistent format errors, or '@TREE check /docs/trees/<tree>.txt').");
    }
    let cs = CURRENT_SESSION.lock().unwrap().clone().filter(|s| !s.is_empty());
    let any_tree = changed.iter().any(|r| is_tree_file(r));
    if let Some(s) = cs.as_deref() {
        if os_path_isfile(TREE_MASTER) && _tree_can_touch(Some(s)) {
            let mut reg = or_empty(load_json(&sessions_path(), json!({})));
            if let Some(rec) = reg.get_mut(s).filter(|r| !r.is_null()) {
                let mut pend = rec.get("tree_pending").filter(|v| truthy(v)).and_then(Value::as_object).cloned().unwrap_or_default();
                for rel in changed {
                    if is_tree_file(rel) {
                        pend.remove(rel);
                    }
                }
                for (rel, iss) in &fmt_warns {
                    pend.insert(rel.clone(), json!({"kind": "format", "count": iss.len()}));
                }
                if any_tree {
                    pend = _prune_session_tree_pending(&pend);
                }
                if let Some(r) = rec.as_object_mut() {
                    if pend.is_empty() {
                        r.remove("tree_pending");
                    } else {
                        r.insert("tree_pending".into(), Value::Object(pend));
                    }
                }
                save_json(&sessions_path(), &reg);
            }
        }
    }
    if !os_path_isfile(TREE_MASTER) || any_tree {
        return;
    }
    // Comment (decision): owner 2026-12-16: lenses whose write scope excludes docs/trees/tree_master.txt (e.g. qa, ba) cannot claim it, so skip the reminder
    if !_tree_can_touch(cs.as_deref()) {
        return;
    }
    let (mut notes, mut new_pend, mut sync_files): (Vec<String>, Map<String, Value>, Vec<String>) = (Vec::new(), Map::new(), Vec::new());
    let trees: Vec<Vec<String>> = tree_txt_files().iter().map(|t| lines_of(&read_text(t).unwrap_or_default())).collect();
    for rel in changed {
        if rel.starts_with("docs/trees/") {
            continue;
        }
        let before = pre.get(rel).and_then(|p| p.raw.as_ref()).map(|raw| structure_sig(&decode_bytes(raw).0));
        let after = if os_path_isfile(rel) { Some(structure_sig(&read_text(rel).unwrap_or_default())) } else { None };
        match (before, after) {
            (None, _) => {
                notes.push(format!("/{}: file added", rel) + &tree_place_hint(rel, true));
                new_pend.insert(rel.clone(), json!({"kind": "added"}));
            }
            (Some(_), None) => {
                notes.push(format!("/{}: file removed", rel) + &tree_place_hint(rel, false));
                new_pend.insert(rel.clone(), json!({"kind": "removed"}));
            }
            (Some(before), Some(after)) if before != after => {
                let branch = file_branch_parts(rel, &trees, |d| std::path::Path::new(d).is_dir());
                let tracked = before.union(&after).any(|x| ANCHOR_RE.is_match(x) && branch_documented(x, &branch));
                let keep = |x: &&String| tracked || !ANCHOR_RE.is_match(x);
                let added: Vec<String> = after.difference(&before).filter(keep).filter(|x| !branch_documented(x, &branch)).cloned().collect();
                let gone: Vec<String> = before.difference(&after).filter(keep).filter(|x| branch_documented(x, &branch)).cloned().collect();
                if !added.is_empty() || !gone.is_empty() {
                    let mut syms: Vec<String> = added.iter().take(5).map(|x| format!("+{}", x)).collect();
                    syms.extend(gone.iter().take(5).map(|x| format!("-{}", x)));
                    notes.push(format!("/{}: {}", rel, syms.join(", ")) + &tree_place_hint(rel, false));
                    new_pend.insert(rel.clone(), json!({"kind": "symbols", "added": added[..added.len().min(8)], "gone": gone[..gone.len().min(8)]}));
                    sync_files.push(rel.clone());
                }
            }
            _ => {}
        }
    }
    if let (false, Some(s)) = (new_pend.is_empty(), cs.as_deref()) {
        let mut reg = or_empty(load_json(&sessions_path(), json!({})));
        if let Some(rec) = reg.get_mut(s).filter(|r| !r.is_null()) {
            let mut pend = rec.get("tree_pending").filter(|v| truthy(v)).and_then(Value::as_object).cloned().unwrap_or_default();
            pend.extend(new_pend);
            if let Some(r) = rec.as_object_mut() {
                r.insert("tree_pending".into(), Value::Object(pend));
            }
            save_json(&sessions_path(), &reg);
        }
    }
    if !notes.is_empty() {
        print("\n=== TREE SYNC REMINDER ===");
        for n in &notes {
            print(&format!("  {}", n));
        }
        if !sync_files.is_empty() {
            let cmds: Vec<String> = sync_files.iter().take(3).map(|r| format!("@TREE sync /{}", r)).collect();
            print(&format!("  -> sync symbol changes programmatically with: {} (add/remove file nodes with @HUNK using the node path shown).", cmds.join("; ")));
        } else {
            print("  -> no tree file under /docs/trees/ was updated in this script: send the matching tree hunk(s) in the next script, using the node path and line shown (OLD is that whole line, NEW is it plus the new node).");
        }
    }
}

fn sv<'a>(op: &'a Value, key: &str) -> &'a str {
    op.get(key).and_then(Value::as_str).unwrap_or("")
}

/// The [TIP] lines suggest_line_edits prints.
pub fn line_edit_tips(ops: &[Value]) -> Vec<String> {
    let mut out = Vec::new();
    for op in ops {
        if sv(op, "type") != "hunk" || sv(op, "status") != "OK" {
            continue;
        }
        let (old, new): (Vec<&str>, Vec<&str>) = (sv(op, "find").split('\n').collect(), sv(op, "replace").split('\n').collect());
        let (mut edits, mut same) = (0usize, 0usize);
        for (tag, i1, i2, j1, j2) in get_opcodes(&old, &new) {
            if tag == "equal" {
                same += i2 - i1;
            } else {
                edits += (i2 - i1).max(j2 - j1);
            }
        }
        let (file, label) = (sv(op, "file").trim_start_matches('/'), sv(op, "label"));
        if op.get("line_edits").map_or(false, truthy) {
            let touched = old.len() - same;
            if old.len() >= 4 && touched >= 3 && touched * 10 >= old.len() * 6 {
                out.push(format!("  [TIP] /{} | {}: these line edits change {} of {} lines; plain +++ [NEW CODE] +++ is clearer for rewrites", file, label, touched, old.len()));
            }
        } else if old.len() >= 10 && 0 < edits && edits <= 3 && same >= 8 {
            out.push(format!("  [TIP] /{} | {}: this hunk resent {} unchanged lines to change {}; +++ [LINE EDITS] +++ would need {} line(s)", file, label, same, edits, edits));
        }
    }
    out
}

/// Tips, never refusals: a hunk that resent a long, mostly unchanged block could have used +++ [LINE EDITS] +++; line edits that rewrite most of their block read better as +++ [NEW CODE] +++.
pub fn suggest_line_edits(ops: &[Value]) {
    for l in line_edit_tips(ops) {
        print(&l);
    }
}

pub static COMMENT_LINE_RE: LazyLock<Regex> = LazyLock::new(|| rx(r"^\s*(#|//|/\*+|<!--|--)\s*Comment\b"));
static COMMENT_HEAD: LazyLock<Regex> = LazyLock::new(|| rx(r"^\s*(#|//|/\*+|<!--|--)\s*Comment\b(\s*\([^)]*\))?\s*:?"));
static COMMENT_WORD: LazyLock<Regex> = LazyLock::new(|| rx(r"[A-Za-z0-9][A-Za-z0-9_.\-]*"));

/// The words of a Comment line without its marker and type, lower-cased: ids, numbers and names count, since they are what a recorded reason is made of.
pub fn comment_words(text: &str) -> HashSet<String> {
    let body = COMMENT_HEAD.replace(text, "").to_lowercase();
    COMMENT_WORD.find_iter(&body).map(|m| m.as_str().trim_end_matches(|c| c == '.' || c == '-' || c == '_').to_string()).collect()
}

pub static DEF_NAME_RE: LazyLock<Regex> = LazyLock::new(|| rx(r"^\s*(?:export\s+)?(?:default\s+)?(?:async\s+)?(?:def|class|function)\s+([A-Za-z_$][\w$]*)"));

fn def_name_counts(text: &str) -> HashMap<String, usize> {
    let mut c = HashMap::new();
    for l in text.split('\n') {
        if let Some(m) = DEF_NAME_RE.captures(l) {
            *c.entry(m[1].to_string()).or_insert(0) += 1;
        }
    }
    c
}

/// The [DEFINITION REMOVED] lines report_removed_definitions prints.
pub fn removed_definitions_lines(changed: &[String], pre: &HashMap<String, PreImage>, rolled: &HashSet<String>) -> Vec<String> {
    let mut out = Vec::new();
    for rel in changed {
        let Some(raw) = pre.get(rel).and_then(|p| p.raw.as_ref()) else { continue };
        if rolled.contains(rel) || !os_path_isfile(rel) {
            continue;
        }
        let old = def_name_counts(&decode_bytes(raw).0);
        let new = def_name_counts(&decode_bytes(&read_bytes(rel).unwrap_or_default()).0);
        let mut gone: Vec<&String> = old.iter().filter(|(n, c)| new.get(*n).copied().unwrap_or(0) < **c).map(|(n, _)| n).collect();
        gone.sort();
        if !gone.is_empty() {
            let mut names = gone.iter().take(8).map(|x| x.as_str()).collect::<Vec<_>>().join(", ");
            if gone.len() > 8 {
                names += &format!(" and {} more", gone.len() - 8);
            }
            out.push(format!("  [DEFINITION REMOVED] /{}: {} no longer defined here -> if no edit meant to remove it, a hunk took its line with it: put it back", rel, names));
        }
    }
    out
}

/// A change that leaves a file without a def, class or function name it had is flagged, since a hunk whose OLD ended on a def line can drop it without any error; nothing is refused.
pub fn report_removed_definitions(changed: &[String], pre: &HashMap<String, PreImage>, rolled: &HashSet<String>) {
    // Comment (decision): a hunk once removed 'def guard_ops(P):' along with the lines above it, and every test then failed with a NameError far from the edit; naming the definition right in the scorecard shows it at once
    for l in removed_definitions_lines(changed, pre, rolled) {
        print(&l);
    }
}

/// The [COMMENT REWORDED] and [COMMENT REMOVED] lines report_removed_comments prints.
pub fn removed_comments_lines(changed: &[String], pre: &HashMap<String, PreImage>, rolled: &HashSet<String>) -> Vec<String> {
    let mut out = Vec::new();
    for rel in changed {
        let Some(raw) = pre.get(rel).and_then(|p| p.raw.as_ref()) else { continue };
        if rolled.contains(rel) {
            continue;
        }
        let old: Vec<String> = decode_bytes(raw).0.split('\n').filter(|l| COMMENT_LINE_RE.is_match(l)).map(|l| l.trim().to_string()).collect();
        if old.is_empty() {
            continue;
        }
        let now_lines: Vec<String> = if os_path_isfile(rel) { decode_bytes(&read_bytes(rel).unwrap_or_default()).0.split('\n').map(|l| l.trim().to_string()).collect() } else { Vec::new() };
        let new: HashSet<&str> = now_lines.iter().map(String::as_str).collect();
        let added: Vec<&String> = now_lines.iter().filter(|l| COMMENT_LINE_RE.is_match(l) && !old.contains(l)).collect();
        for c in &old {
            if new.contains(c.as_str()) {
                continue;
            }
            // Comment (decision): a comment edited in place is not a deleted one, but trimming it can still drop the reason; the closest new Comment line (sharing at least 40 percent of its words) marks a rewording, and the ids, numbers and long words that are no longer in it are named so a lost reason stands out
            let words = comment_words(c);
            let (mut best, mut best_n): (Option<&String>, usize) = (None, 0);
            for a in &added {
                let n = words.intersection(&comment_words(a)).count();
                if best.is_none() || n > best_n {
                    best = Some(a);
                    best_n = n;
                }
            }
            let share = if best.is_some() { best_n as f64 / words.len().max(1) as f64 } else { 0.0 };
            match best {
                Some(b) if share >= 0.4 => {
                    let bw = comment_words(b);
                    let mut lost: Vec<&String> = words.difference(&bw).filter(|w| w.chars().any(|ch| ch.is_ascii_digit()) || w.chars().count() >= 7).collect();
                    lost.sort();
                    lost.truncate(8);
                    let lost = if lost.is_empty() { "only short words".to_string() } else { lost.iter().map(|x| x.as_str()).collect::<Vec<_>>().join(", ") };
                    out.push(format!("  [COMMENT REWORDED] /{}: {} -> {} | no longer in it: {} -> confirm nothing the old comment explained was lost; put back what still holds", rel, head(c, 120), head(b, 120), lost));
                }
                _ => out.push(format!("  [COMMENT REMOVED] /{}: {} -> confirm its reason no longer holds; if it still does, put it back", rel, head(c, 160))),
            }
        }
    }
    out
}

/// A change that deletes a 'Comment' line (a recorded reason) is flagged, so the AI confirms the reason is really gone; nothing is refused.
pub fn report_removed_comments(changed: &[String], pre: &HashMap<String, PreImage>, rolled: &HashSet<String>) {
    for l in removed_comments_lines(changed, pre, rolled) {
        print(&l);
    }
}

/// A new file that mostly repeats a file of the same type in its folder (a page sent again whole, a 'v2' of it): say so, and how to send only the change.
pub fn resent_hint(rel: &str, body: &str) -> Option<String> {
    let new: Vec<&str> = body.split('\n').map(str::trim).filter(|l| !l.is_empty()).collect();
    if new.len() < 20 {
        return None;
    }
    let folder = os_path_dirname(rel);
    let ext = os_path_splitext(rel).1.to_lowercase();
    let mut names: Vec<String> = std::fs::read_dir(if folder.is_empty() { "." } else { &folder }).ok()?.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    let (mut best, mut where_): (f64, Option<String>) = (0.0, None);
    for name in &names {
        let path = if folder.is_empty() { name.clone() } else { format!("{}/{}", folder, name) };
        if os_path_splitext(name).1.to_lowercase() != ext || !os_path_isfile(&path) {
            continue;
        }
        let Ok(raw) = read_bytes(&path) else { continue };
        let old: HashSet<String> = decode_bytes(&raw).0.split('\n').map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
        let share = new.iter().filter(|l| old.contains(**l)).count() as f64 / new.len() as f64;
        if share > best {
            best = share;
            where_ = Some(path);
        }
    }
    if best < 0.6 {
        return None;
    }
    let w = where_?;
    Some(format!("{}% of these {} lines repeat /{}: next time send only the change, with @FILE hunks on it, or copy it with '@NEW_FILE /<new> from /{}' and change the copy with hunks", (best * 100.0) as i64, new.len(), w, w))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    fn py(code: &str, input: &str) -> Option<String> {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let script = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\n{}", root, code);
        let mut child = Command::new("python3").arg("-c").arg(&script).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().ok()?;
        child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        Some(String::from_utf8(out.stdout).unwrap())
    }

    #[test]
    fn opcodes_match_difflib() {
        let pairs: Vec<(Vec<&str>, Vec<&str>)> = vec![
            ("a b c d e f g h i j".split(' ').collect(), "a b X d e f g h i j".split(' ').collect()),
            ("x y x y z".split(' ').collect(), "y x y z z x".split(' ').collect()),
            (vec![""], vec!["a", ""]),
            ("1 2 3 4".split(' ').collect(), "4 3 2 1".split(' ').collect()),
        ];
        let got: Vec<Vec<Opcode>> = pairs.iter().map(|(a, b)| get_opcodes(a, b)).collect();
        let Some(want) = py("import difflib\nd = json.load(sys.stdin)\nprint(json.dumps([difflib.SequenceMatcher(None, a, b, autojunk=False).get_opcodes() for a, b in d]))", &serde_json::to_string(&pairs).unwrap()) else { return };
        assert_eq!(serde_json::to_value(&got).unwrap(), serde_json::from_str::<Value>(&want).unwrap());
    }
    use super::super::difflib::Opcode;

    #[test]
    fn structure_sig_matches_python() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../archive/harness.py")).unwrap();
        let Some(want) = py("print(json.dumps(sorted(h.structure_sig(sys.stdin.read()))))", &text) else { return };
        let got: Vec<String> = structure_sig(&text).into_iter().collect();
        assert_eq!(serde_json::to_value(&got).unwrap(), serde_json::from_str::<Value>(&want).unwrap());
        assert_eq!(tree_ascii(&format!("  {}a.py  ", T_MID)), "  |-- a.py");
    }

    #[test]
    fn tips_match_python() {
        let long: Vec<String> = (0..12).map(|i| format!("line {}", i)).collect();
        let mut changed = long.clone();
        changed[5] = "changed".into();
        let ops = json!([
            {"type": "hunk", "status": "OK", "file": "/a.py", "label": "long", "find": long.join("\n"), "replace": changed.join("\n")},
            {"type": "hunk", "status": "OK", "file": "b.py", "label": "edits", "line_edits": true, "find": "a\nb\nc\nd\ne", "replace": "A\nB\nC\nd\nE"},
            {"type": "hunk", "status": "MISMATCH", "file": "c.py", "label": "x", "find": long.join("\n"), "replace": changed.join("\n")},
        ]);
        let Some(want) = py("h.suggest_line_edits(json.load(sys.stdin))", &ops.to_string()) else { return };
        let got: String = line_edit_tips(ops.as_array().unwrap()).iter().map(|l| format!("{}\n", l)).collect();
        assert_eq!(got, want);
        assert!(!got.is_empty());
    }

    #[test]
    fn removal_reports_match_python() {
        let path = std::env::temp_dir().join(format!("r1_fileops_{}.py", std::process::id()));
        let rel = path.to_string_lossy().into_owned();
        let old = "def a():\n    pass\n# Comment (decision): keep the 2026 cache for login retries because tokens expire\nx = 1\n# Comment: totally different words here\ndef b():\n  pass\n";
        std::fs::write(&path, "def b():\n  pass\n# Comment (decision): keep the cache for login retries because tokens\nx = 1\n").unwrap();
        let pre: HashMap<String, PreImage> = [(rel.clone(), PreImage { raw: Some(old.as_bytes().to_vec()), mode: None })].into_iter().collect();
        let input = json!({"rel": rel, "old": old}).to_string();
        let want = py("d = json.load(sys.stdin)\npre = {d['rel']: {'raw': d['old'].encode()}}\nh.report_removed_definitions([d['rel']], pre, set())\nh.report_removed_comments([d['rel']], pre, set())", &input);
        let changed = vec![rel.clone()];
        let mut got: Vec<String> = removed_definitions_lines(&changed, &pre, &HashSet::new());
        got.extend(removed_comments_lines(&changed, &pre, &HashSet::new()));
        let _ = std::fs::remove_file(&path);
        let Some(want) = want else { return };
        assert_eq!(got.iter().map(|l| format!("{}\n", l)).collect::<String>(), want);
        assert_eq!(got.len(), 3);
    }

    #[test]
    fn a_file_nodes_own_description_documents_its_names_and_stages() {
        let src = format!("/fake_root_no_dir\n    {T_MID}m.py (Module with helper_one and the main loop)\n    {T_END}u.py (Uses # Stage: Tracked Stage)\n");
        let trees = vec![lines_of(&src)];
        let (m, u) = (file_branch_parts("m.py", &trees, |_| false), file_branch_parts("u.py", &trees, |_| false));
        assert!(branch_documented("helper_one", &m) && !branch_documented("brand_new", &m), "{m:?}");
        assert!(branch_documented("# Stage: Tracked Stage", &u) && !branch_documented("# Stage: Renamed Part", &u), "{u:?}");
        assert!(!branch_documented("helper_one", &u), "another file's description documents nothing here");
    }

    #[test]
    fn tree_pending_path_aware_and_scope_wording() {
        assert_eq!(norm_rel(r"./a\b.py"), "a/b.py");
        assert_eq!(norm_rel("/a/b.py"), "a/b.py");
        // Fake root simulates a renamed clone or Docker mount (/work vs /llm_harness) without racing global _PROJECT.
        let tree_src = format!(
            "/fake_root_no_dir\n    {T_MID}/a\n        {T_END}item.py (Item in a)\n    {T_END}/b\n        {T_END}other.py (Mentions item.py in prose description)\n"
        );
        let lines = lines_of(&tree_src);
        let listed = strip_root_prefix(&lines, tree_node_paths(&lines), |d| d == "src");
        assert!(listed.contains("a/item.py"), "expected a/item.py in {listed:?}");
        assert!(!listed.contains("b/item.py"), "did not expect b/item.py in {listed:?}");

        // A broken tree rooted directly at a real top-level folder (/src) must keep that folder prefix.
        let broken_src = format!("/src\n    {T_END}main.py (Entry)\n");
        let blines = lines_of(&broken_src);
        let blisted = strip_root_prefix(&blines, vec![(0, "src".into()), (1, "src/main.py".into())], |d| d == "src");
        assert!(blisted.contains("src/main.py"), "expected src/main.py in {blisted:?}");

        // When tree_node_paths() already stripped the root (depth-0 path is ""), never strip a child matching root's name.
        let same_src = format!("/work\n    {T_MID}/work\n        {T_END}sub.py (Nested)\n");
        let slines = lines_of(&same_src);
        let slisted = strip_root_prefix(&slines, vec![(0, String::new()), (1, "work".into()), (2, "work/sub.py".into())], |_| false);
        assert!(slisted.contains("work/sub.py"), "expected work/sub.py in {slisted:?}");

        let mut pend = Map::new();
        pend.insert("z/last.py".into(), json!({"kind": "added"}));
        pend.insert("c/item.py".into(), json!({"kind": "added"}));
        pend.insert("a/item.py".into(), json!({"kind": "removed"}));
        pend.insert("b/item.py".into(), json!({"kind": "removed"}));
        pend.insert("a/kept.py".into(), json!({"kind": "removed"}));
        pend.insert("a/already.py".into(), json!({"kind": "added"}));
        let mut listed2 = listed.clone();
        listed2.insert("a/kept.py".into());
        listed2.insert("a/already.py".into());
        let empty_trees: Vec<Vec<String>> = Vec::new();
        let kept = prune_tree_pending_with(&pend, |rel| file_branch_parts(rel, &empty_trees, |d| d == "src"), &listed2, |rel| rel == "a/kept.py" || rel == "a/already.py" || rel == "c/item.py" || rel == "z/last.py");
        assert!(kept.contains_key("a/item.py"), "listed missing file must stay pending: {kept:?}");
        assert!(!kept.contains_key("b/item.py"), "unlisted file sharing basename must clear: {kept:?}");
        assert!(kept.contains_key("c/item.py"), "unlisted added file sharing basename must stay pending: {kept:?}");
        assert!(kept.contains_key("z/last.py"), "z/last.py must stay pending: {kept:?}");
        assert!(!kept.contains_key("a/kept.py"), "restored file must clear: {kept:?}");
        assert!(!kept.contains_key("a/already.py"), "listed added file must clear: {kept:?}");

        let line_scoped = format_tree_pending_line(&kept, true);
        assert!(line_scoped.contains("before @SCOPE_END"), "scoped line: {line_scoped}");
        assert!(
            line_scoped.contains("/a/item.py (file removed) | /c/item.py (file added) | /z/last.py (file added)"),
            "expected alphabetical path order despite z->c->a insertion order: {line_scoped}"
        );
        assert!(line_scoped.contains("@TREE sync /c/item.py; @TREE sync /z/last.py"), "scoped line: {line_scoped}");

        let line_unscoped = format_tree_pending_line(&kept, false);
        assert!(!line_unscoped.contains("@SCOPE_END"), "unscoped line must not mention @SCOPE_END: {line_unscoped}");
        assert!(line_unscoped.contains("=== TREE SYNC PENDING (this session):"), "unscoped line: {line_unscoped}");

        let branch_src = format!(
            "/fake_root_no_dir\n    {T_MID}/a\n        {T_MID}item.py (Item in a)\n            {T_MID}HandleReset() (Factory Reset Danger Zone)\n            {T_MID}LiveFn() (Existing fn)\n            {T_END}# Stage: Init (L1-L5)\n    {T_END}/b\n        {T_END}other.py (Factory Reset Danger Zone)\n            {T_END}Reset() (Only in b)\n"
        );
        let blines_branch = vec![lines_of(&branch_src)];
        let mut sym_pend = Map::new();
        sym_pend.insert(
            "a/item.py".into(),
            json!({"kind": "symbols", "added": ["Reset", "HandleReset", "LiveFn", "# Stage: Init"], "gone": ["Reset", "LiveFn", "# Stage: Init", "# Stage: Reset"]}),
        );
        let sym_kept = prune_tree_pending_with(
            &sym_pend,
            |rel| file_branch_parts(rel, &blines_branch, |d| d == "src"),
            &HashSet::new(),
            |_| true,
        );
        assert_eq!(sym_kept["a/item.py"]["added"], json!(["Reset"]));
        assert_eq!(sym_kept["a/item.py"]["gone"], json!(["LiveFn", "# Stage: Init"]));
    }
}
