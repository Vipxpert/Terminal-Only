// /llm_harness/rust/crates/harness-core/src/engine/r2/crossclaim.rs
// A claim checked against the project's other checkouts (a swarm leader's folder, its workers' worktrees): each keeps its own session registry, so @SCOPE in one never saw the claims or uncommitted changes of another.

use super::pyutil::*;
use super::scopes::*;
use crate::engine::common::*;
use serde_json::{json, Value};
use std::path::Path;

/// Another checkout as a claim sees it: its folder, its session registry, the files with uncommitted changes in it.
pub struct Checkout {
    pub folder: String,
    pub reg: Value,
    pub dirty: Vec<String>,
    /// Why it could not be read (its folder is gone, git did not answer); such a checkout never blocks a claim and is named instead.
    pub problem: Option<String>,
}

/// The entries of `paths` that `rec` (this session's record) does not hold already, in its scope or as handed to it: only these are checked against other checkouts.
// Comment (decision): PM-469: a worker sends its whole list again plus one file, and was refused for files it already held while another worker held the same file or a symbol of it by @DELEGATE (rust-direct holds msgsend.rs, page-ui-dev its send_messages)
pub fn new_entries(rec: &Value, paths: &[String]) -> Vec<String> {
    let mut old = strs(vget(vget(rec, "scope"), "paths"));
    for i in vget(rec, "inherited").as_array().into_iter().flatten() {
        old.extend(strs(vget(i, "paths")));
    }
    paths.iter().filter(|x| !old.iter().any(|o| o == *x || scope_path_covers(&literal_base(&scope_item(x).0), o))).cloned().collect()
}

/// Whether the session record `rec` left `file` to another session (@RETURN with handover, a hand-over at its end).
fn handed(rec: &Value, file: &str) -> bool {
    strs(vget(rec, "handed_over")).iter().any(|h| h == file || scope_path_covers(file, h))
}

/// A line for each checkout that could not be read, so a claim it did not block is not taken for a checked one.
pub fn unread_lines(others: &[Checkout]) -> Vec<String> {
    others.iter().filter_map(|c| c.problem.as_ref().map(|p| format!("  [SCOPE NOTE] the checkout {} was not checked: {p}; this claim was not held back by it", c.folder))).collect()
}

/// What another checkout holds that a claim overlaps.
#[derive(Debug, PartialEq)]
pub enum Cross {
    /// A file of the claim with uncommitted changes there: (file, session that changed it, folder).
    Changed(String, String, String),
    /// A scope entry of the claim overlapping one a session holds there: (this claim's entry, the session, its entry, folder).
    Claimed(String, String, String, String),
}

/// The session in `reg` that changed `file`: the one whose scope covers it, else the one active last.
fn changer(reg: &Value, file: &str) -> String {
    let Some(o) = reg.as_object() else { return String::new() };
    if let Some((n, _)) = o.iter().find(|(_, r)| strs(vget(vget(r, "scope"), "paths")).iter().any(|e| scope_path_covers(file, e))) {
        return n.clone();
    }
    o.iter().max_by(|a, b| py_float(vget(a.1, "last_active")).partial_cmp(&py_float(vget(b.1, "last_active"))).unwrap_or(std::cmp::Ordering::Equal)).map(|(n, _)| n.clone()).unwrap_or_default()
}

/// What the claim `paths` of session `me` overlaps in the other checkouts.
pub fn cross_clashes(paths: &[String], me: &str, others: &[Checkout]) -> Vec<Cross> {
    let mut out = vec![];
    // Comment (decision): PM-469: a checkout that is gone or does not answer never blocks a claim, and a file a session handed back (a leader claiming back what was returned to it) is free
    let others: Vec<&Checkout> = others.iter().filter(|c| c.problem.is_none()).collect();
    for c in &others {
        for f in &c.dirty {
            let given = c.reg.as_object().is_some_and(|o| o.values().any(|r| handed(r, f)));
            if !given && paths.iter().any(|p| scope_item(p).1.is_empty() && scope_path_covers(f, p)) && !granted(Some(me), f) {
                let who = changer(&c.reg, f);
                if who != me {
                    out.push(Cross::Changed(f.clone(), who, c.folder.clone()));
                }
            }
        }
    }
    // Comment (decision): PM-459: two workers both held CHANGELOG.md, each claim checked only against its own worktree's registry; a session seen in several checkouts (a leader keeps a copy of each worker's record) counts by the record active last, which is its own
    let mut latest: std::collections::BTreeMap<String, (f64, Value, String)> = std::collections::BTreeMap::new();
    for c in &others {
        for (name, rec) in c.reg.as_object().into_iter().flatten() {
            let t = py_float(vget(rec, "last_active"));
            if name != me && latest.get(name).map_or(true, |(t0, _, _)| t > *t0) {
                latest.insert(name.clone(), (t, rec.clone(), c.folder.clone()));
            }
        }
    }
    for (name, (_, rec, folder)) in latest {
        if !truthy(vget(&rec, "scope")) || scope_lapsed(&name, &rec).is_some() {
            continue;
        }
        for (x, y) in scope_overlap(paths, &strs(vget(vget(&rec, "scope"), "paths"))) {
            if !granted(Some(me), &literal_base(&scope_item(&x).0)) && !handed(&rec, &literal_base(&scope_item(&x).0)) && !out.iter().any(|o| matches!(o, Cross::Changed(f, _, _) if *f == x)) {
                out.push(Cross::Claimed(x, name.clone(), y, folder.clone()));
            }
        }
    }
    out
}

/// The refusal's lines, each with what to send instead.
pub fn cross_lines(found: &[Cross]) -> Vec<String> {
    let mut lines = vec!["  [SCOPE REFUSED] this scope takes in work another checkout of this project holds; scopes are unchanged:".to_string()];
    for c in found {
        match c {
            Cross::Changed(f, who, folder) => {
                let who = if who.is_empty() { "a session".to_string() } else { who.clone() };
                let instead = if f.eq_ignore_ascii_case("CHANGELOG.md") {
                    "put the line in your @GIT_COMMIT block as 'Release-Note: <the line>'".to_string()
                } else {
                    format!("send what you need in it with '@MESSAGE {who} | <the change in /{f}> | wait none'")
                };
                lines.push(format!("    /{f} has uncommitted changes by {who} in {folder}: leave it out of this @SCOPE and {instead}"));
            }
            Cross::Claimed(x, who, y, folder) => {
                let instead = if literal_base(&scope_item(x).0).eq_ignore_ascii_case("CHANGELOG.md") {
                    "put the line in your @GIT_COMMIT block as 'Release-Note: <the line>'".to_string()
                } else {
                    format!("ask for it with '@MESSAGE {who} | <why you need {x}> | wait none'")
                };
                lines.push(format!("    {x} overlaps {who}'s {y} in {folder}: leave it out of this @SCOPE and {instead}"));
            }
        }
    }
    lines
}

/// The other checkouts as they are now.
pub fn checkouts_now() -> Vec<Checkout> {
    let mut out: Vec<Checkout> = crate::engine::r3::messages::sibling_checkouts()
        .into_iter()
        .map(|(folder, state)| {
            let reg = load_json(Path::new(&format!("{state}/sessions.json")), json!({}));
            // Comment (constraint): a worktree on a disk that hangs must not hold the claim, so git gets a time limit
            let (rc, out, err) = crate::engine::r1::footer_more::run_git_network(&["-C", &folder, "status", "--porcelain", "-z", "--untracked-files=no"], 10, true);
            if rc != 0 {
                return Checkout { folder, reg, dirty: vec![], problem: Some(format!("git did not answer there ({})", err.lines().last().unwrap_or("no message"))) };
            }
            Checkout { folder, reg, dirty: super::gitrestore::parse_status(&out).into_iter().map(|(_, p)| p).collect(), problem: None }
        })
        .collect();
    let (rc, list, _) = crate::engine::r1::git::run_git(&["worktree", "list", "--porcelain"]);
    if rc == 0 {
        out.extend(gone_worktrees(&list).into_iter().map(|folder| Checkout { folder, reg: json!({}), dirty: vec![], problem: Some("its folder is gone ('git worktree prune' forgets it)".to_string()) }));
    }
    out
}

/// The worktrees `git worktree list --porcelain` marks prunable: their folder is gone.
pub fn gone_worktrees(list: &str) -> Vec<String> {
    list.split("\n\n").filter(|b| b.lines().any(|l| l.starts_with("prunable"))).filter_map(|b| b.lines().find_map(|l| l.strip_prefix("worktree ")).map(String::from)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_another_checkout_changed_is_refused_with_what_to_send() {
        let lead = Checkout { folder: "/p/main".into(), reg: json!({"lead": {"scope": {"paths": ["workflow_commands.txt"]}, "last_active": 5.0}, "w1": {"last_active": 9.0}}), dirty: vec!["workflow_commands.txt".into(), "CHANGELOG.md".into()], problem: None };
        let found = cross_clashes(&["workflow_commands.txt".into(), "src/a.rs".into()], "w2", &[lead]);
        assert_eq!(found, vec![Cross::Changed("workflow_commands.txt".into(), "lead".into(), "/p/main".into())]);
        let lines = cross_lines(&found).join("\n");
        assert!(lines.contains("/workflow_commands.txt has uncommitted changes by lead in /p/main") && lines.contains("@MESSAGE lead | <the change in /workflow_commands.txt> | wait none"), "{lines}");
        let other = Checkout { folder: "/p/main".into(), reg: json!({"lead": {"last_active": 5.0}, "w1": {"last_active": 9.0}}), dirty: vec!["CHANGELOG.md".into()], problem: None };
        let found = cross_clashes(&["CHANGELOG.md".into()], "w2", &[other]);
        assert_eq!(found, vec![Cross::Changed("CHANGELOG.md".into(), "w1".into(), "/p/main".into())], "no scope covers it: the session active last");
        assert!(cross_lines(&found).join("\n").contains("'Release-Note: <the line>'"));
        let clean = Checkout { folder: "/p/main".into(), reg: json!({}), dirty: vec![], problem: None };
        assert!(cross_clashes(&["CHANGELOG.md".into()], "w2", &[clean]).is_empty(), "nothing changed elsewhere: the claim goes through");
    }

    #[test]
    fn a_file_another_checkouts_session_holds_is_refused() {
        let now = crate::engine::common::now();
        let w1_own = Checkout { folder: "/p/w1".into(), reg: json!({"w1": {"scope": {"paths": ["CHANGELOG.md"]}, "last_active": now}}), dirty: vec![], problem: None };
        let lead = Checkout { folder: "/p/main".into(), reg: json!({"w1": {"scope": {"paths": ["old.rs"]}, "last_active": now - 600.0}, "w2": {"scope": {"paths": ["x.rs"]}, "last_active": now}}), dirty: vec![], problem: None };
        let found = cross_clashes(&["CHANGELOG.md".into(), "y.rs".into()], "w2", &[lead, w1_own]);
        assert_eq!(found, vec![Cross::Claimed("CHANGELOG.md".into(), "w1".into(), "CHANGELOG.md".into(), "/p/w1".into())], "the second worker is refused; w1's own record (active last) counts, not the leader's old copy, and w2's own copy is no clash");
        let lines = cross_lines(&found).join("\n");
        assert!(lines.contains("CHANGELOG.md overlaps w1's CHANGELOG.md in /p/w1") && lines.contains("'Release-Note: <the line>'"), "{lines}");
        let stale = Checkout { folder: "/p/main".into(), reg: json!({"w1": {"scope": {"paths": ["old.rs"]}, "last_active": now}}), dirty: vec![], problem: None };
        assert!(cross_clashes(&["new.rs".into()], "w2", &[stale]).is_empty(), "no overlap: the claim goes through");
    }

    #[test]
    fn only_new_entries_are_checked_and_gone_worktrees_are_named() {
        let rec = json!({"scope": {"paths": ["msgsend.rs", "src/*"]}, "inherited": [{"from": "lead", "paths": ["given.rs"]}]});
        assert_eq!(new_entries(&rec, &["msgsend.rs".into(), "src/a.rs".into(), "given.rs".into(), "new.rs".into()]), vec!["new.rs".to_string()]);
        let list = "worktree /p/main\nHEAD abc\nbranch refs/heads/main\n\nworktree /p/w2\nHEAD def\nbranch refs/heads/w2\nprunable gitdir file points to non-existent location\n\nworktree /p/w1\nHEAD 123\nbranch refs/heads/w1\n";
        assert_eq!(gone_worktrees(list), vec!["/p/w2".to_string()]);
        let gone = Checkout { folder: "/p/w2".into(), reg: json!({"w2": {"scope": {"paths": ["x.rs"]}, "last_active": crate::engine::common::now()}}), dirty: vec!["x.rs".into()], problem: Some("its folder is gone".into()) };
        assert!(cross_clashes(&["x.rs".into()], "lead", std::slice::from_ref(&gone)).is_empty(), "a gone checkout never blocks");
        assert!(unread_lines(&[gone]).join("\n").contains("[SCOPE NOTE] the checkout /p/w2 was not checked: its folder is gone"));
    }

    /// A claim through apply_scope_change in the main checkout of a repository with two real worktrees.
    #[test]
    fn claims_through_scope_change_on_two_real_worktrees() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("lh-crossclaim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (home, ws, w1, w2) = (root.join("home"), root.join("ws"), root.join("w1"), root.join("w2"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&ws).unwrap();
        let git = |d: &Path, a: &[&str]| {
            let o = std::process::Command::new("git").current_dir(d).args(a).output().unwrap();
            assert!(o.status.success(), "git {a:?}: {}", String::from_utf8_lossy(&o.stderr));
        };
        git(&ws, &["init", "-q", "-b", "main"]);
        git(&ws, &["config", "user.email", "t@example.com"]);
        git(&ws, &["config", "user.name", "T"]);
        for f in ["CHANGELOG.md", "msgsend.rs", "rd.rs", "new.rs", "back.rs", "busy.rs", "w2.rs"] {
            std::fs::write(ws.join(f), "x\n").unwrap();
        }
        git(&ws, &["add", "-A"]);
        git(&ws, &["commit", "-q", "-m", "base"]);
        git(&ws, &["worktree", "add", "-q", "-b", "w1", &w1.to_string_lossy()]);
        git(&ws, &["worktree", "add", "-q", "-b", "w2", &w2.to_string_lossy()]);
        std::fs::write(w1.join("back.rs"), "handed back\n").unwrap();
        std::fs::write(w1.join("busy.rs"), "being changed\n").unwrap();
        let now = crate::engine::common::now();
        let state = |w: &str| ws.join(".git").join("worktrees").join(w).join("llm_harness");
        std::fs::create_dir_all(state("w1")).unwrap();
        std::fs::create_dir_all(state("w2")).unwrap();
        save_json(&state("w1").join("sessions.json"), &json!({"w1": {"scope": {"aim": "a", "paths": ["CHANGELOG.md"]}, "last_active": now, "handed_over": ["back.rs"]}}));
        save_json(&state("w2").join("sessions.json"), &json!({"w2": {"scope": {"aim": "b", "paths": ["msgsend.rs#send_messages", "w2.rs"]}, "last_active": now}}));

        let prev_cwd = std::env::current_dir().unwrap();
        let prev_home = std::env::var("LLM_HARNESS_HOME").ok();
        std::env::set_var("LLM_HARNESS_HOME", &home);
        crate::engine::r4::workspace::enter_workspace(Some(&ws.to_string_lossy()));
        std::env::set_current_dir(&ws).unwrap();
        let sp = crate::engine::r2::sessions::sessions_path();
        save_json(Path::new(&sp), &json!({"rd": {"scope": {"aim": "r", "paths": ["msgsend.rs", "rd.rs"]}, "last_active": now}}));
        let held = |name: &str| strs(vget(vget(vget(&load_json(Path::new(&sp), json!({})), name), "scope"), "paths"));
        let mut claim = |name: &str, scope: &str| {
            let mut p = json!({"session": name, "scope": scope});
            super::super::scopechange::apply_scope_change(&mut p).unwrap();
            truthy(vget(&p, "scope_refused"))
        };

        let refused = claim("rd", "rd work | msgsend.rs, rd.rs, new.rs");
        let rd = held("rd");
        let refused_lead = claim("lead", "lead work | CHANGELOG.md");
        let lead_after_changelog = held("lead");
        let refused_busy = claim("lead", "lead work | busy.rs");
        let refused_back = claim("lead", "lead work | back.rs");
        let lead_back = held("lead");
        std::fs::remove_dir_all(&w2).unwrap();
        let named = checkouts_now().iter().any(|c| c.folder.ends_with("w2") && c.problem.is_some());
        let refused_gone = claim("lead", "lead work | back.rs, w2.rs");
        let lead_gone = held("lead");

        let _ = std::env::set_current_dir(&prev_cwd);
        match prev_home {
            Some(h) => std::env::set_var("LLM_HARNESS_HOME", h),
            None => std::env::remove_var("LLM_HARNESS_HOME"),
        }
        let _ = std::fs::remove_dir_all(&root);
        assert!(!refused && rd == ["msgsend.rs", "rd.rs", "new.rs"], "the whole list again plus one file: only new.rs is checked, though w2 holds a symbol of msgsend.rs ({rd:?})");
        assert!(refused_lead && lead_after_changelog.is_empty(), "w1 holds CHANGELOG.md in its worktree");
        assert!(refused_busy, "busy.rs has uncommitted changes in w1");
        assert!(!refused_back && lead_back == ["back.rs"], "w1 handed back.rs back: the leader claims it ({lead_back:?})");
        assert!(named && !refused_gone && lead_gone == ["back.rs", "w2.rs"], "a gone worktree is named and blocks nothing ({lead_gone:?})");
    }
}
