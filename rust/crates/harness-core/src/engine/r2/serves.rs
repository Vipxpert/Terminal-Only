// /llm_harness/rust/crates/harness-core/src/engine/r2/serves.rs
// Finished work does not stay open: a commit's 'Serves: <note id or spec file#heading>' trailer, checked when it reaches the base branch against the todo note and the spec part's State line; it lists, never closes.

use super::pyutil::*;
use super::stubs::*;
use crate::engine::common::*;
use serde_json::{json, Value};
use std::path::Path;

/// The key in the shared state.json: [{serves, sha}] named by commits on the base branch and not yet settled.
pub const KEY: &str = "serves_open";

/// The State line under `heading` in a spec's text: None when the heading is missing, Some(None) when its part has no State line.
pub fn spec_state(text: &str, heading: &str) -> Option<Option<String>> {
    let want = heading.trim().trim_start_matches('#').trim().to_lowercase();
    let mut inside = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('#') {
            if inside {
                return Some(None);
            }
            inside = t.trim_start_matches('#').trim().to_lowercase() == want;
        } else if inside && t.to_lowercase().starts_with("state:") {
            return Some(Some(t[6..].trim().to_string()));
        }
    }
    if inside { Some(None) } else { None }
}

/// True for a note id such as N058 or G003.
fn is_note_id(s: &str) -> bool {
    let s = s.trim();
    s.len() > 1 && (s.starts_with('N') || s.starts_with('G')) && s[1..].chars().all(|c| c.is_ascii_digit())
}

/// The line that says what `serves` (named by commit `sha`) still needs, or None once it is settled: the todo removed, the State line on main.
pub fn unsettled(serves: &str, sha: &str, note_open: &dyn Fn(&str) -> bool, read: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let s = serves.trim();
    if is_note_id(s) {
        let id = s.to_uppercase();
        return note_open(&id).then(|| format!("  todo {id} (served by {sha}) is still open: check its Done when, then @NOTE_REMOVE {id} or @NOTE_EDIT {id} with what is left"));
    }
    let (file, heading) = s.split_once('#').unwrap_or((s, ""));
    let file = file.trim().trim_start_matches('/');
    let Some(text) = read(file) else {
        return Some(format!("  /{file} (served by {sha}) is not found: name an existing spec file#heading or a note id"));
    };
    match spec_state(&text, heading) {
        None => Some(format!("  /{file}#{} (served by {sha}) has no such heading: fix the name in the next commit's Serves line", heading.trim())),
        Some(Some(st)) if st.to_lowercase().starts_with("on main") => None,
        Some(st) => Some(format!("  /{file}#{} (served by {sha}) says State: {}: once its Done when holds, set 'State: on main {sha}' under that heading with @TEXT_REPLACE", heading.trim(), st.unwrap_or_else(|| "(none)".into()))),
    }
}

/// git log's format for the Serves trailers: hash, then the values split by RS, records ended by GS.
pub const LOG_FORMAT: &str = "%h%x1f%(trailers:key=Serves,valueonly,separator=%x1e)%x1d";

/// (sha, serves) for every Serves trailer in git log output made with LOG_FORMAT.
pub fn parse_serves_log(out: &str) -> Vec<(String, String)> {
    let mut v = vec![];
    for rec in out.split('\u{1d}') {
        let Some((sha, vals)) = rec.trim_matches(['\n', '\r']).split_once('\u{1f}') else { continue };
        for s in vals.split('\u{1e}').map(str::trim).filter(|s| !s.is_empty()) {
            v.push((sha.trim().to_string(), s.to_string()));
        }
    }
    v
}

/// (sha, serves) for the commits in `range` of the checkout in `dir` (None: this one).
pub fn serves_in(dir: Option<&str>, range: &str) -> Vec<(String, String)> {
    let fmt = format!("--format={LOG_FORMAT}");
    let mut args: Vec<&str> = dir.map_or(vec![], |d| vec!["-C", d]);
    args.extend(["log", fmt.as_str(), range]);
    let (rc, out, _) = crate::engine::r1::git::run_git(&args);
    if rc != 0 { vec![] } else { parse_serves_log(&out) }
}

/// What landing `pre..head` on `branch` leaves open, when `branch` is the base: the items kept in `sp`, each with its line.
pub fn landed(dir: Option<&str>, branch: &str, base: Option<&str>, pre: &str, head: &str, sp: &Path, note_open: &dyn Fn(&str) -> bool, read: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    if base != Some(branch.trim()) {
        return vec![];
    }
    let new = serves_in(dir, &format!("{pre}..{head}"));
    if new.is_empty() {
        return vec![];
    }
    keep_open(sp, &new, note_open, read)
}

fn say_open(lines: &[String]) {
    if !lines.is_empty() {
        println!("  [SERVES OPEN] {} item(s) the landed commits serve are not settled yet (nothing is closed for you, since each Done when has to be checked):", lines.len());
        for l in lines {
            println!("{l}");
        }
    }
}

/// After @GIT_PICK put `pre..head` onto `branch` from the temporary worktree at `dir`. -> the printed lines.
pub fn after_pick(dir: &str, branch: &str, pre: &str, head: &str) -> Vec<String> {
    let base = super::githolder::base_branch();
    let lines = landed(Some(dir), branch, base.as_deref(), pre, head, Path::new(&g(&STATE_PATH)), &note_open, &read_spec);
    say_open(&lines);
    lines
}

/// True while the note `id` is still in the project's notes.
fn note_open(id: &str) -> bool {
    let text = std::fs::read_to_string(g(&crate::engine::r1::WORKSPACE_NOTES_PATH)).unwrap_or_default();
    crate::engine::r4b::merges::parse_notes_text(&text).map(|(n, _)| n.iter().any(|x| vtext(vget(x, "id")) == id)).unwrap_or(false)
}

fn read_spec(file: &str) -> Option<String> {
    std::fs::read_to_string(file).ok()
}

/// Adds `new` to the items kept in the state file at `sp`, drops the settled ones and stores the rest. -> one line per item still open.
pub fn keep_open(sp: &Path, new: &[(String, String)], note_open: &dyn Fn(&str) -> bool, read: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    // Comment (constraint): every state.json writer holds state_lock for its read-modify-write; the footer and a merge may already hold it, which lock_unless_held allows for
    let _lock = super::githolder::lock_unless_held("serves");
    let mut st = load_json(sp, json!({}));
    if !st.is_object() {
        st = json!({});
    }
    let mut items: Vec<Value> = vget(&st, KEY).as_array().cloned().unwrap_or_default();
    let before = items.clone();
    for (sha, s) in new {
        if !items.iter().any(|i| vtext(vget(i, "serves")) == *s) {
            items.push(json!({"serves": s, "sha": sha}));
        }
    }
    let mut keep = vec![];
    let mut lines = vec![];
    for it in items {
        if let Some(l) = unsettled(&vtext(vget(&it, "serves")), &vtext(vget(&it, "sha")), note_open, read) {
            lines.push(l);
            keep.push(it);
        }
    }
    // Comment (invariant): only this key is written, merged into what is on disk, so the other writers of state.json lose nothing
    if keep != before {
        if keep.is_empty() {
            st.as_object_mut().unwrap().remove(KEY);
        } else {
            st[KEY] = json!(keep);
        }
        let _ = save_json(sp, &st);
    }
    lines
}

/// The open items of this project, each with its line.
pub fn open_items() -> Vec<String> {
    keep_open(Path::new(&g(&STATE_PATH)), &[], &note_open, &read_spec)
}

/// After a merge into the base branch (`pre` is the commit before it): keep what the merged commits serve and print every item still open. -> the printed lines.
pub fn after_merge(pre: &str) -> Vec<String> {
    let here = crate::engine::r1::git::run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1;
    let base = super::githolder::base_branch();
    let lines = landed(None, &here, base.as_deref(), pre, "HEAD", Path::new(&g(&STATE_PATH)), &note_open, &read_spec);
    say_open(&lines);
    lines
}

/// The git holder's footer line while items stay open.
pub fn count_line() -> Option<String> {
    let n = open_items().len();
    (n > 0).then(|| format!("  served but not settled since a merge into the base branch: {n} (a todo still open or a spec part whose State is not on main; the merge's output names the command for each)"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_lines_are_read_per_heading() {
        let t = "# Spec\n## Part one\nState: building\ntext\n## Part two\ntext\n### Deep\nState: on main abc\n";
        assert_eq!(spec_state(t, "Part one"), Some(Some("building".into())));
        assert_eq!(spec_state(t, "part two"), Some(None));
        assert_eq!(spec_state(t, "Deep"), Some(Some("on main abc".into())));
        assert_eq!(spec_state(t, "Missing"), None);
    }

    #[test]
    fn a_merge_lists_what_it_serves_until_settled() {
        let dir = std::env::temp_dir().join(format!("serves_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("docs/specs")).unwrap();
        let git = |args: &[&str]| -> String {
            let o = std::process::Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).current_dir(&dir).output().unwrap();
            assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
            String::from_utf8_lossy(&o.stdout).into_owned()
        };
        std::fs::write(dir.join("docs/specs/x.md"), "# X\n## Part one\nState: building\n").unwrap();
        git(&["init", "-q", "-b", "main"]);
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "init"]);
        git(&["checkout", "-q", "-b", "feat"]);
        let msg = super::super::githolder::commit_message("feat: part one", &[("Serves".into(), "N007".into()), ("Serves".into(), "docs/specs/x.md#Part one".into())], "w");
        git(&["commit", "-q", "--allow-empty", "-m", &msg]);
        git(&["checkout", "-q", "main"]);
        let pre = git(&["rev-parse", "HEAD"]).trim().to_string();
        git(&["merge", "-q", "--no-ff", "-m", "merge feat", "feat"]);
        let new = parse_serves_log(&git(&["log", &format!("--format={LOG_FORMAT}"), &format!("{pre}..HEAD")]));
        let sp = dir.join("state.json");
        std::fs::write(&sp, json!({"other": 1}).to_string()).unwrap();
        let notes = dir.join("notes.md");
        let open = |id: &str| crate::engine::r4b::merges::parse_notes_text(&std::fs::read_to_string(&notes).unwrap_or_default()).map(|(n, _)| n.iter().any(|x| vtext(vget(x, "id")) == id)).unwrap_or(false);
        let read = |f: &str| std::fs::read_to_string(dir.join(f)).ok();
        std::fs::write(&notes, "<!-- llm_harness_notes_next_id: 8 -->\n- [N007] Todo: part one\n").unwrap();
        let listed = keep_open(&sp, &new, &open, &read);
        let again = keep_open(&sp, &[], &open, &read);
        std::fs::write(&notes, "<!-- llm_harness_notes_next_id: 8 -->\n").unwrap();
        std::fs::write(dir.join("docs/specs/x.md"), "# X\n## Part one\nState: on main abc1234\n").unwrap();
        let after = keep_open(&sp, &[], &open, &read);
        let kept = load_json(&sp, json!({}));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(new.len(), 2, "both Serves trailers come back from git: {new:?}");
        assert_eq!(listed.len(), 2, "both the todo and the spec part are listed: {listed:?}");
        assert!(listed.iter().any(|l| l.contains("todo N007") && l.contains("@NOTE_REMOVE N007")));
        assert!(listed.iter().any(|l| l.contains("x.md#Part one") && l.contains("State: building") && l.contains("State: on main")));
        assert_eq!(again, listed, "the count is kept until settled");
        assert!(after.is_empty(), "nothing is listed once both are settled: {after:?}");
        assert!(kept.get(KEY).is_none() && kept["other"] == 1, "the settled items leave the shared state, the rest stays: {kept}");
    }

    #[test]
    fn a_pick_onto_the_base_is_read_in_its_own_folder() {
        let dir = std::env::temp_dir().join(format!("serves_pick_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| -> String {
            let o = std::process::Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).current_dir(&dir).output().unwrap();
            assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
            String::from_utf8_lossy(&o.stdout).trim().to_string()
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["commit", "-q", "--allow-empty", "-m", "init"]);
        let pre = git(&["rev-parse", "HEAD"]);
        git(&["commit", "-q", "--allow-empty", "-m", "fix: picked\n\nServes: N009"]);
        let head = git(&["rev-parse", "HEAD"]);
        let sp = dir.join("state.json");
        let d = dir.to_string_lossy().into_owned();
        let open = |id: &str| id == "N009";
        let read = |_: &str| None;
        let other = landed(Some(&d), "feat", Some("main"), &pre, &head, &sp, &open, &read);
        let listed = landed(Some(&d), "main", Some("main"), &pre, &head, &sp, &open, &read);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(other.is_empty(), "a pick onto another branch lists nothing: {other:?}");
        assert!(listed.len() == 1 && listed[0].contains("todo N009"), "a pick onto the base reads the worktree's commits: {listed:?}");
    }
}
