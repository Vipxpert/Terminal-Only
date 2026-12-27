// /llm_harness/rust/crates/harness-core/src/engine/r1/tree_sync.rs
//! harness.py L5071-5408: repairing a tree file's format, inserting a new file node, and merging a code file's definitions into its tree branch (@TREE fix / @TREE sync).

use super::consts::*;
use super::difflib::get_matching_blocks;
use super::fileops::_tree_format_issues;
use super::header::{project_name, sanitize_tree};
use super::payload::truthy;
use super::pyos::os_path_isfile;
use super::scope::{indent_of, tree_key, tree_nodes, tree_split};
use super::tree::{_code_struct_tree, _tree_norm_key, tree_file_name, tree_node_paths, CodeNode};
use regex::Regex;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;

/// A node of a tree file as tree_fix_file rebuilds it.
#[derive(Debug, Clone)]
struct RNode {
    label: String,
    children: Vec<RNode>,
}

fn split_desc(label: &str) -> (String, String) {
    match label.split_once(" (") {
        Some((h, rest)) => (h.trim().to_string(), format!("({}", rest)),
        None => (label.trim().to_string(), String::new()),
    }
}

fn dirname(p: &str) -> String {
    p.rsplit_once('/').map_or(String::new(), |x| x.0.to_string())
}

fn basename(p: &str) -> String {
    p.rsplit_once('/').map_or(p.to_string(), |x| x.1.to_string())
}

fn labeled(name: &str, desc: &str) -> String {
    if desc.is_empty() { name.to_string() } else { format!("{} {}", name, desc).trim().to_string() }
}

fn folder_of(key: &str, proj: &str, cur: &str) -> (Vec<String>, String) {
    let path = if key == proj || key.starts_with(&format!("{}/", proj)) { &key[proj.len()..] } else { key };
    let segs: Vec<String> = path.split('/').filter(|s| !s.is_empty()).map(String::from).collect();
    let base = if segs.len() != 1 || cur.is_empty() { segs.join("/") } else { format!("{}/{}", cur, segs[0]) };
    (segs, base.trim_matches('/').to_string())
}

struct Fixer {
    proj: String,
    top_nodes: Vec<RNode>,
    dir_buckets: HashMap<String, usize>,
    ambiguous: Vec<String>,
    changes: Vec<String>,
}

impl Fixer {
    fn add_file_to_bucket(&mut self, rel_path: &str, desc: &str, children: &[RNode]) {
        let rel_path = rel_path.replace('\\', "/");
        let rel_path = rel_path.trim_start_matches('/');
        if !os_path_isfile(rel_path) {
            self.ambiguous.push(format!("/{} (file not found on disk)", rel_path));
            return;
        }
        let d_rel = dirname(rel_path);
        let fnode = RNode { label: labeled(&basename(rel_path), desc), children: children.to_vec() };
        if d_rel.is_empty() {
            self.top_nodes.push(fnode);
            return;
        }
        let k = match self.dir_buckets.get(&d_rel) {
            Some(&k) => k,
            None => {
                self.top_nodes.push(RNode { label: format!("/{}", d_rel), children: Vec::new() });
                let k = self.top_nodes.len() - 1;
                self.dir_buckets.insert(d_rel, k);
                k
            }
        };
        self.top_nodes[k].children.push(fnode);
    }

    fn walk_canonical(&mut self, node: &RNode, cur_dir: &str) -> Vec<RNode> {
        let (_, desc) = split_desc(&node.label);
        let key = tree_key(&node.label);
        // '&'-combined files inside a canonical folder
        if key.contains(" & ") && !key.starts_with('/') && key.split(" & ").any(|p| tree_file_name(p.trim().rsplit('/').next().unwrap_or(""), cur_dir)) {
            let mut out = Vec::new();
            for p in key.split(" & ").filter(|x| !x.trim().is_empty()).map(|x| x.trim().trim_start_matches('/')) {
                let full = if !p.contains('/') { format!("{}/{}", cur_dir, p).trim_start_matches('/').to_string() } else { p.to_string() };
                if !os_path_isfile(&full) {
                    self.ambiguous.push(format!("/{} (from '&'-combined node, not found on disk)", full));
                    return Vec::new();
                }
                out.push(RNode { label: labeled(&basename(&full), &desc), children: node.children.clone() });
            }
            self.changes.push("split '&' node".into());
            return out;
        }
        let sub_dir = if key.starts_with('/') { folder_of(&key, &self.proj.clone(), cur_dir).1 } else { cur_dir.to_string() };
        let mut new_kids = Vec::new();
        for c in &node.children {
            new_kids.extend(self.walk_canonical(c, &sub_dir));
        }
        vec![RNode { label: node.label.clone(), children: new_kids }]
    }
}

fn fail3(e: String) -> (Vec<String>, String, Option<String>) {
    (Vec::new(), String::new(), Some(e))
}

/// Deterministically repair consistent tree format errors (wrong root, tabs/guide-bars/connectors, [Section] wrappers, flattened leading-/ file paths, and '&'-combined file nodes) while preserving every description and child symbol; refuses when any flattened/combined path is missing on disk. -> (fixed_lines, summary, err).
pub fn tree_fix_file(lines: &[String]) -> (Vec<String>, String, Option<String>) {
    let proj = format!("/{}", project_name());
    let mut idx = 0;
    while idx < lines.len() && (lines[idx].trim().is_empty() || lines[idx].trim_start().starts_with('#')) {
        idx += 1;
    }
    let headers = lines[..idx].to_vec();
    let body: Vec<String> = lines[idx..].iter().map(|l| l.replace('\t', "    ")).collect();
    // Normalize ASCII connectors and vertical guide bars first
    let norm: Vec<String> = sanitize_tree("docs/trees/_tmp.txt", &body.join("\n")).split('\n').map(String::from).collect();
    // Build generic parsed tree of body lines
    let Some(root_line_idx) = norm.iter().position(|l| !l.trim().is_empty()) else { return fail3("tree file has no root node".into()) };
    let root_raw = norm[root_line_idx].trim();
    let mut fx = Fixer { proj: proj.clone(), top_nodes: Vec::new(), dir_buckets: HashMap::new(), ambiguous: Vec::new(), changes: Vec::new() };
    if root_raw.starts_with('/') && tree_key(root_raw) != proj {
        fx.changes.push(format!("root -> {}", proj));
    } else if !root_raw.starts_with('/') {
        return fail3(format!("unrecognized root line '{}' (expected {}); cannot auto-fix safely", root_raw.chars().take(60).collect::<String>(), proj));
    }

    // Parse remaining lines into a hierarchy preserving indent, label, and children
    let (mut labels, mut inds, mut kids): (Vec<String>, Vec<i64>, Vec<Vec<usize>>) = (vec![proj.clone()], vec![-1], vec![Vec::new()]);
    let mut stack = vec![0usize];
    for ln in &norm[root_line_idx + 1..] {
        if ln.trim().is_empty() {
            continue;
        }
        let ind = indent_of(ln) as i64;
        let (_, label) = tree_split(ln);
        if label.is_empty() {
            continue;
        }
        while stack.len() > 1 && ind <= inds[*stack.last().unwrap()] {
            stack.pop();
        }
        labels.push(label);
        inds.push(ind);
        kids.push(Vec::new());
        let k = labels.len() - 1;
        kids[*stack.last().unwrap()].push(k);
        stack.push(k);
    }
    fn build(k: usize, labels: &[String], kids: &[Vec<usize>]) -> RNode {
        RNode { label: labels[k].clone(), children: kids[k].iter().map(|&c| build(c, labels, kids)).collect() }
    }
    let raw_root = build(0, &labels, &kids);

    // Unwrap top-level [Section] brackets whose children are flattened leading-/ file paths
    let mut unwrapped = Vec::new();
    for ch in raw_root.children {
        let head = ch.label.split(" (").next().unwrap_or("").trim().to_string();
        if head.starts_with('[') && head.ends_with(']') && !ch.children.is_empty() && ch.children.iter().all(|c| tree_key(&c.label).starts_with('/')) {
            fx.changes.push(format!("unwrapped {}", head.chars().take(30).collect::<String>()));
            unwrapped.extend(ch.children);
        } else {
            unwrapped.push(ch);
        }
    }

    // Group any flattened leading-/ file paths or '&'-combined file nodes under canonical /folder nodes
    for ch in &unwrapped {
        let (_, desc) = split_desc(&ch.label);
        let key = tree_key(&ch.label);
        if key.starts_with('/') && key.contains(" & ") {
            let parts: Vec<&str> = key.split(" & ").map(str::trim).filter(|x| !x.is_empty()).collect();
            let base_dir = parts.first().map_or(String::new(), |p| dirname(p.trim_start_matches('/')));
            for p in &parts {
                let rp = if p.starts_with('/') || p.contains('/') { p.trim_start_matches('/').to_string() } else { format!("{}/{}", base_dir, p).trim_start_matches('/').to_string() };
                fx.add_file_to_bucket(&rp, &desc, &ch.children);
            }
            fx.changes.push("split & regrouped '&' files".into());
            continue;
        }
        if key.starts_with('/') {
            let (segs, _) = folder_of(&key, &proj, "");
            if let Some(last) = segs.last() {
                if tree_file_name(last, &segs[..segs.len() - 1].join("/")) && !Path::new(&segs.join("/")).is_dir() {
                    fx.add_file_to_bucket(&segs.join("/"), &desc, &ch.children);
                    fx.changes.push(format!("grouped /{}", segs.join("/")));
                    continue;
                }
            }
            // Existing canonical folder node: register in dir_buckets so later flattened files merge into it
            let d_rel = segs.join("/").trim_matches('/').to_string();
            for f in fx.walk_canonical(ch, "") {
                fx.top_nodes.push(f);
                if !d_rel.is_empty() && !fx.dir_buckets.contains_key(&d_rel) {
                    fx.dir_buckets.insert(d_rel.clone(), fx.top_nodes.len() - 1);
                }
            }
            continue;
        }
        let w = fx.walk_canonical(ch, "");
        fx.top_nodes.extend(w);
    }

    if !fx.ambiguous.is_empty() {
        return fail3(format!("cannot auto-fix safely \u{2014} missing/ambiguous path(s): {}", fx.ambiguous.iter().take(5).cloned().collect::<Vec<_>>().join("; ")));
    }

    let mut rendered = headers;
    rendered.push(proj);
    fn emit(children: &[RNode], prefix: &str, out: &mut Vec<String>) {
        for (k, c) in children.iter().enumerate() {
            let conn = if k == children.len() - 1 { T_END } else { T_MID };
            out.push(format!("{}{}{}", prefix, conn, c.label));
            emit(&c.children, &format!("{}    ", prefix), out);
        }
    }
    emit(&fx.top_nodes, "", &mut rendered);

    let leftover = _tree_format_issues(&rendered);
    if let Some(first) = leftover.first() {
        return fail3(format!("auto-fix left {} format issue(s) (first at L{}: {}) \u{2014} fix manually", leftover.len(), first.0 + 1, first.2));
    }
    let mut seen = HashSet::new();
    let uniq: Vec<String> = fx.changes.into_iter().filter(|c| seen.insert(c.clone())).collect();
    let summary = format!("canonicalized tree ({})", if uniq.is_empty() { "connectors/indentation normalized".to_string() } else { uniq.join(", ") });
    (rendered, summary, None)
}

/// Insert a new bare-filename node (and any missing intermediate /folder nodes) under the deepest matching folder in a valid tree. -> (new_lines, file_idx, err).
pub fn _tree_insert_new_file(tree_lines: &[String], target: &str, file_desc: &str) -> Result<(Vec<String>, usize), String> {
    let proj = format!("/{}", project_name());
    let mut folders: Vec<(usize, String)> = Vec::new();
    // rel_dir -> (line_idx, indent)
    let mut dir_map: HashMap<String, (usize, usize)> = HashMap::new();
    for (i, d, label) in tree_nodes(tree_lines) {
        while folders.last().map_or(false, |f| f.0 >= d) {
            folders.pop();
        }
        let key = tree_key(&label);
        if key.starts_with('/') {
            let here = folders.last().map_or(String::new(), |f| f.1.clone());
            let (_, base) = folder_of(&key, &proj, if folders.is_empty() { "" } else { &here });
            folders.push((d, base.clone()));
            dir_map.entry(base).or_insert((i, indent_of(&tree_lines[i])));
        }
    }
    if !dir_map.contains_key("") {
        return Err(format!("tree file has no {} root node; cannot insert /{} automatically", proj, target));
    }
    let parts: Vec<&str> = target.split('/').filter(|s| !s.is_empty()).collect();
    let fname = parts.last().copied().unwrap_or("");
    let dir_parts = &parts[..parts.len().saturating_sub(1)];
    let best_len = (1..=dir_parts.len()).rev().find(|&k| dir_map.contains_key(&dir_parts[..k].join("/"))).unwrap_or(0);
    let parent_key = dir_parts[..best_len].join("/");
    let (p_idx, p_ind) = dir_map[&parent_key];
    let mut ins_at = p_idx + 1;
    while ins_at < tree_lines.len() {
        let ln = &tree_lines[ins_at];
        if !ln.trim().is_empty() && indent_of(ln) <= p_ind {
            break;
        }
        ins_at += 1;
    }
    while ins_at > p_idx + 1 && tree_lines[ins_at - 1].trim().is_empty() {
        ins_at -= 1;
    }
    let mut new_lines = tree_lines.to_vec();
    let child_ind = if parent_key.is_empty() && p_ind == 0 { 0 } else { p_ind + 4 };
    // Flip previous last direct child under parent from the end connector to the middle one
    for k in (p_idx + 1..ins_at).rev() {
        if !new_lines[k].trim().is_empty() && indent_of(&new_lines[k]) == child_ind {
            if let Some(rest) = new_lines[k].trim_start().strip_prefix(T_END) {
                new_lines[k] = format!("{}{}{}", " ".repeat(child_ind), T_MID, rest);
            }
            break;
        }
    }
    let mut added_lines = Vec::new();
    let mut cur_ind = child_ind;
    for seg in &dir_parts[best_len..] {
        added_lines.push(format!("{}{}/{}", " ".repeat(cur_ind), T_END, seg));
        cur_ind += 4;
    }
    let f_text = if file_desc.is_empty() { fname.to_string() } else { format!("{} ({})", fname, file_desc) };
    added_lines.push(format!("{}{}{}", " ".repeat(cur_ind), T_END, f_text));
    let n = added_lines.len();
    new_lines.splice(ins_at..ins_at, added_lines);
    Ok((new_lines, ins_at + n - 1))
}

/// difflib.SequenceMatcher(None, a, b).ratio() over characters.
fn seq_ratio(a: &str, b: &str) -> f64 {
    let (av, bv): (Vec<String>, Vec<String>) = (a.chars().map(String::from).collect(), b.chars().map(String::from).collect());
    let (ar, br): (Vec<&str>, Vec<&str>) = (av.iter().map(String::as_str).collect(), bv.iter().map(String::as_str).collect());
    let m: usize = get_matching_blocks(&ar, &br).iter().map(|x| x.2).sum();
    let t = ar.len() + br.len();
    if t == 0 { 1.0 } else { 2.0 * m as f64 / t as f64 }
}

/// difflib.get_close_matches(word, possibilities, n, cutoff): the best matches by ratio, best first (ties: the larger string first, as heapq.nlargest).
pub fn get_close_matches(word: &str, possibilities: &[String], n: usize, cutoff: f64) -> Vec<String> {
    let mut res: Vec<(f64, String)> = possibilities.iter().map(|x| (seq_ratio(x, word), x.clone())).filter(|(r, _)| *r >= cutoff).collect();
    res.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal).then(b.1.cmp(&a.1)));
    res.into_iter().take(n).map(|x| x.1).collect()
}

/// An existing node under the file in the tree, as tree_sync_branch parses it.
struct ExNode {
    label: String,
    head: String,
    desc: String,
    keys: HashSet<String>,
    ind: i64,
    children: Vec<usize>,
    matched: bool,
}

struct OutNode {
    text: String,
    children: Vec<OutNode>,
}

static LINE_RANGE_END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(L\d+-L\d+\)$").unwrap());

struct Merger<'a> {
    ex: Vec<ExNode>,
    ex_by_key: HashMap<String, Vec<usize>>,
    descs: &'a Map<String, Value>,
    added: Vec<CodeNode>,
    unmatched: Vec<usize>,
    preserved: usize,
    prune: bool,
}

impl Merger<'_> {
    fn desc_of(&self, key: &str) -> Option<String> {
        self.descs.get(key).filter(|v| truthy(v)).map(|v| v.as_str().map_or_else(|| v.to_string(), String::from))
    }

    // Comment (decision): when a name has several existing nodes, the one with a written description is matched, so a prune drops the bare '(Lx-Ly)' copies and never the description a person wrote (2026-12-19: the code graph stage lost its description that way)
    fn pick_described(&self, cands: &[usize]) -> Option<usize> {
        let free: Vec<usize> = cands.iter().copied().filter(|&e| !self.ex[e].matched).collect();
        free.iter().copied().find(|&e| !self.ex[e].desc.is_empty() && !LINE_RANGE_END.is_match(&self.ex[e].label)).or_else(|| free.first().copied())
    }

    fn keep_unmatched(&mut self, e: usize) -> OutNode {
        self.unmatched.push(e);
        let kids = self.ex[e].children.clone();
        OutNode { text: self.ex[e].label.clone(), children: kids.into_iter().map(|c| self.keep_unmatched(c)).collect() }
    }

    fn merge_children(&mut self, code_children: &[CodeNode], ex_parent_children: &[usize]) -> Vec<OutNode> {
        let mut out_nodes = Vec::new();
        for cn in code_children {
            let local: Vec<usize> = ex_parent_children.iter().copied().filter(|&e| self.ex[e].keys.contains(&cn.key)).collect();
            let by_key = self.ex_by_key.get(&cn.key).cloned().unwrap_or_default();
            let ex = self.pick_described(&local).or_else(|| self.pick_described(&by_key));
            let nd = self.desc_of(&cn.key);
            let (text, kids) = if let Some(e) = ex {
                self.ex[e].matched = true;
                self.preserved += 1;
                let head = if self.ex[e].head.is_empty() { cn.label.clone() } else { self.ex[e].head.clone() };
                let desc_s = nd.map_or_else(|| self.ex[e].desc.clone(), |d| format!("({})", d));
                let text = if desc_s.is_empty() { head } else { format!("{} {}", head, desc_s).trim().to_string() };
                let ex_kids = self.ex[e].children.clone();
                (text, self.merge_children(&cn.children, &ex_kids))
            } else {
                self.added.push(cn.clone());
                let text = match nd {
                    Some(d) => format!("{} ({})", cn.label, d),
                    None => format!("{} (L{}-L{})", cn.label, cn.start + 1, (cn.start + 1).max(cn.end)),
                };
                (text, self.merge_children(&cn.children, &[]))
            };
            out_nodes.push(OutNode { text, children: kids });
        }
        for &e in ex_parent_children {
            if !self.ex[e].matched {
                let kept = self.keep_unmatched(e);
                if !self.prune {
                    out_nodes.push(kept);
                }
            }
        }
        out_nodes
    }

    // Also collect any deeply nested unmatched existing nodes whose parent wasn't walked
    fn collect_strays(&mut self, nodes: &[usize], merged: &mut Vec<OutNode>) {
        for &e in nodes {
            if !self.ex[e].matched && !self.unmatched.contains(&e) {
                let kept = self.keep_unmatched(e);
                if !self.prune {
                    merged.push(kept);
                }
            } else {
                let kids = self.ex[e].children.clone();
                self.collect_strays(&kids, merged);
            }
        }
    }
}

type SyncResult = (Vec<String>, Vec<String>, usize, Vec<String>, Option<String>);

fn sync_fail(e: String) -> SyncResult {
    (Vec::new(), Vec::new(), 0, Vec::new(), Some(e))
}

/// Safely merge a code file's definitions and layered # stage comments into its branch in tree_lines: refuses broken-format trees, inserts new files/subfolders cleanly, applies native inline descriptions, preserves existing descriptions on matched nodes, and keeps unmatched nodes intact unless prune=True. -> (new_tree_lines, added, preserved_count, unmatched_reports, err).
pub fn tree_sync_branch(tree_lines: &[String], rel: &str, code_lines_list: &[String], prune: bool, descs: Option<&Value>) -> SyncResult {
    // Comment (decision): owner 2026-12-16: only auto-fill when the target tree is already canonically formatted so @TREE sync never builds on top of a broken tree
    let fmt_iss = _tree_format_issues(tree_lines);
    if let Some(first) = fmt_iss.first() {
        return sync_fail(format!("tree file has {} format issue(s) (first at L{}: {}) \u{2014} fix format first (@TREE check) before using @TREE sync", fmt_iss.len(), first.0 + 1, first.2));
    }
    let empty = Map::new();
    let descs = descs.and_then(Value::as_object).unwrap_or(&empty);
    let target = rel.replace('\\', "/");
    let target = target.trim_start_matches('/').to_string();
    let matches: Vec<usize> = tree_node_paths(tree_lines).into_iter().filter(|(_, p)| *p == target).map(|(i, _)| i).collect();
    let file_desc = descs.get("__file__").filter(|v| truthy(v)).map(|v| v.as_str().map_or_else(|| v.to_string(), String::from));
    let (mut tree_lines, file_idx) = if matches.is_empty() {
        match _tree_insert_new_file(tree_lines, &target, file_desc.as_deref().unwrap_or("")) {
            Ok(x) => x,
            Err(e) => return sync_fail(e),
        }
    } else {
        let mut tl = tree_lines.to_vec();
        let file_idx = matches[0];
        if let Some(fd) = &file_desc {
            let ln = tl[file_idx].clone();
            let s = ln.trim_start();
            let conn = if s.starts_with(T_END) { T_END } else if s.starts_with(T_MID) { T_MID } else { "" };
            let rest = s[conn.len()..].trim();
            let head = rest.split(" (").next().unwrap_or("").trim();
            tl[file_idx] = format!("{}{}{} ({})", " ".repeat(indent_of(&ln)), conn, head, fd);
        }
        (tl, file_idx)
    };
    let file_ind = indent_of(&tree_lines[file_idx]);
    let mut sub_end = file_idx + 1;
    while sub_end < tree_lines.len() {
        let ln = &tree_lines[sub_end];
        if !ln.trim().is_empty() && indent_of(ln) <= file_ind {
            break;
        }
        sub_end += 1;
    }
    while sub_end > file_idx + 1 && tree_lines[sub_end - 1].trim().is_empty() {
        sub_end -= 1;
    }

    // Parse existing children under file_idx into a tree preserving verbatim descriptions
    let mut m = Merger { ex: vec![ExNode { label: String::new(), head: String::new(), desc: String::new(), keys: HashSet::new(), ind: file_ind as i64, children: Vec::new(), matched: false }], ex_by_key: HashMap::new(), descs, added: Vec::new(), unmatched: Vec::new(), preserved: 0, prune };
    let mut ex_stack = vec![0usize];
    for i in file_idx + 1..sub_end {
        let ln = &tree_lines[i];
        if ln.trim().is_empty() {
            continue;
        }
        let ind = indent_of(ln) as i64;
        let (_, label) = tree_split(ln);
        if label.is_empty() {
            continue;
        }
        let (head, desc) = match label.split_once(" (") {
            Some((h, rest)) => (h.to_string(), format!("({}", rest)),
            None => (label.clone(), String::new()),
        };
        // Comment (constraint): a '# Stage: X (detail)' comment node has parentheses in its own name, so splitting the line at ' (' cut its key short and it never matched again; the whole line's key is tried too
        let parts: Vec<&str> = label.split(" (").collect();
        let keys: HashSet<String> = (1..=parts.len()).map(|n| _tree_norm_key(&parts[..n].join(" ("))).filter(|k| !k.is_empty()).collect();
        while ex_stack.len() > 1 && ind <= m.ex[*ex_stack.last().unwrap()].ind {
            ex_stack.pop();
        }
        m.ex.push(ExNode { label: label.clone(), head: head.trim().to_string(), desc, keys: keys.clone(), ind, children: Vec::new(), matched: false });
        let k = m.ex.len() - 1;
        let parent = *ex_stack.last().unwrap();
        m.ex[parent].children.push(k);
        ex_stack.push(k);
        // Comment (decision): nested helpers share names (emit, walk, load ...); one node per name left every other same-named node unmatched, so each sync re-added them and kept the old ones, and harness.py's branch grew by about 20 'unmatched kept' nodes a sync (2026-12-19)
        let mut ks: Vec<String> = keys.into_iter().collect();
        ks.sort();
        for key in ks {
            m.ex_by_key.entry(key).or_default().push(k);
        }
    }

    let code_root = match _code_struct_tree(&target, code_lines_list, "") {
        Ok(r) => r,
        Err(e) => return sync_fail(e),
    };
    let root_kids = m.ex[0].children.clone();
    let mut merged_kids = m.merge_children(&code_root.children, &root_kids);
    m.collect_strays(&root_kids, &mut merged_kids);

    let mut rendered = Vec::new();
    fn emit(children: &[OutNode], prefix: &str, out: &mut Vec<String>) {
        for (idx, ch) in children.iter().enumerate() {
            let branch = if idx == children.len() - 1 { T_END } else { T_MID };
            out.push(format!("{}{}{}", prefix, branch, ch.text));
            emit(&ch.children, &format!("{}    ", prefix), out);
        }
    }
    emit(&merged_kids, &" ".repeat(file_ind + 4), &mut rendered);

    let mut added_keys: Vec<(String, String)> = Vec::new();
    for a in m.added.iter().filter(|a| !a.key.is_empty()) {
        match added_keys.iter_mut().find(|(k, _)| *k == a.key) {
            Some(slot) => slot.1 = a.label.clone(),
            None => added_keys.push((a.key.clone(), a.label.clone())),
        }
    }
    let key_list: Vec<String> = added_keys.iter().map(|x| x.0.clone()).collect();
    let mut unmatched_reports = Vec::new();
    for &u in &m.unmatched {
        let un = &m.ex[u];
        if prune {
            unmatched_reports.push(format!("[PRUNED] {} (removed from /{} branch)", un.label, target));
        } else {
            let ukey = _tree_norm_key(&un.head);
            let close = if !ukey.is_empty() && !key_list.is_empty() { get_close_matches(&ukey, &key_list, 1, 0.55) } else { Vec::new() };
            let hint = close.first().map_or("; check for typo or remove manually".to_string(), |c| format!("; closest new code node: {}", added_keys.iter().find(|x| &x.0 == c).unwrap().1));
            unmatched_reports.push(format!("[UNMATCHED KEPT] {} (not found in /{} \u{2014} kept intact{})", un.label, target, hint));
        }
    }
    let mut new_lines = tree_lines[..file_idx + 1].to_vec();
    new_lines.extend(rendered);
    new_lines.extend_from_slice(&tree_lines[sub_end..]);
    tree_lines.clear();
    (new_lines, m.added.iter().map(|a| a.label.clone()).collect(), m.preserved, unmatched_reports, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    const PY: &str = r#"
d = json.load(sys.stdin)
h.project_name = lambda: d["proj"]
fix = h.tree_fix_file(d["messy"])
ins = h._tree_insert_new_file(d["tree"], "src/new/z.py", "zed")
syncs = [list(h.tree_sync_branch(d["tree"], "x.py", d["code"], p, d["descs"])) for p in (False, True)]
close = [h.difflib.get_close_matches(w, d["poss"], n=1, cutoff=0.55) if hasattr(h, "difflib") else __import__("difflib").get_close_matches(w, d["poss"], n=1, cutoff=0.55) for w in d["words"]]
print(json.dumps({"fix": list(fix), "ins": list(ins), "syncs": syncs, "close": close}))
"#;

    #[test]
    fn tree_sync_matches_python() {
        // Comment (constraint): consts' workspace test points the workspace globals (which project_name() follows) at another folder while tests run in parallel, so Python is handed the name Rust uses
        let proj = project_name();
        let code: Vec<String> = "# Stage: setup\nimport os\n\nclass A:\n    def f(self):\n        return 1\n\n    def g(self):\n        pass\n".split('\n').map(String::from).collect();
        let tree: Vec<String> = vec![format!("/{}", proj), format!("{}x.py (main file)", T_MID), format!("    {}-> A (the class)", T_MID), format!("        {}f() (does f)", T_END), format!("    {}old() (gone)", T_MID), format!("    {}# Stage: setup (L1-L2)", T_END), format!("{}README", T_END)];
        let messy: Vec<String> = vec!["# header".into(), "/zzroot".into(), format!("{}[Group]", T_MID), format!("    {}/lib (code)", T_END), format!("        {}/deep", T_END), "\tplain".into()];
        let d = json!({"proj": proj, "code": code, "tree": tree, "messy": messy, "descs": {"g": "new g", "__file__": "entry"},
                       "words": ["olf", "zzz", "setp"], "poss": ["old", "setup", "x", "ol"]});
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let pycode = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\n{}", root, PY);
        let Ok(mut child) = Command::new("python3").arg("-c").arg(&pycode).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else { return };
        child.stdin.take().unwrap().write_all(d.to_string().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let (fl, fs, fe) = tree_fix_file(&messy);
        let fix = json!([if fe.is_some() { Value::Null } else { json!(fl) }, fs, fe]);
        let ins = match _tree_insert_new_file(&tree, "src/new/z.py", "zed") { Ok((l, i)) => json!([l, i, null]), Err(e) => json!([null, -1, e]) };
        let syncs: Vec<Value> = [false, true].iter().map(|&p| {
            let (l, a, n, u, e) = tree_sync_branch(&tree, "x.py", &code, p, Some(&d["descs"]));
            json!([if e.is_some() { Value::Null } else { json!(l) }, a, n, u, e])
        }).collect();
        let poss: Vec<String> = d["poss"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        let close: Vec<Vec<String>> = d["words"].as_array().unwrap().iter().map(|w| get_close_matches(w.as_str().unwrap(), &poss, 1, 0.55)).collect();
        let got = json!({"fix": fix, "ins": ins, "syncs": syncs, "close": close});
        for k in want.as_object().unwrap().keys() {
            assert_eq!(got[k], want[k], "field {}", k);
        }
    }
}
