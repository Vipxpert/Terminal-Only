// /llm_harness/rust/crates/harness-core/src/engine/r2/deskact.rs
// harness.py 11259-11540: running a queued item as the user (desk_act) and recording its output for the chat, the tab's exit log and console handles, the code stamp, run output lookups, the chat's own-runs feed and desk-tab following.

use super::desk::*;
use super::deskguard::*;
use super::deskopen::*;
use super::deskproxy::*;
use super::pyutil::*;
use super::state::*;
use super::stubs::*;
use crate::engine::common::*;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::LazyLock;

pub static DESK_RUN_FAILED_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-> exited with code|\[(FAILED|REFUSED)\]").unwrap());

/// One line per end of a desk tab (its process, the time, why), kept next to its record.
pub fn desk_exit_log(session: &str, why: &str) {
    // Comment (decision): another project's tab ended with '[process exited with code 1]' right after a console run, leaving no error and no crash file (2026-12-11)
    let p = join(&[&desk_dir(), &format!("_tab_{}.log", desk_name(session))]);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{} pid {}: {}", strftime("%m-%d %H:%M:%S", &localtime(now())), std::process::id(), why);
    }
}

#[cfg(windows)]
extern "C" {
    fn _kbhit() -> i32;
    fn _getwch() -> u16;
}
#[cfg(unix)]
extern "C" {
    fn tcflush(fd: i32, queue: i32) -> i32;
}

/// Drop every key waiting at the console, so what a console run left behind does not reach the view as keys. -> how many were dropped.
pub fn desk_flush_keys() -> i64 {
    // Comment (decision): after an ssh -t run the owner's tab came back on view 4 with its 'tell the chat' prompt open, so it showed nothing and took the scroll keys (2026-12-11): leftover console input was read as the keys 4 and t
    #[allow(unused_mut)]
    let mut n = 0;
    #[cfg(windows)]
    unsafe {
        while _kbhit() != 0 && n < 10000 {
            _getwch();
            n += 1;
        }
    }
    #[cfg(unix)]
    unsafe {
        // Comment (constraint): TCIFLUSH is 0 on Linux and 1 on the BSDs and macOS
        tcflush(0, if cfg!(target_os = "linux") { 0 } else { 1 });
    }
    n
}

/// For a run the desk gave the console: the console itself for the command's error output and prompts; None when there is none.
pub fn run_console_output() -> Option<std::fs::File> {
    std::fs::OpenOptions::new().write(true).open(if cfg!(windows) { "CONOUT$" } else { "/dev/tty" }).ok()
}

/// For a run the desk gave the console: the console itself as the command's input, never the harness's own input, which is the piped script; None when there is no console.
pub fn run_console_input() -> Option<std::fs::File> {
    // Comment (decision): @DESK --run ssh to the owner's board still said 'stdin is not a terminal' (2026-12-11): the desk pipes the script into the harness, so the input the command inherited was that pipe, already at its end
    std::fs::File::open(if cfg!(windows) { "CONIN$" } else { "/dev/tty" }).ok()
}

/// The input a harness command run from the desk tab answers its questions from: on Windows the console itself (CONIN$), with keys typed before it dropped; elsewhere the tab's own input (None).
pub fn desk_console_in() -> Option<std::fs::File> {
    // Comment (decision): --trust review run from the desk tab ended at its 'choose:' with no answer, so the user could not keep (seen 2026-12-10): its input hit an end or a key left over from the approval at once; the console's own input, emptied first, waits for what the user types
    if !cfg!(windows) {
        return None;
    }
    #[cfg(windows)]
    unsafe {
        while _kbhit() != 0 {
            _getwch();
        }
    }
    std::fs::File::open("CONIN$").ok()
}

/// A child's exit code as Python's returncode reads it (minus the signal for one a signal ended).
fn py_rc(st: std::process::ExitStatus) -> i64 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(s) = st.signal() {
            return -(s as i64);
        }
    }
    st.code().unwrap_or(-1) as i64
}

/// Run cmd with stdout and stderr on one pipe (Popen(stdout=PIPE, stderr=STDOUT)), data on its stdin when given, each line reaching progress as it comes. -> (returncode, lines).
pub(crate) fn run_lines_merged(cmd: &[String], env: &HashMap<String, String>, cwd: &str, data: Option<&[u8]>, mut progress: Option<&mut dyn FnMut(&str)>) -> std::io::Result<(i64, Vec<String>)> {
    let (reader, writer) = std::io::pipe()?;
    let mut c = Command::new(&cmd[0]);
    c.args(&cmd[1..]).env_clear().envs(env).current_dir(cwd).stdout(writer.try_clone()?).stderr(writer).stdin(if data.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = c.spawn()?;
    // Comment (order): the Command holds copies of the pipe's write end; it must go before reading, or the read never sees the end
    drop(c);
    if let (Some(d), Some(mut si)) = (data, child.stdin.take()) {
        let _ = si.write_all(d);
    }
    let mut captured = vec![];
    let mut r = std::io::BufReader::new(reader);
    let mut buf = vec![];
    while r.read_until(b'\n', &mut buf)? > 0 {
        let line = String::from_utf8_lossy(&buf).trim_end_matches(['\r', '\n']).to_string();
        buf.clear();
        if let Some(p) = progress.as_mut() {
            if !line.trim().is_empty() {
                p(&line);
            }
        }
        captured.push(line);
    }
    Ok((py_rc(child.wait()?), captured))
}

fn cwd() -> String {
    std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Run a queued item as the user (y) or cancel it (n), and record the result the chat waits for. -> "ran", "cancelled" or "taken".
// Comment (workaround): Python's stdout argument is None (the console) or subprocess.PIPE; stdout_piped says which. Python stops the child and drops the claim on Ctrl+C (KeyboardInterrupt), which Rust has no counterpart for
pub fn desk_act(item: &Value, key: &str, stdout_piped: bool, choice: Option<&str>, progress: Option<&mut dyn FnMut(&str)>) -> String {
    let sc = vget(item, "script");
    let script = if truthy(sc) { py_str(sc) } else { String::new() };
    let w = vget(item, "ws");
    let ws = if truthy(w) { py_str(w) } else { cwd() };
    let mut rc: Option<i64> = None;
    let mut captured: Option<Vec<String>> = None;
    // Comment (invariant): one queued item runs once even when two tabs of the same chat are open for a moment: the first to create its claim file runs it, any other leaves it
    let claim = format!("{}.claim", desk_result_path(item));
    for t in 0..2 {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&claim) {
            Ok(mut f) => {
                let _ = f.write_all(std::process::id().to_string().as_bytes());
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if t > 0 || desk_claim_live(item, None) {
                    return "taken".into();
                }
                if std::fs::remove_file(&claim).is_err() {
                    return "taken".into();
                }
            }
            Err(_) => break,
        }
    }
    // Comment (invariant): the chat may take an item back while the tab still shows it; once the tab holds the claim, an item whose file is gone was taken back, and nothing of it runs
    if !Path::new(&desk_item_path(item)).exists() {
        let _ = std::fs::remove_file(&claim);
        print(&paint("  the chat took this script back: nothing from it ran", "33"));
        return "taken".into();
    }
    let mut env: HashMap<String, String> = std::env::vars().filter(|(k, _)| !DESK_AGENT_ENV.contains(&k.as_str())).collect();
    let state;
    if key == "y" {
        for (k, v) in [("LLM_HARNESS_NO_COPY", "1".to_string()), ("LLM_HARNESS_COLOR", "1".to_string()), ("PYTHONIOENCODING", "utf-8".to_string()), ("LLM_HARNESS_DESK_SESSION", vtext(vget(item, "session"))), ("LLM_HARNESS_RUN_LABEL", desk_answer_label(item))] {
            env.insert(k.to_string(), v);
        }
        // Comment (constraint): the detached runner itself records nothing (LLM_HARNESS_NO_RECORD), but the run it starts is the user's and is recorded for the chat
        env.remove("LLM_HARNESS_NO_RECORD");
        if truthy(vget(item, "console")) {
            env.insert("LLM_HARNESS_CONSOLE_RUN".into(), "1".into());
        }
        env.remove("LLM_HARNESS_DESK_HOST");
        env.remove("LLM_HARNESS_DESK_APPROVED");
        let argv = vget(item, "argv");
        if truthy(argv) && truthy(vget(item, "host")) {
            env.insert("LLM_HARNESS_DESK_HOST".into(), py_str(vget(item, "host")));
        } else if !truthy(argv) {
            env.insert("LLM_HARNESS_DESK_APPROVED".into(), "1".into());
        }
        if let Some(ch) = choice.filter(|c| !c.is_empty()) {
            // Comment (decision): a review answered with one key in the tab gets that key as its first answer; its later questions still come from the console
            env.insert("LLM_HARNESS_REVIEW_CHOICE".into(), ch.into());
            env.insert("LLM_HARNESS_RUN_LABEL".into(), format!("the chat's script {} ({}), answered with {} {}", py_str(vget(item, "id")), strs(argv).join(" "), ch, if vget(item, "answered").as_str() == Some(super::deskweb::WEB_ANSWER) { super::deskweb::WEB_ANSWER } else { "in its desk tab" }));
        }
        // Comment (decision): a run that leaves the tab's full screen and hands the console over froze in the owner's tab (2026-12-10), so scripts and one-key review answers run with their output captured (stdout=PIPE) and shown inside the tab; only a harness command with questions of its own gets the console, unbuffered so its prompts show
        env.insert("PYTHONUNBUFFERED".into(), "1".into());
        let (cmd, data): (Vec<String>, Option<Vec<u8>>) = if truthy(argv) {
            let mut c = [engine_cmd(), vec!["--workspace".into(), ws.clone()]].concat();
            c.extend(strs(argv));
            (c, None)
        } else {
            (engine_cmd(), Some(script.clone().into_bytes()))
        };
        let res: std::io::Result<i64> = if stdout_piped {
            // Comment (decision): a keep's push waited on a sign-in while the tab showed only "running", so the owner took it for a hang and closed the window (2026-12-10); a captured run is read line by line and each line reaches progress as it comes
            run_lines_merged(&cmd, &env, &ws, data.as_deref(), progress).map(|(r, lines)| {
                captured = Some(lines);
                r
            })
        } else {
            let mut c = Command::new(&cmd[0]);
            c.args(&cmd[1..]).env_clear().envs(&env).current_dir(&ws);
            match &data {
                None => {
                    if let Some(f) = desk_console_in() {
                        c.stdin(f);
                    }
                    c.status().map(py_rc)
                }
                Some(d) => c.stdin(Stdio::piped()).spawn().and_then(|mut ch| {
                    if let Some(mut si) = ch.stdin.take() {
                        let _ = si.write_all(d);
                    }
                    ch.wait().map(py_rc)
                }),
            }
        };
        rc = Some(res.unwrap_or_else(|e| {
            print(&paint(&format!("  could not start the harness: {e}"), "1;31"));
            -1
        }));
        state = "ran";
        print(&paint(&format!("  done (exit {}): the chat sees this output at its next harness run", rc.unwrap_or(-1)), "2"));
    } else {
        let _ = desk_note_cancel(item);
        state = "cancelled";
        print(&paint("  cancelled: nothing from it ran, and the chat is told", "33"));
    }
    let cap = captured.unwrap_or_default();
    if key == "y" && !cap.is_empty() {
        let label = env.get("LLM_HARNESS_RUN_LABEL").cloned().filter(|l| !l.is_empty()).unwrap_or_else(|| desk_answer_label(item));
        let _ = desk_ensure_user_run(item, &ws, &cap, &label);
    }
    let mut res = json!({"state": state, "exit": rc, "at": now()});
    if !cap.is_empty() {
        let out: Vec<String> = cap.iter().filter(|l| !l.trim().is_empty()).map(|l| cprefix(l, 300).to_string()).collect();
        res["output"] = json!(out[out.len().saturating_sub(400)..].to_vec());
    }
    let _ = save_json(Path::new(&desk_result_path(item)), &res);
    state.into()
}

static ANSI_STRIP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]").unwrap());

/// os.path.normcase(os.path.realpath(p)).
pub(crate) fn norm_real_path(p: &str) -> String {
    let r = std::fs::canonicalize(p).map(|x| x.to_string_lossy().into_owned()).unwrap_or_else(|_| abspath(p));
    let r = r.strip_prefix(r"\\?\").map(String::from).unwrap_or(r);
    if cfg!(windows) { r.to_lowercase().replace('/', "\\") } else { r }
}

/// Fallback recorder: if the child harness run did not already record this desk item into user_runs.json, store its captured output so the chat's footer never misses it.
pub fn desk_ensure_user_run(item: &Value, ws: &str, captured: &[String], label: &str) -> Result<(), String> {
    let id = vget(item, "id");
    if !(truthy(id) && !captured.is_empty()) {
        return Ok(());
    }
    let id = py_str(id);
    let mut plain = vec![];
    for line in captured {
        let clean = ANSI_STRIP.replace_all(line, "").replace('\r', "");
        if ["=== THIS SESSION", "=== L1 CONTRACT", "=== RUN TIME", "=== NEXT SCRIPT NUMBER"].iter().any(|p| clean.starts_with(p)) {
            break;
        }
        if !clean.trim().is_empty() {
            plain.push(cprefix(&clean, 300).to_string());
        }
    }
    if plain.is_empty() {
        return Ok(());
    }
    let key = norm_real_path(ws);
    let _lock = home_lock("desk_ensure_user_run")?;
    let mut data = load_json(Path::new(&user_runs_path()), json!({}));
    if !data.is_object() {
        data = json!({});
    }
    let runs: Vec<Value> = vget(&data, &key).as_array().cloned().unwrap_or_default().into_iter().filter(|r| r.is_object()).collect();
    if runs.iter().any(|r| vtext(vget(r, "what")).contains(&id)) {
        return Ok(());
    }
    let mut runs = runs[runs.len().saturating_sub(24)..].to_vec();
    let desk = vtext(vget(item, "session"));
    let mut rec = json!({"at": now(), "what": label, "lines": plain[plain.len().saturating_sub(400)..].to_vec(), "seen": []});
    if !desk.is_empty() {
        rec["session"] = json!(desk);
    }
    runs.push(rec);
    data[key.as_str()] = json!(runs);
    let _ = save_json(Path::new(&user_runs_path()), &data);
    Ok(())
}

pub const DESK_FEED_KEEP: usize = 60;
pub const DESK_SCROLL_KEYS: [&str; 8] = ["up", "down", "k", "j", "pgup", "pgdn", "home", "end"];
pub static DESK_WIN_KEYS: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| HashMap::from([("H", "up"), ("P", "down"), ("I", "pgup"), ("Q", "pgdn"), ("G", "home"), ("O", "end")]));
pub static DESK_VT_KEYS: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| HashMap::from([("[A", "up"), ("[B", "down"), ("[5~", "pgup"), ("[6~", "pgdn"), ("[H", "home"), ("[F", "end"), ("[1~", "home"), ("[4~", "end"), ("OH", "home"), ("OF", "end")]));
pub static ANSI_TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)\x1b\[[0-9;?]*[A-Za-z]|.").unwrap());

// Comment (decision): harness_launcher.py routes --desk and other argument runs to bin/llm_harness_engine(.exe) unless LLM_HARNESS_ENGINE_ARGS=0 (7eeaef2). Include that engine binary in the stamp whenever it exists and LLM_HARNESS_ENGINE_ARGS != "0" so Rust desk tabs restart on engine-only rebuilds while LLM_HARNESS_ENGINE_ARGS=0 still matches harness.py's stamp.
pub fn desk_code_stamp_for(me: &str, args_on_python: bool) -> Value {
    let dir = crate::engine::r1::pyos::os_path_dirname(me);
    let core = crate::engine::r1::pyos::os_path_join(&[&dir, "harness_core.py"]);
    let eng_name = if cfg!(windows) { "llm_harness_engine.exe" } else { "llm_harness_engine" };
    let eng = crate::engine::r1::pyos::os_path_join(&[&dir, "bin", eng_name]);
    let mut paths = vec![me.to_string()];
    if Path::new(&core).exists() {
        paths.push(core);
    }
    if !args_on_python && Path::new(&eng).exists() {
        paths.push(eng);
    }
    let mut out = vec![];
    for p in paths {
        if let Ok(st) = std::fs::metadata(&p) {
            let mt = st.modified().ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
            out.push(format!("{}-{}", mt, st.len()));
        }
    }
    json!(out.join("/"))
}

/// The harness program's modification time and size: a desk tab records it, and a tab whose program has changed since is running older code.
pub fn desk_code_stamp() -> Value {
    let me = crate::engine::r1::SELF_PATH.clone();
    let args_on_python = std::env::var("LLM_HARNESS_ENGINE_ARGS").as_deref() == Ok("0");
    desk_code_stamp_for(&me, args_on_python)
}

/// The output of a script the user ran from the desk tab, as user_runs.json keeps it (its label names the item's id), or [].
pub fn desk_run_output(item: &Value) -> Vec<String> {
    let id = vget(item, "id");
    let data = load_json(Path::new(&user_runs_path()), json!({}));
    if truthy(id) {
        let id = py_str(id);
        for runs in data.as_object().map(|m| m.values().cloned().collect::<Vec<_>>()).unwrap_or_default() {
            for r in runs.as_array().cloned().unwrap_or_default() {
                if r.is_object() && vtext(vget(&r, "what")).contains(&id) {
                    return strs(vget(&r, "lines"));
                }
            }
        }
    }
    // Comment (decision): a run the tab captured keeps its output with its result too, for a run that recorded nothing of its own (one that failed before its output was kept)
    strs(vget(&load_json(Path::new(&desk_result_path(item)), json!({})), "output"))
}

/// Whether this desk item's output is recorded in user_runs.json where the chat's footer will print it.
pub fn desk_run_recorded(item: &Value) -> bool {
    let id = vget(item, "id");
    if !truthy(id) {
        return false;
    }
    let id = py_str(id);
    let data = load_json(Path::new(&user_runs_path()), json!({}));
    data.as_object().map(|m| m.values().any(|runs| runs.as_array().map(|a| a.iter().any(|r| r.is_object() && vtext(vget(r, "what")).contains(&id) && truthy(vget(r, "lines")))).unwrap_or(false))).unwrap_or(false)
}

pub fn desk_feed_path(session: &str) -> String {
    join(&[&desk_dir(), &format!("_feed_{}.json", desk_name(session))])
}

/// Keep one run the chat made itself for the desk tab's view of the chat's own runs; the newest DESK_FEED_KEEP runs of a session, 300 lines of output each.
pub fn desk_feed_add(p: &Value, raw_txt: &str, body: &str) -> Result<(), String> {
    let session = vtext(vget(p, "session"));
    if !(agent_mode() && !session.is_empty() && desk_available()) {
        return Ok(());
    }
    let mut lines: Vec<String> = body.replace('\r', "").split('\n').map(String::from).collect();
    if lines.len() > 300 {
        let more = lines.len() - 300;
        lines.truncate(300);
        lines.push(format!("... {more} more lines (the chat saw them all)"));
    }
    makedirs(&desk_dir());
    let _lock = home_lock("desk_feed_add")?;
    let mut feed: Vec<Value> = load_json(Path::new(&desk_feed_path(&session)), json!([])).as_array().cloned().unwrap_or_default().into_iter().filter(|e| e.is_object()).collect();
    let pid = vget(p, "id");
    feed.push(json!({"id": if truthy(pid) { py_str(pid) } else { String::new() }, "at": now(), "host": host_session_id(), "script": cprefix(raw_txt, 30000), "output": lines.iter().map(|l| cprefix(l, 400).to_string()).collect::<Vec<_>>().join("\n")}));
    let keep = feed[feed.len().saturating_sub(DESK_FEED_KEEP)..].to_vec();
    let _ = save_json(Path::new(&desk_feed_path(&session)), &json!(keep));
    Ok(())
}

/// Every chat with a session follows in its desk tab: each run opens the tab when it is not open, unless the user switched following off for the project.
pub fn desk_track(p: &Value) {
    // Comment (decision): the owner wanted trusted and untrusted chats alike to use the same desk window to follow their work (2026-12-10)
    // Comment (decision): a closed tab stayed closed for the chat until a script needed an answer; the owner wanted it back on the next run by default, with an opt-out they ask for (2026-12-10)
    let session = vtext(vget(p, "session"));
    if !(agent_mode() && !session.is_empty() && desk_available() && desk_follow_on(None)) {
        return;
    }
    let rec = load_json(Path::new(&desk_tab_path(&session)), json!({}));
    if desk_tab_alive(&if truthy(&rec) { rec } else { json!({}) }) {
        return;
    }
    if desk_open(&session, &cwd()).map(|v| truthy(&v)).unwrap_or(false) {
        print(&format!("  [DESK] opened the desk tab of chat {session}; it opens again on each run while it is closed (if the user wants it to stay closed, send @DESK --desk-follow off; on brings it back)"));
    }
}

/// Per project, whether the chats' runs open their desk tabs (missing: yes).
pub fn desk_follow_path() -> String {
    join(&[&home_dir(), "desk_follow.json"])
}

/// True unless the user switched desk-tab following off for this project.
pub fn desk_follow_on(ws: Option<&str>) -> bool {
    let data = load_json(Path::new(&desk_follow_path()), json!({}));
    let key = norm_real_path(&ws.filter(|w| !w.is_empty()).map(String::from).unwrap_or_else(cwd));
    vget(&data, &key) != &Value::Bool(false)
}

/// --desk-follow on|off|show: whether each chat's run in this project opens its desk tab when it is closed.
pub fn desk_follow_cli(word: &str) -> Result<(), String> {
    let key = norm_real_path(&cwd());
    let data;
    {
        let _lock = home_lock("desk_follow_cli")?;
        let mut d = load_json(Path::new(&desk_follow_path()), json!({}));
        if !d.is_object() {
            d = json!({});
        }
        if word == "on" || word == "off" {
            d[key.as_str()] = json!(word == "on");
            let _ = save_json(Path::new(&desk_follow_path()), &d);
        }
        data = d;
    }
    if !["on", "off", "show"].contains(&word) {
        print("usage: harness.py --workspace <project folder> --desk-follow on|off|show");
    }
    let on = vget(&data, &key) != &Value::Bool(false);
    print(&format!("[DESK] following for {}: {}", cwd(), if on { "ON, each chat's run opens its desk tab when it is closed (never a second one)" } else { "OFF, a chat's desk tab opens only when a script or command needs your answer (--desk-follow on brings following back)" }));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merged_runner_and_patterns() {
        let env: HashMap<String, String> = std::env::vars().collect();
        let mut seen = vec![];
        let mut prog = |l: &str| seen.push(l.to_string());
        let (rc, lines) = run_lines_merged(&["sh".into(), "-c".into(), "read x; echo out $x; echo err >&2; exit 3".into()], &env, "/", Some(b"hi\n"), Some(&mut prog)).unwrap();
        assert_eq!(rc, 3);
        assert_eq!(lines, vec!["out hi".to_string(), "err".to_string()]);
        assert_eq!(seen.len(), 2);
        assert!(DESK_RUN_FAILED_RE.is_match("  [FAILED] x"));
        assert_eq!(ANSI_TOKEN.find_iter("\x1b[1mab").count(), 3);
        assert_eq!(DESK_VT_KEYS["[5~"], "pgup");
    }
}
