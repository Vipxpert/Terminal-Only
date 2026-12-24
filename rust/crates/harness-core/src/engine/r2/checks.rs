// /llm_harness/rust/crates/harness-core/src/engine/r2/checks.rs
// harness.py 7290-7380: the user's project check commands (--check), running them after a change, and --link.

use super::pyutil::*;
use super::sessions::*;
use super::state::*;
use super::stubs::*;
use crate::engine::common::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Where the user's check commands live: a file in the harness's own folder, never in the project (LLM_HARNESS_CHECKS overrides it for tests).
pub fn checks_path() -> String {
    let e = env_or("LLM_HARNESS_CHECKS");
    if !e.is_empty() {
        return e;
    }
    join(&[&dirname(&abspath(&SELF_PATH)), "checks.json"])
}

/// {'.ext': 'command'} the user set for the current project on this machine with --check.
pub fn project_checks() -> HashMap<String, String> {
    let data = load_json(Path::new(&checks_path()), json!({}));
    let mine = vget(&data, &normcase(&abspath(".")));
    let mut out = HashMap::new();
    if let Some(o) = mine.as_object() {
        for (k, v) in o {
            if let Some(s) = v.as_str() {
                if k.starts_with('.') && !s.trim().is_empty() {
                    out.insert(k.clone(), s.to_string());
                }
            }
        }
    }
    out
}

// Comment (workaround): a run starts a non-login bash, which never reads the profile where rustup adds ~/.cargo/bin, so cargo was missing from a run's PATH; the prefix is expanded by that bash itself, so it uses that shell's own home
pub const RUN_PATH_PREFIX: &str = "PATH=\"$HOME/.cargo/bin:$PATH\"; ";

/// A check command's exit: its code, 'timeout' after five minutes, or None when it could not start.
#[derive(Clone, Debug, PartialEq)]
pub enum CheckRc {
    Code(i64),
    Timeout,
    NoStart,
}

/// (exit code, output) of one check command run from the workspace folder in the harness's shell.
pub fn run_check_command(cmd: &str) -> (CheckRc, String) {
    let args: Vec<String> = if cfg!(windows) {
        let ps = which("powershell").or_else(|| which("pwsh")).unwrap_or_else(|| "powershell".into());
        vec![ps, "-NoProfile".into(), "-NonInteractive".into(), "-Command".into(), cmd.into()]
    } else {
        vec![which("bash").unwrap_or_else(|| "/bin/sh".into()), "-c".into(), format!("{RUN_PATH_PREFIX}{cmd}")]
    };
    let mut child = match Command::new(&args[0]).args(&args[1..]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
        Ok(c) => c,
        Err(e) => return (CheckRc::NoStart, py_oserror(&e, &args[0])),
    };
    let mut so = child.stdout.take().unwrap();
    let mut se = child.stderr.take().unwrap();
    let to = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = so.read_to_end(&mut b);
        b
    });
    let te = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = se.read_to_end(&mut b);
        b
    });
    let deadline = Instant::now() + Duration::from_secs(300);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {
                if Instant::now() > deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return (CheckRc::Timeout, String::new());
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return (CheckRc::NoStart, py_oserror(&e, &args[0])),
        }
    };
    let out = text_out(&to.join().unwrap_or_default()) + &text_out(&te.join().unwrap_or_default());
    (CheckRc::Code(status.code().unwrap_or(-1) as i64), out.trim().to_string())
}

pub fn rc_text(rc: &CheckRc) -> String {
    match rc {
        CheckRc::Code(c) => c.to_string(),
        CheckRc::Timeout => "timeout".into(),
        CheckRc::NoStart => "None".into(),
    }
}

/// After a change, run the user's own check command once per command for the file types that changed. It only reports and never rolls anything back.
pub fn run_project_checks(changed: &[String], status: &mut Value, rolled: &[String]) {
    let checks = project_checks();
    let mut done: HashMap<String, (CheckRc, String)> = HashMap::new();
    for rel in changed {
        let Some(cmd) = checks.get(&splitext_ext(rel).to_lowercase()).cloned() else { continue };
        if cmd.is_empty() || rolled.contains(rel) || !isfile(rel) {
            continue;
        }
        if !done.contains_key(&cmd) {
            let r = run_check_command(&cmd);
            if let CheckRc::Code(c) = r.0 {
                if c != 0 {
                    let lines = splitlines(&r.1);
                    let tail = &lines[lines.len().saturating_sub(40)..];
                    println!("\n=== PROJECT CHECK: {} (exit {}) ===\n{}", cmd, c, tail.join("\n"));
                }
            }
            done.insert(cmd.clone(), r);
        }
        let (rc, out) = done[&cmd].clone();
        status[rel.as_str()] = json!(match rc {
            CheckRc::Code(0) => format!("PASS (project check: {cmd})"),
            CheckRc::Timeout => format!("CHECK TIMED OUT ({cmd}, 300 s)"),
            CheckRc::NoStart => format!("CHECK UNCHECKED ({} could not start: {})", cmd, cprefix(&out, 100)),
            CheckRc::Code(_) => {
                let lines = splitlines(&out);
                let last = lines.last().copied().unwrap_or("see the output above");
                format!("CHECK FAILED ({} exit {}: {})", cmd, rc_text(&rc), cprefix(last, 120))
            }
        });
    }
}

/// User-only command: harness.py --workspace <folder> --check [<.ext> <command...> | <.ext> --clear].
pub fn check_cli() -> Result<(), String> {
    let argv: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let after: Vec<String> = argv.iter().skip(argv.iter().position(|a| a == "--check").map(|i| i + 1).unwrap_or(argv.len())).cloned().collect();
    let mut rest: Vec<String> = vec![];
    let mut k = 0;
    while k < after.len() {
        if after[k] == "--workspace" {
            k += 2;
            continue;
        }
        rest.push(after[k].clone());
        k += 1;
    }
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() {
        println!("usage: harness.py --workspace <project folder> --check [<.ext> <command> | <.ext> --clear] | {err}");
        return Ok(());
    }
    let (key, path) = (normcase(&abspath(".")), checks_path());
    let _lock = state_lock("check_cli")?;
    let mut data = load_json(Path::new(&path), json!({}));
    if !data.is_object() {
        data = json!({});
    }
    let mut mine = match vget(&data, &key) {
        Value::Object(o) => o.clone(),
        _ => serde_json::Map::new(),
    };
    if rest.is_empty() {
        let mut items: Vec<(String, String)> = mine.iter().map(|(k, v)| (k.clone(), vstr(v))).collect();
        items.sort();
        let joined = items.iter().map(|(k, v)| format!("{k} -> {v}")).collect::<Vec<_>>().join("; ");
        println!("check commands for {} on this machine: {}", abspath("."), if joined.is_empty() { "none".to_string() } else { joined });
        return Ok(());
    }
    let ext = rest[0].to_lowercase();
    if !regex::Regex::new(r"^\.[a-z0-9]+$").unwrap().is_match(&ext) || rest.len() < 2 {
        println!("usage: harness.py --workspace <project folder> --check <.ext> <command> | <.ext> --clear");
        return Ok(());
    }
    if rest[1..] == ["--clear".to_string()] {
        mine.remove(&ext);
        println!("CHECK CLEARED: {ext} files have no check command in this project");
    } else {
        let cmd = rest[1..].join(" ");
        println!("CHECK SET: after a change to a {ext} file the harness runs: {cmd}");
        mine.insert(ext, json!(cmd));
    }
    data[key.as_str()] = Value::Object(mine);
    makedirs(&dirname(&abspath(&path)));
    let _ = save_json(Path::new(&path), &data);
    Ok(())
}

/// User-only command: harness.py --workspace <folder> --link <session> <chat address>.
pub fn link_cli() -> Result<(), String> {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let i = args.iter().position(|a| a == "--link").unwrap_or(0);
    let sess = args.get(i + 1).cloned().unwrap_or_default();
    let link = args.get(i + 2).cloned().unwrap_or_default();
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() || sess.is_empty() || !valid_link(Some(&link)) {
        println!("usage: harness.py --workspace <project folder> --link <session> <chat address starting with http>{}", if !err.is_empty() { format!(" | {err}") } else { String::new() });
        return Ok(());
    }
    {
        let _lock = state_lock("link_cli")?;
        let sp = sessions_path();
        let mut reg = load_json(Path::new(&sp), json!({}));
        if !has(&reg, &sess) {
            let mut names: Vec<String> = reg.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
            names.sort();
            let j = names.join(", ");
            println!("no session named {} in this project; sessions: {}", sess, if j.is_empty() { "none".to_string() } else { j });
            return Ok(());
        }
        reg[sess.as_str()]["link"] = json!(link);
        reg[sess.as_str()]["link_asked"] = json!(true);
        let _ = save_json(Path::new(&sp), &reg);
    }
    println!("LINKED: session {sess} -> {link}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitext_like_python() {
        assert_eq!(splitext_ext("src/a.RS"), ".RS");
        assert_eq!(splitext_ext(".bashrc"), "");
        assert_eq!(splitext_ext("a.tar.gz"), ".gz");
        assert_eq!(splitext_ext("dir.x/file"), "");
    }

    #[cfg(unix)]
    #[test]
    fn run_check_command_reports_exit_and_output() {
        // Comment (constraint): the suite ports change the process's working folder while they hold SERIAL; beside them the shell here started in a deleted folder and said so in the output
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let (rc, out) = run_check_command("echo hi; exit 3");
        assert_eq!(rc, CheckRc::Code(3));
        assert_eq!(out, "hi");
    }
}
