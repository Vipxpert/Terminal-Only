// /llm_harness/rust/crates/harness-core/src/engine/r1/user_runs.rs
//! harness.py L2783-3000: the runs and messages the user makes at their own terminal, kept per project in the harness
//! home and shown once in a chat's footer (record_user_run, user_runs_line, desk_deliver_done_runs, show_user_runs,
//! USER_RUNS_ROOM, user_runs_fit).

use super::footer_git::{user_messages_path, user_runs_path};
use super::io::{load_json, save_json};
use super::payload::truthy;
use super::pyos::{os_path_abspath, os_path_join, os_path_realpath, py_splitlines};
use super::stubs::{agent_mode, arg_value, desk_dir, desk_name, home_lock, host_session_id, print, sessions_path, stdout_text, trust_key, CURRENT_SESSION, RUN_WORKSPACE};
use crate::engine::common::{normcase, now};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};

const FOOTER_START: [&str; 4] = ["=== THIS SESSION", "=== L1 CONTRACT", "=== RUN TIME", "=== NEXT SCRIPT NUMBER"];

fn env_set(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// float(x or 0) for a number read back from a JSON file.
fn fnum(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::String(s)) if !s.is_empty() => s.trim().parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

/// str(x) for a value read back from a JSON file.
fn py_str(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => "None".into(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => (if *b { "True" } else { "False" }).into(),
        Some(o) => o.to_string(),
    }
}

/// x.get("session") == CURRENT_SESSION
fn same_session(v: Option<&Value>, cs: &Option<String>) -> bool {
    match (v, cs) {
        (None | Some(Value::Null), None) => true,
        (Some(Value::String(s)), Some(c)) => s == c,
        _ => false,
    }
}

fn seen_by(r: &Value, host: &str) -> bool {
    r.get("seen").and_then(Value::as_array).map_or(false, |a| a.iter().any(|x| x.as_str() == Some(host)))
}

/// r["seen"] = (r.get("seen") or []) + [host]
fn add_seen(r: &mut Value, host: &str) {
    let mut seen = r.get("seen").filter(|s| truthy(s)).and_then(Value::as_array).cloned().unwrap_or_default();
    seen.push(json!(host));
    r["seen"] = Value::Array(seen);
}

fn ago(at: f64) -> String {
    let mins = ((now() - at) / 60.0).floor() as i64;
    if mins != 0 { format!("{} min ago", mins) } else { "just now".to_string() }
}

/// The label of a run the user made: its command line without --workspace and the folder after it.
pub fn run_label(argv: &[String]) -> String {
    argv.iter()
        .enumerate()
        .skip(1)
        .filter(|(i, a)| a.as_str() != "--workspace" && (*i == 1 || argv[i - 1] != "--workspace"))
        .map(|(_, a)| a.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Keep the output of a run the user made at their own terminal (--trust review, their own script and the like) for this project, so the chat's next footer shows it and the user need not paste it; only the part before the footer, last 40 lines, newest 3 runs.
pub fn record_user_run() {
    let text = stdout_text();
    // Comment (constraint): a git project keeps no state folder in the project itself, so the project is the one the run entered (a script's @WORKSPACE) or named (--workspace), never just the current folder
    let where_ = Some(RUN_WORKSPACE.lock().unwrap().clone()).filter(|w| !w.is_empty()).or_else(|| arg_value("--workspace"));
    let argv: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().collect();
    // Comment (decision): the push of a keep runs in a child harness (push_after_keep), whose output belongs to the review's record; recorded on its own it showed as a '--push-kept' run the user seemed to have typed (2026-12-09)
    if agent_mode() {
        return;
    }
    let Some(text) = text else { return };
    let Some(where_) = where_.filter(|w| !w.is_empty() && std::path::Path::new(w).is_dir()) else { return };
    if argv.iter().skip(1).any(|a| a == "--tell" || a == "--push-kept") || env_set("LLM_HARNESS_NO_RECORD").is_some() {
        return;
    }
    let key = normcase(&os_path_realpath(&where_));
    let mut lines: Vec<String> = Vec::new();
    for line in py_splitlines(&text.replace('\r', "")) {
        if FOOTER_START.iter().any(|p| line.starts_with(p)) {
            break;
        }
        if !line.trim().is_empty() {
            lines.push(line.chars().take(300).collect());
        }
    }
    if lines.is_empty() {
        return;
    }
    let what = env_set("LLM_HARNESS_RUN_LABEL").unwrap_or_else(|| Some(run_label(&argv)).filter(|l| !l.is_empty()).unwrap_or_else(|| "a script".to_string()));
    // Comment (invariant): user_runs.json is shared by every project and every chat on the machine, so it is re-read and saved under the home lock like trust.json (two test suites at once lost a run without it)
    let _lock = home_lock("record_user_run");
    let mut data = load_json(&user_runs_path(), json!({}));
    if !data.is_object() || !truthy(&data) {
        data = json!({});
    }
    // Comment (decision): a run the desk tab started belongs to one chat and is that chat's only view of its own script's result, so it keeps its whole text (the scorecard sits near the top) and names its session; other runs keep their last 40 lines and go to every chat
    let desk = env_set("LLM_HARNESS_DESK_SESSION");
    let owner_sess = desk.clone().or_else(|| CURRENT_SESSION.lock().unwrap().clone()).filter(|s| !s.is_empty());
    // Comment (decision): 8 runs shared across all sessions evicted an unread desk run on busy multi-session projects (2026-12-11); keep 24
    let old: Vec<Value> = data.get(&key).and_then(Value::as_array).map_or(Vec::new(), |a| a.iter().filter(|r| r.is_object()).cloned().collect());
    let mut runs = old[old.len().saturating_sub(24)..].to_vec();
    let kept = if desk.is_some() { 400 } else { 40 };
    let mut rec = json!({"at": now(), "what": what, "lines": lines[lines.len().saturating_sub(kept)..].to_vec(), "seen": []});
    if let Some(s) = owner_sess {
        rec["session"] = json!(s);
    }
    runs.push(rec);
    data[key.as_str()] = Value::Array(runs);
    save_json(&user_runs_path(), &data);
}

static SCRIPT_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"script (\d+-[0-9a-f]+)").unwrap());

/// In a chat's footer: each run the user made at their terminal in the last day that this chat has not been shown yet, printed once (when mark_seen=False, e.g. from --new-turn, prints without marking seen so hosts that drop hook injections never swallow output).
pub fn user_runs_line(mark_seen: bool) {
    let host = host_session_id();
    if !agent_mode() || host.is_empty() {
        return;
    }
    let cs = CURRENT_SESSION.lock().unwrap().clone();
    let mut seen_ids: HashSet<String> = HashSet::new();
    {
        // Comment (decision): the owner wanted to reach a chat while it works without waiting for it to stop (2026-12-07); a chat in auto-shell runs a harness script every few steps, so its next footer is the earliest point a terminal can reach it
        let _lock = home_lock("user_runs_line");
        let mut msgs = load_json(&user_messages_path(), json!({}));
        if !msgs.is_object() || !truthy(&msgs) {
            msgs = json!({});
        }
        let tk = trust_key();
        let t = now();
        let mut shown = false;
        // Comment (decision): a message goes to the one session the user named, never to every chat in the project (the owner, 2026-12-07)
        if let Some(arr) = msgs.get_mut(tk.as_str()).and_then(Value::as_array_mut) {
            for m in arr.iter_mut() {
                if !(m.is_object() && same_session(m.get("session"), &cs) && !seen_by(m, &host) && t - fnum(m.get("at")) < 86400.0) {
                    continue;
                }
                print(&format!("=== THE USER SAYS, from their terminal {}: {} === (their words to you while you work: answer them in your reply, and change course now if they ask you to)", ago(fnum(m.get("at"))), py_str(m.get("text"))));
                if mark_seen {
                    add_seen(m, &host);
                }
                shown = true;
            }
        }
        if shown && mark_seen {
            save_json(&user_messages_path(), &msgs);
        }
        let mut data = load_json(&user_runs_path(), json!({}));
        if !data.is_object() || !truthy(&data) {
            data = json!({});
        }
        // Comment (constraint): on Windows mapped/SSHFS drives (e.g. X:\proj), os.path.realpath can differ from abspath between the desk tab and the chat shell (2026-12-11); check both keys
        let mut keys = vec![tk.clone()];
        let alt_key = normcase(&os_path_abspath("."));
        if !keys.contains(&alt_key) {
            keys.push(alt_key);
        }
        // Comment (decision): claiming an unclaimed session from a new host replayed dozens of already-seen desk runs from the prior chat and blew past the output limit (2026-12-16); runs seen before this chat claimed the session are skipped, while unseen runs from while it was unclaimed still show
        let claimed_at = match cs.as_deref().filter(|c| !c.is_empty()) {
            Some(c) => fnum(load_json(&sessions_path(), json!({})).get(c).and_then(|s| s.get("claimed_at"))),
            None => 0.0,
        };
        let mut fresh_at: Vec<(String, usize)> = Vec::new();
        for k in &keys {
            let Some(arr) = data.get(k.as_str()).and_then(Value::as_array) else { continue };
            for (i, r) in arr.iter().enumerate() {
                let s = r.get("session");
                if !r.is_object() || !(matches!(s, None | Some(Value::Null)) || same_session(s, &cs)) {
                    continue;
                }
                let id = SCRIPT_ID.captures(r.get("what").and_then(Value::as_str).unwrap_or("")).map(|c| c[1].to_string());
                if seen_by(r, &host) {
                    seen_ids.extend(id);
                } else if claimed_at != 0.0 && r.get("seen").map_or(false, truthy) && fnum(r.get("at")) < claimed_at {
                    continue;
                } else if now() - fnum(r.get("at")) < 86400.0 {
                    fresh_at.push((k.clone(), i));
                    seen_ids.extend(id);
                }
            }
        }
        if !fresh_at.is_empty() {
            let mut fresh: Vec<Value> = fresh_at.iter().map(|(k, i)| data[k.as_str()][*i].clone()).collect();
            show_user_runs(&mut fresh, if mark_seen { Some(host.as_str()) } else { None });
            if mark_seen {
                for ((k, i), r) in fresh_at.iter().zip(fresh) {
                    data[k.as_str()][*i] = r;
                }
                save_json(&user_runs_path(), &data);
            }
        }
    }
    // Comment (decision): when y is answered near/after desk_wait's timeout on SSHFS, a completed desk run could miss user_runs.json and be permanently lost (2026-12-11); fall back to unseen *.done.json results for this session in desk_dir()
    if cs.as_deref().map_or(false, |c| !c.is_empty()) && mark_seen {
        desk_deliver_done_runs(&host, &seen_ids);
    }
}

static ANSI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]").unwrap());

/// A desk run's output lines up to the footer, with colour codes and carriage returns removed, each cut at 300 characters.
pub fn plain_run_lines(raw: &[Value]) -> Vec<String> {
    let mut plain = Vec::new();
    for line in raw {
        let clean = ANSI.replace_all(&py_str(Some(line)), "").replace('\r', "");
        if FOOTER_START.iter().any(|p| clean.starts_with(p)) {
            break;
        }
        if !clean.trim().is_empty() {
            plain.push(clean.chars().take(300).collect());
        }
    }
    plain
}

/// Fallback footer delivery: print any completed desk *.done.json for CURRENT_SESSION from the last day that this host has not seen yet (and was not already delivered via user_runs.json).
pub fn desk_deliver_done_runs(host: &str, already_ids: &HashSet<String>) {
    let ddir = desk_dir();
    if !std::path::Path::new(&ddir).is_dir() {
        return;
    }
    let prefix = format!("{}.", desk_name(&CURRENT_SESSION.lock().unwrap().clone().unwrap_or_default()));
    let Ok(rd) = std::fs::read_dir(&ddir) else { return };
    let mut names: Vec<String> = rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|f| f.starts_with(&prefix) && f.ends_with(".done.json")).collect();
    names.sort();
    let now_t = now();
    for name in &names[names.len().saturating_sub(24)..] {
        let item_id = if name.len() > prefix.len() + ".done.json".len() { &name[prefix.len()..name.len() - ".done.json".len()] } else { "" };
        if item_id.is_empty() || already_ids.contains(item_id) {
            continue;
        }
        let p = os_path_join(&[&ddir, name]);
        let mut done = load_json(&p, Value::Null);
        if !done.is_object() || done.get("state").and_then(Value::as_str) != Some("ran") {
            continue;
        }
        // Comment (decision): a 24h fallback replayed hours-old .done.json runs from before this feature existed (2026-12-11); 15m covers any desk_wait timeout/follow-up without replaying stale history
        if seen_by(&done, host) || now_t - fnum(done.get("at")) >= 900.0 {
            continue;
        }
        let raw: Vec<Value> = done.get("output").and_then(Value::as_array).cloned().unwrap_or_default();
        let plain = plain_run_lines(&raw);
        if plain.is_empty() {
            continue;
        }
        let at = done.get("at").filter(|a| truthy(a)).map_or(now_t, |a| fnum(Some(a)));
        let mins = ((now_t - at) / 60.0).floor() as i64;
        let head = format!("=== THE USER RAN AT THEIR TERMINAL, {}: the chat's script {}, approved with y in its desk tab (its output, so they need not paste it) ===", if mins != 0 { format!("{} min ago", mins) } else { "just now".to_string() }, item_id);
        let body = plain[plain.len().saturating_sub(400)..].iter().map(|l| format!("  | {}", l)).collect::<Vec<_>>().join("\n");
        if !user_runs_fit(&head, &body) {
            continue;
        }
        print(&head);
        print(&body);
        add_seen(&mut done, host);
        save_json(&p, &done);
    }
}

/// Print the user's terminal runs a chat has not seen yet, and mark them seen by it.
pub fn show_user_runs(fresh: &mut [Value], host: Option<&str>) {
    // Comment (decision): the owner pasted every --trust review and own script back into the chat by hand, and the chat's own tools cannot read their terminal (2026-12-07); the output is kept at the end of each user run and shown here once per chat
    for r in fresh.iter_mut() {
        let head = format!("=== THE USER RAN AT THEIR TERMINAL, {}: {} (its output, so they need not paste it) ===", ago(fnum(r.get("at"))), py_str(r.get("what")));
        let body = r.get("lines").and_then(Value::as_array).map_or(Vec::new(), |a| a.iter().map(|l| format!("  | {}", py_str(Some(l)))).collect()).join("\n");
        if !user_runs_fit(&head, &body) {
            continue;
        }
        print(&head);
        print(&body);
        if let Some(h) = host {
            add_seen(r, h);
        }
    }
}

/// USER_RUNS_ROOM: the characters the prompt hook still has room for; None outside the hook.
pub static USER_RUNS_ROOM: Mutex<Option<i64>> = Mutex::new(None);

/// user_runs_fit's answer and the lines it prints, so the wording can be compared with harness.py.
pub fn user_runs_fit_lines(head: &str, body: &str) -> (bool, Vec<String>) {
    let mut room = USER_RUNS_ROOM.lock().unwrap();
    let Some(r) = *room else { return (true, Vec::new()) };
    let (hl, bl) = (head.chars().count() as i64, body.chars().count() as i64);
    let n = hl + bl + 2;
    if n > r {
        *room = Some(0.max(r - hl - 120));
        return (false, vec![head.to_string(), format!("  | (its output, {} characters, is too long for the prompt hook: your next harness run shows it whole)", bl)]);
    }
    *room = Some(r - n);
    (true, Vec::new())
}

/// Whether a user run's output fits what the prompt hook has room for (USER_RUNS_ROOM, None outside the hook). One that does not gets its heading and a note, and stays unseen, so the next harness run's footer, which is paged like any output, shows it whole.
pub fn user_runs_fit(head: &str, body: &str) -> bool {
    // Comment (workaround): Claude Code saves a hook's text over about 10 KB to a file the chat may not read (2026-12-13: a desk read of a swarm worker's log came back as an 11.5 KB prompt hook and was marked seen, so the chat never saw it)
    let (ok, out) = user_runs_fit_lines(head, body);
    for l in out {
        print(&l);
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    #[test]
    fn fit_label_and_plain_lines() {
        let argv: Vec<String> = ["h.py", "--workspace", "X", "--trust", "review"].iter().map(|s| s.to_string()).collect();
        assert_eq!(run_label(&argv), "--trust review");
        let raw = json!(["\u{1b}[31mred\u{1b}[0m\r", "  ", 5, "=== RUN TIME x", "after"]);
        assert_eq!(plain_run_lines(raw.as_array().unwrap()), vec!["red", "5"]);
        let pairs = json!([["=== A ===", "  | x"], ["h".repeat(50), "b".repeat(200)], ["h", "b"]]);
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let code = format!("import sys, json, io, contextlib; sys.path.insert(0, {:?} + '/archive'); import harness as h\nd = json.load(sys.stdin)\nh.USER_RUNS_ROOM = 120\nres = []\nfor head, body in d:\n    buf = io.StringIO()\n    with contextlib.redirect_stdout(buf):\n        ok = h.user_runs_fit(head, body)\n    res.append([bool(ok), buf.getvalue().splitlines(), h.USER_RUNS_ROOM])\nprint(json.dumps(res))", root);
        let Ok(mut child) = Command::new("python3").arg("-c").arg(&code).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else { return };
        child.stdin.take().unwrap().write_all(pairs.to_string().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        *USER_RUNS_ROOM.lock().unwrap() = Some(120);
        let got: Vec<Value> = pairs.as_array().unwrap().iter().map(|p| {
            let (ok, lines) = user_runs_fit_lines(p[0].as_str().unwrap(), p[1].as_str().unwrap());
            json!([ok, lines, *USER_RUNS_ROOM.lock().unwrap()])
        }).collect();
        *USER_RUNS_ROOM.lock().unwrap() = None;
        assert_eq!(Value::Array(got), want);
    }
}
