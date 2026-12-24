// /llm_harness/rust/crates/harness-core/src/engine/r2/delegate.rs
// harness.py 9330-9437: @DELEGATE / @RETURN, NEW_UNCLAIMED, the shell a printed script is written for, a new chat's first script, and the swarm's cap and worker prompt.

use super::events::*;
use super::pyutil::*;
use super::scopechange::*;
use super::scopes::*;
use super::sessions::*;
use super::stubs::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::Mutex;

fn split_arg(arg: &str) -> (Vec<String>, String) {
    let parts: Vec<String> = arg.split('|').map(|x| x.trim().to_string()).collect();
    let to = regex::Regex::new(r"[^A-Za-z0-9_.-]+").unwrap().replace_all(&parts[0], "-").trim_matches('-').to_string();
    (parts, to)
}

fn push_list(v: &mut Value, k: &str, item: Value) {
    if v.get(k).is_none() {
        v[k] = json!([]);
    }
    if let Some(a) = v[k].as_array_mut() {
        a.push(item);
    }
}

fn slashed(paths: &[String]) -> String {
    paths.iter().map(|p| format!("/{p}")).collect::<Vec<_>>().join(", ")
}

fn union_sorted(a: Vec<String>, b: &[String]) -> Value {
    let mut s: BTreeSet<String> = a.into_iter().collect();
    s.extend(b.iter().cloned());
    json!(s.into_iter().collect::<Vec<_>>())
}

/// @DELEGATE <session> | <paths> | <task>: give another chat write access to some of this chat's files together with a task. Call inside state_lock.
pub fn hand_over_work(reg: &mut Value, me: &str, arg: &str) {
    let (parts, to) = split_arg(arg);
    let paths: Vec<String> = parts.get(1).map(|s| s.as_str()).unwrap_or("").split(',').filter(|x| !x.trim().is_empty()).map(|x| x.trim().replace('\\', "/").trim_start_matches('/').to_string()).collect();
    let task = parts.get(2..).map(|p| p.join(" | ")).unwrap_or_default().trim().to_string();
    let mine = { let s = vget(vget(reg, me), "scope"); if truthy(s) { s.clone() } else { json!({}) } };
    let held = strs(vget(&mine, "paths"));
    let mut problem = String::new();
    if !has(reg, &to) || to == me {
        problem = "no other session by that name (see the sessions list)".into();
    } else if paths.is_empty() || task.is_empty() {
        problem = "the form is @DELEGATE <session> | <paths> | <task>".into();
    } else if truthy(vget(&reg[to.as_str()], "brake")) {
        problem = format!("session {to} is braked and cannot take work on");
    } else if let Some(why) = crate::engine::r3::duty_claim_problem(&to, &reg[to.as_str()]) {
        problem = why;
    } else {
        let allowed = session_write_limit(&reg[to.as_str()], Some(reg), Some(&to));
        let out = outside_paths(&paths, allowed.as_deref());
        if !out.is_empty() {
            let rlabel = session_roles(&reg[to.as_str()], Some(reg), Some(&to)).join("+");
            let a = allowed.unwrap_or_default();
            problem = if a.is_empty() {
                format!("session {to} holds [{rlabel}], which holds no files: hand the work to a worker")
            } else {
                format!("session {} holds [{}], which claims only {}: hand {} to a worker", to, rlabel, a.join(", "), out.iter().take(4).cloned().collect::<Vec<_>>().join(", "))
            };
        } else {
            for p in &paths {
                if !held.contains(p) {
                    problem = match held.iter().find(|e| scope_path_covers(p, e)) {
                        Some(w) => format!("/{p} is only part of your scope entry '{w}': narrow your scope with @SCOPE so it lists /{p} on its own, then delegate it"),
                        None => format!("you do not hold /{} (your scope: {})", p, if held.is_empty() { "none".to_string() } else { held.join(", ") }),
                    };
                    break;
                }
            }
        }
    }
    if !problem.is_empty() {
        println!("  [DELEGATE REFUSED] {problem}");
        return;
    }
    let pending: Vec<String> = own_uncommitted(me).into_iter().filter(|r| paths.iter().any(|p| path_in(r, p))).collect();
    let left: Vec<String> = held.iter().filter(|e| !paths.contains(e)).cloned().collect();
    reg[me]["scope"] = if left.is_empty() { Value::Null } else { let mut m = mine.clone(); m["paths"] = json!(left); m };
    // Comment (decision): owner 2026-12-15: a file handed on by a session that had itself been handed it stayed in that session's inherited work, so the tree showed it in two cards; the entry stays (its @RETURN still goes to its giver) but without the files handed on
    let inh: Vec<Value> = vget(&reg[me], "inherited").as_array().cloned().unwrap_or_default().into_iter()
        .map(|d| if d.is_object() { let mut d2 = d.clone(); d2["paths"] = json!(strs(vget(&d, "paths")).into_iter().filter(|p| !paths.contains(p)).collect::<Vec<_>>()); d2 } else { d })
        .collect();
    reg[me]["inherited"] = json!(inh);
    reg[me]["handed_over"] = union_sorted(strs(vget(&reg[me], "handed_over")), &pending);
    let mut theirs = { let t = vget(&reg[to.as_str()], "scope"); if truthy(t) { t.clone() } else { json!({"aim": format!("delegated by {}: {}", me, cprefix(&task, 60)), "paths": []}) } };
    let orig = strs(vget(&theirs, "paths"));
    let mut tp = orig.clone();
    tp.extend(paths.iter().filter(|p| !orig.contains(p)).cloned());
    theirs["paths"] = json!(tp);
    reg[to.as_str()]["scope"] = theirs;
    let waiting: Vec<Value> = vget(&reg[to.as_str()], "waiting").as_array().cloned().unwrap_or_default().into_iter()
        .filter(|w| { let wp = vstr(vget(w, "path")); !(vget(w, "owner").as_str() == Some(me) && paths.iter().any(|p| path_in(&wp, p) || path_in(p, &wp))) })
        .collect();
    reg[to.as_str()]["waiting"] = json!(waiting);
    let nowv = json!({"paths": paths, "task": task, "script": CURRENT_SCRIPT.lock().unwrap().clone(), "time": crate::engine::common::now()});
    let mut a = nowv.clone();
    a["from"] = json!(me);
    push_list(&mut reg[to.as_str()], "inherited", a);
    let mut b = nowv;
    b["to"] = json!(to);
    push_list(&mut reg[me], "delegated", b);
    log_event(json!({"session": me, "kind": "delegation", "to": to, "paths": paths, "text": format!("handed you {} to do: {}. They are in your scope now{}; when done, @RETURN {} | <what was done>", slashed(&paths), task, if pending.is_empty() { "" } else { " (with the uncommitted work in them)" }, me)}));
    println!("  [DELEGATED] {} -> {}: {}{}", slashed(&paths), to, task, chat_link(&to));
}

/// A swarm worker's files leave its scope in its own registry. -> (the files, the message for its leader), or why not.
// Comment (decision): 'handover' does not help here: a worker's uncommitted changes sit in its own worktree, where the leader cannot take them over, so they must be committed to its branch first
fn give_back(reg: &mut Value, me: &str, result: &str, pending: &[String]) -> Result<(Vec<String>, String), String> {
    if result.is_empty() {
        return Err("say what was done: @RETURN <leader> | <result>".into());
    }
    if !pending.is_empty() {
        return Err(format!("these changes are not committed yet: {}; commit them first, since your branch is how your leader gets them", slashed(&pending.iter().take(8).cloned().collect::<Vec<_>>())));
    }
    let paths = strs(vget(vget(vget(reg, me), "scope"), "paths"));
    if has(reg, me) {
        reg[me]["scope"] = Value::Null;
    }
    let what = if paths.is_empty() { "no files".to_string() } else { slashed(&paths) };
    Ok((paths, format!("[RETURNED] {me} hands back {what}: {result}")))
}

/// @RETURN from a swarm worker to its own leader, whose DELEGATED record follows this worktree's registry. Call inside state_lock.
fn return_to_leader(reg: &mut Value, me: &str, leader: &str, result: &str) {
    let (paths, text) = match give_back(reg, me, result, &own_uncommitted(me)) {
        Ok(done) => done,
        Err(why) => {
            println!("  [RETURN REFUSED] {why}");
            return;
        }
    };
    wake_waiters(reg, me, &paths);
    let roster = crate::engine::common::load_json(std::path::Path::new(&super::swarm::swarm_path()), json!({}));
    let w = vget(&roster, me);
    let (from, home) = (vstr(vget(w, "worktree")), vstr(vget(w, "leader_ws")));
    let sent = if home.is_empty() { Err("the roster does not name its folder".to_string()) } else { crate::engine::r3::peermsg::record_peer_message(&from, me, &home, "swarm", leader, &text, None).map(|_| ()) };
    println!("  [RETURNED] {} -> {leader}: {result}", if paths.is_empty() { "no files".to_string() } else { slashed(&paths) });
    if let Err(why) = sent {
        println!("  -> the message did not reach {leader} ({why}); send it with @MESSAGE {leader} | <result>");
    }
}

/// @RETURN <session> | <result>: hand back everything that chat delegated to this one. Call inside state_lock.
pub fn take_back_work(reg: &mut Value, me: &str, arg: &str) {
    let (parts, to) = split_arg(arg);
    let result = parts.get(1..).map(|p| p.join(" | ")).unwrap_or_default().trim().to_string();
    let rec = { let r = vget(reg, me); if truthy(r) { r.clone() } else { json!({}) } };
    if vget(&rec, "borrowed").as_array().map(|a| a.iter().any(|b| vget(b, "from").as_str() == Some(to.as_str()))).unwrap_or(false) {
        return_loan(reg, me, &to, &result, false);
        return;
    }
    let items: Vec<Value> = vget(&rec, "inherited").as_array().cloned().unwrap_or_default().into_iter().filter(|i| vget(i, "from").as_str() == Some(to.as_str())).collect();
    if items.is_empty() && !to.is_empty() && vget(vget(&rec, "swarm"), "leader").as_str() == Some(to.as_str()) {
        return_to_leader(reg, me, &to, &result);
        return;
    }
    if items.is_empty() {
        println!("  [RETURN REFUSED] nothing was delegated to this session by '{}'", parts[0]);
        return;
    }
    if result.is_empty() {
        println!("  [RETURN REFUSED] say what was done: @RETURN {to} | <result>");
        return;
    }
    let paths: Vec<String> = items.iter().flat_map(|i| strs(vget(i, "paths"))).collect::<BTreeSet<_>>().into_iter().collect();
    let pending: Vec<String> = own_uncommitted(me).into_iter().filter(|r| paths.iter().any(|p| path_in(r, p))).collect();
    if !pending.is_empty() && !result.to_lowercase().contains("handover") {
        println!("  [RETURN REFUSED] this session's changes in them are not committed yet: {}", slashed(&pending.iter().take(8).cloned().collect::<Vec<_>>()));
        println!("  -> commit them first, or put the word 'handover' in the result to leave them to the other session.");
        return;
    }
    // Comment: Python mutates rec, which is reg[me] when me is registered and a throwaway dict otherwise
    if has(reg, me) {
        let sc = { let s = vget(&rec, "scope"); if truthy(s) { s.clone() } else { json!({}) } };
        let left: Vec<String> = strs(vget(&sc, "paths")).into_iter().filter(|e| !paths.contains(e)).collect();
        reg[me]["scope"] = if left.is_empty() { Value::Null } else { let mut m = sc.clone(); m["paths"] = json!(left); m };
        reg[me]["inherited"] = json!(vget(&rec, "inherited").as_array().cloned().unwrap_or_default().into_iter().filter(|i| vget(i, "from").as_str() != Some(to.as_str())).collect::<Vec<_>>());
        reg[me]["handed_over"] = union_sorted(strs(vget(&rec, "handed_over")), &pending);
    }
    wake_waiters(reg, me, &paths);
    let alive = has(reg, &to);
    if alive {
        reg[to.as_str()]["delegated"] = json!(vget(&reg[to.as_str()], "delegated").as_array().cloned().unwrap_or_default().into_iter().filter(|d| vget(d, "to").as_str() != Some(me)).collect::<Vec<_>>());
        log_event(json!({"session": me, "kind": "delegation returned", "to": to, "paths": paths, "text": format!("finished {}: {}. The files are free now; claim them again with @SCOPE to continue", slashed(&paths), result)}));
    }
    println!("  [RETURNED] {} -> {}: {}{}", slashed(&paths), to, result, if alive { "" } else { " (that session has ended; the files are simply free)" });
}

pub static NEW_UNCLAIMED: Mutex<Vec<Value>> = Mutex::new(Vec::new());

/// The shell a script printed now should be written for: the project's saved shell when it fits this machine, else its default.
pub fn machine_shell(saved: Option<&str>) -> String {
    // Comment (decision): a project set up on Linux and opened from Windows through a share (X:\vipxpert_minimal_os, 2026-12-08) kept bash as its saved shell, so a split run from Windows handed the new chat a bash heredoc PowerShell cannot run; the saved shell only counts on a machine of its own kind
    let saved = saved.unwrap_or("").to_lowercase();
    let windows = matches!(saved.as_str(), "powershell" | "pwsh" | "cmd");
    if cfg!(windows) {
        return if windows { saved } else { "powershell".to_string() };
    }
    if !saved.is_empty() && !windows { saved } else { "bash".to_string() }
}

fn expanduser_home() -> String {
    let k = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var(k).unwrap_or_default()
}

/// The harness.py chats pipe their scripts into: LLM_HARNESS_PATH, else ~/.llm_harness/harness.py.
pub fn installed_harness() -> String {
    std::env::var("LLM_HARNESS_PATH").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| join(&[&expanduser_home(), ".llm_harness", "harness.py"]))
}

/// Where the installed Rust program sits beside that harness.py (bin/llm_harness, .exe on Windows), whether or not it is there.
pub fn program_path(harness: &str) -> String {
    let dir = std::path::Path::new(harness).parent().map(|p| p.to_path_buf()).unwrap_or_default();
    dir.join("bin").join(if cfg!(windows) { "llm_harness.exe" } else { "llm_harness" }).to_string_lossy().into_owned()
}

/// The installed Rust program when it is there and the engine switch does not say python, else None.
// Comment (invariant): the switch the launcher reads (harness_launcher.py _engine_switch): LLM_HARNESS_ENGINE, then engine.txt beside harness.py, so a user's '--engine python' sends chats back to the python call too
// Comment (decision): leader PM-377, the owner's words: "You're still using the python version? Why not use rust?": with no switch written the installed Rust program answers, as host_payload.rust_program has it for the hooks
pub fn rust_program(harness: &str) -> Option<String> {
    let dir = std::path::Path::new(harness).parent()?.to_path_buf();
    let want = std::env::var("LLM_HARNESS_ENGINE").ok().map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty())
        .or_else(|| std::fs::read_to_string(dir.join("engine.txt")).ok().map(|s| s.trim().to_lowercase()))
        .unwrap_or_default();
    let exe = program_path(harness);
    // Comment (decision): an install without harness.py (archived, owner 2026-12-24) has only the Rust program to run, whatever the switch says
    ((want != "python" || !std::path::Path::new(harness).is_file()) && std::path::Path::new(&exe).is_file()).then_some(exe)
}

/// What follows the pipe in a chat's harness call: the installed Rust program with --engine, else python and harness.py.
// Comment (decision): owner 2026-12-22: harness.py is only a launcher that starts the Rust engine, so once that engine is installed and switched on the call names the program itself; --engine is part of it, since the host guards accept that one form
pub fn harness_runner(harness: &str) -> String {
    match rust_program(harness) {
        Some(exe) => format!("& '{exe}' --engine"),
        None => format!("python '{harness}'"),
    }
}

/// The first script a new chat sends to take an UNCLAIMED session, wrapped the way the syntax card wraps one for this shell.
pub fn first_script(shell: Option<&str>, session: &str, aim: &str, workspace: &str) -> String {
    let shell = shell.filter(|s| !s.is_empty()).map(String::from).unwrap_or_else(|| if cfg!(windows) { "powershell".into() } else { "bash".into() }).to_lowercase();
    let body = vec![format!("@SCRIPT [P: take session {session}]"), format!("@SESSION {session} | {aim}"), format!("@WORKSPACE {workspace}"), "@HANDSHAKE".to_string()];
    let mut lines: Vec<String> = vec![];
    if shell == "bare" {
        // Comment (decision): a split's script carries the $OutputEncoding prefix and a "$HOME" path for a person pasting it, but a worker's guard admits only the bare call to the installed harness, so the first real watched worker (watch1, 2026-12-09) had its first script refused once; a Windows worker gets this form
        lines.push("@'".to_string());
        lines.extend(body);
        lines.push(format!("'@ | {}", harness_runner(&installed_harness())));
        return lines.join("\n");
    }
    let call = harness_call(&shell);
    if shell == "powershell" {
        lines.push("$OutputEncoding = [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); @'".to_string());
        lines.extend(body);
        lines.push(format!("'@ | {call}"));
        return lines.join("\n");
    }
    lines.push(format!("{call} << 'HARNESS_EOF'"));
    lines.extend(body);
    lines.push("HARNESS_EOF".to_string());
    lines.join("\n")
}

pub const SWARM_CAP: i64 = 2;
// Comment (decision): a worker gets the leader's task through this prompt and starts by claiming its session with the same first script a split prints, so it is briefed by the harness like any new chat; it reports back to the leader with @MESSAGE (decision 8 of docs/plan.md)
// Comment: a str.format template in Python; fill {name} {leader} {branch} {aim} {brief} {script} by replacement
pub const SWARM_PROMPT: &str = concat!(
    "You are swarm worker {name}, opened by the leader session {leader} of a Terminal-Only project. Your folder is its own git worktree on branch {branch}. ",
    "Your task: {aim}. Brief from the leader: {brief}\n",
    "Work only through the harness, as its rules say. First send exactly this script with your shell tool, and nothing before it:\n{script}\n",
    "A harness run can take a minute or more (a network drive, a first start): run every harness command in the foreground, blocking until it prints its output, never as a background command, and never end your reply while one is still running.\n",
    "Then do the task, committing verified work with @GIT_COMMIT on your branch. When the task is done or you are blocked, send @MESSAGE {leader} | <what you did and what is left> | wait none, and end your reply."
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worker_gives_its_files_back_once_they_are_committed() {
        let mut reg = json!({"w": {"swarm": {"leader": "lead"}, "scope": {"paths": ["a.rs", "b/**"]}}, "other": {"scope": {"paths": ["c.rs"]}}});
        let before = reg.clone();
        assert!(give_back(&mut reg, "w", "", &[]).is_err());
        assert!(give_back(&mut reg, "w", "done, handover", &["a.rs".to_string()]).unwrap_err().contains("/a.rs"));
        assert_eq!(reg, before);
        let (paths, text) = give_back(&mut reg, "w", "done in abc123", &[]).unwrap();
        assert_eq!(paths, ["a.rs", "b/**"]);
        assert_eq!(text, "[RETURNED] w hands back /a.rs, /b/**: done in abc123");
        assert!(reg["w"]["scope"].is_null());
        assert_eq!(reg["other"], before["other"]);
    }

    #[test]
    fn shells_and_first_script() {
        if cfg!(windows) {
            assert_eq!(machine_shell(Some("bash")), "powershell");
            assert_eq!(machine_shell(Some("PWSH")), "pwsh");
        } else {
            assert_eq!(machine_shell(Some("cmd")), "bash");
            assert_eq!(machine_shell(Some("zsh")), "zsh");
            assert_eq!(machine_shell(None), "bash");
        }
        let s = first_script(Some("bare"), "w", "do it", "/p");
        assert!(s.starts_with("@'\n@SCRIPT [P: take session w]\n@SESSION w | do it\n@WORKSPACE /p\n@HANDSHAKE\n"));
        assert!(s.ends_with("harness.py'"));
        assert_eq!(split_arg(" a b!|x").1, "a-b");
        assert!(SWARM_PROMPT.contains("{brief}\nWork only"));
    }
}
