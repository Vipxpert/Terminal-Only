// /llm_harness/rust/crates/harness-mcp/tests/server.rs
//! End-to-end HTTP server tests for `harness-mcp` (`http.rs` + `admin.rs` + `run.rs`).
//!
//! Proves multi-run isolation with no global state, withdrawal and expiry refusal,
//! POST-only enforcement (405), Host/Origin rejection (403), opaque 401 auth,
//! body size limits (413), per-token rate limits (429), and loopback bind guard.

use harness_mcp::admin::{unix_now, CreateRunOptions, RunStore};
use harness_mcp::http::{build_router, HttpConfig, ToolModule};
use harness_mcp::run::Run;
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let n = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "harness-mcp-server-{label}-{}-{n}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn test_tools() -> Vec<serde_json::Value> {
    vec![
        serde_json::json!({
            "name": "test_whoami",
            "description": "Return this run's id",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        serde_json::json!({
            "name": "test_write",
            "description": "Write a text file inside this run's root",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "text": { "type": "string" }
                },
                "required": ["path", "text"]
            }
        }),
        serde_json::json!({
            "name": "test_read",
            "description": "Read a text file inside this run's root",
            "inputSchema": {
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            }
        }),
    ]
}

fn test_call(
    run: &Run,
    tool: &str,
    args: &serde_json::Value,
) -> Option<Result<serde_json::Value, String>> {
    match tool {
        "test_whoami" => Some(Ok(serde_json::json!({ "run_id": run.id }))),
        "test_slow" => {
            std::thread::sleep(Duration::from_millis(1500));
            Some(Ok(serde_json::json!({ "slow": "done" })))
        }
        "test_write" => {
            let path = match args.get("path").and_then(|v| v.as_str()) {
                Some(p) => p,
                None => return Some(Err("missing path".to_string())),
            };
            let text = match args.get("text").and_then(|v| v.as_str()) {
                Some(t) => t,
                None => return Some(Err("missing text".to_string())),
            };
            Some(
                run.write_file(path, text.as_bytes())
                    .map(|()| serde_json::json!({ "ok": true })),
            )
        }
        "test_read" => {
            let path = match args.get("path").and_then(|v| v.as_str()) {
                Some(p) => p,
                None => return Some(Err("missing path".to_string())),
            };
            Some(run.read_file(path).map(|opt| match opt {
                Some(bytes) => {
                    serde_json::json!({ "text": String::from_utf8_lossy(&bytes).into_owned() })
                }
                None => serde_json::json!({ "missing": true }),
            }))
        }
        _ => None,
    }
}

fn test_module() -> ToolModule {
    ToolModule {
        tools: test_tools,
        call: test_call,
    }
}

async fn spawn_test_server(cfg: &HttpConfig) -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let router = build_router(cfg, vec![test_module()]);
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    (addr, handle)
}

fn dechunk_if_needed(head: &str, body: &str) -> String {
    let is_chunked = head.lines().any(|l| {
        let lower = l.to_ascii_lowercase();
        lower.starts_with("transfer-encoding:") && lower.contains("chunked")
    });
    if !is_chunked {
        return body.to_string();
    }
    let mut out = String::new();
    let mut rest = body;
    loop {
        let Some((len_line, after)) = rest.split_once("\r\n") else {
            break;
        };
        let len_str = len_line.split(';').next().unwrap_or("").trim();
        let Ok(len) = usize::from_str_radix(len_str, 16) else {
            break;
        };
        if len == 0 {
            break;
        }
        if after.len() < len {
            out.push_str(after);
            break;
        }
        out.push_str(&after[..len]);
        rest = after[len..].strip_prefix("\r\n").unwrap_or(&after[len..]);
    }
    out
}

async fn http_request(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> (u16, String) {
    let method = method.to_string();
    let path = path.to_string();
    let headers: Vec<(String, String)> = headers
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let body = body.to_vec();
    tokio::task::spawn_blocking(move || {
        use std::io::{Read, Write};
        let mut stream = std::net::TcpStream::connect(addr).expect("connect to server");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("set timeout");
        let mut req = format!("{method} {path} HTTP/1.1\r\n");
        let has_host = headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("host"));
        if !has_host {
            req.push_str(&format!("Host: {addr}\r\n"));
        }
        req.push_str("Connection: close\r\n");
        req.push_str(&format!("Content-Length: {}\r\n", body.len()));
        for (k, v) in &headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        req.push_str("\r\n");
        stream.write_all(req.as_bytes()).expect("write request head");
        if !body.is_empty() {
            stream.write_all(&body).expect("write request body");
        }
        stream.flush().expect("flush");
        let mut raw = Vec::new();
        let _ = stream.read_to_end(&mut raw);
        let text = String::from_utf8_lossy(&raw).into_owned();
        let (head, resp_body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
        let status = head
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        (status, dechunk_if_needed(head, resp_body))
    })
    .await
    .expect("http task")
}

async fn mcp_post(addr: SocketAddr, token: &str, payload: serde_json::Value) -> (u16, String) {
    let auth = format!("Bearer {token}");
    let body = serde_json::to_vec(&payload).unwrap();
    http_request(
        addr,
        "POST",
        "/mcp",
        &[
            ("Authorization", &auth),
            ("Content-Type", "application/json"),
            ("Accept", "application/json, text/event-stream"),
        ],
        &body,
    )
    .await
}

#[tokio::test]
async fn two_runs_side_by_side_never_see_each_other() {
    let tmp = TempDir::new("two-runs");
    let state_dir = tmp.0.join("runs");
    let store = RunStore::new(&state_dir);

    let run_a = store
        .create_run(CreateRunOptions {
            run_id: Some("run-a".to_string()),
            ..Default::default()
        })
        .unwrap();
    let run_b = store
        .create_run(CreateRunOptions {
            run_id: Some("run-b".to_string()),
            ..Default::default()
        })
        .unwrap();

    let cfg = HttpConfig::loopback("127.0.0.1:0".parse().unwrap(), state_dir);
    let (addr, server) = spawn_test_server(&cfg).await;

    let (st, list_body) = mcp_post(
        addr,
        &run_a.token,
        serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}}),
    )
    .await;
    assert_eq!(st, 200, "tools/list failed: {list_body}");
    assert!(list_body.contains("test_write"));

    let (st, body_a) = mcp_post(
        addr,
        &run_a.token,
        serde_json::json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {"name": "test_write", "arguments": {"path": "shared.txt", "text": "alpha"}}
        }),
    )
    .await;
    assert_eq!(st, 200, "write A failed: {body_a}");

    let (st, body_b) = mcp_post(
        addr,
        &run_b.token,
        serde_json::json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": {"name": "test_write", "arguments": {"path": "shared.txt", "text": "beta"}}
        }),
    )
    .await;
    assert_eq!(st, 200, "write B failed: {body_b}");

    let (st, read_a) = mcp_post(
        addr,
        &run_a.token,
        serde_json::json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": {"name": "test_read", "arguments": {"path": "shared.txt"}}
        }),
    )
    .await;
    assert_eq!(st, 200);
    assert!(read_a.contains("alpha") && !read_a.contains("beta"), "read_a={read_a}");

    let (st, read_b) = mcp_post(
        addr,
        &run_b.token,
        serde_json::json!({
            "jsonrpc": "2.0", "id": 5, "method": "tools/call",
            "params": {"name": "test_read", "arguments": {"path": "shared.txt"}}
        }),
    )
    .await;
    assert_eq!(st, 200);
    assert!(read_b.contains("beta") && !read_b.contains("alpha"), "read_b={read_b}");

    assert_eq!(run_a.run.read_file("shared.txt").unwrap().as_deref(), Some(b"alpha".as_slice()));
    assert_eq!(run_b.run.read_file("shared.txt").unwrap().as_deref(), Some(b"beta".as_slice()));

    server.abort();
}

#[tokio::test]
async fn withdrawn_ended_and_expired_tokens_are_refused() {
    let tmp = TempDir::new("auth-refuse");
    let state_dir = tmp.0.join("runs");
    let store = RunStore::new(&state_dir);

    let active_withdraw = store
        .create_run(CreateRunOptions {
            run_id: Some("run-withdraw".to_string()),
            ..Default::default()
        })
        .unwrap();
    let active_end = store
        .create_run(CreateRunOptions {
            run_id: Some("run-end".to_string()),
            ..Default::default()
        })
        .unwrap();
    let expired = store
        .create_run_at(
            CreateRunOptions {
                run_id: Some("run-expired".to_string()),
                ttl_secs: Some(10),
                ..Default::default()
            },
            unix_now().saturating_sub(120),
        )
        .unwrap();

    let cfg = HttpConfig::loopback("127.0.0.1:0".parse().unwrap(), state_dir);
    let (addr, server) = spawn_test_server(&cfg).await;
    let list_req = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}});
    let list_bytes = serde_json::to_vec(&list_req).unwrap();

    // Missing token -> 401 with no hint.
    let (st, body) = http_request(
        addr,
        "POST",
        "/mcp",
        &[
            ("Content-Type", "application/json"),
            ("Accept", "application/json, text/event-stream"),
        ],
        &list_bytes,
    )
    .await;
    assert_eq!(st, 401);
    assert!(body.is_empty());

    // Expired token -> 401 with no hint.
    let (st, body) = mcp_post(addr, &expired.token, list_req.clone()).await;
    assert_eq!(st, 401);
    assert!(body.is_empty());

    // Withdraw revokes immediately.
    let (st, _) = mcp_post(addr, &active_withdraw.token, list_req.clone()).await;
    assert_eq!(st, 200);
    store.withdraw_run("run-withdraw").unwrap();
    let (st, body) = mcp_post(addr, &active_withdraw.token, list_req.clone()).await;
    assert_eq!(st, 401);
    assert!(body.is_empty());

    // End revokes immediately.
    let (st, _) = mcp_post(addr, &active_end.token, list_req.clone()).await;
    assert_eq!(st, 200);
    store.end_run("run-end").unwrap();
    let (st, body) = mcp_post(addr, &active_end.token, list_req).await;
    assert_eq!(st, 401);
    assert!(body.is_empty());

    server.abort();
}

#[tokio::test]
async fn one_run_can_not_take_every_thread_and_the_others_still_answer() {
    let tmp = TempDir::new("slots");
    let state_dir = tmp.0.join("runs");
    let store = RunStore::new(&state_dir);
    let busy = store.create_run(CreateRunOptions::default()).unwrap();
    let calm = store.create_run(CreateRunOptions::default()).unwrap();
    let cfg = HttpConfig::loopback("127.0.0.1:0".parse().unwrap(), state_dir);
    let (addr, server) = spawn_test_server(&cfg).await;
    let call = |name: &str| {
        serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": {}}})
    };

    let slow: Vec<_> = (0..harness_mcp::http::MAX_CALLS_PER_RUN + 4)
        .map(|_| {
            let (token, req) = (busy.token.clone(), call("test_slow"));
            tokio::spawn(async move { mcp_post(addr, &token, req).await })
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (st, body) = mcp_post(addr, &calm.token, call("test_whoami")).await;
    assert_eq!(st, 200);
    assert!(body.contains(&calm.run.id), "another run answers meanwhile: {body}");

    let (mut done, mut refused) = (0, 0);
    for t in slow {
        let (_, body) = t.await.unwrap();
        done += usize::from(body.contains("done"));
        refused += usize::from(body.contains("too many calls at once"));
    }
    assert_eq!((done, refused), (harness_mcp::http::MAX_CALLS_PER_RUN, 4));
    let (_, body) = mcp_post(addr, &busy.token, call("test_whoami")).await;
    assert!(body.contains(&busy.run.id), "the places are free again: {body}");
    assert!(!format!("{busy:?}").contains(&busy.token), "a debug print never shows the token");

    server.abort();
}

#[tokio::test]
async fn method_host_origin_size_rate_and_bind_guards() {
    let tmp = TempDir::new("guards");
    let state_dir = tmp.0.join("runs");
    let store = RunStore::new(&state_dir);
    let run_a = store.create_run(CreateRunOptions::default()).unwrap();
    let run_b = store.create_run(CreateRunOptions::default()).unwrap();

    // Non-loopback bind is refused unless allow_non_loopback is set.
    let non_loop = HttpConfig::loopback("0.0.0.0:7337".parse().unwrap(), state_dir.clone());
    assert!(non_loop.validate_bind().is_err());

    let mut cfg = HttpConfig::loopback("127.0.0.1:0".parse().unwrap(), state_dir);
    cfg.max_body_bytes = 256;
    cfg.rate_limit_max = 2;
    cfg.rate_window = Duration::from_secs(60);
    let (addr, server) = spawn_test_server(&cfg).await;

    // GET and DELETE -> 405 with a valid token, 401 without one (a run of its own, since they count against the rate limit).
    let run_m = store.create_run(CreateRunOptions::default()).unwrap();
    let auth_m = format!("Bearer {}", run_m.token);
    for method in ["GET", "DELETE"] {
        let (st, _) = http_request(addr, method, "/mcp", &[], b"").await;
        assert_eq!(st, 401, "{method} without a token");
        let (st, _) = http_request(addr, method, "/mcp", &[("Authorization", auth_m.as_str())], b"").await;
        assert_eq!(st, 405, "{method} with a token");
    }

    // Wrong Host -> 403; wrong Origin -> 403.
    let auth_a = format!("Bearer {}", run_a.token);
    let (st, _) = http_request(
        addr,
        "POST",
        "/mcp",
        &[("Host", "evil.example"), ("Authorization", &auth_a)],
        b"{}",
    )
    .await;
    assert_eq!(st, 403);
    let (st, _) = http_request(
        addr,
        "POST",
        "/mcp",
        &[("Origin", "https://evil.example"), ("Authorization", &auth_a)],
        b"{}",
    )
    .await;
    assert_eq!(st, 403);

    // Body above max_body_bytes -> 413 (note: runs before rate limit? Rate limit runs first, so use run_b).
    let auth_b = format!("Bearer {}", run_b.token);
    let big = vec![b'x'; 512];
    let (st, _) = http_request(
        addr,
        "POST",
        "/mcp",
        &[
            ("Authorization", &auth_b),
            ("Content-Type", "application/json"),
            ("Accept", "application/json, text/event-stream"),
        ],
        &big,
    )
    .await;
    assert_eq!(st, 413);

    // Per-token rate limit: 2 allowed for run_a, 3rd -> 429, while run_b still gets 200.
    let ping = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}});
    assert_eq!(mcp_post(addr, &run_a.token, ping.clone()).await.0, 200);
    assert_eq!(mcp_post(addr, &run_a.token, ping.clone()).await.0, 200);
    assert_eq!(mcp_post(addr, &run_a.token, ping.clone()).await.0, 429);
    assert_eq!(mcp_post(addr, &run_b.token, ping).await.0, 200);

    server.abort();
}
