// /llm_harness/rust/crates/harness-core/src/engine/r2/deskfeed.rs
// harness.py 11552-11795: colour state and line wrapping for the desk's view, the queued items, a chat's own script as rows, the feed of entries (scripts sent for an answer and the chat's own runs), what a script does, which view shows an entry, and the drawn rows.

use super::desk::*;
use super::deskact::*;
use super::deskopen::*;
use super::deskproxy::*;
use super::deskreview::*;
use super::deskview::*;
use super::pyutil::*;
use crate::engine::common::*;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};

// Comment (order): Python defines DESK_WAIT_CODE at harness.py 12036; desk_entries reads it first
pub const DESK_WAIT_CODE: &str = "1;7;33";

/// A colour state: Python's dict of fg / bg / a<n>, in insertion order (a cut line reopens the codes in that order).
pub type SgrState = Vec<(String, String)>;

fn sgr_set(st: &mut SgrState, k: &str, v: String) {
    match st.iter_mut().find(|(kk, _)| kk == k) {
        Some(e) => e.1 = v,
        None => st.push((k.to_string(), v)),
    }
}

fn sgr_pop(st: &mut SgrState, k: &str) {
    st.retain(|(kk, _)| kk != k);
}

/// Apply one colour code's parameters to a colour state (foreground, background, attributes), so a cut line can reopen exactly the colours in force.
pub fn sgr_apply(state: &mut SgrState, params: &[&str]) {
    let params: Vec<&str> = if params.is_empty() { vec!["0"] } else { params.to_vec() };
    let mut i = 0;
    while i < params.len() {
        let p = if params[i].is_empty() { "0" } else { params[i] };
        let n: i64 = if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) { p.parse().unwrap_or(-1) } else { -1 };
        if n == 0 {
            state.clear();
        } else if n == 38 || n == 48 {
            let next = params.get(i + 1).copied();
            let take = if next == Some("5") { 3 } else if next == Some("2") { 5 } else { 1 };
            sgr_set(state, if n == 38 { "fg" } else { "bg" }, params[i..(i + take).min(params.len())].join(";"));
            i += take - 1;
        } else if (30..=37).contains(&n) || (90..=97).contains(&n) {
            sgr_set(state, "fg", p.to_string());
        } else if n == 39 {
            sgr_pop(state, "fg");
        } else if (40..=47).contains(&n) || (100..=107).contains(&n) {
            sgr_set(state, "bg", p.to_string());
        } else if n == 49 {
            sgr_pop(state, "bg");
        } else if [22, 23, 24, 25, 27, 28, 29].contains(&n) {
            let attrs: &[&str] = match n { 22 => &["1", "2"], 23 => &["3"], 24 => &["4"], 25 => &["5"], 27 => &["7"], 28 => &["8"], _ => &["9"] };
            for a in attrs {
                sgr_pop(state, &format!("a{a}"));
            }
        } else if n > 0 {
            sgr_set(state, &format!("a{p}"), p.to_string());
        }
        i += 1;
    }
}

/// Cut one coloured line into rows of at most width visible characters, never inside an escape sequence; each row ends with a reset and the next starts with the colours still open.
pub fn ansi_wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(10);
    // Comment (decision): a long added line lost its green background on the rows after the first (seen 2026-12-10): only the last 6 colour codes were carried, and a line with many coloured tokens pushed the background out; the colour state itself is carried now
    let (mut rows, mut cur, mut vis, mut sgr): (Vec<String>, Vec<String>, usize, SgrState) = (vec![], vec![], 0, vec![]);
    let text = text.replace('\t', "    ");
    for m in ANSI_TOKEN.find_iter(&text) {
        let tok = m.as_str();
        if tok.starts_with("\x1b[") {
            if tok.ends_with('m') {
                cur.push(tok.to_string());
                let inner = &tok[2..tok.len() - 1];
                sgr_apply(&mut sgr, &inner.split(';').collect::<Vec<_>>());
            }
            continue;
        }
        if tok.chars().next().map(|c| (c as u32) < 32).unwrap_or(false) {
            continue;
        }
        if vis >= width {
            rows.push(format!("{}\x1b[0m", cur.concat()));
            cur = if sgr.is_empty() { vec![] } else { vec![format!("\x1b[{}m", sgr.iter().map(|(_, v)| v.as_str()).collect::<Vec<_>>().join(";"))] };
            vis = 0;
        }
        cur.push(tok.to_string());
        vis += 1;
    }
    let reset = if cur.iter().any(|t| t.starts_with("\x1b[")) { "\x1b[0m" } else { "" };
    rows.push(format!("{}{}", cur.concat(), reset));
    rows
}

static ITEM_NAME_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+-[0-9a-f]{6}\.json$").unwrap());

/// Every script queued for this chat's desk tab, answered or not, oldest first, each with its result under _result.
pub fn desk_items(session: &str) -> Vec<Value> {
    let d = desk_dir();
    let pre = format!("{}.", desk_name(session));
    let mut names: Vec<String> = std::fs::read_dir(&d).map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    names.sort();
    names.retain(|f| f.starts_with(&pre) && ITEM_NAME_RE.is_match(&f[pre.len()..]));
    let mut out = vec![];
    for f in &names[names.len().saturating_sub(40)..] {
        let mut item = load_json(Path::new(&join(&[&d, f])), Value::Null);
        if item.is_object() && vget(&item, "session").as_str() == Some(session) && truthy(vget(&item, "id")) {
            let r = load_json(Path::new(&desk_result_path(&item)), Value::Null);
            item["_result"] = r;
            out.push(item);
        }
    }
    out
}

static SCRIPT_PATH_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*@(FILE|NEW_FILE|TEXT_REPLACE|DELETE_FILE)\s+(\S+)").unwrap());

/// A script the chat ran itself, as the desk shows it: directive lines cyan, OLD text on red and NEW text on green in the colours of the file's language.
pub fn desk_script_rows(script: &str) -> Vec<String> {
    let (mut rows, mut mode, mut path, mut block): (Vec<String>, Option<&str>, String, Vec<String>) = (vec![], None, String::new(), vec![]);
    let flush = |rows: &mut Vec<String>, block: &mut Vec<String>, mode: Option<&str>, path: &str| {
        if !block.is_empty() {
            let mark = if mode == Some("old") { "-" } else { "+" };
            rows.extend(code_lines(block, Some(path)).iter().map(|c| diff_row(None, mark, c)));
            block.clear();
        }
    };
    for l in script.replace('\r', "").split('\n') {
        let s = l.trim();
        if ["=== OLD ===", "=== NEW ===", "=== END ===", "=== LINE EDITS ===", "@END_NEW_FILE"].contains(&s) {
            flush(&mut rows, &mut block, mode, &path);
            mode = match s { "=== OLD ===" => Some("old"), "=== NEW ===" => Some("new"), _ => None };
            rows.push(paint(&format!("  {l}"), if s.starts_with("===") { "2" } else { "1;36" }));
            continue;
        }
        if mode.is_some() {
            block.push(l.to_string());
            continue;
        }
        let m = SCRIPT_PATH_RE.captures(l);
        if let Some(m) = &m {
            path = m[2].to_string();
        }
        rows.push(if s.starts_with('@') { paint(&format!("  {l}"), "1;36") } else { format!("  {l}") });
        if m.map(|m| &m[1] == "NEW_FILE").unwrap_or(false) {
            mode = Some("new");
        }
    }
    flush(&mut rows, &mut block, mode, &path);
    rows
}

/// One entry of the desk's feed: a script sent for the user's answer (kind "ask") or a run the chat made itself (kind "run").
#[derive(Clone, Debug)]
pub struct DeskEntry {
    pub key: String,
    pub kind: &'static str,
    pub cat: String,
    pub at: f64,
    pub title: String,
    pub body: Vec<String>,
    pub out: Vec<String>,
    pub waiting: bool,
    pub running: bool,
    /// Sent for the user's answer while another run holds the tab's keys: it waits for that run, not for the user.
    pub queued: bool,
    pub item: Option<Value>,
}

/// The desk tab's cache across redraws (Python keeps one dict with string and tuple keys).
// Comment (workaround): rows holds Python's cache[key] (a preview), cache[(key, state)] as key + "\0" + state and desk_ask_body's (key, "gray"); a review loaded in the background lands in pending and moves into rows at the next look, where Python's thread wrote cache[key] itself
#[derive(Default)]
pub struct DeskCache {
    pub rows: HashMap<String, Vec<String>>,
    pub live: HashMap<String, (i64, Vec<String>)>,
    pub rev_head: HashMap<String, String>,
    pub starting: HashMap<String, f64>,
    pub claims: HashMap<String, (f64, bool)>,
    pub async_review: bool,
    pub pending: Arc<Mutex<HashMap<String, Vec<String>>>>,
    pub feed_mt: Option<Option<f64>>,
    pub feed: Vec<Value>,
    pub runs: HashMap<String, (Vec<String>, Vec<String>)>,
    pub prefs_mt: Option<Option<f64>>,
    pub prefs_guide: bool,
    pub focus_mt: Option<Option<f64>>,
    pub focus_on: bool,
    /// Per folder: when it was last asked what holds its review back, and the answer.
    pub held: Arc<Mutex<HashMap<String, (f64, Option<String>)>>>,
}

/// What holds this folder's review back, asked of git every three seconds at most; after the first time a tab's screen asks in the background, so its keys never wait for git.
fn held_now(cache: &DeskCache, ws: &str) -> Option<String> {
    let known = cache.held.lock().ok().and_then(|h| h.get(ws).cloned());
    match known {
        Some((at, was)) if now() - at < 3.0 => was,
        Some((_, was)) if cache.async_review => {
            let (held, ws) = (cache.held.clone(), ws.to_string());
            if let Ok(mut h) = held.lock() {
                h.insert(ws.clone(), (now(), was.clone()));
            }
            std::thread::spawn(move || {
                let v = crate::engine::r2::deskreview::review_held(&ws, now());
                if let Ok(mut h) = held.lock() {
                    h.insert(ws, (now(), v));
                }
            });
            was
        }
        _ => {
            let v = crate::engine::r2::deskreview::review_held(ws, now());
            if let Ok(mut h) = cache.held.lock() {
                h.insert(ws.to_string(), (now(), v.clone()));
            }
            v
        }
    }
}

fn mtime(p: &str) -> Option<f64> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64())
}

fn hms(t: f64) -> String {
    strftime("%H:%M:%S", &localtime(t))
}

/// The desk's feed, oldest first: each script sent for the user's answer and each run the chat made itself; previews are made once, when first seen, and kept in cache.
pub fn desk_entries(session: &str, ws: &str, cache: &mut DeskCache) -> Vec<DeskEntry> {
    let done: Vec<(String, Vec<String>)> = cache.pending.lock().map(|mut p| p.drain().collect()).unwrap_or_default();
    cache.rows.extend(done);
    let mut out = vec![];
    let items = desk_items(session);
    for item in &items[items.len().saturating_sub(40)..] {
        let id = py_str(vget(item, "id"));
        let mut res = vget(item, "_result").clone();
        if !truthy(&res) {
            res = json!({});
        }
        let key = format!("a:{id}");
        let mut state = vtext(vget(&res, "state"));
        if state.is_empty() {
            state = "waiting".into();
        }
        let sk = |st: &str| format!("{key}\0{st}");
        let live = desk_live_path(item);
        if state == "waiting" && cache.starting.get(&id).map(|t| now() - t < 15.0).unwrap_or(false) {
            state = "running".into();
            cache.rows.insert(sk("running"), vec![paint("  (starting...)", "2")]);
        }
        let claim = format!("{}.claim", desk_result_path(item));
        if (state == "waiting" || state == "running") && Path::new(&live).exists() && desk_claim_live(item, Some(&mut cache.claims)) {
            state = "running".into();
            cache.starting.remove(&id);
            let size = std::fs::metadata(&live).map(|m| m.len() as i64).unwrap_or(-1);
            if cache.live.get(&key).map(|l| l.0) != Some(size) {
                let got: Vec<String> = std::fs::read(&live).map(|b| splitlines(&String::from_utf8_lossy(&b)).into_iter().map(String::from).collect()).unwrap_or_default();
                let mut rows: Vec<String> = got[got.len().saturating_sub(400)..].iter().map(|l| paint_line(&format!("  {l}"))).collect();
                if rows.is_empty() {
                    rows = vec![paint("  (starting...)", "2")];
                }
                cache.live.insert(key.clone(), (size, rows));
            }
            let lr = cache.live[&key].1.clone();
            cache.rows.insert(sk(&state), lr);
        // Comment (decision): owner 2026-12-15: a run whose runner died after it began (its claim names a process that ended, and its live file has output) showed WAITS FOR YOU again, so a second y could run a half-done script twice; it is recorded as run with exit "interrupted" and the chat decides what to resend. A console run (no live file) or one cut with Ctrl+C (claim removed) still waits for y, as decided 2026-12-10/11
        } else if state == "waiting" && Path::new(&claim).exists() && std::fs::metadata(&live).map(|m| m.len() > 0).unwrap_or(false) && !desk_claim_live(item, None) {
            desk_record_halt(item, "interrupted", "[INTERRUPTED] this run's process ended before it finished (it was killed, crashed, or the computer restarted); below is what it printed, and a change it was making may be half done");
            cache.starting.remove(&id);
            state = "ran".into();
            res = load_json(Path::new(&desk_result_path(item)), json!({}));
            if !truthy(&res) {
                res = json!({});
            }
        // Comment (decision): the runner opens its live file before it writes its claim, so the first look found a live file with no claim, dropped the starting mark and showed WAITS FOR YOU again, and the bar went yellow, blue, yellow, blue (the owner, 2026-12-12); the mark now goes only once the run has a result
        } else if !matches!(vget(&res, "state"), Value::Null) && vget(&res, "state").as_str() != Some("waiting") {
            cache.starting.remove(&id);
        }
        // Comment (decision): a waiting --trust review queued at commit 1 stayed cached while commits 2 and 3 landed, so the desk showed 1 commit and merged 3 (backlog 2026-12-13); track HEAD via .git files (zero subprocesses) and reload the review whenever HEAD moves
        let argv = truthy(vget(item, "argv"));
        let review = state == "waiting" && argv && desk_is_review(item);
        let iws = vget(item, "ws");
        let iws = if truthy(iws) { py_str(iws) } else { ws.to_string() };
        let mut rev_head = None;
        if review {
            let h = crate::engine::r2::deskreview::review_stamp(&iws);
            if cache.rows.contains_key(&key) && cache.rev_head.get(&key) != Some(&h) {
                cache.rows.remove(&key);
            }
            rev_head = Some(h);
        }
        if !cache.rows.contains_key(&key) {
            if argv {
                let base = desk_cmd_rows(item);
                if review && cache.async_review {
                    // Comment (decision): desk_review_rows runs a git subprocess (1-3s) which froze the desk TUI on arrival/restart (2026-12-11); load it in a background thread so keys stay responsive
                    cache.rev_head.insert(key.clone(), rev_head.clone().unwrap_or_default());
                    let mut loading = base.clone();
                    loading.push(paint("  (loading review...)", "2"));
                    cache.rows.insert(key.clone(), loading);
                    let (pending, k, it) = (cache.pending.clone(), key.clone(), item.clone());
                    std::thread::spawn(move || {
                        let mut full = base;
                        full.extend(desk_review_rows(&it));
                        if let Ok(mut p) = pending.lock() {
                            p.insert(k, full);
                        }
                    });
                } else {
                    if review {
                        cache.rev_head.insert(key.clone(), rev_head.clone().unwrap_or_default());
                    }
                    let mut rows = base;
                    if review {
                        rows.extend(desk_review_rows(item));
                    }
                    cache.rows.insert(key.clone(), rows);
                }
            } else {
                let sc = vget(item, "script");
                cache.rows.insert(key.clone(), desk_preview(&if truthy(sc) { py_str(sc) } else { String::new() }, &iws));
            }
        }
        if !cache.rows.contains_key(&sk(&state)) {
            let v = if state == "ran" {
                let c = desk_color_output(&desk_run_output(item));
                if c.is_empty() { vec![paint("  (its output was not recorded)", "2")] } else { c }
            } else {
                vec![]
            };
            cache.rows.insert(sk(&state), v);
        }
        let at = py_float(vget(item, "at"));
        let when = hms(at);
        let title = match state.as_str() {
            "waiting" => paint(&format!("-- {}  WAITS FOR YOU  {} ", when, desk_item_summary(item)), DESK_WAIT_CODE),
            "running" => paint(&format!("-- {}  RUNNING, live  {} ", when, desk_item_summary(item)), "1;7;36"),
            "ran" => paint(&format!("-- {}  you ran it with y (exit {})  script {}", when, py_str(vget(&res, "exit")), id), "1;32"),
            _ => paint(&format!("-- {when}  you cancelled it  script {id}"), "2"),
        };
        let body = desk_ask_body(&mut cache.rows, &key, &state, item);
        out.push(DeskEntry { key: key.clone(), kind: "ask", cat: "change".into(), at, title, body, out: cache.rows[&sk(&state)].clone(), waiting: state == "waiting", running: state == "running", queued: false, item: Some(item.clone()) });
    }
    let path = desk_feed_path(session);
    let mt = mtime(&path);
    if cache.feed_mt != Some(mt) {
        cache.feed_mt = Some(mt);
        cache.feed = load_json(Path::new(&path), json!([])).as_array().cloned().unwrap_or_default().into_iter().filter(|e| e.is_object()).collect();
    }
    for e in &cache.feed {
        let key = format!("r:{}:{}", py_str(vget(e, "id")), py_str(vget(e, "at")));
        if !cache.runs.contains_key(&key) {
            cache.runs.insert(key.clone(), desk_feed_rows(e));
        }
        let sc = vget(e, "script");
        let script = if truthy(sc) { py_str(sc) } else { String::new() };
        let first = script.trim().split('\n').next().unwrap_or("").to_string();
        let parts: Vec<&str> = first.split('|').map(|p| p.trim()).collect();
        let aim = if first.starts_with("@SESSION") && parts.len() > 1 { parts[1] } else { "" };
        let at = py_float(vget(e, "at"));
        let cat = desk_script_cat(&script);
        let eid = vget(e, "id");
        let title = paint(&format!("-- {}  the chat {} {}{}", hms(at), if cat == "change" { "made this change on its own (trusted)" } else { "ran" }, if truthy(eid) { py_str(eid) } else { "a script".into() }, if aim.is_empty() { String::new() } else { format!("  | {aim}") }), "1;36");
        let (body, outr) = cache.runs[&key].clone();
        out.push(DeskEntry { key, kind: "run", cat: cat.into(), at, title, body, out: outr, waiting: false, running: false, queued: false, item: None });
    }
    // Comment (decision): a --trust review queued mid-run had an earlier timestamp than the run's own feed entry, so the run's output sorted below it and scrolled the review off-screen (2026-12-11); waiting and running items stay at the bottom
    out.sort_by(|a, b| ((a.waiting || a.running) as u8, a.at).partial_cmp(&((b.waiting || b.running) as u8, b.at)).unwrap_or(std::cmp::Ordering::Equal));
    // Comment (decision): owner 2026-12-23: a request behind a running command said WAITS FOR YOU while the tab took no y or n, a duty the user could not do; it is queued until that run ends, and only then waits for the user, with its notification
    let busy = out.iter().find(|e| e.running).map(|e| format!("{}, nothing for you to do yet", cprefix(&desk_item_summary(e.item.as_ref().unwrap_or(&Value::Null)), 60)));
    let reviews: Vec<Value> = out.iter().filter(|e| e.waiting).filter_map(|e| e.item.clone()).filter(desk_is_review).collect();
    if busy.is_some() || !reviews.is_empty() {
        for e in out.iter_mut().filter(|e| e.waiting) {
            let item = e.item.clone().unwrap_or(Value::Null);
            let behind = match &busy {
                Some(b) => b.clone(),
                None if crate::engine::r2::deskreview::merge_behind_review(&item, &reviews) => "the --trust review above, answer that one first".to_string(),
                None if desk_is_review(&item) => match held_now(cache, &(if truthy(vget(&item, "ws")) { py_str(vget(&item, "ws")) } else { ws.to_string() })) {
                    Some(h) => format!("{h}, which it commits first, nothing for you to do yet"),
                    None => continue,
                },
                None => continue,
            };
            (e.waiting, e.queued) = (false, true);
            e.title = paint(&format!("-- {}  QUEUED behind {behind}  {} ", hms(e.at), desk_item_summary(&item)), "2");
            // Comment (decision): owner 2026-12-23: a queued request also names the keys it will take, greyed out, so the user can decide before it asks
            e.body.insert(0, paint(&format!("  it will ask: {}", crate::engine::r2::deskreview::desk_keys_hint(&item)), "2"));
        }
    }
    out
}

static DIRECTIVE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\s*@(\w+)").unwrap());
const DESK_CHANGE_WORDS: [&str; 19] = ["FILE", "NEW_FILE", "DELETE_FILE", "RENAME", "TEXT_REPLACE", "SPLIT", "BORROW", "RECLAIM", "UNCLAIM", "TAKEOVER", "RELEASE", "CHAT_LINK", "ROLE", "DELEGATE", "SCOPE_REQUEST", "MESSAGE", "RETURN", "BRAKE", "BRAKE_ACK"];

/// What a script does, for the desk's views: "change" when it holds what an untrusted chat needs the user's approval for, else "read".
// Comment (workaround): Python's DESK_CHANGE_RE excludes GIT_STATUS with a lookahead, which Rust's regex lacks; each directive word is checked by hand (a listed word, SIDE, or GIT_ plus capitals other than GIT_STATUS)
pub fn desk_script_cat(script: &str) -> &'static str {
    // Comment (decision): the owner wanted a script in the same view whether the chat is trusted or not, by what it does: a file edit is a change even when a trusted chat applied it alone (2026-12-10)
    let change = DIRECTIVE_RE.captures_iter(script).any(|m| {
        let w = &m[1];
        DESK_CHANGE_WORDS.contains(&w) || w == "SIDE" || (w.len() > 4 && w.starts_with("GIT_") && w[4..].chars().all(|c| c.is_ascii_uppercase() || c == '_') && w != "GIT_STATUS")
    });
    if change { "change" } else { "read" }
}

/// Whether an entry shows in a view: change, read, both, or wait (only what waits for the user's answer now).
pub fn desk_in_view(e: &DeskEntry, view: &str) -> bool {
    match view {
        "both" => true,
        "wait" => e.waiting || e.queued,
        "change" => e.cat == "change" || e.kind == "ask",
        _ => e.kind == "run" && e.cat == "read",
    }
}

/// The rows the desk draws: (entry key, line number in the entry, text cut to the width).
pub fn desk_layout(entries: &[DeskEntry], outputs: bool, width: usize) -> Vec<(String, usize, String)> {
    let mut rows = vec![];
    for e in entries {
        let mut lines = vec![e.title.clone()];
        lines.extend(e.body.iter().cloned());
        if !e.out.is_empty() {
            if outputs {
                lines.extend(e.out.iter().cloned());
            } else {
                lines.push(paint("  (output hidden: o shows outputs)", "2"));
            }
        }
        lines.push(String::new());
        for (j, l) in lines.iter().enumerate() {
            for piece in ansi_wrap(l, width) {
                rows.push((e.key.clone(), j, piece));
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_and_cat() {
        let mut st: SgrState = vec![];
        sgr_apply(&mut st, &["1", "38", "5", "22", "48", "2", "1", "2", "3"]);
        assert_eq!(st, vec![("a1".to_string(), "1".to_string()), ("fg".into(), "38;5;22".into()), ("bg".into(), "48;2;1;2;3".into())]);
        sgr_apply(&mut st, &["22", "39"]);
        assert_eq!(st, vec![("bg".to_string(), "48;2;1;2;3".to_string())]);
        let rows = ansi_wrap("\x1b[32mabcdefghijKL\x1b[0m", 10);
        assert_eq!(rows, vec!["\x1b[32mabcdefghij\x1b[0m".to_string(), "\x1b[32mKL\x1b[0m\x1b[0m".to_string()]);
        assert_eq!(ansi_wrap("plain", 10), vec!["plain".to_string()]);
        assert_eq!(desk_script_cat("@SESSION a\n@GIT_STATUS\n@PROBE /x"), "read");
        assert_eq!(desk_script_cat("@GIT_COMMIT x"), "change");
        assert_eq!(desk_script_cat("  @FILE /x"), "change");
        assert_eq!(desk_script_cat("@FILES"), "read");
        let rows = desk_script_rows("@FILE /a.txt\n=== OLD ===\nx\n=== NEW ===\ny\n=== END ===");
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[2], diff_row(None, "-", "x"));
    }
}
