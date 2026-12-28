// /llm_harness/rust/crates/harness-core/src/engine/r2/desk.rs
// harness.py 9772-9903: desk tab colours, network-drive detection, the desk folder and its file names, when the desk is used, and its queue.

use super::pyutil::*;
use super::stubs::*;
use crate::engine::common::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};

pub const DESK_AGENT_ENV: [&str; 7] = ["LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_SWARM_TOKEN"];

/// ANSI colour, for the desk tab only: nothing a chat reads carries it.
pub fn paint(text: &str, code: &str) -> String {
    if code.is_empty() { text.to_string() } else { format!("\x1b[{code}m{text}\x1b[0m") }
}

static RED_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"^(\[(REFUSED|ERROR|FAIL|FAILED|MALFORMED|CONFLICT|RULE ERROR|SKIPPED|MISMATCH|AMBIGUOUS|ROLLED BACK|COMMIT HELD|PUSH HELD|REPO HELD|RELEASE REFUSED|SCOPE ALERT|REPLAY|WAIT_BROKEN|[A-Z_ ]*REFUSED)\b|FAIL\b|This script already ran\b|.*already running\b)").unwrap()
});
static EXIT_RE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"\[exit [1-9]").unwrap());
static GREEN_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"^(\[(OK|COMMITTED|PUSHED|PULLED|PASS|KEPT|SCOPE|ASSIGNED|NOTE EDITED|INSTALLED|SHARED COMMITTED|VERDICT|SENT|MSG_ACK|ATTACH REGISTERED|SESSION CREATED|GOAL SET)\b|PASS\b)").unwrap()
});
static YELLOW_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"^(\[(TIP|WARN|WARNING|STALE|DESK HINT|CONFIRM|REVISIT|FRAGMENTED|COMMENT|KB FORMAT|VERDICT TIP|CHANGED|NEW)\b|->)").unwrap()
});
static TOC_LINE_RE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^(\s*)(L\d+:)(\s*.*)$").unwrap());
static GREP_HIT_RE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^(\s*)(/[^\s:]+:\d+:)(\s*.*)$").unwrap());
static TIMING_RE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^\(\d+(?:\.\d+)?s\)$").unwrap());

/// The colour of one line of harness output (shared by desk tab, swarm watch, and manual chat terminals):
/// headers cyan, results green, refusals and failures red, tips/warnings/next steps yellow,
/// probe/TOC/grep/tree lines structured in cyan/dim, metadata dim.
pub fn paint_line(line: &str) -> String {
    if line.contains("\x1b[") {
        return line.to_string();
    }
    let s = line.trim_start();
    if s.starts_with("===") {
        return paint(line, "1;36");
    }
    if s.starts_with("--- [") {
        return paint(line, "36");
    }
    if RED_RE.is_match(s) || EXIT_RE.is_match(s) {
        return paint(line, "1;31");
    }
    if GREEN_RE.is_match(s) || s.contains("[exit 0") {
        return paint(line, "32");
    }
    if YELLOW_RE.is_match(s) {
        return paint(line, "33");
    }
    if let Some(c) = TOC_LINE_RE.captures(line) {
        return format!("{}{}{}", &c[1], paint(&c[2], "36"), &c[3]);
    }
    if let Some(c) = GREP_HIT_RE.captures(line) {
        return format!("{}{}{}", &c[1], paint(&c[2], "36"), &c[3]);
    }
    if s.starts_with("├──") || s.starts_with("└──") || s.starts_with("│") || s.starts_with("|--") || s.starts_with("`--") {
        let indent = &line[..line.len() - s.len()];
        if let Some((head, desc)) = s.split_once(" (") {
            return format!("{}{}{}", indent, paint(head, "36"), paint(&format!(" ({desc}"), "2"));
        }
        return format!("{}{}", indent, paint(s, "36"));
    }
    if s.starts_with("[L1-Compact]") || TIMING_RE.is_match(s) {
        return paint(line, "2");
    }
    line.to_string()
}

pub const NETWORK_FS: [&str; 9] = ["fuse.sshfs", "sshfs", "nfs", "nfs4", "cifs", "smb3", "smbfs", "9p", "fuse.rclone"];
pub static _NETWORK_SEEN: LazyLock<Mutex<HashMap<String, bool>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetDriveTypeW(root: *const u16) -> u32;
}

/// os.path.splitdrive on Windows: 'C:' or '\\server\share'.
fn splitdrive_nt(p: &str) -> String {
    let n = p.replace('/', "\\");
    if n.starts_with("\\\\") {
        let rest = &n[2..];
        let mut it = rest.match_indices('\\');
        return match it.next() {
            Some((i, _)) => match rest[i + 1..].find('\\') {
                Some(j) => n[..2 + i + 1 + j].to_string(),
                None => n.clone(),
            },
            None => String::new(),
        };
    }
    if n.chars().nth(1) == Some(':') { n.chars().take(2).collect() } else { String::new() }
}

/// Whether a folder is on a network drive; LLM_HARNESS_DESK_NETWORK=1 or 0 decides it, for the tests.
pub fn path_on_network(path: &str) -> bool {
    if let Ok(f @ ("0" | "1")) = std::env::var("LLM_HARNESS_DESK_NETWORK").as_deref() {
        return f == "1";
    }
    let full = abspath(path);
    if let Some(v) = _NETWORK_SEEN.lock().unwrap().get(&full) {
        return *v;
    }
    let remote = if cfg!(windows) {
        let drive = splitdrive_nt(&full);
        drive.starts_with("\\\\") || (!drive.is_empty() && drive_is_remote(&drive))
    } else {
        let mut best = (String::new(), String::new());
        if let Ok(m) = std::fs::read_to_string("/proc/mounts") {
            for line in m.lines() {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() > 2 && (full == parts[1] || full.starts_with(&format!("{}/", parts[1].trim_end_matches('/')))) && parts[1].len() >= best.0.len() {
                    best = (parts[1].to_string(), parts[2].to_string());
                }
            }
        }
        NETWORK_FS.contains(&best.1.as_str())
    };
    _NETWORK_SEEN.lock().unwrap().insert(full, remote);
    remote
}

fn drive_is_remote(drive: &str) -> bool {
    #[cfg(windows)]
    {
        let w: Vec<u16> = format!("{drive}\\").encode_utf16().chain([0]).collect();
        return unsafe { GetDriveTypeW(w.as_ptr()) } == 4;
    }
    #[allow(unreachable_code)]
    {
        let _ = drive;
        false
    }
}

/// Queue, results and tab records of the desk tabs (one per chat): in the project's shared folder, or, for a project on a network drive, in a folder of its own on this computer.
pub fn desk_dir() -> String {
    // Comment (decision): another project on an sshfs drive had a laggy desk tab and duplicated tabs (2026-12-11): the view reads this folder several times a second and its beat arrived late over the network, so a chat's run took the open tab for closed and opened another; the desk only serves this computer's own tabs, so its records stay local
    let sd = g(&SHARED_DIR);
    if path_on_network(&sd) {
        let full = normcase(&abspath(&sd));
        let b = basename(&dirname(&abspath(&sd))).to_string();
        let nm = regex::Regex::new(r"[^A-Za-z0-9_.-]+").unwrap().replace_all(if b.is_empty() { "project" } else { &b }, "-").to_string();
        return join(&[&home_dir(), "desk", &format!("{}-{}", cprefix(&nm, 30), &sha1_hex(full.as_bytes())[..10])]);
    }
    join(&[&sd, "desk"])
}

pub fn desk_name(session: &str) -> String {
    let s = if session.is_empty() { "chat" } else { session };
    cprefix(&regex::Regex::new(r"[^A-Za-z0-9_-]+").unwrap().replace_all(s, "_"), 60).to_string()
}

pub fn desk_tab_path(session: &str) -> String {
    join(&[&desk_dir(), &format!("_tab_{}.json", desk_name(session))])
}

pub fn desk_item_path(item: &Value) -> String {
    join(&[&desk_dir(), &format!("{}.{}.json", desk_name(&vtext(vget(item, "session"))), py_str(vget(item, "id")))])
}

pub fn desk_result_path(item: &Value) -> String {
    join(&[&desk_dir(), &format!("{}.{}.done.json", desk_name(&vtext(vget(item, "session"))), py_str(vget(item, "id")))])
}

fn env_is(k: &str, v: &str) -> bool {
    std::env::var(k).map(|x| x == v).unwrap_or(false)
}

/// The desk works on Windows, where the user has a console to open a tab in; LLM_HARNESS_DESK=0 keeps the old hand-over text, and a swarm worker never opens one.
pub fn desk_available() -> bool {
    // Comment (constraint): LLM_HARNESS_DESK_TEST_TAB=1 is for the test suite only: it makes the desk available anywhere and opens no tab, so a test can answer the queue itself
    (cfg!(windows) || env_is("LLM_HARNESS_DESK_TEST_TAB", "1")) && !env_is("LLM_HARNESS_DESK", "0") && !std::env::var("LLM_HARNESS_SWARM_WORKER").map(|v| !v.is_empty()).unwrap_or(false)
}

/// True for an untrusted auto-shell script the harness would refuse for the user to paste: it changes files or git (@GIT_STATUS is only a read).
pub fn desk_wanted(p: &Value) -> bool {
    let seen = strs(vget(p, "seen"));
    let edits = ["@FILE", "@NEW_FILE", "@DELETE_FILE", "@RENAME", "@TEXT_REPLACE"].iter().any(|e| seen.iter().any(|s| s == e));
    edits || truthy(vget(p, "git")) || truthy(vget(p, "git_init"))
}

/// True when the user trusted this session in an earlier chat: the refusal then leads with the --trust offer, as before.
pub fn desk_trust_elsewhere(p: &Value) -> bool {
    let all = load_json(Path::new(&trust_path()), json!({}));
    let tr = vget(&all, &trust_key());
    let hid = host_session_id();
    let ths = vget(tr, "host_session_id");
    !hid.is_empty() && truthy(vget(p, "session")) && vget(tr, "session") == vget(p, "session") && !(ths.is_null() || ths.as_str() == Some(hid.as_str()))
}

static WS_RE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^\s*@WORKSPACE\b").unwrap());
static HDR_RE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^\s*@(SCRIPT|SESSION)\b").unwrap());
static SCR_RE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^\s*@SCRIPT\b").unwrap());
static SES_RE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^\s*@SESSION\b").unwrap());

static SCR_NUM_RE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^(\s*@SCRIPT\s+\[[A-Za-z]+)-\d+").unwrap());

/// The text the desk shows and runs: the chat's script with '@WORKSPACE <project>' (and '@SESSION <session>' when given and missing) near the top.
pub fn desk_script(raw: &str, ws: &str, session: &str) -> String {
    let mut lines: Vec<String> = raw.replace('\r', "").split('\n').map(String::from).collect();
    // Comment (decision): 2026-12-28: a script waits here while its chat goes on, so the number written in it is used by then and the user's y would be refused as a duplicate; without it the script takes a free number when it runs
    if let Some(l) = lines.iter_mut().find(|l| SCR_RE.is_match(l)) {
        *l = SCR_NUM_RE.replace(l, "$1").into_owned();
    }
    if !lines.iter().any(|l| WS_RE.is_match(l)) {
        // Comment (decision): a script that began with @GIT_COMMIT got the line inside its path list, which closed the list early, and the commit was dropped with only a warning (2026-12-15); it goes second only after a one-line header (@SCRIPT or @SESSION), else first
        let at = if HDR_RE.is_match(&lines[0]) { 1 } else { 0 };
        lines.insert(at, format!("@WORKSPACE {ws}"));
    }
    if !session.is_empty() && !lines.iter().any(|l| SES_RE.is_match(l)) {
        let idx = lines.iter().position(|l| WS_RE.is_match(l)).map(|i| i + 1).unwrap_or(if SCR_RE.is_match(&lines[0]) { 1 } else { 0 });
        lines.insert(idx, format!("@SESSION {session}"));
    }
    lines.join("\n")
}

/// Put a chat's script in its desk queue. -> the queued item.
pub fn desk_queue(session: &str, raw: &str, ws: &str) -> Value {
    makedirs(&desk_dir());
    let item = json!({"id": format!("{}-{}", (now() * 1000.0) as i64, &sha1_hex(raw.as_bytes())[..6]), "session": session, "host": host_session_id(), "ws": ws, "script": desk_script(raw, ws, session), "at": now()});
    let _ = save_json(Path::new(&desk_item_path(&item)), &item);
    item
}

/// The item already waiting in this chat's desk tab with this very script or command, or None.
pub fn desk_queued_same(session: &str, script: &str) -> Option<Value> {
    // Comment (decision): the owner's desk tab showed the same --trust command twice, sent again by the chat when no tab appeared (2026-12-10)
    desk_pending(session).into_iter().find(|it| vget(it, "script").as_str() == Some(script))
}

pub fn desk_same_note(item: &Value) -> String {
    format!("  [DESK] the same {} already waits in the desk tab (queued {}), so no second copy was queued: this run waits on that one", if truthy(vget(item, "argv")) { "command" } else { "script" }, strftime("%H:%M", &localtime(py_float(vget(item, "at")))))
}

static ITEM_RE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^\d+-[0-9a-f]{6}\.json$").unwrap());

/// The scripts queued for this chat's desk tab that have no result yet, oldest first.
pub fn desk_pending(session: &str) -> Vec<Value> {
    let (d, pre) = (desk_dir(), format!("{}.", desk_name(session)));
    let mut names: Vec<String> = if isdir(&d) { std::fs::read_dir(&d).map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default() } else { vec![] };
    names.sort();
    let mut out = vec![];
    for f in names {
        if !(f.starts_with(&pre) && ITEM_RE.is_match(&f[pre.len()..])) {
            continue;
        }
        let item = load_json(Path::new(&join(&[&d, &f])), Value::Null);
        if item.is_object() && vget(&item, "session").as_str() == Some(session) && truthy(vget(&item, "id")) && !Path::new(&desk_result_path(&item)).exists() {
            out.push(item);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paint_and_names() {
        assert_eq!(paint_line("=== X"), "\x1b[1;36m=== X\x1b[0m");
        assert_eq!(paint_line("  [REFUSED] no"), "\x1b[1;31m  [REFUSED] no\x1b[0m");
        assert_eq!(paint_line("x [exit 2 | 1s]"), "\x1b[1;31mx [exit 2 | 1s]\x1b[0m");
        assert_eq!(paint_line("[OK] y"), "\x1b[32m[OK] y\x1b[0m");
        assert_eq!(paint_line("-> do"), "\x1b[33m-> do\x1b[0m");
        assert_eq!(paint_line("--- [On-Disk Lines 1-10] ---"), "\x1b[36m--- [On-Disk Lines 1-10] ---\x1b[0m");
        assert_eq!(paint_line("  L12: fn foo()"), "  \x1b[36mL12:\x1b[0m fn foo()");
        assert_eq!(paint_line("  /src/a.rs:9: hit"), "  \x1b[36m/src/a.rs:9:\x1b[0m hit");
        assert!(paint_line("  |-- /src (Code)").contains("\x1b[36m|-- /src\x1b[0m"));
        assert!(paint_line("  [VERDICT] ok").starts_with("\x1b[32m"));
        assert_eq!(paint_line("  (0.1s)"), "\x1b[2m  (0.1s)\x1b[0m");
        assert_eq!(paint_line("plain"), "plain");
        assert_eq!(desk_name("a b/c"), "a_b_c");
        assert_eq!(desk_name(""), "chat");
        assert_eq!(splitdrive_nt("C:\\x\\y"), "C:");
        assert_eq!(splitdrive_nt("\\\\srv\\share\\x"), "\\\\srv\\share");
    }

    #[test]
    fn script_headers() {
        assert_eq!(desk_script("@GIT_COMMIT x\r\n/a", "/p", ""), "@WORKSPACE /p\n@GIT_COMMIT x\n/a");
        assert_eq!(desk_script("@SCRIPT [P]\n@RUN x", "/p", "s"), "@SCRIPT [P]\n@WORKSPACE /p\n@SESSION s\n@RUN x");
        assert_eq!(desk_script("@SESSION s | a\n@RUN x", "/p", "s"), "@SESSION s | a\n@WORKSPACE /p\n@RUN x");
    }
}
