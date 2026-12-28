// /llm_harness/rust/crates/harness-core/src/engine/r3/hostsetup.rs
// harness.py 18872-19083: finding a host's command-line program, adding a folder to the Windows user PATH, the optional Claude Code install, and --swarm-hosts (install, sign in and check every swarm host).

use super::stubs::*;
use super::util::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use serde_json::{json, Map, Value};
use std::path::Path;
use std::process::Command;

/// A host's command-line program: on PATH, else in ~/.local/bin (and on Windows the agy, Codex and npm folders). -> its path, or None.
pub fn host_cli_path(name: &str) -> Option<String> {
    if let Some(exe) = which(name) {
        return Some(exe);
    }
    // Comment (workaround): Claude Code's Windows installer put claude.exe in %USERPROFILE%\.local\bin and left that folder off PATH (the owner's install of 2.1.339, 2026-12-08), so --conformance said NOT INSTALLED for an installed program
    let mut dirs = vec![join(&[&expand_home(), ".local", "bin"])];
    // Comment (constraint): the agy and Codex installers add their folders to the user's PATH, which this already running setup does not see, and npm's global shims sit in %APPDATA%\npm (docs as relayed by the user, 2026-12-12)
    if cfg!(windows) {
        let (local, roaming) = (env("LOCALAPPDATA").unwrap_or_default(), env("APPDATA").unwrap_or_default());
        if !local.is_empty() {
            dirs.push(join(&[&local, "agy", "bin"]));
            dirs.push(join(&[&local, "Programs", "OpenAI", "Codex", "bin"]));
        }
        if !roaming.is_empty() {
            dirs.push(join(&[&roaming, "npm"]));
        }
    }
    for d in dirs {
        let names: Vec<String> = if cfg!(windows) { vec![format!("{name}.exe"), format!("{name}.cmd"), name.to_string()] } else { vec![name.to_string()] };
        for n in names {
            let p = join(&[&d, &n]);
            if isfile(&p) {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    #[link(name = "advapi32")]
    extern "system" {
        pub fn RegOpenKeyExW(key: isize, sub: *const u16, opts: u32, sam: u32, out: *mut isize) -> i32;
        pub fn RegQueryValueExW(key: isize, name: *const u16, res: *mut u32, kind: *mut u32, data: *mut u8, len: *mut u32) -> i32;
        pub fn RegSetValueExW(key: isize, name: *const u16, res: u32, kind: u32, data: *const u8, len: u32) -> i32;
        pub fn RegCloseKey(key: isize) -> i32;
    }
    #[link(name = "user32")]
    extern "system" {
        pub fn SendMessageTimeoutW(hwnd: isize, msg: u32, w: usize, l: *const u16, flags: u32, timeout: u32, result: *mut usize) -> isize;
    }
    pub fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
    pub const _VOID: Option<*const c_void> = None;
}

/// os.path.expandvars for %VAR% (Windows) and $VAR / ${VAR}: unknown names stay as they are.
fn expandvars(p: &str) -> String {
    let re = regex::Regex::new(r"%([^%]+)%|\$\{([^}]+)\}|\$(\w+)").unwrap();
    re.replace_all(p, |c: &regex::Captures| {
        let k = c.get(1).or(c.get(2)).or(c.get(3)).map(|m| m.as_str()).unwrap_or("");
        env(k).unwrap_or_else(|| c[0].to_string())
    })
    .into_owned()
}

/// Windows: the folder appended to the user's own Path (HKCU\Environment) unless it is there, keeping the value's type so %VAR% entries still expand, and open programs told. -> None, or why not.
pub fn user_path_add(d: &str) -> Option<String> {
    let same = |a: &str| normcase(&abspath(a));
    #[cfg(windows)]
    unsafe {
        let mut key: isize = 0;
        let rc = win::RegOpenKeyExW(0x80000001u32 as i32 as isize, win::wide("Environment").as_ptr(), 0, 0x20019 | 0x0002, &mut key);
        if rc != 0 {
            return Some(format!("[WinError {rc}] could not open HKCU\\Environment"));
        }
        let name = win::wide("Path");
        let (mut kind, mut len) = (0u32, 0u32);
        let rc = win::RegQueryValueExW(key, name.as_ptr(), std::ptr::null_mut(), &mut kind, std::ptr::null_mut(), &mut len);
        let old = if rc == 2 {
            kind = 2;
            String::new()
        } else if rc != 0 {
            win::RegCloseKey(key);
            return Some(format!("[WinError {rc}] could not read the user Path"));
        } else {
            let mut buf = vec![0u16; (len as usize / 2) + 1];
            let mut l2 = len;
            win::RegQueryValueExW(key, name.as_ptr(), std::ptr::null_mut(), &mut kind, buf.as_mut_ptr() as *mut u8, &mut l2);
            String::from_utf16_lossy(&buf).trim_end_matches('\0').to_string()
        };
        let parts: Vec<String> = old.split(';').filter(|p| !p.trim().is_empty()).map(String::from).collect();
        if !parts.iter().any(|p| same(&expandvars(p)) == same(d)) {
            let mut all = parts.clone();
            all.push(d.to_string());
            let v = win::wide(&all.join(";"));
            let rc = win::RegSetValueExW(key, name.as_ptr(), 0, kind, v.as_ptr() as *const u8, (v.len() * 2) as u32);
            if rc != 0 {
                win::RegCloseKey(key);
                return Some(format!("[WinError {rc}] could not write the user Path"));
            }
        }
        win::RegCloseKey(key);
        // Comment (decision): the registry value is written here rather than with setx, which cuts PATH at 1024 characters; the WM_SETTINGCHANGE broadcast lets terminals opened afterwards see the folder
        let mut res: usize = 0;
        win::SendMessageTimeoutW(0xFFFF, 0x001A, 0, win::wide("Environment").as_ptr(), 0x0002, 5000, &mut res);
        return None;
    }
    #[cfg(not(windows))]
    {
        let _ = (same(d), expandvars(d));
        Some("No module named 'winreg'".into())
    }
}

// Comment (constraint): the Windows command is the one the owner ran to install Claude Code 2.1.339 (2026-12-08); the macOS and Linux one is the documented install.sh, not yet run here
pub fn CLAUDE_CLI_INSTALL() -> Vec<String> {
    let v: &[&str] = if cfg!(windows) { &["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", "irm https://claude.ai/install.ps1 | iex"] } else { &["bash", "-c", "curl -fsSL https://claude.ai/install.sh | bash"] };
    v.iter().map(|s| s.to_string()).collect()
}

#[cfg(test)]
pub type RunHereHook = Box<dyn FnMut(&[String]) -> String + Send>;
#[cfg(test)]
pub static TEST_RUN_HERE: std::sync::Mutex<Option<RunHereHook>> = std::sync::Mutex::new(None);

/// Runs a setup program in this terminal, its output going straight to the user. -> its exit code as text ("0" when it worked), or the error.
// Comment (workaround): Python's subprocess.run let the installer talk to the terminal directly; the child inherits the console here the same way, outside the run's captured output
fn run_here(cmd: &[String]) -> String {
    #[cfg(test)]
    if let Some(f) = TEST_RUN_HERE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        return f(cmd);
    }
    match Command::new(&cmd[0]).args(&cmd[1..]).status() {
        Ok(s) => s.code().map(|c| c.to_string()).unwrap_or_else(|| "None".into()),
        Err(e) => py_oserror(&e, &cmd[0]),
    }
}

/// Optional setup step for the Claude Code command-line program (claude). Each question is asked once.
pub fn offer_claude_cli(assume_yes: bool) {
    // Comment (decision): the owner wants it as an optional step of the install (2026-12-08); nothing else needs it, so a failure is a printed line, never a failed setup, and LLM_SKIP_CLAUDE=1 skips it, for tests and offline installs
    if env("LLM_SKIP_CLAUDE").as_deref() == Some("1") || !setup_interactive() {
        return;
    }
    let mark = join(&[&home_dir(), "claude_cli_asked.json"]);
    let mut asked = load_json(Path::new(&mark), json!({}));
    if !asked.is_object() {
        asked = json!({});
    }
    let remember = |what: &str, asked: &mut Value| {
        asked[what] = json!(now());
        makedirs(&home_dir());
        let _ = std::fs::write(&mark, asked.to_string());
    };
    let inst = CLAUDE_CLI_INSTALL();
    let mut exe = host_cli_path("claude");
    let mut fresh = false;
    if exe.is_none() {
        if asked.get("install").is_some() {
            return;
        }
        remember("install", &mut asked);
        if !assume_yes && !setup_ask("Optional: install the Claude Code command-line program (claude)? --conformance claude-code and swarm workers run it; it signs in with a Claude account.") {
            crate::engine::common::print(&format!("  (not asked again; to install it later run: {})", inst.last().unwrap()));
            return;
        }
        crate::engine::common::print("  installing Claude Code with its own installer...");
        let code = run_here(&inst);
        exe = host_cli_path("claude");
        if exe.is_none() {
            crate::engine::common::print(&format!("  WARNING: the Claude Code install left no claude program (exit {code}); to try by hand: {}", inst.last().unwrap()));
            return;
        }
        fresh = true;
    }
    if which("claude").is_none() {
        let d = dirname(exe.as_deref().unwrap_or(""));
        if !cfg!(windows) {
            crate::engine::common::print(&format!("  claude is in {d}, which is not on PATH: add  export PATH=\"{d}:$PATH\"  to your shell profile (~/.bashrc or ~/.zshrc)"));
        } else if asked.get("path").is_none() {
            remember("path", &mut asked);
            if setup_ask(&format!("claude is in {d}, which is not on your PATH, so typing claude in a terminal fails. Add that folder to your user PATH?")) {
                match user_path_add(&d) {
                    Some(err) => crate::engine::common::print(&format!("  WARNING: could not change PATH ({err})")),
                    None => crate::engine::common::print("  added to your user PATH: terminals opened from now on find claude"),
                }
            } else {
                crate::engine::common::print("  (not asked again; the harness finds claude there anyway)");
            }
        }
    }
    if fresh {
        crate::engine::common::print("  sign in to Claude Code once: open a new terminal, run claude and follow its sign-in");
    }
}

/// One swarm host's install and sign-in commands.
pub struct HostSetup {
    pub install: Option<Vec<String>>,
    pub signin: Vec<String>,
    pub signin_note: String,
    pub missing: Option<String>,
}

fn sv(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

// Comment (constraint): install and sign-in commands from the hosts' docs as relayed by the user (ChatGPT search, 2026-12-12), not yet run on this machine except Claude Code's; a wrong one is a one-entry fix, and a host with none known for this system says so instead of guessing
// Comment (decision): opencode-ai on npm is OpenCode's old V1 command-line program; @opencode/cli is V2, which the docs describe and which has run --auto. agy has no login command: its first start asks for a sign-in
pub fn SWARM_HOST_SETUP(host: &str) -> Option<HostSetup> {
    let win = cfg!(windows);
    Some(match host {
        "claude-code" => HostSetup { install: Some(CLAUDE_CLI_INSTALL()), signin: sv(&["claude"]), signin_note: "sign in when it asks, then type /exit to come back here".into(), missing: None },
        "codex" => HostSetup { install: Some(if win { sv(&["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", "irm https://chatgpt.com/codex/install.ps1 | iex"]) } else { sv(&["npm", "install", "-g", "@openai/codex"]) }), signin: sv(&["codex", "login"]), signin_note: "it opens a browser for the sign-in".into(), missing: None },
        "opencode" => HostSetup { install: Some(sv(&["npm", "install", "-g", "@opencode/cli"])), signin: sv(&["opencode", "auth", "login"]), signin_note: "pick the provider whose account or API key it should use".into(), missing: None },
        "antigravity" => HostSetup {
            install: if win { Some(sv(&["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", "irm https://antigravity.google/cli/install.ps1 | iex"])) } else { None },
            signin: sv(&["agy"]),
            signin_note: "pick a sign-in, finish it in the browser, then quit agy to come back here".into(),
            missing: Some("no install command is known for agy on this system: install the Antigravity command-line program (agy), then run --swarm-hosts antigravity".into()),
        },
        _ => return None,
    })
}

// Comment (constraint): Codex's standalone package with its voice runtime, OpenCode's native binary and agy each take a few hundred MB while unpacking; the owner's drive had less and all three failed half way (2026-12-13)
pub const HOST_INSTALL_FREE: f64 = 2e9;

/// None when the host program answers --version, else a short reason.
pub fn host_cli_broken(exe: &str) -> Option<String> {
    let mut c = Command::new(exe);
    c.arg("--version").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::piped());
    // Comment (workaround): run_timeout keeps stdout only; stderr is read after the program ends, so a program that fills its stderr pipe past the OS buffer could stall until the 60 s limit
    match run_timeout(&mut c, 60.0) {
        None => Some(cprefix(&format!("{exe} did not answer --version within 60 s or could not start"), 120).to_string()),
        Some((st, out)) if !st.success() => {
            let said: Vec<String> = String::from_utf8_lossy(&out).trim().lines().map(String::from).collect();
            Some(format!("exit {}{}", st.code().map(|c| c.to_string()).unwrap_or_else(|| "None".into()), said.last().map(|l| format!(": {}", cprefix(l, 120))).unwrap_or_default()))
        }
        Some(_) => None,
    }
}

/// Make each swarm host ready in one pass: install, conformance check, sign-in, check again. -> {host: verdict}.
pub fn swarm_hosts_setup(hosts: Option<&[String]>, recheck: bool) -> Map<String, Value> {
    // Comment (decision): the owner, 2026-12-12: a first swarm went install, conformance, NOT SIGNED IN, sign in by hand, conformance again, one host at a time through the chat; run.cmd's setup and --swarm-hosts now settle every host in one sitting
    let mut results = load_json(Path::new(&conformance_path()), json!({}));
    if !results.is_object() {
        results = json!({});
    }
    let mut out = Map::new();
    // Comment (order): CONFORMANCE_HOSTS (r4b HostTable) keeps Python's written order
    let all: Vec<String> = match hosts { Some(h) => h.to_vec(), None => CONFORMANCE_HOSTS.keys().cloned().collect() };
    for host in all {
        let template = CONFORMANCE_HOSTS.get(&host).cloned().unwrap_or_default();
        let prog = template.first().cloned().unwrap_or_default();
        let s = SWARM_HOST_SETUP(&host);
        println!("\n=== SWARM HOST: {host} ({prog}) ===");
        let mut exe = host_cli_path(&prog);
        if let Some(e) = exe.clone() {
            if let Some(broken) = host_cli_broken(&e) {
                // Comment (decision): the owner's opencode install ran out of disk space and left an npm shim behind (2026-12-13); the check then ran a program that could not start and called it INCONCLUSIVE, so a program that does not answer --version counts as not installed
                println!("  {e} is there but does not start ({broken}): an unfinished install, so it is offered again");
                exe = None;
            }
        }
        if exe.is_none() {
            let Some(inst) = s.as_ref().and_then(|s| s.install.clone()) else {
                println!("  not installed: {}", s.as_ref().and_then(|s| s.missing.clone()).unwrap_or_else(|| "no install command is known for it".into()));
                out.insert(host.clone(), json!("NOT INSTALLED"));
                continue;
            };
            if inst[0] == "npm" && which("npm").is_none() {
                println!("  not installed, and its install needs npm (Node.js), which is not here either: install Node.js, then run --swarm-hosts {host}");
                out.insert(host.clone(), json!("NOT INSTALLED"));
                continue;
            }
            if let Some(free) = docker_disk_free() {
                if free < HOST_INSTALL_FREE {
                    println!("  not installed: only {:.1} GB is free on the system drive, and an install needs about {} GB; free some space, then run --swarm-hosts {host}", free / 1e9, (HOST_INSTALL_FREE / 1e9) as i64);
                    out.insert(host.clone(), json!("NOT INSTALLED"));
                    continue;
                }
            }
            if !setup_ask(&format!("{prog} is not installed. Install it now ({})?", inst.join(" "))) {
                out.insert(host.clone(), json!("NOT INSTALLED"));
                continue;
            }
            let mut cmd = inst.clone();
            cmd[0] = which(&inst[0]).unwrap_or_else(|| inst[0].clone());
            let code = run_here(&cmd);
            exe = host_cli_path(&prog);
            let broken = match &exe { Some(e) => host_cli_broken(e), None => Some("no program".into()) };
            if code != "0" || broken.is_some() {
                let undo = if inst[0] == "npm" { format!("; first remove what it left: npm uninstall -g {}", inst.last().unwrap()) } else { String::new() };
                println!("  WARNING: the install failed (exit {code}{}): its own messages above say why{undo}; to try again: --swarm-hosts {host}", broken.map(|b| format!(", {b}")).unwrap_or_default());
                out.insert(host.clone(), json!("NOT INSTALLED"));
                continue;
            }
        }
        if !recheck && vget(vget(&results, &host), "verdict") == "PASS" {
            let v = vget(vget(&results, &host), "version");
            println!("  passed its conformance check before (version {}); --swarm-hosts {host} --recheck checks it again", if v.is_null() { "?".to_string() } else { py_str(v) });
            out.insert(host.clone(), json!("PASS"));
            continue;
        }
        if host == "antigravity" {
            if let Some(note) = agy_allow_harness(&[]).filter(|n| !n.is_empty()) {
                println!("  {note}");
            }
        }
        for attempt in [1, 2] {
            let rec = conformance_host(&host, &template);
            results[&host] = rec.clone();
            makedirs(&dirname(&conformance_path()));
            let _ = save_json(Path::new(&conformance_path()), &results);
            out.insert(host.clone(), vget(&rec, "verdict").clone());
            let signin = s.as_ref().map(|s| s.signin.clone()).unwrap_or_default();
            if rec["verdict"] != "NOT SIGNED IN" || attempt == 2 || signin.is_empty() {
                break;
            }
            let note = s.as_ref().map(|s| s.signin_note.clone()).unwrap_or_default();
            if !setup_ask(&format!("{prog} is not signed in. Open its sign-in here now ({}){}?", signin.join(" "), if note.is_empty() { String::new() } else { format!("; {note}") })) {
                break;
            }
            let mut cmd = vec![exe.clone().unwrap_or_default()];
            cmd.extend(signin[1..].iter().cloned());
            if let Err(e) = Command::new(&cmd[0]).args(&cmd[1..]).status() {
                println!("  WARNING: could not start the sign-in ({})", py_oserror(&e, &cmd[0]));
                break;
            }
        }
    }
    println!("\n=== SWARM HOSTS ===");
    for (host, verdict) in &out {
        println!("  {host:<12} {}", py_str(verdict));
    }
    println!("  a leader chat opens workers only on a host marked PASS (kept in {})", conformance_path());
    out
}

/// User-only command: harness.py --swarm-hosts [<host> ...] [--recheck].
pub fn swarm_hosts_cli() {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let i = args.iter().position(|a| a == "--swarm-hosts").unwrap_or(0);
    let hosts: Vec<String> = args[i + 1..].iter().take_while(|a| !a.starts_with("--")).cloned().collect();
    if hosts.iter().any(|h| !CONFORMANCE_HOSTS.contains_key(h)) {
        println!("usage: harness.py --swarm-hosts [<host> ...] [--recheck]   hosts: {}", CONFORMANCE_HOSTS.keys().cloned().collect::<Vec<_>>().join(", "));
        return;
    }
    swarm_hosts_setup(if hosts.is_empty() { None } else { Some(&hosts) }, args.iter().any(|a| a == "--recheck"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_bits() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        assert!(host_cli_path("definitely-not-a-program-r3").is_none());
        assert_eq!(SWARM_HOST_SETUP("opencode").unwrap().signin, vec!["opencode", "auth", "login"]);
        assert!(SWARM_HOST_SETUP("nope").is_none());
        std::env::set_var("R3_X", "val");
        assert_eq!(expandvars("%R3_X%/a/$R3_X/${R3_X}/%NOPE_R3%"), "val/a/val/val/%NOPE_R3%");
        assert!(CLAUDE_CLI_INSTALL().last().unwrap().contains("claude.ai/install"));
        assert!(host_cli_broken("definitely-not-a-program-r3").is_some());
    }
}
