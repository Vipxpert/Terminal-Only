// /llm_harness/rust/crates/harness-core/src/engine/r4/notes_store.rs
//! harness.py L22387-22631: machine notes, the notes file (load, write, print), the @NOTE_* operations, and how a script calls this file.

use super::layer_print::layer_waiting_snapshot;
use super::layered::{layer_rest_problem, py_str};
use super::notes::{machine_notes_path, note_mark, note_rule, NOTE_ENTRY_RE, NOTE_HEADER_RE};
use super::rule_ops::execute_rule_op;
use super::stubs::{agent_mode, print, sessions_path, todo_aim_mark, CURRENT_SESSION};
use super::workspace::user_home;
use crate::engine::common::now;
use crate::engine::r1::pyos::os_path_dirname;
use crate::engine::r1::{ask_console, gv, load_json, truthy, SELF_PATH, WORKSPACE_NOTES_PATH};
use regex::Regex;
use serde_json::{json, Value};

/// str.splitlines over text read in universal-newline mode.
pub(crate) fn py_splitlines(t: &str) -> Vec<String> {
    let t = t.replace("\r\n", "\n").replace('\r', "\n");
    let mut out: Vec<String> = t.split(|c| matches!(c, '\n' | '\x0b' | '\x0c' | '\x1c' | '\x1d' | '\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}')).map(String::from).collect();
    if out.last().map_or(false, |l| l.is_empty()) {
        out.pop();
    }
    out
}

fn head(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

fn cur() -> Option<String> {
    CURRENT_SESSION.lock().unwrap().clone().filter(|s| !s.is_empty())
}

fn find_mut<'a>(notes: &'a mut [Value], id: &str) -> Option<&'a mut Value> {
    notes.iter_mut().find(|n| n["id"] == json!(id))
}

/// @NOTE_PIN for machine notes: 'machine' = every chat on this machine, new ones too; 'machine current' = only the chats that exist now; a project note becomes a machine note only after the user agrees at the terminal; a machine note pinned to any other audience returns to this project.
pub fn pin_machine_note(note_id: &str, low: &str) -> Result<(), String> {
    let mpath = machine_notes_path();
    let (mut mnotes, mnext) = load_workspace_notes(Some(&mpath))?;
    let (mut pnotes, pnext) = load_workspace_notes(None)?;
    let words: Vec<&str> = low.split_whitespace().collect();
    if words[0] == "machine" {
        let current = words.len() > 1 && ["current", "now", "existing"].contains(&words[1]);
        let who = if current { json!([format!("since {:.3}", now())]) } else { json!(["*"]) };
        let shown = if current { "the chats on this machine that exist now, not chats that appear later" } else { "every chat on this machine, in every project, new ones too" };
        if note_id.starts_with('G') {
            let Some(found) = find_mut(&mut mnotes, note_id) else {
                print(&format!("  [NOTE ERROR] machine note not found: {}", note_id));
                return Ok(());
            };
            found["for"] = who;
            found["own"] = json!(false);
            write_workspace_notes(&mnotes, mnext, Some(&mpath))?;
            print(&format!("  [NOTE PINNED] {} -> {}", note_id, shown));
            return Ok(());
        }
        let Some(found) = pnotes.iter().find(|n| n["id"] == json!(note_id)).cloned() else {
            print(&format!("  [NOTE ERROR] note ID not found: {}", note_id));
            return Ok(());
        };
        // Comment (decision): only the user's answer at the terminal makes a project note machine-wide, since it then reaches every project's chats; switching a machine note between new-chats-too and existing-only asks nothing
        let ans = ask_console(&format!("\nThe AI asks to make note {} machine-wide: {}\n  What this is: the note moves from this project to {} and shows in the footer of {}.\nPress Enter to agree, or type n to keep it in this project: ", note_id, head(&py_str(&found["text"]), 200), mpath, shown), true);
        let Some(ans) = ans else {
            print("  [NOTE NOT CHANGED] making a note machine-wide needs you at a terminal to answer. Nothing changed.");
            return Ok(());
        };
        if !["", "y", "yes"].contains(&ans.trim().to_lowercase().as_str()) {
            print(&format!("  [NOTE NOT CHANGED] {} stays in this project.", note_id));
            return Ok(());
        }
        let new_id = format!("G{:03}", mnext);
        mnotes.push(json!({"id": new_id, "text": found["text"], "for": who, "own": false}));
        write_workspace_notes(&mnotes, mnext + 1, Some(&mpath))?;
        let rest: Vec<Value> = pnotes.into_iter().filter(|n| n["id"] != json!(note_id)).collect();
        write_workspace_notes(&rest, pnext, None)?;
        print(&format!("  [NOTE PINNED] {} is now machine note {} -> {}", note_id, new_id, shown));
        return Ok(());
    }
    let Some(found) = mnotes.iter().find(|n| n["id"] == json!(note_id)).cloned() else {
        print(&format!("  [NOTE ERROR] machine note not found: {}", note_id));
        return Ok(());
    };
    let new_id = format!("N{:03}", pnext);
    pnotes.push(json!({"id": new_id, "text": found["text"], "for": null, "own": false}));
    write_workspace_notes(&pnotes, pnext + 1, None)?;
    let rest: Vec<Value> = mnotes.into_iter().filter(|n| n["id"] != json!(note_id)).collect();
    write_workspace_notes(&rest, mnext, Some(&mpath))?;
    print(&format!("  [NOTE MOVED] machine note {} is now this project's note {} (for every chat here); pin it with @NOTE_PIN {} <audience>", note_id, new_id, new_id));
    Ok(())
}

/// Load (notes, next_id) from this project's notes.md, or from another notes file (the machine notes); refuse to overwrite a manually damaged notes file. Err holds the OSError or ValueError text.
pub fn load_workspace_notes(path: Option<&str>) -> Result<(Vec<Value>, i64), String> {
    let path = path.filter(|p| !p.is_empty()).map(String::from).unwrap_or_else(|| gv(&WORKSPACE_NOTES_PATH));
    if !std::path::Path::new(&path).is_file() {
        return Ok((Vec::new(), 1));
    }
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let (mut next_id, mut notes, mut seen) = (1i64, Vec::new(), std::collections::HashSet::new());
    let fm_re = Regex::new(r"^\[(pin|for|own): ([^\]]+)\] (.+)$").unwrap();
    for line in py_splitlines(&text) {
        if let Some(h) = NOTE_HEADER_RE.captures(&line) {
            next_id = next_id.max(h[1].parse().unwrap_or(0));
            continue;
        }
        if line.trim().is_empty() {
            continue;
        }
        let Some(entry) = NOTE_ENTRY_RE.captures(&line) else {
            return Err(format!("unrecognized line in notes.md; refusing to overwrite it: {}", head(&line, 100)));
        };
        let (note_id, text) = (entry[1].to_uppercase(), entry[2].to_string());
        if !seen.insert(note_id.clone()) {
            return Err(format!("duplicate note ID in notes.md: {}", note_id));
        }
        let fm = fm_re.captures(&text);
        notes.push(match &fm {
            Some(f) => json!({"id": note_id, "text": &f[3], "for": f[2].split(',').map(str::trim).filter(|x| !x.is_empty()).collect::<Vec<_>>(), "own": &f[1] == "own"}),
            None => json!({"id": note_id, "text": text, "for": null, "own": false}),
        });
        next_id = next_id.max(note_id[1..].parse::<i64>().unwrap_or(0) + 1);
    }
    Ok((notes, next_id))
}

/// Atomically persist notes (this project's, or another notes file such as the machine notes) while retaining the next ID after removals.
pub fn write_workspace_notes(notes: &[Value], next_id: i64, path: Option<&str>) -> Result<(), String> {
    let path = path.filter(|p| !p.is_empty()).map(String::from).unwrap_or_else(|| gv(&WORKSPACE_NOTES_PATH));
    let dir = os_path_dirname(&path);
    crate::storage::make_dirs(if dir.is_empty() { "." } else { &dir }).map_err(|e| e.to_string())?;
    let tmp = format!("{}.tmp", path);
    let mut body = format!("<!-- llm_harness_notes_next_id: {} -->\n", next_id);
    for note in notes {
        body.push_str(&format!("- [{}] {}{}\n", py_str(&note["id"]), note_mark(note), py_str(&note["text"])));
    }
    let r = std::fs::write(&tmp, body).and_then(|_| std::fs::rename(&tmp, &path)).map_err(|e| e.to_string());
    if std::path::Path::new(&tmp).exists() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// Print the workspace's notes; a search keeps notes whose category, pins or text contain every word of it (case-insensitive).
pub fn print_workspace_notes(query: Option<&str>) {
    let mut notes = match load_workspace_notes(None) {
        Ok((n, _)) => n,
        Err(exc) => {
            print(&format!("WARNING: could not read workspace notes: {}", exc));
            return;
        }
    };
    if let Ok((m, _)) = load_workspace_notes(Some(&machine_notes_path())) {
        notes.extend(m.into_iter().map(|mut n| {
            n["machine"] = json!(true);
            n
        }));
    }
    let q = query.unwrap_or("");
    let words: Vec<String> = q.to_lowercase().split_whitespace().map(String::from).collect();
    if words.len() == 1 && Regex::new(r"^[ng]\d+$").unwrap().is_match(&words[0]) {
        notes.retain(|n| py_str(&n["id"]).to_lowercase() == words[0]);
    } else if !words.is_empty() {
        notes.retain(|n| {
            let who: Vec<String> = n.get("for").and_then(Value::as_array).cloned().unwrap_or_default().iter().map(py_str).collect();
            let hay = format!("{} {}", who.join(" "), py_str(&n["text"])).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        });
    }
    print(&format!("=== WORKSPACE NOTES{} ===", if words.is_empty() { String::new() } else { format!(" matching '{}'", q.trim()) }));
    if notes.is_empty() {
        print("(none)");
        return;
    }
    for note in &notes {
        print(&format!("  [{}] {}{}{}", py_str(&note["id"]), if note.get("machine").map_or(false, truthy) { "[machine] " } else { "" }, note_mark(note), py_str(&note["text"])));
    }
}

/// Apply note commands and print confirmation plus the resulting workspace notes.
pub fn execute_note_ops(ops: &[Value]) {
    let rule_snap = if ops.iter().any(|op| op.get("action") == Some(&json!("rule_go"))) { Some(layer_waiting_snapshot(None, None)) } else { None };
    for op in ops {
        if let Err(exc) = note_op(op, rule_snap.as_ref()) {
            print(&format!("  [NOTE ERROR] {}", exc));
        }
    }
}

fn note_op(op: &Value, rule_snap: Option<&super::layer_print::WaitingSnapshot>) -> Result<(), String> {
    // Comment (decision): a G### id is a machine note, kept in the per-user machine_notes.md instead of this project's notes.md
    let gid = op.get("id").filter(|v| truthy(v)).map_or(String::new(), py_str);
    let npath = if gid.to_uppercase().starts_with('G') { Some(machine_notes_path()) } else { None };
    let (mut notes, next_id) = load_workspace_notes(npath.as_deref())?;
    let action = py_str(&op["action"]);
    let id = gid;
    if action.starts_with("rule") {
        execute_rule_op(op, rule_snap);
        return Ok(());
    }
    match action.as_str() {
        "list" => print_workspace_notes(op.get("query").and_then(Value::as_str)),
        "add" => {
            let mut who = op.get("for").cloned().unwrap_or(Value::Null);
            let own = op.get("own").map_or(false, truthy);
            if own {
                let Some(me) = cur() else {
                    print("  [NOTE ERROR] @NOTE_ADD own needs the script's @SESSION line: the note belongs to that chat");
                    return Ok(());
                };
                who = json!([me]);
            }
            let note_id = format!("N{:03}", next_id);
            let bad = if own || agent_mode() { layer_rest_problem(&note_rule(&json!({"id": note_id, "text": op["text"]})), "") } else { Vec::new() };
            if let Some(b) = bad.first() {
                print(&format!("  [NOTE REFUSED] {}. Nothing was added.", b));
                return Ok(());
            }
            notes.push(json!({"id": note_id, "text": op["text"], "for": who, "own": own}));
            write_workspace_notes(&notes, next_id + 1, None)?;
            print(&format!("  [NOTE ADDED] {}", note_id));
            if own {
                let _ = todo_aim_mark(&note_id);
            }
        }
        "edit" => {
            let Some(found) = find_mut(&mut notes, &id) else {
                print(&format!("  [NOTE ERROR] note ID not found: {}", id));
                return Ok(());
            };
            let own = op.get("own").map_or(false, truthy);
            let bad = if own || found.get("own").map_or(false, truthy) || agent_mode() { layer_rest_problem(&note_rule(&json!({"id": id, "text": op["text"]})), "") } else { Vec::new() };
            if let Some(b) = bad.first() {
                print(&format!("  [NOTE REFUSED] {}. The note was not changed.", b));
                return Ok(());
            }
            found["text"] = op["text"].clone();
            if own {
                let Some(me) = cur() else {
                    print("  [NOTE ERROR] @NOTE_EDIT ... own needs the script's @SESSION line: the note belongs to that chat");
                    return Ok(());
                };
                found["for"] = json!([me]);
                found["own"] = json!(true);
            } else if op.get("for").map_or(false, |f| !f.is_null()) {
                found["for"] = op["for"].clone();
                found["own"] = json!(false);
            }
            let own_now = found.get("own").map_or(false, truthy);
            write_workspace_notes(&notes, next_id, npath.as_deref())?;
            print(&format!("  [NOTE EDITED] {}", id));
            if own_now {
                let _ = todo_aim_mark(&id);
            }
        }
        "pin" => {
            let aud = Regex::new(r"(?i)^(pin|for)\s+").unwrap().replace(py_str(&op["aud"]).trim(), "").to_string();
            let low = aud.to_lowercase();
            let first = low.split_whitespace().next().unwrap_or_else(|| panic!("IndexError: list index out of range"));
            if id.starts_with('G') || first == "machine" {
                return pin_machine_note(&id, &low);
            }
            let names_now: Vec<String> = load_json(&sessions_path(), json!({})).as_object().map_or(Vec::new(), |o| o.keys().cloned().collect());
            let Some(found) = find_mut(&mut notes, &id) else {
                print(&format!("  [NOTE ERROR] note ID not found: {}", id));
                return Ok(());
            };
            let shown = if ["all", "plain", "none"].contains(&low.as_str()) {
                found["for"] = Value::Null;
                found["own"] = json!(false);
                "every chat, and runs without a session".to_string()
            } else if low == "own" {
                let Some(me) = cur() else {
                    print("  [NOTE ERROR] @NOTE_PIN ... own needs the script's @SESSION line: the note belongs to that chat");
                    return Ok(());
                };
                found["for"] = json!([me]);
                found["own"] = json!(true);
                "this chat's own to-do".to_string()
            } else if ["current", "now", "existing"].contains(&low.as_str()) {
                // Comment (decision): a snapshot of the registered session names, so chats that appear later do not get the note; the opposite is * (every chat with a session, new ones too), and @NOTE_PIN switches between the two without touching the text
                let mut names = names_now;
                names.sort();
                if names.is_empty() {
                    print("  [NOTE ERROR] @NOTE_PIN current needs at least one registered session; none exists yet");
                    return Ok(());
                }
                found["for"] = json!(names);
                found["own"] = json!(false);
                format!("the {} chat(s) that exist now ({}), not chats that appear later", names.len(), names.join(", "))
            } else {
                let names: Vec<String> = aud.split(',').map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect();
                if names.is_empty() {
                    print("  [NOTE ERROR] @NOTE_PIN needs *, chat names, all or own");
                    return Ok(());
                }
                found["for"] = json!(names);
                found["own"] = json!(false);
                if names == ["*"] { "every chat with a session, new ones too".to_string() } else { names.join(", ") }
            };
            write_workspace_notes(&notes, next_id, npath.as_deref())?;
            print(&format!("  [NOTE PINNED] {} -> {}", id, shown));
        }
        "brief" => {
            let Some(found) = find_mut(&mut notes, &id) else {
                print(&format!("  [NOTE ERROR] note ID not found: {}", id));
                return Ok(());
            };
            let short = py_str(&op["short"]);
            if short.contains(" || ") || short.is_empty() {
                print("  [NOTE ERROR] the short text must be non-empty and must not contain ' || '");
                return Ok(());
            }
            // Comment (decision): the existing text is kept whole behind the new short part (an old short part is replaced), so briefing a long note never means retyping it; audience, pin and own mark are untouched
            let text = py_str(&found["text"]);
            let full = text.split_once(" || ").map_or(text.as_str(), |x| x.1).to_string();
            found["text"] = json!(format!("{} || {}", short, full));
            write_workspace_notes(&notes, next_id, npath.as_deref())?;
            print(&format!("  [NOTE BRIEFED] {}", id));
        }
        "remove" => {
            let kept: Vec<Value> = notes.iter().filter(|n| n["id"] != json!(id)).cloned().collect();
            if kept.len() == notes.len() {
                print(&format!("  [NOTE ERROR] note ID not found: {}", id));
                return Ok(());
            }
            write_workspace_notes(&kept, next_id, npath.as_deref())?;
            print(&format!("  [NOTE REMOVED] {}", id));
        }
        _ => {}
    }
    Ok(())
}

/// Build the shell invocation for `self_path` under `home`: uses `<install_dir>/bin/llm_harness[.exe] --engine` when that binary exists on disk, and falls back to `python`/`python3` when it does not.
fn harness_call_for(shell: &str, self_path: &str, home: &str) -> String {
    let sep = std::path::MAIN_SEPARATOR;
    let home_trim = home.trim_end_matches(['/', '\\']);
    let exe_name = if cfg!(windows) || shell == "powershell" { "llm_harness.exe" } else { "llm_harness" };
    let exe_path = std::path::Path::new(self_path)
        .parent()
        .map(|d| d.join("bin").join(exe_name))
        .filter(|p| p.is_file());
    let rel_under_home = |p: &str| -> Option<String> {
        let p_norm = p.replace('\\', "/");
        let h_norm = home_trim.replace('\\', "/");
        if h_norm.is_empty() {
            return None;
        }
        let prefix = format!("{h_norm}/");
        if cfg!(windows) {
            if p_norm.to_ascii_lowercase().starts_with(&prefix.to_ascii_lowercase()) {
                return Some(p_norm[prefix.len()..].to_string());
            }
        } else if let Some(rest) = p_norm.strip_prefix(&prefix) {
            return Some(rest.to_string());
        }
        None
    };
    if let Some(exe) = exe_path {
        let exe_s = exe.to_string_lossy().into_owned();
        if shell == "powershell" {
            let shown = match rel_under_home(&exe_s) {
                Some(t) => format!("$HOME\\{}", t.replace('/', "\\")),
                None => exe_s.replace('/', "\\"),
            };
            return format!("& \"{shown}\" --engine");
        }
        let shown = match rel_under_home(&exe_s) {
            Some(t) if !t.contains(' ') => format!("~/{t}"),
            _ => format!("'{exe_s}'"),
        };
        return format!("{shown} --engine");
    }
    let inside = self_path.starts_with(&format!("{}{}", home, sep));
    let tail: String = self_path.chars().skip(home.chars().count() + 1).collect();
    if shell == "powershell" {
        return format!("python \"{}\"", if inside { format!("$HOME\\{}", tail.replace('/', "\\")) } else { self_path.to_string() });
    }
    format!("python3 {}", if inside && !tail.contains(' ') { format!("~/{}", tail.replace(sep, "/")) } else { format!("'{self_path}'") })
}

/// How a script invokes this file from any folder, in the user's shell.
pub fn harness_call(shell: &str) -> String {
    harness_call_for(shell, &SELF_PATH, &user_home())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn notes_file_matches_python() {
        let base = std::env::temp_dir().join("r4_notes");
        let _ = crate::storage::make_dirs(&base);
        let good = base.join("good.md");
        std::fs::write(&good, "<!-- llm_harness_notes_next_id: 7 -->\r\n- [N001] plain note\n\n- [N003] [pin: a, mig-*] pinned || more\n- [N010] [own: me] my todo\n- [G002] [for: x] old style\n").unwrap();
        let bad = base.join("bad.md");
        std::fs::write(&bad, "- [N001] ok\nnot a note line\n").unwrap();
        let dup = base.join("dup.md");
        std::fs::write(&dup, "- [N001] a\n- [n001] b\n").unwrap();
        let (py_out, rs_out) = (base.join("py_out.md"), base.join("rs_out.md"));
        let paths: Vec<String> = [&good, &bad, &dup, &base.join("none.md")].iter().map(|p| p.to_string_lossy().to_string()).collect();
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let py = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\nps = json.loads({:?})\nr = []\nfor p in ps:\n    try:\n        r.append(list(h.load_workspace_notes(p)))\n    except ValueError as e:\n        r.append(str(e))\nh.write_workspace_notes(r[0][0], r[0][1], {:?})\nprint(json.dumps([r, open({:?}, encoding='utf-8').read(), h.SELF_PATH]))", root, json!(paths).to_string(), py_out.to_string_lossy(), py_out.to_string_lossy());
        let Ok(out) = Command::new("python3").arg("-c").arg(&py).output() else { return };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let got: Vec<Value> = paths.iter().map(|p| match load_workspace_notes(Some(p)) {
            Ok((n, i)) => json!([n, i]),
            Err(e) => json!(e),
        }).collect();
        assert_eq!(json!(got), want[0], "load_workspace_notes");
        let (n, i) = load_workspace_notes(Some(&paths[0])).unwrap();
        write_workspace_notes(&n, i, Some(&rs_out.to_string_lossy())).unwrap();
        assert_eq!(json!(std::fs::read_to_string(&rs_out).unwrap()), want[1], "write_workspace_notes");
        assert_eq!(py_splitlines("a\x0bb\u{2028}c\n\nd\r\n"), vec!["a", "b", "c", "", "d"]);
    }

    #[test]
    fn harness_call_uses_installed_program_when_present_and_python_when_absent() {
        let base = std::env::temp_dir().join(format!("lh-hcall-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let home = base.join("home");
        let inst = home.join(".llm_harness");
        std::fs::create_dir_all(inst.join("bin")).unwrap();
        let hpy = inst.join("harness.py").to_string_lossy().into_owned();
        let home_s = home.to_string_lossy().into_owned();

        // Without binary: python fallback
        assert_eq!(harness_call_for("powershell", &hpy, &home_s), "python \"$HOME\\.llm_harness\\harness.py\"");
        assert_eq!(harness_call_for("sh", &hpy, &home_s), "python3 ~/.llm_harness/harness.py");

        // With binary: direct program with --engine
        std::fs::write(inst.join("bin").join("llm_harness.exe"), b"MZ").unwrap();
        assert_eq!(harness_call_for("powershell", &hpy, &home_s), "& \"$HOME\\.llm_harness\\bin\\llm_harness.exe\" --engine");
        let sh_exe = if cfg!(windows) { "llm_harness.exe" } else { "llm_harness" };
        std::fs::write(inst.join("bin").join(sh_exe), b"bin").unwrap();
        assert_eq!(harness_call_for("sh", &hpy, &home_s), format!("~/.llm_harness/bin/{sh_exe} --engine"));

        let _ = std::fs::remove_dir_all(&base);
    }
}
