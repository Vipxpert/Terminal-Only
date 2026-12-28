// /llm_harness/rust/crates/harness-core/src/engine/r4/saidfoot.rs
//! The footer's @SAID lines (PM-340): the user's words since this chat's branch last went into its base, printed after a compaction, and the messages of the user's no note or spec has taken up yet.
use std::collections::HashSet;
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let o = Command::new("git").args(args).output().ok()?;
    if !o.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// The time of the last merge commit that brought this chat's branch into its base, read from git; 0 when there is none.
// Comment (invariant): a merge brought this branch in when its second parent lies on this branch's own first-parent line; a merge of another branch whose commits came here through a merge of the base has its second parent off that line
pub fn said_after() -> u64 {
    let mut base = crate::engine::r1::repo_ops::checkpoint_base_branch();
    if base.is_empty() {
        base = ["main", "master"].iter().find(|b| git(&["rev-parse", "--verify", "--quiet", b]).is_some()).map(|b| b.to_string()).unwrap_or_default();
    }
    if base.is_empty() {
        return 0;
    }
    // Comment (invariant): work done on the base branch itself never lands by a merge into it, so there is nothing to look up
    if git(&["symbolic-ref", "--quiet", "--short", "HEAD"]).as_deref() == Some(base.as_str()) {
        return 0;
    }
    let Some(log) = git(&["log", &base, "--merges", "-n", "200", "--format=%ct %P"]).filter(|l| !l.is_empty()) else { return 0 };
    let Some(mine) = git(&["rev-list", "--first-parent", "-n", "3000", "HEAD"]) else { return 0 };
    merged_at(&log, &mine.lines().collect())
}

/// The newest merge in `log` ('<time> <parent1> <parent2>' lines, newest first) whose second parent is on `mine`, this branch's first-parent line; 0 for none.
fn merged_at(log: &str, mine: &HashSet<&str>) -> u64 {
    for line in log.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() >= 3 && mine.contains(f[2]) {
            return f[0].parse().unwrap_or(0);
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_landing_is_the_newest_merge_of_this_branch_into_its_base() {
        let mine: HashSet<&str> = ["w3", "w2", "w1", "b0"].into_iter().collect();
        let log = "300 b5 x9\n200 b4 w2\n100 b2 w1\n";
        assert_eq!(merged_at(log, &mine), 200, "x9 is another branch's tip, merged in later");
        assert_eq!(merged_at("300 b5 x9\n", &mine), 0, "no merge of this branch yet");
        assert_eq!(merged_at("", &mine), 0);
    }
}

/// The text of the project's notes and of docs/specs/*.md, where a message taken up is named by its time.
pub fn said_named_in() -> String {
    let mut s = std::fs::read_to_string(crate::engine::r1::gv(&crate::engine::r1::WORKSPACE_NOTES_PATH)).unwrap_or_default();
    if let Ok(rd) = std::fs::read_dir("docs/specs") {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "md") {
                s.push_str(&std::fs::read_to_string(&p).unwrap_or_default());
                s.push('\n');
            }
        }
    }
    s
}

/// What the first run after a compaction prints: the user's words since `said_after`, at most 10.
pub fn since_after_compaction() -> String {
    if !crate::engine::r3::said::has_transcript() {
        return String::new();
    }
    crate::engine::r3::said::since_for_this_chat(said_after(), 10)
}

/// The NOT TAKEN UP footer lines of a prompt's first run, at most 5 and one for the rest.
pub fn not_taken_up() -> Vec<String> {
    // Comment (constraint): the history and the specs are read only for a chat whose messages can be read; on an SSHFS drive the history alone took 15 s of a run in a chat that has no transcript (2026-12-28)
    if !crate::engine::r3::said::has_transcript() {
        return Vec::new();
    }
    crate::engine::r3::said::not_taken_up_for_this_chat(said_after(), &said_named_in(), 5)
}
