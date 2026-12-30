// /llm_harness/rust/crates/harness-core/src/engine/r2/deskreview.rs
// harness.py 10388-10727: a script's not-applied state and gray rows, colouring harness output for the desk, a queued item's summary, the review recommendation, the --trust review listing with its one-key choices, and @DESK <harness options>.

use super::desk::*;
use super::deskact::*;
use super::deskfeed::*;
use super::deskguard::*;
use super::deskopen::*;
use super::deskproxy::*;
use super::deskview::code_lines;
use super::pyutil::*;
use super::scopes::*;
use super::stubs::*;
use crate::engine::common::*;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

fn re(p: &str) -> Regex {
    Regex::new(p).unwrap()
}

static ANSI_RE: LazyLock<Regex> = LazyLock::new(|| re(r"\x1b\[[0-9;?]*[A-Za-z]"));

fn cwd() -> String {
    std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Why a script's changes did not apply, from its output's scorecard, or None.
pub fn desk_not_applied(lines: &[String]) -> Option<String> {
    for l in lines {
        if let Some(m) = DESK_NOT_APPLIED_RE.captures(&ANSI_RE.replace_all(l, "")) {
            return Some(m[1].to_lowercase());
        }
    }
    None
}

/// A script's rows in gray, under a line saying its changes did not apply.
pub fn desk_gray(rows: &[String], why: &str) -> Vec<String> {
    // Comment (decision): the owner saw old hunks that never applied drawn in red and green like applied ones (2026-12-10); they show as stale gray
    let mut out = vec![paint(&format!("  NOT APPLIED ({why}): its changes are shown in gray"), "33")];
    out.extend(rows.iter().map(|r| paint(&ANSI_RE.replace_all(r, ""), "90")));
    out
}

struct ColorState {
    out: Vec<String>,
    probe_path: Option<String>,
    in_code: bool,
    buf: Vec<String>,
    toc_buf: Vec<(String, String)>,
}

impl ColorState {
    fn flush(&mut self) {
        if !self.buf.is_empty() {
            for cl in code_lines(&self.buf, self.probe_path.as_deref()) {
                self.out.push(format!("  {cl}"));
            }
            self.buf.clear();
        }
        if !self.toc_buf.is_empty() {
            // Comment (perf): batch all consecutive TOC lines into one code_lines call so a 500-line TOC lexes once (~5ms) instead of 500 separate Pygments runs (~3s)
            let sigs: Vec<String> = self.toc_buf.iter().map(|(_, s)| s.clone()).collect();
            let colored = code_lines(&sigs, self.probe_path.as_deref());
            for ((prefix, _), cl) in self.toc_buf.iter().zip(colored) {
                self.out.push(format!("{prefix}{cl}"));
            }
            self.toc_buf.clear();
        }
        self.in_code = false;
    }
}

static C_FILE: LazyLock<Regex> = LazyLock::new(|| re(r"^===\s*FILE:\s*(/\S+?)\s*\("));
static C_LINES: LazyLock<Regex> = LazyLock::new(|| re(r"^---\s*\[On-Disk Lines\b"));
static C_UNRES: LazyLock<Regex> = LazyLock::new(|| re(r"^---\s*\[(?:SCOPE NOT RESOLVED|Signature TOC)"));
static C_DASH: LazyLock<Regex> = LazyLock::new(|| re(r"^---\s*\["));
static C_TIME: LazyLock<Regex> = LazyLock::new(|| re(r"^\(\d+\.\d+s\)$"));
static C_TOC: LazyLock<Regex> = LazyLock::new(|| re(r"^(\s*)(L\d+:)(\s+)(.*)$"));

/// Colour harness output lines for the desk tab, syntax-highlighting @PROBE code blocks and Signature TOC blocks in batched code_lines calls.
pub fn desk_color_output(lines: &[String]) -> Vec<String> {
    let mut st = ColorState { out: vec![], probe_path: None, in_code: false, buf: vec![], toc_buf: vec![] };
    for raw in lines {
        let s = raw.trim();
        if let Some(m) = C_FILE.captures(s) {
            st.flush();
            st.probe_path = Some(m[1].to_string());
            st.out.push(paint_line(&format!("  {raw}")));
            continue;
        }
        if st.probe_path.is_some() && C_LINES.is_match(s) {
            st.flush();
            st.out.push(paint(&format!("  {raw}"), "2"));
            st.in_code = true;
            continue;
        }
        if st.probe_path.is_some() && C_UNRES.is_match(s) {
            st.flush();
            st.out.push(paint(&format!("  {raw}"), "33"));
            continue;
        }
        if st.in_code && (s.starts_with("===") || C_DASH.is_match(s) || C_TIME.is_match(s) || s.starts_with("[REVISIT] ")) {
            st.flush();
            if s.starts_with("===") {
                st.probe_path = None;
            }
            st.out.push(paint_line(&format!("  {raw}")));
            continue;
        }
        if st.in_code {
            st.buf.push(raw.clone());
        } else if st.probe_path.is_some() && !s.starts_with("===") {
            if let Some(m) = C_TOC.captures(raw) {
                st.toc_buf.push((format!("  {}{}{}", &m[1], paint(&m[2], "2;33"), &m[3]), m[4].to_string()));
                continue;
            }
            st.flush();
            st.out.push(paint_line(&format!("  {raw}")));
        } else {
            st.flush();
            if s.starts_with("===") {
                st.probe_path = None;
            }
            st.out.push(paint_line(&format!("  {raw}")));
        }
    }
    st.flush();
    st.out
}

/// A run the chat made itself, for the desk: its script's rows (gray when its changes did not apply) and its output rows.
pub fn desk_feed_rows(e: &Value) -> (Vec<String>, Vec<String>) {
    let o = vget(e, "output");
    let output = if truthy(o) { py_str(o) } else { String::new() };
    let outl: Vec<String> = output.split('\n').filter(|l| !l.trim().is_empty()).map(String::from).collect();
    let sc = vget(e, "script");
    let rows = desk_script_rows(&if truthy(sc) { py_str(sc) } else { String::new() });
    let rows = match desk_not_applied(&outl) {
        Some(bad) => desk_gray(&rows, &bad),
        None => rows,
    };
    (rows, desk_color_output(&outl))
}

/// The body of a script sent for the user's answer: gray once it was cancelled or ran without its changes applying.
// Comment (workaround): Python keys the gray copy (key, "gray") in the same dict; here it is key + "\0gray"
pub fn desk_ask_body(cache: &mut HashMap<String, Vec<String>>, key: &str, state: &str, item: &Value) -> Vec<String> {
    if !(state == "ran" || state == "cancelled") || truthy(vget(item, "argv")) {
        return cache[key].clone();
    }
    let gk = format!("{key}\0gray");
    if !cache.contains_key(&gk) {
        let bad = if state == "cancelled" { Some("cancelled".to_string()) } else { desk_not_applied(&desk_run_output(item)) };
        let v = match bad {
            Some(b) => desk_gray(&cache[key], &b),
            None => cache[key].clone(),
        };
        cache.insert(gk.clone(), v);
    }
    cache[&gk].clone()
}

static S_PATHS: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^\s*@(?:FILE|NEW_FILE|TEXT_REPLACE|DELETE_FILE|RENAME)\s+(\S+)"));
static S_RUNS: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^\s*@RUN(?:_BLOCK|_ALWAYS)?\b(.*)$"));
static S_COMMIT: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^\s*@GIT_COMMIT\b"));
static S_PUSH: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^\s*@GIT_PUSH\b"));

static S_WORDS: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^\s*@([A-Z][A-Z0-9_]*)[ \t]*(.*)$"));
// Comment (invariant): only directives that change nothing outside this chat's own record, or that desk_item_summary names by itself, are listed; any other word is named in the title, so a new directive never hides behind 'reads only'
const S_QUIET: [&str; 38] = [
    "SESSION", "WORKSPACE", "DESK", "SCRIPT", "PART", "SCOPE", "PROBE", "GREP", "FIND", "XREF", "LIST_DIR", "LIST_RECURSIVE", "HELP", "MORE", "PING", "MSG_ACK", "KB", "SESSIONS", "HISTORY", "CONTEXT",
    "CONTRACTS", "RULES", "NOTE_LIST", "L1_REFRESH", "GIT_STATUS", "GIT_COMPARE", "GIT_COMMIT", "GIT_PUSH", "FILE", "HUNK", "NEW_FILE", "TEXT_REPLACE", "DELETE_FILE", "RENAME", "RUN", "RUN_BLOCK", "RUN_ALWAYS", "PLAYBOOK",
];

/// What a script does beyond its edits, commands, commits and push, in words: merges, files handed over, messages, sessions.
// Comment (decision): owner 2026-12-24: handing two files to another chat showed as 'reads only', and a merge into main with its push as 'a push', so they had to trust the chat's words over the tab's
fn script_acts(script: &str) -> Vec<String> {
    let mut acts: Vec<String> = vec![];
    for m in S_WORDS.captures_iter(script) {
        let (word, rest) = (&m[1], m[2].trim());
        if S_QUIET.contains(&word) || word.starts_with("END_") {
            continue;
        }
        let parts: Vec<&str> = rest.split('|').map(|p| p.trim()).collect();
        let who = parts[0];
        let act = match word {
            "GIT_MERGE" => format!("merges {who}"),
            "GIT_PULL" => "pulls from the remote".to_string(),
            "DELEGATE" => format!("hands {} to {who}", cprefix(parts.get(1).copied().unwrap_or("files"), 90)),
            "SPLIT" => format!("sets up session {who}"),
            "MESSAGE" => format!("messages {who}"),
            _ => format!("@{word} {}", cprefix(who, 40)).trim_end().to_string(),
        };
        if !acts.contains(&act) {
            acts.push(act);
        }
    }
    let n = acts.len();
    if n > 4 {
        acts.truncate(4);
        acts.push(format!("{} more", n - 4));
    }
    acts
}

/// A queued item in a few words, for the desk tab's title and bar.
pub fn desk_item_summary(item: &Value) -> String {
    // Comment (decision): the owner could not tell which script waited before answering y, as the bar named only its id (2026-12-10)
    if truthy(vget(item, "argv")) {
        return format!("the harness command {}", strs(vget(item, "argv")).join(" "));
    }
    let sc = vget(item, "script");
    let script = if truthy(sc) { py_str(sc) } else { String::new() };
    let first = splitlines(&script).into_iter().find(|l| l.trim().starts_with("@SESSION")).unwrap_or_default();
    let parts: Vec<&str> = first.split('|').map(|p| p.trim()).collect();
    let aim = if parts.len() > 1 { parts[1] } else { "" };
    let mut paths: Vec<String> = vec![];
    for m in S_PATHS.captures_iter(&script) {
        if !paths.iter().any(|p| p == &m[1]) {
            paths.push(m[1].to_string());
        }
    }
    let runs: Vec<String> = S_RUNS.captures_iter(&script).map(|m| m[1].trim().to_string()).collect();
    let mut bits = vec![];
    if !paths.is_empty() {
        let n = paths.len();
        bits.push(format!("edits {}{}", paths[..n.min(3)].join(", "), if n > 3 { format!(" and {} more", n - 3) } else { String::new() }));
    }
    if !runs.is_empty() {
        let r0 = if runs[0].is_empty() { "a block of commands" } else { runs[0].as_str() };
        bits.push(format!("runs {}{}", cprefix(r0, 50), if runs.len() > 1 { format!(" and {} more", runs.len() - 1) } else { String::new() }));
    }
    let n = S_COMMIT.find_iter(&script).count();
    if n > 0 {
        bits.push(format!("{n} commit(s)"));
    }
    bits.extend(script_acts(&script));
    if S_PUSH.is_match(&script) {
        bits.push("a push".to_string());
    }
    let body = if bits.is_empty() { "reads only".to_string() } else { bits.join("; ") };
    format!("{}{}", if aim.is_empty() { String::new() } else { format!("'{aim}': ") }, body)
}

pub const REVIEW_RECOMMEND_KEYS: [&str; 4] = ["k", "c", "p", "d"];

static RECOMMEND_RE: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)^\s*--recommend\s+(\S+)\s*(?:\|\s*(.*))?$"));

/// '--recommend <k|c|p|d> | <why>' -> (key, why), or None when it is not one of the review's single-key answers.
pub fn parse_recommend(args: &str) -> Option<(String, String)> {
    let m = RECOMMEND_RE.captures(args)?;
    let k = m[1].to_lowercase();
    if !REVIEW_RECOMMEND_KEYS.contains(&k.as_str()) {
        return None;
    }
    Some((k, m.get(2).map(|g| g.as_str().trim().to_string()).unwrap_or_default()))
}

pub fn recommend_path() -> String {
    join(&[&home_dir(), "review_recommend.json"])
}

pub fn branch_head(branch: &str) -> String {
    let r = format!("refs/heads/{branch}");
    let (rc, out, _) = run_git(&["rev-parse", "--verify", "-q", &r]);
    if rc == 0 { out.trim().to_string() } else { String::new() }
}

/// Keep the chat's recommended answer for one checkpoint branch and the commit it was given for.
pub fn save_recommendation(tkey: &str, branch: &str, rkey: &str, why: &str, session: &str, head: &str) {
    let mut data = load_json(Path::new(&recommend_path()), json!({}));
    if !data.is_object() || !truthy(&data) {
        data = json!({});
    }
    data[tkey] = json!({"branch": branch, "key": rkey, "why": why, "session": session, "at": now(), "head": head});
    makedirs(&home_dir());
    let _ = save_json(Path::new(&recommend_path()), &data);
}

pub fn review_recommendation(tkey: &str, branch: &str) -> Option<Value> {
    let data = load_json(Path::new(&recommend_path()), json!({}));
    let rec = vget(&data, tkey).clone();
    if vget(&rec, "branch").as_str() != Some(branch) || !vget(&rec, "key").as_str().map(|k| REVIEW_RECOMMEND_KEYS.contains(&k)).unwrap_or(false) {
        return None;
    }
    // Comment (invariant): a recommendation is for the commits the chat had made when it gave it; one saved before a later commit would show under work it never saw
    let head = branch_head(branch);
    let rh = vget(&rec, "head");
    if !truthy(rh) || rh.as_str() == Some(head.as_str()) {
        return Some(rec);
    }
    // Comment (decision): the harness's own commits (notes, tokens; the changelog, trees and backlog it commits as shared files) land after the chat's commit; work the chat saw is unchanged, so its recommendation still holds. Without the shared files here, two reviews on 2026-12-22 showed no recommendation though the chat had given one
    let rhs = py_str(rh);
    let (rc, names, _) = run_git(&["diff", "--name-only", &rhs, &head]);
    let names: Vec<&str> = names.split_whitespace().collect();
    if rc == 0 && !names.is_empty() && names.iter().all(|n| crate::storage::in_memory_dir(n) || super::scopes::is_shared_file(n)) { Some(rec) } else { None }
}

/// What a waiting review shows, as a fingerprint: the branch's commit and the saved recommendations, so the tab draws it again when either changes.
pub fn review_stamp(ws: &str) -> String {
    let rec = std::fs::metadata(recommend_path()).ok().and_then(|m| Some((m.len(), m.modified().ok()?)));
    format!("{} {rec:?}", git_head_stamp(ws))
}

/// @DESK --recommend <k|c|p|d> | <why>: the chat says which answer it recommends for the waiting --trust review. Nothing is queued.
pub fn desk_recommend(p: &Value, args: &str) -> bool {
    // Comment (decision): the owner pressed p (push) out of habit on a checkpoint that should only have been kept (2026-12-13), and asked for the AI's recommended option under the review's key guide
    let Some((key, why)) = parse_recommend(args) else {
        print(&format!("  [REFUSED] @DESK {args}: write '@DESK --recommend <k|c|p|d> | <why>' (k keep, c keep and go on trusting, p keep and push, d discard). Nothing changed."));
        return false;
    };
    let td = load_json(Path::new(&trust_path()), json!({}));
    let cp = vget(vget(&td, &trust_key()), "checkpoint").clone();
    if !truthy(&cp) {
        print("  [REFUSED] @DESK --recommend: this project has no checkpoint to review. Nothing changed.");
        return false;
    }
    let branch = py_str(vget(&cp, "branch"));
    let head = branch_head(&branch);
    // Comment (workaround): the owner answered a review before the chat's '@DESK --recommend' arrived; that script waited for the keep, then saved its words on the new, still empty checkpoint, and the next review showed them under different work (three times, 2026-12-14)
    if head.is_empty() || vget(&cp, "base_sha").as_str() == Some(head.as_str()) {
        print(&format!("  [NOT RECOMMENDED] {branch} has no commit to review yet: the review this was meant for has ended (the user already answered it), so nothing was saved; recommend again after your next commit"));
        return false;
    }
    save_recommendation(&trust_key(), &branch, &key, &why, &vtext(vget(p, "session")), &head);
    // Comment (invariant): the line below tells the chat the review shows its words, so the review is opened when none waits
    // Comment (order): a script that only recommends ends before the run sets its session, and the review's tab is named after it
    crate::engine::r1::stubs::CURRENT_SESSION.lock().unwrap().get_or_insert_with(|| vtext(vget(p, "session")));
    super::deskopen::desk_review_asked();
    print(&format!("  [RECOMMENDED] the review of {} now shows '{}' as your recommendation{}; the user still chooses", branch, key, if why.is_empty() { String::new() } else { format!(": {why}") }));
    true
}

static ASK_RECOMMEND_RE: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)^\s*--recommend\s+([ynkcpdYNKCPD])\s*\|\s*(\S.*)$"));
/// Set once a request of this script took its y or n recommendation, so the script's end can say when none did.
static REC_USED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The line for a y or n recommendation that no request of this script took, or None.
// Comment (decision): owner 2026-12-29: '@DESK --recommend' beside @SESSION_NAME or '@GIT_HOLDER take' showed under no question and the chat was not told; the chat now hears it in one line, and the rest of the script still runs
pub fn unused_recommendation_note(p: &Value) -> Option<String> {
    let (k, why) = fitting_recommendation(p, false)?;
    if REC_USED.load(std::sync::atomic::Ordering::SeqCst) {
        return None;
    }
    Some(format!("  [NOT RECOMMENDED] '@DESK --recommend {k} | {why}' fits no request of this script that asks the user y or n, so no question in the desk tab shows it (a review takes k, c, p or d); the rest of the script ran as sent"))
}

/// Whether a review's listing holds nothing to answer: no commit on the checkpoint, nothing uncommitted and no earlier trusted work.
pub fn review_listing_empty(text: &str) -> bool {
    text.lines().any(|l| l.trim() == "(no commits yet)") && !text.contains("uncommitted, in no commit yet") && !text.contains("EARLIER TRUSTED WORK")
}
/// Set once this script's review recommendation is saved ahead of its own line, so that line does not save it again.
static RECOMMENDED_AHEAD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The answer this script recommends for what it asks the user: (key, why) of its '@DESK --recommend' line, or None when it has none or gives no reason.
pub fn script_recommendation(p: &Value) -> Option<(String, String)> {
    strs(vget(p, "desk_cmds")).iter().find_map(|a| ASK_RECOMMEND_RE.captures(a).map(|m| (m[1].to_lowercase(), m[2].trim().to_string())))
}

/// The script's recommendation whose key answers this kind of request: k, c, p or d for a review, y or n for anything else; one script may hold a request of each kind, each with its own line.
pub fn fitting_recommendation(p: &Value, review: bool) -> Option<(String, String)> {
    strs(vget(p, "desk_cmds")).iter().filter_map(|a| ASK_RECOMMEND_RE.captures(a).map(|m| (m[1].to_lowercase(), m[2].trim().to_string()))).find(|(k, _)| REVIEW_RECOMMEND_KEYS.contains(&k.as_str()) == review)
}

/// The y or n recommendation written for one request of the script (its @DESK line without '@DESK', '' for the script itself): the nearest line before it, or after it in a script that puts each recommendation behind its request.
// Comment (decision): 2026-12-28: a merge and a push in one script both showed the merge's reason, since every request read the script's first recommendation
pub fn recommendation_for(p: &Value, request: &str) -> Option<(String, String)> {
    let order = strs(vget(p, "desk_order"));
    let rec = |a: &String| ASK_RECOMMEND_RE.captures(a).map(|m| (m[1].to_lowercase(), m[2].trim().to_string())).filter(|(k, _)| !REVIEW_RECOMMEND_KEYS.contains(&k.as_str()));
    let found = order.iter().position(|a| a == request).and_then(|at| {
        let before = order[..at].iter().rev().find_map(rec);
        let after = order[at + 1..].iter().find_map(rec);
        if order.first().is_some_and(|a| a.starts_with("--recommend")) { before.or(after) } else { after.or(before) }
    });
    let found = found.or_else(|| fitting_recommendation(p, false));
    if found.is_some() {
        REC_USED.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    found
}

/// Refuse a request to the user that does not say which key the chat recommends and why; nothing is queued then. -> True when it was refused.
// Comment (decision): owner 2026-12-24: a --trust review sent with '@DESK --trust review' and a pull sent with '@DESK' both reached the tab with no recommendation, since only a commit or a merge asked for one; every way into the desk tab now goes through this one check
pub fn desk_unrecommended(p: &Value, what: &str, review: bool) -> bool {
    if fitting_recommendation(p, review).is_some() {
        return false;
    }
    if review {
        let all = load_json(Path::new(&trust_path()), json!({}));
        let cp = vget(vget(&all, &trust_key()), "checkpoint").clone();
        // Comment (decision): a recommendation saved earlier counts only when this script gives none; a wrong key in the script itself is a mistake to correct, never covered up by the saved one
        if !truthy(&cp) || (script_recommendation(p).is_none() && review_recommendation(&trust_key(), &py_str(vget(&cp, "branch"))).is_some()) {
            return false;
        }
    }
    let (keys, means) = if review { ("k|c|p|d", "k keep, c keep and go on trusting, p keep and push, d discard") } else { ("y|n", "y run it, n leave it") };
    print(&format!("  [DESK REFUSED] {what} would ask the user without saying which key you recommend, so nothing was sent and they saw nothing: add the line '@DESK --recommend <{keys}> | <why>' ({means}) to the same script and send it again"));
    true
}

/// Save this script's recommendation for the review it asks for, before the review opens, whatever the order of its lines.
pub fn recommend_ahead(p: &Value) {
    if let Some((k, why)) = fitting_recommendation(p, true) {
        if !RECOMMENDED_AHEAD.swap(true, std::sync::atomic::Ordering::SeqCst) {
            desk_recommend(p, &format!("--recommend {k} | {why}"));
        }
    }
}

/// Keep the recommended answer on a queued request, so the tab shows it beside the keys.
pub fn keep_recommendation(item: &mut Value, p: &Value, request: &str) {
    if let Some((k, why)) = recommendation_for(p, request) {
        item["recommend"] = json!({"key": k, "why": why});
        let _ = save_json(Path::new(&desk_item_path(item)), item);
    }
}

/// True for a queued --trust review, whose choices the desk tab takes as single keys.
pub fn desk_is_review(item: &Value) -> bool {
    let a = strs(vget(item, "argv"));
    a.len() >= 2 && a[0] == "--trust" && a[1] == "review"
}

/// How long after its last change an uncommitted edit counts as a chat's work in progress.
const EDIT_FRESH_S: f64 = 900.0;

/// The files that make a keep of this folder's review be refused now, in words: changed and not committed, though the reviewed commits touch them too. None once nothing stands in the way, or the edits are too old for a chat still at work.
// Comment (decision): owner 2026-12-23: a p was taken and then refused because the chat had begun its next edit; the same condition as checkpoint_act's refusal now keeps the review queued until the chat commits. Edits older than EDIT_FRESH_S let it wait for the user again, since a chat that stopped halfway would otherwise leave them no way to press d
pub fn review_held(ws: &str, t: f64) -> Option<String> {
    let trust = load_json(Path::new(&trust_path()), json!({}));
    let cp = vget(vget(&trust, &norm_real_path(ws)), "checkpoint").clone();
    let (base, br) = (vtext(vget(&cp, "base_branch")), vtext(vget(&cp, "branch")));
    if base.is_empty() || br.is_empty() {
        return None;
    }
    let names = |args: &[&str]| -> Vec<String> {
        let (rc, out, _) = run_git(&[&["-C", ws, "diff", "--name-only", "--relative"], args].concat());
        if rc == 0 { out.lines().map(|l| l.trim().trim_matches('"').to_string()).filter(|l| !l.is_empty()).collect() } else { vec![] }
    };
    let edited: Vec<String> = names(&["HEAD"]).into_iter().filter(|f| !crate::storage::in_memory_dir(f)).collect();
    if edited.is_empty() {
        return None;
    }
    let touched = names(&[&format!("{base}...{br}")]);
    let hit: Vec<&String> = edited.iter().filter(|f| touched.contains(f)).collect();
    let fresh = |f: &str| std::fs::metadata(Path::new(ws).join(f)).and_then(|m| m.modified()).ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).is_some_and(|m| t - m.as_secs_f64() < EDIT_FRESH_S);
    if !hit.iter().any(|f| fresh(f)) {
        return None;
    }
    let first = hit[0].rsplit('/').next().unwrap_or("");
    Some(format!("the chat's unfinished edits to {first}{}", if hit.len() > 1 { format!(" and {} more", hit.len() - 1) } else { String::new() }))
}


pub const DESK_REVIEW_KEYS: [&str; 7] = ["k", "c", "p", "d", "r", "m", "x"];
pub static DESK_REC: LazyLock<Mutex<HashMap<String, Option<(String, String)>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// The bottom bar's words for a waiting review: its keys, and the chat's recommended one when it gave one.
pub fn desk_review_hint(item: &Value) -> String {
    // Comment (decision): the owner asked for the recommendation in the bottom bar too (2026-12-13), the line the eye lands on before pressing a key
    let rec = match DESK_REC.lock().unwrap().get(&py_str(vget(item, "id"))) {
        Some(Some(r)) => format!(" | THE CHAT RECOMMENDS {}", r.0),
        Some(None) => " | the chat gave no recommendation".to_string(),
        None => String::new(),
    };
    format!("k, c, p or d answers it here, y opens the whole review{rec}")
}

/// The keys that answer a request and what each does: the bottom bar shows them for the one waiting, a queued one shows them greyed out.
pub fn desk_keys_hint(item: &Value) -> String {
    if desk_is_review(item) {
        return format!("{} | n cancels it", desk_review_hint(item));
    }
    let rec = vget(item, "recommend");
    let said = if truthy(rec) { format!(" | THE CHAT RECOMMENDS {}: {}", py_str(vget(rec, "key")), py_str(vget(rec, "why")).chars().take(120).collect::<String>()) } else { String::new() };
    format!("y runs it as you | n cancels it{said}")
}

static CHOOSE_RE: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)to choose: (.*)$"));
static CHOICE_KEY_RE: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:[kcpd]|[rmx] b?<n>) "));

/// The choices a listing-only --trust review names on its 'to choose:' line, as (key, what) pairs.
pub fn desk_review_choices(text: &str) -> Vec<(String, String)> {
    let Some(m) = CHOOSE_RE.captures(text) else { return vec![] };
    let line = m[1].trim();
    // Comment (constraint): a choice's own text holds a semicolon ('discard it (back to main; the work stays on ...)'), so the line splits only where a choice key follows
    // Comment (workaround): Rust's regex has no lookahead, so each '; ' is checked against the key pattern by hand
    let mut parts = vec![];
    let mut start = 0;
    let mut from = 0;
    while let Some(off) = line[from..].find("; ") {
        let at = from + off;
        if CHOICE_KEY_RE.is_match(&line[at + 2..]) {
            parts.push(&line[start..at]);
            start = at + 2;
        }
        from = at + 2;
    }
    parts.push(&line[start..]);
    parts.iter().map(|part| {
        let words: Vec<&str> = part.split(' ').collect();
        let n = if words.len() > 1 && (words[1] == "<n>" || words[1] == "b<n>") { 2 } else { 1 };
        (words[..n.min(words.len())].join(" "), words[n.min(words.len())..].join(" "))
    }).collect()
}

/// Fast, zero-subprocess fingerprint of a git repo's current HEAD (branch + commit SHA) so a waiting --trust review reloads whenever a new commit lands.
pub fn git_head_stamp(ws: &str) -> String {
    let rd = |p: &Path| std::fs::read(p).map(|b| String::from_utf8_lossy(&b).trim().to_string());
    let go = || -> std::io::Result<String> {
        let mut gd = PathBuf::from(ws).join(".git");
        if gd.is_file() {
            let txt = rd(&gd)?;
            if let Some(rest) = txt.strip_prefix("gitdir:") {
                gd = PathBuf::from(ws).join(rest.trim());
            }
        }
        let head_p = gd.join("HEAD");
        if !head_p.is_file() {
            return Ok(String::new());
        }
        let head = rd(&head_p)?;
        if let Some(r) = head.strip_prefix("ref:") {
            let r = r.trim();
            let mut ref_p = gd.clone();
            for seg in r.split('/') {
                ref_p.push(seg);
            }
            if ref_p.is_file() {
                return Ok(format!("{}:{}", r, rd(&ref_p)?));
            }
            let pk = gd.join("packed-refs");
            if pk.is_file() {
                for ln in String::from_utf8_lossy(&std::fs::read(&pk)?).lines() {
                    let parts: Vec<&str> = ln.split_whitespace().collect();
                    if parts.len() == 2 && parts[1] == r {
                        return Ok(format!("{}:{}", r, parts[0]));
                    }
                }
            }
        }
        Ok(head)
    };
    go().unwrap_or_default()
}

static REC_LINE_RE: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*RECOMMENDED by chat (\S*): (\S+) \| ?(.*)$"));

/// A waiting --trust review in the desk tab: its listing, made by a run that only lists, and the keys that answer it right there.
pub fn desk_review_rows(item: &Value) -> Vec<String> {
    // Comment (decision): the owner found y and then p at the review's own prompt one step too many (2026-12-10); the tab lists the review itself and takes the choice as one key
    let w = vget(item, "ws");
    let ws = if truthy(w) { py_str(w) } else { cwd() };
    let mut env: HashMap<String, String> = std::env::vars().filter(|(k, _)| !DESK_AGENT_ENV.contains(&k.as_str())).collect();
    for (k, v) in [("LLM_HARNESS_NO_PROMPT", "1"), ("LLM_HARNESS_NO_COPY", "1"), ("LLM_HARNESS_NO_RECORD", "1"), ("PYTHONIOENCODING", "utf-8")] {
        env.insert(k.into(), v.into());
    }
    let args = [engine_cmd(), vec!["--workspace".into(), ws.clone(), "--trust".into(), "review".into()]].concat();
    // Comment (workaround): the error text imitates Python's TimeoutExpired; an OSError shows Rust's io::Error text
    let text = match run_merged_in(&args, 60.0, Some(&env), Some(&ws)) {
        Ok(Some((_, out))) => String::from_utf8_lossy(&out).into_owned(),
        Ok(None) => {
            let e = format!("Command '[{}]' timed out after 60 seconds", args.iter().map(|a| py_repr(a)).collect::<Vec<_>>().join(", "));
            return vec![paint(&format!("  (the review could not be listed here: {e}; y runs it and asks at this console)"), "33")];
        }
        Err(e) => return vec![paint(&format!("  (the review could not be listed here: {e}; y runs it and asks at this console)"), "33")],
    };
    // Comment (decision): owner 2026-12-29: a review queued while the owner answered another one showed "(no commits yet)" after that answer covered its work; it leaves the tab by itself, and one that holds a commit never does
    if review_listing_empty(&text.replace('\r', "")) {
        let _ = save_json(Path::new(&super::desk::desk_result_path(item)), &json!({"state": "empty", "at": now()}));
        return vec![paint("  nothing is left in this review (another answer covered it), so it leaves the tab", "2")];
    }
    let mut rows = vec![];
    let mut rec: Option<(String, String)> = None;
    for line in splitlines(&text.replace('\r', "")) {
        if line.contains("to choose:") || line.starts_with("=== THIS SESSION") {
            break;
        }
        if let Some(m) = REC_LINE_RE.captures(&line) {
            rec = Some((m[2].to_string(), m[3].trim().to_string()));
            continue;
        }
        if !line.trim().is_empty() && !line.starts_with("===") {
            rows.push(paint_line(&format!("  {line}")));
        }
    }
    let choices = desk_review_choices(&text);
    if choices.is_empty() {
        rows.push(paint("  (nothing to choose here: y runs the review, n drops it)", "2"));
        return rows;
    }
    rows.push(paint("  ANSWER HERE WITH ONE KEY (no y first):", "1;33"));
    if let Some((k, why)) = &rec {
        rows.push(paint(&format!("  the chat recommends {}{}", k, if why.is_empty() { String::new() } else { format!(": {why}") }), "1;33"));
    } else {
        rows.push(paint("  the chat gave no recommendation for this work", "2"));
    }
    DESK_REC.lock().unwrap().insert(py_str(vget(item, "id")), rec.clone());
    for (k, what) in choices {
        let mark = rec.as_ref().map(|r| r.0 == k).unwrap_or(false);
        rows.push(paint(&format!("    {:<6} {}{}{}", k, what, if k.contains(' ') { "  (asks for the number)" } else { "" }, if mark { "   <- recommended" } else { "" }), if mark { "1;33" } else { "1;36" }));
    }
    rows.push(paint("    y      the whole review at this console, as before; n drops it", "2"));
    rows
}

/// @DESK <harness options>: a harness command the chat used to hand the user opens in its desk tab, where the user runs it as them with y. -> True when it went there.
pub fn desk_send_cmd(p: &mut Value, args: &str) -> bool {
    // Comment (constraint): shlex.split defaults to posix=True, which strips backslashes from Windows paths like E:\Work\Me\llm_harness (backlog 2026-12-13); posix=False on Windows keeps backslashes and we strip matching outer quotes
    let (argv, err) = match shlex_split(args, !cfg!(windows)) {
        Ok(raw) => (raw.into_iter().map(|a| {
            let c: Vec<char> = a.chars().collect();
            if cfg!(windows) && c.len() >= 2 && c[0] == c[c.len() - 1] && (c[0] == '\'' || c[0] == '"') { c[1..c.len() - 1].iter().collect() } else { a }
        }).collect::<Vec<String>>(), String::new()),
        Err(e) => (vec![], e),
    };
    if argv.first().map(|a| a == "--recommend").unwrap_or(false) {
        // Comment (order): y or n goes with this script's own request, which reads it from the script (fitting_recommendation), so there is nothing to do here
        if parse_recommend(args).is_none() && ASK_RECOMMEND_RE.is_match(args) || RECOMMENDED_AHEAD.load(std::sync::atomic::Ordering::SeqCst) {
            return true;
        }
        return desk_recommend(p, args);
    }
    let shell = if cfg!(windows) { "powershell" } else { "sh" };
    if !err.is_empty() || argv.is_empty() || !argv[0].starts_with("--") || argv.iter().any(|a| { let k = a.split('=').next().unwrap_or(""); k == "--workspace" || k == "--desk" }) {
        print(&format!("  [REFUSED] @DESK {}: give the harness's own options, starting with -- and without --workspace (the desk adds this project){}. Nothing was sent.", args, if err.is_empty() { String::new() } else { format!(": {err}") }));
        return false;
    }
    let session = vtext(vget(p, "session"));
    // Comment (order): a role change the harness would refuse after the user's y (a leader that still holds files) is refused here, so the question never reaches the desk tab
    if argv[0] == "--session-role" {
        if let Some(pb) = crate::engine::r3::roles::desk_session_role_problem(&argv, &session) {
            print(&format!("  [REFUSED] @DESK {args}: {pb}. Nothing was sent and the user was not asked."));
            return false;
        }
    }
    if session.is_empty() || !desk_available() {
        print(&format!("  [REFUSED] @DESK {}: no desk tab here (it needs Windows): hand the user the ready command {} --workspace '{}' {}", args, harness_call(shell), cwd(), args));
        return false;
    }
    let review = argv.len() >= 2 && argv[0] == "--trust" && argv[1] == "review";
    // Comment (decision): the work mode is a choice only the user can make, so the chat's @WORK_MODE line asks it without recommending
    if argv[0] != "--work-mode" && desk_unrecommended(p, &format!("'@DESK {args}'"), review) {
        return false;
    }
    if review {
        recommend_ahead(p);
    }
    name_session(p);
    let ws = cwd();
    makedirs(&desk_dir());
    // Comment (order): verify/open the desk tab before queuing a fresh command item so an older-stamp tab cannot grab it during desk_open()'s restart wait
    let opened = desk_open(&session, &ws).map(|v| truthy(&v)).unwrap_or(false);
    let rec = load_json(Path::new(&desk_tab_path(&session)), json!({}));
    if !opened && desk_tab_alive(if rec.is_object() { &rec } else { &Value::Null }) {
        print(&format!("  [REFUSED] @DESK {}: no desk tab could open: hand the user the ready command {} --workspace '{}' {}", args, harness_call(shell), ws, args));
        return false;
    }
    let existing = desk_queued_same(&session, &format!("@DESK {args}"));
    let mut item = match existing {
        Some(i) => {
            print(&desk_same_note(&i));
            i
        }
        None => desk_cmd_item(&session, &ws, &json!(argv), args),
    };
    let mut item = item;
    if !review {
        keep_recommendation(&mut item, p, args.trim());
    }
    if !opened && vget(&item, "unseen").as_bool() != Some(true) {
        item["unseen"] = json!(true);
        let _ = save_json(Path::new(&desk_item_path(&item)), &item);
    }
    if crate::engine::r2::deskguard::desk_waits_unseen(&item, &session, &ws, &format!("the harness command '{args}'")) {
        return true;
    }
    print(&format!("  [DESK] the harness command '{args}' went to the tab 'chat {session}' of this project's desk window; the user runs it there with y (or cancels with n) and answers its own questions at that console."));
    let wait = std::env::var("LLM_HARNESS_DESK_WAIT").ok().filter(|v| !v.is_empty()).and_then(|v| v.parse::<f64>().ok()).unwrap_or(900.0);
    let answer = desk_wait(&item, wait, Some(&ws));
    if review && answer.is_some() {
        super::deskopen::desk_review_answered();
    }
    match answer {
        None => print("  -> for the AI: the user has not answered yet; its output (or the cancel) reaches you in a later harness run's footer. Never send it again, and never hand the user the command (to take it back before the user answers: @DESK --take-back)."),
        Some(r) if vget(&r, "state").as_str() == Some("empty") => print("  [DESK] the review left the tab with nothing in it: an answer the user gave already covered this work"),
        Some(r) if vget(&r, "state").as_str() == Some("ran") => print(&format!("  [DESK] the user ran it with y (exit {}); {}", py_str(vget(&r, "exit")), if desk_run_recorded(&item) { "its output is in this footer under THE USER RAN AT THEIR TERMINAL" } else { "its output was not recorded: ask the user what it showed" })),
        Some(_) => print("  [DESK] the user cancelled it with n."),
    }
    true
}

pub const DESK_CONSOLE_PROGRAMS: [&str; 6] = ["ssh", "scp", "sftp", "sudo", "su", "runas"];

/// Whether a script sent to the desk runs a program that asks the user at the console (ssh, sudo...) in any of its @RUN lines.
pub fn desk_script_console(p: &Value) -> bool {
    vget(p, "runs").as_array().map(|rs| rs.iter().any(|r| {
        let c = vget(r, "cmd");
        splitlines(&if truthy(c) { py_str(c) } else { String::new() }).iter().any(|l| desk_needs_console(l))
    })).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_text_helpers() {
        let t = "x\n-> run --trust review at your terminal to choose: k keep it; d discard it (back to main; the work stays); r <n> roll back\n";
        assert_eq!(desk_review_choices(t), vec![("k".into(), "keep it".into()), ("d".into(), "discard it (back to main; the work stays)".into()), ("r <n>".into(), "roll back".into())]);
        let empty = "CHECKPOINT trust/x, started from main at abc1234 on 2026-12-29 17:40 (the project is on trust/x):\n  (no commits yet)\n  -> run --trust review at your terminal to choose: k keep it\n";
        assert!(review_listing_empty(empty));
        assert!(!review_listing_empty(&empty.replace("  (no commits yet)", "  1) 12-29 17:41 fix: a\n  0) the start, abc1234 on main")), "a review with a commit stays");
        assert!(!review_listing_empty(&format!("{empty}  uncommitted, in no commit yet:\n    M a.rs\n")));
        assert!(!review_listing_empty(&format!("{empty}EARLIER TRUSTED WORK that main does not have (discarded checkpoints, rollback backups):\n  b1) trust/old: 2 commit(s)\n")));
        assert_eq!(parse_recommend(" --recommend K | fine "), Some(("k".into(), "fine".into())));
        assert_eq!(parse_recommend("--recommend z"), None);
        let says = |c: &str| script_recommendation(&json!({"desk_cmds": ["--trust review", c]}));
        assert_eq!(says("--recommend Y | brings in 3 commits"), Some(("y".into(), "brings in 3 commits".into())));
        assert_eq!(says("--recommend c | tested"), Some(("c".into(), "tested".into())));
        assert_eq!(says("--recommend y"), None, "a key with no reason is no recommendation");
        assert_eq!(says("--recommend y | "), None);
        assert_eq!(script_recommendation(&json!({})), None);
        assert!(desk_unrecommended(&json!({}), "this script", false), "no recommendation: refused");
        assert!(desk_unrecommended(&json!({"desk_cmds": ["--recommend c | x"]}), "this script", false), "a review key does not answer a y or n question");
        assert!(!desk_unrecommended(&json!({"desk_cmds": ["--recommend n | x"]}), "this script", false));
        assert!(!desk_unrecommended(&json!({"desk_cmds": ["--recommend c | x"]}), "the review", true));
        let both = json!({"desk_cmds": ["--rules", "--recommend y | a", "--trust review", "--recommend c | b"]});
        assert_eq!(fitting_recommendation(&both, false), Some(("y".into(), "a".into())), "each request reads the line that fits it");
        assert_eq!(fitting_recommendation(&both, true), Some(("c".into(), "b".into())));
        assert_eq!(fitting_recommendation(&json!({"desk_cmds": ["--recommend y | x"]}), true), None, "a y or n key does not answer a review");
        let why = |lines: &[&str], req: &str| {
            let text = lines.iter().map(|l| format!("@DESK {l}")).collect::<Vec<_>>().join("\n");
            recommendation_for(&Value::Object(crate::engine::r1::payload::parse_payload(&text)), req).map(|r| r.1)
        };
        let lead = ["--recommend y | one", "--run a", "--recommend n | two", "--run b", "--run c"];
        assert_eq!([why(&lead, "--run a"), why(&lead, "--run b"), why(&lead, "--run c")], [Some("one".into()), Some("two".into()), Some("two".into())]);
        let trail = ["--run a", "--recommend y | one", "--run b", "--recommend y | two"];
        assert_eq!([why(&trail, "--run a"), why(&trail, "--run b")], [Some("one".into()), Some("two".into())]);
        assert_eq!(why(&["--recommend c | review", "--run a", "--recommend y | run"], "--run a"), Some("run".into()), "a review's key never stands for a y or n question");
        assert_eq!(desk_keys_hint(&json!({"script": "@GIT_PULL", "recommend": {"key": "y", "why": "3 commits"}})), "y runs it as you | n cancels it | THE CHAT RECOMMENDS y: 3 commits");
        assert_eq!(desk_keys_hint(&json!({"script": "@GIT_PULL"})), "y runs it as you | n cancels it");
        assert_eq!(desk_not_applied(&["  [MISMATCH] /a | Scope: x".into()]), Some("mismatch".into()));
        assert!(desk_is_review(&json!({"argv": ["--trust", "review", "x"]})));
        let item = json!({"script": "@SESSION a | do it\n@FILE /x.rs\n@FILE /x.rs\n@RUN cargo test\n@GIT_COMMIT f\n"});
        assert_eq!(desk_item_summary(&item), "'do it': edits /x.rs; runs cargo test; 1 commit(s)");
        assert_eq!(desk_item_summary(&json!({"script": ""})), "reads only");
        let title = |s: &str| desk_item_summary(&json!({"script": s}));
        assert_eq!(title("@SESSION a | aim\n@PROBE /x.rs | Lines | 1-2\n@PING"), "'aim': reads only");
        assert_eq!(title("@DESK\n@GIT_MERGE feat/x\n@GIT_PUSH"), "merges feat/x; a push");
        assert_eq!(title("@DELEGATE ui-dev | src/a.rs, src/b.rs | build it\n@MESSAGE ui-dev | go | wait none"), "hands src/a.rs, src/b.rs to ui-dev; messages ui-dev");
        assert_eq!(title("@SOMETHING_NEW now"), "@SOMETHING_NEW now", "an unknown directive is named, never called a read");
        let out = desk_color_output(&["=== RUN: x ===".into(), "plain".into()]);
        assert_eq!(out.len(), 2);
        push_capture();
        print("a");
        write_out("b");
        assert_eq!(pop_capture(), "a\nb");
    }

    #[test]
    fn shlex_matches_python() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(shlex_split(r#"--trust "a b" c\ d 'e' """#, true).unwrap(), s(&["--trust", "a b", "c d", "e", ""]));
        assert_eq!(shlex_split(r#"--workspace "E:\x y" z"#, false).unwrap(), s(&["--workspace", "\"E:\\x y\"", "z"]));
        assert_eq!(shlex_split("a \"b", true), Err("No closing quotation".to_string()));
        assert_eq!(shlex_split("", true).unwrap(), Vec::<String>::new());
    }
}
