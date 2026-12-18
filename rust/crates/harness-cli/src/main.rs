// /llm_harness/rust/crates/harness-cli/src/main.rs
//! `llm_harness` native CLI front-end (Strangler Fig M0/M1).
//!
//! Handles ported CLI commands natively (`--version`, `--help`, `--merge-tokens`,
//! `--parse-check`) and transparently delegates unported flags and stdin scripts
//! to `harness.py` while M1-M4 modules are migrated incrementally.

mod menu;
mod native;

use harness_core::script::parse_script;
use harness_core::state::merge_tokens_text;
use harness_core::VERSION;
use std::env;
use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

fn locate_python_harness() -> Option<PathBuf> {
    if let Ok(p) = env::var("LLM_HARNESS_PY") {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    if let Ok(exe) = env::current_exe() {
        for ancestor in exe.ancestors().skip(1) {
            let candidate = ancestor.join("harness.py");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let cwd_cand = Path::new("harness.py");
    if cwd_cand.is_file() {
        return Some(cwd_cand.to_path_buf());
    }
    let home = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE"));
    if let Some(h) = home {
        let installed = PathBuf::from(h).join(".llm_harness").join("harness.py");
        if installed.is_file() {
            return Some(installed);
        }
    }
    None
}

fn delegate_to_python(args: &[String], pre_stdin: Option<Vec<u8>>) -> ExitCode {
    let Some(harness_py) = locate_python_harness() else {
        eprintln!(
            "llm_harness: unported command requires harness.py fallback, but harness.py was not found (set LLM_HARNESS_PY)"
        );
        return ExitCode::from(2);
    };
    // Comment (constraint): never call read_to_end() on an interactive TTY (e.g. --menu / --launch),
    // because stdin never sends EOF and blocks forever before python even spawns.
    let inherit_tty = pre_stdin.is_none()
        && (io::stdin().is_terminal()
            || args.iter().any(|a| a == "--menu" || a == "--launch"));
    let stdin_buf = if inherit_tty {
        None
    } else {
        match pre_stdin {
            Some(b) => Some(b),
            None => {
                let mut b = Vec::new();
                let _ = io::stdin().read_to_end(&mut b);
                Some(b)
            }
        }
    };

    let py_bins: &[&str] = if cfg!(windows) {
        &["python", "python3"]
    } else {
        &["python3", "python"]
    };
    for py in py_bins {
        let mut cmd = Command::new(py);
        cmd.arg(&harness_py)
            .args(args)
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit());
        if stdin_buf.is_some() {
            cmd.stdin(Stdio::piped());
        } else {
            cmd.stdin(Stdio::inherit());
        }
        if let Ok(mut child) = cmd.spawn() {
            if let (Some(buf), Some(mut sin)) = (&stdin_buf, child.stdin.take()) {
                let _ = sin.write_all(buf);
            }
            if let Ok(status) = child.wait() {
                return ExitCode::from(status.code().unwrap_or(1) as u8);
            }
        }
    }
    eprintln!("llm_harness: could not launch python3/python for fallback to {}", harness_py.display());
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();

    if args.iter().any(|a| a == "--version") {
        println!("llm_harness v{VERSION}");
        return ExitCode::SUCCESS;
    }

    if args.len() == 1 && (args[0] == "--help" || args[0] == "-h") {
        println!("llm_harness v{VERSION} (Rust Strangler Fig CLI, M0/M1)");
        println!("Native commands:");
        println!("  --version                          Print harness version");
        println!("  --merge-tokens <base> <ours> <theirs>  3-way merge tokens.json to stdout");
        println!("  --parse-check                      Parse a @SCRIPT payload on stdin and report summary");
        println!("  --native                           Execute @SCRIPT payload natively in Rust");
        println!("  --kb <query>                       Search shared knowledge/*.txt natively in Rust");
        println!("  --check-tree [path]                Check docs/trees/tree_master.txt natively in Rust");
        println!("  --new-turn [<event>] [--last-only] Advance host prompt turn natively in Rust");
        println!("  --sessions                         List registered sessions natively in Rust");
        println!("  --notes                            List workspace notes natively in Rust");
        println!("  --menu                             Open interactive Terminal CLI menu (with Web UI launcher)");
        println!("  --ui [--port N] [--lan] [--no-open] Launch local Web UI server (127.0.0.1 + token)");
        println!("  --export-ui <dir>                  Export Phase 1 static projects.json + homeData.js");
        println!("  --release-asset                    Print the GitHub Release binary filename for this OS/arch");
        println!("  --update [--repo O/R] [--dest P] [--dry-run] [--release-json F]  Update installed binary from GitHub Releases");
        println!("  --session-role <session> <role>    Set a session's 3-primitive role set or lens (ba|architect|qa|pm)");
        println!("  --work-mode [solo|collab] [--local]        Show or set portable work-mode policy");
        println!("  --portable-sessions [on|redact|off] [--local]  Show or set portable-sessions privacy policy");
        println!("  --desk-watch                       Approve/deny queued desk items and record desk_done.jsonl");
        println!("  --switch-rust                      One-click switch project hooks to native Rust binary");
        println!("  --trust <session|review|status|off> [--sandbox IMG]  Manage trusted checkpoint branch natively in Rust");
        println!("  --install-hooks <agent> [--bin P]  Install zero-Python native Rust hooks (antigravity|claude-code)");
        println!("  --hook-pretool <agent>             Native PreToolUse JSON guard (reads hook JSON on stdin)");
        println!("  --hook-turn <agent>                Native silent-by-default PreInvocation/UserPromptSubmit hook");
        println!("Set LLM_HARNESS_NATIVE=auto to run supported stdin @SCRIPT payloads in Rust with fallback.");
        return ExitCode::SUCCESS;
    }

    if args.iter().any(|a| a == "--session-role") {
        let mut ws = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut sess = String::new();
        let mut role = String::new();
        let mut i = 0;
        while i < args.len() {
            if args[i] == "--workspace" && i + 1 < args.len() {
                ws = PathBuf::from(&args[i + 1]);
                i += 2;
            } else if args[i] == "--session-role" && i + 2 < args.len() {
                sess = args[i + 1].clone();
                role = args[i + 2].clone();
                i += 3;
            } else {
                i += 1;
            }
        }
        let sfile = ws.join(".git").join("llm_harness").join("sessions_rs.json");
        let mut reg = harness_git::scope::SessionRegistry::load(&sfile);
        match reg.set_role(&sess, &role).and_then(|m| reg.save(&sfile).map(|_| m)) {
            Ok(msg) => {
                println!("[ROLE SET] {msg}");
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("[ROLE REFUSED] {e}");
                return ExitCode::from(1);
            }
        }
    }

    if args.iter().any(|a| a == "--work-mode" || a == "--portable-sessions") {
        let mut ws = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut local_only = false;
        let mut flag = "";
        let mut val: Option<String> = None;
        let mut i = 0;
        while i < args.len() {
            if args[i] == "--workspace" && i + 1 < args.len() {
                ws = PathBuf::from(&args[i + 1]);
                i += 2;
            } else if args[i] == "--local" {
                local_only = true;
                i += 1;
            } else if args[i] == "--work-mode" || args[i] == "--portable-sessions" {
                flag = if args[i] == "--work-mode" { "work-mode" } else { "portable-sessions" };
                if i + 1 < args.len() && !args[i + 1].starts_with("--") {
                    val = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    i += 1;
                }
            } else {
                i += 1;
            }
        }
        let proj_path = ws.join(".llm_harness").join("git.json");
        let loc_path = ws.join(".git").join("llm_harness").join("state.json");
        let mut proj: harness_core::session::ProjectPolicy = fs::read_to_string(&proj_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let mut loc: harness_core::session::LocalOverrides = fs::read_to_string(&loc_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if let Some(ref v) = val {
            if flag == "work-mode" {
                let wm = match v.to_ascii_lowercase().as_str() {
                    "solo" => harness_core::session::WorkMode::Solo,
                    "collab" => harness_core::session::WorkMode::Collab,
                    _ => {
                        eprintln!("invalid --work-mode '{v}' (expected solo|collab)");
                        return ExitCode::from(1);
                    }
                };
                if local_only { loc.work_mode = Some(wm); } else { proj.work_mode = Some(wm); }
            } else {
                let pm = match v.to_ascii_lowercase().as_str() {
                    "on" => harness_core::session::PortableSessionMode::On,
                    "redact" => harness_core::session::PortableSessionMode::Redact,
                    "off" => harness_core::session::PortableSessionMode::Off,
                    _ => {
                        eprintln!("invalid --portable-sessions '{v}' (expected on|redact|off)");
                        return ExitCode::from(1);
                    }
                };
                if local_only { loc.portable_sessions = Some(pm); } else { proj.portable_sessions = Some(pm); }
            }
            let (target, json) = if local_only {
                (&loc_path, serde_json::to_string_pretty(&loc).unwrap_or_default())
            } else {
                (&proj_path, serde_json::to_string_pretty(&proj).unwrap_or_default())
            };
            if let Err(e) = harness_core::hunk::write_atomic(target, json.as_bytes()) {
                eprintln!("POLICY SAVE ERROR: {e}");
                return ExitCode::from(1);
            }
        }
        if flag == "work-mode" {
            let eff = harness_core::session::resolve_work_mode(&proj, &loc);
            println!("work-mode: {:?} (project={:?}, local={:?})", eff, proj.work_mode, loc.work_mode);
        } else {
            let eff = harness_core::session::resolve_portable_mode(&proj, &loc);
            println!("portable-sessions: {:?} (project={:?}, local={:?})", eff, proj.portable_sessions, loc.portable_sessions);
        }
        return ExitCode::SUCCESS;
    }

    if args.iter().any(|a| a == "--switch-rust") {
        let mut target_root = env::var_os("HOME")
            .or_else(|| env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        let mut bin_path = env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "llm_harness".to_string());
        let mut i = 0;
        while i < args.len() {
            if args[i] == "--workspace" && i + 1 < args.len() {
                target_root = PathBuf::from(&args[i + 1]);
                i += 2;
            } else if args[i] == "--bin" && i + 1 < args.len() {
                bin_path = args[i + 1].clone();
                i += 2;
            } else {
                i += 1;
            }
        }
        for agent in ["antigravity", "claude-code"] {
            match harness_desk::hooks::install_host_hooks(&target_root, agent, &bin_path) {
                Ok(p) => println!("[SWITCHED TO RUST] {agent} -> {}", p.display()),
                Err(e) => {
                    eprintln!("SWITCH ERROR ({agent}): {e}");
                    return ExitCode::from(1);
                }
            }
        }
        return ExitCode::SUCCESS;
    }

    if args.iter().any(|a| a == "--desk-watch") {
        let mut ws = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut i = 0;
        while i < args.len() {
            if args[i] == "--workspace" && i + 1 < args.len() {
                ws = PathBuf::from(&args[i + 1]);
                i += 2;
            } else {
                i += 1;
            }
        }
        let stdin = io::stdin();
        let mut reader = stdin.lock();
        let mut stdout = io::stdout();
        let res = harness_desk::queue::process_pending_desk_with_io(&ws, &mut reader, &mut stdout, |item| {
            if let Some(cmd) = item.command.strip_prefix("--run ") {
                let cap = harness_desk::runner::run_shell_capture_with_timeout(
                    cmd,
                    &ws,
                    std::time::Duration::from_secs(120),
                )?;
                match cap.outcome {
                    harness_desk::runner::RunOutcome::Exited(c) => Ok(c),
                    harness_desk::runner::RunOutcome::TimedOutKilled => Ok(124),
                }
            } else {
                Ok(0)
            }
        });
        match res {
            Ok(_) => return ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("DESK WATCH ERROR: {e}");
                return ExitCode::from(1);
            }
        }
    }

    if args.iter().any(|a| a == "--install-hooks") {
        let mut ws = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut agent = String::from("antigravity");
        let mut bin_path = env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "llm_harness".to_string());
        let mut i = 0;
        while i < args.len() {
            if args[i] == "--workspace" && i + 1 < args.len() {
                ws = PathBuf::from(&args[i + 1]);
                i += 2;
            } else if args[i] == "--bin" && i + 1 < args.len() {
                bin_path = args[i + 1].clone();
                i += 2;
            } else if args[i] == "--install-hooks" && i + 1 < args.len() && !args[i + 1].starts_with("--") {
                agent = args[i + 1].clone();
                i += 2;
            } else {
                i += 1;
            }
        }
        match harness_desk::hooks::install_host_hooks(&ws, &agent, &bin_path) {
            Ok(p) => {
                println!("[HOOKS INSTALLED] {} ({agent} -> {bin_path})", p.display());
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("HOOK INSTALL ERROR: {e}");
                return ExitCode::from(1);
            }
        }
    }

    if args.iter().any(|a| a == "--trust") {
        let mut ws = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut sub = String::new();
        let mut sandbox: Option<String> = None;
        let mut i = 0;
        while i < args.len() {
            if args[i] == "--workspace" && i + 1 < args.len() {
                ws = PathBuf::from(&args[i + 1]);
                i += 2;
            } else if args[i] == "--sandbox" && i + 1 < args.len() {
                sandbox = Some(args[i + 1].clone());
                i += 2;
            } else if args[i] == "--trust" && i + 1 < args.len() && !args[i + 1].starts_with("--") {
                sub = args[i + 1].clone();
                i += 2;
            } else {
                i += 1;
            }
        }
        match sub.to_ascii_lowercase().as_str() {
            "" | "status" => {
                let st = harness_desk::trust::TrustStore::load(&ws);
                match st.active {
                    Some(r) => println!(
                        "TRUST ON: session={} branch={} base={}@{} sandbox={}",
                        r.session,
                        r.branch,
                        r.base_branch,
                        r.base_sha,
                        r.sandbox.as_deref().unwrap_or("none")
                    ),
                    None => println!("TRUST OFF"),
                }
                return ExitCode::SUCCESS;
            }
            "off" => match harness_desk::trust::stop_trust(&ws) {
                Ok(m) => {
                    println!("{m}");
                    return ExitCode::SUCCESS;
                }
                Err(e) => {
                    eprintln!("TRUST ERROR: {e}");
                    return ExitCode::from(1);
                }
            },
            "review" => {
                let stdin = io::stdin();
                let mut reader = stdin.lock();
                let mut stdout = io::stdout();
                match harness_desk::trust::run_trust_review_with_io(&ws, &mut reader, &mut stdout) {
                    Ok(_) => return ExitCode::SUCCESS,
                    Err(e) => {
                        eprintln!("TRUST REVIEW ERROR: {e}");
                        return ExitCode::from(1);
                    }
                }
            }
            _ => match harness_desk::trust::start_trust(&ws, &sub, sandbox) {
                Ok(r) => {
                    println!(
                        "TRUST ON: session={} branch={} (base {} @ {})",
                        r.session, r.branch, r.base_branch, r.base_sha
                    );
                    return ExitCode::SUCCESS;
                }
                Err(e) => {
                    eprintln!("TRUST ERROR: {e}");
                    return ExitCode::from(1);
                }
            },
        }
    }

    if args.first().map(|s| s.as_str()) == Some("--update") {
        let mut repo = "Vipxpert/Terminal-Only".to_string();
        let mut dest: Option<PathBuf> = None;
        let mut dry_run = false;
        let mut release_json_path: Option<PathBuf> = None;
        let mut i = 1;
        while i < args.len() {
            if args[i] == "--repo" && i + 1 < args.len() {
                repo = args[i + 1].clone();
                i += 2;
            } else if args[i] == "--dest" && i + 1 < args.len() {
                dest = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            } else if args[i] == "--release-json" && i + 1 < args.len() {
                release_json_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            } else if args[i] == "--dry-run" {
                dry_run = true;
                i += 1;
            } else {
                i += 1;
            }
        }
        let dest_path = match dest {
            Some(p) => p,
            None => match harness_desk::updater::default_install_bin_path() {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("UPDATE ERROR: {e}");
                    return ExitCode::from(1);
                }
            },
        };
        let override_json = match release_json_path {
            Some(p) => match fs::read_to_string(&p) {
                Ok(s) => Some(s),
                Err(e) => {
                    eprintln!("UPDATE ERROR: cannot read {}: {e}", p.display());
                    return ExitCode::from(1);
                }
            },
            None => None,
        };
        match harness_desk::updater::run_self_update(&repo, &dest_path, override_json.as_deref(), dry_run) {
            Ok(msg) => {
                println!("{msg}");
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("UPDATE ERROR: {e}");
                return ExitCode::from(1);
            }
        }
    }

    if args.first().map(|s| s.as_str()) == Some("--hook-turn") {
        let agent = args.get(1).map(|s| s.as_str()).unwrap_or("antigravity");
        let mut raw = String::new();
        let _ = io::stdin().read_to_string(&mut raw);
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap_or_else(|_| serde_json::json!({}));
        let sid = v["conversationId"]
            .as_str()
            .or_else(|| v["session_id"].as_str())
            .unwrap_or("local");
        let cwd_path = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let cwd = cwd_path.display().to_string();
        let computed_turn: String;
        let turn_out = match v["turnOutput"].as_str() {
            Some(s) if !s.is_empty() => s,
            _ => {
                let ev = v["lastUserInput"]
                    .as_str()
                    .or_else(|| v["prompt"].as_str())
                    .unwrap_or("");
                let turn_path = cwd_path.join(".git").join("llm_harness").join("agent_turn_rs.json");
                let mut data: serde_json::Value = fs::read_to_string(&turn_path)
                    .ok()
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_else(|| serde_json::json!({"hosts": {}}));
                let host = data["hosts"]
                    .as_object_mut()
                    .unwrap()
                    .entry(sid.to_string())
                    .or_insert_with(|| serde_json::json!({"turn": 0, "events": []}));
                let last_ev = host["events"]
                    .as_array()
                    .and_then(|a| a.last())
                    .and_then(|x| x.as_str())
                    .unwrap_or("");
                if !ev.is_empty() && last_ev == ev {
                    let n = host["turn"].as_u64().unwrap_or(1);
                    computed_turn = format!("AGENT TURN {n} continues ({ev})");
                } else {
                    let n = host["turn"].as_u64().unwrap_or(0) + 1;
                    host["turn"] = serde_json::json!(n);
                    if !ev.is_empty() {
                        if let Some(arr) = host["events"].as_array_mut() {
                            arr.push(serde_json::json!(ev));
                        }
                    }
                    if let Some(parent) = turn_path.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    let _ = fs::write(&turn_path, serde_json::to_string_pretty(&data).unwrap_or_default());
                    computed_turn = format!("AGENT TURN {n} starts | harness session: none yet");
                }
                &computed_turn
            }
        };
        if let Some(resp) = harness_desk::hooks::evaluate_new_turn_hook(agent, &cwd, sid, turn_out) {
            println!("{resp}");
        }
        return ExitCode::SUCCESS;
    }

    if args.first().map(|s| s.as_str()) == Some("--hook-pretool") {
        let agent = args.get(1).map(|s| s.as_str()).unwrap_or("antigravity");
        let mut raw = String::new();
        let _ = io::stdin().read_to_string(&mut raw);
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap_or_else(|_| serde_json::json!({}));
        let cwd_path = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        if !harness_desk::hooks::is_terminal_only_project(&cwd_path) {
            println!("{{}}");
            return ExitCode::SUCCESS;
        }
        let sid = v["conversationId"]
            .as_str()
            .or_else(|| v["session_id"].as_str())
            .unwrap_or("");
        let tool_name = v["toolCall"]["name"]
            .as_str()
            .or_else(|| v["tool_name"].as_str())
            .unwrap_or("");
        let cmd = v["toolCall"]["args"]["CommandLine"]
            .as_str()
            .or_else(|| v["tool_input"]["command"].as_str());
        let fpath = v["toolCall"]["args"]["AbsolutePath"]
            .as_str()
            .or_else(|| v["toolCall"]["args"]["Path"].as_str())
            .or_else(|| v["tool_input"]["file_path"].as_str());
        let dec = harness_desk::hooks::evaluate_pretool(agent, sid, tool_name, cmd, fpath);
        println!("{}", harness_desk::hooks::format_hook_json(agent, &dec));
        return ExitCode::SUCCESS;
    }

    if args.len() == 1 && args[0] == "--release-asset" {
        match harness_desk::updater::release_asset_name(std::env::consts::OS, std::env::consts::ARCH) {
            Ok(name) => {
                println!("{name}");
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("RELEASE ASSET ERROR: {e}");
                return ExitCode::from(1);
            }
        }
    }

    if args.iter().any(|a| a == "--menu" || a == "--launch") && !args.iter().any(|a| a == "--install-only") {
        let mut ws = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut i = 0;
        while i < args.len() {
            if args[i] == "--workspace" && i + 1 < args.len() {
                ws = PathBuf::from(&args[i + 1]);
                i += 2;
            } else {
                i += 1;
            }
        }
        let stdin = io::stdin();
        let mut reader = stdin.lock();
        let mut stdout = io::stdout();
        let res = menu::run_menu_with_io(
            &ws,
            &mut reader,
            &mut stdout,
            |w| harness_desk::web::serve_ui(w, 0, false, true),
            |_| {
                let code = delegate_to_python(&["--launch".to_string()], None);
                if code == ExitCode::SUCCESS {
                    Ok(())
                } else {
                    Err("legacy harness.py --launch exited non-zero".to_string())
                }
            },
        );
        if let Err(e) = res {
            eprintln!("MENU ERROR: {e}");
            return ExitCode::from(1);
        }
        return ExitCode::SUCCESS;
    }

    if args.iter().any(|a| a == "--ui") {
        let mut ws = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut port: u16 = 0;
        let mut lan = false;
        let mut auto_open = true;
        let mut i = 0;
        while i < args.len() {
            if args[i] == "--workspace" && i + 1 < args.len() {
                ws = PathBuf::from(&args[i + 1]);
                i += 2;
            } else if args[i] == "--port" && i + 1 < args.len() {
                port = args[i + 1].parse().unwrap_or(0);
                i += 2;
            } else if args[i] == "--lan" {
                lan = true;
                i += 1;
            } else if args[i] == "--no-open" {
                auto_open = false;
                i += 1;
            } else {
                i += 1;
            }
        }
        if let Err(e) = harness_desk::web::serve_ui(&ws, port, lan, auto_open) {
            eprintln!("UI SERVER ERROR: {e}");
            return ExitCode::from(1);
        }
        return ExitCode::SUCCESS;
    }

    if args.first().map(|s| s.as_str()) == Some("--export-ui") {
        let out_dir = args.get(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("ui_dist"));
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        match harness_desk::web::export_static_bundle(&cwd, &out_dir) {
            Ok(()) => {
                println!("Exported static UI data bundle to {}", out_dir.display());
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("EXPORT UI ERROR: {e}");
                return ExitCode::from(1);
            }
        }
    }

    if args.iter().any(|a| a == "--new-turn") {
        let mut ws = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut event = String::new();
        let mut last_only = false;
        let mut i = 0;
        while i < args.len() {
            if args[i] == "--workspace" && i + 1 < args.len() {
                ws = PathBuf::from(&args[i + 1]);
                i += 2;
            } else if args[i] == "--last-only" {
                last_only = true;
                i += 1;
            } else if args[i] == "--new-turn" {
                if i + 1 < args.len() && !args[i + 1].starts_with("--") {
                    event = args[i + 1].clone();
                    i += 2;
                } else {
                    i += 1;
                }
            } else {
                i += 1;
            }
        }
        let hid = env::var("LLM_HARNESS_HOST_SESSION").unwrap_or_else(|_| "local".to_string());
        let turn_path = ws.join(".git").join("llm_harness").join("agent_turn_rs.json");
        let mut data: serde_json::Value = fs::read_to_string(&turn_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| serde_json::json!({"hosts": {}}));
        let host = data["hosts"]
            .as_object_mut()
            .unwrap()
            .entry(hid.clone())
            .or_insert_with(|| serde_json::json!({"turn": 0, "events": []}));
        let events: Vec<String> = host["events"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect())
            .unwrap_or_default();
        let seen = if last_only {
            events.last().map(|s| s == &event).unwrap_or(false)
        } else {
            events.iter().any(|s| s == &event)
        };
        if !event.is_empty() && seen {
            let n = host["turn"].as_u64().unwrap_or(0);
            println!("AGENT TURN {n} continues (event {event} was already counted)");
            return ExitCode::SUCCESS;
        }
        let next_turn = host["turn"].as_u64().unwrap_or(0) + 1;
        host["turn"] = serde_json::json!(next_turn);
        if !event.is_empty() {
            let mut ev = events;
            ev.push(event);
            if ev.len() > 50 {
                let start = ev.len() - 50;
                ev = ev[start..].to_vec();
            }
            host["events"] = serde_json::json!(ev);
        }
        if let Ok(text) = serde_json::to_string_pretty(&data) {
            let _ = harness_core::hunk::write_atomic(&turn_path, text.as_bytes());
        }
        println!("AGENT TURN {next_turn} starts for host session {hid}");
        return ExitCode::SUCCESS;
    }

    if args.len() == 1 && args[0] == "--sessions" {
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let reg = harness_git::scope::SessionRegistry::load(
            &cwd.join(".git").join("llm_harness").join("sessions_rs.json"),
        );
        println!("=== SESSIONS ({}) ===", reg.sessions.len());
        for (name, rec) in &reg.sessions {
            println!("  {name} [{}] | aim: {}", rec.roles.join("+"), rec.aim);
        }
        return ExitCode::SUCCESS;
    }

    if args.len() == 1 && args[0] == "--notes" {
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let raw = fs::read_to_string(cwd.join(".llm_harness").join("notes.md")).unwrap_or_default();
        let notes = harness_rules::notes::parse_notes(&raw);
        println!("=== NOTES ({}) ===", notes.len());
        for n in notes {
            println!("  [{}] ({}) {}", n.id, n.owner, n.body);
        }
        return ExitCode::SUCCESS;
    }

    if args.first().map(|s| s.as_str()) == Some("--kb") {
        let query = args[1..].join(" ");
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        match harness_rules::kb::search_kb(&cwd.join("knowledge"), &query) {
            Ok(hits) => {
                println!("=== KB: {query} ({} match(es)) ===", hits.len());
                for h in hits {
                    println!(
                        "  {} ({}): {}",
                        h.id,
                        h.technology,
                        h.fields.get("fix").map(|s| s.as_str()).unwrap_or("")
                    );
                }
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("KB ERROR: {e}");
                return ExitCode::from(1);
            }
        }
    }

    if args.first().map(|s| s.as_str()) == Some("--check-tree") {
        let tpath = args.get(1).map(|s| s.as_str()).unwrap_or("/docs/trees/tree_master.txt");
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        match harness_tree::check::check_tree(&cwd, tpath) {
            Ok(rep) => {
                println!(
                    "=== TREE CHECK: {tpath} (missing: {}, undocumented: {}, non-canonical: {}) ===",
                    rep.missing_on_disk.len(),
                    rep.undocumented.len(),
                    rep.non_canonical_lines
                );
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("TREE CHECK ERROR: {e}");
                return ExitCode::from(1);
            }
        }
    }

    if args.len() == 1 && args[0] == "--native" {
        let mut buf = String::new();
        if let Err(e) = io::stdin().read_to_string(&mut buf) {
            eprintln!("llm_harness: stdin read error: {e}");
            return ExitCode::from(1);
        }
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        match native::execute_native(&buf, &cwd) {
            Ok(out) => {
                print!("{out}");
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("NATIVE ERROR: {e}");
                return ExitCode::from(1);
            }
        }
    }

    if args.first().map(|s| s.as_str()) == Some("--merge-tokens") {
        if args.len() != 4 {
            eprintln!("usage: llm_harness --merge-tokens <base> <ours> <theirs>");
            return ExitCode::from(2);
        }
        let read_opt = |p: &str| fs::read_to_string(p).unwrap_or_default();
        match merge_tokens_text(&read_opt(&args[1]), &read_opt(&args[2]), &read_opt(&args[3])) {
            Ok(merged) => {
                println!("{merged}");
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("llm_harness: --merge-tokens failed: {e}");
                return ExitCode::from(1);
            }
        }
    }

    if args.len() == 1 && args[0] == "--parse-check" {
        let mut buf = String::new();
        if let Err(e) = io::stdin().read_to_string(&mut buf) {
            eprintln!("llm_harness: stdin read error: {e}");
            return ExitCode::from(1);
        }
        match parse_script(&buf) {
            Ok(script) => {
                let title = script
                    .header
                    .as_ref()
                    .map(|h| format!("[{}: {}]", h.action_letters, h.title))
                    .unwrap_or_else(|| "(no header)".to_string());
                println!("OK {title} ({} directive(s))", script.directives.len());
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("PARSE ERROR: {e}");
                return ExitCode::from(1);
            }
        }
    }

    let native_mode = env::var("LLM_HARNESS_NATIVE").unwrap_or_else(|_| "auto".to_string());
    if args.is_empty() && !native_mode.eq_ignore_ascii_case("off") {
        let mut raw = Vec::new();
        if io::stdin().read_to_end(&mut raw).is_ok() {
            let text = String::from_utf8_lossy(&raw);
            let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            if let Ok(out) = native::execute_native(&text, &cwd) {
                print!("{out}");
                return ExitCode::SUCCESS;
            }
            return delegate_to_python(&args, Some(raw));
        }
    }

    delegate_to_python(&args, None)
}
