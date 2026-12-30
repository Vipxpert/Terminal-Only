// /llm_harness/rust/crates/harness-core/src/engine/r2/swarm.rs
// harness.py 9439-9706: the swarm roster path, stopping a worker, the gate and worktree for a new worker, lean host flags, and opening tabs and watchers on Windows.

use super::deskalert::no_real_tabs;
use super::deskproxy::wt_hidden_pids;
use super::pyutil::*;
use super::state::*;
use super::stubs::*;
use crate::engine::common::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::LazyLock;

#[cfg(unix)]
extern "C" {
    fn killpg(pgrp: i32, sig: i32) -> i32;
    fn kill(pid: i32, sig: i32) -> i32;
}

/// The swarm roster, in the repository's shared git folder, so the leader's checkout and every worker's worktree read the same one.
pub fn swarm_path() -> String {
    join(&[&g(&SHARED_DIR), "swarm.json"])
}

/// Stop a worker's run with the processes it started: taskkill /T on Windows, its process group elsewhere.
pub fn pid_stop(pid: i64) {
    // Comment (constraint): a host CLI starts its own children (a shell per tool call), so stopping only the top process would leave them running; on Windows taskkill /T takes the tree, elsewhere the worker was started in its own session, so its process group is the tree
    if cfg!(windows) {
        let mut c = Command::new("taskkill");
        c.args(["/T", "/F", "/PID", &pid.to_string()]).stdin(Stdio::null()).stderr(Stdio::null());
        let _ = run_timeout(&mut c, 60.0);
        return;
    }
    #[cfg(unix)]
    unsafe {
        if killpg(pid as i32, 15) != 0 {
            let _ = kill(pid as i32, 15);
        }
    }
}

/// Why this chat may not open worker `name` now, or None: depth 1, the user's trust, a host that passed conformance, the leader role, the user's approval of that worker, and no uncommitted work in the files it takes.
pub fn swarm_gate(reg: &Value, me: &str, name: &str, host: &str, paths: &[String]) -> Option<String> {
    if std::env::var("LLM_HARNESS_SWARM_WORKER").map(|v| !v.is_empty()).unwrap_or(false) {
        return Some("a swarm worker cannot open workers (the swarm is one level deep): when the work needs another pair of hands, tell your leader with @MESSAGE".into());
    }
    if g(&MODE) != "git" {
        return Some("workers need git, since each gets its own worktree and branch".into());
    }
    if !truthy(&trust_for(me)) {
        return Some(format!("only a chat the user trusted at the terminal (--trust) opens workers, since a worker works under that trust: send '@DESK --trust {me}' (the user answers y in the desk tab), then send this @SPLIT again"));
    }
    if !CONFORMANCE_HOSTS.contains_key(host) {
        return Some(format!("no host named {} (hosts: {})", host, CONFORMANCE_HOSTS.keys().cloned().collect::<Vec<_>>().join(", ")));
    }
    let conf = load_json(Path::new(&join(&[&home_dir(), "conformance.json"])), json!({}));
    let verdict = vget(vget(&conf, host), "verdict");
    if verdict.as_str() != Some("PASS") {
        return Some(format!("{} has not passed the conformance check on this machine (verdict: {}): send the user '@DESK --swarm-hosts {}', which installs it if needed, opens its sign-in and runs that check", host, if truthy(verdict) { py_str(verdict) } else { "never run".to_string() }, host));
    }
    // Comment (decision): owner 2026-12-12: only a session with the leader role opens swarm workers
    if !session_roles(vget(reg, me), Some(reg), Some(me)).iter().any(|r| r == "leader") {
        return Some(format!("only a session with the leader role opens workers, and that role is the user's to give: send '@DESK --session-role {me} leader' (the user answers y in the desk tab)"));
    }
    // Comment (decision): owner 2026-12-22: a team has no size limit, but every worker in it is one the owner approved; counting members (2026-12-19) let an unseen worker take a free place, and set no limit at all without an approved team
    let Some(member) = super::team::approved_member(me, name) else {
        return Some(format!("the user has not approved a worker named {name}: send '@TEAM propose <id> | <request>' with a line for it and @END_TEAM (to grow an approved team, its id and only the added members; the approved ones stay), then open it once the user approved"));
    };
    let extra = super::team::unapproved_files(&member, paths);
    if !extra.is_empty() {
        return Some(format!("the user approved {name} without {}: propose the team's id again with {name}'s changed line, then open it once the user approved", extra.join(", ")));
    }
    // Comment (invariant): the worker's worktree starts from the last commit, so uncommitted changes in the files it takes would stay behind in the leader's checkout, unseen by the worker
    // Comment (decision): git status, not the harness's own edit record, since a change made by any means (a tool, the user's editor) stays behind just the same
    let dirty: Vec<String> = if paths.is_empty() {
        vec![]
    } else {
        let mut a: Vec<&str> = vec!["status", "--porcelain", "--"];
        a.extend(paths.iter().map(|s| s.as_str()));
        splitlines(&run_git(&a).1).into_iter().filter(|l| !l.trim().is_empty()).map(|l| l.chars().skip(3).collect::<String>().trim().trim_matches('"').to_string()).collect()
    };
    if !dirty.is_empty() {
        return Some(format!("uncommitted changes in files the worker would take ({}): the worker starts from the last commit, so commit them first", dirty.iter().take(6).map(|d| format!("/{d}")).collect::<Vec<_>>().join(", ")));
    }
    None
}

/// A new worktree for a worker in <project>.swarm/<name>, on branch swarm/<leader>/<name> from this checkout's HEAD. -> its record, or why not (Err).
pub fn swarm_worktree(me: &str, name: &str) -> Result<Value, String> {
    // Comment (decision): the harness makes the branch and worktree itself, though a trusted chat's own @GIT_BRANCH and @GIT_WORKTREE are refused: the user's one trust grant covers the workers the leader opens (decision 2 of docs/plan.md), and the names are fixed here, never the chat's
    let root = abspath(".");
    let path = join(&[&dirname(&root), &format!("{}.swarm", basename(&root)), name]);
    let branch = format!("swarm/{me}/{name}");
    if Path::new(&path).exists() {
        return Err(format!("the folder {path} already exists (an earlier worker's worktree): pick another name"));
    }
    if run_git(&["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).0 == 0 {
        return Err(format!("the branch {branch} already exists: pick another name"));
    }
    let (rc, out, _) = run_git(&["worktree", "add", "-q", "-b", &branch, &path, "HEAD"]);
    if rc != 0 || !isdir(&path) {
        return Err(format!("git worktree add failed: {}", if out.trim().is_empty() { rc.to_string() } else { out.trim().to_string() }));
    }
    let mut c = Command::new("git");
    c.args(["-C", &path, "rev-parse", "--absolute-git-dir"]).stdin(Stdio::null()).stderr(Stdio::null());
    let gd = run_timeout(&mut c, 20.0).map(|(_, b)| String::from_utf8_lossy(&b).trim().to_string()).unwrap_or_default();
    Ok(json!({"path": path, "branch": branch, "git_dir": gd}))
}

pub fn swarm_worktree_remove(wt: &Value) {
    run_git(&["worktree", "remove", "--force", &vstr(vget(wt, "path"))]);
    run_git(&["branch", "-D", &vstr(vget(wt, "branch"))]);
}

// Comment (decision): from Claude Code's docs as relayed by the user (ChatGPT, 2026-12-09): a worker uses only its shell tool, so it starts with no MCP server (strict, empty config) and no claude.ai connector or bundled or synced skill; the settings travel as files, not JSON on the command line, since an npm .cmd shim would mangle the quotes
pub static SWARM_LEAN: LazyLock<Value> = LazyLock::new(|| json!({"claude-code": {"mcp": {"mcpServers": {}}, "settings": {"disableClaudeAiConnectors": true, "disableBundledSkills": true, "syncClaudeAiSkills": false, "syncClaudeAiPlugins": false}}}));

/// '<host>[:<model>]' as a leader writes it -> (the host in lower case, the model as written).
pub fn swarm_host_model(spec: &str) -> (String, Option<String>) {
    match spec.split_once(':') {
        Some((h, m)) => (h.to_lowercase(), Some(m.to_string())),
        None => (spec.to_lowercase(), None),
    }
}

/// Where a host's command line takes a model and how: (position, flags).
fn swarm_model_flags(host: &str, model: &str) -> Option<(usize, Vec<String>)> {
    // Comment (constraint): the flags are from the hosts' own command-line docs, not yet run here with a worker; Codex takes it as a -c setting before exec, which covers exec resume as its other settings do. How agy takes a model is not known here, so antigravity has no row and a model is refused for it
    match host {
        "claude-code" => Some((1, vec!["--model".into(), model.into()])),
        "codex" => Some((1, vec!["-c".into(), format!("model={model}")])),
        "opencode" => Some((2, vec!["--model".into(), model.into()])),
        _ => None,
    }
}

/// Why this host cannot run a worker on this model, or None.
pub fn swarm_model_problem(host: &str, model: &str) -> Option<String> {
    // Comment (invariant): the model goes on a command line that a .cmd shim may pass through cmd.exe, so only characters neither treats specially, and never a leading dash
    let ok = model.chars().next().map_or(false, |c| c.is_ascii_alphanumeric()) && model.chars().all(|c| c.is_ascii_alphanumeric() || "._:/@+-[]".contains(c));
    if !ok {
        return Some(format!("'{model}' is not a model name (letters, digits and . _ : / @ + - [ ])"));
    }
    if swarm_model_flags(host, model).is_none() {
        return Some(format!("the harness does not know how {host} takes a model; leave ':{model}' out and it runs on its own default"));
    }
    if host == "opencode" && !model.contains('/') {
        return Some(format!("opencode names a model as <provider>/<model>, not '{model}'"));
    }
    None
}

/// A host's command with the worker's model in it; a replaced command (own is false) gets it only where it says {model}.
pub fn swarm_with_model(template: Vec<String>, host: &str, model: Option<&str>, own: bool) -> Vec<String> {
    let mut cmd = template;
    if !own {
        return cmd.into_iter().map(|a| if a == "{model}" { model.unwrap_or("default").to_string() } else { a }).collect();
    }
    if let Some((at, flags)) = model.and_then(|m| swarm_model_flags(host, m)) {
        let at = at.min(cmd.len());
        cmd.splice(at..at, flags);
    }
    cmd
}

/// A worker's host command with the flags that keep unusable tools and skill lists out of its context, before the prompt. -> the new list.
pub fn swarm_lean(template: &[String], host: &str) -> Vec<String> {
    if host == "codex" {
        // Comment (decision): Codex's -c overrides belong to its top-level command, so they go right after the program, where they cover exec and exec resume alike (ChatGPT's reading of the Codex docs, 2026-12-09, not yet run here); a worktree is a project Codex has not trusted, so its project config would not count
        let mut extra = vec![];
        for kv in CODEX_LEAN.iter().map(|s| s.to_string()).chain(codex_mcp_ids().into_iter().map(|s| format!("mcp_servers.{s}.enabled=false"))) {
            extra.push("-c".to_string());
            extra.push(kv.to_string());
        }
        let k = template.len().min(1);
        return template[..k].iter().cloned().chain(extra).chain(template[k..].iter().cloned()).collect();
    }
    let Some(spec) = SWARM_LEAN.get(host) else { return template.to_vec() };
    // Comment (invariant): SHARED_DIR is relative to the leader's checkout, and the worker starts in its worktree, so the paths it gets are absolute
    let d = abspath(&join(&[&g(&SHARED_DIR), "swarm"]));
    makedirs(&d);
    let (mcp, st) = (join(&[&d, "lean-mcp.json"]), join(&[&d, "lean-settings.json"]));
    let _ = save_json(Path::new(&mcp), &spec["mcp"]);
    let _ = save_json(Path::new(&st), &spec["settings"]);
    let i = template.iter().position(|x| x == "{prompt}").unwrap_or(template.len());
    let flags = ["--strict-mcp-config".to_string(), "--mcp-config".to_string(), mcp, "--settings".to_string(), st];
    template[..i].iter().cloned().chain(flags).chain(template[i..].iter().cloned()).collect()
}

fn base_env(env: Option<&HashMap<String, String>>) -> HashMap<String, String> {
    env.cloned().unwrap_or_else(|| std::env::vars().collect())
}

#[cfg(test)]
pub static TEST_WT_LAUNCH: std::sync::Mutex<Option<Vec<Vec<String>>>> = std::sync::Mutex::new(None);

/// Start a program through explorer.exe's desktop shell window, so it runs in the user's interactive session outside the calling process's tree and job. -> True when the shell took it.
pub fn desktop_shell_launch(exe: &str, args: &[String], cwd: &str, show: i64, env: Option<&HashMap<String, String>>) -> bool {
    #[cfg(test)]
    if let Some(seen) = TEST_WT_LAUNCH.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        seen.push(args.to_vec());
        return true;
    }
    // Comment (decision): Antigravity's Windows job object forbids CREATE_BREAKAWAY_FROM_JOB and kills direct children on command exit, and wt launched inside that job exited 0 without starting the tab (2026-12-11); delegating ShellExecute to explorer.exe's desktop shell window (SWC_DESKTOP=8) spawns the tab in the user's interactive session completely outside any parent job object
    if !cfg!(windows) || std::env::var("LLM_HARNESS_HOME").map(|v| !v.is_empty()).unwrap_or(false) {
        return false;
    }
    let ps = "$h = 0; $d = (New-Object -ComObject Shell.Application).Windows().FindWindowSW(0, 0, 8, [ref]$h, 1); if ($d) { $d.Document.Application.ShellExecute($env:_DESK_EXE, $env:_DESK_ARGS, $env:_DESK_CWD, 'open', [int]$env:_DESK_SHOW) } else { exit 1 }";
    let mut c = Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-Command", ps]).env_clear().envs(base_env(env));
    c.env("_DESK_EXE", exe).env("_DESK_ARGS", list2cmdline(args)).env("_DESK_CWD", cwd).env("_DESK_SHOW", show.to_string());
    c.stdin(Stdio::null()).stderr(Stdio::null());
    run_timeout(&mut c, 15.0).map(|(st, _)| st.success()).unwrap_or(false)
}

/// Where a running watcher records its process id (the combined one under _all).
pub fn _watch_pid_path(name: Option<&str>) -> String {
    join(&[&g(&SHARED_DIR), "swarm", &format!("{}.watch.json", name.filter(|n| !n.is_empty()).unwrap_or("_all"))])
}

/// What win_launch_tab started: a Windows Terminal tab, an explorer launch, or a process id.
#[derive(Debug, Clone, PartialEq)]
pub enum Launch {
    Wt,
    Explorer,
    Pid(u32),
}

pub type WaitFn<'a> = &'a dyn Fn(f64, Option<&mut Child>) -> Option<u32>;

fn popen(args: &[String], flags: u32, env: &HashMap<String, String>, quiet: bool) -> std::io::Result<Child> {
    let make = |f: u32| {
        let mut c = Command::new(&args[0]);
        c.args(&args[1..]).env_clear().envs(env);
        if quiet {
            c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(f);
        }
        let _ = f;
        c
    };
    // Comment (decision): an Antigravity auto-shell chat's fallback desk tab vanished silently after each run with no SetConsoleCtrlHandler event (2026-12-11): the host's job object killed child processes left after the command ended; breaking away from the job keeps the tab alive when allowed
    if cfg!(windows) {
        if let Ok(ch) = make(flags | 0x01000000).spawn() {
            return Ok(ch);
        }
    }
    make(flags).spawn()
}

/// Shared Windows tab launcher for desk tabs and swarm watchers. -> Wt, Explorer, a pid, or None.
// Comment (workaround): Python passes desk_show_window()'s STARTUPINFO (SW_SHOWNORMAL) to Popen; std's Command cannot set it, so the window state is left to the new console's default
#[allow(clippy::too_many_arguments)]
pub fn win_launch_tab(group: &str, title: &str, cmd: &[String], ws: &str, env: Option<HashMap<String, String>>, allow_wt: bool, wait_fn: Option<WaitFn>, log_fn: Option<&dyn Fn(&str)>, split: bool) -> Option<Launch> {
    let envm = base_env(env.as_ref());
    let mut group = group.to_string();
    #[cfg(test)]
    let test_wt = TEST_WT_LAUNCH.lock().unwrap_or_else(|e| e.into_inner()).is_some();
    #[cfg(not(test))]
    let test_wt = false;
    let wt = if !allow_wt { None } else if test_wt { Some("wt.exe".to_string()) } else { which("wt") };
    if let Some(wt) = wt {
        let hidden = if test_wt { vec![] } else { wt_hidden_pids(None) };
        if !hidden.is_empty() {
            // Comment (decision): "new" opened a fresh window for every desk tab while the windowless process stayed (the owner saw windows pop up, 2026-12-11); a second name keeps the project's tabs together in one visible window
            group += "-shown";
            println!("  [DESK] Windows Terminal process {} runs with no visible window, and a tab opened there cannot be seen, so this desk tab opens in a window of its own; end that process (Task Manager, Details, WindowsTerminal.exe) once its tabs are not needed: until then a double-clicked run.cmd may open there unseen too", hidden.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(", "));
        }
        // Comment (constraint): split-pane takes --title and --suppressApplicationTitle like new-tab, and splits the focused pane of the window's focused tab; no argument names another tab or pane (ChatGPT, 2026-12-14, from Microsoft's wt reference)
        let mut wt_args: Vec<String> = vec!["-w".into(), group.clone(), if split { "split-pane" } else { "new-tab" }.into(), "--title".into(), title.into(), "--suppressApplicationTitle".into()];
        wt_args.extend(cmd.iter().cloned());
        if desktop_shell_launch(&wt, &wt_args, ws, 1, Some(&envm)) {
            match wait_fn {
                None => {
                    // Comment (order): a second 'wt -w <name>' right after the first can open a second window before the first one has taken the name
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                    return Some(Launch::Wt);
                }
                Some(f) => {
                    if f(8.0, None).is_some() {
                        return Some(Launch::Wt);
                    }
                    if let Some(l) = log_fn {
                        l("wt via explorer did not start the tab within 8s; trying direct launch");
                    }
                }
            }
        }
        // Comment (decision): Windows Terminal processes with no window kept appearing on the owner's machine (2026-12-10, 2026-12-11), each started by a tab open from a chat's run, which may itself run hidden; wt is told plainly to show its window
        let mut full = vec![wt.clone()];
        full.extend(wt_args);
        match popen(&full, 0x00000200, &envm, true) {
            Ok(mut p) => match wait_fn {
                None => {
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                    drop(p.stderr.take());
                    return Some(Launch::Wt);
                }
                Some(f) => {
                    if f(8.0, Some(&mut p)).is_some() {
                        drop(p.stderr.take());
                        return Some(Launch::Wt);
                    }
                    let rc = p.try_wait().ok().flatten();
                    let mut err = String::new();
                    if rc.is_some() {
                        if let Some(mut s) = p.stderr.take() {
                            let mut b = vec![];
                            let _ = s.read_to_end(&mut b);
                            err = cprefix(&String::from_utf8_lossy(&b).trim().replace("\r\n", " ").replace('\n', " "), 200).to_string();
                        }
                    }
                    drop(p.stderr.take());
                    if let Some(l) = log_fn {
                        let code = rc.and_then(|s| s.code()).map(|c| c.to_string()).unwrap_or_else(|| "None".into());
                        l(&format!("wt did not start the tab (exit {}{}); opening a console window", code, if err.is_empty() { String::new() } else { format!(": {err}") }));
                    }
                }
            },
            Err(e) => {
                if let Some(l) = log_fn {
                    l(&format!("wt could not start ({e}); opening a console window"));
                }
            }
        }
    }
    if desktop_shell_launch(&cmd[0], &cmd[1..], ws, 1, Some(&envm)) {
        match wait_fn {
            None => return Some(Launch::Explorer),
            Some(f) => {
                if let Some(pid) = f(8.0, None) {
                    return Some(Launch::Pid(pid));
                }
            }
        }
    }
    // Comment (constraint): CREATE_NEW_CONSOLE gives it a visible window; CREATE_NEW_PROCESS_GROUP keeps it alive after the caller's harness run ends
    popen(cmd, 0x00000010 | 0x00000200, &envm, false).ok().map(|c| Launch::Pid(c.id()))
}

pub const SWARM_WATCH_GRACE_S: f64 = 30.0;

/// A watcher started for a worker not on the roster yet keeps looking for SWARM_WATCH_GRACE_S seconds.
pub fn swarm_watch_waits(hist: &str, once: bool, t0: f64, now_t: Option<f64>) -> bool {
    // Comment (order): @SPLIT opens the watcher before save_json(swarm_path()), so the window said "No worker named ..." and stayed useless (seen twice, 2026-12-13)
    !once && !isfile(hist) && now_t.unwrap_or_else(now) - t0 < SWARM_WATCH_GRACE_S
}

/// Starts a watcher (swarm_watch_cli) as a Windows Terminal tab or a console window of its own. -> what started, else None.
pub fn _watch_spawn(name: Option<&str>, ws: &str) -> Option<Launch> {
    if no_real_tabs() {
        return None;
    }
    let name = name.filter(|n| !n.is_empty());
    // Comment (workaround): Python runs [sys.executable, harness.py, ...]; the Rust harness is its own executable
    let mut cmd = [engine_cmd(), vec!["--workspace".to_string(), ws.to_string(), "--swarm-watch".to_string()]].concat();
    cmd.extend(name.map(String::from));
    // Comment (decision): the owner asked for every worker's watcher grouped in one window, as their own run.cmd groups its services with 'wt -w <window> new-tab --title', and the all-workers view kept apart (2026-12-09); the window name is per project, so two projects' swarms do not share a window
    let group = format!("llm-swarm-{}{}", &sha1_hex(normcase(&abspath(ws)).as_bytes())[..8], if name.is_some() { "" } else { "-all" });
    let title = match name { Some(n) => format!("swarm worker {n}"), None => "swarm: all workers".to_string() };
    let allow_wt = std::env::var("LLM_HARNESS_SWARM_WT").map(|v| v != "0").unwrap_or(true);
    win_launch_tab(&group, &title, &cmd, ws, None, allow_wt, None, None, false)
}

/// A watcher on the user's screen, on Windows, that shows what a worker does; one still running is reused. -> what runs or started, else None.
pub fn swarm_watch_open(name: Option<&str>, w: &Value) -> Option<Launch> {
    // Comment (decision): the owner could not see what the swarm was doing (2026-12-09): workers run without a window, so each gets a read-only watcher instead
    if !cfg!(windows) || std::env::var("LLM_HARNESS_SWARM_WATCH").map(|v| v == "0").unwrap_or(false) {
        return None;
    }
    let rec = load_json(Path::new(&_watch_pid_path(name)), json!({}));
    let pid = vget(&rec, "pid");
    if truthy(pid) && pid_alive(py_int(pid)) {
        return Some(Launch::Pid(py_int(pid) as u32));
    }
    let lw = vget(w, "leader_ws");
    _watch_spawn(name, &if truthy(lw) { py_str(lw) } else { abspath(".") })
}

pub fn _watch_pad(text: &str) -> String {
    splitlines(text.trim_end()).iter().map(|l| format!("    {l}")).collect::<Vec<_>>().join("\n")
}

fn get_str(v: &Value, k: &str) -> String {
    v.get(k).map(py_str).unwrap_or_default()
}

/// One worker script for the watcher and the history: its text and the harness's answer, or, finished_only, just the answer.
pub fn swarm_run_text(path: &str, run: &Value, finished_only: bool) -> String {
    let mt = std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    let when = strftime("%H:%M:%S", &localtime(mt));
    let id = vget(run, "id");
    if finished_only {
        return format!("\n--- {} script {} finished ---\n  harness answered:\n{}", when, if truthy(id) { py_str(id) } else { String::new() }, _watch_pad(&get_str(run, "output")));
    }
    format!("\n--- {} script {} ---\n{}\n  harness answered:\n{}", when, if truthy(id) { py_str(id) } else { basename(path).to_string() }, _watch_pad(&get_str(run, "payload")), _watch_pad(&get_str(run, "output")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(list2cmdline(&["a b".into(), "c\"d".into(), "".into(), "e\\\\".into()]), "\"a b\" c\\\"d \"\" e\\\\");
        assert_eq!(list2cmdline(&["x y\\".into()]), "\"x y\\\\\"");
        assert_eq!(_watch_pad("a\nb\n"), "    a\n    b");
        assert!(swarm_watch_waits("/no/such/file", false, now() - 10.0, None));
        assert!(!swarm_watch_waits("/no/such/file", true, now(), None));
        assert!(!swarm_watch_waits("/no/such/file", false, 0.0, Some(31.0)));
        assert!(pid_alive(std::process::id() as i64));
        assert!(!pid_alive(0));
        assert_eq!(swarm_lean(&["claude".into()], "unknown"), vec!["claude".to_string()]);
    }
}
