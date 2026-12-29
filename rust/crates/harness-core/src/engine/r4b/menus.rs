// /llm_harness/rust/crates/harness-core/src/engine/r4b/menus.rs
// harness.py 24904-25303: the run.cmd / run.sh menu (pages, projects, sessions, unfinished work, chat URLs, the handshake, status, the allowlist, settings, trust, a project's screen), run_cli_as, and the handshake itself; arg_value (harness.py 25804) is here too, beside run_cli_as, since both go through sys_argv.

use super::stubs::*;
#[allow(unused_imports)]
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use crate::engine::r3::*;
use serde_json::Value;
use std::io::{IsTerminal, Write};
use std::path::Path;

fn stdout_tty() -> bool {
    std::io::stdout().is_terminal()
}

/// shutil.get_terminal_size((88, 30))[0]
// Comment (workaround): without a crate there is no portable console size query; COLUMNS is read as Python reads it first, else the fallback 88
fn terminal_columns() -> usize {
    env("COLUMNS").and_then(|s| s.trim().parse().ok()).filter(|n: &usize| *n > 0).unwrap_or(88)
}

fn isdigit(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

fn last_active(r: &Value) -> f64 {
    py_float(vget(r, "last_active"))
}

/// Session names newest first by last_active.
fn names_newest(reg: &Value) -> Vec<String> {
    let mut names: Vec<String> = reg.as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default();
    names.sort_by(|a, b| last_active(vget(reg, b)).partial_cmp(&last_active(vget(reg, a))).unwrap_or(std::cmp::Ordering::Equal));
    names
}

/// Draw a clean page header for the interactive menu, clearing the terminal when interactive.
pub fn menu_page(title: &str, subtitle: &str, detail: &str) {
    let width = 40.max(88.min(terminal_columns().saturating_sub(2)));
    if stdout_tty() {
        write_out(&format!("\x1b]0;llm_harness - {title}\x07\x1b[H\x1b[2J"));
        let _ = std::io::stdout().flush();
    }
    println!("{}{}", paint(&format!(" LLM_HARNESS  {title} "), "1;7"), if subtitle.is_empty() { String::new() } else { format!("  {}", paint(subtitle, "36")) });
    if !detail.is_empty() {
        println!("{}", paint(&format!("  {detail}"), "2"));
    }
    println!("{}", paint(&"-".repeat(width), "2"));
}

/// Pause after a menu action's output when running interactively.
pub fn menu_pause() {
    if stdout_tty() {
        let _ = ask_line(&paint("\n  press Enter to return to the menu ", "2"));
    }
}

/// The project list: -> the folder the user chose or pasted, or None to quit.
pub fn menu_projects() -> Option<String> {
    let mut notice = String::new();
    loop {
        let listed = merge_project_entries(vget(&load_json(Path::new(&projects_path()), serde_json::json!({})), "projects"), None);
        // Comment (decision): the owner's menu stayed black for minutes, stuck in os.path.isdir on one listed folder (traceback, 2026-12-09); a folder that does not answer in time stays listed, marked, instead of holding the whole menu
        let paths: Vec<String> = listed.as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default();
        let reach = dirs_reachable(&paths, None);
        let reach_of = |p: &str| reach.iter().find(|(q, _)| q == p).and_then(|x| x.1);
        let mut known: Vec<(String, Value)> = listed.as_object().map(|m| m.iter().filter(|(p, _)| reach_of(p) != Some(false)).map(|(p, r)| (p.clone(), r.clone())).collect()).unwrap_or_default();
        known.sort_by(|a, b| py_float(vget(&b.1, "last_used")).partial_cmp(&py_float(vget(&a.1, "last_used"))).unwrap_or(std::cmp::Ordering::Equal));
        menu_page(&format!("v{VERSION} | projects"), &if known.is_empty() { "no projects yet".to_string() } else { format!("{} project(s)", known.len()) }, "");
        if !notice.is_empty() {
            crate::engine::common::print(&format!("  {notice}\n"));
            notice.clear();
        }
        crate::engine::common::print(&paint("  PROJECTS", "1;36"));
        if !known.is_empty() {
            for (i, (p, r)) in known.iter().enumerate() {
                let warn = if reach_of(p) == Some(true) { String::new() } else { format!("   {}", paint("[not reachable right now: a network, sleeping or removed drive?]", "33")) };
                crate::engine::common::print(&format!("  {} {}  {}{}", paint(&format!("{:2})", i + 1), "1;36"), p, paint(&format!("(last used {})", ago_text(py_float(vget(r, "last_used")))), "2"), warn));
            }
        } else {
            crate::engine::common::print(&paint("  no project used yet: paste a project folder path to start", "2"));
        }
        println!("\n{}", paint("  ACTIONS", "1;35"));
        println!("  {} paste a project folder path", paint(" p)", "1;33"));
        println!("  {} paste mode, for windows that cannot paste a script", paint(" s)", "1;33"));
        println!("  {} pull and update the harness", paint(" u)", "1;33"));
        println!("  {} optional tools: full or minimal install, swarm hosts", paint(" o)", "1;33"));
        println!("  {} quit\n", paint(" q)", "1;31"));
        LAUNCH_WATCH.store(false, std::sync::atomic::Ordering::SeqCst);
        let ans = ask_line(&paint("choose: ", "1;36"))?;
        let low = ans.to_lowercase();
        if ["q", "quit", "exit"].contains(&low.as_str()) {
            return None;
        }
        if low == "s" {
            run_clipboard_script();
            menu_pause();
            continue;
        }
        if low == "o" {
            let _ = setup_tools_menu();
            menu_pause();
            continue;
        }
        if low == "u" {
            if update_install(true) == 0 {
                // Comment (constraint): this menu is the code loaded before the update; chats load harness.py afresh on every call, so only the menu needs a restart
                println!("{}", paint("  UPDATED: chats run the new harness from their next call; restart run.cmd (run.sh) for the new menu", "32"));
            }
            menu_pause();
            continue;
        }
        if isdigit(&ans) && ans.parse::<usize>().map(|n| n >= 1 && n <= known.len()).unwrap_or(false) {
            let pick = known[ans.parse::<usize>().unwrap() - 1].0.clone();
            if dirs_reachable(&[pick.clone()], None)[0].1 != Some(true) {
                let msg = format!("{pick} does not answer right now (its drive may be disconnected or asleep); connect it and choose it again");
                crate::engine::common::print(&format!("  {}", paint(&msg, "33")));
                notice = paint(&msg, "33");
                continue;
            }
            return Some(pick);
        }
        let mut path = ans.clone();
        if low == "p" {
            path = ask_line(&paint("project folder path: ", "1;36"))?;
        }
        let path = path.trim().trim_matches('"').to_string();
        if path.is_empty() {
            continue;
        }
        let expanded = if path == "~" || path.starts_with("~/") || path.starts_with("~\\") { format!("{}{}", env("USERPROFILE").or_else(|| env("HOME")).unwrap_or_else(|| "~".into()), &path[1..]) } else { path };
        let full = abspath(&expanded);
        if isdir(&full) {
            return Some(full);
        }
        notice = paint(&format!("not a folder: {full}"), "1;31");
        println!("  {notice}");
    }
}

/// Print this project's sessions, newest first, with the chat URL of each. -> their names in the order printed.
pub fn menu_sessions() -> Vec<String> {
    let reg = load_json(Path::new(&sessions_path()), serde_json::json!({}));
    let names = names_newest(&reg);
    if names.is_empty() {
        println!("  no sessions yet");
    }
    for (i, n) in names.iter().enumerate() {
        let r = vget(&reg, n);
        let sc = vget(r, "scope");
        let aim = vget(r, "aim").as_str().filter(|s| !s.is_empty()).unwrap_or("not set");
        let scope = if truthy(sc) { vget(sc, "aim").as_str().filter(|s| !s.is_empty()).unwrap_or("held").to_string() } else { "none".into() };
        println!("  {}) {} | aim: {} | last {} | write scope: {}", i + 1, n, aim, ago_text(last_active(r)), scope);
        if valid_link(vget(r, "link").as_str()) {
            println!("       chat URL: {}", vget(r, "link").as_str().unwrap_or("").trim());
        } else if truthy(vget(r, "host_session_id")) {
            println!("       chat URL: none ({} session {})", vget(r, "host").as_str().filter(|s| !s.is_empty()).unwrap_or("agent"), py_str(vget(r, "host_session_id")));
        } else {
            println!("       chat URL: none");
        }
    }
    names
}

/// What session n is in the middle of. -> (the reasons, the files it changed and has not committed).
pub fn session_unfinished(n: &str, r: &Value, t: &Value, changes: bool) -> (Vec<String>, Vec<String>) {
    let cp = vget(t, "checkpoint");
    let mut why: Vec<String> = vec![];
    let git = g(&MODE) == "git";
    if truthy(vget(r, "scope")) {
        why.push(format!("holds files ({})", vget(vget(r, "scope"), "aim").as_str().filter(|s| !s.is_empty()).unwrap_or("write scope")));
    }
    let pend = if git && changes { own_uncommitted(n) } else { vec![] };
    if !pend.is_empty() {
        let shown: Vec<String> = pend.iter().take(5).map(|p| format!("/{p}")).collect();
        why.push(format!("{} file(s) changed but not committed: {}", pend.len(), shown.join(", ") + if pend.len() > 5 { ", ..." } else { "" }));
    }
    if truthy(vget(r, "waiting")) {
        why.push("waits on files another chat holds".into());
    }
    if truthy(vget(r, "waiting_msg")) {
        why.push("waits for a reply".into());
    }
    if truthy(vget(r, "delegated")) {
        let to: Vec<String> = vget(r, "delegated").as_array().map(|a| a.iter().map(|d| py_str(vget(d, "to"))).collect()).unwrap_or_default();
        why.push(format!("handed work to {}, waiting for its @RETURN", to.join(", ")));
    }
    if truthy(vget(r, "borrowed")) {
        let from: Vec<String> = vget(r, "borrowed").as_array().map(|a| a.iter().map(|b| py_str(vget(b, "from"))).collect()).unwrap_or_default();
        why.push(format!("holds {}'s work", from.join(", ")));
    }
    let branch = vget(cp, "branch").as_str().unwrap_or("");
    if git && vget(t, "session").as_str() == Some(n) && !branch.is_empty() {
        let base = vget(cp, "base_branch").as_str().filter(|s| !s.is_empty()).unwrap_or("HEAD");
        let (rc, out, _) = run_git(&["rev-list", "--count", &format!("{base}..{branch}")]);
        if rc == 0 && !["", "0"].contains(&out.trim()) {
            why.push(format!("{} trusted commit(s) on {} not reviewed yet (--trust review)", out.trim(), branch));
        }
    }
    (why, pend)
}

/// Where to continue a session: its chat URL, else its host session, else a plain hint.
pub fn continue_in(r: &Value) -> String {
    let link = vget(r, "link").as_str();
    if valid_link(link) {
        return link.unwrap_or("").trim().to_string();
    }
    if truthy(vget(r, "host_session_id")) {
        format!("{} session {}", vget(r, "host").as_str().filter(|s| !s.is_empty()).unwrap_or("agent"), py_str(vget(r, "host_session_id")))
    } else {
        "its chat (no URL on file)".into()
    }
}

/// Sessions of this project in the middle of something, with where to continue each, and the commits not pushed. -> how many sessions it listed.
pub fn menu_unfinished() -> usize {
    let reg = load_json(Path::new(&sessions_path()), serde_json::json!({}));
    let t = vget(&load_json(Path::new(&trust_path()), serde_json::json!({})), &trust_key()).clone();
    let mut shown = 0;
    for n in names_newest(&reg) {
        let r = vget(&reg, &n);
        let why = session_unfinished(&n, r, &t, true).0;
        if why.is_empty() {
            continue;
        }
        shown += 1;
        println!("  {} | aim: {} | last {}", n, vget(r, "aim").as_str().filter(|s| !s.is_empty()).unwrap_or("not set"), ago_text(last_active(r)));
        println!("       {}", why.join("; "));
        println!("       continue it in: {}", continue_in(r));
    }
    if shown == 0 {
        println!("  no session is in the middle of something");
    }
    if g(&MODE) == "git" && upstream_ref().0 == 0 {
        let (rc, out, _) = run_git(&["rev-list", "--count", "@{u}..HEAD"]);
        if rc == 0 && !["", "0"].contains(&out.trim()) {
            println!("  not pushed: this checkout's branch has {} commit(s) its upstream lacks", out.trim());
        }
    }
    shown
}

/// User-only command: harness.py --workspace <folder> --unfinished.
pub fn unfinished_cli() {
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() {
        println!("usage: harness.py --workspace <project folder> --unfinished | {err}");
        return;
    }
    menu_unfinished();
}

pub fn menu_set_link() {
    let names = menu_sessions();
    if names.is_empty() {
        return;
    }
    let pick = ask_line("session number to set the chat URL of (Enter to cancel): ").unwrap_or_default();
    let Some(i) = pick.parse::<usize>().ok().filter(|i| isdigit(&pick) && *i >= 1 && *i <= names.len()) else { return };
    let link = ask_line("chat URL (the page address of that chat): ").unwrap_or_default();
    if !link.is_empty() && valid_link(Some(&link)) {
        let _ = store_chat_link(&names[i - 1], &link);
        println!("  saved for {}", names[i - 1]);
    } else if !link.is_empty() {
        println!("  not saved: a chat URL starts with http:// or https://");
    }
}

/// The chat handshake, with the clipboard offer, exactly as a run with --workspace prints it.
pub fn menu_handshake(shell: &str) {
    with_output_tee(&|| {
        handshake(&abspath("."), shell);
        offer_copy(Some("a new chat session"));
    });
}

pub fn menu_status() {
    let st = load_state();
    print_goal(&st);
    // Comment (workaround): Python caught any Exception from the git report; a Rust panic is caught the same way
    let r = std::panic::catch_unwind(|| {
        if g(&MODE) == "git" {
            git_status_report();
            footer_rules_print(&["INSTALL STALE"]);
        }
    });
    if let Err(e) = r {
        let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
        println!("  status unavailable: {msg}");
    }
}

/// Run one of the user-only command-line functions from the menu exactly as it would be typed: its arguments are put in sys.argv for the call.
pub fn run_cli_as(cli: fn(), flag: &str, words: &[String]) {
    let saved = SYS_ARGV.lock().unwrap().clone();
    let argv0 = sys_argv().into_iter().next().unwrap_or_default();
    let mut v = vec![argv0, "--workspace".into(), abspath("."), flag.to_string()];
    v.extend(words.iter().cloned());
    *SYS_ARGV.lock().unwrap() = Some(v);
    let r = std::panic::catch_unwind(cli);
    *SYS_ARGV.lock().unwrap() = saved;
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

fn w(words: &[&str]) -> Vec<String> {
    words.iter().map(|s| s.to_string()).collect()
}

/// The programs auto-shell may run in this project: show, allow one, clear.
pub fn menu_allowlist() {
    loop {
        run_cli_as(agent_allow_cli, "--agent-allow", &w(&["list"]));
        println!("  a) allow a program     c) clear the list     b) back");
        let Some(ans) = ask_line("choose: ") else { return };
        let low = ans.to_lowercase();
        if ["", "b", "back"].contains(&low.as_str()) {
            return;
        }
        if low == "a" {
            let exe = ask_line("program name (for example pytest): ").unwrap_or_default();
            if exe.is_empty() {
                continue;
            }
            let Some(pattern) = ask_line("argument pattern, a regular expression the whole argument string must match (Enter = no arguments, .* = any arguments): ") else { return };
            let mut words = vec![exe];
            if !pattern.is_empty() {
                words.push(pattern);
            }
            run_cli_as(agent_allow_cli, "--agent-allow", &words);
        } else if low == "c" && ask_line("clear the whole list? type y to confirm: ").unwrap_or_default().to_lowercase() == "y" {
            run_cli_as(agent_allow_cli, "--agent-allow", &w(&["clear"]));
        }
    }
}

/// The switches that are kept per project on this machine.
pub fn menu_settings() {
    let switches: [(&str, &str, fn(), fn() -> bool, &str); 5] = [
        ("1", "--compact", compact_cli, compact_on, "compaction-aware standing rules"),
        ("2", "--auto", auto_cli, auto_on, "the AUTO status line"),
        ("3", "--steward", steward_cli, steward_on, "the backlog and review rule"),
        ("4", "--step", step_cli, step_on, "step mode (the AI stops after each request instead of going on through the backlog)"),
        ("5", "--experimental-context", experimental_context_cli, experimental_context, "experimental context mode (every project on this machine): outputs kept under the host's limit with @MORE, notes every prompt"),
    ];
    // Comment (decision): session surgery has three modes, so its item steps off -> shadow -> on -> off instead of flipping; it stays apart from item 5 (owner 2026-12-13: the two switches stay separate)
    let surgery_next = |m: &str| match m { "off" => "shadow", "shadow" => "on", _ => "off" };
    loop {
        println!("\n  settings for this project on this machine:");
        for (key, _, _, on, label) in switches.iter() {
            println!("  {key}) {label}: {}", if on() { "ON" } else { "OFF" });
        }
        println!("  6) session surgery (every project on this machine; off, shadow measures only, on trims a woken swarm worker's session): {}", session_surgery().to_uppercase());
        let mode = crate::engine::r3::switches::work_mode();
        println!("  7) who works on it (one-machine: just you, on this computer only, no routine GitHub checks; solo: just you, on several computers, a check every 30 minutes; collab: other people too, a check every minute): {}", mode.map_or("NOT SET".to_string(), |m| m.word().to_uppercase()));
        println!("  type a number to switch it, b to go back");
        let Some(ans) = ask_line("choose: ") else { return };
        if ["", "b", "back"].contains(&ans.to_lowercase().as_str()) {
            return;
        }
        if ans == "7" {
            run_cli_as(solo_cli, "--work-mode", &w(&[mode.map_or(crate::session::WorkMode::OneMachine, |m| m.next()).word()]));
        }
        if ans == "6" {
            run_cli_as(session_surgery_cli, "--session-surgery", &w(&[surgery_next(&session_surgery())]));
        }
        for (key, flag, cli, on, _) in switches.iter() {
            if ans == *key {
                run_cli_as(*cli, flag, &w(&[if on() { "off" } else { "on" }]));
            }
        }
    }
}

/// Trust one chat a host app runs to apply its own edits and commits while you are away, or switch trust off.
pub fn menu_trust() {
    run_cli_as(trust_cli, "--trust", &w(&["show"]));
    let reg = load_json(Path::new(&sessions_path()), serde_json::json!({}));
    let hosted: Vec<String> = names_newest(&reg).into_iter().filter(|n| truthy(vget(vget(&reg, n), "host_session_id"))).collect();
    for (i, n) in hosted.iter().enumerate() {
        let r = vget(&reg, n);
        println!("  {}) {} | aim: {} | last {} | {} session {}", i + 1, n, vget(r, "aim").as_str().filter(|s| !s.is_empty()).unwrap_or("not set"), ago_text(last_active(r)), vget(r, "host").as_str().filter(|s| !s.is_empty()).unwrap_or("agent"), py_str(vget(r, "host_session_id")));
    }
    if hosted.is_empty() {
        println!("  no chat a host app runs has worked in this project yet");
    }
    println!("  type a number to trust that chat, o to switch trust off, r to review trusted work (keep, discard or roll it back, or bring back earlier discarded work), b to go back");
    let Some(ans) = ask_line("choose: ") else { return };
    let low = ans.to_lowercase();
    if ["", "b", "back"].contains(&low.as_str()) {
        return;
    }
    if low == "r" {
        run_cli_as(trust_cli, "--trust", &w(&["review"]));
    } else if low == "o" {
        run_cli_as(trust_cli, "--trust", &w(&["off"]));
    } else if isdigit(&ans) && ans.parse::<usize>().map(|i| i >= 1 && i <= hosted.len()).unwrap_or(false) {
        let hours = ask_line("for how many hours (Enter = no end time, until you switch it off): ");
        let fit = sandbox_hint(None).0;
        // Comment (decision): owner 2026-12-06: Enter takes the image that fits the project, so trust gets a sandbox by default (the trust command checks Docker and goes on without one when it is down)
        let image = match (&hours, &fit) {
            (None, _) => None,
            (Some(_), Some(f)) => ask_line(&format!("sandbox for its @RUN (Enter = Docker image {f}, which fits this project, used when Docker is running; n = no sandbox: @RUN keeps to the allowlist; or type another image): ")),
            (Some(_), None) => ask_line("Docker image of a sandbox for its @RUN, for example python:3.12-slim (Enter = no sandbox: @RUN keeps to the allowlist): "),
        };
        if let (Some(image), Some(hours)) = (image, hours) {
            let img = image.trim().to_string();
            let sb: Vec<String> = if ["n", "no"].contains(&img.to_lowercase().as_str()) || (img.is_empty() && fit.is_none()) { w(&["--no-sandbox"]) } else if !img.is_empty() { vec!["--sandbox".into(), img] } else { vec![] };
            let mut words = vec![hosted[ans.parse::<usize>().unwrap() - 1].clone()];
            if !hours.trim().is_empty() {
                words.push(hours.trim().to_string());
            }
            words.extend(sb);
            run_cli_as(trust_cli, "--trust", &words);
        }
    }
}

/// One project's screen. -> 'back' or 'quit'.
pub fn menu_project(path: &str, shell: &str) -> &'static str {
    let err = enter_workspace(Some(path.to_string().as_str()));
    if !err.is_empty() {
        println!("  {}", paint(&err, "1;31"));
        return "back";
    }
    let solo = solo_state();
    let has_on = match &solo { Value::Object(m) => m.contains_key("on"), Value::String(s) => s.contains("on"), Value::Array(a) => a.iter().any(|x| x.as_str() == Some("on")), _ => false };
    if g(&MODE) == "git" && !has_on {
        let ans = ask_line("  who works on this project: just you on this computer (o: one machine), just you on several computers (s: solo) or other people too (c: collaboration)? [o/s/c, Enter to ask later]: ").unwrap_or_default().trim().to_lowercase();
        if let Some(m) = crate::session::WorkMode::ALL.into_iter().find(|m| ans.len() == 1 && m.word().starts_with(&ans)) {
            run_cli_as(solo_cli, "--work-mode", &w(&[m.word()]));
        }
    }
    loop {
        let st = load_state();
        let proj_abs = abspath(".");
        let proj_name = { let b = basename(&proj_abs); if b.is_empty() { proj_abs.clone() } else { b.to_string() } };
        let last = if truthy(vget(&st, "last_id")) { format!("[{}]", py_str(vget(&st, "last_id"))) } else { "none".into() };
        let nsess = load_json(Path::new(&sessions_path()), serde_json::json!({})).as_object().map(|m| m.len()).unwrap_or(0);
        let sub = format!("{} | last script: {} | sessions: {}", mode_label(), last, nsess);
        menu_page(&proj_name, &sub, &proj_abs);
        println!("{}", paint("  WORKSPACE & CHATS", "1;36"));
        let item = |k: &str, c: &str, label: &str, d: &str| println!("  {} {}{}", paint(k, c), label, paint(d, "2"));
        item(" 1)", "1;36", "initialize project  ", "- print what a new chat needs; paste it into a new chat");
        item(" 2)", "1;36", "sessions            ", "- aim, write scope and chat URL");
        item(" 3)", "1;36", "set chat URL        ", "- update a session's chat address");
        item(" 4)", "1;36", "notes               ", "- project notes");
        item(" 5)", "1;36", "status              ", "- goal and git");
        item("10)", "1;36", "unfinished          ", "- sessions holding files or work not committed, reviewed or pushed");
        println!("\n{}", paint("  CONTROL & AUTOMATION", "1;35"));
        item(" 6)", "1;35", "auto-shell          ", "- the programs auto-shell may run");
        item(" 7)", "1;35", "settings            ", "- compaction, auto line, steward");
        item(" 8)", "1;35", "trust and review    ", "- let a chat edit/commit while away; r reviews (keep/discard/rollback)");
        item(" 9)", "1;35", "tell a chat         ", "- send a message seen at the chat's next step");
        println!("\n  {} back to projects     {} quit\n", paint(" b)", "1;33"), paint("q)", "1;31"));
        let Some(ans) = ask_line(&paint("choose: ", "1;36")) else { return "quit" };
        let low = ans.to_lowercase();
        if ["q", "quit", "exit"].contains(&low.as_str()) {
            return "quit";
        }
        if low == "b" || low == "back" {
            return "back";
        }
        match ans.as_str() {
            "1" => { menu_page(&proj_name, "initialize project", ""); menu_handshake(shell); menu_pause(); }
            "2" => { menu_page(&proj_name, "sessions", ""); menu_sessions(); menu_pause(); }
            "3" => { menu_page(&proj_name, "set chat URL", ""); menu_set_link(); menu_pause(); }
            "4" => { menu_page(&proj_name, "notes", ""); print_workspace_notes(None); menu_pause(); }
            "5" => { menu_page(&proj_name, "status", ""); menu_status(); menu_pause(); }
            "6" => { menu_page(&proj_name, "auto-shell allowlist", ""); menu_allowlist(); }
            "7" => { menu_page(&proj_name, "settings", ""); menu_settings(); }
            "8" => { menu_page(&proj_name, "trust and review", ""); menu_trust(); }
            "9" => {
                menu_page(&proj_name, "tell a chat", "");
                let names = menu_sessions();
                let pick = if names.is_empty() { None } else { ask_line(&paint("which session (number or name, Enter cancels): ", "1;36")) };
                let sess = pick.as_ref().and_then(|p| {
                    if isdigit(p) { p.parse::<usize>().ok().filter(|i| *i > 0 && *i <= names.len()).map(|i| names[i - 1].clone()) } else if names.contains(p) { Some(p.clone()) } else { None }
                });
                let text = sess.as_ref().and_then(|s| ask_line(&paint(&format!("message for {s} (Enter cancels): "), "1;36")));
                if let (Some(s), Some(t)) = (&sess, &text) {
                    if !t.is_empty() && tell_chat(s, t) {
                        println!("{}", paint(&format!("  TOLD: the chat working as {s} sees it at its next step"), "32"));
                    }
                }
                menu_pause();
            }
            "10" => { menu_page(&proj_name, "unfinished work", ""); menu_unfinished(); menu_pause(); }
            _ => {}
        }
    }
}

/// The interactive menu: pick or paste a project, then work with it by number.
pub fn menu_cli() -> i32 {
    // Comment (decision): there is one menu for a person at a terminal, the arrow-key one in llm_harness; this one answers piped input and installs without that program
    let newer = std::env::current_exe().ok().map(|p| p.with_file_name(if cfg!(windows) { "llm_harness.exe" } else { "llm_harness" })).filter(|p| p.is_file());
    if let Some(bin) = newer.filter(|_| std::io::IsTerminal::is_terminal(&std::io::stdin())) {
        if let Ok(st) = std::process::Command::new(bin).arg("--menu").status() {
            return st.code().unwrap_or(0);
        }
    }
    if cfg!(windows) {
        // Comment (workaround): os.system("") starts cmd.exe once, which leaves the console processing ANSI colour codes
        let _ = std::process::Command::new("cmd").args(["/c", ""]).status();
    }
    let shell = arg_value("--shell").unwrap_or_else(|| if cfg!(windows) { "powershell".into() } else { "bash".into() }).to_lowercase();
    loop {
        let Some(path) = menu_projects() else { return 0 };
        if menu_project(&path, &shell) == "quit" {
            return 0;
        }
    }
}

pub fn handshake(workspace: &str, shell: &str) {
    // Comment (workaround): Python named its own version (sys.version); the Rust harness names the Python on PATH, or 'none' without one
    let line = format!("llm_harness v{VERSION} | python {}", python_version());
    if workspace.is_empty() {
        println!("{line} | no workspace given");
        println!("-> run: {} --workspace \"<project folder>\"", harness_call(shell));
        return;
    }
    let err = enter_workspace(Some(workspace.to_string().as_str()));
    if !err.is_empty() {
        println!("{line} | NOT READY: {err}");
        return;
    }
    let mut st = load_state();
    st["shell"] = Value::String(shell.to_string());
    let _ = save_json(Path::new(&g(&STATE_PATH)), &st);
    let journal = std::fs::read_dir(g(&HISTORY_DIR)).map(|rd| rd.flatten().filter(|e| { let n = e.file_name().to_string_lossy().into_owned(); n.ends_with(".json") && !n.starts_with('.') }).count()).unwrap_or(0);
    let last = if truthy(vget(&st, "last_id")) { format!("[{}]", py_str(vget(&st, "last_id"))) } else { "none".into() };
    println!("{} | workspace: {} | {} | last script: {} | next number: {} | journal: {}", line, abspath("."), mode_label(), last, py_int(vget(&st, "last_num")) + 1, journal);
    print_goal(&st);
    if !isfile(&g(&RULES_PATH)) {
        println!("WARNING: workflow_commands.txt is not next to harness.py ({}); standing rules cannot be printed after runs.", dirname(&SELF_PATH));
    }
    print_workspace_notes(None);
    // Comment (decision): a new chat reads only the handshake before its first script, so the sessions set up for it (@SPLIT, @UNCLAIM) are listed here, where its @SESSION line is chosen
    let reg = load_sessions_synced();
    let mut names: Vec<String> = reg.as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default();
    names.sort();
    let unclaimed: Vec<String> = names.iter().filter(|n| truthy(vget(vget(&reg, n), "unclaimed")) && session_owned_by_me(vget(&reg, n), None)).map(|n| {
        let r = vget(&reg, n);
        let created = if r.get("created_by").is_some() { py_str(vget(r, "created_by")) } else { "?".into() };
        format!("{}: {} (set up by {}; brief: {})", n, vget(r, "aim").as_str().filter(|s| !s.is_empty()).unwrap_or("no aim"), created, cprefix(vget(r, "brief").as_str().unwrap_or(""), 300))
    }).collect();
    if !unclaimed.is_empty() {
        println!("=== UNCLAIMED SESSIONS (set up for a new chat: if the task matches one, name it in the first @SESSION line; when several or none fit, ask the user): {} ===", unclaimed.join("; "));
    }
    println!("MODE: chat (human-pasted scripts; full standing rules arrive in every footer)");
    println!("{}", harness_states_line());
    print_card(shell, &abspath("."));
    // Comment (decision): the owner pasted workflow_commands.txt beside the handshake at the start of every chat; printing it here makes one paste start a chat, and the footers keep the standing rules in view after that
    print_rules_file();
}

/// The version of the Python on PATH ('none' without one).
fn python_version() -> String {
    let Some(py) = which("python3").or_else(|| which("python")) else { return "none".into() };
    let mut c = std::process::Command::new(py);
    c.args(["-c", "import sys; print(sys.version.split()[0])"]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    run_timeout(&mut c, 10.0).map(|(_, o)| String::from_utf8_lossy(&o).trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "none".into())
}

/// The value after the command-line flag name, or None (harness.py 25804).
pub fn arg_value(name: &str) -> Option<String> {
    let args: Vec<String> = sys_argv().into_iter().skip(1).collect();
    let i = args.iter().position(|a| a == name)?;
    args.get(i + 1).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe_cli() {
        let a = sys_argv();
        assert_eq!(&a[2..], &[abspath("."), "--probe".to_string(), "x".into()]);
        assert_eq!(arg_value("--probe").as_deref(), Some("x"));
        assert_eq!(arg_value("x"), None);
    }

    #[test]
    fn menu_bits() {
        run_cli_as(probe_cli, "--probe", &w(&["x"]));
        assert!(SYS_ARGV.lock().unwrap().is_none());
        let r = serde_json::json!({"scope": {"aim": "a"}, "waiting_msg": true, "delegated": [{"to": "w1"}], "host": "codex", "host_session_id": "h1"});
        assert_eq!(continue_in(&r), "codex session h1");
        assert_eq!(continue_in(&serde_json::json!({})), "its chat (no URL on file)");
    }
}
