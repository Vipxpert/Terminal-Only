// /llm_harness/rust/crates/harness-cli/src/main.rs
//! `llm_harness` pure-Rust CLI and Web UI server entrypoint.
//!
//! Executes `@SCRIPT` payloads, the browser Web UI (`--ui` / `--export-ui`),
//! interactive terminal menu (`--menu`), session/scope/contract/note/message
//! management, trust checkpoints, and zero-Python host agent hooks natively in Rust.

mod menu;
mod select;

use harness_core::engine::r4b::merges::merge_tokens_text;
use harness_core::VERSION;
use std::env;
use std::fs;
use std::io::{self, IsTerminal, Read};
use std::path::PathBuf;
use std::process::ExitCode;

/// Open the menu: arrow keys at a terminal, numbered lists over a pipe.
// Comment (constraint): stdin is read through its own buffer and never locked for the menu's life, since the engine's questions read stdin themselves and would wait on that lock forever
fn open_menu(ws: &std::path::Path) -> ExitCode {
    let keys = (io::stdin().is_terminal() && io::stdout().is_terminal()).then(select::keyboard);
    let mut reader = io::BufReader::new(io::stdin());
    match menu::run_menu_with_io(ws, &mut reader, &mut io::stdout(), keys, |w| harness_desk::one_server::start_background(w, 0, false, true).map(|url| println!("  {url}"))) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("MENU ERROR: {e}");
            ExitCode::from(1)
        }
    }
}

/// Run the engine in this process, with the script (if any) on stdin.
fn engine(words: &[String]) -> ExitCode {
    *harness_core::engine::r2::pyutil::SYS_ARGV.lock().unwrap() = Some(env::args().take(1).chain(words.iter().cloned()).collect());
    ExitCode::from(harness_core::engine::run_engine().clamp(0, 255) as u8)
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();

    if args.iter().any(|a| a == "--version") {
        println!("llm_harness v{VERSION}");
        return ExitCode::SUCCESS;
    }

    // Comment (decision): the web page runs the engine's commands in a process of their own; this entry lets the one installed program do it, since a self-update may not have placed llm_harness_engine beside it
    if args.first().is_some_and(|a| a == "--engine") {
        // Comment (constraint): the engine refuses an option it does not know, and with a script on stdin --engine is the only one left
        return engine(&args[1..]);
    }

    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("llm_harness v{VERSION} (Pure-Rust CLI & Web UI)");
        println!("Commands (optional --workspace <dir> accepted on workspace commands):");
        println!("  --ui [--port N] [--lan] [--no-open] Open the web page; its server runs in the background (127.0.0.1 + token)");
    println!("  --ui --foreground                   Keep the server in this window, until Ctrl+C");
    println!("  --ui --stop                         Stop the server");
        println!("  --export-ui <dir>                  Export Phase 1 static projects.json + homeData.js");
        println!("  --menu                             Open interactive Terminal CLI menu");
        println!("  --desk-watch                       Approve/deny queued desk items and wake inbox");
        println!("  --sessions                         List workspace & portable sessions");
        println!("  --notes                            List workspace notes");
        println!("  --session-role <session> <role>    Set session 3-primitive role set or lens");
        println!("  --release <session>                Release write scope held by <session>");
        println!("  --tell <session> \"<message>\"       Send a user message to <session>");
        println!("  --contract-close <id>              Close standing contract <id>");
        println!("  --trust <session|review|status|off> [--sandbox IMG]  Manage trust checkpoint branch");
        println!("  --work-mode [one-machine|solo|collab]      Show or set who works on the project: just you on this computer, just you on several, others too");
        println!("  --portable-sessions [on|redact|off] [--local]  Show or set portable-sessions policy");
        println!("  --switch-rust                      Switch host hooks (Claude Code & Antigravity) to Rust");
        println!("  --install-hooks <agent> [--bin P]  Install native Rust hooks (antigravity|claude-code)");
        println!("  --hook-pretool <agent>             Native PreToolUse JSON guard (stdin)");
        println!("  --hook-turn <agent>                Native PreInvocation/UserPromptSubmit hook (stdin)");
        println!("  --hook-stop <agent>                Native Stop end-of-turn hook (stdin)");
        println!("  --new-turn [<event>] [--last-only] Advance host prompt turn counter");
        println!("  --kb <query>                       Search shared knowledge/*.txt");
        println!("  --check-tree [path]                Check docs/trees/tree_master.txt");
        println!("  --merge-tokens <base> <ours> <theirs>  3-way merge tokens.json to stdout");
        println!("  --release-asset                    Print GitHub Release binary filename for this OS/arch");
        println!("  --update [--repo O/R] [--dest P] [--dry-run] [--release-json F]  Self-update binary");
        println!("  --mcp-http --profile worker        Start Streamable HTTP MCP worker server on 127.0.0.1");
        println!("  --mcp-run <create|withdraw|end>    Manage isolated MCP worker runs and tokens (local CLI only)");
        println!("  --version                          Print harness version");
        println!("  --engine [options]                 Run the harness engine: a script on stdin, or one of its options");
        println!("A script piped in without options (or with --workspace <dir>) runs on that same engine.");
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
        match harness_desk::web::set_session_role(&ws, &sess, &role) {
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
        let proj_path = harness_core::session::git_policy_path(&ws);
        let loc_path = harness_core::storage::shared_state_dir(&ws).join("state.json");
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
                if local_only {
                    eprintln!("work-mode is project-wide in {}/git.json; drop --local", harness_core::storage::project_dir_name(&ws));
                    return ExitCode::from(1);
                }
                let Some(wm) = harness_core::session::WorkMode::from_word(v) else {
                    eprintln!("invalid --work-mode '{v}' (expected one-machine|solo|collab)");
                    return ExitCode::from(1);
                };
                if let Err(e) = harness_core::session::write_work_mode(&ws, wm) {
                    eprintln!("POLICY SAVE ERROR: {e}");
                    return ExitCode::from(1);
                }
                proj.work_mode = Some(wm);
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
                if local_only {
                    loc.portable_sessions = Some(pm);
                    let json = serde_json::to_string_pretty(&loc).unwrap_or_default();
                    if let Err(e) = harness_core::hunk::write_atomic(&loc_path, json.as_bytes()) {
                        eprintln!("POLICY SAVE ERROR: {e}");
                        return ExitCode::from(1);
                    }
                } else {
                    let pm_str = match pm {
                        harness_core::session::PortableSessionMode::On => "on",
                        harness_core::session::PortableSessionMode::Redact => "redact",
                        harness_core::session::PortableSessionMode::Off => "off",
                    };
                    if let Err(e) = harness_core::session::update_git_policy_json(&ws, |map| {
                        map.insert("portable_sessions".to_string(), serde_json::json!(pm_str));
                    }) {
                        eprintln!("POLICY SAVE ERROR: {e}");
                        return ExitCode::from(1);
                    }
                    proj.portable_sessions = Some(pm);
                }
            }
        }
        if flag == "work-mode" {
            let eff = harness_core::session::resolve_work_mode(&proj, &loc);
            println!("work-mode: {:?} ({}/git.json)", eff, harness_core::storage::project_dir_name(&ws));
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

    if args.iter().any(|a| a == "--tell") {
        let mut ws = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut sess = String::new();
        let mut text = String::new();
        let mut i = 0;
        while i < args.len() {
            if args[i] == "--workspace" && i + 1 < args.len() {
                ws = PathBuf::from(&args[i + 1]);
                i += 2;
            } else if args[i] == "--tell" && i + 2 < args.len() {
                sess = args[i + 1].clone();
                text = args[i + 2].clone();
                i += 3;
            } else {
                i += 1;
            }
        }
        if sess.trim().is_empty() || text.trim().is_empty() {
            eprintln!("usage: llm_harness [--workspace <dir>] --tell <session> \"<message>\"");
            return ExitCode::from(2);
        }
        match harness_desk::web::send_merged_message(&ws, "you", &sess, &text) {
            Ok(m) => {
                println!("[MESSAGE SENT] {} -> {}: {}", m.id, m.to, m.body);
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("TELL ERROR: {e}");
                return ExitCode::from(1);
            }
        }
    }

    if args.iter().any(|a| a == "--contract-close") {
        let mut ws = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut cid = String::new();
        let mut i = 0;
        while i < args.len() {
            if args[i] == "--workspace" && i + 1 < args.len() {
                ws = PathBuf::from(&args[i + 1]);
                i += 2;
            } else if args[i] == "--contract-close" && i + 1 < args.len() {
                cid = args[i + 1].clone();
                i += 2;
            } else {
                i += 1;
            }
        }
        match harness_desk::web::close_contract_any(&ws, &cid) {
            Ok(true) => {
                println!("[CONTRACT CLOSED] {cid}");
                return ExitCode::SUCCESS;
            }
            Ok(false) => {
                eprintln!("[CONTRACT NOT FOUND] {cid}");
                return ExitCode::from(1);
            }
            Err(e) => {
                eprintln!("CONTRACT CLOSE ERROR: {e}");
                return ExitCode::from(1);
            }
        }
    }

    if args.iter().any(|a| a == "--release") {
        let mut ws = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut sess = String::new();
        let mut i = 0;
        while i < args.len() {
            if args[i] == "--workspace" && i + 1 < args.len() {
                ws = PathBuf::from(&args[i + 1]);
                i += 2;
            } else if args[i] == "--release" && i + 1 < args.len() {
                sess = args[i + 1].clone();
                i += 2;
            } else {
                i += 1;
            }
        }
        match harness_desk::web::set_session_scope(&ws, &sess, "", &[]) {
            Ok(_) => {
                println!("[SCOPE RELEASED] {sess}");
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("RELEASE ERROR: {e}");
                return ExitCode::from(1);
            }
        }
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
            harness_desk::web::run_desk_script_or_cmd(&ws, item)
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

    // Comment (decision): PM-445 G1-G4: Claude Code and Codex hooks run the engine's own --new-turn, --turn-end and --compacted in this process and answer as adapters/claude-code/*_hook.py do; Antigravity keeps the path below until its payload (toolCall, lastUserInput, --last-only) is ported
    for (flag, which) in [("--hook-stop", 0), ("--hook-compact", 1), ("--hook-turn", 2), ("--hook-pretool", 3)] {
        let agent = args.get(1).map(|s| s.as_str()).unwrap_or("antigravity");
        if args.first().map(|s| s.as_str()) != Some(flag) || (which >= 2 && agent == "antigravity") {
            continue;
        }
        let mut raw = String::new();
        let _ = io::stdin().read_to_string(&mut raw);
        let v: serde_json::Value = serde_json::from_str(&raw).ok().filter(|v: &serde_json::Value| v.is_object()).unwrap_or_else(|| serde_json::json!({}));
        let here = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let o = match which {
            0 => harness_core::engine::r2::hookturn::stop_hook(agent, &v, &here),
            1 => harness_core::engine::r2::hookturn::compact_hook(agent, &v, &here),
            3 => harness_core::engine::r2::hookpretool::pretool_hook(agent, &v, &here),
            _ => harness_core::engine::r2::hookturn::prompt_hook(agent, &v, &here),
        };
        if !o.stdout.is_empty() {
            println!("{}", o.stdout);
        }
        if !o.stderr.is_empty() {
            eprint!("{}", o.stderr);
        }
        return ExitCode::from(o.code.clamp(0, 255) as u8);
    }

    if args.first().map(|s| s.as_str()) == Some("--hook-turn") {
        let agent = args.get(1).map(|s| s.as_str()).unwrap_or("antigravity");
        let mut raw = String::new();
        let _ = io::stdin().read_to_string(&mut raw);
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap_or_else(|_| serde_json::json!({}));
        let sid = v["rootConversationId"]
            .as_str()
            .or_else(|| v["conversationId"].as_str())
            .or_else(|| v["session_id"].as_str())
            .unwrap_or("local");
        let fallback_cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let cwd_path = harness_desk::hooks::resolve_hook_workspace(&v, &fallback_cwd);
        if !harness_desk::hooks::is_terminal_only_project(&cwd_path) {
            return ExitCode::SUCCESS;
        }
        // Comment (order): noted before any early return below (a turn that continues returns early), so every message of the user's is noted
        harness_desk::hooks::note_prompt_from_payload(agent, &v, sid);
        let cwd = cwd_path.display().to_string();
        let mut bound_session: Option<String> = None;
        let computed_turn: String;
        let turn_out = match v["turnOutput"].as_str() {
            Some(s) if !s.is_empty() => s,
            _ => {
                let ev = v["lastUserInput"]
                    .as_str()
                    .or_else(|| v["prompt"].as_str())
                    .unwrap_or("");
                let turn_path = harness_core::storage::own_state_dir(&cwd_path).join("agent_turn.json");
                let mut data: serde_json::Value = fs::read_to_string(&turn_path)
                    .ok()
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .filter(|val: &serde_json::Value| val.is_object())
                    .unwrap_or_else(|| serde_json::json!({"hosts": {}}));
                if !data.get("hosts").map_or(false, serde_json::Value::is_object) {
                    data["hosts"] = serde_json::json!({});
                }
                let host = data["hosts"]
                    .as_object_mut()
                    .unwrap()
                    .entry(sid.to_string())
                    .or_insert_with(|| serde_json::json!({"turn": 0, "events": []}));
                if !host.is_object() {
                    *host = serde_json::json!({"turn": 0, "events": []});
                }
                bound_session = host["session"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from);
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
                    let now_secs = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs_f64())
                        .unwrap_or(0.0);
                    host["turn"] = serde_json::json!(n);
                    host["turn_at"] = serde_json::json!(now_secs);
                    if !ev.is_empty() {
                        if !host.get("events").map_or(false, serde_json::Value::is_array) {
                            host["events"] = serde_json::json!([]);
                        }
                        if let Some(arr) = host["events"].as_array_mut() {
                            arr.push(serde_json::json!(ev));
                        }
                    }
                    let bound = bound_session.as_deref().unwrap_or("none yet");
                    if let Some(parent) = turn_path.parent() {
                        let _ = harness_core::storage::make_dirs(parent);
                    }
                    let _ = fs::write(&turn_path, serde_json::to_string_pretty(&data).unwrap_or_default());
                    computed_turn = format!("AGENT TURN {n} starts | harness session: {bound}");
                }
                &computed_turn
            }
        };
        if agent == "antigravity" {
            if let Some(sess) = bound_session.as_deref() {
                harness_core::engine::r4::host::ensure_antigravity_desk_for(&cwd, sess);
            }
        }
        if let Some(resp) = harness_desk::hooks::evaluate_new_turn_hook(agent, &cwd, sid, turn_out) {
            println!("{resp}");
        }
        return ExitCode::SUCCESS;
    }

    if args.first().map(|s| s.as_str()) == Some("--hook-stop") {
        let mut raw = String::new();
        let _ = io::stdin().read_to_string(&mut raw);
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap_or_else(|_| serde_json::json!({}));
        let fallback_cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let cwd_path = harness_desk::hooks::resolve_hook_workspace(&v, &fallback_cwd);
        if harness_desk::hooks::is_terminal_only_project(&cwd_path) {
            let now_secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
            let _ = harness_desk::hooks::record_hook_stop(&cwd_path, &v, now_secs);
        }
        println!("{{}}");
        return ExitCode::SUCCESS;
    }

    if args.first().map(|s| s.as_str()) == Some("--hook-pretool") {
        let agent = args.get(1).map(|s| s.as_str()).unwrap_or("antigravity");
        let mut raw = String::new();
        let _ = io::stdin().read_to_string(&mut raw);
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap_or_else(|_| serde_json::json!({}));
        let cwd_path = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let ws_path = harness_desk::hooks::resolve_hook_workspace(&v, &cwd_path);
        if !harness_desk::hooks::is_terminal_only_project(&ws_path) {
            // Comment (invariant): PM-445 G6: a chat outside every project is not guarded by any project, so a call that reaches into one is refused here, as pretooluse_hook.py reached_project refuses it
            let tin = if v["tool_input"].is_null() { &v["toolCall"]["args"] } else { &v["tool_input"] };
            let tname = v["toolCall"]["name"].as_str().or_else(|| v["tool_name"].as_str()).unwrap_or("");
            if let Some(why) = harness_core::engine::r2::hookreach::outside_decision(&ws_path, tname, tin) {
                println!("{}", harness_desk::hooks::format_hook_json(agent, &harness_desk::hooks::HookDecision::Deny(why)));
                return ExitCode::SUCCESS;
            }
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
        return open_menu(&ws);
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
        use harness_desk::one_server::{in_background, start_background, stop_running};
        let has = |f: &str| args.iter().any(|a| a == f);
        let res = if has("--stop") {
            stop_running().map(|ran| println!("{}", if ran { "The web page server is stopped." } else { "No web page server is running." }))
        } else if in_background(has("--background"), has("--foreground"), io::stdout().is_terminal()) {
            start_background(&ws, port, lan, auto_open).map(|url| println!("Terminal Only Web UI: {url}\n  It runs in the background, so this window is free; 'llm_harness --ui --stop' ends it."))
        } else {
            harness_desk::web::serve_ui(&ws, port, lan, auto_open)
        };
        if let Err(e) = res {
            eprintln!("UI SERVER ERROR: {e}");
            return ExitCode::from(1);
        }
        return ExitCode::SUCCESS;
    }

    if args.iter().any(|a| a == "--export-ui") {
        let mut ws = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut out_dir = PathBuf::from("ui_dist");
        let mut i = 0;
        while i < args.len() {
            if args[i] == "--workspace" && i + 1 < args.len() {
                ws = PathBuf::from(&args[i + 1]);
                i += 2;
            } else if args[i] == "--export-ui" && i + 1 < args.len() && !args[i + 1].starts_with("--") {
                out_dir = PathBuf::from(&args[i + 1]);
                i += 2;
            } else {
                i += 1;
            }
        }
        match harness_desk::web::export_static_bundle(&ws, &out_dir) {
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
        // Comment (order): noted before a repeated event returns early, so every message of the user's is noted
        harness_core::engine::r3::said::note_from_env();
        let turn_path = harness_core::storage::own_state_dir(&ws).join("agent_turn.json");
        let mut data: serde_json::Value = fs::read_to_string(&turn_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .filter(|val: &serde_json::Value| val.is_object())
            .unwrap_or_else(|| serde_json::json!({"hosts": {}}));
        if !data.get("hosts").map_or(false, serde_json::Value::is_object) {
            data["hosts"] = serde_json::json!({});
        }
        let host = data["hosts"]
            .as_object_mut()
            .unwrap()
            .entry(hid.clone())
            .or_insert_with(|| serde_json::json!({"turn": 0, "events": []}));
        if !host.is_object() {
            *host = serde_json::json!({"turn": 0, "events": []});
        }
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
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);
        host["turn"] = serde_json::json!(next_turn);
        host["turn_at"] = serde_json::json!(now_secs);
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

    if args.iter().any(|a| a == "--sessions") {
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
        let st = harness_desk::web::build_ui_state(&ws);
        println!("=== SESSIONS ({}) ===", st.sessions.len());
        for s in &st.sessions {
            let role_lbl = match &s.lens {
                Some(l) => format!("{}+lens:{l}", s.roles.join("+")),
                None => s.roles.join("+"),
            };
            println!(
                "  {} [{} | {}] | aim: {}",
                s.name,
                role_lbl,
                s.status,
                if s.aim.is_empty() { &s.brief } else { &s.aim }
            );
        }
        return ExitCode::SUCCESS;
    }

    if args.iter().any(|a| a == "--notes") {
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
        let st = harness_desk::web::build_ui_state(&ws);
        println!("=== NOTES ({}) ===", st.notes.len());
        for n in &st.notes {
            if n.owner.is_empty() {
                println!("  [{}] {}", n.id, n.brief);
            } else {
                println!("  [{}] ({}) {}", n.id, n.owner, n.brief);
            }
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

    if args.iter().any(|a| a == "--team") {
        let mut ws = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut sub = "show".to_string();
        let mut i = 0;
        while i < args.len() {
            if args[i] == "--workspace" && i + 1 < args.len() {
                ws = PathBuf::from(&args[i + 1]);
                i += 2;
            } else if args[i] == "--team" {
                if i + 1 < args.len() && !args[i + 1].starts_with("--") {
                    sub = args[i + 1].clone();
                    i += 2;
                } else {
                    i += 1;
                }
            } else {
                i += 1;
            }
        }
        match sub.as_str() {
            "show" => {
                print!("{}", harness_desk::web::format_team_preview(&ws));
                return ExitCode::SUCCESS;
            }
            "approve" | "launch" => {
                let spawn = sub == "launch";
                match harness_desk::web::approve_team_proposal_with_launch(&ws, spawn) {
                    Ok((_, actions)) => {
                        println!("[TEAM APPROVED] {}", actions.join("; "));
                        return ExitCode::SUCCESS;
                    }
                    Err(e) => {
                        eprintln!("[TEAM ERROR] {e}");
                        return ExitCode::from(1);
                    }
                }
            }
            "reject" => match harness_desk::web::reject_team_proposal(&ws) {
                Ok(_) => {
                    println!("[TEAM REJECTED]");
                    return ExitCode::SUCCESS;
                }
                Err(e) => {
                    eprintln!("[TEAM ERROR] {e}");
                    return ExitCode::from(1);
                }
            },
            "review" => {
                print!("{}", harness_desk::web::format_team_preview(&ws));
                print!("Approve (y), Approve + launch worktrees (l), Reject (r), or Quit (q)? ");
                let _ = std::io::Write::flush(&mut io::stdout());
                let mut ans = String::new();
                let _ = io::stdin().read_line(&mut ans);
                match ans.trim().to_ascii_lowercase().as_str() {
                    "y" | "yes" | "l" | "launch" => {
                        let spawn = matches!(ans.trim().to_ascii_lowercase().as_str(), "l" | "launch");
                        match harness_desk::web::approve_team_proposal_with_launch(&ws, spawn) {
                            Ok((_, actions)) => {
                                println!("[TEAM APPROVED] {}", actions.join("; "));
                                return ExitCode::SUCCESS;
                            }
                            Err(e) => {
                                eprintln!("[TEAM ERROR] {e}");
                                return ExitCode::from(1);
                            }
                        }
                    }
                    "r" | "reject" => match harness_desk::web::reject_team_proposal(&ws) {
                        Ok(_) => {
                            println!("[TEAM REJECTED]");
                            return ExitCode::SUCCESS;
                        }
                        Err(e) => {
                            eprintln!("[TEAM ERROR] {e}");
                            return ExitCode::from(1);
                        }
                    },
                    _ => {
                        println!("[TEAM] no change.");
                        return ExitCode::SUCCESS;
                    }
                }
            }
            other => {
                eprintln!("llm_harness: unknown --team subcommand '{other}' (expected show|review|approve|launch|reject)");
                return ExitCode::from(2);
            }
        }
    }

    if args.iter().any(|a| a == "--mcp-http") {
        match harness_mcp::http::run_cli(&args) {
            Ok(()) => return ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("llm_harness: --mcp-http failed: {e}");
                return ExitCode::from(1);
            }
        }
    }

    if args.iter().any(|a| a == "--mcp-run") {
        match harness_mcp::admin::run_cli(&args) {
            Ok(out) => {
                print!("{out}");
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("llm_harness: --mcp-run failed: {e}");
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
                if merged.ends_with('\n') {
                    print!("{merged}");
                } else {
                    println!("{merged}");
                }
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("llm_harness: --merge-tokens failed: {e}");
                return ExitCode::from(1);
            }
        }
    }

    // No option, or only --workspace <dir>: the menu at a terminal, the engine for a piped script.
    let mut ws = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut others = false;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--workspace" && i + 1 < args.len() {
            ws = PathBuf::from(&args[i + 1]);
            i += 2;
        } else {
            others = true;
            i += 1;
        }
    }

    // Comment (decision): the engine knows more options than this file (--merge, --swarm-watch, --context-export), and refusing them here broke those (2026-12-23); it names an option nobody knows and lists the real ones
    if others {
        return engine(&args);
    }

    // Comment (constraint): never call read_to_end() on an interactive TTY (e.g. --menu / --launch),
    // because stdin never sends EOF and blocks forever before the interactive menu opens.
    if io::stdin().is_terminal() {
        return open_menu(&ws);
    }

    // Comment (constraint): the engine answers --workspace without another option with its card and never reads stdin, so the folder is entered instead; the script's own @WORKSPACE still wins
    if let Err(e) = env::set_current_dir(&ws) {
        eprintln!("llm_harness: {}: {e}", ws.display());
        return ExitCode::from(1);
    }
    engine(&[])
}
