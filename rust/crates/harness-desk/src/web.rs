// /llm_harness/rust/crates/harness-desk/src/web.rs
//! Terminal-Only Web UI server & Phase 1 static bundle exporter (`C004`, `docs/specs/web-ui.md`).
//! Zero external HTTP crate dependencies: uses `std::net::TcpListener` bound to `127.0.0.1`
//! by default (opt-in `--lan` -> `0.0.0.0`) with a per-run bearer token.

use crate::queue::{list_pending, queue_dir, DeskItem};
use harness_core::hunk::write_atomic;
use harness_git::git::{git_current_branch, git_status_porcelain};
use harness_git::messages::MessageQueue;
use harness_git::scope::SessionRegistry;
use harness_rules::contracts::ContractStore;
use serde::Serialize;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize)]
pub struct UiSession {
    pub name: String,
    pub aim: String,
    pub roles: Vec<String>,
    pub lens: Option<String>,
    pub scope_paths: Vec<String>,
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
    pub active_contracts: usize,
    pub unread_messages: usize,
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
        })
        .collect();

    let waiting = list_pending(workspace);
    let contracts = ContractStore::load(
        &workspace
            .join(".llm_harness")
            .join("contracts_rs.json"),
    );
    let active_contracts = contracts.contracts.iter().filter(|c| c.active).count();
    let msgs = MessageQueue::load(
        &workspace
            .join(".git")
            .join("llm_harness")
            .join("messages_rs.json"),
    );
    let unread_messages = msgs.messages.iter().filter(|m| !m.acked).count();

    UiState {
        project,
        workspace: workspace.display().to_string(),
        goal,
        branch,
        dirty: dirty_count > 0,
        dirty_count,
        sessions,
        waiting,
        active_contracts,
        unread_messages,
    }
}

/// Phase 1 static bundle exporter: writes `projects.json` and `homeData.js` into `out_dir`.
pub fn export_static_bundle(workspace: &Path, out_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(out_dir).map_err(|e| format!("create export dir failed: {e}"))?;
    let state = build_ui_state(workspace);
    let projects_json = serde_json::to_string_pretty(&vec![&state])
        .map_err(|e| format!("serialize projects.json failed: {e}"))?;
    write_atomic(&out_dir.join("projects.json"), projects_json.as_bytes())?;

    let home_js = format!("window.homeData = {};\n", projects_json);
    write_atomic(&out_dir.join("homeData.js"), home_js.as_bytes())?;
    Ok(())
}

/// Generate a per-process hex token without extra crates.
pub fn generate_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id() as u128;
    let mixed = nanos ^ (pid.wrapping_mul(0x9e3779b97f4a7c15));
    format!("{mixed:032x}")
}

fn load_spa_html(workspace: &Path, token: &str) -> String {
    let bootstrap = format!(
        "<script>window.__HARNESS_API__={{token:\"{token}\",live:true}};</script>"
    );
    let preview = workspace.join("docs/prototypes/app_preview.html");
    if let Ok(html) = fs::read_to_string(&preview) {
        if let Some(pos) = html.find("</head>") {
            let mut out = String::with_capacity(html.len() + bootstrap.len());
            out.push_str(&html[..pos]);
            out.push_str(&bootstrap);
            out.push_str(&html[pos..]);
            return out;
        }
        return format!("{bootstrap}\n{html}");
    }
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Terminal Only</title>{bootstrap}</head><body style=\"font-family:sans-serif;background:#f5f6f8;color:#18181b;padding:24px\"><h1>Terminal Only</h1><pre id=\"s\">Loading...</pre><script>fetch('/api/state',{{headers:{{'X-Harness-Token':window.__HARNESS_API__.token}}}}).then(r=>r.json()).then(d=>document.getElementById('s').textContent=JSON.stringify(d,null,2));</script></body></html>"
    )
}

fn send_http(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

/// Handle a single HTTP request on `stream` (used by both the live loop and unit tests).
pub fn handle_connection(mut stream: TcpStream, workspace: &Path, token: &str) {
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
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() || line == "\r\n" || line == "\n" || line.is_empty()
        {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("x-harness-token") {
                header_token = v.trim().to_string();
            }
        }
    }

    let query_token = query
        .split('&')
        .find_map(|kv| kv.strip_prefix("token="))
        .unwrap_or("");
    let authed = header_token == token || query_token == token;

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
            const EMBEDDED_LOGO: &[u8] = include_bytes!("../../../../docs/assets/logo.png");
            send_http(&mut stream, "200 OK", "image/png", EMBEDDED_LOGO);
            return;
        }
        send_http(&mut stream, "404 Not Found", "text/plain; charset=utf-8", b"asset not found");
        return;
    }

    match (method, path) {
        ("GET", "/") | ("GET", "/index.html") => {
            if !authed {
                send_http(
                    &mut stream,
                    "401 Unauthorized",
                    "text/plain; charset=utf-8",
                    b"Missing or invalid token (?token=...)",
                );
                return;
            }
            let html = load_spa_html(workspace, token);
            send_http(&mut stream, "200 OK", "text/html; charset=utf-8", html.as_bytes());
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
            let id = query.split('&').find_map(|kv| kv.strip_prefix("id=")).unwrap_or("");
            let p = queue_dir(workspace).join(format!("{id}.json"));
            let removed = !id.is_empty() && !id.contains("..") && fs::remove_file(&p).is_ok();
            let body = format!("{{\"ok\":{removed}}}");
            send_http(&mut stream, "200 OK", "application/json", body.as_bytes());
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
    for stream in listener.incoming().flatten() {
        handle_connection(stream, workspace, &token);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::thread;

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

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let ws_clone = dir.clone();
        let tok = "test-secret-token";

        let handle = thread::spawn(move || {
            for stream in listener.incoming().take(2).flatten() {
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

        handle.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }
}
