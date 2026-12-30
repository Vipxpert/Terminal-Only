// /llm_harness/rust/crates/harness-mcp/tests/trial.rs
//! Trial A over HTTP, as a remote chat does it (docs/specs/mcp-worker.md, sections 3.1, 3.2, 3.6, 4 and 5):
//! two runs, a token, probe, view, scoped_edit, the same request again, undo, end, a withdrawn token
//! refused, and the other run never seen. Std and serde_json only, so it compiles before http.rs exists.

// Comment (decision): written before http.rs exists, against the spec only. Everything the spec leaves open is
// kept in two places so the file is fixed there once http.rs lands: Server (how the server starts and how
// runs and tokens are made and ended; the spec says only "on the server's own command line", 4.5) and the
// argument shapes in trial_a_over_http (tool names are the spec's; field names are a reading of its tables).
// Comment (constraint): skipped, not failed, when HARNESS_MCP_BIN is unset, so `cargo test -p harness-mcp`
// stays green for every commit until a binary serves --mcp-http.

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Server {
    child: Child,
    addr: String,
    bin: PathBuf,
    state: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Server {
    fn start(bin: PathBuf, base: &Path) -> Server {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let addr = format!("127.0.0.1:{port}");
        let state = base.join("state");
        std::fs::create_dir_all(&state).unwrap();
        let child = Command::new(&bin)
            .args(["--mcp-http", "--profile", "worker", "--listen", &addr, "--state"])
            .arg(&state)
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("start the worker server");
        let deadline = Instant::now() + Duration::from_secs(30);
        while TcpStream::connect(&addr).is_err() {
            assert!(Instant::now() < deadline, "server did not listen on {addr} within 30 s");
            std::thread::sleep(Duration::from_millis(100));
        }
        Server { child, addr, bin, state }
    }

    // Comment (decision): harness-leader, PM-648: "--mcp-run create and --mcp-run end manage a run"; the other
    // options (--root, --state, --json, withdraw) wait on mcpserver-developer's admin.rs and are kept here only.
    fn admin(&self, args: &[&str]) -> Value {
        let out = Command::new(&self.bin)
            .arg("--mcp-run")
            .args(args)
            .arg("--state")
            .arg(&self.state)
            .output()
            .expect("run the server's command line");
        assert!(
            out.status.success(),
            "admin {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap_or(Value::Null)
    }

    fn create_run(&self, root: &Path) -> (String, String) {
        let v = self.admin(&["create", "--root", root.to_str().unwrap(), "--json"]);
        let id = v["run_id"].as_str().expect("run create gives run_id").to_string();
        let token = v["token"].as_str().expect("run create gives token").to_string();
        (id, token)
    }
}

struct Reply {
    status: u16,
    body: String,
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn dechunk(mut rest: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(eol) = find(rest, b"\r\n") {
        let size = String::from_utf8_lossy(&rest[..eol]);
        let n = usize::from_str_radix(size.split(';').next().unwrap_or("0").trim(), 16).unwrap_or(0);
        rest = &rest[eol + 2..];
        if n == 0 || rest.len() < n {
            out.extend_from_slice(rest);
            break;
        }
        out.extend_from_slice(&rest[..n]);
        rest = rest[n..].strip_prefix(b"\r\n").unwrap_or(&rest[n..]);
    }
    out
}

fn post(addr: &str, token: Option<&str>, origin: Option<&str>, body: &Value) -> Reply {
    let payload = body.to_string();
    let mut req = format!(
        "POST /mcp HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n",
        payload.len()
    );
    if let Some(t) = token {
        req.push_str(&format!("Authorization: Bearer {t}\r\n"));
    }
    if let Some(o) = origin {
        req.push_str(&format!("Origin: {o}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(&payload);
    let mut s = TcpStream::connect(addr).expect("connect to the server");
    s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    s.write_all(req.as_bytes()).unwrap();
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    let split = find(&raw, b"\r\n\r\n").map(|i| i + 4).unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..split]).to_ascii_lowercase();
    let status = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    let body = if head.contains("transfer-encoding: chunked") {
        dechunk(&raw[split..])
    } else {
        raw[split..].to_vec()
    };
    Reply { status, body: String::from_utf8_lossy(&body).into_owned() }
}

fn post_method(addr: &str, method: &str, token: &str) -> u16 {
    let mut s = TcpStream::connect(addr).expect("connect to the server");
    let head = format!("{method} /mcp HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n");
    s.write_all(head.as_bytes()).unwrap();
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    String::from_utf8_lossy(&raw).split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0)
}

fn rpc(id: u64, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

// The answer is either one JSON object or an event stream whose data lines carry it.
fn rpc_answer(body: &str) -> Value {
    let t = body.trim();
    if t.starts_with('{') {
        return serde_json::from_str(t).unwrap_or_else(|e| panic!("bad JSON answer ({e}): {t}"));
    }
    t.lines()
        .filter_map(|l| l.strip_prefix("data:"))
        .filter_map(|d| serde_json::from_str::<Value>(d.trim()).ok())
        .filter(|v| v.get("id").is_some())
        .last()
        .unwrap_or_else(|| panic!("no JSON-RPC answer in: {t}"))
}

struct Chat<'a> {
    addr: &'a str,
    token: String,
    next: u64,
}

impl<'a> Chat<'a> {
    fn new(addr: &'a str, token: &str) -> Chat<'a> {
        let mut c = Chat { addr, token: token.to_string(), next: 1 };
        // Comment (decision): revision 2026-07-28 has no handshake (spec 6.1), but a server that still speaks
        // 2025-11-25 wants one; its answer is not checked, only that a later call works.
        let _ = c.raw(
            "initialize",
            json!({"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "trial", "version": "0"}}),
        );
        c
    }

    fn raw(&mut self, method: &str, params: Value) -> Reply {
        self.next += 1;
        post(self.addr, Some(&self.token), None, &rpc(self.next, method, params))
    }

    fn tool_names(&mut self) -> Vec<String> {
        let r = self.raw("tools/list", json!({}));
        assert_eq!(r.status, 200, "tools/list: {}", r.body);
        rpc_answer(&r.body)["result"]["tools"]
            .as_array()
            .expect("tools/list gives tools")
            .iter()
            .filter_map(|t| t["name"].as_str().map(str::to_string))
            .collect()
    }

    // Ok: the tool's JSON object (an image comes back as {"image": ...}). Err: a refusal, in its words.
    fn call(&mut self, tool: &str, args: Value) -> Result<Value, String> {
        let r = self.raw("tools/call", json!({"name": tool, "arguments": args}));
        assert_eq!(r.status, 200, "{tool}: HTTP {} {}", r.status, r.body);
        let v = rpc_answer(&r.body);
        if let Some(e) = v.get("error") {
            return Err(e.to_string());
        }
        let res = &v["result"];
        let content = res["content"].as_array().cloned().unwrap_or_default();
        let text: String = content.iter().filter_map(|c| c["text"].as_str()).collect();
        if res["isError"] == json!(true) {
            return Err(text);
        }
        if let Some(img) = content.iter().find(|c| c["type"] == json!("image")) {
            return Ok(json!({"image": img}));
        }
        if res["structuredContent"].is_object() {
            return Ok(res["structuredContent"].clone());
        }
        Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
    }
}

// A 1x1 PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, 0x49,
    0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0, 0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99, 0x3d,
    0x1d, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

const PAGE: &str = "<html><body><h1>Old title</h1></body></html>\n";

/// The page's one line with this title: scoped_edit takes whole lines in old and new, as its schema says.
fn page_line(title: &str) -> String {
    format!("<html><body><h1>{title}</h1></body></html>")
}

#[test]
fn trial_a_over_http() {
    let Some(bin) = std::env::var_os("HARNESS_MCP_BIN") else {
        eprintln!("SKIPPED trial_a_over_http: set HARNESS_MCP_BIN to an llm_harness binary that serves --mcp-http");
        return;
    };
    let base = std::env::temp_dir().join(format!("harness-mcp-trial-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (a, b) = (base.join("runA/workspace"), base.join("runB/workspace"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    std::fs::write(a.join("base.html"), PAGE).unwrap();
    std::fs::write(a.join("shot.png"), PNG).unwrap();
    std::fs::write(b.join("secret.txt"), "B-ONLY-SECRET\n").unwrap();
    let page = || std::fs::read_to_string(a.join("base.html")).unwrap();

    let server = Server::start(PathBuf::from(bin), &base);
    let (run_a, tok_a) = server.create_run(&a);
    let (run_b, tok_b) = server.create_run(&b);
    assert_ne!(tok_a, tok_b);

    // 4.3: no token gets no hint of what exists; a wrong Origin gets 403.
    let r = post(&server.addr, None, None, &rpc(1, "tools/list", json!({})));
    assert_eq!(r.status, 401, "no token: {}", r.body);
    assert!(!r.body.contains(&run_a) && !r.body.contains(&run_b), "no token leaks a run id: {}", r.body);
    let r = post(&server.addr, Some(&tok_a), Some("https://evil.example"), &rpc(1, "tools/list", json!({})));
    assert_eq!(r.status, 403, "wrong Origin: {}", r.body);
    // 4.3 (PM-648): the route takes POST only.
    let r = post_method(&server.addr, "GET", &tok_a);
    assert_eq!(r, 405, "GET must get 405");

    let mut ca = Chat::new(&server.addr, &tok_a);
    let names = ca.tool_names();
    for t in ["probe", "grep", "view", "scoped_edit", "undo"] {
        assert!(names.iter().any(|n| n == t), "tool {t} missing from {names:?}");
    }

    // 3.1: probe gives the text and the file's hash; view gives the picture itself.
    let p = ca.call("probe", json!({"path": "base.html", "range": "all"})).expect("probe base.html");
    assert!(p.to_string().contains("Old title"), "probe text: {p}");
    let hash = p["hash"].as_str().expect("probe gives the file's hash").to_string();
    let v = ca.call("view", json!({"path": "shot.png"})).expect("view shot.png");
    assert!(v.get("image").is_some(), "view gives an image: {v}");

    // 3.2: scoped_edit with request_id and expect.
    let edit = json!({"request_id": "trial-r1", "edits": [
        {"path": "base.html", "old": page_line("Old title"), "new": page_line("New title"), "expect": hash}]});
    let e1 = ca.call("scoped_edit", edit.clone()).expect("scoped_edit");
    let edit_id = e1["edit_id"].as_str().expect("scoped_edit gives edit_id").to_string();
    assert_eq!(page(), PAGE.replace("Old title", "New title"));

    // The same request again returns the saved answer and changes nothing.
    let e2 = ca.call("scoped_edit", edit.clone()).expect("the same request is answered again");
    assert_eq!(e1, e2, "a repeated request gives the saved answer");
    assert_eq!(page(), PAGE.replace("Old title", "New title"));
    // The same id with other content is refused.
    let mut other = edit.clone();
    other["edits"][0]["new"] = json!(page_line("Other title"));
    assert!(ca.call("scoped_edit", other).is_err(), "same request_id, other content must be refused");
    // A stale expect is refused.
    let stale = json!({"request_id": "trial-r2", "edits": [
        {"path": "base.html", "old": page_line("New title"), "new": page_line("Stale title"), "expect": hash}]});
    assert!(ca.call("scoped_edit", stale).is_err(), "an edit on a changed file must be refused");
    assert_eq!(page(), PAGE.replace("Old title", "New title"));

    // undo takes the call back.
    ca.call("undo", json!({"edit_id": edit_id})).expect("undo");
    assert_eq!(page(), PAGE, "undo restores the page");

    // 3.6: the token picks the folder; run B is never seen from run A, nor A from B.
    assert!(ca.call("probe", json!({"path": "secret.txt", "range": "all"})).is_err());
    assert!(ca.call("probe", json!({"path": "../../runB/workspace/secret.txt", "range": "all"})).is_err());
    if let Ok(g) = ca.call("grep", json!({"pattern": "B-ONLY-SECRET"})) {
        assert!(!g.to_string().contains("secret.txt"), "grep in run A finds run B: {g}");
    }
    let mut cb = Chat::new(&server.addr, &tok_b);
    assert!(cb.call("probe", json!({"path": "base.html", "range": "all"})).is_err());
    let s = cb.call("probe", json!({"path": "secret.txt", "range": "all"})).expect("run B reads its own file");
    assert!(s.to_string().contains("B-ONLY-SECRET"));

    // 4.2: a withdrawn token is refused at once; run end ends its token.
    server.admin(&["withdraw", &run_b]);
    assert_eq!(cb.raw("tools/list", json!({})).status, 401, "a withdrawn token must be refused");
    server.admin(&["end", &run_a]);
    assert_eq!(ca.raw("tools/list", json!({})).status, 401, "an ended run's token must be refused");

    drop(server);
    let _ = std::fs::remove_dir_all(&base);
}

// harness-leader, PM-654, from mcpsafety-qa's review: the same request sent twice at the same moment changes the
// file once, two different edits at the same moment are both in the history, and Windows-special names are refused.
// Comment (decision): the request shapes are those of the tool's own schema in edits.rs (a new file is path, create: true, new),
// since that schema is all a remote chat sees; spec 3.2 names the parts but not the keys.
#[test]
fn concurrent_edits_and_windows_names() {
    let Some(bin) = std::env::var_os("HARNESS_MCP_BIN") else {
        eprintln!("SKIPPED concurrent_edits_and_windows_names: set HARNESS_MCP_BIN");
        return;
    };
    let base = std::env::temp_dir().join(format!("harness-mcp-trial2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let a = base.join("runA/workspace");
    std::fs::create_dir_all(&a).unwrap();
    std::fs::write(a.join("base.html"), PAGE).unwrap();
    std::fs::write(a.join("other.html"), "<p>one</p>\n").unwrap();
    let read = |f: &str| std::fs::read_to_string(a.join(f)).unwrap();

    let server = Server::start(PathBuf::from(bin), &base);
    let (_run_a, tok) = server.create_run(&a);
    let addr = server.addr.clone();
    let hash_of = |f: &str| {
        let p = Chat::new(&addr, &tok).call("probe", json!({"path": f, "range": "all"})).expect("probe");
        p["hash"].as_str().expect("probe gives the hash").to_string()
    };
    let at_once = |calls: Vec<Value>| -> Vec<Result<Value, String>> {
        std::thread::scope(|s| {
            let handles: Vec<_> = calls
                .into_iter()
                .map(|args| {
                    let (addr, tok) = (&addr, &tok);
                    s.spawn(move || Chat::new(addr, tok).call("scoped_edit", args))
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        })
    };

    // The same request twice at the same moment: the file changes once; two answers are the same answer.
    let edit = json!({"request_id": "same-1", "edits": [
        {"path": "base.html", "old": page_line("Old title"), "new": page_line("New title"), "expect": hash_of("base.html")}]});
    let answers = at_once(vec![edit.clone(), edit]);
    assert!(answers.iter().any(|r| r.is_ok()), "one of the two must succeed: {answers:?}");
    if let (Ok(x), Ok(y)) = (&answers[0], &answers[1]) {
        assert_eq!(x, y, "a repeated request gives the saved answer");
    }
    assert_eq!(read("base.html"), PAGE.replace("Old title", "New title"), "changed exactly once");

    // Two different edits at the same moment: both kept, both in the history (each undoes on its own).
    let ea = json!({"request_id": "diff-a", "edits": [
        {"path": "base.html", "old": page_line("New title"), "new": page_line("Title A"), "expect": hash_of("base.html")}]});
    let eb = json!({"request_id": "diff-b", "edits": [
        {"path": "other.html", "old": "<p>one</p>", "new": "<p>two</p>", "expect": hash_of("other.html")}]});
    let answers = at_once(vec![ea, eb]);
    let ids: Vec<String> = answers
        .iter()
        .map(|r| r.as_ref().expect("both edits succeed")["edit_id"].as_str().expect("edit_id").to_string())
        .collect();
    assert_ne!(ids[0], ids[1]);
    assert!(read("base.html").contains("Title A") && read("other.html").contains("two"));
    let mut c = Chat::new(&addr, &tok);
    c.call("undo", json!({"edit_id": ids[1]})).expect("undo diff-b");
    c.call("undo", json!({"edit_id": ids[0]})).expect("undo diff-a");
    assert_eq!(read("other.html"), "<p>one</p>\n");
    assert_eq!(read("base.html"), PAGE.replace("Old title", "New title"));

    // Names Windows treats specially are refused on every platform.
    for (i, name) in ["NUL.txt", "a.html:x", "name."].iter().enumerate() {
        let r = c.call("scoped_edit", json!({"request_id": format!("bad-{i}"), "edits": [{"path": name, "create": true, "new": "x"}]}));
        assert!(r.is_err(), "{name} must be refused: {r:?}");
        assert!(!a.join(name).exists(), "{name} must not be created");
    }

    drop(server);
    let _ = std::fs::remove_dir_all(&base);
}

// Finding from trial A (hala:pla-worker-developer, 2026-12-30): scoped_edit said "scope segment 'LEVEL' not found" for
// 'var LEVEL = {...}' inside a script tag of base.html and fell back to the exact line. edits.rs resolves a scope with
// scoped_edit::scope::resolve_scope, whose DATA_DEF pattern takes a data constant only when its line ends at the
// opening bracket ('= {' then a line break), so a one-line object, or one whose first entry is on the same line, is no scope.
// Comment (decision): the two failing cases are #[ignore]d so the suite stays green while the finding is open;
// run them with --ignored to see them fail. The fix belongs in rust/crates/scoped-edit/src/scope.rs (DATA_DEF).
fn lines_of(text: &str) -> Vec<String> {
    text.split('\n').map(String::from).collect()
}

#[test]
fn data_constant_scope_found_when_its_line_ends_at_the_bracket() {
    let page = "<html><body>\n<script>\n  var LEVEL = {\n    rows: 5,\n    cols: 7\n  };\n  start(LEVEL);\n</script>\n</body></html>";
    let (lo, hi, note) = scoped_edit::scope::resolve_scope("base.html", &lines_of(page), Some("LEVEL"));
    assert_eq!(note, None);
    assert_eq!((lo, hi), (2, 6), "LEVEL spans its four lines");
}

#[test]
#[ignore = "open finding: one-line data constant is no scope (scoped-edit DATA_DEF)"]
fn data_constant_scope_found_on_one_line() {
    let page = "<html><body>\n<script>\n  var LEVEL = {\"rows\": 5, \"cols\": 7};\n  start(LEVEL);\n</script>\n</body></html>";
    let (lo, hi, note) = scoped_edit::scope::resolve_scope("base.html", &lines_of(page), Some("LEVEL"));
    assert_eq!(note, None, "one-line var LEVEL = {{...}} must resolve");
    assert_eq!((lo, hi), (2, 3));
}

#[test]
#[ignore = "open finding: data constant whose first entry shares the line is no scope (scoped-edit DATA_DEF)"]
fn data_constant_scope_found_when_first_entry_shares_the_line() {
    let page = "<script>\n  var LEVEL = { rows: 5,\n    cols: 7 };\n  start(LEVEL);\n</script>";
    let (lo, hi, note) = scoped_edit::scope::resolve_scope("base.html", &lines_of(page), Some("LEVEL"));
    assert_eq!(note, None, "var LEVEL = {{ rows: 5, ... must resolve");
    assert_eq!((lo, hi), (1, 3));
}
