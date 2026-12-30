// /llm_harness/rust/crates/harness-core/src/engine/r3/extras.rs
// harness.py 19085-19354: agy's sandbox Allow rules, setup's optional tools (swarm hosts offer, the o menu, the full/minimal profile, setup_extras), Pygments, the system drive's free space, and installing / starting Docker.

use super::stubs::*;
use super::util::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use serde_json::{json, Map, Value};
use std::path::Path;
use std::process::Command;

/// The Antigravity adapter's allow_in: add rule to the allow list under keys in the JSON file path (with remove, take it out), keeping everything else and a backup. -> a line to print.
// Comment (workaround): Python loaded adapters/antigravity/install_antigravity_hooks.py and called its cli_allow; Rust cannot load a Python module, so this carries the adapter's allow_in, keys ("permissions",), label "Antigravity CLI"
pub fn agy_allow_in(path: &str, keys: &[&str], rule: &str, remove: bool, label: &str) -> String {
    let existed = Path::new(path).exists();
    let mut data = json!({});
    if existed {
        match std::fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string())) {
            Ok(v) if v.is_object() => data = v,
            Ok(_) => return format!("WARNING: {label}: {path} could not be read as JSON (not a JSON object); it was left untouched: add {rule} to its {}.allow yourself.", keys.join(".")),
            Err(e) => return format!("WARNING: {label}: {path} could not be read as JSON ({e}); it was left untouched: add {rule} to its {}.allow yourself.", keys.join(".")),
        }
    } else if remove {
        return String::new();
    }
    let mut perms = &data;
    let empty = json!({});
    for k in keys {
        perms = perms.get(*k).filter(|v| v.is_object()).unwrap_or(&empty);
    }
    let old: Vec<Value> = vget(perms, "allow").as_array().cloned().unwrap_or_default();
    let mut new: Vec<Value> = old.iter().filter(|r| **r != rule).cloned().collect();
    if !remove {
        new.push(json!(rule));
    }
    if existed && new == old {
        return if remove { String::new() } else { format!("{label}: the sandbox Allow rule {rule} is already in {path}.") };
    }
    if existed {
        let _ = std::fs::copy(path, format!("{path}.llm_harness-backup"));
    }
    let mut node = perms.clone();
    node["allow"] = json!(new);
    let mut chain: Vec<Value> = vec![data.clone()];
    for k in keys {
        let last = chain.last().unwrap().clone();
        chain.push(last.get(*k).filter(|v| v.is_object()).cloned().unwrap_or(json!({})));
    }
    for i in (0..keys.len()).rev() {
        let mut parent = chain[i].clone();
        parent[keys[i]] = node;
        node = parent;
    }
    let tmp = format!("{path}.tmp");
    let _ = std::fs::write(&tmp, format!("{}\n", dumps(&node, Some(2), false)));
    let _ = std::fs::rename(&tmp, path);
    if remove {
        return format!("{label}: the sandbox Allow rule {rule} was removed from {path}.");
    }
    format!("{label}: the sandbox Allow rule {rule} was added to {path}, so harness calls there reach the harness folder with the sandbox still on.")
}

/// Put the sandbox Allow rule for the harness folder, and for each folder in more, in the Antigravity CLI's settings.json. -> a line to print, or ''.
pub fn agy_allow_harness(more: &[String]) -> Option<String> {
    // Comment (decision): with the harness folder allowed, agy's sandbox still refused .git\llm_harness\state.lock inside the project (2026-12-13): the harness keeps a git project's state in its git folder, and commits write there too, so a worker's or a check's git folder gets its own rule. Whether a write_file rule opens a folder the sandbox protects is what the conformance check shows
    // Comment (decision): agy installed by setup failed its check with Errno 13 opening harness.py (2026-12-13): the adapter writes this rule only when the CLI's folder exists, and setup had registered the hooks before agy was installed
    let found = [install_source(), dirname(&SELF_PATH)].into_iter().any(|b| !b.is_empty() && isfile(&join(&[&b, "adapters", "antigravity", "install_antigravity_hooks.py"])));
    if !found {
        return Some("WARNING: the Antigravity adapter was not found, so agy's sandbox may refuse the harness folder".into());
    }
    let home = expand_home();
    let cli = join(&[&home, ".gemini", "antigravity-cli", "settings.json"]);
    makedirs(&dirname(&cli));
    let mut paths = vec![join(&[&home, ".llm_harness"])];
    paths.extend(more.iter().map(|m| abspath(m)));
    let notes: Vec<String> = paths.iter().map(|p| agy_allow_in(&cli, &["permissions"], &format!("write_file({})", p.replace('\\', "/")), false, "Antigravity CLI")).filter(|n| !n.is_empty() && !n.contains("is already in")).collect();
    Some(notes.join("\n  "))
}

/// Take the write_file rules of conformance checks' throwaway projects out of the Antigravity CLI's settings.json. -> how many were taken out.
pub fn agy_conformance_rules_drop() -> usize {
    // Comment (decision): the owner, 2026-12-13: each agy check added a rule for its throwaway git folder and they piled up; a check now removes them when it ends, and before it starts, which also clears ones left by a check that stopped early
    let cli = join(&[&expand_home(), ".gemini", "antigravity-cli", "settings.json"]);
    let mut data = load_json(Path::new(&cli), Value::Null);
    let Some(allow) = data.get("permissions").filter(|p| p.is_object()).and_then(|p| p.get("allow")).and_then(|a| a.as_array()).cloned() else { return 0 };
    let keep: Vec<Value> = allow.iter().filter(|r| !r.as_str().map(|s| s.starts_with("write_file(") && s.contains("/tonly-conformance-")).unwrap_or(false)).cloned().collect();
    if keep.len() == allow.len() {
        return 0;
    }
    data["permissions"]["allow"] = json!(keep);
    if save_json(Path::new(&cli), &data).is_err() {
        return 0;
    }
    allow.len() - keep.len()
}

/// Setup's and each update's step for the swarm's hosts: shows each host's verdict and offers to set up those not ready.
pub fn offer_swarm_hosts(force: bool) {
    // Comment (decision): the owner, 2026-12-12: an update should go through the hosts too, so this is no longer asked once; remembering the declined set keeps a host the user never wants from being offered at every update
    if env("LLM_SKIP_CLAUDE").as_deref() == Some("1") || !setup_interactive() {
        return;
    }
    let results = load_json(Path::new(&conformance_path()), json!({}));
    let verdict = |h: &str| { let v = vget(vget(&results, h), "verdict"); if truthy(v) { py_str(v) } else { "not checked".to_string() } };
    println!("  swarm hosts: {}", CONFORMANCE_HOSTS.keys().map(|h| format!("{h} {}", verdict(h))).collect::<Vec<_>>().join(", "));
    let todo: Vec<String> = CONFORMANCE_HOSTS.keys().filter(|h| verdict(h) != "PASS").cloned().collect();
    if todo.is_empty() {
        return;
    }
    let mark = join(&[&home_dir(), "swarm_hosts_asked.json"]);
    let rec = load_json(Path::new(&mark), json!({}));
    let mut declined = strs(vget(&rec, "declined"));
    declined.sort();
    let mut sorted_todo = todo.clone();
    sorted_todo.sort();
    if !force && declined == sorted_todo {
        println!("  (you declined setting these up; the menu's o or --swarm-hosts does it any time)");
        return;
    }
    if !setup_ask(&format!("Set up the swarm hosts not ready yet ({}) now? A missing program is offered for install, then signed in and checked; a check takes a minute or two per program.", todo.join(", "))) {
        makedirs(&home_dir());
        let _ = save_json(Path::new(&mark), &json!({"declined": sorted_todo, "at": now()}));
        println!("  (not offered again until that list changes; the menu's o or --swarm-hosts does it any time)");
        return;
    }
    swarm_hosts_setup(Some(&todo), false);
}

/// The menu's o: shows the install profile and lets the user switch between full and minimal, then runs the optional-tools step again with its earlier answers forgotten.
pub fn setup_tools_menu() -> Option<String> {
    // Comment (decision): the owner, 2026-12-12: once installed there was no way back to the full or minimal choice, which a fresh install asks only once
    let mark = join(&[&home_dir(), "setup_profile.json"]);
    let rec = load_json(Path::new(&mark), Value::Null);
    let mut cur = vget(&rec, "profile").as_str().filter(|p| *p == "full" || *p == "minimal").map(String::from);
    println!("  Optional tools: Docker Desktop (the sandbox trusted chats test in), the AI command-line programs swarm workers run ({}) and Pygments (code colours in the desk tab).", CONFORMANCE_HOSTS.keys().cloned().collect::<Vec<_>>().join(", "));
    println!("  install profile now: {}", cur.clone().unwrap_or_else(|| "from before the full or minimal choice: Docker and the Claude Code offer at each setup".into()));
    let ans = ask_line("  f = full (install them all now), m = minimal (offer each one when first needed), Enter = keep it: ")?;
    let a = ans.trim().to_lowercase();
    if a.starts_with('f') || a.starts_with('m') {
        let p = if a.starts_with('f') { "full" } else { "minimal" };
        cur = Some(p.to_string());
        makedirs(&home_dir());
        let _ = save_json(Path::new(&mark), &json!({"profile": p, "at": now()}));
        println!("  install profile: {p} (updates follow it)");
    }
    for name in ["claude_cli_asked.json", "swarm_hosts_asked.json"] {
        let _ = std::fs::remove_file(join(&[&home_dir(), name]));
    }
    if setup_extras() == "minimal" {
        offer_swarm_hosts(true);
    }
    cur
}

#[cfg(test)]
pub static TEST_SETUP_PROFILE_INPUT: std::sync::Mutex<Option<Box<dyn FnMut() -> String + Send>>> = std::sync::Mutex::new(None);
#[cfg(test)]
pub static TEST_ENSURE_DOCKER: std::sync::Mutex<Option<Box<dyn FnMut(f64) -> Option<String> + Send>>> = std::sync::Mutex::new(None);
#[cfg(test)]
pub static TEST_OFFER_CLAUDE_CLI: std::sync::Mutex<Option<Box<dyn FnMut(bool) + Send>>> = std::sync::Mutex::new(None);
#[cfg(test)]
pub static TEST_OFFER_SWARM_HOSTS: std::sync::Mutex<Option<Box<dyn FnMut(bool) + Send>>> = std::sync::Mutex::new(None);
#[cfg(test)]
pub static TEST_PYGMENTS_READY: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);
#[cfg(test)]
pub static TEST_PYGMENTS_INSTALL: std::sync::Mutex<Option<Box<dyn FnMut() -> String + Send>>> = std::sync::Mutex::new(None);

/// How setup treats the optional tools: "full", "minimal", or "existing" (an install from before this choice, or no one to ask). A fresh install asks once and remembers the answer.
pub fn setup_profile() -> String {
    // Comment (decision): the owner wanted a fresh install to choose between installing the whole suite now and installing each tool on first need, and the update flow left as it was (2026-12-10)
    let mark = join(&[&home_dir(), "setup_profile.json"]);
    let rec = load_json(Path::new(&mark), Value::Null);
    if let Some(p) = vget(&rec, "profile").as_str().filter(|p| *p == "full" || *p == "minimal") {
        return p.to_string();
    }
    if ["harness.py", "workflow_commands.txt"].iter().any(|f| Path::new(&join(&[&home_dir(), f])).exists()) || !setup_interactive() {
        return "existing".into();
    }
    let answer = {
        #[cfg(test)]
        let hooked = TEST_SETUP_PROFILE_INPUT.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(|f| f().trim().to_lowercase());
        #[cfg(not(test))]
        let hooked: Option<String> = None;
        if let Some(a) = hooked {
            a
        } else {
            print!("  Optional tools: Docker Desktop (the sandbox trusted chats test in), the Claude Code command-line program (swarm workers, conformance runs) and Pygments (code colours in the desk tab).\n  f = install them all now (full), m = offer each one only when something first needs it (minimal) [f/M] ");
            let mut line = String::new();
            match std::io::stdin().read_line(&mut line) { Ok(0) | Err(_) => String::new(), Ok(_) => line.trim().to_lowercase() }
        }
    };
    let profile = if answer.starts_with('f') { "full" } else { "minimal" };
    makedirs(&home_dir());
    let _ = save_json(Path::new(&mark), &json!({"profile": profile, "at": now()}));
    profile.into()
}

/// Setup's optional-tools step, run by run.cmd and run.sh: by setup_profile, everything now (full), nothing until first needed (minimal), or Docker and the Claude Code offer as before (existing).
pub fn setup_extras() -> String {
    let profile = setup_profile();
    if profile == "minimal" {
        crate::engine::common::print("  minimal install: Docker Desktop is offered when you first trust a chat with a sandbox, the Claude Code program when a conformance run needs it, and Pygments when the desk tab first opens");
        return profile;
    }
    let docker_warn = {
        #[cfg(test)]
        let h = TEST_ENSURE_DOCKER.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(|f| f(180.0));
        #[cfg(not(test))]
        let h: Option<Option<String>> = None;
        match h { Some(r) => r, None => ensure_docker(180.0) }
    };
    if let Some(w) = docker_warn {
        crate::engine::common::print(&format!("WARNING: {w} (the --sandbox option and its tests need Docker)"));
    }
    #[cfg(test)]
    let claude_hooked = TEST_OFFER_CLAUDE_CLI.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(|f| f(profile == "full")).is_some();
    #[cfg(not(test))]
    let claude_hooked = false;
    if !claude_hooked {
        offer_claude_cli(profile == "full");
    }
    #[cfg(test)]
    let swarm_hooked = TEST_OFFER_SWARM_HOSTS.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(|f| f(false)).is_some();
    #[cfg(not(test))]
    let swarm_hooked = false;
    if !swarm_hooked {
        offer_swarm_hosts(false);
    }
    let pyg_ready = {
        #[cfg(test)]
        let h = *TEST_PYGMENTS_READY.lock().unwrap_or_else(|e| e.into_inner());
        #[cfg(not(test))]
        let h: Option<bool> = None;
        h.unwrap_or_else(pygments_ready)
    };
    if profile == "full" && setup_interactive() && !pyg_ready {
        let err = {
            #[cfg(test)]
            let h = TEST_PYGMENTS_INSTALL.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(|f| f());
            #[cfg(not(test))]
            let h: Option<String> = None;
            h.unwrap_or_else(pygments_install)
        };
        if !err.is_empty() {
            crate::engine::common::print(&format!("  WARNING: Pygments was not installed ({err}); the desk tab uses its simpler colours and offers it again"));
        }
    }
    profile
}

/// The Python the harness's Python-side tools run in: python3, else python, on PATH.
// Comment (workaround): Python asked its own interpreter; the Rust program has none, so Pygments is looked for in the Python on PATH
fn python_exe() -> Option<String> {
    which("python3").or_else(|| which("python"))
}

/// True when Pygments imports in the Python on PATH (the desk tab colours code with it).
pub fn pygments_ready() -> bool {
    let Some(py) = python_exe() else { return false };
    let mut c = Command::new(py);
    c.args(["-c", "import pygments"]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    run_timeout(&mut c, 60.0).map(|(s, _)| s.success()).unwrap_or(false)
}

/// Install Pygments with pip, for the user unless it runs in a virtual environment. -> '' when it imports now, or why it is still missing.
pub fn pygments_install() -> String {
    let Some(py) = python_exe() else { return "no python on PATH".into() };
    let mut cmd: Vec<String> = [py.as_str(), "-m", "pip", "install", "--disable-pip-version-check", "pygments"].iter().map(|s| s.to_string()).collect();
    // Comment (workaround): Python compared sys.prefix with sys.base_prefix; from outside the interpreter a virtual environment shows as VIRTUAL_ENV
    if env("VIRTUAL_ENV").map(|v| v.is_empty()).unwrap_or(true) {
        cmd.insert(4, "--user".into());
    }
    println!("  installing Pygments with pip (the desk tab colours code with it)...");
    match Command::new(&cmd[0]).args(&cmd[1..]).status() {
        Err(e) => return py_oserror(&e, &cmd[0]),
        Ok(s) if !s.success() => return format!("pip exited with {}", s.code().map(|c| c.to_string()).unwrap_or_else(|| "None".into())),
        Ok(_) => {}
    }
    if pygments_ready() { String::new() } else { "pip finished, but Pygments does not import in this Python yet".into() }
}

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod sv {
    #[repr(C)]
    pub struct Statvfs {
        pub f_bsize: u64,
        pub f_frsize: u64,
        pub f_blocks: u64,
        pub f_bfree: u64,
        pub f_bavail: u64,
        pub f_files: u64,
        pub f_ffree: u64,
        pub f_favail: u64,
        pub f_fsid: u64,
        pub f_flag: u64,
        pub f_namemax: u64,
        pub spare: [i32; 6],
    }
    extern "C" {
        pub fn statvfs(path: *const std::os::raw::c_char, buf: *mut Statvfs) -> i32;
    }
}

#[cfg(windows)]
mod dk {
    #[link(name = "kernel32")]
    extern "system" {
        pub fn GetDiskFreeSpaceExW(path: *const u16, avail: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    }
}

/// Warn in every footer once free space on the system/Docker drive or workspace drive drops to or below 0.8 GiB, before 0-byte disk exhaustion deadlocks Terminal-Only.
pub const LOW_DISK_WARN_BYTES: f64 = 0.8 * (1u64 << 30) as f64;

/// A build or an install starts only with this much free on each drive it may fill.
// Comment (decision): 2026-12-29: E: had 970 MB left, above the warning line, when an install and a test build started; 8.6 MB remained, tests failed without a cause and Docker Desktop did not start again
pub const BUILD_MIN_BYTES: f64 = 2.0 * (1u64 << 30) as f64;

/// Free bytes available on the volume holding `path`; None when it cannot be read.
// Comment (workaround): std has no disk_usage; statvfs (Linux) and GetDiskFreeSpaceExW (Windows) are reached by FFI, and other systems answer None
pub fn path_disk_free(path: &str) -> Option<f64> {
    #[cfg(windows)]
    unsafe {
        let w: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let (mut a, mut t, mut f) = (0u64, 0u64, 0u64);
        return if dk::GetDiskFreeSpaceExW(w.as_ptr(), &mut a, &mut t, &mut f) != 0 { Some(a as f64) } else { None };
    }
    #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
    unsafe {
        let mut s: sv::Statvfs = std::mem::zeroed();
        let Ok(p) = std::ffi::CString::new(path) else { return None };
        return if sv::statvfs(p.as_ptr(), &mut s) == 0 { Some((s.f_bavail * s.f_frsize) as f64) } else { None };
    }
    #[allow(unreachable_code)]
    {
        let _ = path;
        None
    }
}

/// Tests: the free bytes the system drive is said to have.
#[cfg(test)]
pub static TEST_DISK_FREE: std::sync::Mutex<Option<f64>> = std::sync::Mutex::new(None);

/// Free bytes on the system drive, where Docker Desktop installs and its installer unpacks; None when it cannot be read.
pub fn docker_disk_free() -> Option<f64> {
    #[cfg(test)]
    if let Some(free) = *TEST_DISK_FREE.lock().unwrap_or_else(|e| e.into_inner()) {
        return Some(free);
    }
    #[cfg(windows)]
    {
        let root = format!("{}\\", env("SystemDrive").filter(|v| !v.is_empty()).unwrap_or_else(|| "C:".into()));
        return path_disk_free(&root);
    }
    #[cfg(not(windows))]
    {
        path_disk_free("/")
    }
}

/// Format a byte count into a human-readable GB / MB / KB string for low-disk warnings.
pub fn format_disk_bytes(bytes: f64) -> String {
    let b = bytes.max(0.0);
    let gib = (1u64 << 30) as f64;
    let mib = (1u64 << 20) as f64;
    let kib = 1024.0;
    if b >= 0.1 * gib {
        format!("{:.2} GB", b / gib)
    } else if b >= mib {
        format!("{:.1} MB", b / mib)
    } else {
        format!("{} KB", (b / kib).round() as u64)
    }
}

/// Build the `=== LOW DISK SPACE: ... ===` banner when any checked volume has <= 0.8 GB free.
pub fn low_disk_warning_line(entries: &[(&str, f64)]) -> Option<String> {
    let low: Vec<String> = entries
        .iter()
        .filter(|(_, free)| *free >= 0.0 && *free <= LOW_DISK_WARN_BYTES)
        .map(|(label, free)| format!("{label}: {} free", format_disk_bytes(*free)))
        .collect();
    if low.is_empty() {
        return None;
    }
    Some(format!(
        "=== LOW DISK SPACE ({}; threshold: 0.8 GB): pause heavy builds/Docker/cargo runs and plan cleanup (e.g. docker system prune, cargo clean, temp files) before disk exhaustion deadlocks Terminal-Only ===",
        low.join(", ")
    ))
}

/// Check the system/Docker drive and current workspace drive (read-only syscall) and return a warning banner if either is <= 0.8 GB free.
pub fn check_low_disk_warning() -> Option<String> {
    let checked = drives_free();
    let refs: Vec<(&str, f64)> = checked.iter().map(|(l, f)| (l.as_str(), *f)).collect();
    low_disk_warning_line(&refs)
}

/// True for a command that builds or installs, so it writes a lot: the program stands where a command starts, past variables, time and timeout.
pub fn heavy_build(cmd: &str) -> bool {
    static RX: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?m)(?:^|[;&|(])\s*(?:(?:\w+=\S*|time|timeout\s+\S+|sudo|env)\s+)*(?:cargo\s+(?:\+\S+\s+)?(?:build|test|run|check|clippy|install|bench|doc|fetch|b|t|r|c)\b|(?:npm|pnpm|yarn)\s+(?:ci|i|install|add|run\s+build|build)\b|docker\s+(?:build|pull|compose\s+(?:up|build)|buildx)\b|dotnet\s+(?:build|publish|restore|test|run)\b|go\s+(?:build|test|install)\b|pip3?\s+install\b|flutter\s+(?:build|pub)\b|(?:\./)?(?:gradlew?|mvnw?)\s|cmake\s+--build\b|make\b|msbuild\b|(?:cmd(?:\.exe)?\s+/c\s+)?(?:\.\\)?run\.cmd\s+--install-only\b|sh\s+(?:\./)?run\.sh\s+--install-only\b)").unwrap()
    });
    RX.is_match(cmd)
}

/// Build folders under `root` (up to three levels down) that a build makes again, largest first: node_modules, and folders marked with a CACHEDIR.TAG as cargo's target is; measured for at most two seconds.
pub fn build_folders(root: &std::path::Path) -> Vec<(String, f64)> {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(2);
    fn size(dir: &std::path::Path, end: std::time::Instant) -> f64 {
        let Ok(rd) = std::fs::read_dir(dir) else { return 0.0 };
        let mut sum = 0.0;
        for e in rd.flatten() {
            if std::time::Instant::now() >= end {
                break;
            }
            // Comment (constraint): a link's own type is asked, so a linked folder outside the project is not counted
            match e.file_type() {
                Ok(t) if t.is_dir() => sum += size(&e.path(), end),
                Ok(t) if t.is_file() => sum += e.metadata().map_or(0.0, |m| m.len() as f64),
                _ => {}
            }
        }
        sum
    }
    fn walk(dir: &std::path::Path, depth: usize, found: &mut Vec<std::path::PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
            let (p, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
            if name == "node_modules" || p.join("CACHEDIR.TAG").is_file() {
                found.push(p);
            } else if depth > 1 && !name.starts_with('.') {
                walk(&p, depth - 1, found);
            }
        }
    }
    let mut found = vec![];
    walk(root, 3, &mut found);
    let mut out: Vec<(String, f64)> = found.iter().map(|p| (p.to_string_lossy().replace('\\', "/"), size(p, end))).filter(|(_, s)| *s > 0.0).collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out
}

/// Why a build must not start now, or None: a drive has less than BUILD_MIN_BYTES left, and what could be cleared.
pub fn build_refusal(cmd: &str, entries: &[(String, f64)], root: &std::path::Path) -> Option<String> {
    let low: Vec<String> = entries.iter().filter(|(_, f)| *f >= 0.0 && *f < BUILD_MIN_BYTES).map(|(l, f)| format!("{l} has {} left", format_disk_bytes(*f))).collect();
    if low.is_empty() || !heavy_build(cmd) {
        return None;
    }
    let dirs: Vec<String> = build_folders(root).iter().take(3).map(|(p, s)| format!("{p} ({} or more)", format_disk_bytes(*s))).collect();
    let clear = if dirs.is_empty() { "no build folder of this project was found to clear".to_string() } else { format!("a build makes these again, so they can be cleared: {}", dirs.join(", ")) };
    Some(format!("{}, a build needs 2 GB free and could fill it, which breaks Docker's own data disk and the sandbox with it; {clear}; old builds in the sandbox's /tmp count too", low.join(", ")))
}

/// Free bytes of the system drive and of the current folder's drive, each with its label; LLM_HARNESS_DISK_FREE=<bytes> stands in for both, for the tests.
pub fn drives_free() -> Vec<(String, f64)> {
    if let Some(f) = env("LLM_HARNESS_DISK_FREE").and_then(|v| v.trim().parse::<f64>().ok()) {
        return vec![("the test drive".into(), f)];
    }
    let mut checked: Vec<(String, f64)> = Vec::new();
    #[cfg(windows)]
    let sys_label = format!("{}\\", env("SystemDrive").filter(|v| !v.is_empty()).unwrap_or_else(|| "C:".into()));
    #[cfg(not(windows))]
    let sys_label = "/".to_string();
    if let Some(f) = path_disk_free(&sys_label) {
        checked.push((sys_label.clone(), f));
    }
    if let Ok(cwd) = std::env::current_dir() {
        let ws = cwd.to_string_lossy().into_owned();
        #[cfg(windows)]
        let ws_label = {
            let b = ws.as_bytes();
            if b.len() >= 2 && b[1] == b':' { format!("{}\\", &ws[..2]) } else { ws.clone() }
        };
        #[cfg(not(windows))]
        let ws_label = ws.clone();
        let same = ws_label.eq_ignore_ascii_case(&sys_label);
        if !same {
            if let Some(f) = path_disk_free(&ws_label) {
                checked.push((ws_label, f));
            }
        }
    }
    checked
}

/// Docker for --sandbox and its tests, at setup: Docker Desktop installed when docker is missing and started when it does not answer -> None, or why Docker is still not usable.
pub fn ensure_docker(wait: f64) -> Option<String> {
    // Comment (decision): the owner wants setup to install Docker Desktop and start it, so --sandbox and the sandbox tests (agent_restrict_test) run instead of skipping; only those need Docker, so every failure is a warning, never a failed setup; LLM_SKIP_DOCKER=1 skips it, so tests that run setup (and the test runner) never download or start Docker
    // Comment (constraint): never skipped for LLM_HARNESS_INSTALLING: on an installed machine run.cmd and run.sh always go through the installed harness, which runs setup with that flag, so skipping it skipped Docker on every run but the very first install (seen at CRG-569)
    if env("LLM_SKIP_DOCKER").as_deref() == Some("1") {
        return None;
    }
    // Comment (decision): only a person at a terminal (run.cmd or run.sh by hand, the menu's update) gets the install and the start: --install-only is how chats install after a commit, and an installer window or a three-minute wait there interrupts the user's auto-shell work (owner, 2026-12-06)
    if !setup_interactive() {
        return None;
    }
    if !docker_installed() {
        let how = if cfg!(windows) || cfg!(target_os = "macos") { "install Docker Desktop from https://www.docker.com/products/docker-desktop/" } else { "install Docker Engine with the system's package manager (https://docs.docker.com/engine/install/)" };
        // Comment (decision): a failed install is remembered and the next setup run asks before trying again, since each try downloads Docker Desktop again (about 4 minutes); setup gets here only with a person at the terminal (setup_interactive), who can answer, so a fixed 7-day wait only blocked an owner who had freed the disk space (2026-12-06)
        let mark = join(&[&home_dir(), "docker_install_failed.json"]);
        let last = load_json(Path::new(&mark), Value::Null);
        if truthy(&last) {
            let when = strftime("%Y-%m-%d %H:%M", &localtime(py_float(vget(&last, "at"))));
            // Comment (workaround): at a console input() writes its prompt to stderr, and run.cmd and run.sh send setup's stderr to nul, so the question was invisible and setup seemed to hang (seen 2026-12-06); the prompt goes to stdout
            print!("  Setup's last try to install Docker Desktop failed ({when}, exit code {}). Try again now? [y/N] ", py_str(vget(&last, "code")));
            let mut line = String::new();
            let again = matches!(std::io::stdin().read_line(&mut line), Ok(n) if n > 0) && line.trim().to_lowercase() == "y";
            if !again {
                return Some(format!("Docker is not installed: the last install failed ({when}, exit code {}); answer y when setup asks, or {how}", py_str(vget(&last, "code"))));
            }
        }
        let mut code: Option<i64> = None;
        if cfg!(windows) && which("winget").is_some() {
            let free = docker_disk_free();
            // Comment (constraint): Docker Desktop's installer needs about 3.3 GB free on the system drive plus room to unpack, checks only after the 4-minute download, then exits with code 8 (seen 2026-12-06 with 1 GB free, in AppData\Local\Docker\log\host\Docker%20Desktop%20Installer.exe.log), so setup checks first
            if let Some(f) = free.filter(|f| *f < 5.0 * (1u64 << 30) as f64) {
                return Some(format!("Docker is not installed: Docker Desktop needs about 5 GB free on {} (its installer needs 3.3 GB plus room to unpack and the download) and only {:.1} GB is free; free some space and run setup again", env("SystemDrive").filter(|v| !v.is_empty()).unwrap_or_else(|| "C:".into()), f / (1u64 << 30) as f64));
            }
            println!("  Docker is not installed: installing Docker Desktop with winget (Docker.DockerDesktop). After a large download Docker's own setup window opens: follow it, and say Yes when Windows asks for administrator rights...");
            // Comment (decision): --interactive, not --silent: the silent install failed with exit code 8, no Windows prompt and no Docker log (CRG-573), saying nothing about why, and it accepted Docker's terms unseen; Docker's own window shows its steps, terms and errors
            // Comment (constraint): Docker's installer ends by offering to restart Windows; a restart then cuts setup off before it installs the harness (the owner, 2026-12-07), so setup says first to close the installer and restart afterwards
            println!("  When Docker's installer finishes it offers to restart Windows: choose Close, let this setup finish, then restart Windows. (If Windows restarts anyway, run run.cmd again afterwards to finish the setup.)");
            code = Command::new("winget").args(["install", "--id", "Docker.DockerDesktop", "-e", "--source", "winget", "--interactive", "--accept-package-agreements", "--accept-source-agreements"]).status().ok().and_then(|s| s.code()).map(|c| c as i64);
            // Comment (decision): winget keeps Docker Desktop's installer (about 600 MB) in %TEMP%\WinGet after the install, and Docker Desktop is short of disk space exactly there; the owner wants installation files deleted afterwards, success or not
            let wg = join(&[&env("TEMP").unwrap_or_default(), "WinGet"]);
            if let Ok(rd) = std::fs::read_dir(&wg) {
                for e in rd.flatten() {
                    if e.file_name().to_string_lossy().starts_with("Docker.DockerDesktop") {
                        let _ = std::fs::remove_dir_all(e.path());
                    }
                }
            }
            // Comment (workaround): the installer adds Docker's folder to the system PATH, which this process does not see, so it is added here for the start below
            if let Some(d) = docker_bin_dir() {
                std::env::set_var("PATH", format!("{d};{}", env("PATH").unwrap_or_default()));
            }
        } else if cfg!(target_os = "macos") && which("brew").is_some() {
            println!("  Docker is not installed: installing Docker Desktop with Homebrew (brew install --cask docker)...");
            code = Command::new("brew").args(["install", "--cask", "docker"]).status().ok().and_then(|s| s.code()).map(|c| c as i64);
        }
        if !docker_installed() {
            let Some(c) = code else { return Some(format!("Docker is not installed and could not be installed automatically: {how}")) };
            makedirs(&home_dir());
            let _ = std::fs::write(&mark, json!({"at": now(), "code": c}).to_string());
            let shown = if (0..65536).contains(&c) { c.to_string() } else { format!("0x{:X} (winget's code for a failed installer)", (c as u32) & 0xFFFFFFFF) };
            return Some(format!("Docker is not installed: the Docker Desktop installer ended with exit code {shown}, and the next setup run asks before trying again; or {how}"));
        }
        let _ = std::fs::remove_file(&mark);
        println!("  Docker installed: {}", which("docker").unwrap_or_else(|| "None".into()));
        // Comment (workaround): starting Docker Desktop before the restart its installer asks for left its storage read-only, and the first sandbox failed with "read-only file system" until Windows restarted (seen 2026-12-07); after the restart, switching trust on starts Docker Desktop by itself
        if cfg!(windows) {
            println!("  RESTART NEEDED: restart Windows before using Docker: its setup finishes at the restart, and starting it earlier leaves Docker's storage read-only. After the restart, switching trust on starts Docker Desktop by itself.");
            return None;
        }
    }
    let (up, why) = docker_up(wait);
    if up {
        return None;
    }
    Some(format!("Docker is installed but not running ({why}): {}", if cfg!(windows) { "start Docker Desktop; its first start may ask you to accept its terms, install WSL or restart Windows" } else if cfg!(target_os = "macos") { "start Docker Desktop" } else { "start it with sudo systemctl start docker" }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extras_bits() {
        let d = std::env::temp_dir().join(format!("r3agy-{}", uuid4_hex()));
        crate::storage::make_dirs(&d).unwrap();
        let p = d.join("settings.json").to_string_lossy().into_owned();
        std::fs::write(&p, "{\"permissions\": {\"allow\": [\"x\"]}, \"other\": 1}").unwrap();
        let line = agy_allow_in(&p, &["permissions"], "write_file(/h)", false, "Antigravity CLI");
        assert!(line.contains("was added to"));
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(v["permissions"]["allow"], json!(["x", "write_file(/h)"]));
        assert_eq!(v["other"], 1);
        assert!(agy_allow_in(&p, &["permissions"], "write_file(/h)", false, "Antigravity CLI").contains("is already in"));
        assert!(Path::new(&format!("{p}.llm_harness-backup")).exists());
        assert_eq!(agy_allow_in(&d.join("none.json").to_string_lossy(), &["permissions"], "r", true, "L"), "");
        std::fs::write(&p, "[1]").unwrap();
        assert!(agy_allow_in(&p, &["permissions"], "r", false, "L").contains("not a JSON object"));
        let _ = std::fs::remove_dir_all(&d);
        assert!(docker_disk_free().map(|f| f > 0.0).unwrap_or(true));
        let gib = (1u64 << 30) as f64;
        for c in ["cargo build -q", "(cd rust; CARGO_TARGET_DIR=/tmp/tb cargo build -q)", "cd x && timeout 60 cargo test", "npm ci", "docker compose up -d", "make"] {
            assert!(heavy_build(c), "{c}");
        }
        for c in ["cargo clean", "rm -rf target", "grep -n 'cargo build' README.md", "python3 -m pytest", "npm run lint", "cat makefile"] {
            assert!(!heavy_build(c), "{c}");
        }
        let root = std::env::temp_dir().join(format!("low-disk-{}", std::process::id()));
        std::fs::create_dir_all(root.join("rust/target")).unwrap();
        std::fs::write(root.join("rust/target/CACHEDIR.TAG"), "Signature: 8a477f597d28d172789f06886806bc55").unwrap();
        let why = build_refusal("cargo build", &[("E:\\".into(), 0.3 * gib)], &root).unwrap();
        assert!(why.contains("0.30 GB left") && why.contains("rust/target ("), "{why}");
        assert!(build_refusal("cargo build", &[("E:\\".into(), 2.0 * gib)], &root).is_none(), "enough space");
        assert!(build_refusal("ls", &[("E:\\".into(), 0.3 * gib)], &root).is_none(), "not a build");
        for c in ["cargo test", r"cmd.exe /c .\run.cmd --install-only", "sh run.sh --install-only"] {
            let why = build_refusal(c, &[("E:\\".into(), 970.0 * 1048576.0)], &root).unwrap_or_else(|| panic!("{c} starts with 970 MB left"));
            assert!(why.contains("0.95 GB left") && why.contains("2 GB"), "{why}");
        }
        std::fs::remove_dir_all(&root).unwrap();
        assert!(low_disk_warning_line(&[("C:\\", 2.0 * gib)]).is_none());
        let w1 = low_disk_warning_line(&[("C:\\", 0.72 * gib)]).unwrap();
        assert!(w1.contains("LOW DISK SPACE") && w1.contains("0.72 GB") && w1.contains("0.8 GB"), "{w1}");
        let w2 = low_disk_warning_line(&[("C:\\", 8.0 * 1024.0), ("D:\\", 50.0 * 1048576.0)]).unwrap();
        assert!(w2.contains("8 KB") && w2.contains("50.0 MB"), "{w2}");
    }
}
