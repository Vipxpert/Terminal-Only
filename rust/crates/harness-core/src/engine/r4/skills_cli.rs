// /llm_harness/rust/crates/harness-core/src/engine/r4/skills_cli.rs
//! harness.py L23996-24106: --skills, @SESSIONS and @HISTORY.

use super::layered::py_str;
use super::skills::{skill_state, skills_all, skills_approve, skills_config, skills_config_path};
use super::skills_ui::{cwd, skills_install, warns};
use super::stubs::{print, print_sessions, sessions_path, CURRENT_SESSION};
use super::workspace::enter_workspace;
use crate::engine::common::now;
use crate::engine::r1::pyos::{os_path_dirname, os_path_join};
use crate::engine::r1::{gv, load_json, save_json, truthy, HISTORY_DIR};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;

/// --skills [<project folder>] [off|on <global skill name>|personal|harness]: the owner's per-project switches (docs/plan-library.md decision 8), kept in the project's harness memory (skills.json), then the skills the project sees with their layer, check notes and the hidden ones.
pub fn skills_cli() -> i32 {
    let mut args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).filter(|a| a != "--skills").collect();
    let folder = if args.first().map_or(false, |a| Path::new(a).is_dir()) { args.remove(0) } else { cwd() };
    let err = enter_workspace(Some(&folder));
    if !err.is_empty() {
        print(&format!("  {}", err));
        return 1;
    }
    let a0 = args.first().map(|a| a.to_lowercase()).unwrap_or_default();
    if args.len() == 2 && (a0 == "off" || a0 == "on") {
        let (off, what) = (a0 == "off", args[1].to_lowercase());
        let key = if what == "personal" || what == "harness" { "layers_off" } else { "off" };
        let mut cfg = skills_config();
        let mut got: BTreeSet<String> = cfg[key].as_array().unwrap().iter().map(py_str).collect();
        if off {
            got.insert(what.clone());
        } else {
            got.remove(&what);
        }
        cfg[key] = json!(got);
        let p = skills_config_path();
        let d = os_path_dirname(&p);
        let _ = crate::storage::make_dirs(if d.is_empty() { "." } else { &d });
        save_json(&p, &cfg);
        print(&format!("  [SKILLS] {} {} for this project", if key == "layers_off" { format!("the {} layer", what) } else { what.clone() }, if off { "switched off" } else { "switched on" }));
    } else if args.len() == 2 && (a0 == "approve" || a0 == "revoke") {
        return skills_approve(&a0, &args[1]);
    } else if a0 == "install" {
        let (mut rest, mut to) = (args[1..].to_vec(), "harness".to_string());
        if let Some(i) = rest.iter().position(|a| a == "--to") {
            to = rest.get(i + 1).map_or(String::new(), |t| t.to_lowercase());
            let end = (i + 2).min(rest.len());
            rest.drain(i..end);
        }
        if !["harness", "personal", "project"].contains(&to.as_str()) || rest.is_empty() || rest.len() > 2 {
            print("  usage: --skills [<project folder>] install <GitHub link, git URL or folder>[#<ref>] [<path of the skill or folder of skills>] [--to harness|personal|project]");
            return 1;
        }
        return skills_install(&rest[0], rest.get(1).map_or("", |s| s.as_str()), &to);
    } else if !args.is_empty() {
        print("  usage: --skills [<project folder>] [off|on <global skill name>|personal|harness] [approve|revoke <name>|project|all]");
        return 1;
    }
    let (skills, notes) = skills_all();
    let cfg = skills_config();
    let lo: Vec<String> = cfg["layers_off"].as_array().unwrap().iter().map(py_str).collect();
    print(&format!("=== SKILLS for {} (layers switched off: {}) ===", cwd(), if lo.is_empty() { "none".into() } else { lo.join(", ") }));
    for s in &skills {
        print(&format!("  {:<22} {:<8} {:<16} {}", py_str(&s["name"]), py_str(&s["layer"]), py_str(&skill_state(s).0), py_str(&s["dir"])));
        let lock = load_json(&os_path_join(&[&os_path_dirname(&py_str(&s["dir"])), "skills.lock.json"]), json!({}));
        if let Some(g) = lock.get(py_str(&s["name"])).filter(|g| truthy(g)) {
            let commit: String = g.get("commit").filter(|c| truthy(c)).map_or("-".into(), py_str).chars().take(10).collect();
            let f = |k: &str| g.get(k).map_or("None".into(), py_str);
            print(&format!("      installed from {} at {}, by {}, license {}", f("source"), commit, f("author"), f("license")));
        }
        for w in warns(s) {
            print(&format!("      [SKILL CHECK] {}", w));
        }
    }
    if skills.is_empty() {
        print("  none");
    }
    for n in notes.as_array().unwrap() {
        print(&format!("  [SKILL HIDDEN] {}", py_str(n)));
    }
    0
}

/// @SESSIONS: every session of this project with its aim, write scope, last script and chat address (the footer shows only a count of the others).
pub fn sessions_listing() {
    print("\n=== SESSIONS ===");
    if !truthy(&load_json(&sessions_path(), json!({}))) {
        print("  no sessions yet in this project");
        return;
    }
    let me = CURRENT_SESSION.lock().unwrap().clone();
    print_sessions(me.as_deref(), true);
}

/// @HISTORY <session> [| files] [| n]: read-only list of a session's recent journaled scripts.
pub fn history_listing(arg: &str) {
    let parts: Vec<&str> = arg.split('|').map(str::trim).filter(|p| !p.is_empty()).collect();
    let session = parts.first().map(|s| s.to_string()).unwrap_or_else(|| CURRENT_SESSION.lock().unwrap().clone().unwrap_or_default());
    let (mut show_files, mut limit) = (false, 10usize);
    for p in parts.iter().skip(1) {
        if p.to_lowercase() == "files" {
            show_files = true;
        } else if p.chars().all(|c| c.is_ascii_digit()) && p.parse::<usize>().map_or(false, |n| n > 0) {
            limit = p.parse().unwrap();
        }
    }
    if session.is_empty() {
        print("\n=== HISTORY ===\n  expected '@HISTORY <session> [| files] [| n]'");
        return;
    }
    print(&format!("\n=== HISTORY: {} ===", session));
    let dir = gv(&HISTORY_DIR);
    // Comment (workaround): glob's '*.json' skips names starting with a dot, so the listing does too
    let mut paths: Vec<String> = std::fs::read_dir(if dir.is_empty() { "." } else { &dir }).map_or(Vec::new(), |rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".json") && !n.starts_with('.')).map(|n| os_path_join(&[&dir, &n])).collect());
    paths.sort();
    let every: Vec<Value> = paths.iter().map(|hp| load_json(hp, Value::Null)).filter(truthy).collect();
    let num = |r: &Value| r.get("num").and_then(Value::as_f64).unwrap_or(0.0);
    let mut shown = 0;
    for hp in paths.iter().rev() {
        let rec = load_json(hp, Value::Null);
        if !truthy(&rec) || rec.get("session").filter(|s| truthy(s)).map_or(String::new(), py_str) != session {
            continue;
        }
        let files = rec.get("files").and_then(Value::as_object).cloned().unwrap_or_default();
        let undone = |f: &Value| f.get("undone").map_or(false, truthy);
        let st = if !files.is_empty() && files.values().all(undone) { "undone" } else if !files.is_empty() && files.values().any(undone) { "partially undone" } else { "applied" };
        let secs = std::fs::metadata(hp).ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| (now() - d.as_secs_f64()).max(0.0) as i64);
        let age = if secs < 3600 { format!("{}m ago", secs / 60) } else if secs < 86400 { format!("{}h ago", secs / 3600) } else { format!("{}d ago", secs / 86400) };
        let pick = |k: &str| rec.get(k).filter(|v| truthy(v)).map(py_str);
        print(&format!("  {} | {} | {} | {}", pick("id").unwrap_or_else(|| "?".into()), pick("title").or_else(|| pick("aim")).unwrap_or_default(), age, st));
        let runs = rec.get("runs").and_then(Value::as_array).cloned().unwrap_or_default();
        let later: Vec<&Value> = every.iter().filter(|r| num(r) > num(&rec) && r.get("files").map_or(false, truthy)).collect();
        // Comment (decision): a check proves only the code it ran on; once a later script changed files it stays in the history but is marked outdated, so an old pass is not read as proof of the current code
        let stale = if !runs.is_empty() && !later.is_empty() {
            let ids: Vec<String> = later.iter().take(3).map(|r| r.get("id").filter(|v| truthy(v)).map_or("?".into(), py_str)).collect();
            format!(" | OUTDATED: files changed since by {}{}", ids.join(", "), if later.len() > 3 { format!(" and {} more", later.len() - 3) } else { String::new() })
        } else {
            String::new()
        };
        let checks = if runs.is_empty() {
            "none run in this script".to_string()
        } else {
            runs[runs.len().saturating_sub(3)..].iter().map(|r| format!("{} -> exit {}", r.get("cmd").map_or("None".into(), py_str), r.get("exit").map_or("None".into(), py_str))).collect::<Vec<_>>().join("; ")
        };
        print(&format!("    checks: {}{}", checks, stale));
        if show_files && !files.is_empty() {
            print(&format!("    files: {}", files.keys().cloned().collect::<Vec<_>>().join(", ")));
        }
        shown += 1;
        if shown >= limit {
            break;
        }
    }
    if shown == 0 {
        print(&format!("  no journaled scripts for session '{}' (pure reads are not journaled)", session));
    }
}

#[cfg(test)]
mod tests {
    use crate::engine::r1::pyos::os_path_join;
    use crate::engine::r4::skills_ui::{license_line, skill_source_parse};
    use serde_json::{json, Value};
    use std::process::Command;

    #[test]
    fn source_parse_and_license_match_python() {
        let base = std::env::temp_dir().join("r4_skills_ui");
        let _ = std::fs::remove_dir_all(&base);
        crate::storage::make_dirs(base.join("a")).unwrap();
        crate::storage::make_dirs(base.join("b")).unwrap();
        std::fs::write(base.join("a/LICENSE.md"), "\n\n# MIT License\nPermission\n").unwrap();
        std::fs::write(base.join("b/COPYING"), "   \n").unwrap();
        let srcs = json!(["https://github.com/o/r", "https://github.com/o/r.git", "https://github.com/o/r/tree/main/skills/x/", "https://github.com/o/r/tree/v1#abc", " https://github.com/o/r#dev ", "git@host:o/r.git#t1", "./local/folder", "https://gitlab.com/o/r"]);
        let b = base.to_string_lossy().to_string();
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let py = format!("import sys, json, os; sys.path.insert(0, {:?} + '/archive'); import harness as h\nS = json.loads({:?}); b = {:?}\nprint(json.dumps([[list(h.skill_source_parse(s)) for s in S], [h.license_line(os.path.join(b, x)) for x in ('a', 'b', 'c')]]))", root, srcs.to_string(), b);
        let Ok(out) = Command::new("python3").arg("-c").arg(&py).output() else { return };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let got: Vec<Value> = srcs.as_array().unwrap().iter().map(|s| { let (a, r, p) = skill_source_parse(s.as_str().unwrap()); json!([a, r, p]) }).collect();
        assert_eq!(json!(got), want[0], "skill_source_parse");
        let lic: Vec<String> = ["a", "b", "c"].iter().map(|x| license_line(&os_path_join(&[&b, x]))).collect();
        assert_eq!(json!(lic), want[1], "license_line");
    }
}
