// /llm_harness/rust/crates/harness-desk/src/web.rs
//! Terminal-Only Web UI server & Phase 1 static bundle exporter (`C004`, `docs/specs/web-ui.md`).
//! Zero external HTTP crate dependencies: uses `std::net::TcpListener` bound to `127.0.0.1`
//! by default (opt-in `--lan` -> `0.0.0.0`) with a per-run bearer token.

use crate::queue::{append_desk_done, list_pending, queue_dir, DeskItem};
use crate::runner::{run_shell_capture_with_timeout, RunOutcome};
use crate::trust::{
    apply_review_action, list_checkpoint_commits, start_trust, stop_trust, ReviewAction,
    TrustRecord, TrustStore,
};
use harness_core::hunk::write_atomic;
use harness_git::git::{git_current_branch, git_status_porcelain};
use harness_git::messages::MessageQueue;
use harness_git::scope::SessionRegistry;
use harness_rules::contracts::ContractStore;
use harness_rules::notes::{add_note, parse_notes, remove_note};
use serde::{Deserialize, Serialize};
use std::collections::hash_map::RandomState;
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_BODY_BYTES: usize = 256 * 1024;
const EMBEDDED_LOGO: &[u8] = include_bytes!("../../../../docs/assets/logo.png");
const EMBEDDED_SPA: &str = include_str!("ui.html");

#[derive(Debug, Clone, Serialize)]
pub struct UiSession {
    pub name: String,
    pub aim: String,
    pub roles: Vec<String>,
    pub lens: Option<String>,
    pub scope_paths: Vec<String>,
    pub dirty_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiContract {
    pub id: String,
    pub advisor: String,
    pub target_glob: String,
    pub body: String,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiMessage {
    pub id: String,
    pub from: String,
    pub to: String,
    pub body: String,
    pub acked: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiCommit {
    pub sha: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiTrust {
    pub active: Option<TrustRecord>,
    pub commits: Vec<UiCommit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiDeskDone {
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub approved: bool,
    #[serde(default)]
    pub exit: i32,
    #[serde(default)]
    pub at: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiNote {
    pub id: String,
    pub owner: String,
    pub body: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiState {
    pub project: String,
    pub workspace: String,
    pub goal: String,
    pub branch: String,
    pub dirty: bool,
    pub dirty_count: usize,
    pub sessions: Vec<UiSession>,
    pub waiting: Vec<DeskItem>,
    pub desk_done: Vec<UiDeskDone>,
    pub trust: UiTrust,
    pub active_contracts: usize,
    pub unread_messages: usize,
    pub contracts: Vec<UiContract>,
    pub messages: Vec<UiMessage>,
    pub notes: Vec<UiNote>,
}

fn sessions_store_path(workspace: &Path) -> PathBuf {
    workspace
        .join(".git")
        .join("llm_harness")
        .join("sessions_rs.json")
}

fn messages_store_path(workspace: &Path) -> PathBuf {
    workspace
        .join(".git")
        .join("llm_harness")
        .join("messages_rs.json")
}

fn load_notes(workspace: &Path) -> Vec<UiNote> {
    let raw = fs::read_to_string(workspace.join(".llm_harness").join("notes.md"))
        .unwrap_or_default();
    parse_notes(&raw)
        .into_iter()
        .map(|n| UiNote {
            id: n.id,
            owner: n.owner,
            body: n.body,
        })
        .collect()
}

/// Latest completed desk/user runs (newest first, capped at 30).
fn load_desk_done(workspace: &Path) -> Vec<UiDeskDone> {
    let path = workspace
        .join(".git")
        .join("llm_harness")
        .join("desk_done.jsonl");
    let Ok(raw) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let mut items: Vec<UiDeskDone> = raw
        .lines()
        .filter_map(|line| {
            let t = line.trim();
            if t.is_empty() {
                None
            } else {
                serde_json::from_str::<UiDeskDone>(t).ok()
            }
        })
        .collect();
    items.reverse();
    items.truncate(30);
    items
}

/// Build a live `UiState` snapshot from the workspace's git, sessions, desk queue, and contracts.
pub fn build_ui_state(workspace: &Path) -> UiState {
    let project = workspace
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("project")
        .to_string();
    let goal = fs::read_to_string(workspace.join(".llm_harness").join("goal.md"))
        .unwrap_or_default()
        .trim()
        .to_string();
    let branch = git_current_branch(workspace).unwrap_or_else(|_| "main".to_string());
    let status = git_status_porcelain(workspace).unwrap_or_default();
    let dirty_count = status.len();

    let reg = SessionRegistry::load(
        &workspace
            .join(".git")
            .join("llm_harness")
            .join("sessions_rs.json"),
    );
    let sessions: Vec<UiSession> = reg
        .sessions
        .into_iter()
        .map(|(name, rec)| UiSession {
            name,
            aim: rec.aim,
            roles: rec.roles,
            lens: rec.lens,
            scope_paths: rec.scope.map(|s| s.paths).unwrap_or_default(),
            dirty_files: rec.dirty_files,
        })
        .collect();

    let waiting = list_pending(workspace);
    let contract_store = ContractStore::load(
        &workspace
            .join(".llm_harness")
            .join("contracts_rs.json"),
    );
    let active_contracts = contract_store.contracts.iter().filter(|c| c.active).count();
    let contracts: Vec<UiContract> = contract_store
        .contracts
        .into_iter()
        .map(|c| UiContract {
            id: c.id,
            advisor: c.advisor,
            target_glob: c.target_glob,
            body: c.body,
            active: c.active,
        })
        .collect();

    let msg_store = MessageQueue::load(&messages_store_path(workspace));
    let unread_messages = msg_store.messages.iter().filter(|m| !m.acked).count();
    let messages: Vec<UiMessage> = msg_store
        .messages
        .into_iter()
        .map(|m| UiMessage {
            id: m.id,
            from: m.from,
            to: m.to,
            body: m.body,
            acked: m.acked,
        })
        .collect();

    let trust_store = TrustStore::load(workspace);
    let commits = match trust_store.active.as_ref() {
        Some(rec) => list_checkpoint_commits(workspace, &rec.base_sha)
            .unwrap_or_default()
            .into_iter()
            .map(|(sha, message)| UiCommit { sha, message })
            .collect(),
        None => Vec::new(),
    };
    let trust = UiTrust {
        active: trust_store.active,
        commits,
    };
    let desk_done = load_desk_done(workspace);
    let notes = load_notes(workspace);

    UiState {
        project,
        workspace: workspace.display().to_string(),
        goal,
        branch,
        dirty: dirty_count > 0,
        dirty_count,
        sessions,
        waiting,
        desk_done,
        trust,
        active_contracts,
        unread_messages,
        contracts,
        messages,
        notes,
    }
}

/// Phase 1 static bundle exporter: writes `projects.json`, `homeData.js`, `index.html`, and `assets/logo.png` into `out_dir`.
pub fn export_static_bundle(workspace: &Path, out_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(out_dir).map_err(|e| format!("create export dir failed: {e}"))?;
    let state = build_ui_state(workspace);
    let projects_json = serde_json::to_string_pretty(&vec![&state])
        .map_err(|e| format!("serialize projects.json failed: {e}"))?;
    write_atomic(&out_dir.join("projects.json"), projects_json.as_bytes())?;

    let home_js = format!("window.homeData = {};\n", projects_json);
    write_atomic(&out_dir.join("homeData.js"), home_js.as_bytes())?;

    let assets_dir = out_dir.join("assets");
    fs::create_dir_all(&assets_dir).map_err(|e| format!("create export assets dir failed: {e}"))?;
    let logo_disk = workspace.join("docs/assets/logo.png");
    let logo_bytes = fs::read(&logo_disk).unwrap_or_else(|_| EMBEDDED_LOGO.to_vec());
    write_atomic(&assets_dir.join("logo.png"), &logo_bytes)?;

    let static_tag = "<script src=\"homeData.js\"></script>";
    let index_html = if let Some(pos) = EMBEDDED_SPA.find("</head>") {
        let mut out = String::with_capacity(EMBEDDED_SPA.len() + static_tag.len());
        out.push_str(&EMBEDDED_SPA[..pos]);
        out.push_str(static_tag);
        out.push_str(&EMBEDDED_SPA[pos..]);
        out
    } else {
        format!("{static_tag}\n{EMBEDDED_SPA}")
    };
    write_atomic(&out_dir.join("index.html"), index_html.as_bytes())?;
    Ok(())
}

/// Generate a per-process hex token using stdlib OS-seeded RandomState plus time and PID.
pub fn generate_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id() as u64;
    let mut h1 = RandomState::new().build_hasher();
    h1.write_u128(nanos);
    h1.write_u64(pid);
    let mut h2 = RandomState::new().build_hasher();
    h2.write_u64(pid.rotate_left(17));
    h2.write_u128(nanos.wrapping_mul(0x9e3779b97f4a7c15));
    format!("{:016x}{:016x}", h1.finish(), h2.finish())
}

fn inject_bootstrap(html: &str, token: &str) -> String {
    let bootstrap = format!(
        "<script>window.__HARNESS_API__={{token:\"{token}\",live:true}};</script>"
    );
    if let Some(pos) = html.find("</head>") {
        let mut out = String::with_capacity(html.len() + bootstrap.len());
        out.push_str(&html[..pos]);
        out.push_str(&bootstrap);
        out.push_str(&html[pos..]);
        return out;
    }
    format!("{bootstrap}\n{html}")
}

// Comment (decision): serve rust-owned ui.html (reading from workspace first for hot edits in this repo, then falling back to the compiled-in SPA in external workspaces) while leaving docs/prototypes/ as reference.
fn load_spa_html(workspace: &Path, token: &str) -> String {
    let live_ui = workspace.join("rust/crates/harness-desk/src/ui.html");
    if let Ok(html) = fs::read_to_string(&live_ui) {
        return inject_bootstrap(&html, token);
    }
    inject_bootstrap(EMBEDDED_SPA, token)
}

#[derive(Debug, Deserialize)]
struct IdRequest {
    id: String,
}

#[derive(Debug, Deserialize)]
struct SendMessageRequest {
    #[serde(default)]
    from: String,
    to: String,
    body: String,
}

#[derive(Debug, Deserialize)]
struct TrustStartRequest {
    session: String,
    #[serde(default)]
    sandbox: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TrustReviewRequest {
    action: String,
    #[serde(default)]
    index: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct AddNoteRequest {
    #[serde(default)]
    owner: String,
    body: String,
}

#[derive(Debug, Deserialize)]
struct ApproveDeskRequest {
    id: String,
    #[serde(default)]
    review_action: Option<String>,
    #[serde(default)]
    index: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct SetRoleRequest {
    session: String,
    role: String,
}

#[derive(Debug, Deserialize)]
struct SessionRequest {
    session: String,
}

fn is_loopback_host(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let no_scheme = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .unwrap_or(trimmed);
    let authority = no_scheme
        .split(&['/', '?', '#'][..])
        .next()
        .unwrap_or("");
    let host = if let Some(rest) = authority.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    matches!(
        host.to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost" | "::1"
    )
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() || ab.is_empty() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    let prefix = format!("{key}=");
    query.split('&').find_map(|kv| kv.strip_prefix(&prefix))
}

fn cookie_param<'a>(cookie_header: &'a str, key: &str) -> Option<&'a str> {
    let prefix = format!("{key}=");
    cookie_header
        .split(';')
        .find_map(|kv| kv.trim().strip_prefix(&prefix))
}

fn read_json_body(
    reader: &mut BufReader<TcpStream>,
    content_len: usize,
) -> Result<Vec<u8>, (&'static str, &'static [u8])> {
    if content_len == 0 {
        return Ok(Vec::new());
    }
    if content_len > MAX_BODY_BYTES {
        return Err(("413 Payload Too Large", b"{\"ok\":false,\"error\":\"body too large\"}"));
    }
    let mut buf = vec![0u8; content_len];
    reader
        .read_exact(&mut buf)
        .map_err(|_| ("400 Bad Request", b"{\"ok\":false,\"error\":\"incomplete body\"}" as &[u8]))?;
    Ok(buf)
}

fn send_json(stream: &mut TcpStream, status: &str, val: serde_json::Value) {
    let body = serde_json::to_vec(&val).unwrap_or_else(|_| b"{}".to_vec());
    send_http(stream, status, "application/json", &body);
}

fn parse_review_action(raw: &str, index: Option<usize>) -> Result<ReviewAction, &'static str> {
    let act_raw = raw.trim().to_ascii_lowercase();
    if act_raw == "k" || act_raw == "keep" {
        Ok(ReviewAction::Keep)
    } else if act_raw == "c" || act_raw == "continue" {
        Ok(ReviewAction::Continue)
    } else if act_raw == "d" || act_raw == "discard" {
        Ok(ReviewAction::Discard)
    } else if act_raw == "q" || act_raw == "quit" {
        Ok(ReviewAction::Quit)
    } else if act_raw == "r" || act_raw == "rollback" {
        index
            .map(ReviewAction::Rollback)
            .ok_or("rollback requires index")
    } else {
        Err("unknown review action")
    }
}

fn deny_desk_item(workspace: &Path, id: &str) -> Result<(), &'static str> {
    let p = queue_dir(workspace).join(format!("{id}.json"));
    let Ok(raw) = fs::read_to_string(&p) else {
        return Err("not found");
    };
    let item = serde_json::from_str::<DeskItem>(&raw).ok();
    fs::remove_file(&p).map_err(|_| "failed to remove queue item")?;
    // Comment (invariant): record denial in desk_done.jsonl so @WAIT_MSG inbox listeners wake up just like terminal n.
    if let Some(it) = item {
        let _ = append_desk_done(workspace, Some(&it.session), &it.id, &it.command, false, 1);
    }
    Ok(())
}

// Comment (invariant): approve executes only the queued DeskItem loaded from disk by validated id, never raw command text supplied in the HTTP body.
fn approve_desk_item(
    workspace: &Path,
    id: &str,
    review_action: Option<&str>,
    index: Option<usize>,
) -> Result<(i32, String), (&'static str, String)> {
    let p = queue_dir(workspace).join(format!("{id}.json"));
    let Ok(raw) = fs::read_to_string(&p) else {
        return Err(("404 Not Found", "not found".to_string()));
    };
    let item = serde_json::from_str::<DeskItem>(&raw)
        .map_err(|e| ("500 Internal Server Error", format!("invalid queue item: {e}")))?;

    let (code, output) = if item.command.starts_with("--trust review") {
        let action = parse_review_action(review_action.unwrap_or("k"), index)
            .map_err(|e| ("400 Bad Request", e.to_string()))?;
        let msg = apply_review_action(workspace, action)
            .map_err(|e| ("400 Bad Request", e))?;
        (0, msg)
    } else if let Some(cmd) = item.command.strip_prefix("--run ") {
        let cap = run_shell_capture_with_timeout(cmd, workspace, Duration::from_secs(120))
            .map_err(|e| ("500 Internal Server Error", e))?;
        let exit_code = match cap.outcome {
            RunOutcome::Exited(c) => c,
            RunOutcome::TimedOutKilled => 124,
        };
        (exit_code, cap.output)
    } else {
        (0, String::new())
    };

    let _ = fs::remove_file(&p);
    let _ = append_desk_done(workspace, Some(&item.session), &item.id, &item.command, true, code);
    Ok((code, output))
}

fn send_http_with_cookie(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    set_cookie: Option<&str>,
) {
    // Comment (constraint): send Referrer-Policy: no-referrer so the initial ?token= URL never leaks to external font requests; nosniff and DENY harden local responses.
    let cookie_line = match set_cookie {
        Some(c) => format!("Set-Cookie: {c}\r\n"),
        None => String::new(),
    };
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\n{cookie_line}Connection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn send_http(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    send_http_with_cookie(stream, status, content_type, body, None);
}

/// Handle a single HTTP request on `stream` in strict loopback mode (used by unit tests).
pub fn handle_connection(stream: TcpStream, workspace: &Path, token: &str) {
    handle_connection_with_mode(stream, workspace, token, false);
}

/// Handle a single HTTP request on `stream`, enforcing loopback Host/Origin checks unless `allow_lan`.
pub fn handle_connection_with_mode(
    mut stream: TcpStream,
    workspace: &Path,
    token: &str,
    allow_lan: bool,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut req_line = String::new();
    if reader.read_line(&mut req_line).is_err() || req_line.is_empty() {
        return;
    }
    let parts: Vec<&str> = req_line.split_whitespace().collect();
    if parts.len() < 2 {
        return;
    }
    let method = parts[0];
    let target = parts[1];
    let (path, query) = target.split_once('?').unwrap_or((target, ""));

    let mut header_token = String::new();
    let mut cookie_header = String::new();
    let mut host_header = String::new();
    let mut origin_header = String::new();
    let mut content_len: usize = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() || line == "\r\n" || line == "\n" || line.is_empty()
        {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("x-harness-token") {
                header_token = val.to_string();
            } else if key.eq_ignore_ascii_case("cookie") {
                cookie_header = val.to_string();
            } else if key.eq_ignore_ascii_case("host") {
                host_header = val.to_string();
            } else if key.eq_ignore_ascii_case("origin") {
                origin_header = val.to_string();
            } else if key.eq_ignore_ascii_case("content-length") {
                content_len = val.parse::<usize>().unwrap_or(usize::MAX);
            }
        }
    }

    // Comment (constraint): block DNS rebinding from public web pages targeting 127.0.0.1 by rejecting non-loopback Host or Origin headers unless --lan is enabled.
    if !allow_lan {
        if !is_loopback_host(&host_header)
            || (!origin_header.is_empty() && !is_loopback_host(&origin_header))
        {
            send_json(
                &mut stream,
                "403 Forbidden",
                serde_json::json!({"ok": false, "error": "forbidden host or origin"}),
            );
            return;
        }
    }

    let query_token = query_param(query, "token").unwrap_or("");
    let authed = constant_time_eq(&header_token, token) || constant_time_eq(query_token, token);

    if method == "GET" && path.starts_with("/assets/") {
        let name = path.trim_start_matches("/assets/");
        if name.is_empty() || name.contains("..") || name.contains('/') || name.contains('\\') {
            send_http(&mut stream, "400 Bad Request", "text/plain; charset=utf-8", b"invalid asset");
            return;
        }
        let ctype = if name.ends_with(".png") {
            "image/png"
        } else if name.ends_with(".svg") {
            "image/svg+xml"
        } else if name.ends_with(".jpg") || name.ends_with(".jpeg") {
            "image/jpeg"
        } else if name.ends_with(".webp") {
            "image/webp"
        } else if name.ends_with(".ico") {
            "image/x-icon"
        } else {
            "application/octet-stream"
        };
        let disk_path = workspace.join("docs").join("assets").join(name);
        if let Ok(bytes) = fs::read(&disk_path) {
            send_http(&mut stream, "200 OK", ctype, &bytes);
            return;
        }
        if name == "logo.png" {
            send_http(&mut stream, "200 OK", "image/png", EMBEDDED_LOGO);
            return;
        }
        send_http(&mut stream, "404 Not Found", "text/plain; charset=utf-8", b"asset not found");
        return;
    }

    match (method, path) {
        ("GET", "/") | ("GET", "/index.html") => {
            let cookie_token = cookie_param(&cookie_header, "harness_token").unwrap_or("");
            let query_ok = constant_time_eq(query_token, token);
            // Comment (decision): allow the HttpOnly SameSite=Strict cookie on HTML reloads after ui.html strips ?token=, while keeping /api/* strictly gated on X-Harness-Token (or ?token=).
            let page_authed = authed || constant_time_eq(cookie_token, token);
            if !page_authed {
                send_http(
                    &mut stream,
                    "401 Unauthorized",
                    "text/plain; charset=utf-8",
                    b"Missing or invalid token (?token=...)",
                );
                return;
            }
            let html = load_spa_html(workspace, token);
            let set_cookie = query_ok.then(|| {
                format!("harness_token={token}; HttpOnly; SameSite=Strict; Path=/")
            });
            send_http_with_cookie(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                html.as_bytes(),
                set_cookie.as_deref(),
            );
        }
        ("GET", "/api/state") => {
            if !authed {
                send_http(&mut stream, "401 Unauthorized", "application/json", b"{\"error\":\"unauthorized\"}");
                return;
            }
            let st = build_ui_state(workspace);
            let body = serde_json::to_vec(&st).unwrap_or_else(|_| b"{}".to_vec());
            send_http(&mut stream, "200 OK", "application/json", &body);
        }
        ("POST", "/api/desk/deny") => {
            if !authed {
                send_http(&mut stream, "401 Unauthorized", "application/json", b"{\"error\":\"unauthorized\"}");
                return;
            }
            let body = match read_json_body(&mut reader, content_len) {
                Ok(b) => b,
                Err((st, msg)) => {
                    send_http(&mut stream, st, "application/json", msg);
                    return;
                }
            };
            let id = if !body.is_empty() {
                serde_json::from_slice::<IdRequest>(&body).ok().map(|r| r.id)
            } else {
                query_param(query, "id").map(|s| s.to_string())
            }
            .unwrap_or_default();
            if !valid_id(&id) {
                send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid id"}));
                return;
            }
            match deny_desk_item(workspace, &id) {
                Ok(()) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "id": id})),
                Err("not found") => send_json(&mut stream, "404 Not Found", serde_json::json!({"ok": false, "error": "not found"})),
                Err(e) => send_json(&mut stream, "500 Internal Server Error", serde_json::json!({"ok": false, "error": e})),
            }
        }
        ("POST", "/api/messages/send") => {
            if !authed {
                send_http(&mut stream, "401 Unauthorized", "application/json", b"{\"error\":\"unauthorized\"}");
                return;
            }
            let body = match read_json_body(&mut reader, content_len) {
                Ok(b) => b,
                Err((st, msg)) => {
                    send_http(&mut stream, st, "application/json", msg);
                    return;
                }
            };
            let Ok(req) = serde_json::from_slice::<SendMessageRequest>(&body) else {
                send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid json"}));
                return;
            };
            let from = if req.from.trim().is_empty() { "you" } else { req.from.trim() };
            let to = req.to.trim();
            let msg_body = req.body.trim();
            if to.is_empty() || msg_body.is_empty() {
                send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "to and body are required"}));
                return;
            }
            let mpath = messages_store_path(workspace);
            if let Some(parent) = mpath.parent() {
                if let Err(e) = fs::create_dir_all(parent) {
                    send_json(&mut stream, "500 Internal Server Error", serde_json::json!({"ok": false, "error": e.to_string()}));
                    return;
                }
            }
            let mut q = MessageQueue::load(&mpath);
            let msg = q.send(from, to, msg_body);
            if let Err(e) = q.save(&mpath) {
                send_json(&mut stream, "500 Internal Server Error", serde_json::json!({"ok": false, "error": e}));
                return;
            }
            send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "message": msg}));
        }
        ("POST", "/api/messages/ack") => {
            if !authed {
                send_http(&mut stream, "401 Unauthorized", "application/json", b"{\"error\":\"unauthorized\"}");
                return;
            }
            let body = match read_json_body(&mut reader, content_len) {
                Ok(b) => b,
                Err((st, msg)) => {
                    send_http(&mut stream, st, "application/json", msg);
                    return;
                }
            };
            let id = if !body.is_empty() {
                serde_json::from_slice::<IdRequest>(&body).ok().map(|r| r.id)
            } else {
                query_param(query, "id").map(|s| s.to_string())
            }
            .unwrap_or_default();
            if !valid_id(&id) {
                send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid id"}));
                return;
            }
            let mpath = messages_store_path(workspace);
            let mut q = MessageQueue::load(&mpath);
            if !q.ack(&id) {
                send_json(&mut stream, "404 Not Found", serde_json::json!({"ok": false, "error": "not found"}));
                return;
            }
            if let Err(e) = q.save(&mpath) {
                send_json(&mut stream, "500 Internal Server Error", serde_json::json!({"ok": false, "error": e}));
                return;
            }
            send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "id": id}));
        }
        ("POST", "/api/messages/delete") => {
            if !authed {
                send_http(&mut stream, "401 Unauthorized", "application/json", b"{\"error\":\"unauthorized\"}");
                return;
            }
            let body = match read_json_body(&mut reader, content_len) {
                Ok(b) => b,
                Err((st, msg)) => {
                    send_http(&mut stream, st, "application/json", msg);
                    return;
                }
            };
            let id = if !body.is_empty() {
                serde_json::from_slice::<IdRequest>(&body).ok().map(|r| r.id)
            } else {
                query_param(query, "id").map(|s| s.to_string())
            }
            .unwrap_or_default();
            if !valid_id(&id) {
                send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid id"}));
                return;
            }
            let mpath = messages_store_path(workspace);
            let mut q = MessageQueue::load(&mpath);
            let Some(idx) = q
                .messages
                .iter()
                .position(|m| m.id.eq_ignore_ascii_case(id.trim()))
            else {
                send_json(&mut stream, "404 Not Found", serde_json::json!({"ok": false, "error": "not found"}));
                return;
            };
            if q.messages[idx].acked {
                send_json(&mut stream, "409 Conflict", serde_json::json!({"ok": false, "error": "cannot delete handled message"}));
                return;
            }
            q.messages.remove(idx);
            if let Err(e) = q.save(&mpath) {
                send_json(&mut stream, "500 Internal Server Error", serde_json::json!({"ok": false, "error": e}));
                return;
            }
            send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "id": id}));
        }
        ("POST", "/api/trust/start") => {
            if !authed {
                send_http(&mut stream, "401 Unauthorized", "application/json", b"{\"error\":\"unauthorized\"}");
                return;
            }
            let body = match read_json_body(&mut reader, content_len) {
                Ok(b) => b,
                Err((st, msg)) => {
                    send_http(&mut stream, st, "application/json", msg);
                    return;
                }
            };
            let Ok(req) = serde_json::from_slice::<TrustStartRequest>(&body) else {
                send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid json"}));
                return;
            };
            let sess = req.session.trim();
            if !valid_id(sess) {
                send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid session id"}));
                return;
            }
            match start_trust(workspace, sess, req.sandbox.filter(|s| !s.trim().is_empty())) {
                Ok(rec) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "record": rec})),
                Err(e) => send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e})),
            }
        }
        ("POST", "/api/trust/stop") => {
            if !authed {
                send_http(&mut stream, "401 Unauthorized", "application/json", b"{\"error\":\"unauthorized\"}");
                return;
            }
            match stop_trust(workspace) {
                Ok(msg) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "message": msg})),
                Err(e) => send_json(&mut stream, "500 Internal Server Error", serde_json::json!({"ok": false, "error": e})),
            }
        }
        ("POST", "/api/trust/review") => {
            if !authed {
                send_http(&mut stream, "401 Unauthorized", "application/json", b"{\"error\":\"unauthorized\"}");
                return;
            }
            let body = match read_json_body(&mut reader, content_len) {
                Ok(b) => b,
                Err((st, msg)) => {
                    send_http(&mut stream, st, "application/json", msg);
                    return;
                }
            };
            let Ok(req) = serde_json::from_slice::<TrustReviewRequest>(&body) else {
                send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid json"}));
                return;
            };
            let action = match parse_review_action(&req.action, req.index) {
                Ok(a) => a,
                Err(e) => {
                    send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e}));
                    return;
                }
            };
            match apply_review_action(workspace, action) {
                Ok(msg) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "message": msg})),
                Err(e) => send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e})),
            }
        }
        ("POST", "/api/notes/add") => {
            if !authed {
                send_http(&mut stream, "401 Unauthorized", "application/json", b"{\"error\":\"unauthorized\"}");
                return;
            }
            let body = match read_json_body(&mut reader, content_len) {
                Ok(b) => b,
                Err((st, msg)) => {
                    send_http(&mut stream, st, "application/json", msg);
                    return;
                }
            };
            let Ok(req) = serde_json::from_slice::<AddNoteRequest>(&body) else {
                send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid json"}));
                return;
            };
            let note_body = req.body.trim();
            if note_body.is_empty() {
                send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "body is required"}));
                return;
            }
            let owner = if req.owner.trim().is_empty() { "user" } else { req.owner.trim() };
            match add_note(workspace, owner, note_body) {
                Ok(n) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "note": {"id": n.id, "owner": n.owner, "body": n.body}})),
                Err(e) => send_json(&mut stream, "500 Internal Server Error", serde_json::json!({"ok": false, "error": e})),
            }
        }
        ("POST", "/api/notes/remove") => {
            if !authed {
                send_http(&mut stream, "401 Unauthorized", "application/json", b"{\"error\":\"unauthorized\"}");
                return;
            }
            let body = match read_json_body(&mut reader, content_len) {
                Ok(b) => b,
                Err((st, msg)) => {
                    send_http(&mut stream, st, "application/json", msg);
                    return;
                }
            };
            let id = if !body.is_empty() {
                serde_json::from_slice::<IdRequest>(&body).ok().map(|r| r.id)
            } else {
                query_param(query, "id").map(|s| s.to_string())
            }
            .unwrap_or_default();
            if !valid_id(&id) {
                send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid id"}));
                return;
            }
            match remove_note(workspace, &id) {
                Ok(true) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "id": id})),
                Ok(false) => send_json(&mut stream, "404 Not Found", serde_json::json!({"ok": false, "error": "not found"})),
                Err(e) => send_json(&mut stream, "500 Internal Server Error", serde_json::json!({"ok": false, "error": e})),
            }
        }
        ("POST", "/api/desk/approve") => {
            if !authed {
                send_http(&mut stream, "401 Unauthorized", "application/json", b"{\"error\":\"unauthorized\"}");
                return;
            }
            let body = match read_json_body(&mut reader, content_len) {
                Ok(b) => b,
                Err((st, msg)) => {
                    send_http(&mut stream, st, "application/json", msg);
                    return;
                }
            };
            let (id, review_action, index) = if !body.is_empty() {
                match serde_json::from_slice::<ApproveDeskRequest>(&body) {
                    Ok(req) => (req.id, req.review_action, req.index),
                    Err(_) => {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid json"}));
                        return;
                    }
                }
            } else {
                (
                    query_param(query, "id").unwrap_or("").to_string(),
                    query_param(query, "review_action").map(|s| s.to_string()),
                    query_param(query, "index").and_then(|s| s.parse::<usize>().ok()),
                )
            };
            if !valid_id(&id) {
                send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid id"}));
                return;
            }
            match approve_desk_item(workspace, &id, review_action.as_deref(), index) {
                Ok((exit, output)) => send_json(
                    &mut stream,
                    "200 OK",
                    serde_json::json!({"ok": true, "id": id, "exit": exit, "output": output}),
                ),
                Err((st, e)) => send_json(&mut stream, st, serde_json::json!({"ok": false, "error": e})),
            }
        }
        ("POST", "/api/sessions/role") => {
            if !authed {
                send_http(&mut stream, "401 Unauthorized", "application/json", b"{\"error\":\"unauthorized\"}");
                return;
            }
            let body = match read_json_body(&mut reader, content_len) {
                Ok(b) => b,
                Err((st, msg)) => {
                    send_http(&mut stream, st, "application/json", msg);
                    return;
                }
            };
            let Ok(req) = serde_json::from_slice::<SetRoleRequest>(&body) else {
                send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid json"}));
                return;
            };
            let sess = req.session.trim();
            let role = req.role.trim();
            if !valid_id(sess) || role.is_empty() {
                send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "valid session and role are required"}));
                return;
            }
            let sfile = sessions_store_path(workspace);
            if let Some(parent) = sfile.parent() {
                if let Err(e) = fs::create_dir_all(parent) {
                    send_json(&mut stream, "500 Internal Server Error", serde_json::json!({"ok": false, "error": e.to_string()}));
                    return;
                }
            }
            let mut reg = SessionRegistry::load(&sfile);
            match reg.set_role(sess, role).and_then(|m| reg.save(&sfile).map(|_| m)) {
                Ok(m) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "message": m})),
                Err(e) => send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e})),
            }
        }
        ("POST", "/api/sessions/release") => {
            if !authed {
                send_http(&mut stream, "401 Unauthorized", "application/json", b"{\"error\":\"unauthorized\"}");
                return;
            }
            let body = match read_json_body(&mut reader, content_len) {
                Ok(b) => b,
                Err((st, msg)) => {
                    send_http(&mut stream, st, "application/json", msg);
                    return;
                }
            };
            let sess = if !body.is_empty() {
                serde_json::from_slice::<SessionRequest>(&body).ok().map(|r| r.session)
            } else {
                query_param(query, "session").map(|s| s.to_string())
            }
            .unwrap_or_default();
            if !valid_id(&sess) {
                send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid session id"}));
                return;
            }
            let sfile = sessions_store_path(workspace);
            let mut reg = SessionRegistry::load(&sfile);
            reg.release_scope(&sess);
            if let Err(e) = reg.save(&sfile) {
                send_json(&mut stream, "500 Internal Server Error", serde_json::json!({"ok": false, "error": e}));
                return;
            }
            send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "session": sess}));
        }
        _ => {
            send_http(&mut stream, "404 Not Found", "text/plain; charset=utf-8", b"Not Found");
        }
    }
}

pub fn open_browser(url: &str) {
    #[cfg(windows)]
    {
        let _ = Command::new("cmd").args(["/c", "start", "", url]).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(url).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = Command::new("xdg-open").arg(url).spawn();
    }
}

/// Bind and run the blocking local Web UI HTTP server.
pub fn serve_ui(workspace: &Path, port: u16, lan: bool, auto_open: bool) -> Result<(), String> {
    let bind_ip = if lan { "0.0.0.0" } else { "127.0.0.1" };
    let listener = TcpListener::bind(format!("{bind_ip}:{port}"))
        .map_err(|e| format!("failed to bind {bind_ip}:{port}: {e}"))?;
    let addr: SocketAddr = listener
        .local_addr()
        .map_err(|e| format!("local_addr failed: {e}"))?;
    let token = generate_token();
    let host_for_url = if lan { "127.0.0.1" } else { bind_ip };
    let url = format!("http://{host_for_url}:{}/?token={token}", addr.port());
    println!("Terminal Only Web UI listening on {url}");
    if lan {
        println!("  (LAN bind enabled on 0.0.0.0:{}; keep token private)", addr.port());
    }
    println!("  Press Ctrl+C to stop.");
    if auto_open {
        open_browser(&url);
    }
    let ws = workspace.to_path_buf();
    for stream in listener.incoming().flatten() {
        let ws_c = ws.clone();
        let tok_c = token.clone();
        thread::spawn(move || {
            handle_connection_with_mode(stream, &ws_c, &tok_c, lan);
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::enqueue_item;

    fn send_raw(port: u16, req: &str) -> String {
        let mut s = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
        s.write_all(req.as_bytes()).unwrap();
        let mut resp = String::new();
        s.read_to_string(&mut resp).unwrap();
        resp
    }

    #[test]
    fn exports_static_bundle_and_serves_tokenized_api() {
        let dir = std::env::temp_dir().join(format!("harness-web-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".llm_harness")).unwrap();
        fs::write(dir.join(".llm_harness/goal.md"), "Ship Rust Web UI\n").unwrap();

        let out_dir = dir.join("dist_ui");
        export_static_bundle(&dir, &out_dir).unwrap();
        assert!(out_dir.join("projects.json").is_file());
        assert!(out_dir.join("homeData.js").is_file());
        assert!(out_dir.join("index.html").is_file());
        assert!(out_dir.join("assets/logo.png").is_file());
        let idx_html = fs::read_to_string(out_dir.join("index.html")).unwrap();
        assert!(idx_html.contains("homeData.js"), "missing homeData.js tag");

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let ws_clone = dir.clone();
        let tok = "test-secret-token";

        let handle = thread::spawn(move || {
            for stream in listener.incoming().take(5).flatten() {
                handle_connection(stream, &ws_clone, tok);
            }
        });

        // 1. Unauthorized /api/state -> 401
        let mut s1 = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
        s1.write_all(b"GET /api/state HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let mut r1 = String::new();
        s1.read_to_string(&mut r1).unwrap();
        assert!(r1.starts_with("HTTP/1.1 401"), "expected 401, got: {r1}");

        // 2. Authorized /api/state -> 200 with goal JSON
        let mut s2 = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
        s2.write_all(
            b"GET /api/state HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: test-secret-token\r\n\r\n",
        )
        .unwrap();
        let mut r2 = String::new();
        s2.read_to_string(&mut r2).unwrap();
        assert!(r2.starts_with("HTTP/1.1 200"), "expected 200, got: {r2}");
        assert!(r2.contains("Ship Rust Web UI"), "missing goal in JSON: {r2}");
        assert!(r2.contains("\"contracts\":[]"), "missing contracts array: {r2}");
        assert!(r2.contains("\"messages\":[]"), "missing messages array: {r2}");

        let r3 = send_raw(
            port,
            "GET /?token=test-secret-token HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(r3.starts_with("HTTP/1.1 200"), "expected 200 HTML, got: {r3}");
        assert!(r3.contains("X-Content-Type-Options: nosniff"), "missing nosniff header");
        assert!(r3.contains("X-Frame-Options: DENY"), "missing X-Frame-Options header");
        assert!(r3.contains("Referrer-Policy: no-referrer"), "missing Referrer-Policy header");
        assert!(r3.contains("Set-Cookie: harness_token=test-secret-token; HttpOnly; SameSite=Strict; Path=/"), "missing reload cookie");
        assert!(r3.contains("window.__HARNESS_API__") && r3.contains("data-act=\"wait-approve\""), "missing live SPA markers");

        let r4 = send_raw(
            port,
            "GET / HTTP/1.1\r\nHost: localhost\r\nCookie: harness_token=test-secret-token\r\n\r\n",
        );
        assert!(r4.starts_with("HTTP/1.1 200") && r4.contains("window.__HARNESS_API__"), "expected cookie reload 200, got: {r4}");

        let r5 = send_raw(
            port,
            "GET /api/state HTTP/1.1\r\nHost: localhost\r\nCookie: harness_token=test-secret-token\r\n\r\n",
        );
        assert!(r5.starts_with("HTTP/1.1 401"), "cookie alone must not authorize /api/state, got: {r5}");

        handle.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn desk_deny_validates_id_and_wakes_done_log() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-web-deny-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let item = enqueue_item(&dir, "ui-qa", "--run pytest", false).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let ws = dir.clone();
        let tok = "tok-deny";
        let handle = thread::spawn(move || {
            for stream in listener.incoming().take(3).flatten() {
                handle_connection(stream, &ws, tok);
            }
        });

        let r_trav = send_raw(
            port,
            "POST /api/desk/deny?id=../evil HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-deny\r\nContent-Length: 0\r\n\r\n",
        );
        assert!(r_trav.starts_with("HTTP/1.1 400"), "got: {r_trav}");

        let r_slash = send_raw(
            port,
            "POST /api/desk/deny?id=a/b HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-deny\r\nContent-Length: 0\r\n\r\n",
        );
        assert!(r_slash.starts_with("HTTP/1.1 400"), "got: {r_slash}");

        let body = format!("{{\"id\":\"{}\"}}", item.id);
        let req = format!(
            "POST /api/desk/deny HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-deny\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let r_ok = send_raw(port, &req);
        assert!(r_ok.starts_with("HTTP/1.1 200"), "got: {r_ok}");
        assert!(list_pending(&dir).is_empty());
        let done = fs::read_to_string(dir.join(".git/llm_harness/desk_done.jsonl")).unwrap();
        assert!(done.contains("\"approved\":false") && done.contains("ui-qa"));

        handle.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn messages_send_ack_and_delete_lifecycle() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-web-msg-{nanos}"));
        fs::create_dir_all(&dir).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let ws = dir.clone();
        let tok = "tok-msg";
        let handle = thread::spawn(move || {
            for stream in listener.incoming().take(5).flatten() {
                handle_connection(stream, &ws, tok);
            }
        });

        let b1 = r#"{"from":"you","to":"ui-dev","body":"first note"}"#;
        let r1 = send_raw(
            port,
            &format!("POST /api/messages/send HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-msg\r\nContent-Length: {}\r\n\r\n{b1}", b1.len()),
        );
        assert!(r1.starts_with("HTTP/1.1 200") && r1.contains("M-001"), "got: {r1}");

        let d1 = r#"{"id":"M-001"}"#;
        let rd1 = send_raw(
            port,
            &format!("POST /api/messages/delete HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-msg\r\nContent-Length: {}\r\n\r\n{d1}", d1.len()),
        );
        assert!(rd1.starts_with("HTTP/1.1 200"), "got: {rd1}");

        let b2 = r#"{"from":"ui-qa","to":"ui-dev","body":"second note"}"#;
        let r2 = send_raw(
            port,
            &format!("POST /api/messages/send HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-msg\r\nContent-Length: {}\r\n\r\n{b2}", b2.len()),
        );
        assert!(r2.starts_with("HTTP/1.1 200") && r2.contains("M-002"), "got: {r2}");

        let a2 = r#"{"id":"M-002"}"#;
        let ra2 = send_raw(
            port,
            &format!("POST /api/messages/ack HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-msg\r\nContent-Length: {}\r\n\r\n{a2}", a2.len()),
        );
        assert!(ra2.starts_with("HTTP/1.1 200"), "got: {ra2}");

        let rd2 = send_raw(
            port,
            &format!("POST /api/messages/delete HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-msg\r\nContent-Length: {}\r\n\r\n{a2}", a2.len()),
        );
        assert!(rd2.starts_with("HTTP/1.1 409"), "expected 409, got: {rd2}");

        handle.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn trust_api_and_desk_done_roundtrip() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-web-trust-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            let st = Command::new("git").args(args).current_dir(&dir).status().unwrap();
            assert!(st.success(), "git {:?} failed", args);
        };
        git(&["init"]);
        git(&["config", "user.email", "t@example.com"]);
        git(&["config", "user.name", "Test"]);
        fs::write(dir.join("seed.txt"), "base\n").unwrap();
        git(&["add", "seed.txt"]);
        git(&["commit", "-m", "init"]);
        append_desk_done(&dir, Some("ui-qa"), "item-1", "pytest", false, 1).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let ws = dir.clone();
        let tok = "tok-trust";
        let handle = thread::spawn(move || {
            for stream in listener.incoming().take(3).flatten() {
                handle_connection(stream, &ws, tok);
            }
        });

        let bs = r#"{"session":"ui-dev","sandbox":"rust:1"}"#;
        let rs = send_raw(
            port,
            &format!("POST /api/trust/start HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-trust\r\nContent-Length: {}\r\n\r\n{bs}", bs.len()),
        );
        assert!(rs.starts_with("HTTP/1.1 200") && rs.contains("trust/ui-dev-"), "got: {rs}");

        let st = send_raw(
            port,
            "GET /api/state HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-trust\r\n\r\n",
        );
        assert!(st.starts_with("HTTP/1.1 200") && st.contains("item-1") && st.contains("trust/ui-dev-"), "got: {st}");

        let bd = r#"{"action":"d"}"#;
        let rd = send_raw(
            port,
            &format!("POST /api/trust/review HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-trust\r\nContent-Length: {}\r\n\r\n{bd}", bd.len()),
        );
        assert!(rd.starts_with("HTTP/1.1 200") && rd.contains("DISCARDED"), "got: {rd}");

        handle.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn blocks_dns_rebinding_and_links_notes_api() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-web-notes-{nanos}"));
        fs::create_dir_all(&dir).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let ws = dir.clone();
        let tok = "tok-notes";
        let handle = thread::spawn(move || {
            for stream in listener.incoming().take(5).flatten() {
                handle_connection(stream, &ws, tok);
            }
        });

        let r_host = send_raw(
            port,
            "GET /api/state HTTP/1.1\r\nHost: evil.example.com\r\nX-Harness-Token: tok-notes\r\n\r\n",
        );
        assert!(r_host.starts_with("HTTP/1.1 403"), "expected 403 host, got: {r_host}");

        let r_orig = send_raw(
            port,
            "GET /api/state HTTP/1.1\r\nHost: localhost\r\nOrigin: https://evil.example.com\r\nX-Harness-Token: tok-notes\r\n\r\n",
        );
        assert!(r_orig.starts_with("HTTP/1.1 403"), "expected 403 origin, got: {r_orig}");

        let bn = r#"{"body":"Check live UI"}"#;
        let rn = send_raw(
            port,
            &format!("POST /api/notes/add HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-notes\r\nContent-Length: {}\r\n\r\n{bn}", bn.len()),
        );
        assert!(rn.starts_with("HTTP/1.1 200") && rn.contains("N001"), "got: {rn}");

        let rs = send_raw(
            port,
            "GET /api/state HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-notes\r\n\r\n",
        );
        assert!(rs.starts_with("HTTP/1.1 200") && rs.contains("Check live UI"), "got: {rs}");

        let br = r#"{"id":"N001"}"#;
        let rr = send_raw(
            port,
            &format!("POST /api/notes/remove HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-notes\r\nContent-Length: {}\r\n\r\n{br}", br.len()),
        );
        assert!(rr.starts_with("HTTP/1.1 200"), "got: {rr}");

        handle.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn desk_approve_and_sessions_role_api() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-web-appr-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let item = enqueue_item(&dir, "ui-qa", "--run echo web_approve_ok", false).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let ws = dir.clone();
        let tok = "tok-appr";
        let handle = thread::spawn(move || {
            for stream in listener.incoming().take(5).flatten() {
                handle_connection(stream, &ws, tok);
            }
        });

        let r_bad = send_raw(
            port,
            "POST /api/desk/approve?id=../evil HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-appr\r\nContent-Length: 0\r\n\r\n",
        );
        assert!(r_bad.starts_with("HTTP/1.1 400"), "got: {r_bad}");

        let ba = format!("{{\"id\":\"{}\"}}", item.id);
        let r_ok = send_raw(
            port,
            &format!("POST /api/desk/approve HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-appr\r\nContent-Length: {}\r\n\r\n{ba}", ba.len()),
        );
        assert!(r_ok.starts_with("HTTP/1.1 200") && r_ok.contains("web_approve_ok") && r_ok.contains("\"exit\":0"), "got: {r_ok}");
        assert!(list_pending(&dir).is_empty());
        let done = fs::read_to_string(dir.join(".git/llm_harness/desk_done.jsonl")).unwrap();
        assert!(done.contains("\"approved\":true") && done.contains("ui-qa"));

        let br = r#"{"session":"ui-dev","role":"qa"}"#;
        let r_role = send_raw(
            port,
            &format!("POST /api/sessions/role HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-appr\r\nContent-Length: {}\r\n\r\n{br}", br.len()),
        );
        assert!(r_role.starts_with("HTTP/1.1 200") && r_role.contains("ui-dev -> qa"), "got: {r_role}");

        let r_st = send_raw(
            port,
            "GET /api/state HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-appr\r\n\r\n",
        );
        assert!(r_st.starts_with("HTTP/1.1 200") && r_st.contains("\"lens\":\"qa\""), "got: {r_st}");

        let brel = r#"{"session":"ui-dev"}"#;
        let r_rel = send_raw(
            port,
            &format!("POST /api/sessions/release HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-appr\r\nContent-Length: {}\r\n\r\n{brel}", brel.len()),
        );
        assert!(r_rel.starts_with("HTTP/1.1 200") && r_rel.contains("ui-dev"), "got: {r_rel}");

        handle.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }
}
