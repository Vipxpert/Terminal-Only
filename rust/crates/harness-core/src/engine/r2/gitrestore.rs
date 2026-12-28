// /llm_harness/rust/crates/harness-core/src/engine/r2/gitrestore.rs
// @GIT_RESTORE <path>, ...: tracked files back to HEAD with one y of the user, the old contents journaled under the script's number so @UNDO brings them back.

use super::githolder::{guard_here, Shared};
use super::pyutil::*;
use crate::engine::common::*;
use crate::engine::r1::io::{pack, read_bytes, sha_of};
use serde_json::{json, Map, Value};

/// What a restore of the named paths would do.
#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    /// Tracked files to bring back to HEAD.
    pub restore: Vec<String>,
    /// Untracked files under the paths: named, never deleted.
    pub untracked: Vec<String>,
    /// Files in the harness's memory folder: skipped.
    pub memory: Vec<String>,
    /// (path, why) for files this session may not restore.
    pub refused: Vec<(String, String)>,
    /// How many of `restore` belong to no session.
    pub unowned: usize,
}

/// `git status --porcelain -z` output -> (XY code, path); a rename keeps its new path.
pub fn parse_status(out: &str) -> Vec<(String, String)> {
    let mut v = vec![];
    let mut it = out.split('\0').filter(|s| !s.is_empty());
    while let Some(rec) = it.next() {
        if rec.len() < 4 {
            continue;
        }
        let (code, path) = (rec[..2].to_string(), rec[3..].to_string());
        if code.starts_with('R') || code.starts_with('C') {
            it.next();
        }
        v.push((code, path));
    }
    v
}

/// Sort the changed files: `holder` names another session that holds a file, `changed_by` another session that changed it, `own` this session's harness changes.
pub fn classify(entries: &[(String, String)], holder: &dyn Fn(&str) -> Option<String>, changed_by: &dyn Fn(&str) -> Vec<String>, own: &[String]) -> Plan {
    let mut plan = Plan::default();
    for (code, p) in entries {
        if crate::storage::in_memory_dir(p) {
            plan.memory.push(p.clone());
        } else if code == "??" {
            plan.untracked.push(p.clone());
        } else if let Some(h) = holder(p) {
            plan.refused.push((p.clone(), format!("session {h} holds it")));
        } else if let Some(s) = changed_by(p).into_iter().next() {
            plan.refused.push((p.clone(), format!("session {s} changed it and has not committed")));
        } else if own.contains(p) {
            plan.refused.push((p.clone(), "this session changed it through the harness: take that back with @UNDO <script> | /<path>".into()));
        } else {
            plan.restore.push(p.clone());
            plan.unowned += 1;
        }
    }
    plan
}

/// The plan for this checkout and session, from git status and the session registry.
pub fn plan_here(paths: &[String], me: &str) -> Plan {
    let mut args = vec!["status", "--porcelain", "-z", "--untracked-files=all", "--"];
    let clean: Vec<String> = paths.iter().map(|p| p.trim().trim_start_matches('/').to_string()).filter(|p| !p.is_empty()).collect();
    args.extend(clean.iter().map(String::as_str));
    let (rc, out, _) = crate::engine::r1::git::run_git(&args);
    if rc != 0 {
        return Plan::default();
    }
    let holder = |p: &str| super::scopes::scope_owner(p, Some(me), None).0.filter(|h| !h.is_empty() && h != me);
    let changed_by = |p: &str| super::events::foreign_uncommitted(p);
    let own = super::events::own_uncommitted(me);
    classify(&parse_status(&out), &holder, &changed_by, &own)
}

/// The directive: refused beside edits, then the plan, the holder's guard for files of no session, one y, the restore and its journal. -> false stops the script's later git steps.
pub fn repo_op_restore(op: &Value) -> bool {
    let say = |s: String| print(&s);
    if truthy(vget(op, "after_edit")) {
        say("  [RESTORE REFUSED] @GIT_RESTORE runs in a script of its own, never beside file edits, so @UNDO of one script undoes one kind of change. Nothing changed.".into());
        return false;
    }
    let me = super::CURRENT_SESSION.lock().unwrap().clone().unwrap_or_default();
    let paths: Vec<String> = vget(op, "paths").as_array().map(|a| a.iter().map(vtext).collect()).unwrap_or_default();
    if paths.is_empty() {
        say("  [RESTORE REFUSED] name the files or folders: @GIT_RESTORE /<path>, /<path>. Nothing changed.".into());
        return false;
    }
    let plan = plan_here(&paths, &me);
    for p in &plan.untracked {
        say(format!("  [NOT RESTORED] /{p} is not tracked by git, so restoring cannot bring anything back; it was left as it is (@DELETE_FILE removes it, recoverable with @UNDO)"));
    }
    for p in &plan.memory {
        say(format!("  [SKIPPED] /{p} is the harness's memory folder, which the harness keeps itself"));
    }
    for (p, why) in &plan.refused {
        say(format!("  [RESTORE REFUSED] /{p}: {why}"));
    }
    if plan.restore.is_empty() {
        say("  [RESTORE] nothing to restore: no tracked file under those paths differs from HEAD that this session may restore. Nothing changed.".into());
        return plan.refused.is_empty();
    }
    let why = guard_here(&Shared::RestoreUnowned(plan.unowned));
    if !why.is_empty() {
        say(format!("  [RESTORE REFUSED] {why}. Nothing changed."));
        return false;
    }
    let shown: Vec<String> = plan.restore.iter().map(|p| format!("/{p}")).collect();
    if crate::engine::r1::stubs::agent_mode() {
        say(format!("  [RESTORE REFUSED] restoring {} loses their changes, so the user confirms it: send this script again with a line '@DESK' of its own, and the user answers in the desk tab. Nothing changed.", shown.join(", ")));
        return false;
    }
    let ans = crate::engine::r1::journal::ask_console(&format!("  What this is: {} file(s) go back to how they are in the last commit, and their changes are kept in this script's journal (@UNDO brings them back): {}\nRestore them? (y/n) ", shown.len(), shown.join(", ")), true).unwrap_or_default().to_lowercase();
    if !ans.starts_with('y') {
        say("  [RESTORE CANCELLED] nothing was changed".into());
        return false;
    }
    restore_now(&plan.restore)
}

/// Bring the files back to HEAD and journal their old contents under the running script; -> false when git refused.
pub fn restore_now(files: &[String]) -> bool {
    let mut files_log = Map::new();
    let mut pre: Vec<(String, Option<Vec<u8>>)> = vec![];
    for f in files {
        pre.push((f.clone(), read_bytes(f).ok()));
    }
    let mut args = vec!["restore", "--source=HEAD", "--staged", "--worktree", "--"];
    args.extend(files.iter().map(String::as_str));
    let (rc, out, err) = crate::engine::r1::git::run_git(&args);
    if rc != 0 {
        print(&format!("  [RESTORE FAILED] git restore: {}. Nothing changed.", if err.trim().is_empty() { out.trim() } else { err.trim() }));
        return false;
    }
    for (f, raw) in pre {
        files_log.insert(f.clone(), json!({"pre": pack(raw.as_deref()), "mode": null, "post_sha": sha_of(&f), "undone": false}));
    }
    let id = crate::engine::r1::refs::CURRENT_SCRIPT.lock().unwrap().clone().unwrap_or_default();
    let num: i64 = id.rsplit('-').next().and_then(|n| n.parse().ok()).unwrap_or(0);
    let me = super::CURRENT_SESSION.lock().unwrap().clone();
    let p = json!({"id": id, "num": num, "title": "@GIT_RESTORE", "session": me, "session_aim": null});
    crate::engine::r1::journal::save_history(p.as_object().unwrap(), "@GIT_RESTORE", vec![], files_log);
    print(&format!("  [RESTORED] {} file(s) back to HEAD: {} (@UNDO {} brings their changes back)", files.len(), files.iter().map(|f| format!("/{f}")).collect::<Vec<_>>().join(", "), num));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_and_plan() {
        let e = parse_status(" M a.txt\0?? new.txt\0R  b.txt\0old.txt\0 D .terminal-only/notes.md\0 M held.rs\0 M other.rs\0 M mine.rs\0");
        assert_eq!(e[2], ("R ".to_string(), "b.txt".to_string()));
        let holder = |p: &str| if p == "held.rs" { Some("x".to_string()) } else { None };
        let changed = |p: &str| if p == "other.rs" { vec!["y".to_string()] } else { vec![] };
        let plan = classify(&e, &holder, &changed, &["mine.rs".to_string()]);
        assert_eq!(plan.restore, vec!["a.txt".to_string(), "b.txt".to_string()]);
        assert_eq!(plan.untracked, vec!["new.txt".to_string()]);
        assert_eq!(plan.refused.len(), 3);
        assert!(plan.refused[2].1.contains("@UNDO"));
        assert_eq!(plan.unowned, 2);
        assert_eq!(plan.memory.len(), usize::from(crate::storage::in_memory_dir(".terminal-only/notes.md")));
    }

    #[test]
    fn restore_and_undo_there_and_back_live() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let back = std::env::current_dir().unwrap();
        let dir = std::env::temp_dir().join(format!("gitrestore_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str], input: Option<&str>| {
            use std::io::Write;
            let mut c = std::process::Command::new("git");
            c.args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(args).current_dir(&dir).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped());
            let mut ch = c.spawn().unwrap();
            if let Some(i) = input {
                ch.stdin.take().unwrap().write_all(i.as_bytes()).unwrap();
            }
            drop(ch.stdin.take());
            assert!(ch.wait_with_output().unwrap().status.success(), "git {args:?}");
        };
        git(&["init", "-q", "-b", "main"], None);
        // Comment (decision): the leader's word: the fixture holds a tracked user file made by git fast-import, so the test needs no index, hooks or commit identity
        git(&["fast-import", "--quiet"], Some("blob\nmark :1\ndata 9\noriginal\n\ncommit refs/heads/main\nmark :2\ncommitter t <t@t> 0 +0000\ndata 5\ninit\nM 100644 :1 doc.txt\n\n"));
        git(&["reset", "-q", "--hard"], None);
        std::env::set_current_dir(&dir).unwrap();
        let hist = dir.join(".git").join("llm_harness").join("history");
        std::fs::create_dir_all(&hist).unwrap();
        crate::engine::r1::gset(&crate::engine::r1::consts::HISTORY_DIR, &hist.to_string_lossy());
        std::fs::write("doc.txt", "edited by hand\n").unwrap();
        *crate::engine::r1::refs::CURRENT_SCRIPT.lock().unwrap() = Some("G-41".into());
        let ok = restore_now(&["doc.txt".to_string()]);
        let restored = std::fs::read_to_string("doc.txt").unwrap();
        crate::engine::r1::journal::run_undo("41", &json!({}));
        let undone = std::fs::read_to_string("doc.txt").unwrap();
        std::env::remove_var("LLM_HARNESS_AGENT");
        std::fs::write("scratch.txt", "untracked\n").unwrap();
        *crate::engine::r1::journal::TEST_ASK_CONSOLE.lock().unwrap() = Some(Box::new(|_| Some("y".into())));
        *crate::engine::r1::refs::CURRENT_SCRIPT.lock().unwrap() = Some("G-42".into());
        let edited = repo_op_restore(&json!({"kind": "restore", "paths": ["/doc.txt", "scratch.txt"], "after_edit": false}));
        let beside = repo_op_restore(&json!({"kind": "restore", "paths": ["/doc.txt"], "after_edit": true}));
        *crate::engine::r1::journal::TEST_ASK_CONSOLE.lock().unwrap() = None;
        let via_directive = std::fs::read_to_string("doc.txt").unwrap();
        let scratch_kept = std::path::Path::new("scratch.txt").exists();
        crate::engine::r1::journal::run_undo("42", &json!({}));
        let undone2 = std::fs::read_to_string("doc.txt").unwrap();
        std::env::set_current_dir(&back).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(ok);
        assert_eq!(restored, "original\n");
        assert_eq!(undone, "edited by hand\n");
        assert!(edited && !beside);
        assert_eq!(via_directive, "original\n");
        assert!(scratch_kept, "an untracked file is named, never deleted");
        assert_eq!(undone2, "edited by hand\n");
    }
}
