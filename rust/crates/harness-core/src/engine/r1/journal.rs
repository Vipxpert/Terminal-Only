// /llm_harness/rust/crates/harness-core/src/engine/r1/journal.rs
//! harness.py L1958-2213 (Stage: Journal and undo): the per-script journal under HISTORY_DIR, console questions, and
//! @UNDO (exact restore of a pre-image, or reverse hunks when the file changed since).

use super::checks::restore_pre;
use super::consts::*;
use super::header::ensure_line1_header;
use super::io::{decode_bytes, encode_text, load_json, read_bytes, safe_rel, save_json, sha_of, unpack, write_bytes};
use super::matching::apply_match;
use super::payload::truthy;
use super::pyos::{os_path_basename, os_path_isfile, os_path_join, py_splitlines, py_text_nl};
use super::stubs::{agent_mode, chat_link, content_fingerprint, path_in, poll_tty_focus, print, scope_owner, sessions_path, start_tty_focus, state_lock, stop_tty_focus, tty_focus_active, CURRENT_SCRIPT, CURRENT_SESSION};
use crate::engine::common::{fnmatch, now};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::io::{BufRead, Write};
use std::sync::LazyLock;

static TRAIL_NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+)$").unwrap());
static DIGITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+").unwrap());
static ID_BAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^A-Za-z0-9_-]").unwrap());

fn sv<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// str() of a JSON value standing in for a Python object.
fn pystr(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        Value::Bool(b) => (if *b { "True" } else { "False" }).into(),
        other => other.to_string(),
    }
}

fn current_session() -> Option<String> {
    CURRENT_SESSION.lock().unwrap().clone().filter(|s| !s.is_empty())
}

fn file_names(e: &Value) -> Vec<String> {
    e.get("files").and_then(Value::as_object).map_or(Vec::new(), |m| m.keys().cloned().collect())
}

/// glob.glob(os.path.join(HISTORY_DIR, pattern)), in directory order as glob gives it.
fn history_jsons(pattern: &str) -> Vec<String> {
    let dir = gv(&HISTORY_DIR);
    std::fs::read_dir(&dir)
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.') && fnmatch(n, pattern)).map(|n| os_path_join(&[&dir, &n])).collect())
        .unwrap_or_default()
}

pub fn history_path(num: i64) -> Option<String> {
    history_jsons(&format!("{:04}_*.json", num)).into_iter().next()
}

/// Journal the payload, per-hunk outcomes and pre-image snapshots so undo can restore exactly.
pub fn save_history(p: &Map<String, Value>, raw_txt: &str, hunk_log: Vec<Value>, files_log: Map<String, Value>) {
    let _ = crate::storage::make_dirs(gv(&HISTORY_DIR));
    let num = p.get("num").and_then(Value::as_i64).unwrap_or(0);
    let old_path = history_path(num);
    let old = old_path.as_ref().map_or(Value::Null, |op| load_json(op, Value::Null));
    let (mut files_log, mut hunk_log) = (files_log, hunk_log);
    let old_files = old.get("files").and_then(Value::as_object).cloned().unwrap_or_default();
    if truthy(&old) && old.get("id").unwrap_or(&Value::Null) == p.get("id").unwrap_or(&Value::Null) && !old_files.values().all(|f| f.get("undone").map_or(false, truthy)) {
        for (rel, fl) in &old_files {
            match files_log.get_mut(rel) {
                Some(cur) => {
                    cur["pre"] = fl["pre"].clone();
                    cur["mode"] = fl["mode"].clone();
                }
                None => {
                    files_log.insert(rel.clone(), fl.clone());
                }
            }
        }
        let mut h = old.get("hunks").and_then(Value::as_array).cloned().unwrap_or_default();
        h.extend(hunk_log);
        hunk_log = h;
    }
    if let Some(op) = &old_path {
        std::fs::remove_file(op).unwrap_or_else(|e| panic!("OSError: {}", e));
    }
    let name = format!("{:04}_{}.json", num, ID_BAD.replace_all(sv(&Value::Object(p.clone()), "id"), "_"));
    let rec = json!({"id": p.get("id"), "num": p.get("num"), "title": p.get("title"), "session": p.get("session"), "aim": p.get("session_aim"),
        "payload": raw_txt, "hunks": hunk_log, "files": files_log});
    save_json(&os_path_join(&[&gv(&HISTORY_DIR), &name]), &rec);
    let mut entries = history_jsons("*.json");
    entries.sort();
    let n = entries.len().saturating_sub(MAX_HISTORY as usize);
    for stale in &entries[..n] {
        let _ = std::fs::remove_file(stale);
    }
}

/// Add a @RUN command and its exit code to this script's journal record (scripts that edit files have one), so @HISTORY shows what each edit was checked with.
pub fn record_run(cmd: &str, code: Option<i32>) {
    let cs = CURRENT_SCRIPT.lock().unwrap().clone();
    let m = TRAIL_NUM.captures(cs.as_deref().unwrap_or("")).map(|c| c[1].parse::<i64>().unwrap_or(i64::MAX));
    let first: String = py_splitlines(cmd).into_iter().next().map(|s| s.to_string()).unwrap_or_default().chars().take(120).collect();
    if let Some(path) = m.and_then(history_path) {
        let mut rec = load_json(&path, Value::Null);
        if truthy(&rec) && rec.get("id").and_then(Value::as_str) == cs.as_deref() {
            let mut runs = rec.get("runs").filter(|r| truthy(r)).and_then(Value::as_array).cloned().unwrap_or_default();
            runs.push(json!({"cmd": first, "exit": code}));
            rec["runs"] = Value::Array(runs);
            save_json(&path, &rec);
        }
    }
    // Comment (decision): the session keeps its last 5 runs too, read-only scripts included, since a chat often tests in a script that changes nothing; a milestone reads them as evidence
    if let (Some(num), Some(s)) = (m, current_session()) {
        let fp = content_fingerprint();
        let _lock = state_lock("record_run");
        let mut reg = load_json(&sessions_path(), json!({}));
        let mut save = false;
        if let Some(rec) = reg.get_mut(&s).and_then(Value::as_object_mut) {
            let mut log = rec.get("checks").and_then(Value::as_array).cloned().unwrap_or_default();
            log.push(json!({"script": cs, "num": num, "cmd": first, "exit": code, "time": now(), "fp": fp}));
            let start = log.len().saturating_sub(5);
            rec.insert("checks".into(), Value::Array(log[start..].to_vec()));
            save = true;
        }
        if save {
            save_json(&sessions_path(), &reg);
        }
    }
}

/// Throw away input already waiting at the terminal (a second paste, keys typed ahead), so only what the user types after the question counts.
pub fn drain_console(fi: &std::fs::File) {
    // Comment (workaround): the allowed crates give neither msvcrt.kbhit/getwch nor termios.tcflush, so the C runtime's own functions are declared here
    #[cfg(windows)]
    {
        let _ = fi;
        unsafe extern "C" {
            fn _kbhit() -> i32;
            fn _getwch() -> u16;
        }
        unsafe {
            while _kbhit() != 0 {
                _getwch();
            }
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        poll_tty_focus();
        unsafe extern "C" {
            fn tcflush(fd: i32, queue: i32) -> i32;
        }
        #[cfg(target_os = "linux")]
        const TCIFLUSH: i32 = 0;
        #[cfg(not(target_os = "linux"))]
        const TCIFLUSH: i32 = 1;
        unsafe {
            tcflush(fi.as_raw_fd(), TCIFLUSH);
        }
    }
}

#[cfg(test)]
pub type AskConsoleHook = Box<dyn FnMut(&str) -> Option<String> + Send>;
#[cfg(test)]
pub static TEST_ASK_CONSOLE: std::sync::Mutex<Option<AskConsoleHook>> = std::sync::Mutex::new(None);

/// Ask the person at the terminal while the script itself arrives on stdin; None when no one is there (output captured, no console, or prompts turned off).
pub fn ask_console(prompt: &str, yes_no: bool) -> Option<String> {
    #[cfg(test)]
    if let Some(f) = TEST_ASK_CONSOLE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        return f(prompt);
    }
    use std::io::IsTerminal;
    if std::env::var("LLM_HARNESS_NO_PROMPT").map_or(false, |v| !v.is_empty()) || agent_mode() {
        return None;
    }
    if !std::io::stdout().is_terminal() {
        // Comment (decision): desk_act runs user-approved ('y') scripts with stdout=PIPE so output streams inside the desk tab; pressing 'y' in the desk tab IS the user's terminal confirmation for yes/no directives (@TAKEOVER, @ROLE, @ATTACH, @PEER, @STEWARD, etc.), whereas free-text prompts (URL, R/U/E) still need a real tty (2026-12-17)
        if yes_no && std::env::var("LLM_HARNESS_DESK_APPROVED").as_deref() == Ok("1") {
            return Some("y".into());
        }
        return None;
    }
    let was_tracking = tty_focus_active();
    if was_tracking {
        stop_tty_focus(true);
    }
    // Comment (workaround): PM-188 (2026-12-23): a run waiting for this answer told the hang note 'between steps', so a question nobody saw looked like a hang
    let _place = super::footer_more::hang_place(super::footer_more::question_place(prompt));
    let ans = (|| -> std::io::Result<String> {
        let (tin, tout) = if cfg!(windows) { ("CONIN$", "CONOUT$") } else { ("/dev/tty", "/dev/tty") };
        let fi = std::fs::File::open(tin)?;
        let mut fo = std::fs::OpenOptions::new().write(true).open(tout)?;
        std::io::stdout().flush()?;
        drain_console(&fi);
        fo.write_all(py_text_nl(prompt).as_bytes())?;
        fo.flush()?;
        let mut line = String::new();
        std::io::BufReader::new(&fi).read_line(&mut line)?;
        Ok(line.trim().to_string())
    })()
    .ok();
    if was_tracking {
        start_tty_focus(true);
    }
    ans
}

/// Journaled scripts of one chat (or of no chat) from number start on, newest first.
pub fn journal_entries(start: i64, session: Option<&str>) -> Vec<Value> {
    let want = session.filter(|s| !s.is_empty());
    let mut out: Vec<Value> = history_jsons("*.json")
        .iter()
        .map(|p| load_json(p, Value::Null))
        .filter(|e| truthy(e) && e.get("num").and_then(Value::as_i64).unwrap_or(-1) >= start && e.get("session").and_then(Value::as_str).filter(|s| !s.is_empty()) == want)
        .collect();
    out.sort_by(|a, b| b["num"].as_i64().cmp(&a["num"].as_i64()));
    out
}

/// R(eplay), U(ndo) or E(xecute again) for a pasted script that already ran, asked at the terminal; R when no one can answer.
pub fn repaste_choice(rid: &str, session: Option<&str>) -> String {
    let chat = session.filter(|s| !s.is_empty()).map_or(String::new(), |s| format!(" (chat {})", s));
    let ans = ask_console(&format!("\nThis script already ran: [{}]{}.\n  [R] replay its saved output   (Enter = R)\n  [U] undo it, and everything this chat did after it\n  [E] execute it again\n> ", rid, chat), false);
    let a: String = ans.filter(|a| !a.is_empty()).unwrap_or_else(|| "R".into()).chars().take(1).collect::<String>().to_uppercase();
    if ["R", "U", "E"].contains(&a.as_str()) { a } else { "R".into() }
}

/// Undo every journaled script of this chat from number start on, newest first, after a preview and the user's yes; committed scripts are kept.
pub fn undo_from(start: i64, session: Option<&str>, state: &Value) {
    let all_undone = |e: &Value| e.get("files").and_then(Value::as_object).map_or(true, |m| m.values().all(|f| f.get("undone").map_or(false, truthy)));
    let live: Vec<Value> = journal_entries(start, session).into_iter().filter(|e| !all_undone(e)).collect();
    let ct = state.get("committed_through").and_then(Value::as_i64).unwrap_or(0);
    let (kept, todo): (Vec<&Value>, Vec<&Value>) = live.iter().partition(|e| e["num"].as_i64().unwrap_or(0) <= ct);
    print(&format!("\n=== UNDO FROM SCRIPT {} (chat {}) ===", start, session.filter(|s| !s.is_empty()).unwrap_or("none")));
    for e in &todo {
        let f = file_names(e).iter().map(|r| format!("/{}", r)).collect::<Vec<_>>().join(", ");
        print(&format!("  [{}] {}: {}", pystr(&e["id"]), e.get("title").map_or(String::new(), pystr), if f.is_empty() { "no files".to_string() } else { f }));
    }
    for e in &kept {
        print(&format!("  [KEPT] [{}] {} is already committed; undo leaves committed work alone", pystr(&e["id"]), e.get("title").map_or(String::new(), pystr)));
    }
    if todo.is_empty() {
        print("  nothing to undo: no uncommitted file changes from this chat since that script");
        return;
    }
    let ans = ask_console(&format!("  What this is: it restores the files these scripts changed to how they were before; committed work is kept.\nUndo these {} script(s)? (y/n) ", todo.len()), true).unwrap_or_default().to_lowercase();
    if !ans.starts_with('y') {
        print("  [UNDO CANCELLED] nothing was changed");
        return;
    }
    for e in &todo {
        run_undo(&e["num"].to_string(), state);
    }
    print(&format!("  -> the files are back to how they were before script {}; in the chat, continue from the message before it.", start));
}

/// @UNDO <n> | /old -> /new: copy a file as it was before that script to another path; the original path is left as it is. A destination ending in / (or several matches) takes each file's own name.
pub fn recover_to(rel: &str, fl: &Value, entry: &Value, dest: &str, matches: usize) {
    let target = if dest.ends_with('/') || matches > 1 { format!("{}/{}", dest.trim_end_matches('/'), os_path_basename(rel)) } else { dest.to_string() };
    let holder = current_session().and_then(|me| scope_owner(&target, Some(&me), None).0).filter(|h| !h.is_empty());
    if safe_rel(&target, false).is_none() {
        print(&format!("  [RECOVER SKIPPED] /{} is outside the workspace or inside git or harness internals", target));
    } else if fl["pre"].is_null() {
        print(&format!("  [RECOVER SKIPPED] /{} did not exist before [{}], so there is nothing to copy", rel, pystr(&entry["id"])));
    } else if std::path::Path::new(&target).exists() {
        print(&format!("  [RECOVER SKIPPED] /{} already exists; pick a free path", target));
    } else if let Some(h) = holder {
        print(&format!("  [RECOVER SKIPPED] /{} is inside session {}'s scope{}; ask them, or the user", target, h, chat_link(&h)));
    } else {
        let raw = unpack(fl["pre"].as_str()).unwrap_or_default();
        let (text, meta) = decode_bytes(&raw);
        let fixed = ensure_line1_header(&target, &text).0;
        let data = if fixed != text { encode_text(&fixed, &meta) } else { raw };
        restore_pre(&target, Some(&data), fl["mode"].as_u64().map(|m| m as u32));
        print(&format!("  [RECOVERED] /{} -> /{} (as it was before [{}])", rel, target, pystr(&entry["id"])));
    }
}

/// What loan_undo_allowed answers: None (no loan, the usual skip), False (the user said no or no one could answer), or the files to undo.
pub enum LoanUndo {
    NotLoan,
    Refused,
    Files(Vec<String>),
}

/// For an undo of a script another session ran: NotLoan when that session never borrowed this session's work (or the script touched none of it), so the usual skip applies; otherwise the user is asked at the terminal, naming the script, the borrower and the returned files, and the answer gives the files to undo (Enter) or Refused (n, or no terminal).
pub fn loan_undo_allowed(e: &Value) -> LoanUndo {
    let Some(me) = current_session() else { return LoanUndo::NotLoan };
    let reg = load_json(&sessions_path(), json!({}));
    let rec = reg.get(&me).filter(|r| truthy(r)).cloned().unwrap_or(json!({}));
    let holder = e.get("session").cloned().unwrap_or(Value::Null);
    let loans: Vec<&Value> = rec.get("returned_loans").and_then(Value::as_array).map_or(Vec::new(), |a| a.iter().filter(|ln| ln.get("holder").unwrap_or(&Value::Null) == &holder).collect());
    let files: Vec<String> = file_names(e)
        .into_iter()
        .filter(|r| loans.iter().any(|ln| ln.get("paths").and_then(Value::as_array).map_or(false, |ps| ps.iter().any(|p| path_in(r, p.as_str().unwrap_or(""))))))
        .collect();
    if files.is_empty() {
        return LoanUndo::NotLoan;
    }
    let listed = files.iter().map(|r| format!("/{}", r)).collect::<Vec<_>>().join(", ");
    let ans = ask_console(&format!("\nSession {} asks to undo [{}] ({}), which {} ran while it borrowed this session's work; it changed {}.\n  What this is: the files return to how they were before that script ran.\n  If you agree: only those files are restored; nothing else changes.\nPress Enter to undo those files, or type n to leave them: ", me, pystr(&e["id"]), e.get("title").map_or(String::new(), pystr), pystr(&holder), listed), true);
    let Some(ans) = ans else {
        print(&format!("\n  [UNDO SKIPPED] [{}] was run by {} while it borrowed this work; undoing it needs the user's answer at a terminal", pystr(&e["id"]), pystr(&holder)));
        return LoanUndo::Refused;
    };
    if !["", "y", "yes"].contains(&ans.trim().to_lowercase().as_str()) {
        print(&format!("\n  [UNDO SKIPPED] [{}]: the user answered no", pystr(&e["id"])));
        return LoanUndo::Refused;
    }
    LoanUndo::Files(files)
}

/// Reverse journaled scripts newest-first: exact snapshot restore when the file is unchanged since, else reverse-diff.
pub fn run_undo(spec: &str, state: &Value) {
    let (spec, only_s) = spec.split_once('|').unwrap_or((spec, ""));
    let clean = |s: &str| s.trim().replace('\\', "/").trim_start_matches('/').to_string();
    let mut only: Vec<(String, Option<String>)> = Vec::new();
    for part in only_s.split(',') {
        let (src, dst) = match part.split_once("->") {
            Some((a, b)) => (clean(a), Some(clean(b))),
            None => (clean(part), None),
        };
        if !src.is_empty() {
            only.push((src, dst));
        }
    }
    let nums: Vec<i64> = DIGITS.find_iter(spec).map(|m| m.as_str().parse().unwrap_or(i64::MAX)).collect();
    if nums.is_empty() {
        print(&format!("  [UNDO ERROR] expected '@UNDO <hi>..<lo>' or '@UNDO <num>', optionally followed by '| /path', got: {}", spec));
        return;
    }
    let (hi, lo) = (*nums.iter().max().unwrap(), *nums.iter().min().unwrap());
    let mut seen = 0;
    let me = current_session();
    let ct = state.get("committed_through").and_then(Value::as_i64).unwrap_or(0);
    let in_only = |r: &str| only.iter().any(|(s, _)| path_in(r, s));
    let mut paths = history_jsons("*.json");
    paths.sort();
    paths.reverse();
    for path in &paths {
        let mut e = load_json(path, Value::Null);
        let num = e.get("num").and_then(Value::as_i64).unwrap_or(-1);
        if !truthy(&e) || !(lo <= num && num <= hi) {
            continue;
        }
        let mut limit: Option<Vec<String>> = None;
        let owner = e.get("session").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from);
        if let (Some(me), Some(owner)) = (me.as_deref(), owner.as_deref()) {
            if owner != me {
                // Comment (decision): another chat's script stays out of reach, except a borrower's script on work it gave back: its owner may undo that, only on the user's own answer at the terminal, and only the returned files
                match loan_undo_allowed(&e) {
                    LoanUndo::NotLoan => {
                        print(&format!("\n  [UNDO SKIPPED] [{}] belongs to session {}; undo it from that session.", pystr(&e["id"]), owner));
                        continue;
                    }
                    LoanUndo::Refused => continue,
                    LoanUndo::Files(f) => limit = Some(f),
                }
            }
        }
        let files = file_names(&e);
        if !only.is_empty() && !files.iter().any(|r| in_only(r)) {
            continue;
        }
        seen += 1;
        print(&format!("\n=== REVERSING [{}: {}] ===", pystr(&e["id"]), pystr(&e["title"])));
        if num <= ct {
            print("  NOTE: this script was already committed; undo only edits the working tree.");
        }
        let hunks: Vec<Value> = e.get("hunks").and_then(Value::as_array).cloned().unwrap_or_default();
        for rel in &files {
            if !only.is_empty() && !in_only(rel) {
                continue;
            }
            if let Some(l) = &limit {
                if !l.contains(rel) {
                    print(&format!("  [UNDO SKIPPED] /{} is {}'s own file, not part of the returned work", rel, owner.clone().unwrap_or_else(|| "None".into())));
                    continue;
                }
            }
            if let Some(h) = me.as_deref().and_then(|m| scope_owner(rel, Some(m), None).0).filter(|h| !h.is_empty()) {
                print(&format!("  [UNDO SKIPPED] /{} is inside session {}'s scope{}; ask them, or the user, before undoing it", rel, h, chat_link(&h)));
                continue;
            }
            let fl = e["files"][rel.as_str()].clone();
            let dest = if only.is_empty() { None } else { only.iter().find(|(s, d)| d.is_some() && path_in(rel, s)).and_then(|(_, d)| d.clone()) };
            if let Some(dest) = dest {
                recover_to(rel, &fl, &e, &dest, files.iter().filter(|r| in_only(r)).count());
                continue;
            }
            if fl.get("undone").map_or(false, truthy) {
                print(&format!("  [ALREADY UNDONE] /{}", rel));
            } else if sha_of(rel).map_or(Value::Null, Value::String) == fl["post_sha"] {
                restore_pre(rel, unpack(fl["pre"].as_str()).as_deref(), fl["mode"].as_u64().map(|m| m as u32));
                e["files"][rel.as_str()]["undone"] = json!(true);
                print(&format!("  [RESTORED] /{} (exact pre-script snapshot{})", rel, if fl["pre"].is_null() { "; file removed" } else { "" }));
            } else {
                let hs: Vec<&Value> = hunks.iter().rev().filter(|h| sv(h, "file") == rel && sv(h, "type") == "hunk" && sv(h, "status") == "OK").collect();
                if hs.is_empty() || !os_path_isfile(rel) {
                    print(&format!("  [SKIPPED] /{} changed after this script; undo the later scripts first or restore it by hand", rel));
                    continue;
                }
                let (mut text, meta) = decode_bytes(&read_bytes(rel).unwrap_or_else(|e| panic!("OSError: {}", e)));
                let mut done = true;
                for h in hs {
                    if !h.get("replace").map_or(false, truthy) {
                        done = false;
                        print(&format!("  [MANUAL] /{} | {} | deleted block cannot be re-placed automatically:\n{}", rel, pystr(&h["label"]), pystr(&h["find"])));
                        continue;
                    }
                    let scope = if sv(h, "scope").trim().to_uppercase() == "EOF" { "TOP".to_string() } else { sv(h, "scope").to_string() };
                    let (t, st, detail) = apply_match(rel, &text, Some(&scope), sv(h, "replace"), sv(h, "find"));
                    text = t;
                    done = done && st == "OK";
                    let extra = match detail {
                        Some(d) if !d.is_empty() && st != "OK" => format!(" | {}", d),
                        _ => String::new(),
                    };
                    print(&format!("  [{}] /{} | {}{}", if st == "OK" { "REVERSED".to_string() } else { format!("SKIPPED: {}", st) }, rel, pystr(&h["label"]), extra));
                }
                write_bytes(rel, &encode_text(&text, &meta)).unwrap_or_else(|e| panic!("OSError: {}", e));
                e["files"][rel.as_str()]["undone"] = json!(done);
            }
        }
        save_json(path, &e);
    }
    if seen == 0 {
        let what = if only.is_empty() { String::new() } else { format!(" that changed {}", only.iter().map(|(s, _)| format!("/{}", s)).collect::<Vec<_>>().join(", ")) };
        print(&format!("  [UNDO] no journaled scripts in range {}..{}{}", hi, lo, what));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::io::pack;

    #[test]
    fn journal_round_trip() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let back = std::env::current_dir().unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").into());
        let dir = std::env::temp_dir().join(format!("r1_journal_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        crate::storage::make_dirs(&dir).unwrap();
        // Comment (constraint): the write log goes under the cwd's .llm_harness; from the crate folder this test left writes.log in the source tree
        std::env::set_current_dir(&dir).unwrap();
        gset(&HISTORY_DIR, &dir.to_string_lossy());
        let f = dir.join("work.txt");
        let rel = f.to_string_lossy().into_owned();
        std::fs::write(&f, "new\n").unwrap();
        let p = json!({"id": "C-7", "num": 7, "title": "t", "session": null, "session_aim": null}).as_object().unwrap().clone();
        let mut files_log = Map::new();
        files_log.insert(rel.clone(), json!({"pre": pack(Some(b"old\n")), "mode": null, "post_sha": sha_of(&rel), "undone": false}));
        save_history(&p, "payload", vec![], files_log);
        assert!(history_path(7).unwrap().ends_with("0007_C-7.json"));
        assert_eq!(journal_entries(0, None).len(), 1);
        assert_eq!(journal_entries(8, None).len(), 0);
        run_undo("7", &json!({}));
        let restored = std::fs::read_to_string(&f).unwrap();
        let e = load_json(&history_path(7).unwrap(), Value::Null);
        std::env::set_current_dir(&back).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(restored, "old\n");
        assert_eq!(e["files"][rel.as_str()]["undone"], json!(true));
    }
}
