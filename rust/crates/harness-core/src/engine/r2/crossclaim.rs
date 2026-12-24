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
    for c in others {
        for f in &c.dirty {
            if paths.iter().any(|p| scope_item(p).1.is_empty() && scope_path_covers(f, p)) && !granted(Some(me), f) {
                let who = changer(&c.reg, f);
                if who != me {
                    out.push(Cross::Changed(f.clone(), who, c.folder.clone()));
                }
            }
        }
    }
    // Comment (decision): PM-459: two workers both held CHANGELOG.md, each claim checked only against its own worktree's registry; a session seen in several checkouts (a leader keeps a copy of each worker's record) counts by the record active last, which is its own
    let mut latest: std::collections::BTreeMap<String, (f64, Value, String)> = std::collections::BTreeMap::new();
    for c in others {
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
            if !granted(Some(me), &literal_base(&scope_item(&x).0)) && !out.iter().any(|o| matches!(o, Cross::Changed(f, _, _) if *f == x)) {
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
    crate::engine::r3::messages::sibling_checkouts()
        .into_iter()
        .map(|(folder, state)| {
            let reg = load_json(Path::new(&format!("{state}/sessions.json")), json!({}));
            let (rc, out, _) = crate::engine::r1::git::run_git(&["-C", &folder, "status", "--porcelain", "-z", "--untracked-files=no"]);
            let dirty = if rc == 0 { super::gitrestore::parse_status(&out).into_iter().map(|(_, p)| p).collect() } else { vec![] };
            Checkout { folder, reg, dirty }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_another_checkout_changed_is_refused_with_what_to_send() {
        let lead = Checkout { folder: "/p/main".into(), reg: json!({"lead": {"scope": {"paths": ["workflow_commands.txt"]}, "last_active": 5.0}, "w1": {"last_active": 9.0}}), dirty: vec!["workflow_commands.txt".into(), "CHANGELOG.md".into()] };
        let found = cross_clashes(&["workflow_commands.txt".into(), "src/a.rs".into()], "w2", &[lead]);
        assert_eq!(found, vec![Cross::Changed("workflow_commands.txt".into(), "lead".into(), "/p/main".into())]);
        let lines = cross_lines(&found).join("\n");
        assert!(lines.contains("/workflow_commands.txt has uncommitted changes by lead in /p/main") && lines.contains("@MESSAGE lead | <the change in /workflow_commands.txt> | wait none"), "{lines}");
        let other = Checkout { folder: "/p/main".into(), reg: json!({"lead": {"last_active": 5.0}, "w1": {"last_active": 9.0}}), dirty: vec!["CHANGELOG.md".into()] };
        let found = cross_clashes(&["CHANGELOG.md".into()], "w2", &[other]);
        assert_eq!(found, vec![Cross::Changed("CHANGELOG.md".into(), "w1".into(), "/p/main".into())], "no scope covers it: the session active last");
        assert!(cross_lines(&found).join("\n").contains("'Release-Note: <the line>'"));
        let clean = Checkout { folder: "/p/main".into(), reg: json!({}), dirty: vec![] };
        assert!(cross_clashes(&["CHANGELOG.md".into()], "w2", &[clean]).is_empty(), "nothing changed elsewhere: the claim goes through");
    }

    #[test]
    fn a_file_another_checkouts_session_holds_is_refused() {
        let now = crate::engine::common::now();
        let w1_own = Checkout { folder: "/p/w1".into(), reg: json!({"w1": {"scope": {"paths": ["CHANGELOG.md"]}, "last_active": now}}), dirty: vec![] };
        let lead = Checkout { folder: "/p/main".into(), reg: json!({"w1": {"scope": {"paths": ["old.rs"]}, "last_active": now - 600.0}, "w2": {"scope": {"paths": ["x.rs"]}, "last_active": now}}), dirty: vec![] };
        let found = cross_clashes(&["CHANGELOG.md".into(), "y.rs".into()], "w2", &[lead, w1_own]);
        assert_eq!(found, vec![Cross::Claimed("CHANGELOG.md".into(), "w1".into(), "CHANGELOG.md".into(), "/p/w1".into())], "the second worker is refused; w1's own record (active last) counts, not the leader's old copy, and w2's own copy is no clash");
        let lines = cross_lines(&found).join("\n");
        assert!(lines.contains("CHANGELOG.md overlaps w1's CHANGELOG.md in /p/w1") && lines.contains("'Release-Note: <the line>'"), "{lines}");
        let stale = Checkout { folder: "/p/main".into(), reg: json!({"w1": {"scope": {"paths": ["old.rs"]}, "last_active": now}}), dirty: vec![] };
        assert!(cross_clashes(&["new.rs".into()], "w2", &[stale]).is_empty(), "no overlap: the claim goes through");
    }
}
