// /llm_harness/rust/crates/harness-core/src/engine/r1/graph.rs
//! harness.py L4172-4364 (Stage: Code graph, the optional codebase-memory-mcp backend): @XREF callers, callees and impact.

use super::consts::*;
use super::git::run_git;
use super::io::{load_json, norm_nl, save_json};
use super::payload::truthy;
use super::pyos::{os_path_abspath, os_path_isfile, os_path_join, py_splitlines};
use super::readonly::{repo_files, xref_text};
use super::scope::indent_of;
use super::stubs::{print, print_call_sites};
use crate::engine::common::{sha1_hex, which};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

// Comment: harness.py L5787 (Stage: definitions, later in r1); the graph code needs it first
pub const CODE_EXTS: &[&str] = &[".py", ".go", ".js", ".mjs", ".ts", ".jsx", ".tsx", ".vue", ".cs", ".java", ".kt", ".kts", ".rs", ".c", ".h", ".cpp", ".cc", ".cxx", ".hpp", ".hh", ".swift", ".dart", ".scala", ".php"];

/// Evidence classification for graph relationships (CBM static/runtime + Graphify provenance model).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvidenceKind {
    Direct,
    Inferred,
    Ambiguous,
    Runtime,
    TextFallback,
}

impl EvidenceKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Direct => "DIRECT",
            Self::Inferred => "INFERRED",
            Self::Ambiguous => "AMBIGUOUS",
            Self::Runtime => "RUNTIME",
            Self::TextFallback => "TEXT-FALLBACK",
        }
    }
}

/// Format an explicit provenance tag such as `[DIRECT | static]` or `[INFERRED (0.82) | graphify]`.
pub fn format_evidence_tag(kind: EvidenceKind, confidence: Option<f64>, resolver: Option<&str>) -> String {
    let mut head = kind.label().to_string();
    if let Some(c) = confidence {
        head = format!("{head} ({c:.2})");
    }
    match resolver.filter(|s| !s.is_empty()) {
        Some(r) => format!("[{head} | {r}]"),
        None => format!("[{head}]"),
    }
}

/// Classify a graph edge JSON object (CBM or Graphify) into an EvidenceKind and optional confidence score.
pub fn classify_edge_evidence(edge: &Value) -> (EvidenceKind, Option<f64>) {
    let conf = edge.get("confidence").and_then(Value::as_f64);
    let raw_ev = edge
        .get("evidence")
        .or_else(|| edge.get("confidence_label"))
        .or_else(|| edge.get("classification"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_uppercase();
    let rel = edge
        .get("type")
        .or_else(|| edge.get("relation"))
        .or_else(|| edge.get("edge_type"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_uppercase();
    if raw_ev.contains("AMBIG") || rel.contains("AMBIG") {
        return (EvidenceKind::Ambiguous, conf);
    }
    if raw_ev.contains("RUNTIME") || rel.contains("RUNTIME") || rel.contains("OBSERVED") {
        return (EvidenceKind::Runtime, conf);
    }
    if raw_ev.contains("INFER") || rel.contains("INFER") || rel == "REFERENCES" || rel == "USAGES" {
        return (EvidenceKind::Inferred, conf);
    }
    if raw_ev.contains("EXTRACT") || raw_ev.contains("DIRECT") {
        return (EvidenceKind::Direct, conf);
    }
    if let Some(c) = conf.filter(|&c| c < 0.99) {
        return (EvidenceKind::Inferred, Some(c));
    }
    (EvidenceKind::Direct, conf)
}

/// GRAPH_MODES[mode]: (direction, depth) for CBM trace_path queries.
pub fn graph_mode(mode: &str) -> Option<(&'static str, u32)> {
    match mode {
        "callers" => Some(("inbound", 1)),
        "callees" => Some(("outbound", 1)),
        "impact" => Some(("inbound", 5)),
        "tests" => Some(("inbound", 5)),
        _ => None,
    }
}

/// All @XREF modes handled by the intelligence provider boundary (CODE_INTEL + KNOWLEDGE_INTEL).
pub fn is_xref_intel_mode(mode: &str) -> bool {
    graph_mode(mode).is_some() || matches!(mode, "status" | "related")
}

static CBM_NOISE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(level=|hint:|Preparing one-shot|Running \w+ locally|Completed \w+ \()").unwrap());

fn expanduser_home() -> Option<String> {
    let k = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var(k).ok().filter(|h| !h.is_empty())
}

/// The codebase-memory-mcp executable on PATH or in its default install folders, or None.
pub fn find_cbm() -> Option<String> {
    if let Some(exe) = which("codebase-memory-mcp") {
        return Some(exe);
    }
    let mut cands: Vec<String> = vec![match expanduser_home() {
        Some(h) => os_path_join(&[&h, ".local/bin/codebase-memory-mcp"]),
        None => "~/.local/bin/codebase-memory-mcp".to_string(),
    }];
    if let Some(local) = std::env::var("LOCALAPPDATA").ok().filter(|l| !l.is_empty()) {
        cands.insert(0, os_path_join(&[&local, "Programs", "codebase-memory-mcp", "codebase-memory-mcp.exe"]));
    }
    cands.into_iter().find(|c| os_path_isfile(c))
}

/// One-shot 'codebase-memory-mcp cli ...' call; CBM keeps every project's index in its own per-user cache -> (returncode or None, stdout, stderr-or-reason).
pub fn run_cbm(exe: &str, args: &[&str], timeout: u64) -> (Option<i32>, String, String) {
    let mut cmd = Command::new(exe);
    cmd.arg("cli").args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return (None, String::new(), e.to_string()),
    };
    let mut so = child.stdout.take();
    let mut se = child.stderr.take();
    let ro = std::thread::spawn(move || { let mut b = Vec::new(); if let Some(s) = so.as_mut() { let _ = s.read_to_end(&mut b); } b });
    let re = std::thread::spawn(move || { let mut b = Vec::new(); if let Some(s) = se.as_mut() { let _ = s.read_to_end(&mut b); } b });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                let o = ro.join().unwrap_or_default();
                let e = re.join().unwrap_or_default();
                return (Some(super::footer_more::exit_code(st)), String::from_utf8_lossy(&o).into_owned(), String::from_utf8_lossy(&e).into_owned());
            }
            Ok(None) => {}
            Err(e) => return (None, String::new(), e.to_string()),
        }
        if start.elapsed() >= Duration::from_secs(timeout) {
            let _ = child.kill();
            let _ = child.wait();
            return (None, String::new(), format!("timed out after {}s", timeout));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// CBM output without its progress, hint and log lines.
pub fn cbm_clean(text: &str) -> String {
    norm_nl(text).split('\n').filter(|l| !CBM_NOISE.is_match(l.trim())).collect::<Vec<_>>().join("\n").trim_matches('\n').to_string()
}

/// The first JSON object in CBM output, or None.
pub fn cbm_json(text: &str) -> Option<Map<String, Value>> {
    let norm = norm_nl(text);
    let lines: Vec<&str> = norm.split('\n').collect();
    for (i, l) in lines.iter().enumerate() {
        if l.trim_start().starts_with('{') {
            for chunk in [lines[i..].join("\n"), l.to_string()] {
                if let Ok(obj) = serde_json::from_str::<Value>(&chunk) {
                    return obj.as_object().cloned();
                }
            }
        }
    }
    None
}

fn mtime_ns(m: &std::fs::Metadata) -> i128 {
    m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as i128)
}

/// Fingerprint of the source files (path, size, mtime) that moves whenever source moves: git HEAD plus changed files, or every file without git.
pub fn workspace_stamp() -> String {
    let mut h: Vec<u8> = Vec::new();
    if gv(&MODE) != "git" {
        for rel in repo_files(".") {
            if let Ok(st) = std::fs::metadata(&rel) {
                h.extend(format!("{}:{}:{}|", rel, st.len(), mtime_ns(&st)).as_bytes());
            }
        }
        return sha1_hex(&h);
    }
    h.extend(run_git(&["rev-parse", "-q", "--verify", "HEAD"]).1.as_bytes());
    let out = run_git(&["status", "--porcelain", "-z", "--untracked-files=all"]).1;
    for entry in out.split('\0') {
        let chars: Vec<char> = entry.chars().collect();
        let path: String = if chars.len() > 3 && chars[2] == ' ' { chars[3..].iter().collect() } else { entry.to_string() };
        h.extend(entry.as_bytes());
        if let Ok(st) = std::fs::metadata(&path) {
            h.extend(format!("{}:{}", st.len(), mtime_ns(&st)).as_bytes());
        }
    }
    sha1_hex(&h)
}

/// GAP_SECTIONS[section]
fn gap_text(section: &str) -> Option<&'static str> {
    match section {
        "parse_partial" => Some("partly parsed (lines %s)"),
        "parse_unusable" => Some("unusable"),
        "skipped" => Some("skipped"),
        _ => None,
    }
}

static KEY_LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\w+:").unwrap());

/// {path: problem} for files CBM indexed only partly, could not use, or skipped, from index_status.
pub fn index_gaps(exe: &str, project: &str) -> Map<String, Value> {
    let (rc, out, _) = run_cbm(exe, &["index_status", "--project", project, "--diagnostics", "full"], 60);
    let mut gaps = Map::new();
    if rc != Some(0) {
        return gaps;
    }
    let mut section: Option<String> = None;
    for ln in cbm_clean(&out).split('\n') {
        let s = ln.trim();
        if !s.is_empty() && !ln.starts_with(' ') && s.ends_with(':') {
            section = Some(s[..s.len() - 1].to_string());
            continue;
        }
        if let Some(text) = section.as_deref().and_then(gap_text) {
            if indent_of(ln) >= 4 && !s.is_empty() && !KEY_LINE.is_match(s) {
                let parts: Vec<&str> = s.split_whitespace().collect();
                let v = if text.contains("%s") { text.replace("%s", parts.get(1).copied().unwrap_or("?")) } else { text.to_string() };
                gaps.insert(parts[0].replace('\\', "/"), json!(v));
            }
        }
    }
    gaps
}

static _COVERAGE_SHOWN: AtomicBool = AtomicBool::new(false);

fn unix_now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn format_age_secs(indexed_at: u64, now_secs: u64) -> String {
    if indexed_at == 0 || now_secs < indexed_at {
        return "unknown age".to_string();
    }
    let d = now_secs - indexed_at;
    if d < 60 { format!("{d}s ago") } else if d < 3600 { format!("{}m ago", d / 60) } else if d < 86400 { format!("{}h ago", d / 3600) } else { format!("{}d ago", d / 86400) }
}

/// One-line freshness & coverage summary for the stored CODE_INTEL index metadata.
pub fn format_index_meta(g: &Value, now_secs: u64) -> String {
    let provider = g.get("provider").and_then(Value::as_str).unwrap_or("cbm");
    let indexed_at = g.get("indexed_at").and_then(Value::as_u64).unwrap_or(0);
    let code_gaps = g.get("gaps").and_then(Value::as_object).map(|m| m.keys().filter(|p| CODE_EXTS.iter().any(|e| p.ends_with(e))).count()).unwrap_or(0);
    let cov = if code_gaps == 0 { "complete (0 source gaps)".to_string() } else { format!("partial ({code_gaps} source file(s) with parse/skip gaps)") };
    format!("provider={provider} | indexed {} | coverage: {cov}", format_age_secs(indexed_at, now_secs))
}

/// Warn when a graph answer may be incomplete because CBM parsed some source files only partly.
pub fn print_coverage_note(focus: Option<&str>) {
    let g = load_json(&gv(&GRAPH_PATH), json!({}));
    let gaps = g.get("gaps").and_then(Value::as_object).cloned().unwrap_or_default();
    let show = |v: &Value| v.as_str().map_or_else(|| v.to_string(), String::from);
    if g.get("project").map_or(false, truthy) {
        print(&format!("  -> index: {}", format_index_meta(&g, unix_now_secs())));
    }
    if let Some(f) = focus.filter(|f| !f.is_empty()) {
        if let Some(v) = gaps.get(f) {
            print(&format!("  -> coverage: /{} itself was {}, so the graph may miss definitions or calls in it", f, show(v)));
        }
    }
    let code: Vec<&String> = gaps.keys().filter(|p| Some(p.as_str()) != focus && CODE_EXTS.iter().any(|e| p.ends_with(e))).collect();
    if !code.is_empty() && !_COVERAGE_SHOWN.swap(true, Ordering::SeqCst) {
        print(&format!("  -> coverage: {} source file(s) were only partly indexed ({}); graph links inside them may be missing", code.len(), code.iter().take(3).map(|p| format!("/{} {}", p, show(&gaps[p.as_str()]))).collect::<Vec<_>>().join(", ")));
    }
}

/// How long a failed index of an unchanged checkout is not tried again.
pub const FAILED_RETRY_S: f64 = 1800.0;

fn now_s() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// Whether CBM's own words are about its cache folder, its file paths left out.
// Comment (decision): leader PM-512: the hint 'another app is running CBM with a different cache folder' came with every crash only because CBM's log path is under ~/.cache, which sent the reader the wrong way
pub fn cache_hint_due(text: &str) -> bool {
    static PATHS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\s()]*[/\\][^\s()]*").unwrap());
    PATHS.replace_all(text, "").to_lowercase().contains("cache")
}

/// The log file CBM names in its output, so a chat can hand it on.
pub fn cbm_log_path(text: &str) -> Option<String> {
    static LOG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\s()]*[/\\][^\s()]*log[^\s()]*").unwrap());
    LOG.find(text).map(|m| m.as_str().trim_end_matches([',', ';', '.']).to_string())
}

/// The reason of a failed index remembered for this very stamp, while it is fresh, else None.
pub fn failed_before(g: &Value, stamp: &str, now: f64) -> Option<String> {
    let same = g.get("failed_stamp").and_then(Value::as_str) == Some(stamp);
    let fresh = now - g.get("failed_at").and_then(Value::as_f64).unwrap_or(0.0) < FAILED_RETRY_S;
    (same && fresh).then(|| g.get("failed_why").and_then(Value::as_str).unwrap_or("index_repository failed").to_string())
}

/// One index run as cbm_index_runs.jsonl keeps it: start, end, folder, exit code (null when it did not finish) and this harness's process.
pub fn index_run_line(start: f64, end: f64, folder: &str, exit: Option<i32>) -> String {
    json!({"start": start, "end": end, "folder": folder, "exit": exit, "pid": std::process::id()}).to_string()
}

/// Add one index run to the file, keeping the last 500.
// Comment (decision): leader PM-512: the guess that two CBM indexers at once crash it needs proof before any lock, so every index run of every checkout is written to one file in the user's harness folder, where overlapping start..end spans show
pub fn record_index_run(path: &str, line: &str) {
    let mut lines: Vec<String> = std::fs::read_to_string(path).map(|t| t.lines().map(String::from).collect()).unwrap_or_default();
    lines.push(line.to_string());
    let keep = &lines[lines.len().saturating_sub(500)..];
    let _ = std::fs::write(path, keep.join("\n") + "\n");
}

/// Keep a failed index's reason with its stamp in graph.json, beside the last good project.
fn remember_failed(g: &Value, stamp: &str, why: &str) {
    let mut g2 = if g.is_object() { g.clone() } else { json!({}) };
    g2["failed_stamp"] = json!(stamp);
    g2["failed_at"] = json!(now_s());
    g2["failed_why"] = json!(why);
    save_json(&gv(&GRAPH_PATH), &g2);
}

/// CBM project name for this workspace, re-indexing first whenever the workspace changed (or when forced). -> (project, error)
pub fn ensure_graph_index(exe: &str, force: bool) -> (Option<String>, Option<String>) {
    let g = load_json(&gv(&GRAPH_PATH), json!({}));
    let stamp = workspace_stamp();
    let had = g.get("project").filter(|p| truthy(p)).and_then(Value::as_str).map(String::from);
    if !force && had.is_some() && g.get("stamp").and_then(Value::as_str) == Some(stamp.as_str()) {
        return (had, None);
    }
    // Comment (decision): leader PM-512: a crashed index was not recorded, so every later @XREF (also the second one of the same script) indexed again and waited about 100 s to fail the same way; an unchanged checkout falls back at once for FAILED_RETRY_S
    if !force {
        if let Some(why) = failed_before(&g, &stamp, now_s()) {
            return (None, Some(format!("{why}; not tried again: this checkout has not changed since, so the index is retried after a file or commit changes or {} min pass", (FAILED_RETRY_S / 60.0) as i64)));
        }
    }
    let started = now_s();
    let (rc, out, err) = run_cbm(exe, &["index_repository", "--repo-path", &os_path_abspath(".")], 600);
    record_index_run(&os_path_join(&[&crate::engine::r4b::install::home_dir(), "cbm_index_runs.jsonl"]), &index_run_line(started, now_s(), &os_path_abspath("."), rc));
    if rc.is_none() {
        let why = format!("index_repository {}", err);
        remember_failed(&g, &stamp, &why);
        return (None, Some(why));
    }
    let data = cbm_json(&out).or_else(|| cbm_json(&err));
    let Some(project) = data.as_ref().and_then(|d| d.get("project")).filter(|p| truthy(p)).map(|p| p.as_str().map_or_else(|| p.to_string(), String::from)) else {
        let cleaned = { let e = cbm_clean(&err); if e.is_empty() { cbm_clean(&out) } else { e } };
        let ls = py_splitlines(&cleaned);
        let tail = ls[ls.len().saturating_sub(3)..].join(" | ");
        let hint = if cache_hint_due(&tail) { " (if another app is running CBM with a different cache folder, close it and retry)" } else { "" };
        let log = cbm_log_path(&format!("{out}\n{err}")).filter(|l| !tail.contains(l.as_str())).map_or(String::new(), |l| format!(" | CBM log: {l}"));
        let why = format!("index_repository failed: {}{}{}", tail, log, hint);
        remember_failed(&g, &stamp, &why);
        return (None, Some(why));
    };
    // Comment (decision): persist provider + indexed_at alongside stamp and gaps so @XREF reports freshness and coverage status on every query
    save_json(&gv(&GRAPH_PATH), &json!({"provider": "cbm", "project": project, "stamp": stamp, "indexed_at": unix_now_secs(), "gaps": index_gaps(exe, &project)}));
    print(&format!("  (graph index {} for project {})", if had.is_some() { "refreshed" } else { "built" }, project));
    (Some(project), None)
}

pub fn norm_key(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).collect()
}

/// str(x) for a field of CBM's JSON (default '' when missing).
fn field(d: &Map<String, Value>, k: &str) -> String {
    match d.get(k) {
        None => String::new(),
        Some(Value::Null) => "None".into(),
        Some(Value::String(s)) => s.clone(),
        Some(v) => v.to_string(),
    }
}

static SYM_SPLIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\.|::").unwrap());

pub fn is_test_path(rel: &str) -> bool {
    let low = rel.replace('\\', "/").to_ascii_lowercase();
    low.starts_with("tests/") || low.contains("/tests/") || low.contains("/__tests__/") || low.contains("_test.") || low.contains(".test.") || low.contains(".spec.") || low.rsplit('/').next().map_or(false, |f| f.starts_with("test_"))
}

/// Locate an optional local Graphify graph.json artifact in the workspace (zero Python runtime required).
pub fn find_graphify_artifact() -> Option<String> {
    ["graphify-out/graph.json", ".terminal-only/graphify/graph.json", ".llm_harness/graphify/graph.json", "docs/graphify/graph.json"]
        .into_iter()
        .find(|p| os_path_isfile(p))
        .map(String::from)
}

/// Query a Graphify NetworkX node-link graph.json for nodes and edges related to `query`, preserving EXTRACTED/INFERRED/AMBIGUOUS provenance.
pub fn query_graphify_related(graph_val: &Value, query: &str, limit: usize) -> Vec<String> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let nodes = graph_val.get("nodes").and_then(Value::as_array).cloned().unwrap_or_default();
    let links = graph_val.get("links").or_else(|| graph_val.get("edges")).and_then(Value::as_array).cloned().unwrap_or_default();
    let mut by_id: Map<String, Value> = Map::new();
    let mut matched: std::collections::HashSet<String> = std::collections::HashSet::new();
    for n in &nodes {
        let id = n.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        if id.is_empty() { continue; }
        let hay = format!("{} {} {} {}", id, n.get("label").and_then(Value::as_str).unwrap_or(""), n.get("source_file").or_else(|| n.get("file")).and_then(Value::as_str).unwrap_or(""), n.get("summary").or_else(|| n.get("description")).and_then(Value::as_str).unwrap_or("")).to_ascii_lowercase();
        if q.split_whitespace().all(|tok| hay.contains(tok)) { matched.insert(id.clone()); }
        by_id.insert(id, n.clone());
    }
    let mut rows = Vec::new();
    for e in &links {
        let (src, dst) = (e.get("source").and_then(Value::as_str).unwrap_or(""), e.get("target").and_then(Value::as_str).unwrap_or(""));
        if !matched.contains(src) && !matched.contains(dst) { continue; }
        let (kind, conf) = classify_edge_evidence(e);
        let rel = e.get("relation").or_else(|| e.get("type")).and_then(Value::as_str).unwrap_or("related");
        let loc = e.get("source_location").or_else(|| by_id.get(dst).and_then(|n| n.get("source_file").or_else(|| n.get("file")))).and_then(Value::as_str).unwrap_or("");
        let loc_s = if loc.is_empty() { String::new() } else { format!(" ({loc})") };
        rows.push(format!("  {} {src} --[{rel}]--> {dst}{loc_s}", format_evidence_tag(kind, conf, Some("graphify"))));
        if rows.len() >= limit { break; }
    }
    if rows.is_empty() {
        for id in matched.into_iter().take(limit) {
            let loc = by_id.get(&id).and_then(|n| n.get("source_file").or_else(|| n.get("file"))).and_then(Value::as_str).unwrap_or("");
            let loc_s = if loc.is_empty() { String::new() } else { format!(" ({loc})") };
            rows.push(format!("  [DIRECT | graphify] node {id}{loc_s}"));
        }
    }
    rows
}

pub fn graph_status_report() {
    print("\n=== XREF: status (intelligence providers) ===");
    let g = load_json(&gv(&GRAPH_PATH), json!({}));
    let fresh = g.get("stamp").and_then(Value::as_str) == Some(workspace_stamp().as_str());
    match find_cbm() {
        Some(exe) => {
            print(&format!("  CODE_INTEL: cbm (installed: {exe})"));
            if g.get("project").map_or(false, truthy) {
                print(&format!("    index: {} | state: {}", format_index_meta(&g, unix_now_secs()), if fresh { "fresh" } else { "stale (will refresh on next @XREF)" }));
            } else {
                print("    index: not built yet (builds on first @XREF | callers|callees|impact|tests)");
            }
        }
        None => print("  CODE_INTEL: cbm (not installed; @XREF falls back to [TEXT-FALLBACK] whole-word search)"),
    }
    match find_graphify_artifact() {
        Some(path) => print(&format!("  KNOWLEDGE_INTEL: graphify artifact at /{path} (use '@XREF <topic> | related')")),
        None => print("  KNOWLEDGE_INTEL: none (optional: place Graphify graph.json at graphify-out/graph.json for '@XREF <topic> | related')"),
    }
}

pub fn graph_related(query: &str) {
    print(&format!("\n=== XREF: {} | related (knowledge graph) ===", query));
    let Some(path) = find_graphify_artifact() else {
        print("  -> [UNSUPPORTED] no Graphify graph.json found (checked graphify-out/graph.json, .terminal-only/graphify/graph.json, .llm_harness/graphify/graph.json, docs/graphify/graph.json).");
        return;
    };
    let val = load_json(&path, Value::Null);
    if !val.is_object() {
        print(&format!("  -> [GRAPH ERROR] could not parse Graphify artifact /{path}."));
        return;
    }
    let rows = query_graphify_related(&val, query, 30);
    if rows.is_empty() { print(&format!("  (no matching nodes or edges in /{path})")); } else { for r in rows { print(&r); } }
    print("  -> knowledge graph: DIRECT vs INFERRED/AMBIGUOUS are labelled; confirm in source before editing.");
}

/// Callers, callees, impact, tests, status, or related knowledge from the provider boundary; falls back to [TEXT-FALLBACK] when CBM cannot answer.
pub fn graph_xref(sym: &str, mode: &str) {
    if mode == "status" { return graph_status_report(); }
    if mode == "related" { return graph_related(sym); }
    let sym = sym.strip_suffix("()").unwrap_or(sym);
    let parts: Vec<&str> = SYM_SPLIT.split(sym).filter(|p| !p.is_empty()).collect();
    let leaf = parts.last().copied().unwrap_or(sym).to_string();
    // Comment (decision): leader PM-512: the header said '(code graph)' also over a text search, so the header waits until the answer's source is known
    let headed = std::cell::Cell::new(false);
    let head = |how: &str| {
        if !headed.replace(true) {
            print(&format!("\n=== XREF: {} | {} ({}) ===", sym, mode, how));
        }
    };
    let fallback = |reason: &str| {
        head("text search: the code graph is unavailable");
        print(&format!("  -> {} graph unavailable ({}); whole-word text matches below are NOT proven {}.", format_evidence_tag(EvidenceKind::TextFallback, None, None), reason, mode));
        if mode == "tests" {
            let mut hits = 0usize;
            for rel in repo_files(".") {
                if !is_test_path(&rel) { continue; }
                if let Ok(raw) = std::fs::read_to_string(&rel) {
                    for (i, l) in norm_nl(&raw).split('\n').enumerate() {
                        if super::readonly::word_occurs(l, &leaf) {
                            print(&format!("  {} /{}:{}: {}", format_evidence_tag(EvidenceKind::TextFallback, None, Some("test-file")), rel, i + 1, l.trim().chars().take(120).collect::<String>()));
                            hits += 1;
                            if hits >= 30 { break; }
                        }
                    }
                }
                if hits >= 30 { break; }
            }
            if hits == 0 { print("  (no test-file text matches; absence is not proof that no tests cover this symbol)"); }
        } else {
            xref_text(&leaf, false);
        }
    };
    let Some(exe) = find_cbm() else { return fallback("codebase-memory-mcp is not installed") };
    let (project, err) = ensure_graph_index(&exe, false);
    let Some(mut project) = project else { return fallback(&err.unwrap_or_default()) };
    let (direction, depth) = graph_mode(mode).unwrap_or_else(|| panic!("KeyError: '{}'", mode));
    let mut name = leaf.clone();
    for attempt in 0..2 {
        let depth_s = depth.to_string();
        let (rc, out, err) = run_cbm(&exe, &["trace_path", "--project", &project, "--function-name", &name, "--direction", direction, "--depth", &depth_s], 120);
        let Some(code) = rc else { return fallback(&format!("trace_path {}", err)) };
        let body = cbm_clean(&out);
        let data = if body.trim_start().starts_with('{') { cbm_json(&body) } else { None }.filter(|d| !d.is_empty());
        if let Some(d) = data.as_ref().filter(|d| d.get("status").and_then(Value::as_str) == Some("ambiguous")) {
            let sugg: Vec<Map<String, Value>> = d.get("suggestions").and_then(Value::as_array).map_or(Vec::new(), |a| a.iter().filter_map(|x| x.as_object().cloned()).collect());
            let keys: Vec<String> = parts[..parts.len().saturating_sub(1)].iter().map(|p| norm_key(p)).collect();
            let picks: Vec<&Map<String, Value>> = sugg.iter().filter(|x| !keys.is_empty() && keys.iter().all(|k| norm_key(&format!("{} {}", field(x, "qualified_name"), field(x, "file_path"))).contains(k.as_str()))).collect();
            if attempt == 0 && picks.len() == 1 && picks[0].get("qualified_name").map_or(false, truthy) {
                name = field(picks[0], "qualified_name");
                continue;
            }
            head("code graph");
            print(&format!("  [AMBIGUOUS] {} symbols are named {}:", sugg.len(), leaf));
            for x in &sugg {
                print(&format!("    {}  (/{})", field(x, "qualified_name").replace(&format!("{}.", project), ""), field(x, "file_path")));
            }
            print(&format!("  -> qualify it with its package, type or file, e.g. @XREF <package>.{} | {}", leaf, mode));
            return;
        }
        let lost = data.as_ref().map_or(false, |d| format!("{}{}", field(d, "error"), field(d, "message")).contains("not indexed"));
        if lost && attempt == 0 {
            let (p, e) = ensure_graph_index(&exe, true);
            let Some(p) = p else { return fallback(&e.unwrap_or_default()) };
            project = p;
            continue;
        }
        if let Some(d) = data.as_ref() {
            let status_ok = matches!(d.get("status"), None | Some(Value::Null)) || d.get("status").and_then(Value::as_str) == Some("ok");
            if d.get("error").map_or(false, truthy) || !status_ok {
                let said = [d.get("error"), d.get("message")].into_iter().flatten().find(|v| truthy(v)).map_or_else(|| Value::Object(d.clone()).to_string(), |v| v.as_str().map_or_else(|| v.to_string(), String::from));
                head("text search: the code graph is unavailable");
                print(&format!("  [GRAPH ERROR] {}", said));
                return fallback("the graph could not resolve this symbol");
            }
        }
        if code != 0 || body.is_empty() {
            let last = py_splitlines(&cbm_clean(&err)).last().map(|l| l.to_string()).unwrap_or_else(|| "no output".to_string());
            return fallback(&format!("trace_path exited {}: {}", code, last));
        }
        head("code graph");
        let cleaned_lines: Vec<String> = body.replace(&format!("{}.", project), "").split('\n').map(String::from).collect();
        if mode == "tests" {
            let test_lines: Vec<&String> = cleaned_lines.iter().filter(|l| is_test_path(l) || l.to_ascii_lowercase().contains("test_")).collect();
            if test_lines.is_empty() {
                print("  (no test callers reached in static call graph; check test files directly)");
            } else {
                for l in test_lines {
                    print(&format!("  {} {}", format_evidence_tag(EvidenceKind::Direct, None, Some("cbm")), l.trim()));
                }
            }
        } else {
            print(&format!("  {} static graph results:", format_evidence_tag(EvidenceKind::Direct, None, Some("cbm"))));
            print(&cleaned_lines.iter().map(|l| format!("  {}", l)).collect::<Vec<_>>().join("\n"));
        }
        if mode == "callers" {
            print_call_sites(&leaf);
        }
        print_coverage_note(None);
        print("  -> static call graph: confirm relations in source; an absent edge is NOT proof that no dependency exists.");
        return;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn cbm_text_matches_python() {
        let samples = json!(["level=info x\nreal line\nhint: y\n  Completed index (3s)\n\nlast", "noise\n{\"project\": \"p\",\n \"n\": 1}\ntrailer", "{\"a\": [1]}\n", "x\n[1, 2]\n{not json", "Hello::World.Foo_Bar-9"]);
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let code = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\nd = json.load(sys.stdin)\nprint(json.dumps([[h.cbm_clean(t), h.cbm_json(t), h.norm_key(t)] for t in d]))", root);
        let Ok(mut child) = Command::new("python3").arg("-c").arg(&code).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else { return };
        child.stdin.take().unwrap().write_all(samples.to_string().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let got: Vec<Value> = samples.as_array().unwrap().iter().map(|t| { let t = t.as_str().unwrap(); json!([cbm_clean(t), cbm_json(t), norm_key(t)]) }).collect();
        assert_eq!(Value::Array(got), want);
        assert_eq!(graph_mode("impact"), Some(("inbound", 5)));
        assert_eq!(graph_mode("tests"), Some(("inbound", 5)));
        assert!(is_xref_intel_mode("status") && is_xref_intel_mode("related") && !is_xref_intel_mode("bogus"));
    }

    #[test]
    fn evidence_classification_and_index_meta() {
        assert_eq!(classify_edge_evidence(&json!({"evidence": "EXTRACTED"})), (EvidenceKind::Direct, None));
        assert_eq!(classify_edge_evidence(&json!({"evidence": "INFERRED", "confidence": 0.82})), (EvidenceKind::Inferred, Some(0.82)));
        assert_eq!(classify_edge_evidence(&json!({"evidence": "AMBIGUOUS"})), (EvidenceKind::Ambiguous, None));
        assert_eq!(classify_edge_evidence(&json!({"type": "RUNTIME_CALL"})), (EvidenceKind::Runtime, None));
        assert_eq!(format_evidence_tag(EvidenceKind::Inferred, Some(0.82), Some("graphify")), "[INFERRED (0.82) | graphify]");
        let meta = format_index_meta(&json!({"provider": "cbm", "indexed_at": 1000, "gaps": {"a.rs": "partly parsed"}}), 1300);
        assert!(meta.contains("provider=cbm") && meta.contains("5m ago") && meta.contains("partial (1 source file(s)"));
        assert!(is_test_path("tests/desk_test.py") && is_test_path("src/foo_test.rs") && !is_test_path("src/foo.rs"));
    }

    #[test]
    fn graphify_related_reads_nodes_and_edges_with_provenance() {
        let g = json!({
            "nodes": [
                {"id": "auth.validate_token", "source_file": "src/auth.rs"},
                {"id": "docs/auth-adr.md", "source_file": "docs/auth-adr.md"}
            ],
            "links": [
                {"source": "auth.validate_token", "target": "docs/auth-adr.md", "relation": "documented_by", "evidence": "INFERRED", "confidence": 0.85}
            ]
        });
        let rows = query_graphify_related(&g, "validate_token", 10);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].contains("[INFERRED (0.85) | graphify]") && rows[0].contains("docs/auth-adr.md"));
    }

    #[test]
    fn a_failed_index_is_told_truthfully_and_not_retried_for_an_unchanged_checkout() {
        let crash = "index worker ended with crash (exit=-1073741819, signal=0); inspect log: C:/Users/u/.cache/codebase-memory-mcp/logs/.worker-log-9e46db";
        assert!(!cache_hint_due(crash), "a path under .cache is no talk about the cache");
        assert!(cache_hint_due("cannot open the cache database: another process uses it"));
        assert_eq!(cbm_log_path(crash).as_deref(), Some("C:/Users/u/.cache/codebase-memory-mcp/logs/.worker-log-9e46db"));
        assert_eq!(cbm_log_path("no file here"), None);
        let g = json!({"project": "p", "failed_stamp": "s1", "failed_at": 1000.0, "failed_why": "index_repository failed: x"});
        assert_eq!(failed_before(&g, "s1", 1000.0 + 60.0).as_deref(), Some("index_repository failed: x"), "the same checkout falls back at once");
        assert_eq!(failed_before(&g, "s2", 1060.0), None, "a changed checkout is indexed again");
        assert_eq!(failed_before(&g, "s1", 1000.0 + FAILED_RETRY_S + 1.0), None, "and so is an old failure");
    }

    #[test]
    fn every_index_run_is_kept_with_its_span_folder_and_exit() {
        let f = std::env::temp_dir().join(format!("cbm-runs-{}.jsonl", std::process::id()));
        let p = f.to_string_lossy().into_owned();
        let _ = std::fs::remove_file(&f);
        record_index_run(&p, &index_run_line(10.0, 30.0, "/a", Some(-1073741819)));
        record_index_run(&p, &index_run_line(20.0, 25.0, "/b", None));
        let rows: Vec<Value> = std::fs::read_to_string(&f).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0]["folder"].as_str(), rows[0]["exit"].as_i64()), (Some("/a"), Some(-1073741819)));
        assert!(rows[1]["exit"].is_null() && rows[1]["start"].as_f64() < rows[0]["end"].as_f64(), "an overlap reads straight off the spans");
        for i in 0..520 {
            record_index_run(&p, &index_run_line(i as f64, i as f64, "/c", Some(0)));
        }
        assert_eq!(std::fs::read_to_string(&f).unwrap().lines().count(), 500);
        let _ = std::fs::remove_file(&f);
    }
}
