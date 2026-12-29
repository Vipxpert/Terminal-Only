// /llm_harness/rust/crates/harness-core/src/engine/r3/sandbox.rs
// harness.py 18619-18866: a trusted chat's docker sandbox (its name, docker runs, starting and stopping it, its git and dependency mounts, the dependency-install network rule, the exec arguments), starting Docker Desktop, and setup's questions.

use super::stubs::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::Value;
use std::io::{IsTerminal, Read, Write};
use std::process::{Command, Stdio};
use std::sync::LazyLock;

/// The one sandbox container of this project on this machine.
pub fn sandbox_name() -> String {
    format!("llm-harness-trust-{}", &sha256_hex(trust_key().as_bytes())[..12])
}

/// Runs cmd with stdout and stderr captured, killed past secs. -> (exit code or None, stdout then stderr), or Err(why) when it could not start or timed out.
// Comment (workaround): Python sent stderr into stdout's pipe (one stream, in order); std cannot join two pipes, so stdout comes first and stderr after it
fn run_merged(cmd: &mut Command, secs: f64) -> Result<(Option<i32>, String), String> {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let (mut so, mut se) = (child.stdout.take(), child.stderr.take());
    let h1 = std::thread::spawn(move || { let mut b = vec![]; if let Some(o) = so.as_mut() { let _ = o.read_to_end(&mut b); } b });
    let h2 = std::thread::spawn(move || { let mut b = vec![]; if let Some(o) = se.as_mut() { let _ = o.read_to_end(&mut b); } b });
    let t0 = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                let mut b = h1.join().unwrap_or_default();
                b.extend(h2.join().unwrap_or_default());
                return Ok((st.code(), String::from_utf8_lossy(&b).trim().to_string()));
            }
            Ok(None) => {}
            Err(e) => return Err(e.to_string()),
        }
        if t0.elapsed().as_secs_f64() > secs {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("timed out after {} seconds", fmt_g(secs)));
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[cfg(test)]
pub type DockerRunHook = Box<dyn FnMut(&[&str], f64) -> (Option<i32>, String) + Send>;
#[cfg(test)]
pub type DockerUpHook = Box<dyn FnMut(f64) -> (bool, String) + Send>;
#[cfg(test)]
pub type SandboxStartHook = Box<dyn FnMut(&str) -> Option<String> + Send>;
#[cfg(test)]
pub type SandboxArgsHook = Box<dyn FnMut(&Value, &str, Option<f64>) -> (Option<Vec<String>>, String) + Send>;
#[cfg(test)]
pub static TEST_DOCKER_RUN: std::sync::Mutex<Option<DockerRunHook>> = std::sync::Mutex::new(None);
#[cfg(test)]
pub static TEST_DOCKER_INSTALLED: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);
#[cfg(test)]
pub static TEST_DOCKER_UP: std::sync::Mutex<Option<DockerUpHook>> = std::sync::Mutex::new(None);
#[cfg(test)]
pub static TEST_DOCKER_DESKTOP_LAUNCH: std::sync::Mutex<Option<Box<dyn FnMut() -> bool + Send>>> = std::sync::Mutex::new(None);
#[cfg(test)]
pub static TEST_SANDBOX_START: std::sync::Mutex<Option<SandboxStartHook>> = std::sync::Mutex::new(None);
#[cfg(test)]
pub static TEST_SANDBOX_ARGS: std::sync::Mutex<Option<SandboxArgsHook>> = std::sync::Mutex::new(None);
#[cfg(test)]
pub static TEST_SETUP_INTERACTIVE: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);
#[cfg(test)]
pub static TEST_WHICH_DOCKER: std::sync::Mutex<Option<Option<String>>> = std::sync::Mutex::new(None);

/// Run one docker command. -> (exit code, output); the code is None when docker is missing or hung.
pub fn docker_run(args: &[&str], timeout: f64) -> (Option<i32>, String) {
    #[cfg(test)]
    if let Some(f) = TEST_DOCKER_RUN.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        return f(args, timeout);
    }
    match run_merged(Command::new("docker").args(args), timeout) {
        Ok(r) => r,
        Err(e) => (None, e),
    }
}

/// Docker Desktop's command folder on Windows when docker.exe is there. -> its path, or None.
pub fn docker_bin_dir() -> Option<String> {
    let mut bases: Vec<String> = ["ProgramFiles", "ProgramW6432"].iter().filter_map(|v| env(v)).filter(|v| !v.is_empty()).collect();
    if bases.is_empty() {
        bases.push(r"C:\Program Files".into());
    }
    bases.into_iter().map(|b| join(&[&b, "Docker", "Docker", "resources", "bin"])).find(|d| isfile(&join(&[d, "docker.exe"])))
}

/// Whether a docker command is on PATH, or on Windows in Docker Desktop's own folder, which is then added to this process's PATH.
pub fn docker_installed() -> bool {
    #[cfg(test)]
    if let Some(v) = *TEST_DOCKER_INSTALLED.lock().unwrap_or_else(|e| e.into_inner()) {
        return v;
    }
    if which("docker").is_some() {
        return true;
    }
    // Comment (workaround): owner 2026-12-06: trust said "Docker is not installed" right after setup installed it, because the terminal was opened before the install and does not see the PATH the installer set
    if let Some(d) = if cfg!(windows) { docker_bin_dir() } else { None } {
        std::env::set_var("PATH", format!("{d};{}", env("PATH").unwrap_or_default()));
        return true;
    }
    false
}

/// The project's top-level entries that the container does not see in /work, from 'ls -A /work' output. -> a list, [] when the mount looks right.
pub fn sandbox_mount_missing(root: &str, listing: &str) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(root) else { return vec![] };
    let seen: std::collections::HashSet<&str> = listing.split_whitespace().collect();
    rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|e| !e.starts_with('.') && !seen.contains(e.as_str())).take(5).collect()
}

/// os.path.realpath: the path with links resolved, without Windows' \\?\ prefix.
fn realpath(p: &str) -> String {
    let r = std::fs::canonicalize(p).map(|x| x.to_string_lossy().into_owned()).unwrap_or_else(|_| abspath(p));
    if let Some(u) = r.strip_prefix(r"\\?\UNC\") { format!(r"\\{u}") } else { r.strip_prefix(r"\\?\").map(|s| s.to_string()).unwrap_or(r) }
}

/// Start this project's sandbox container for a trusted chat. -> error text, or None once it runs.
pub fn sandbox_start(image: &str) -> Option<String> {
    #[cfg(test)]
    if let Some(f) = TEST_SANDBOX_START.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        return f(image);
    }
    if !docker_installed() {
        return Some("Docker is not installed on this machine (no docker command found): install Docker Desktop (docker.com/products/docker-desktop), start it once, then switch trust on again with --sandbox; or switch it on with --no-sandbox".into());
    }
    let (up, why) = docker_up(180.0);
    if !up {
        return Some(format!("Docker is not running and could not be started here ({why}): start Docker Desktop, wait until it is up, then switch trust on again"));
    }
    // Comment (decision): on a mapped network drive realpath gives the share's \\server path, which docker refuses as no valid Windows path (seen 2026-12-10, x: on an sshfs share); the drive letter is kept, and a share docker still cannot reach is named as the cause
    let (name, root, real) = (sandbox_name(), abspath("."), realpath("."));
    docker_run(&["rm", "-f", &name], 60.0);
    // Comment (invariant): the container sits on its own internal network (no way out) and sees only the project folder, with git's folder, the harness's state and the host's settings read-only, so code a trusted chat runs there cannot reach credentials, the installed harness or hooks; only a dependency install joins Docker's bridge network, for that one command (run_command)
    let net = format!("{name}-net");
    docker_run(&["network", "create", "--internal", &net], 60.0);
    let vols = sandbox_volumes(&name, &root);
    let mut args: Vec<String> = ["run", "-d", "--name", &name, "--network", &net, "-v", &vols[0], "-w", "/work", "-v", &vols[1]].iter().map(|s| s.to_string()).collect();
    let mut keys: Vec<&(&str, &str)> = SANDBOX_CACHE_ENV.iter().collect();
    keys.sort_by(|a, b| a.0.cmp(b.0));
    for (k, v) in keys {
        args.push("-e".into());
        args.push(format!("{k}={v}"));
    }
    for v in &vols[2..] {
        args.push("-v".into());
        args.push(v.clone());
    }
    args.extend(["--entrypoint".to_string(), "sleep".into(), image.to_string(), "infinity".into()]);
    let (code, out) = docker_run(&args.iter().map(|s| s.as_str()).collect::<Vec<_>>(), 600.0);
    if code != Some(0) {
        let share = real.starts_with(r"\\") && !root.starts_with(r"\\");
        // Comment (decision): the R-docker-restart rule asked the AI to spot this text; the harness sees it first, so it says it here
        let ro = if out.contains("read-only file system") { " | Docker's storage is read-only, which happens when Docker Desktop started before the Windows restart its installer asked for: restart Windows, then switch trust on again" } else { "" };
        let c: Vec<char> = out.chars().collect();
        let tail: String = c[c.len().saturating_sub(300)..].iter().collect();
        return Some(format!("the sandbox did not start: {tail}{ro}{}", if share { format!(" | this project is on a network drive ({} is {real}), which Docker may not be able to mount: switch trust on with --no-sandbox instead, or work from a copy on a local drive", cprefix(&root, 2)) } else { String::new() }));
    }
    // Comment (decision): on the owner's x: drive (an sshfs share) docker started the container with only empty mount stubs (.git/.llm_harness/.venv) or an empty /work, and every run then failed with file not found (2026-12-10, 2026-12-11): always verify host files appear inside /work whenever ls -A succeeds
    let (code, seen) = docker_run(&["exec", &name, "ls", "-A", "/work"], 60.0);
    let missing = if code == Some(0) { sandbox_mount_missing(&root, &seen) } else { vec![] };
    if !missing.is_empty() {
        sandbox_stop();
        let rc: Vec<char> = root.chars().collect();
        let drive_note = if real.starts_with(r"\\") {
            format!(" | this project is on a network drive ({} is {real}), which Docker Desktop cannot see", cprefix(&root, 2))
        } else if cfg!(windows) && rc.len() >= 2 && rc[1] == ':' && rc[0].to_ascii_uppercase() != 'C' {
            format!(" | {} may be a virtual/SSHFS drive that Docker Desktop cannot bind-mount", cprefix(&root, 2))
        } else {
            String::new()
        };
        return Some(format!("the sandbox started but does not see this project's files ({} missing in /work){drive_note}: switch trust on with --no-sandbox instead, or work from a copy on a local drive", missing.join(", ")));
    }
    None
}

/// os.path.relpath(path, start) for two absolute paths.
fn relpath(path: &str, start: &str) -> String {
    let a: Vec<&str> = path.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    let b: Vec<&str> = start.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    let n = a.iter().zip(b.iter()).take_while(|(x, y)| x == y).count();
    let mut parts: Vec<&str> = vec![".."; b.len() - n];
    parts.extend(&a[n..]);
    if parts.is_empty() { ".".into() } else { parts.join("/") }
}

// Comment (workaround): a worktree's .git is a file naming the main repository's git folder by its path on this machine (a Windows path for the owner), which a Linux container cannot open, so a swarm worker's sandboxed git failed (2026-12-08); the container gets the main git folder read-only at a fixed path and, over the worktree's own, a .git file that points there
/// For a checkout that is a git worktree: the docker mount args that give its git a readable repository inside the sandbox. -> a list of args, [] for an ordinary checkout.
pub fn sandbox_git_mounts(root: &str, mount: Option<&str>) -> Vec<String> {
    let mount = mount.unwrap_or("/gitcommon");
    let gitfile = join(&[root, ".git"]);
    if !isfile(&gitfile) {
        return vec![];
    }
    static RX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^gitdir:\s*(.+)").unwrap());
    let text = std::fs::read_to_string(&gitfile).unwrap_or_default();
    let Some(c) = RX.captures(text.trim()) else { return vec![] };
    let wdir = realpath(&join(&[root, c[1].trim()]));
    let cfile = join(&[&wdir, "commondir"]);
    let rel = if isfile(&cfile) { let r = std::fs::read_to_string(&cfile).unwrap_or_default().trim().to_string(); if r.is_empty() { ".".into() } else { r } } else { ".".to_string() };
    let common = realpath(&join(&[&wdir, &rel]));
    let shim = crate::storage::state_file(&wdir, &["sandbox.git"]);
    makedirs(&dirname(&shim));
    let _ = std::fs::write(&shim, format!("gitdir: {mount}/{}\n", relpath(&wdir, &common)));
    vec!["-v".into(), format!("{common}:{mount}:ro"), "-v".into(), format!("{shim}:/work/.git:ro")]
}

/// Path of the marker file written while a trusted `@RUN` executes inside `container`.
pub fn sandbox_busy_path(container: &str) -> String {
    let safe: String = container.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '_' }).collect();
    join(&[&home_dir(), "sandbox_busy", &format!("{safe}.json")])
}

/// RAII mark written while a trusted `@RUN` executes inside a sandbox container so `--trust review` waits before stopping it.
pub struct SandboxBusyGuard {
    path: String,
}

impl SandboxBusyGuard {
    pub fn enter(container: &str, cmd: &str) -> Self {
        let path = sandbox_busy_path(container);
        if !container.is_empty() {
            makedirs(&dirname(&path));
            let rec = serde_json::json!({"pid": std::process::id() as i64, "since": now(), "cmd": cprefix(cmd, 120)});
            let _ = save_json(std::path::Path::new(&path), &rec);
        }
        Self { path }
    }
}

impl Drop for SandboxBusyGuard {
    fn drop(&mut self) {
        if !self.path.is_empty() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Return `(pid, cmd)` if a live host process is currently running a command inside `container`, clearing stale markers.
pub fn sandbox_busy_active(container: &str) -> Option<(i64, String)> {
    if container.is_empty() {
        return None;
    }
    let path = sandbox_busy_path(container);
    let rec = load_json(std::path::Path::new(&path), serde_json::json!({}));
    if !rec.is_object() || !truthy(vget(&rec, "pid")) {
        return None;
    }
    let pid = py_int(vget(&rec, "pid"));
    if pid_alive(pid) {
        return Some((pid, vtext(vget(&rec, "cmd"))));
    }
    let _ = std::fs::remove_file(&path);
    None
}

/// Max seconds `--trust review` waits for an active sandbox `@RUN` before stopping the container.
pub fn sandbox_wait_secs() -> f64 {
    std::env::var("LLM_HARNESS_SANDBOX_WAIT").ok().filter(|v| !v.is_empty()).and_then(|v| v.parse::<f64>().ok()).unwrap_or(60.0)
}

/// Wait up to `max_wait_s` for any active `@RUN` in `container` to finish before `docker rm -f` (avoids exit 137 mid-command).
pub fn wait_for_sandbox_idle(container: &str, max_wait_s: f64) -> Option<String> {
    let mut active = sandbox_busy_active(container)?;
    println!("  [SANDBOX BUSY] waiting up to {:.0}s for running command '{}' to finish before stopping the sandbox...", max_wait_s.max(0.0), active.1);
    let end = now() + max_wait_s.max(0.0);
    while now() < end {
        std::thread::sleep(std::time::Duration::from_millis(250));
        match sandbox_busy_active(container) {
            None => return None,
            Some(cur) => active = cur,
        }
    }
    Some(active.1)
}

/// The mounts a sandbox for root gets, as docker -v values: the project, the cache, the guarded folders read-only, a worktree's git, the dependency volumes.
fn sandbox_volumes(name: &str, root: &str) -> Vec<String> {
    let mut v = vec![format!("{root}:/work"), format!("{SANDBOX_CACHE}:/cache")];
    let gitm = sandbox_git_mounts(root, None);
    for d in TRUST_GUARDED {
        let p = join(&[root, d]);
        if std::path::Path::new(&p).exists() && !(!gitm.is_empty() && *d == ".git") {
            v.push(format!("{p}:/work/{d}:ro"));
        }
    }
    v.extend(gitm.into_iter().filter(|a| a != "-v"));
    for d in sandbox_dep_dirs(root) {
        v.push(format!("{name}-{}:/work/{d}", d.trim_matches('.')));
    }
    v
}

/// The session and image whose sandbox a keep with c or p leaves running, for trust to take straight back.
pub static KEEP_SANDBOX: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);

/// Whether a keep running now left the sandbox of this session and image running for trust to take back.
pub fn sandbox_kept_for(session: &str, image: &str) -> bool {
    KEEP_SANDBOX.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|(s, i)| s == session && i == image)
}

/// Whether the container `name` can serve trust switched straight back on: running, from `image`, with exactly the mounts a fresh start in root would give it.
// Comment (constraint): a keep can add a dependency folder or a guarded folder, which a fresh start would mount, so the mounts are compared, not assumed
pub fn sandbox_reusable(name: &str, root: &str, image: &str) -> bool {
    let (code, out) = docker_run(&["inspect", "-f", "{{.State.Running}}|{{.Config.Image}}|{{range .Mounts}}{{.Destination}}={{.RW}};{{end}}", name], 60.0);
    if code != Some(0) {
        return false;
    }
    let mut parts = out.trim().splitn(3, '|');
    let (Some(run), Some(img), Some(m)) = (parts.next(), parts.next(), parts.next()) else { return false };
    run == "true" && img == image && mounts_of(m) == want_mounts(name, root)
}

/// The mounts docker inspect printed as '<destination>=<rw>;...', sorted.
fn mounts_of(m: &str) -> Vec<String> {
    let mut have: Vec<String> = m.trim().split(';').filter(|s| !s.is_empty()).map(String::from).collect();
    have.sort();
    have
}

/// The mounts a fresh start of container name in root gives it, in the same form, sorted.
fn want_mounts(name: &str, root: &str) -> Vec<String> {
    let mut want: Vec<String> = sandbox_volumes(name, root)
        .iter()
        .map(|v| {
            let (body, ro) = v.strip_suffix(":ro").map_or((v.as_str(), false), |b| (b, true));
            format!("{}={}", body.rsplit_once(':').map_or(body, |x| x.1), !ro)
        })
        .collect();
    want.sort();
    want
}

/// Whether every folder a fresh start mounts read-only is mounted read-only in have.
fn guards_read_only(have: &[String], want: &[String]) -> bool {
    want.iter().filter(|w| w.ends_with("=false")).all(|w| have.contains(w))
}

/// Replace the sandbox container with a fresh one before a trusted @RUN, once a running @RUN there has ended. -> why not, when it could not.
fn sandbox_renew(sb: &Value, container: &str, why: &str) -> Result<(), String> {
    let image = vtext(vget(sb, "image"));
    if image.is_empty() || container != sandbox_name() {
        return Err(format!("{why}, and the harness cannot tell which image to start in its place: switch trust off and on again"));
    }
    // Comment (invariant): two runs that both found the old container would each remove the other's fresh one, so one renews at a time, and the second sees the first's container fit and runs in it
    let lock = join(&[&home_dir(), &format!("sandbox_renew_{}.lock", container.replace(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_', "_"))]);
    makedirs(&home_dir());
    let _held = crate::engine::r2::state::file_lock(&lock, "sandbox renewal").map_err(|e| format!("{why}, and it could not be replaced now ({e})"))?;
    let (code, now_out) = docker_run(&["inspect", "-f", "{{.State.Running}}|{{range .Mounts}}{{.Destination}}={{.RW}};{{end}}", container], 30.0);
    if let (Some(0), Some(("true", m))) = (code, now_out.trim().split_once('|')) {
        if guards_read_only(&mounts_of(m), &want_mounts(container, &abspath("."))) {
            return Ok(());
        }
    }
    if let Some(still) = wait_for_sandbox_idle(container, sandbox_wait_secs()) {
        return Err(format!("{why}, and '{still}' still runs in it, so it was not replaced: send the script again once that run has ended"));
    }
    println!("  [SANDBOX RENEWED] {why}: a fresh {image} sandbox with this project's guards takes its place before this run (its /tmp starts empty)");
    match sandbox_start(&image) {
        Some(e) => Err(format!("{why}, and a fresh one did not start ({e})")),
        None => Ok(()),
    }
}

/// Trust's sandbox for session: the one a c or p kept, when it still fits, else a fresh start. -> true when kept, false when started, or why it did not start.
pub fn sandbox_keep_or_start(session: &str, image: &str, root: &str, say: &dyn Fn(&str)) -> Result<bool, String> {
    if sandbox_kept_for(session, image) && sandbox_reusable(&sandbox_name(), root, image) {
        say(&format!("  [SANDBOX KEPT] the {image} sandbox goes on running for {session}, with its /tmp and builds"));
        return Ok(true);
    }
    say(&format!("  starting the sandbox (Docker image {image}; the first start may pull the image)..."));
    match sandbox_start(image) {
        Some(e) => Err(e),
        None => Ok(false),
    }
}

pub fn sandbox_stop() {
    docker_run(&["rm", "-f", &sandbox_name()], 60.0);
    docker_run(&["network", "rm", &format!("{}-net", sandbox_name())], 60.0);
}

#[cfg(test)]
mod kept_sandbox_tests {
    use super::*;

    #[test]
    fn a_running_sandbox_is_taken_back_only_with_its_image_and_the_same_mounts() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("kept_sb_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        crate::storage::make_dirs(root.join(".terminal-only")).unwrap();
        let r = root.to_string_lossy().to_string();
        let answer = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let a = answer.clone();
        *TEST_DOCKER_RUN.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(move |_args, _t| (Some(0), a.lock().unwrap().clone())));
        let mut got = vec![];
        for (inspect, why) in [
            ("true|py:3|/work=true;/cache=true;/work/.terminal-only=false;", "same"),
            ("true|py:4|/work=true;/cache=true;/work/.terminal-only=false;", "other image"),
            ("false|py:3|/work=true;/cache=true;/work/.terminal-only=false;", "stopped"),
            ("true|py:3|/work=true;/cache=true;", "a guarded folder is not mounted"),
            ("true|py:3|/work=true;/cache=true;/work/.terminal-only=true;", "mounted writable"),
        ] {
            *answer.lock().unwrap() = inspect.to_string();
            got.push((why, sandbox_reusable("n", &r, "py:3")));
        }
        *TEST_DOCKER_RUN.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(got, vec![("same", true), ("other image", false), ("stopped", false), ("a guarded folder is not mounted", false), ("mounted writable", false)]);
    }

    #[test]
    fn trust_after_a_c_takes_the_kept_sandbox_back_without_starting_one() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("kept_sb2_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        crate::storage::make_dirs(&root).unwrap();
        let r = root.to_string_lossy().to_string();
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let inspect = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let (c, i) = (calls.clone(), inspect.clone());
        *TEST_DOCKER_RUN.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(move |args, _t| {
            c.lock().unwrap().push(args.join(" "));
            (Some(0), if args.first() == Some(&"inspect") { i.lock().unwrap().clone() } else { String::new() })
        }));
        let starts = std::sync::Arc::new(std::sync::Mutex::new(0));
        let s = starts.clone();
        *TEST_SANDBOX_START.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(move |_img| {
            *s.lock().unwrap() += 1;
            None
        }));
        let mut got = vec![];
        for (mark, ins) in [(Some("w"), "true|py:3|/work=true;/cache=true;"), (Some("w"), "true|py:3|/work=true;"), (None, "true|py:3|/work=true;/cache=true;"), (Some("other"), "true|py:3|/work=true;/cache=true;")] {
            *KEEP_SANDBOX.lock().unwrap() = mark.map(|m| (m.to_string(), "py:3".to_string()));
            *inspect.lock().unwrap() = ins.to_string();
            calls.lock().unwrap().clear();
            *starts.lock().unwrap() = 0;
            let kept = sandbox_keep_or_start("w", "py:3", &r, &|_| {});
            let docker: Vec<String> = calls.lock().unwrap().iter().map(|l| l.split(' ').next().unwrap_or("").to_string()).collect();
            got.push((kept, *starts.lock().unwrap(), docker));
        }
        *KEEP_SANDBOX.lock().unwrap() = None;
        *TEST_DOCKER_RUN.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *TEST_SANDBOX_START.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let _ = std::fs::remove_dir_all(&root);
        let insp = vec!["inspect".to_string()];
        assert_eq!(got, vec![(Ok(true), 0, insp.clone()), (Ok(false), 1, insp), (Ok(false), 1, vec![]), (Ok(false), 1, vec![])], "kept and fitting: one docker inspect, no start; mounts differ, no mark or another chat's mark: a fresh start");
    }

    #[test]
    fn a_trusted_run_never_enters_or_starts_a_sandbox_whose_guards_no_longer_fit() {
        use serde_json::json;
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("guard_fit_{}", std::process::id()));
        let home = std::env::temp_dir().join(format!("guard_fit_home_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&home);
        crate::storage::make_dirs(root.join(".terminal-only")).unwrap();
        crate::storage::make_dirs(&home).unwrap();
        let cwd = std::env::current_dir().unwrap();
        let old_home = std::env::var("LLM_HARNESS_HOME").ok();
        let old_wait = std::env::var("LLM_HARNESS_SANDBOX_WAIT").ok();
        std::env::set_current_dir(&root).unwrap();
        #[allow(unused_unsafe)]
        unsafe {
            std::env::set_var("LLM_HARNESS_HOME", &home);
            std::env::set_var("LLM_HARNESS_SANDBOX_WAIT", "0");
        }
        let name = sandbox_name();
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let inspect = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let (c, i) = (calls.clone(), inspect.clone());
        *TEST_DOCKER_RUN.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(move |args, _t| {
            c.lock().unwrap().push(args[0].to_string());
            (Some(0), if args[0] == "inspect" { i.lock().unwrap().clone() } else { String::new() })
        }));
        let starts = std::sync::Arc::new(std::sync::Mutex::new(0));
        let s = starts.clone();
        *TEST_SANDBOX_START.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(move |_img| {
            *s.lock().unwrap() += 1;
            None
        }));
        let fit = format!("{name}-net |/work=true;/cache=true;/work/.terminal-only=false;");
        let old = format!("{name}-net |/work=true;/cache=true;/work/.llm_harness=false;");
        let sb = json!({"image": "py:3", "container": name});
        let mut got = vec![];
        for (why, state, sbx, busy) in [
            ("running, guards fit", format!("true {fit}"), sb.clone(), false),
            ("running, mounted before the move", format!("true {old}"), sb.clone(), false),
            ("running before the move, a @RUN still in it", format!("true {old}"), sb.clone(), true),
            ("running before the move, no image known", format!("true {old}"), json!({"container": name}), false),
            ("stopped, mounts fit", format!("false {fit}"), sb.clone(), false),
            ("stopped, mounted before the move", format!("false {old}"), sb.clone(), false),
            ("stopped, plus the image's own volume", format!("false {name}-net |/work=true;/cache=true;/work/.terminal-only=false;/var/lib/data=true;"), sb.clone(), false),
        ] {
            *inspect.lock().unwrap() = state;
            calls.lock().unwrap().clear();
            *starts.lock().unwrap() = 0;
            let _busy = busy.then(|| SandboxBusyGuard::enter(&name, "cargo build"));
            push_capture();
            let (args, _) = sandbox_args(&sbx, "true", Some(5.0));
            let out = pop_capture();
            let docker: Vec<String> = calls.lock().unwrap().iter().filter(|c| *c != "inspect").cloned().collect();
            let inspects = calls.lock().unwrap().iter().filter(|c| *c == "inspect").count();
            got.push((why, args.is_some(), *starts.lock().unwrap(), docker, out.contains("[SANDBOX RENEWED]"), inspects));
        }
        *TEST_DOCKER_RUN.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *TEST_SANDBOX_START.lock().unwrap_or_else(|e| e.into_inner()) = None;
        std::env::set_current_dir(&cwd).unwrap();
        #[allow(unused_unsafe)]
        unsafe {
            for (k, v) in [("LLM_HARNESS_HOME", &old_home), ("LLM_HARNESS_SANDBOX_WAIT", &old_wait)] {
                match v {
                    Some(v) => std::env::set_var(k, v),
                    None => std::env::remove_var(k),
                }
            }
        }
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&home);
        let none: Vec<String> = vec![];
        assert_eq!(
            got,
            vec![
                ("running, guards fit", true, 0, none.clone(), false, 1),
                ("running, mounted before the move", true, 1, none.clone(), true, 2),
                ("running before the move, a @RUN still in it", false, 0, none.clone(), false, 2),
                ("running before the move, no image known", false, 0, none.clone(), false, 1),
                ("stopped, mounts fit", true, 0, vec!["start".to_string()], false, 1),
                ("stopped, mounted before the move", true, 1, none, true, 2),
                ("stopped, plus the image's own volume", true, 0, vec!["start".to_string()], false, 1),
            ],
            "a run that fits makes the one docker inspect it always made; a renewal inspects once more under its lock"
        );
    }
}

// Comment (decision): one cache volume for every project's sandbox, so a package is downloaded once per machine, never the host's own caches (a trusted chat could plant packages there that this machine's builds would then use)
pub const SANDBOX_CACHE: &str = "llm-harness-cache";
pub const SANDBOX_CACHE_ENV: &[(&str, &str)] = &[("CARGO_HOME", "/cache/cargo"), ("CARGO_TARGET_DIR", "/tmp/cargo-target"), ("NPM_CONFIG_CACHE", "/cache/npm"), ("YARN_CACHE_FOLDER", "/cache/yarn"), ("npm_config_store_dir", "/cache/pnpm"), ("BUN_INSTALL_CACHE_DIR", "/cache/bun"), ("PIP_CACHE_DIR", "/cache/pip"), ("UV_CACHE_DIR", "/cache/uv"), ("POETRY_CACHE_DIR", "/cache/poetry"), ("NUGET_PACKAGES", "/cache/nuget"), ("GOMODCACHE", "/cache/go/mod"), ("COMPOSER_CACHE_DIR", "/cache/composer"), ("BUNDLE_PATH", "/cache/bundle"), ("PUB_CACHE", "/cache/pub"), ("HEX_HOME", "/cache/hex"), ("GRADLE_USER_HOME", "/cache/gradle"), ("MAVEN_OPTS", "-Dmaven.repo.local=/cache/m2")];

/// The project's dependency folders that get their own volume in the sandbox.
pub fn sandbox_dep_dirs(root: &str) -> Vec<String> {
    let have = |names: &[&str]| names.iter().any(|n| isfile(&join(&[root, n])));
    let mut out = vec![];
    if have(&["package.json"]) {
        out.push("node_modules".to_string());
    }
    if have(&["pyproject.toml", "requirements.txt", "requirements-dev.txt", "Pipfile"]) {
        out.push(".venv".to_string());
    }
    out
}

// Comment (decision): only a dependency install or uninstall, as the whole @RUN, gets the network; everything else a trusted chat runs in its sandbox stays offline
pub static DEPENDENCY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^\s*(?:",
        r"(?:npm|pnpm|yarn|bun)(?:\s+-\S+)*\s+(?:ci|i|install|add|remove|rm|uninstall|un|update|up|upgrade)\b|yarn\s*$",
        r"|deno\s+(?:install|add|remove|cache)\b",
        r"|(?:pip3?|(?:python3?|py)\s+-m\s+pip)\s+(?:install|uninstall|download)\b",
        r"|uv\s+(?:sync|add|remove|lock|pip\s+(?:install|uninstall))\b|poetry\s+(?:install|add|remove|update|lock)\b|pipenv\s+(?:install|uninstall|sync)\b",
        r"|dotnet\s+(?:restore\b|tool\s+restore\b|(?:add|remove)\s+(?:\S+\s+)?package\b)",
        r"|cargo\s+(?:fetch|add|remove|update|generate-lockfile)\b|go\s+(?:mod\s+(?:download|tidy)|get)\b",
        r"|bundle\s+(?:install|add|remove|update)\b|gem\s+(?:install|uninstall)\b|composer\s+(?:install|require|remove|update)\b",
        r"|(?:dart|flutter)\s+pub\s+(?:get|add|remove|upgrade)\b|mix\s+deps\.(?:get|update)\b",
        r"|mvn\s+(?:-\S+\s+)*dependency:(?:go-offline|resolve)\b|swift\s+package\s+(?:resolve|update)\b",
        r")"
    ))
    .unwrap()
});

/// True for an @RUN that is one dependency install or uninstall with no shell operators.
pub fn dependency_command(cmd: &str) -> bool {
    static OPS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[|&;<>`\r\n]|\$\(").unwrap());
    !OPS.is_match(cmd) && DEPENDENCY_RE.is_match(cmd)
}

/// Join (on) or leave Docker's bridge network for the sandbox container. -> (done, docker's output).
pub fn sandbox_network(sb: &Value, on: bool) -> (bool, String) {
    let c = vtext(vget(sb, "container"));
    let mut a = vec!["network", if on { "connect" } else { "disconnect" }];
    if !on {
        a.push("-f");
    }
    a.extend(["bridge", c.as_str()]);
    let (code, out) = docker_run(&a, 60.0);
    (code == Some(0), out)
}

fn tail200(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    c[c.len().saturating_sub(200)..].iter().collect()
}

/// The docker command that runs one trusted @RUN inside the sandbox. -> (args, ""), or (None, why) when the sandbox cannot run.
pub fn sandbox_args(sb: &Value, cmd: &str, timeout: Option<f64>) -> (Option<Vec<String>>, String) {
    #[cfg(test)]
    if let Some(f) = TEST_SANDBOX_ARGS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        return f(sb, cmd, timeout);
    }
    let container = vtext(vget(sb, "container"));
    let state = "{{.State.Running}} {{range $k, $v := .NetworkSettings.Networks}}{{$k}} {{end}}|{{range .Mounts}}{{.Destination}}={{.RW}};{{end}}";
    let (mut code, mut out) = docker_run(&["inspect", "-f", state, &container], 30.0);
    if code != Some(0) {
        // Comment (constraint): a chat's tool call has its own time limit, so the wait for Docker Desktop here is shorter than when the user switches trust on
        let (up, why) = docker_up(90.0);
        if !up {
            return (None, format!("Docker is not running and could not be started ({why}); if Docker Desktop is starting, send the script again once it is up"));
        }
        (code, out) = docker_run(&["inspect", "-f", state, &container], 30.0);
    }
    let (out, mounts) = match out.split_once('|') {
        Some((a, b)) if code == Some(0) => (a.to_string(), Some(mounts_of(b))),
        _ => (out, None),
    };
    let running = out.split_whitespace().next().unwrap_or("") == "true";
    // Comment (decision): 2026-12-23 (cli-redesign, PM-170): a sandbox started before the memory folder's move mounts .llm_harness read-only by name, so after the move /work/.terminal-only was writable through /work until trust was next switched on; and docker start of such a stopped container makes the missing mount source again, an empty .llm_harness; so a container whose guards no longer fit is replaced, never run in or started
    let want = want_mounts(&container, &abspath("."));
    let renew = match &mounts {
        Some(have) if running && !guards_read_only(have, &want) => Some("a folder the sandbox must only read (such as the renamed memory folder) is not mounted read-only in it"),
        // Comment (constraint): an image's own VOLUME adds a mount a fresh start does not list, so a stopped container is replaced only for what matters: a guard not read-only, or a folder under /work a fresh start would not mount, whose missing source docker start would make again
        Some(have) if !running && (!guards_read_only(have, &want) || have.iter().any(|h| h.starts_with("/work/") && !want.iter().any(|w| w.split('=').next() == h.split('=').next()))) => Some("the stopped sandbox's mounts no longer fit this project, and starting it again would bring a moved folder back empty"),
        _ => None,
    };
    if let Some(why) = renew {
        if let Err(e) = sandbox_renew(sb, &container, why) {
            return (None, e);
        }
    } else {
        // Comment (invariant): a run cut off during a dependency install can leave the container on the bridge network, so it leaves it before anything else runs; if it cannot, nothing runs
        if out.split_whitespace().skip(1).any(|w| w == "bridge") {
            let (done, why) = sandbox_network(sb, false);
            if !done {
                return (None, format!("its container is still on the network from an earlier install and could not leave it ({})", tail200(&why)));
            }
        }
        if !running {
            let (mut code, mut o) = docker_run(&["start", &container], 120.0);
            // Comment (workaround): Docker Desktop answers before the Windows drives are there for its containers, so the first start after it came up failed with 'trying to mount a directory onto a file' and the same start worked seconds later (2026-12-29)
            for _ in 0..4 {
                if code == Some(0) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_secs(4));
                (code, o) = docker_run(&["start", &container], 120.0);
            }
            if code != Some(0) {
                return (None, format!("its container is not running and could not start ({})", tail200(&o)));
            }
        }
    }
    // Comment (decision): the container has no git config of its own, so every commit a test or build makes there failed with 'unable to auto-detect email address'; it gets the user's name and email from this machine's git config
    let mut ident: Vec<String> = vec![];
    for (part, conf) in [("NAME", "user.name"), ("EMAIL", "user.email")] {
        let value = run_git(&["config", conf]).1.trim().to_string();
        if !value.is_empty() {
            ident.extend(["-e".to_string(), format!("GIT_AUTHOR_{part}={value}"), "-e".into(), format!("GIT_COMMITTER_{part}={value}")]);
        }
    }
    // Comment (workaround): Windows git writes CRLF on checkout because of core.autocrlf in the user's global config, which the container does not have, so its git listed every CRLF file as changed (218 in this repository, swarm worker smoke3, 2026-12-08); it gets autocrlf=input, which compares a CRLF file as its LF form and never writes CRLF itself
    if ["true", "input"].contains(&run_git(&["config", "core.autocrlf"]).1.trim().to_lowercase().as_str()) {
        ident.extend(["-e", "GIT_CONFIG_COUNT=1", "-e", "GIT_CONFIG_KEY_0=core.autocrlf", "-e", "GIT_CONFIG_VALUE_0=input"].map(String::from));
    }
    let t = timeout.filter(|t| *t != 0.0).unwrap_or(3600.0) as i64;
    let mut args: Vec<String> = vec!["docker".into(), "exec".into(), "-w".into(), "/work".into()];
    args.extend(ident);
    args.extend([container, "timeout".into(), t.to_string(), "sh".into(), "-c".into(), cmd.to_string()]);
    (Some(args), String::new())
}

/// Whether Docker answers; when it does not and Docker Desktop is installed, start it and wait up to wait seconds. -> (True, "") or (False, why).
pub fn docker_up(wait: f64) -> (bool, String) {
    #[cfg(test)]
    if let Some(f) = TEST_DOCKER_UP.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        return f(wait);
    }
    let (code, out) = docker_run(&["info", "--format", "{{.ServerVersion}}"], 30.0);
    if code == Some(0) {
        return (true, String::new());
    }
    if wait <= 0.0 || !docker_desktop_launch() {
        let t = tail200(&out);
        return (false, if t.is_empty() { "docker did not answer".into() } else { t });
    }
    println!("  Docker Desktop was not running: started it, waiting up to {}s for it to come up...", wait as i64);
    let end = now() + wait;
    while now() < end {
        #[cfg(test)]
        let skip_sleep = TEST_DOCKER_RUN.lock().unwrap_or_else(|e| e.into_inner()).is_some();
        #[cfg(not(test))]
        let skip_sleep = false;
        if !skip_sleep {
            std::thread::sleep(std::time::Duration::from_secs(3));
        }
        if docker_run(&["info", "--format", "{{.ServerVersion}}"], 30.0).0 == Some(0) {
            println!("  Docker Desktop is up.");
            return (true, String::new());
        }
    }
    (false, format!("Docker Desktop was started but did not come up within {}s", wait as i64))
}

/// Docker Desktop's program on Windows: three folders above docker.exe on PATH, else under Program Files. -> its path, or None.
pub fn docker_desktop_exe() -> Option<String> {
    let mut cands: Vec<String> = vec![];
    #[cfg(test)]
    let docker_path = {
        let g = TEST_WHICH_DOCKER.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ov) = g.as_ref() { ov.clone() } else { which("docker") }
    };
    #[cfg(not(test))]
    let docker_path = which("docker");
    if let Some(d) = docker_path {
        cands.push(join(&[&dirname(&dirname(&dirname(&realpath(&d)))), "Docker Desktop.exe"]));
    }
    for v in ["ProgramFiles", "ProgramW6432"] {
        if let Some(b) = env(v).filter(|b| !b.is_empty()) {
            cands.push(join(&[&b, "Docker", "Docker", "Docker Desktop.exe"]));
        }
    }
    cands.into_iter().find(|c| isfile(c))
}

/// Start a Windows program through the user's desktop shell, else directly. -> True when either took it.
fn shell_first(exe: &str, shell: &dyn Fn(&str) -> bool, direct: &dyn Fn(&str) -> bool) -> bool {
    shell(exe) || direct(exe)
}

/// Start Docker Desktop (Windows: its program, as a click in the Start menu does; macOS: open -a Docker). -> True when it was launched.
pub fn docker_desktop_launch() -> bool {
    #[cfg(test)]
    if let Some(f) = TEST_DOCKER_DESKTOP_LAUNCH.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        return f();
    }
    if cfg!(target_os = "macos") {
        return run_timeout(Command::new("open").args(["-a", "Docker"]).stdin(Stdio::null()).stderr(Stdio::null()), 30.0).map(|(s, _)| s.success()).unwrap_or(false);
    }
    let Some(exe) = (if cfg!(windows) { docker_desktop_exe() } else { None }) else { return false };
    // Comment (workaround): 2026-12-23: Docker Desktop started by a chat's run crashed on two machines ("initializing Secrets Engine ... engine.sock: The file cannot be accessed by the system") and came up when the user started it by hand; a chat app installed as a Windows package gives its child processes a private view of AppData, the likely cause (not proven), so the user's own desktop shell starts it
    let shell = |e: &str| crate::engine::r2::swarm::desktop_shell_launch(e, &[], &dirname(e), 1, None);
    // Comment (constraint): detached and in its own process group, so Docker Desktop keeps running after this harness run ends and a Ctrl+C at the terminal does not reach it
    let direct = |e: &str| {
        let mut c = Command::new(e);
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x00000008 | 0x00000200);
        }
        c.spawn().is_ok()
    };
    shell_first(&exe, &shell, &direct)
}

#[cfg(test)]
mod launch_tests {
    #[test]
    fn the_shell_starts_it_and_the_direct_start_is_only_the_fallback() {
        let seen = std::cell::RefCell::new(vec![]);
        let log = |who: &'static str, ok: bool| { let seen = &seen; move |e: &str| { seen.borrow_mut().push(format!("{who} {e}")); ok } };
        assert!(super::shell_first("D.exe", &log("shell", true), &log("direct", true)));
        assert_eq!(seen.take(), ["shell D.exe"], "never started twice");
        assert!(super::shell_first("D.exe", &log("shell", false), &log("direct", true)));
        assert_eq!(seen.take(), ["shell D.exe", "direct D.exe"]);
        assert!(!super::shell_first("D.exe", &log("shell", false), &log("direct", false)));
    }
}

/// Whether a person runs this setup at a terminal: not --install-only, and both stdin and stdout are a console.
pub fn setup_interactive() -> bool {
    #[cfg(test)]
    if let Some(v) = *TEST_SETUP_INTERACTIVE.lock().unwrap_or_else(|e| e.into_inner()) {
        return v;
    }
    // Comment (decision): stdout too, 2026-12-12: an install whose output is captured (a keep's install in the desk tab) cannot show its questions, yet used up the ask-once marks, so the owner's next update at the terminal offered nothing
    env("LLM_INSTALL_ONLY").as_deref() != Some("1") && std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}

#[cfg(test)]
pub type SetupAskHook = Box<dyn FnMut(&str) -> bool + Send>;
#[cfg(test)]
pub static TEST_SETUP_ASK: std::sync::Mutex<Option<SetupAskHook>> = std::sync::Mutex::new(None);

/// A yes/no question to the person running setup; no console to answer is a no.
pub fn setup_ask(question: &str) -> bool {
    #[cfg(test)]
    if let Some(f) = TEST_SETUP_ASK.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        return f(question);
    }
    // Comment (workaround): the prompt goes to stdout, since at a console input() writes it to stderr and run.cmd and run.sh send setup's stderr to nul
    print!("  {question} [y/N] ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    match std::io::stdin().read_line(&mut line) {
        Ok(0) | Err(_) => false,
        Ok(_) => line.trim().to_lowercase() == "y",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_bits() {
        assert!(dependency_command("npm ci") && dependency_command("  pip install -r req.txt") && dependency_command("yarn") && dependency_command("cargo fetch"));
        assert!(!dependency_command("npm ci && rm -rf /") && !dependency_command("npm test") && !dependency_command("echo $(id)"));
        assert_eq!(relpath("/a/b/c", "/a/x"), "../b/c");
        assert_eq!(relpath("/a", "/a"), ".");
        let d = std::env::temp_dir().join(format!("r3sb-{}", super::super::util::uuid4_hex()));
        crate::storage::make_dirs(&d).unwrap();
        std::fs::write(d.join("package.json"), "{}").unwrap();
        std::fs::write(d.join("x.txt"), "").unwrap();
        let root = d.to_string_lossy().into_owned();
        assert_eq!(sandbox_dep_dirs(&root), vec!["node_modules"]);
        let mut miss = sandbox_mount_missing(&root, "package.json");
        miss.sort();
        assert_eq!(miss, vec!["x.txt"]);
        assert!(sandbox_git_mounts(&root, None).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sandbox_cache_includes_cargo_and_busy_guard_tracks_pid() {
        let _serial = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        assert!(SANDBOX_CACHE_ENV.contains(&("CARGO_HOME", "/cache/cargo")));
        assert!(SANDBOX_CACHE_ENV.contains(&("CARGO_TARGET_DIR", "/tmp/cargo-target")));
        let name = format!("test-sb-{}", std::process::id());
        let path = sandbox_busy_path(&name);
        {
            let _g = SandboxBusyGuard::enter(&name, "cargo test");
            let active = sandbox_busy_active(&name).expect("active while guard lives");
            assert_eq!(active.0, std::process::id() as i64);
            assert_eq!(active.1, "cargo test");
        }
        assert!(sandbox_busy_active(&name).is_none());
        let _ = std::fs::remove_file(&path);

        // Stale dead pid marker is cleared automatically.
        makedirs(&dirname(&path));
        let _ = save_json(std::path::Path::new(&path), &serde_json::json!({"pid": 99999999i64, "since": 0.0, "cmd": "old"}));
        assert!(sandbox_busy_active(&name).is_none());
        assert!(!std::path::Path::new(&path).exists());
    }
}
