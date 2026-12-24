// /llm_harness/rust/crates/harness-core/src/engine/r4b/home.rs
// harness.py 24712-24903: the menu's project list, a line typed at the menu, ages, the clipboard and paste mode, the pipeline adapter for a plugin-driven manual chat, and the reachability check of project folders.

use super::stubs::*;
#[allow(unused_imports)]
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use crate::engine::r3::*;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{LazyLock, Mutex};

pub fn projects_path() -> String {
    join(&[&home_dir(), "projects.json"])
}

/// The project list with one entry per folder: spellings that differ only in letter case merge into the most recently used one, with its drive letter in capitals.
pub fn merge_project_entries(projects: &Value, norm: Option<&dyn Fn(&str) -> String>) -> Value {
    // Comment (decision): the owner's menu listed x:\ and X:\, d:\ and D:\ for the same folders (2026-12-10): each tool that started the harness spelled the path its own way
    let norm: &dyn Fn(&str) -> String = norm.unwrap_or(&|s: &str| normcase(s));
    let mut items: Vec<(&String, &Value)> = projects.as_object().map(|m| m.iter().collect()).unwrap_or_default();
    items.sort_by(|a, b| py_float(vget(b.1, "last_used")).partial_cmp(&py_float(vget(a.1, "last_used"))).unwrap_or(std::cmp::Ordering::Equal));
    let mut keys: Vec<String> = vec![];
    let mut out = Map::new();
    for (p, r) in items {
        let c: Vec<char> = p.chars().collect();
        let name = if c.len() > 1 && c[1] == ':' { format!("{}{}", c[0].to_uppercase(), c[1..].iter().collect::<String>()) } else { p.clone() };
        let key = norm(&name);
        if !keys.contains(&key) {
            keys.push(key);
            out.insert(name, if r.is_object() { r.clone() } else { json!({}) });
        }
    }
    Value::Object(out)
}

/// Remember a project folder for the menu's project list, skipping folders under the system temp folder and folders seen in the last minute.
pub fn record_project(path: &str) {
    let full = abspath(path);
    let tmp = abspath(&std::env::temp_dir().to_string_lossy());
    let (nf, nt) = (normcase(&full), normcase(tmp.trim_end_matches(['/', '\\'])));
    if nf == nt || nf.starts_with(&format!("{nt}{}", std::path::MAIN_SEPARATOR)) {
        return;
    }
    let pp = projects_path();
    let mut data = load_json(Path::new(&pp), json!({}));
    if !data.is_object() {
        data = json!({});
    }
    let seen = vget(&data, "projects").as_object().map(|m| m.iter().filter(|(p, _)| normcase(p) == nf).map(|(_, r)| py_float(vget(r, "last_used"))).fold(0.0, f64::max)).unwrap_or(0.0);
    if now() - seen < 60.0 {
        return;
    }
    if crate::storage::make_dirs(home_dir()).is_err() {
        return;
    }
    if !data["projects"].is_object() {
        data["projects"] = json!({});
    }
    data["projects"][&full] = json!({"last_used": now()});
    data["projects"] = merge_project_entries(&data["projects"], None);
    let _ = save_json(Path::new(&pp), &data);
}

#[cfg(test)]
pub static TEST_ASK_LINE_INPUT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
#[cfg(test)]
pub type AskLineFnHook = Box<dyn FnMut(&str) -> Option<String> + Send>;
#[cfg(test)]
pub static TEST_ASK_LINE_FN: std::sync::Mutex<Option<AskLineFnHook>> = std::sync::Mutex::new(None);

/// One line typed at the menu, or None at the end of the input, so a scripted run ends cleanly.
// Comment (workaround): Ctrl+C is not caught as KeyboardInterrupt here; it ends the process as Rust's default does
pub fn ask_line(prompt: &str) -> Option<String> {
    write_out(prompt);
    let _ = std::io::stdout().flush();
    #[cfg(test)]
    if let Some(f) = TEST_ASK_LINE_FN.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        return f(prompt);
    }
    #[cfg(test)]
    if let Some(ans) = TEST_ASK_LINE_INPUT.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let ans = ans.trim_end_matches(['\n', '\r']).to_string();
        if tee_text().is_some() {
            tee_parts_append(&format!("{ans}\n"));
        }
        return Some(ans.trim().to_string());
    }
    let mut ans = String::new();
    let _place = crate::engine::r1::footer_more::hang_place(crate::engine::r1::footer_more::question_place(prompt));
    match std::io::stdin().read_line(&mut ans) {
        Ok(0) | Err(_) => {
            println!("");
            None
        }
        Ok(_) => {
            let ans = ans.trim_end_matches(['\n', '\r']).to_string();
            // Comment (decision): the terminal echoes what was typed but never through stdout, so without this the copied output showed each question with no answer
            if tee_text().is_some() {
                tee_parts_append(&format!("{ans}\n"));
            }
            Some(ans.trim().to_string())
        }
    }
}

pub fn ago_text(ts: f64) -> String {
    let age = (now() - ts).max(0.0);
    if age < 7200.0 {
        return format!("{}m ago", (age / 60.0).floor() as i64);
    }
    if age < 172800.0 { format!("{}h ago", (age / 3600.0).floor() as i64) } else { format!("{}d ago", (age / 86400.0).floor() as i64) }
}

/// The system clipboard's text, or None when no tool here can read it.
pub fn clipboard_text() -> Option<String> {
    let run = |cmd: &[&str]| -> Option<String> {
        let mut c = Command::new(cmd[0]);
        c.args(&cmd[1..]).stdin(Stdio::null()).stderr(Stdio::null());
        let (st, out) = run_timeout(&mut c, 30.0)?;
        if st.success() { Some(String::from_utf8_lossy(&out).into_owned()) } else { None }
    };
    if cfg!(windows) {
        return run(&["powershell", "-NoProfile", "-NonInteractive", "-Command", "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-Clipboard -Raw"]);
    }
    for cmd in [&["pbpaste"][..], &["wl-paste", "--no-newline"], &["xclip", "-selection", "clipboard", "-o"], &["xsel", "--clipboard", "--output"]] {
        if which(cmd[0]).is_some() {
            if let Some(t) = run(cmd) {
                return Some(t);
            }
        }
    }
    None
}

static HERE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?ms)^\s*@'[ \t]*\n(.*?)^\s*'@").unwrap());
static HEREDOC_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?ms)<<\s*'?EOF'?[ \t]*\n(.*?)^EOF[ \t]*$").unwrap());
static WS_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\s*@WORKSPACE\b").unwrap());

/// The harness script inside copied text -> the script, or '' when it has no @WORKSPACE line.
pub fn clipboard_script(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let body = HERE_RE.captures(&text).or_else(|| HEREDOC_RE.captures(&text)).map(|c| c[1].to_string()).unwrap_or_else(|| text.clone());
    if WS_RE.is_match(&body) { body } else { String::new() }
}

/// Run one harness script with this harness, the script on its stdin. -> (exit status, its stdout and stderr when captured).
// Comment (workaround): Python ran [sys.executable, __file__] with the script as input; the Rust harness runs itself
fn run_self_script(script: &str, env_drop: &[&str], capture: bool) -> Vec<u8> {
    let mut c = self_command(&[]);
    for k in env_drop {
        c.env_remove(k);
    }
    c.env("PYTHONIOENCODING", "utf-8").stdin(Stdio::piped());
    if capture {
        c.stdout(Stdio::piped()).stderr(Stdio::piped());
    }
    let Ok(mut child) = c.spawn() else { return vec![] };
    if let Some(mut si) = child.stdin.take() {
        let _ = si.write_all(script.as_bytes());
    }
    match child.wait_with_output() {
        Ok(o) => {
            let mut b = o.stdout;
            b.extend(o.stderr);
            b
        }
        Err(_) => vec![],
    }
}

/// Menu s, paste mode: each Enter runs the harness script on the clipboard with this harness, until q.
pub fn run_clipboard_script() {
    println!("\n  PASTE MODE: copy a harness script from the chat, then press Enter here to run it; q goes back");
    // Comment (decision): the R-paste-mode rule asked the AI to notice that the user runs scripts here and to tell them; the harness knows it first
    println!("  (a workaround for a window that cannot take a paste, such as Command Prompt or the old PowerShell console: in PowerShell, paste the whole command from the chat with Ctrl+V and press Enter)");
    let mut last: Option<String> = None;
    loop {
        let Some(ans) = ask_line("  Enter = run the copied script, r = run the last one again, q = back: ") else { return };
        let a = ans.trim().to_lowercase();
        if ["q", "quit", "b", "back", "exit"].contains(&a.as_str()) {
            return;
        }
        let Some(text) = clipboard_text() else {
            println!("  the clipboard could not be read here");
            continue;
        };
        let script = clipboard_script(&text);
        if script.is_empty() {
            println!("  the clipboard holds no harness script (no @WORKSPACE line): copy the whole script the chat gave you, then press Enter");
            continue;
        }
        // Comment (decision): Enter runs only what was copied since the last run, so a second Enter by habit does not run the same script twice; r runs it again on purpose
        if last.as_deref() == Some(script.as_str()) && a != "r" {
            println!("  the clipboard still holds the script that just ran: copy the next one, or type r to run it again");
            continue;
        }
        println!("  running the harness script from the clipboard...\n");
        // Comment (decision): seen 2026-12-05: Command Prompt cannot read the PowerShell here-string at all, and right-click paste in the old Windows PowerShell window reverses the lines (openai/codex#49567), so the menu runs a copied script itself, the same from every terminal
        let _ = std::io::stdout().flush();
        run_self_script(&script, &[], false);
        last = Some(script);
    }
}

/// The harness scripts in a manual chat's reply, in order.
pub fn pipeline_adapter_scripts(text: &str) -> Vec<String> {
    let text = text.replace("\r\n", "\n");
    let mut found: Vec<String> = HERE_RE.captures_iter(&text).map(|c| c[1].to_string()).collect();
    if found.is_empty() {
        found = HEREDOC_RE.captures_iter(&text).map(|c| c[1].to_string()).collect();
    }
    let mut scripts: Vec<String> = found.into_iter().filter(|s| WS_RE.is_match(s)).collect();
    if scripts.is_empty() && WS_RE.is_match(&text) {
        scripts = vec![text];
    }
    scripts
}

// Comment (decision): an allowlist, not the desk's change list: nobody reads a plugin-driven script before it runs, and the desk's list leaves out @RUN, @UNDO, notes and the like, so anything but these plain reads waits for the user's --approve
// Comment (workaround): regex crate has no lookaround; was r"^@(SESSION|...|VERDICTS\s+find|KB(?!\s+add\b))\b"; the KB case is checked by hand in pipeline_adapter_read
pub static PIPELINE_ADAPTER_READ_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^@(SESSION|WORKSPACE|SCRIPT|PART|PROBE|GREP|FIND|XREF|LIST_DIR|HELP|CONTEXT|PLAYBOOK|RULES|PING|VERDICTS\s+find)\b").unwrap());

/// PIPELINE_ADAPTER_READ_RE.match(line), the @KB case included.
pub fn pipeline_adapter_read(line: &str) -> bool {
    static KB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^@KB\b").unwrap());
    static KB_ADD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^@KB\s+add\b").unwrap());
    PIPELINE_ADAPTER_READ_RE.is_match(line) || (KB.is_match(line) && !KB_ADD.is_match(line))
}

/// The lines of a script that pipeline-adapter will not run without the user's approval.
pub fn pipeline_adapter_asks(script: &str) -> Vec<String> {
    script.split('\n').map(|l| l.trim()).filter(|l| !l.is_empty() && !pipeline_adapter_read(l)).map(|l| l.to_string()).collect()
}

/// harness.py --pipeline-adapter [--chat <id>] [--approve] [--changes ask|run]: one turn of a manual chat driven by a plugin.
pub fn pipeline_adapter_cli() {
    std::env::set_var("LLM_HARNESS_NO_COPY", "1");
    let mut reply = String::new();
    if !std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        let mut b = vec![];
        let _ = std::io::stdin().read_to_end(&mut b);
        reply = String::from_utf8_lossy(&b).into_owned();
    }
    let chat = arg_value("--chat").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "default".into());
    let approve = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).any(|a| a == "--approve") || arg_value("--changes").unwrap_or_else(|| "ask".into()).trim().to_lowercase() == "run";
    let answer = |d: Value| println!("{}", dumps(&d, None, false));
    let scripts = pipeline_adapter_scripts(&reply);
    if scripts.is_empty() {
        // Comment (decision): the manual chat format already says when the loop stops: a question turn opens with 'Question for you:' and carries no script, and after an accidental paste or a LOOP CHECK footer the chat answers in short lines with no script; either way the user speaks next
        let question = Regex::new(r"(?m)^[\s*_#>]*Question for you:").unwrap().is_match(&reply);
        return answer(json!({"action": "stop", "why": if question { "question" } else { "no-script" }, "detail": if question { "the chat asks the user something; the user answers in the chat" } else { "the reply holds no harness script (a short reply, a done message or a loop check); the user speaks next" }}));
    }
    let joined = scripts.join("\n");
    let digest = sha1_hex(joined.as_bytes());
    let path = join(&[&home_dir(), "pipeline_adapter.json"]);
    let mut data = load_json(Path::new(&path), json!({}));
    if !data.is_object() {
        data = json!({});
    }
    if vget(vget(&data, &chat), "last").as_str() == Some(digest.as_str()) {
        return answer(json!({"action": "stop", "why": "repeat", "detail": "the chat sent the script that already ran for it; the user speaks next"}));
    }
    let kind = desk_script_cat(&joined);
    let asks = pipeline_adapter_asks(&joined);
    // Comment (decision): in a manual chat the user's paste is the approval; with nobody pasting, a script that does more than read waits until the plugin asks the user and calls again with --approve (--changes run lifts that for the user who accepts it)
    if !asks.is_empty() && !approve {
        return answer(json!({"action": "confirm", "kind": kind, "asks": &asks[..asks.len().min(20)], "script": joined, "detail": "the script does more than read (a change, a command, notes or sessions): show it to the user, and call again with --approve to run it"}));
    }
    // Comment (constraint): the scripts run as the manual chat's own, so no host's agent variables may leak in: they would switch on auto-shell rules and refusals the chat was never briefed on
    let mut outs: Vec<String> = vec![];
    for s in &scripts {
        std::env::set_var("LLM_HARNESS_NO_COPY", "1");
        outs.push(String::from_utf8_lossy(&run_self_script(s, &DESK_AGENT_ENV, true)).replace("\r\n", "\n"));
    }
    let text = outs.join("\n");
    let _ = crate::storage::make_dirs(home_dir());
    data[&chat] = json!({"last": digest, "at": now()});
    let _ = save_json(Path::new(&path), &data);
    answer(json!({"action": "send", "kind": kind, "scripts": scripts.len(), "loop_check": text.contains("=== LOOP CHECK:"), "text": text}));
}

pub static UNREACHABLE: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
#[cfg(test)]
pub type IsDirHook = std::sync::Arc<dyn Fn(&str) -> bool + Send + Sync>;
#[cfg(test)]
pub static TEST_IS_DIR: std::sync::Mutex<Option<IsDirHook>> = std::sync::Mutex::new(None);

/// [(path, Some(true/false), or None when the check gave no answer within `wait` seconds)], each folder checked on its own thread.
pub fn dirs_reachable(paths: &[String], wait: Option<f64>) -> Vec<(String, Option<bool>)> {
    let wait = wait.unwrap_or(1.5);
    let (tx, rx) = std::sync::mpsc::channel::<(String, bool)>();
    let end = now() + wait;
    let mut pending = 0;
    #[cfg(test)]
    let dir_hook = TEST_IS_DIR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for p in paths {
        if UNREACHABLE.lock().unwrap().contains(p) {
            continue;
        }
        let (tx, p) = (tx.clone(), p.clone());
        #[cfg(test)]
        let h = dir_hook.clone();
        std::thread::spawn(move || {
            #[cfg(test)]
            let r = match h { Some(f) => f(&p), None => Path::new(&p).is_dir() };
            #[cfg(not(test))]
            let r = Path::new(&p).is_dir();
            let _ = tx.send((p, r));
        });
        pending += 1;
    }
    drop(tx);
    let mut got: Vec<(String, bool)> = vec![];
    while pending > 0 {
        let left = (end - now()).max(0.0);
        match rx.recv_timeout(std::time::Duration::from_secs_f64(left)) {
            Ok(x) => {
                got.push(x);
                pending -= 1;
            }
            Err(_) => break,
        }
    }
    let mut out = vec![];
    for p in paths {
        let r = got.iter().find(|(q, _)| q == p).map(|x| x.1);
        if r.is_none() {
            UNREACHABLE.lock().unwrap().insert(p.clone());
        }
        out.push((p.clone(), r));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_bits() {
        let m = merge_project_entries(&json!({"x:\\a": {"last_used": 5}, "X:\\A": {"last_used": 9}, "d:\\b": {"last_used": 1}}), Some(&|s: &str| s.to_lowercase()));
        assert_eq!(m, json!({"X:\\A": {"last_used": 9}, "D:\\b": {"last_used": 1}}));
        // Comment (constraint): readme-intro PM-028: JSON keys keep insertion order once serde_json's preserve_order is on at merge; this crate's build sorts them today, so the order is not asserted
        let pasted = "pre\n@'\n@WORKSPACE /x\n@PROBE /a\n'@ | python h.py\n";
        assert_eq!(clipboard_script(pasted), "@WORKSPACE /x\n@PROBE /a\n");
        assert_eq!(clipboard_script("@PROBE /a"), "");
        assert_eq!(pipeline_adapter_scripts(pasted).len(), 1);
        assert_eq!(pipeline_adapter_asks("@WORKSPACE /x\n@KB rust\n@KB add rust\n@RUN ls\n\n@VERDICTS find x"), vec!["@KB add rust".to_string(), "@RUN ls".into()]);
        assert_eq!(ago_text(now() - 125.0), "2m ago");
        assert_eq!(ago_text(now() - 3.0 * 86400.0), "3d ago");
        let d = dirs_reachable(&[".".to_string(), "/no/such/dir/x".into()], None);
        assert_eq!(d, vec![(".".to_string(), Some(true)), ("/no/such/dir/x".to_string(), Some(false))]);
    }
}
