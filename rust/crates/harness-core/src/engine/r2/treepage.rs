// /llm_harness/rust/crates/harness-core/src/engine/r2/treepage.rs
// harness.py 8179-8545: the live session tree page (its fixed template, data file and logo), the registry save hook, @SESSIONS tree and print_sessions.

use super::advisors::*;
use super::contracts::*;
use super::desk::*;
use super::pyutil::*;
use super::sessions::*;
use super::sessiontree::*;
use super::state::*;
use super::stubs::*;
use super::{CURRENT_SESSION, LOCK_DEPTH, SESSIONS_SHOWN, TREE_PENDING, _FOOT_CTX};
use crate::engine::common::*;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

// Comment (workaround): the template bodies are copied verbatim from harness.py into the .txt files beside this one; the harness writes a '# /<project>/<path>' header as each file's first line, so it is dropped here
fn body(s: &'static str) -> &'static str {
    if s.starts_with("# /") {
        s.find('\n').map(|i| &s[i + 1..]).unwrap_or("")
    } else {
        s
    }
}

// Comment (decision): owner 2026-12-15 (contract C001): the page matches docs/prototypes/session_tree_live.html, the design the owner settled with proj-advisor; it holds no data, so it is the same for every registry, and reads session_tree_data.js beside it
// Comment (workaround): a Windows checkout (core.autocrlf) gives the .txt templates CRLF line ends, which include_str! keeps; Python's raw strings are LF, so the page is built with LF either way
pub static SESSION_TREE_PAGE_HEAD: LazyLock<String> = LazyLock::new(|| format!("<!doctype html>\n{}", body(include_str!("session_tree_head.txt")).replace("\r\n", "\n")));
pub static SESSION_TREE_PAGE_JS: LazyLock<String> = LazyLock::new(|| format!("<script>\n{}", body(include_str!("session_tree_js.txt")).replace("\r\n", "\n")));

/// The session tree page: a fixed template that holds no data, the same for every registry.
pub fn session_tree_html(_reg: &Value) -> String {
    format!("{}{}", *SESSION_TREE_PAGE_HEAD, *SESSION_TREE_PAGE_JS)
}

/// The tree page, beside the registry (in git mode inside .git, so it is never committed or shown as a change).
pub fn session_tree_path() -> String {
    join(&[&dirname(&sessions_path()), "session_tree.html"])
}

/// Rewrite the session tree page from the registry when it changed.
pub fn write_session_tree(reg: &Value) {
    let path = session_tree_path();
    let d = dirname(&path);
    makedirs(if d.is_empty() { "." } else { &d });
    let data_js = join(&[&d, "session_tree_data.js"]);
    for (p, text) in [(path.clone(), session_tree_html(reg)), (data_js, session_tree_data_js(reg, None))] {
        if let Ok(cur) = std::fs::read_to_string(&p) {
            if cur.replace("\r\n", "\n") == text {
                continue;
            }
        }
        let _ = std::fs::write(&p, text);
    }
    // Comment (decision): owner 2026-12-15 (M-010): the Terminal Only logo sits at the top left of the page; the page lives in project state, outside the source, so the logo is copied beside it
    // Comment (perf): owner 2026-12-16: avoid repeated stat/copyfile of logo.png across slow Docker/WSL2 bind mounts on every file_lock exit once dst already exists and is non-empty
    let dst = join(&[&d, "session_tree_logo.png"]);
    let has = std::fs::metadata(&dst).map(|m| m.is_file() && m.len() > 0).unwrap_or(false);
    if !has {
        let src = session_tree_logo_src();
        if !src.is_empty() {
            let _ = std::fs::copy(&src, &dst);
        }
    }
}

pub static _LOGO_SRC_CACHE: Mutex<Option<String>> = Mutex::new(None);

/// The Terminal Only logo (docs/assets/logo.png) beside the installed harness, else in this project; '' when neither has it.
pub fn session_tree_logo_src() -> String {
    if let Some(c) = _LOGO_SRC_CACHE.lock().unwrap().clone() {
        return c;
    }
    for base in [dirname(&abspath(&SELF_PATH)), abspath(".")] {
        let p = join(&[&base, "docs", "assets", "logo.png"]);
        if isfile(&p) {
            *_LOGO_SRC_CACHE.lock().unwrap() = Some(p.clone());
            return p;
        }
    }
    *_LOGO_SRC_CACHE.lock().unwrap() = Some(String::new());
    String::new()
}

/// save_json's hook: after this project's registry is saved, rewrite the tree page (a worktree's copy and every other file are skipped).
pub fn session_tree_after_save(path: &str, obj: &Value) {
    // Comment (decision): owner 2026-12-15: the tree is kept by code on every change of the registry; the page is only a view, so a failure to write it never fails the save
    let ap = abspath(path);
    if basename(path) == "sessions.json" && ap == abspath(&sessions_path()) {
        purge_closed_contracts(obj);
        request_session_tree();
    } else if ap == abspath(&agent_turn_path()) && isfile(&sessions_path()) {
        request_session_tree();
    } else if dirname(&ap) == abspath(&desk_dir()) && regex::Regex::new(r"^.+\.\d+-[0-9a-f]{6}(\.done)?\.json$").unwrap().is_match(basename(path)) && isfile(&sessions_path()) {
        request_session_tree();
    }
}

static TREE_BESIDE: AtomicBool = AtomicBool::new(false);
static TREE_TIMER: AtomicBool = AtomicBool::new(false);
static TREE_WRITER: Mutex<()> = Mutex::new(());

/// From here until finish_session_tree, changes of the registry reach the page from a thread beside the run, several at once.
pub fn session_tree_beside() {
    // Comment (constraint): a run saves the registry about 8 times and wrote the page after each, while its chat waited: over half a second each on an SSHFS drive (2026-12-29). A run started by the desk prints no footer, which is where the last write is made, so it keeps writing at once
    if !cfg!(test) && std::env::var("LLM_HARNESS_DESK_SESSION").map_or(true, |s| s.is_empty()) {
        TREE_BESIDE.store(true, Ordering::SeqCst);
    }
}

fn write_pending_tree() {
    let _one = TREE_WRITER.lock().unwrap_or_else(|e| e.into_inner());
    if TREE_PENDING.swap(false, Ordering::SeqCst) {
        flush_session_tree();
    }
}

/// Writes what the page still lacks; returns once no thread is writing it, so the process may end.
pub fn finish_session_tree() {
    TREE_BESIDE.store(false, Ordering::SeqCst);
    write_pending_tree();
}

/// Writes the session tree now; while this process holds a harness lock, once the last one is released; in a script's run, from a thread shortly after.
pub fn request_session_tree() {
    if LOCK_DEPTH.load(Ordering::SeqCst) > 0 {
        TREE_PENDING.store(true, Ordering::SeqCst);
    } else if TREE_BESIDE.load(Ordering::SeqCst) {
        TREE_PENDING.store(true, Ordering::SeqCst);
        if !TREE_TIMER.swap(true, Ordering::SeqCst) {
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(700));
                TREE_TIMER.store(false, Ordering::SeqCst);
                write_pending_tree();
            });
        }
    } else {
        flush_session_tree();
    }
}

/// Writes the tree from the registry as it is on disk now, under a lock of its own.
pub fn flush_session_tree() {
    if isfile(&sessions_path()) {
        if let Ok(_lock) = file_lock(&join(&[&dirname(&sessions_path()), "tree.lock"]), "flush_session_tree") {
            write_session_tree(&load_json(Path::new(&sessions_path()), json!({})));
        }
    }
}

/// Drops, for good, each delivery contract whose opening session is no longer in the saved registry.
pub fn purge_closed_contracts(reg: &Value) {
    // Comment (decision): every way a session leaves the registry (end, merge, takeover, discard) saves it through save_json, so this one hook catches them all, where a check at each of the eight removals would miss the next one added
    let (d, _) = contract_files();
    let raw = if isfile(&d) { load_json(Path::new(&d), json!({})) } else { json!({}) };
    let Some(o) = raw.as_object() else { return };
    let mut keep = serde_json::Map::new();
    for (k, c) in o {
        let drop = c.is_object() && vget(c, "kind").as_str() != Some("standing") && !vget(c, "opener").as_str().map(|op| has(reg, op)).unwrap_or(false);
        if !drop {
            keep.insert(k.clone(), c.clone());
        }
    }
    if keep.len() != o.len() {
        let _ = save_json(Path::new(&d), &Value::Object(keep));
    }
}

/// webbrowser.open(url): True when a browser was launched.
fn webbrowser_open(url: &str) -> bool {
    let r = if cfg!(windows) {
        std::process::Command::new("cmd").args(["/c", "start", "", url]).spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(url).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    r.is_ok()
}

/// @SESSIONS tree [<name>]: the sessions as the tree of who split off whom, or one of them in full, and the live page the harness keeps of it.
pub fn sessions_tree_listing(name: Option<&str>) {
    let reg = load_json(Path::new(&sessions_path()), json!({}));
    session_tree_after_save(&sessions_path(), &reg);
    let cur = CURRENT_SESSION.lock().unwrap().clone();
    if let Some(name) = name.filter(|n| !n.is_empty()) {
        println!("\n=== SESSION {} ===\n{}", name, session_tree_one(&reg, name, cur.as_deref(), None).iter().map(|x| format!("  {x}")).collect::<Vec<_>>().join("\n"));
        return;
    }
    let lines = if truthy(&reg) { session_tree_lines(&reg, cur.as_deref(), None) } else { vec!["no sessions yet in this project".to_string()] };
    let url = format!("file:///{}", abspath(&session_tree_path()).replace('\\', "/").trim_start_matches('/'));
    // Comment (decision): owner 2026-12-15 (M-008): launching the page should be obvious and point at the installed page in project state, never the source; a user's run opens it in the browser, a chat's run only prints the link, so a chat never pops windows up
    let opened = if !agent_mode() { webbrowser_open(&url) } else { false };
    println!("\n=== SESSION TREE (built by the harness from its registry: a session hangs under the one that split it off; one opened with a plain @SESSION is a root, under the user; '@SESSIONS tree <name>' shows one in full) ===\n{}\n  page: {} ({}live: it reads the harness's data again every 2 seconds, keeping its scroll, filters and open panel)", lines.iter().map(|x| format!("  {x}")).collect::<Vec<_>>().join("\n"), url, if opened { "opened in your browser; " } else { "" });
}

pub fn print_sessions(current: Option<&str>, full: bool) {
    SESSIONS_SHOWN.store(true, Ordering::SeqCst);
    let reg = load_json(Path::new(&sessions_path()), json!({}));
    if !truthy(&reg) {
        return;
    }
    {
        let mut c = _FOOT_CTX.lock().unwrap();
        c.session = Some(current.map(String::from));
        c.reg = Some(reg.clone());
        c.full = full;
    }
    footer_rules_print(&["THIS SESSION", "NAME CHECK", "WAITING_MSG", "WAITING ON", "WAITING ON YOU", "DEADLOCK", "LISTEN", "WOKE"]);
    if let Some(line) = current.filter(|_| super::desk::desk_available()).and_then(|c| super::deskchannel::desk_state_line(c, ".")) {
        println!("=== {line} ===");
    }
    if current.map(|c| has(&reg, c)).unwrap_or(false) {
        footer_rules_print(&["UNSETTLED CLASH"]);
    }
    footer_rules_print(&["INHERITED", "DELEGATED", "YOU ARE THE PROJECT'S ADVISOR", "ADVISOR", "SPLIT FROM", "CONTRACTS", "LENT", "BORROWING", "MILESTONES"]);
    for line in current.map(crate::engine::r3::split::split_announce).unwrap_or_default() {
        println!("=== {line} ===");
    }
    let mine = current.map(|c| vget(&reg, c).clone()).filter(truthy).unwrap_or_else(|| json!({}));
    let older = vget(&mine, "milestones").as_array().map(|a| a.len()).unwrap_or(0) as i64 - recent_milestones(&mine).len() as i64;
    if older > 0 {
        ctx("milestone", &format!("{older} older"), "held back", "older than a week or before the last three");
    }
    footer_rules_print(&["OTHER SESSIONS"]);
    let mut c = _FOOT_CTX.lock().unwrap();
    *c = super::FootCtx { session: None, reg: None, state: None, full: false };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_template_is_verbatim() {
        let page = format!("{}{}", *SESSION_TREE_PAGE_HEAD, *SESSION_TREE_PAGE_JS);
        assert!(page.starts_with("<!doctype html>\n<html lang=\"en\"><head>"));
        assert!(page.contains("</aside></div>\n<script>\n// The live session tree"));
        assert!(page.ends_with("</script>\n</body></html>\n"));
        assert!(!page.contains("# /"));
    }
}
