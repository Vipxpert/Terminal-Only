// /llm_harness.swarm-readme-intro-integrate/rust/crates/harness-core/src/engine/r1/ci.rs
//! harness.py L3060-3345: after a push to GitHub, wait at the user's terminal for the CI/CD checks it started
//! (asked through gh, else GitHub's REST API with the sign-in git keeps) and say how they ended.

use super::footer_more::{_iso_time, CI_BAD, CI_PENDING};
use super::git::run_git;
use super::git_accounts::run_gh;
use super::pyos::{os_path_basename, os_path_join, py_splitlines};
use super::stubs::{agent_mode, print};
use crate::engine::common::{localtime, now, strftime};
use regex::Regex;
use serde_json::Value;
use std::collections::BTreeSet;
use std::io::{IsTerminal, Read, Write};
use std::process::{Command, Stdio};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

fn env_set(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// x when Python would call it truthy, as text; None for None, '', 0, false.
fn truthy_str(v: Option<&Value>) -> Option<String> {
    match v {
        None | Some(Value::Null) | Some(Value::Bool(false)) => None,
        Some(Value::String(s)) if s.is_empty() => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) if n.as_f64() == Some(0.0) => None,
        Some(o) => Some(o.to_string()),
    }
}

/// "%s" % x for a value of GitHub's JSON.
fn pystr(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => "None".into(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => (if *b { "True" } else { "False" }).into(),
        Some(o) => o.to_string(),
    }
}

pub const GITHUB_API: &str = "https://api.github.com";

/// GitHub's REST API address; LLM_HARNESS_GITHUB_API points it at a stand-in on this machine (tests).
pub fn github_api_base() -> String {
    env_set("LLM_HARNESS_GITHUB_API").unwrap_or_else(|| GITHUB_API.to_string()).trim_end_matches('/').to_string()
}

/// subprocess.run(argv, input=text, capture_output=True, timeout=secs, env=...): Ok(None) on timeout.
fn run_with_input(argv: &[&str], input: &str, secs: u64, env: &[(&str, &str)]) -> std::io::Result<Option<(i32, String)>> {
    let mut cmd = Command::new(argv[0]);
    cmd.args(&argv[1..]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn()?;
    let mut sin = child.stdin.take();
    let text = input.to_string();
    let w = std::thread::spawn(move || {
        if let Some(s) = sin.as_mut() {
            let _ = s.write_all(text.as_bytes());
        }
    });
    let mut so = child.stdout.take();
    let r = std::thread::spawn(move || {
        let mut b = Vec::new();
        if let Some(s) = so.as_mut() {
            let _ = s.read_to_end(&mut b);
        }
        b
    });
    let mut se = child.stderr.take();
    let re = std::thread::spawn(move || {
        let mut b = Vec::new();
        if let Some(s) = se.as_mut() {
            let _ = s.read_to_end(&mut b);
        }
    });
    let start = Instant::now();
    loop {
        if let Some(st) = child.try_wait()? {
            let _ = w.join();
            let _ = re.join();
            let out = r.join().unwrap_or_default();
            return Ok(Some((st.code().unwrap_or(-1), String::from_utf8_lossy(&out).into_owned())));
        }
        if start.elapsed() >= Duration::from_secs(secs) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A token for GitHub's REST API, read without any window or prompt: GH_TOKEN or GITHUB_TOKEN, else the sign-in git already keeps for https://github.com (the pinned account's when one is pinned), asked from git's credential helpers with every prompt switched off. '' when there is none. Never printed, stored, or handed back to git (no approve, no reject).
pub fn github_token() -> String {
    for k in ["GH_TOKEN", "GITHUB_TOKEN"] {
        if let Ok(v) = std::env::var(k) {
            if !v.trim().is_empty() {
                return v.trim().to_string();
            }
        }
    }
    // Comment (constraint): GIT_TERMINAL_PROMPT=0 alone does not stop a prompt: git tries an askpass program first (GIT_ASKPASS, core.askPass, SSH_ASKPASS; editors set GIT_ASKPASS), and an empty GIT_ASKPASS skips all three; GCM_INTERACTIVE=never keeps Git Credential Manager from opening its sign-in or account window
    let env = [("GIT_TERMINAL_PROMPT", "0"), ("GCM_INTERACTIVE", "never"), ("GIT_ASKPASS", ""), ("SSH_ASKPASS", "")];
    let Ok(Some((rc, out))) = run_with_input(&["git", "-c", "core.askPass=", "credential", "fill"], "protocol=https\nhost=github.com\n\n", 15, &env) else { return String::new() };
    if rc != 0 {
        return String::new();
    }
    for line in py_splitlines(&out) {
        if let Some(p) = line.strip_prefix("password=") {
            return p.trim().to_string();
        }
    }
    String::new()
}

/// The headers of one request to GitHub's REST API; the token goes only to api.github.com or a test stand-in on 127.0.0.1.
pub fn github_headers(base: &str, token: &str) -> Vec<(String, String)> {
    // Comment (invariant): the user's GitHub sign-in goes to api.github.com only (and to a test stand-in on 127.0.0.1), never to another address an environment variable names
    let token = if !token.is_empty() && !(base == GITHUB_API || base.starts_with("http://127.0.0.1:")) { "" } else { token };
    let mut h: Vec<(String, String)> = [("Accept", "application/vnd.github+json"), ("X-GitHub-Api-Version", "2022-11-28"), ("User-Agent", "llm-harness")].iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    if !token.is_empty() {
        h.push(("Authorization".into(), format!("Bearer {}", token)));
    }
    h
}

/// One GET from GitHub's REST API. -> (HTTP status, parsed JSON or None, the X-RateLimit-Remaining header or None); status 0 when GitHub could not be reached. A JSON null comes back as None, as json.loads gives Python.
pub fn github_get(path: &str, token: &str) -> (u16, Option<Value>, Option<String>) {
    let base = github_api_base();
    let url = format!("{}/{}", base, path.trim_start_matches('/'));
    let headers: String = github_headers(&base, token).iter().map(|(k, v)| format!("{k}: {v}\n")).collect();
    // Comment (decision): the port may use regex, serde and serde_json only, none of which speaks HTTPS, so the request goes through curl, which Windows 10 and later, macOS and Linux all ship; the headers go in on stdin (-H @-), so the token never shows in a process list
    let Ok(Some((rc, out))) = run_with_input(&["curl", "-sS", "-m", "20", "-H", "@-", "-D", "-", "--", &url], &headers, 25, &[]) else { return (0, None, None) };
    if rc != 0 {
        return (0, None, None);
    }
    parse_curl_reply(&out)
}

/// curl -D - output (header blocks, then the body) -> (HTTP status, parsed JSON or None, X-RateLimit-Remaining or None), as urllib gives github_get in Python.
fn parse_curl_reply(out: &str) -> (u16, Option<Value>, Option<String>) {
    // Comment (invariant): a proxy's CONNECT answer or a 100 Continue comes as its own header block before the real one, so the last block that starts with HTTP/ is GitHub's answer
    let mut rest = out;
    let mut head = "";
    while rest.starts_with("HTTP/") {
        let Some(i) = rest.find("\r\n\r\n").map(|i| (i, 4)).or_else(|| rest.find("\n\n").map(|i| (i, 2))) else {
            head = rest;
            rest = "";
            break;
        };
        head = &rest[..i.0];
        rest = &rest[i.0 + i.1..];
    }
    let code: u16 = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    if code == 0 {
        return (0, None, None);
    }
    let left = head.lines().skip(1).find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case("X-RateLimit-Remaining").then(|| v.trim().to_string())
    });
    if !(200..300).contains(&code) {
        return (code, None, left);
    }
    // Comment (workaround): Python's json.loads raised ValueError on a 2xx body that is no JSON, which github_get answered with status 0
    match serde_json::from_str::<Value>(rest) {
        Ok(v) => (code, Some(v).filter(|v| !v.is_null()), left),
        Err(_) => (0, None, None),
    }
}

/// How the CI wait asks GitHub: through gh (ci_gh_ask) or the REST API (ci_rest_asker).
pub trait CiAsk {
    fn ask(&self, path: &str) -> (Option<Value>, Option<String>);
    /// ask.signed(): whether the REST asker still signs its requests
    fn signed(&self) -> bool;
    /// ask is ci_gh_ask
    fn is_gh(&self) -> bool {
        false
    }
}

pub struct GhAsk;

impl CiAsk for GhAsk {
    fn ask(&self, path: &str) -> (Option<Value>, Option<String>) {
        ci_gh_ask(path)
    }
    fn signed(&self) -> bool {
        false
    }
    fn is_gh(&self) -> bool {
        true
    }
}

/// The CI wait's way to ask GitHub through the gh CLI. -> (JSON, None) or (None, why).
pub fn ci_gh_ask(path: &str) -> (Option<Value>, Option<String>) {
    let (rc, out, err) = run_gh(&["api", path]);
    if rc != 0 {
        let said = if err.is_empty() { &out } else { &err };
        return (None, Some(py_splitlines(said.trim()).last().map(|l| l.to_string()).unwrap_or_else(|| format!("gh exit code {}", rc))));
    }
    match serde_json::from_str::<Value>(&out) {
        Ok(v) => (Some(v).filter(|v| !v.is_null()), None),
        Err(_) => (None, Some("GitHub's answer was not the JSON expected".into())),
    }
}

/// ci_rest_asker's ask, which drops its token for the rest of the wait after a 401.
pub struct RestAsker {
    token: Mutex<String>,
}

/// The CI wait's way to ask GitHub's REST API directly, signed with token while GitHub accepts it; a 401 drops the token for the rest of the wait and asks again unsigned, leaving the stored sign-in as it is. -> ask(path) -> (JSON, None) or (None, why); ask.signed() says whether it still signs.
pub fn ci_rest_asker(token: String) -> RestAsker {
    RestAsker { token: Mutex::new(token) }
}

impl CiAsk for RestAsker {
    fn ask(&self, path: &str) -> (Option<Value>, Option<String>) {
        let tok = self.token.lock().unwrap().clone();
        let (mut code, mut data, mut left) = github_get(path, &tok);
        if code == 401 && !tok.is_empty() {
            *self.token.lock().unwrap() = String::new();
            (code, data, left) = github_get(path, "");
        }
        if code == 200 && data.is_some() {
            return (data, None);
        }
        let signed = self.signed();
        if (code == 403 || code == 429) && left.as_deref() == Some("0") {
            return (None, Some(format!("GitHub's limit for {} requests ran out", if signed { "signed" } else { "unsigned" })));
        }
        if code == 404 && !signed {
            return (None, Some("GitHub answered 404: the repository is probably private, and no GitHub sign-in could be read without a window (a push through Git Credential Manager keeps one; GH_TOKEN works too)".into()));
        }
        if code == 0 {
            return (None, Some("GitHub could not be reached".into()));
        }
        (None, Some(format!("GitHub answered HTTP {}", code)))
    }
    fn signed(&self) -> bool {
        !self.token.lock().unwrap().is_empty()
    }
}

/// CI_LAST: what the last ci_checks counted.
#[derive(Default, Clone, Copy)]
pub struct CiLast {
    pub runs: i64,
    pub older: i64,
    pub statuses: i64,
}

pub static CI_LAST: Mutex<CiLast> = Mutex::new(CiLast { runs: 0, older: 0, statuses: 0 });

pub type CiRow = (String, String, String, String);

/// The checks GitHub reports on one commit, newer than since: check runs (GitHub Actions jobs and the deploy services that post checks) and commit statuses (the services that post those), asked through ask. -> ([(key, name, state, url)], None), or (None, why) when GitHub could not be asked.
pub fn ci_checks(slug: &str, sha: &str, since: f64, ask: &dyn CiAsk) -> (Option<Vec<CiRow>>, Option<String>) {
    let (data, why) = ask.ask(&format!("repos/{}/commits/{}/check-runs?per_page=100", slug, sha));
    let Some(data) = data else { return (None, why) };
    let mut rows: Vec<CiRow> = Vec::new();
    *CI_LAST.lock().unwrap() = CiLast::default();
    let bad = || (None, Some("GitHub's answer was not the JSON expected".to_string()));
    // Comment: Python's AttributeError (a list or text where GitHub sends an object) is the same answer
    let Some(obj) = data.as_object() else { return bad() };
    let runs = match obj.get("check_runs") {
        Some(Value::Array(a)) => a.clone(),
        v if truthy_str(v).is_none() => Vec::new(),
        _ => return bad(),
    };
    for c in &runs {
        if !c.is_object() {
            return bad();
        }
        CI_LAST.lock().unwrap().runs += 1;
        let t = _iso_time(c.get("started_at").and_then(Value::as_str));
        if t != 0 && (t as f64) < since {
            CI_LAST.lock().unwrap().older += 1;
            continue;
        }
        let state = if c.get("status").and_then(Value::as_str) == Some("completed") { truthy_str(c.get("conclusion")).unwrap_or_else(|| "done".into()) } else { truthy_str(c.get("status")).unwrap_or_else(|| "queued".into()) };
        rows.push((format!("check:{}", pystr(c.get("id"))), truthy_str(c.get("name")).unwrap_or_else(|| "check".into()), state, truthy_str(c.get("html_url")).or_else(|| truthy_str(c.get("details_url"))).unwrap_or_default()));
    }
    let (sdata, _) = ask.ask(&format!("repos/{}/commits/{}/status", slug, sha));
    let sdata = sdata.filter(|s| truthy_str(Some(s)).is_some() && !matches!(s, Value::Array(a) if a.is_empty()) && !matches!(s, Value::Object(o) if o.is_empty()));
    let statuses = match &sdata {
        None => Vec::new(),
        Some(Value::Object(o)) => match o.get("statuses") {
            Some(Value::Array(a)) => a.clone(),
            v if truthy_str(v).is_none() => Vec::new(),
            _ => return bad(),
        },
        Some(_) => return bad(),
    };
    for s in &statuses {
        if !s.is_object() {
            return bad();
        }
        CI_LAST.lock().unwrap().statuses += 1;
        let when = truthy_str(s.get("updated_at")).or_else(|| truthy_str(s.get("created_at")));
        let t = _iso_time(when.as_deref());
        if t != 0 && (t as f64) < since {
            CI_LAST.lock().unwrap().older += 1;
            continue;
        }
        rows.push((format!("status:{}", pystr(s.get("context"))), truthy_str(s.get("context")).unwrap_or_else(|| "status".into()), truthy_str(s.get("state")).unwrap_or_else(|| "pending".into()), truthy_str(s.get("target_url")).unwrap_or_default()));
    }
    (Some(rows), None)
}

static PUSH_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bpush\b").unwrap());

/// The GitHub Actions workflow files of this checkout that name push among their triggers (a plain word search, so a rough guess). -> their file names.
pub fn ci_push_workflows() -> Vec<String> {
    let d = os_path_join(&[".github", "workflows"]);
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(&d) else { return out };
    let mut names: Vec<String> = rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    for n in names {
        if n.ends_with(".yml") || n.ends_with(".yaml") {
            match std::fs::read(os_path_join(&[&d, &n])) {
                Ok(b) => {
                    if PUSH_WORD.is_match(&String::from_utf8_lossy(&b)) {
                        out.push(n);
                    }
                }
                Err(_) => break,
            }
        }
    }
    out
}

/// Of the checkout's push workflows, the ones GitHub has switched on (a workflow can be disabled there by hand, or by GitHub after 60 days without activity), and the grace time to use: short (quiet) when GitHub lists no active workflow at all, since only an outside service such as a deploy could then post a check. Unchanged when GitHub cannot be asked.
pub fn ci_live_workflows(ask: &dyn CiAsk, slug: &str, flows: &[String], grace: f64, quiet: f64) -> (Vec<String>, f64) {
    let (data, _) = ask.ask(&format!("repos/{}/actions/workflows?per_page=100", slug));
    let Some(wfs) = data.as_ref().filter(|d| d.is_object()).and_then(|d| d.get("workflows")).and_then(Value::as_array) else { return (flows.to_vec(), grace) };
    let mut state: Vec<(String, String)> = Vec::new();
    for w in wfs.iter().filter(|w| w.is_object()) {
        let k = os_path_basename(&truthy_str(w.get("path")).unwrap_or_default());
        let v = truthy_str(w.get("state")).unwrap_or_default();
        match state.iter_mut().find(|(n, _)| *n == k) {
            Some(e) => e.1 = v,
            None => state.push((k, v)),
        }
    }
    let get = |f: &str| state.iter().find(|(n, _)| n == f).map(|(_, s)| s.clone());
    let off: Vec<String> = flows.iter().filter(|f| get(f).unwrap_or_else(|| "active".into()) != "active").cloned().collect();
    let mut grace = grace;
    if !off.is_empty() {
        let states: BTreeSet<String> = off.iter().filter_map(|f| get(f)).collect();
        print(&format!("  [CI] {} is switched off on GitHub ({}), so pushes do not run it; switch it on in the repository's Actions tab if it should", off.join(", "), states.into_iter().collect::<Vec<_>>().join(", ")));
    }
    if !state.iter().any(|(_, s)| s == "active") {
        // Comment (decision): the owner pressed a key to end every wait after a push whose only workflow is switched off (2026-12-09): with workflows there and all of them off, nothing is waited for; a repository with no workflow at all keeps the short grace, since an outside deploy may post a check
        grace = if !off.is_empty() { 0.0 } else { grace.min(quiet) };
    }
    (flows.iter().filter(|f| !off.contains(f)).cloned().collect(), grace)
}

/// The CI wait's last line when no check showed: what GitHub answered, and with push workflows in the checkout, why they may not have run.
pub fn ci_none_text(sha: &str, waited: f64, flows: &[String], page: &str) -> String {
    let last = *CI_LAST.lock().unwrap();
    let told = format!("GitHub answered {} check run(s) and {} status(es) on this commit, {} of them older than the push", last.runs, last.statuses, last.older);
    let sha7: String = sha.chars().take(7).collect();
    if !flows.is_empty() {
        return format!("  [CI NONE] GitHub reports no check on {} after {}s, though {} here should run on this push ({}): Actions may be off for the repository or the account, the workflow's branch or path filters may skip this push, or GitHub is slow to start it; see {}", sha7, waited as i64, flows[..flows.len().min(3)].join(", "), told, page);
    }
    format!("  [CI] no check started on {} within {}s: nothing to wait for (this push starts no CI or deployment that reports to GitHub){}", sha7, waited as i64, if last.runs != 0 || last.statuses != 0 { format!(" ({})", told) } else { String::new() })
}

/// The CI wait's first look, which also picks how it asks for the rest of the wait: gh when it answers, else GitHub's REST API signed with the sign-in git keeps (read once, never with a window), else unsigned. -> (ask, rows, why), rows None when GitHub could not be asked.
pub fn ci_first_ask(slug: &str, sha: &str, since: f64, unsigned: f64) -> (Box<dyn CiAsk>, Option<Vec<CiRow>>, Option<String>) {
    let (rows, why) = ci_checks(slug, sha, since, &GhAsk);
    if rows.is_some() {
        return (Box::new(GhAsk), rows, None);
    }
    let why = why.unwrap_or_else(|| "None".into());
    let missing = why == "gh is not available";
    // Comment (decision): the owner's machine has no gh, and every wait ended at once with 'gh is not available' (2026-12-09), while git already keeps a GitHub sign-in for the push; that sign-in is read through git's credential helpers with every prompt off, so the wait never opens a window
    let ask = ci_rest_asker(github_token());
    let (rows, rest_why) = ci_checks(slug, sha, since, &ask);
    if rows.is_none() {
        let rest = rest_why.unwrap_or_else(|| "None".into());
        return (Box::new(ask), None, Some(if missing { rest } else { format!("gh: {}; GitHub's API: {}", why, rest) }));
    }
    print(&format!("  [CI] {}, so GitHub's API is asked directly, {}", if missing { "gh is not installed".to_string() } else { format!("gh could not ask GitHub ({})", why) }, if ask.signed() { "signed in with the GitHub sign-in git keeps for this project".to_string() } else { format!("unsigned (no GitHub sign-in could be read without a window), so once every {}s", unsigned as i64) }));
    (Box::new(ask), rows, None)
}

#[cfg(windows)]
unsafe extern "C" {
    fn _kbhit() -> i32;
    fn _getwch() -> u16;
}

/// Sleeps up to seconds. -> True when the user pressed a key (Enter where keys are line-buffered).
pub fn _ci_key_wait(seconds: f64) -> bool {
    let end = now() + seconds;
    // Comment (constraint): a pasted script arrives on stdin, so the keyboard is read from the terminal itself, as ask_key does
    #[cfg(unix)]
    let mut tty = {
        use std::os::unix::fs::OpenOptionsExt;
        #[cfg(target_os = "linux")]
        const O_NONBLOCK: i32 = 0o4000;
        #[cfg(not(target_os = "linux"))]
        const O_NONBLOCK: i32 = 0x0004;
        std::fs::OpenOptions::new().read(true).custom_flags(O_NONBLOCK).open("/dev/tty").ok()
    };
    while now() < end {
        #[cfg(windows)]
        {
            // SAFETY: C runtime console calls with no arguments
            if unsafe { _kbhit() } != 0 {
                unsafe { _getwch() };
                return true;
            }
        }
        #[cfg(unix)]
        if let Some(f) = tty.as_mut() {
            let mut buf = [0u8; 1024];
            if f.read(&mut buf).is_ok() {
                return true;
            }
        }
        std::thread::sleep(Duration::from_secs_f64(0.2f64.min((end - now()).max(0.0))));
    }
    false
}

static SLUG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"github\.com[:/]+([^/\s]+)/([^/\s]+?)(?:\.git)?/?$").unwrap());

/// After a push to GitHub: wait at the user's terminal until the CI/CD checks the push started (deployment included) are done, then say how they ended; a key stops the wait, never the checks. In a chat's run, or with no terminal, it only names where to follow them. LLM_HARNESS_PUSH_WAIT=0 turns it off and =1 waits even with no terminal (tests); LLM_HARNESS_CI_POLL, _POLL_UNSIGNED, _GRACE (_GRACE_WORKFLOWS when the checkout has workflows that run on pushes), _SETTLE and _MAX set the timing in seconds. GitHub is asked through gh, or, when gh is missing or fails, through its REST API with the sign-in git keeps (ci_first_ask).
pub fn ci_wait(remote: &str, sha: &str) {
    // Comment (decision): the owner wants a push to end only when the CI/CD flow it starts, deployment included, has finished, unless they stop the wait from the keyboard (2026-12-09); git push returns as soon as the remote has the commits, and GitHub starts the checks afterwards on its own
    let mode = std::env::var("LLM_HARNESS_PUSH_WAIT").unwrap_or_default();
    if mode == "0" || sha.is_empty() {
        return;
    }
    let url = run_git(&["remote", "get-url", remote]).1.trim().to_string();
    let Some(m) = SLUG_RE.captures(&url) else { return };
    let slug = format!("{}/{}", &m[1], &m[2]);
    let page = format!("https://github.com/{}/commit/{}/checks", slug, sha);
    let sha7: String = sha.chars().take(7).collect();
    // Comment (constraint): a chat's run is a host tool call that no one can stop from a keyboard; the test is ask_key's, on file descriptor 1, since sys.stdout is an OutputTee that records the run and a pasted script has stdin piped
    if mode != "1" && (env_set("LLM_HARNESS_NO_PROMPT").is_some() || agent_mode() || !std::io::stdout().is_terminal()) {
        print(&format!("  [CI] GitHub's checks for this push (CI and deployment) show at {}; not waited for here, since no one is at a terminal to stop the wait", page));
        return;
    }
    let num = |name: &str, dflt: f64| -> f64 {
        match env_set(&format!("LLM_HARNESS_CI_{}", name)) {
            Some(v) => v.trim().parse().unwrap_or_else(|_| panic!("ValueError: could not convert string to float: '{}'", v)),
            None => dflt,
        }
    };
    // Comment (constraint): GitHub allows 60 unsigned requests an hour and each look makes two, so an unsigned wait looks once a minute (LLM_HARNESS_CI_POLL_UNSIGNED)
    let (poll, mut grace, settle, cap, unsigned) = (num("POLL", 10.0), num("GRACE", 60.0), num("SETTLE", 20.0), num("MAX", 3600.0), num("POLL_UNSIGNED", 60.0));
    let start = now();
    // Comment (decision): runs are compared with this machine's clock, so a clock a minute ahead of GitHub's hid every run of the push; ten minutes still drops the runs of an earlier push of the same commit
    let since = start - 600.0;
    // Comment (decision): a push to main that runs tests.yml ended with 'this push starts no CI' after 60s (2026-12-09); when the checkout has workflows that run on pushes, the wait gives GitHub longer and says what it answered instead of claiming there is no CI
    let mut flows = ci_push_workflows();
    let mut long_grace = if !flows.is_empty() { grace.max(num("GRACE_WORKFLOWS", 300.0)) } else { grace };
    let mut told = false;
    print(&format!("  [CI] waiting for the checks GitHub runs on {} ({}), deployment included; press any key or Ctrl+C to stop waiting (they go on either way): {}", sha7, slug, page));
    let mut seen: Vec<(String, (String, String, String))> = Vec::new();
    let mut last = start;
    let (ask, mut rows, mut why) = ci_first_ask(&slug, sha, since, unsigned);
    if rows.as_ref().map_or(false, |r| r.is_empty()) {
        // Comment (decision): tests.yml was disabled on GitHub, yet the wait gave it five minutes because the file is in the checkout (owner, 2026-12-09); GitHub's own list of workflows says which are switched on
        let (f, g) = ci_live_workflows(ask.as_ref(), &slug, &flows, grace, num("GRACE_NO_ACTIONS", 15.0));
        flows = f;
        grace = g;
        if grace <= 0.0 {
            print("  [CI] nothing to wait for: every workflow here that runs on pushes is switched off on GitHub");
            return;
        }
        long_grace = if !flows.is_empty() { grace.max(num("GRACE_WORKFLOWS", 300.0)) } else { grace };
    }
    loop {
        let Some(cur) = rows.take() else {
            print(&format!("  [CI] could not ask GitHub ({}); follow the checks at {}", why.clone().unwrap_or_else(|| "None".into()), page));
            return;
        };
        for (key, name, state, url) in cur {
            let prev = seen.iter().position(|(k, _)| *k == key);
            if prev.map(|i| &seen[i].1 .0) != Some(&state) {
                let line = format!("  [CI] {} {}: {}{}", strftime("%H:%M:%S", &localtime(now())), name, state, if CI_PENDING.contains(&state.as_str()) { String::new() } else { format!("  {}", url) });
                match prev {
                    Some(i) => seen[i].1 = (state, name, url),
                    None => seen.push((key, (state, name, url))),
                }
                last = now();
                print(&line);
            }
        }
        let t = now();
        if seen.is_empty() && t - start >= long_grace {
            print(&ci_none_text(sha, t - start, &flows, &page));
            return;
        }
        if seen.is_empty() && t - start >= grace && !told {
            told = true;
            print(&format!("  [CI] no check on {} yet, though {} here runs on pushes; waiting up to {}s in all for GitHub to start it", sha7, flows[..flows.len().min(3)].join(", "), long_grace as i64));
        }
        // Comment (order): one workflow can start another when it ends (a deploy after a build), so all-done counts only after a quiet spell
        if !seen.is_empty() && seen.iter().all(|(_, (s, _, _))| !CI_PENDING.contains(&s.as_str())) && t - last >= settle {
            let bad: Vec<String> = seen.iter().filter(|(_, (s, _, _))| CI_BAD.contains(&s.as_str())).map(|(_, (s, n, u))| format!("{}: {} {}", n, s, u)).collect();
            if !bad.is_empty() {
                print(&format!("  [CI FAILED] {}; the push itself went through", bad.join("; ")));
            } else {
                print(&format!("  [CI PASSED] {} check(s) on {} finished, none failed", seen.len(), sha7));
            }
            return;
        }
        if t - start >= cap {
            print(&format!("  [CI] still running after {} min; stopped waiting: {}", (cap / 60.0).floor() as i64, page));
            return;
        }
        // Comment (workaround): Python also stops here on Ctrl+C (KeyboardInterrupt); with no signal crate allowed, Ctrl+C ends the whole run instead
        if _ci_key_wait(if ask.is_gh() || ask.signed() { poll } else { poll.max(unsigned) }) {
            print(&format!("  [CI WAIT STOPPED] by you; the checks go on: {}", page));
            return;
        }
        let (r, w) = ci_checks(&slug, sha, since, ask.as_ref());
        rows = r;
        why = w;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Fake(Value);
    impl CiAsk for Fake {
        fn ask(&self, path: &str) -> (Option<Value>, Option<String>) {
            let k = if path.contains("check-runs") { "runs" } else if path.contains("workflows") { "wf" } else { "status" };
            (Some(self.0[k].clone()).filter(|v| !v.is_null()), None)
        }
        fn signed(&self) -> bool {
            false
        }
    }

    #[test]
    fn ci_answers_match_python() {
        let d = json!({
            "since": _iso_time(Some("2026-12-09T09:30:00Z")),
            "runs": {"check_runs": [
                {"id": 1, "name": "build", "status": "completed", "conclusion": "success", "started_at": "2026-12-09T10:00:00Z", "html_url": "u1"},
                {"id": 2, "status": "in_progress", "started_at": "2026-12-09T09:00:00Z", "details_url": "u2"},
                {"id": "x", "name": "", "status": "completed", "conclusion": null, "started_at": null},
                {"id": 4, "name": "deploy", "status": null, "details_url": "u4"}]},
            "status": {"statuses": [
                {"context": "ci/x", "state": "success", "target_url": "t1", "updated_at": "2026-12-09T10:00:00Z"},
                {"context": null, "created_at": "2026-12-09T08:00:00Z"},
                {"context": "late"}]},
            "wf": {"workflows": [{"path": ".github/workflows/a.yml", "state": "active"}, {"path": ".github/workflows/b.yml", "state": "disabled_manually"}, "junk"]}
        });
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let code = format!("import sys, json, io, contextlib; sys.path.insert(0, {:?}); import harness as h\nd = json.load(sys.stdin)\nask = lambda p: (d['runs'], None) if 'check-runs' in p else ((d['wf'], None) if 'workflows' in p else (d['status'], None))\nrows, why = h.ci_checks('o/r', 'abcdef123', d['since'], ask)\nlast = dict(h.CI_LAST)\nnone = [h.ci_none_text('abcdef123', 61.7, [], 'P'), h.ci_none_text('abcdef123', 300.2, ['a.yml', 'b.yml', 'c.yml', 'd.yml'], 'P')]\nbuf = io.StringIO()\nwith contextlib.redirect_stdout(buf):\n    lw = h.ci_live_workflows(ask, 'o/r', ['a.yml', 'b.yml', 'c.yml'], 60.0, 15.0)\nbad = h.ci_checks('o/r', 's', 0, lambda p: ([1], None))\nprint(json.dumps([rows, why, last, none, lw, bad]))", root);
        let Ok(mut child) = Command::new("python3").arg("-c").arg(&code).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else { return };
        child.stdin.take().unwrap().write_all(d.to_string().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let fake = Fake(d.clone());
        let (rows, why) = ci_checks("o/r", "abcdef123", d["since"].as_f64().unwrap(), &fake);
        let l = *CI_LAST.lock().unwrap();
        let none = [ci_none_text("abcdef123", 61.7, &[], "P"), ci_none_text("abcdef123", 300.2, &["a.yml".into(), "b.yml".into(), "c.yml".into(), "d.yml".into()], "P")];
        let lw = ci_live_workflows(&fake, "o/r", &["a.yml".into(), "b.yml".into(), "c.yml".into()], 60.0, 15.0);
        let bad = ci_checks("o/r", "s", 0.0, &Fake(json!({"runs": [1]})));
        let got = json!([rows, why, {"runs": l.runs, "older": l.older, "statuses": l.statuses}, none, [lw.0, lw.1], [bad.0, bad.1]]);
        assert_eq!(got, want);
        assert_eq!(github_headers("https://evil.example", "tok").len(), 3);
        assert_eq!(github_headers(GITHUB_API, "tok").last().unwrap().1, "Bearer tok");
    }
}
