// /llm_harness/rust/crates/harness-mcp/src/http.rs
//! Streamable HTTP MCP worker server (`--mcp-http --profile worker`).
//!
//! Serves a single `POST /mcp` endpoint over `rmcp` on `127.0.0.1` by default,
//! refusing non-loopback binds unless explicitly overridden, enforcing `Host`
//! and `Origin` checks (403), opaque Bearer token auth (401), per-token rate
//! limits (429), and request body size limits (413). No global run state.

use crate::admin::{sha256_hex, RunStore};
use crate::run::Run;
use axum::body::{to_bytes, Body};
use axum::extract::{Request, State};
use axum::http::header::{ALLOW, AUTHORIZATION, CONTENT_LENGTH, HOST, ORIGIN};
use axum::http::{Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::post_service;
use axum::Router;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, JsonObject,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData as McpError, ServerHandler};
use std::collections::{HashMap, VecDeque};
use std::io::Write;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

pub const DEFAULT_LISTEN_ADDR: &str = "127.0.0.1:7337";
pub const DEFAULT_MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
pub const DEFAULT_RATE_LIMIT_MAX: usize = 120;
pub const DEFAULT_RATE_WINDOW_SECS: u64 = 60;
pub const DEFAULT_JOB_SWEEP_SECS: u64 = 30;
/// Tool calls of one run that may be under way at once; one more is refused, so a run never takes the threads of the others.
pub const MAX_CALLS_PER_RUN: usize = 8;
/// Token look-ups under way at once: they read files, and anyone who reaches the port can cause one.
const MAX_TOKEN_LOOKUPS: usize = 16;

/// Contract function pointer returning tool schemas for a module.
pub type ToolsFn = fn() -> Vec<serde_json::Value>;
/// Contract function pointer dispatching a tool call for a module.
pub type CallFn = fn(&Run, &str, &serde_json::Value) -> Option<Result<serde_json::Value, String>>;

/// One tool module plugged into the worker MCP server (`lib.rs` contract).
#[derive(Clone, Copy)]
pub struct ToolModule {
    pub tools: ToolsFn,
    pub call: CallFn,
}

/// Modules wired into the worker server.
///
/// Every module implementing `tools()` and `call()` per the `lib.rs` contract:
/// reads, edits, layered rules and jobs.
pub fn default_tool_modules() -> Vec<ToolModule> {
    vec![
        ToolModule { tools: crate::reads::tools, call: crate::reads::call },
        ToolModule { tools: crate::edits::tools, call: crate::edits::call },
        ToolModule { tools: crate::layers::tools, call: crate::layers::call },
        ToolModule { tools: crate::jobs::tools, call: crate::jobs::call },
    ]
}

/// Configuration for the worker HTTP server.
#[derive(Debug, Clone)]
pub struct HttpConfig {
    pub listen: SocketAddr,
    pub state_dir: PathBuf,
    pub allow_non_loopback: bool,
    pub allowed_hosts: Vec<String>,
    pub allowed_origins: Vec<String>,
    pub max_body_bytes: usize,
    pub rate_limit_max: usize,
    pub rate_window: Duration,
    pub job_sweep_interval: Duration,
}

impl HttpConfig {
    pub fn loopback(listen: SocketAddr, state_dir: PathBuf) -> Self {
        Self {
            listen,
            state_dir,
            allow_non_loopback: false,
            allowed_hosts: Vec::new(),
            allowed_origins: Vec::new(),
            max_body_bytes: DEFAULT_MAX_BODY_BYTES,
            rate_limit_max: DEFAULT_RATE_LIMIT_MAX,
            rate_window: Duration::from_secs(DEFAULT_RATE_WINDOW_SECS),
            job_sweep_interval: Duration::from_secs(DEFAULT_JOB_SWEEP_SECS),
        }
    }

    /// Enforce spec 4.1: refuse non-loopback bind addresses unless explicitly allowed.
    pub fn validate_bind(&self) -> Result<(), String> {
        if !self.listen.ip().is_loopback() && !self.allow_non_loopback {
            return Err(format!(
                "refusing to bind non-loopback address '{}' (pass --allow-non-loopback to override)",
                self.listen
            ));
        }
        Ok(())
    }
}

#[derive(Clone)]
struct GuardState {
    store: RunStore,
    allowed_hosts: Arc<Vec<String>>,
    allowed_origins: Arc<Vec<String>>,
    max_body_bytes: usize,
    limiter: Arc<RateLimiter>,
    implicit_loopback: bool,
    lookups: Arc<Semaphore>,
}

struct RateLimiter {
    max_requests: usize,
    window: Duration,
    buckets: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl RateLimiter {
    fn new(max_requests: usize, window: Duration) -> Self {
        Self {
            max_requests,
            window,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Check and record one request for a hashed token key.
    fn check(&self, token_hash: &str) -> bool {
        if self.max_requests == 0 {
            return false;
        }
        let now = Instant::now();
        let mut map = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|key, q| key == token_hash || q.back().is_some_and(|&last| now.duration_since(last) < self.window));
        let q = map.entry(token_hash.to_string()).or_default();
        while let Some(&front) = q.front() {
            if now.duration_since(front) >= self.window {
                q.pop_front();
            } else {
                break;
            }
        }
        if q.len() >= self.max_requests {
            return false;
        }
        q.push_back(now);
        true
    }
}

/// The calls under way, counted per run.
#[derive(Default)]
struct CallSlots {
    runs: Mutex<HashMap<String, Arc<Semaphore>>>,
}

impl CallSlots {
    /// A place for one more call of this run, or None when the run has [`MAX_CALLS_PER_RUN`] under way.
    fn take(&self, run_id: &str) -> Option<OwnedSemaphorePermit> {
        let mut runs = self.runs.lock().unwrap_or_else(|e| e.into_inner());
        // Comment (invariant): each permit holds a clone of its run's semaphore, so a count of one means no call is under way
        runs.retain(|_, slots| Arc::strong_count(slots) > 1);
        let slots = runs.entry(run_id.to_string()).or_insert_with(|| Arc::new(Semaphore::new(MAX_CALLS_PER_RUN)));
        Arc::clone(slots).try_acquire_owned().ok()
    }
}

#[derive(Clone)]
struct WorkerHandler {
    modules: Arc<Vec<ToolModule>>,
    slots: Arc<CallSlots>,
}

impl ServerHandler for WorkerHandler {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }

    fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        ctx: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<ListToolsResult, McpError>> + Send + '_ {
        let run = ctx
            .extensions
            .get::<axum::http::request::Parts>()
            .and_then(|parts| parts.extensions.get::<Run>())
            .cloned();
        // Comment (decision): with an authenticated run, a job tool is listed as jobs::tools_for_run gives it, so job_start names the run's own cataloged jobs and their path schemas; matched by tool name, so the module list and ToolModule stay as they are
        let run_jobs: Vec<serde_json::Value> = run.as_ref().map(crate::jobs::tools_for_run).unwrap_or_default();
        let mut tools = Vec::new();
        for module in self.modules.iter() {
            for entry in (module.tools)() {
                let name = entry.get("name").and_then(|n| n.as_str()).map(str::to_string);
                let entry = run_jobs
                    .iter()
                    .find(|t| name.is_some() && t.get("name").and_then(|n| n.as_str()) == name.as_deref())
                    .cloned()
                    .unwrap_or(entry);
                if let Some(tool) = json_to_tool(&entry) {
                    tools.push(tool);
                }
            }
        }
        std::future::ready(Ok(ListToolsResult {
            tools,
            ..Default::default()
        }))
    }

    fn call_tool(
        &self,
        request: CallToolRequestParams,
        ctx: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<CallToolResponse, McpError>> + Send + '_ {
        let run = ctx
            .extensions
            .get::<axum::http::request::Parts>()
            .and_then(|parts| parts.extensions.get::<Run>())
            .cloned();
        let modules = Arc::clone(&self.modules);
        let slots = Arc::clone(&self.slots);
        async move {
            let Some(run) = run else {
                return Ok(CallToolResult::error(vec![ContentBlock::text(
                    "missing authenticated run context",
                )])
                .into());
            };
            let args = serde_json::Value::Object(request.arguments.unwrap_or_default());
            let name = request.name.to_string();
            // Comment (constraint): a tool call waits on the run's lock, on files or on docker, so it runs off the server's own threads; on them a few slow calls would stop every other run's requests
            let Some(slot) = slots.take(&run.id) else {
                return Ok(result_to_response(Err(format!(
                    "too many calls at once: this run already has {MAX_CALLS_PER_RUN} under way; wait for one to end, then send this one again"
                ))));
            };
            let done = tokio::task::spawn_blocking(move || {
                let _slot = slot;
                modules
                    .iter()
                    .find_map(|m| (m.call)(&run, &name, &args))
                    .unwrap_or_else(|| Err(format!("unknown tool: {name}")))
            })
            .await
            .unwrap_or_else(|_| Err("the tool call stopped on an internal error".to_string()));
            Ok(result_to_response(done))
        }
    }
}

fn json_to_tool(val: &serde_json::Value) -> Option<Tool> {
    let name = val.get("name")?.as_str()?.to_string();
    let desc = val
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let schema: JsonObject = val
        .get("inputSchema")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_else(|| {
            let mut m = JsonObject::new();
            m.insert(
                "type".to_string(),
                serde_json::Value::String("object".to_string()),
            );
            m
        });
    Some(Tool::new(name, desc, Arc::new(schema)))
}

fn result_to_response(res: Result<serde_json::Value, String>) -> CallToolResponse {
    match res {
        Err(msg) => CallToolResult::error(vec![ContentBlock::text(msg)]).into(),
        Ok(val) => {
            if let Some(img) = val.get("image").and_then(|v| v.as_object()) {
                if let (Some(data), Some(mime)) = (
                    img.get("data").and_then(|v| v.as_str()),
                    img.get("mimeType").and_then(|v| v.as_str()),
                ) {
                    let mut blocks = vec![ContentBlock::image(data.to_string(), mime.to_string())];
                    if let Some(text) = val.get("text").and_then(|v| v.as_str()) {
                        blocks.push(ContentBlock::text(text.to_string()));
                    }
                    return CallToolResult::success(blocks).into();
                }
            }
            let text = serde_json::to_string(&val).unwrap_or_else(|_| "{}".to_string());
            // Comment (decision): a scoped_edit call that kept nothing carries its whole scorecard but is marked as an error, so a chat that reads only the outcome never takes a refused edit for a done one
            if val.get("kept") == Some(&serde_json::Value::Bool(false)) {
                return CallToolResult::error(vec![ContentBlock::text(text)]).into();
            }
            CallToolResult::success(vec![ContentBlock::text(text)]).into()
        }
    }
}

fn is_allowed_host(host_header: &str, allowed_hosts: &[String], implicit_loopback: bool) -> bool {
    let norm = host_header.trim().to_ascii_lowercase();
    if norm.is_empty() {
        return false;
    }
    if allowed_hosts
        .iter()
        .any(|h| h.trim().eq_ignore_ascii_case(&norm))
    {
        return true;
    }
    let bare = strip_host_port(&norm);
    implicit_loopback && matches!(bare, "127.0.0.1" | "localhost" | "[::1]" | "::1")
}

fn strip_host_port(host: &str) -> &str {
    if let Some(rest) = host.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            return &host[..=end + 1];
        }
        return host;
    }
    match host.rsplit_once(':') {
        Some((h, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => h,
        _ => host,
    }
}

fn is_allowed_origin(origin_header: &str, allowed_origins: &[String]) -> bool {
    let norm = origin_header.trim().trim_end_matches('/');
    if norm.is_empty() || allowed_origins.is_empty() {
        return false;
    }
    allowed_origins
        .iter()
        .any(|o| o.trim().trim_end_matches('/').eq_ignore_ascii_case(norm))
}

async fn host_origin_middleware(
    State(state): State<GuardState>,
    req: Request,
    next: Next,
) -> Response {
    let host_ok = req
        .headers()
        .get(HOST)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|h| is_allowed_host(h, &state.allowed_hosts, state.implicit_loopback));
    if !host_ok {
        return StatusCode::FORBIDDEN.into_response();
    }

    if let Some(origin_val) = req.headers().get(ORIGIN) {
        let origin_ok = origin_val
            .to_str()
            .ok()
            .is_some_and(|o| is_allowed_origin(o, &state.allowed_origins));
        if !origin_ok {
            return StatusCode::FORBIDDEN.into_response();
        }
    }

    next.run(req).await
}

async fn auth_and_limits_middleware(
    State(state): State<GuardState>,
    req: Request,
    next: Next,
) -> Response {
    let bearer = req
        .headers()
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|t| !t.is_empty());

    let Some(token) = bearer else {
        return StatusCode::UNAUTHORIZED.into_response();
    };

    // Comment (constraint): the look-up reads every run's record and happens before anyone is known, so what can not be a token costs nothing, and the rest runs off the server's own threads, a few at a time
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let token_hash = sha256_hex(token.as_bytes());
    let Ok(lookup) = Arc::clone(&state.lookups).acquire_owned().await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let (store, secret) = (state.store.clone(), token.to_string());
    let found = tokio::task::spawn_blocking(move || {
        let _lookup = lookup;
        store.authenticate(&secret)
    })
    .await;
    let run = match found {
        Ok(Ok(run)) => run,
        Ok(Err(_)) => return StatusCode::UNAUTHORIZED.into_response(),
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    if req.method() != Method::POST {
        return (StatusCode::METHOD_NOT_ALLOWED, [(ALLOW, "POST")]).into_response();
    }
    if !state.limiter.check(&token_hash) {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }

    if let Some(len) = req
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<usize>().ok())
    {
        if len > state.max_body_bytes {
            return StatusCode::PAYLOAD_TOO_LARGE.into_response();
        }
    }

    let (mut parts, body) = req.into_parts();
    let bytes = match to_bytes(body, state.max_body_bytes).await {
        Ok(b) => b,
        Err(_) => return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
    };

    parts.extensions.insert(run);
    let rebuilt = Request::from_parts(parts, Body::from(bytes));
    next.run(rebuilt).await
}

/// Build the Axum router serving `POST /mcp` for the given config and tool modules.
pub fn build_router(cfg: &HttpConfig, modules: Vec<ToolModule>) -> Router {
    let guard_state = GuardState {
        store: RunStore::new(&cfg.state_dir),
        allowed_hosts: Arc::new(cfg.allowed_hosts.clone()),
        allowed_origins: Arc::new(cfg.allowed_origins.clone()),
        max_body_bytes: cfg.max_body_bytes,
        limiter: Arc::new(RateLimiter::new(cfg.rate_limit_max, cfg.rate_window)),
        implicit_loopback: !cfg.allow_non_loopback || cfg.allowed_hosts.is_empty(),
        lookups: Arc::new(Semaphore::new(MAX_TOKEN_LOOKUPS)),
    };
    let slots = Arc::new(CallSlots::default());

    let modules = Arc::new(modules);
    let mcp_service = StreamableHttpService::new(
        move || {
            Ok(WorkerHandler {
                modules: Arc::clone(&modules),
                slots: Arc::clone(&slots),
            })
        },
        Arc::new(NeverSessionManager::default()),
        StreamableHttpServerConfig::default()
            .with_legacy_session_mode(false)
            .with_json_response(true),
    );

    // Comment (order): the token is checked before the method, so a GET or DELETE on
    // /mcp gets 401 without a valid token and 405 with one, while Host/Origin is an
    // outer layer so a bad Host or Origin gets 403 on every connection (spec 4.3).
    Router::new()
        .route("/mcp", post_service(mcp_service))
        .route_layer(middleware::from_fn_with_state(
            guard_state.clone(),
            auth_and_limits_middleware,
        ))
        .layer(middleware::from_fn_with_state(
            guard_state,
            host_origin_middleware,
        ))
}

/// Spawn a periodic background task that sweeps expired jobs for every active run.
pub fn spawn_job_sweeper(
    store: RunStore,
    interval: Duration,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(interval);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            let s = store.clone();
            let _ = tokio::task::spawn_blocking(move || {
                if let Ok(runs) = s.list_active_runs() {
                    for run in runs {
                        let _ = crate::jobs::sweep_expired_jobs(&run);
                    }
                }
                for run in s.list_ended_runs().unwrap_or_default() {
                    let _ = crate::jobs::stop_all_jobs(&run);
                }
            })
            .await;
        }
    })
}

/// Bind, announce the listening URL, sweep expired jobs, and serve until shutdown.
pub async fn serve(cfg: HttpConfig, modules: Vec<ToolModule>) -> Result<(), String> {
    cfg.validate_bind()?;
    let listener = tokio::net::TcpListener::bind(cfg.listen)
        .await
        .map_err(|e| format!("cannot bind '{}': {e}", cfg.listen))?;
    let local_addr = listener
        .local_addr()
        .map_err(|e| format!("cannot read bound address: {e}"))?;

    let _sweeper = spawn_job_sweeper(RunStore::new(&cfg.state_dir), cfg.job_sweep_interval);
    let router = build_router(&cfg, modules);

    println!("listening on http://{local_addr}/mcp");
    let _ = std::io::stdout().flush();

    axum::serve(listener, router)
        .await
        .map_err(|e| format!("MCP HTTP server error: {e}"))
}

/// Parse CLI flags for `llm_harness --mcp-http --profile worker ...` and run the server.
pub fn run_cli(args: &[String]) -> Result<(), String> {
    let cfg = parse_cli_config(args)?;
    cfg.validate_bind()?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("cannot start tokio runtime: {e}"))?;
    rt.block_on(serve(cfg, default_tool_modules()))
}

pub fn parse_cli_config(args: &[String]) -> Result<HttpConfig, String> {
    let mut profile: Option<String> = None;
    let mut listen_raw: Option<String> = None;
    let mut state_dir: Option<PathBuf> = None;
    let mut workspace_dir: Option<PathBuf> = None;
    let mut allow_non_loopback = false;
    let mut allowed_hosts = Vec::new();
    let mut allowed_origins = Vec::new();
    let mut max_body_bytes = DEFAULT_MAX_BODY_BYTES;
    let mut rate_limit_max = DEFAULT_RATE_LIMIT_MAX;
    let mut rate_window_secs = DEFAULT_RATE_WINDOW_SECS;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--mcp-http" => i += 1,
            "--profile" => {
                profile = Some(need_val(args, i, arg)?.to_string());
                i += 2;
            }
            "--listen" | "--bind" => {
                listen_raw = Some(need_val(args, i, arg)?.to_string());
                i += 2;
            }
            "--state" | "--runs-dir" => {
                state_dir = Some(PathBuf::from(need_val(args, i, arg)?));
                i += 2;
            }
            "--workspace" => {
                workspace_dir = Some(PathBuf::from(need_val(args, i, arg)?));
                i += 2;
            }
            "--allow-non-loopback" => {
                allow_non_loopback = true;
                i += 1;
            }
            "--allow-host" => {
                allowed_hosts.push(need_val(args, i, arg)?.to_string());
                i += 2;
            }
            "--allow-origin" => {
                allowed_origins.push(need_val(args, i, arg)?.to_string());
                i += 2;
            }
            "--max-body-bytes" => {
                let raw = need_val(args, i, arg)?;
                max_body_bytes = raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --max-body-bytes '{raw}'"))?;
                i += 2;
            }
            "--rate-limit" => {
                let raw = need_val(args, i, arg)?;
                rate_limit_max = raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --rate-limit '{raw}'"))?;
                i += 2;
            }
            "--rate-window-secs" => {
                let raw = need_val(args, i, arg)?;
                rate_window_secs = raw
                    .parse::<u64>()
                    .map_err(|_| format!("invalid --rate-window-secs '{raw}'"))?;
                i += 2;
            }
            other => return Err(format!("unknown --mcp-http option: '{other}'")),
        }
    }

    match profile.as_deref() {
        Some("worker") | None => {}
        Some(other) => {
            return Err(format!(
                "unsupported --profile '{other}' (expected 'worker')"
            ))
        }
    }

    let addr_str = listen_raw.as_deref().unwrap_or(DEFAULT_LISTEN_ADDR);
    let listen: SocketAddr = addr_str
        .parse()
        .map_err(|e| format!("invalid --listen address '{addr_str}': {e}"))?;

    let resolved_state = state_dir.unwrap_or_else(|| {
        workspace_dir
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
            .join(".harness-mcp-runs")
    });

    Ok(HttpConfig {
        listen,
        state_dir: resolved_state,
        allow_non_loopback,
        allowed_hosts,
        allowed_origins,
        max_body_bytes,
        rate_limit_max,
        rate_window: Duration::from_secs(rate_window_secs),
        job_sweep_interval: Duration::from_secs(DEFAULT_JOB_SWEEP_SECS),
    })
}

fn need_val<'a>(args: &'a [String], idx: usize, flag: &str) -> Result<&'a str, String> {
    args.get(idx + 1)
        .map(|s| s.as_str())
        .ok_or_else(|| format!("missing value for {flag}"))
}
