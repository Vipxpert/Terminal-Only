// /llm_harness/rust/crates/harness-core/src/storage.rs
//! The one place that names a project's memory folder, tells ours from another tool's, and moves the old one.
//! Everything that needs the folder asks here; the harness's home (~/.llm_harness) and .git/llm_harness keep their names.

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

pub const OLD_DIR: &str = ".llm_harness";
pub const NEW_DIR: &str = ".terminal-only";
/// Both names, for guards and filters: neither is ever a place for a chat's own edits.
pub const MEMORY_DIRS: [&str; 2] = [NEW_DIR, OLD_DIR];
/// Whether projects are moved to the new name.
// Comment (invariant): on only once the menu, the page, the hooks, the guards and the tests all ask project_dir_name (or accept both names); a folder moved before that is a project whose notes the rest of the program cannot find
pub const MOVE_ON: bool = true;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moved {
    /// The old folder now has the new name.
    Moved,
    /// Nothing of ours to move: no old folder, or one another tool made.
    Nothing,
    /// Both folders are ours; nothing was touched, since only the user knows which one counts.
    Both,
}

/// Create a folder and its parents, like Python's os.makedirs(p, exist_ok=True): a folder that is already there is never an error.
// Comment (workaround): PM-212 (2026-12-23): on an SSHFS drive on Windows, mkdir on a folder that already exists answers access denied, and std::fs::create_dir_all returned that error without looking whether the folder was there, so the owner's Antigravity prompts were held back; Python's makedirs(exist_ok=True) passes, so a folder that exists before or after the attempt counts as made
pub fn make_dirs<P: AsRef<Path>>(p: P) -> std::io::Result<()> {
    let p = p.as_ref();
    if p.is_dir() {
        return Ok(());
    }
    match fs::DirBuilder::new().recursive(true).create(p) {
        Err(_) if p.is_dir() => Ok(()),
        r => r,
    }
}

#[cfg(test)]
mod make_dirs_tests {
    use super::*;

    #[test]
    fn a_folder_already_there_is_made_and_a_file_in_the_way_is_an_error() {
        let base = std::env::temp_dir().join(format!("make-dirs-{}", std::process::id()));
        let deep = base.join("a").join("b");
        assert!(make_dirs(&deep).is_ok() && deep.is_dir());
        assert!(make_dirs(&deep).is_ok(), "a folder that is already there");
        assert!(make_dirs(deep.to_str().unwrap()).is_ok(), "a &str path");
        fs::write(base.join("f"), "x").unwrap();
        assert!(make_dirs(base.join("f")).is_err(), "a file in the way");
        assert!(make_dirs(base.join("f").join("g")).is_err(), "under a file");
        let _ = fs::remove_dir_all(&base);
    }
}

/// Whether this folder is the installed harness itself (~/.llm_harness), which shares the project folder's name and must never move.
pub fn is_install(dir: &Path) -> bool {
    ["bin/llm_harness.exe", "bin/llm_harness", "trust.json", "workflow_commands.txt", "harness.py"].iter().any(|f| dir.join(f).is_file())
}

/// Walk up from `start` to find the enclosing project root (a folder containing a harness memory dir or `.git`).
/// Skips an install directory (`~/.llm_harness`) so opening inside a home subfolder never treats the home folder as a project.
pub fn find_project_root(start: &Path) -> Option<PathBuf> {
    let abs = std::path::absolute(start).unwrap_or_else(|_| start.to_path_buf());
    for dir in abs.ancestors() {
        let has_mem = MEMORY_DIRS.iter().any(|d| {
            let p = dir.join(d);
            p.is_dir() && !is_install(&p)
        });
        if has_mem || dir.join(".git").exists() {
            return Some(dir.to_path_buf());
        }
    }
    None
}

fn read_object(p: &Path) -> Option<serde_json::Map<String, Value>> {
    match serde_json::from_str(fs::read_to_string(p).ok()?.trim_start_matches('\u{feff}')).ok()? {
        Value::Object(m) => Some(m),
        _ => None,
    }
}

/// Whether some entry of the map holds all these keys.
fn an_entry_has(map: Option<&serde_json::Map<String, Value>>, keys: &[&str]) -> bool {
    map.is_some_and(|m| m.values().any(|v| keys.iter().all(|k| v.get(k).is_some())))
}

/// Whether the harness made this folder, by the shape of a file only the harness writes.
// Comment (invariant): .llm_harness is a name another tool may use too, and a yes here lets the folder be renamed, so a common file name (notes.md, goal.md, team.json) or a common key ("version", "branch") alone proves nothing
pub fn is_ours(dir: &Path) -> bool {
    let file = |n: &str| dir.join(n);
    let inner = |n: &str, k: &str| read_object(&file(n)).and_then(|m| m.get(k).and_then(Value::as_object).cloned());
    if is_install(dir) {
        return false;
    }
    let note = |l: &str| l.strip_prefix("- [N").and_then(|r| r.split_once(']')).is_some_and(|(n, _)| n.len() >= 3 && n.bytes().all(|b| b.is_ascii_digit()));
    if fs::read_to_string(file("notes.md")).is_ok_and(|t| t.trim_start_matches('\u{feff}').starts_with("<!-- llm_harness_notes_next_id:") || t.lines().any(note)) {
        return true;
    }
    if read_object(&file("git.json")).is_some_and(|m| m.get("version") == Some(&Value::from(1)) && ["work_mode", "protected", "shared_files", "portable_sessions", "tags_from"].iter().any(|k| m.contains_key(*k))) {
        return true;
    }
    an_entry_has(inner("tokens.json", "buckets").as_ref(), &["tokens", "pastes"])
        || an_entry_has(read_object(&file("contracts.json")).as_ref(), &["by", "paths", "text"])
        || an_entry_has(read_object(&file("sessions.json")).as_ref(), &["last_active", "last_script"])
        || an_entry_has(inner("tree_hashes.json", "nodes").as_ref(), &["hash", "time"])
        || an_entry_has(inner("verdicts.json", "verdicts").as_ref(), &["path", "verdict"])
        || fs::read_dir(file("sessions")).is_ok_and(|d| {
            d.flatten().any(|e| read_object(&e.path()).is_some_and(|m| ["name", "machine", "status", "aim"].iter().all(|k| m.contains_key(*k))))
        })
}

fn name_in(root: &Path, move_on: bool) -> &'static str {
    let (new, old) = (root.join(NEW_DIR), root.join(OLD_DIR));
    if new.is_dir() && is_ours(&new) {
        return NEW_DIR;
    }
    // Comment (constraint): with the move off a project without any folder still gets the old name, as every part that writes the name by hand expects
    if !move_on || (old.is_dir() && is_ours(&old)) {
        return OLD_DIR;
    }
    NEW_DIR
}

/// The name of the memory folder of the project at root.
pub fn project_dir_name(root: &Path) -> &'static str {
    // Comment (constraint): a run asks this about eight times, seven file requests each. Only the new name is remembered: once the harness's own folder is there under it, no run gives it another
    static NEW_HERE: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    let here = (!cfg!(test) && root == Path::new(".")).then(|| std::env::current_dir().ok()).flatten();
    if here.is_some() && *NEW_HERE.lock().unwrap_or_else(|e| e.into_inner()) == here {
        return NEW_DIR;
    }
    let name = name_in(root, MOVE_ON);
    if here.is_some() && name == NEW_DIR && root.join(NEW_DIR).is_dir() {
        *NEW_HERE.lock().unwrap_or_else(|e| e.into_inner()) = here;
    }
    name
}

// Comment (constraint): in a worktree .git is a file naming the real folder, so a path joined onto it never exists: the page and the menu showed no chats, messages or contracts there, and saved none
fn git_folder(root: &Path) -> Option<PathBuf> {
    let dot = root.join(".git");
    if dot.is_file() {
        let text = fs::read_to_string(&dot).ok()?;
        return Some(root.join(text.trim().strip_prefix("gitdir:")?.trim()));
    }
    dot.exists().then_some(dot)
}

/// Local runtime state folder name inside `.git/` (migrated from `OLD_STATE_DIR`).
pub const STATE_DIR: &str = "terminal-only";
pub const OLD_STATE_DIR: &str = "llm_harness";

/// Resolve `<git_dir>/terminal-only`, safely migrating `<git_dir>/llm_harness` once if it exists and `terminal-only` does not.
/// If rename fails (e.g. a running process holds a file open on Windows), falls back to `<git_dir>/llm_harness` until unlocked.
// Comment (constraint): git records a worktree's absolute path, so an old folder that holds worktrees keeps its name: renaming it would break every one of them
pub fn git_state_subdir(git_dir: &Path) -> PathBuf {
    let new = git_dir.join(STATE_DIR);
    let old = git_dir.join(OLD_STATE_DIR);
    if new.is_dir() {
        return new;
    }
    // Comment (invariant): an empty git_dir (a record without one) must never rename a folder called llm_harness in the current folder
    if !git_dir.as_os_str().is_empty() && old.is_dir() {
        let holds_worktrees = fs::read_dir(old.join("worktrees")).map(|mut d| d.next().is_some()).unwrap_or(false);
        if (!holds_worktrees && fs::rename(&old, &new).is_ok()) || new.is_dir() {
            return new;
        }
        return old;
    }
    new
}

/// A file or folder in the state folder of the git folder at git_dir (a worktree's own, or the project's), as text: every place that reads another checkout's state asks here, so none keeps a name of its own.
pub fn state_file(git_dir: &str, rest: &[&str]) -> String {
    rest.iter().fold(git_state_subdir(Path::new(git_dir)), |p, r| p.join(r)).to_string_lossy().into_owned()
}

/// Where a checkout keeps its own state (chats, messages, contract numbers, steward switch): its git folder's terminal-only, or the memory folder without git, as the engine's set_mode has it.
pub fn own_state_dir(root: &Path) -> PathBuf {
    git_folder(root).map_or_else(|| root.join(project_dir_name(root)), |g| git_state_subdir(&g))
}

/// The git folder all checkouts of the repository share: a worktree's commondir, else its own git folder.
fn common_git_folder(root: &Path) -> Option<PathBuf> {
    let g = git_folder(root)?;
    Some(match fs::read_to_string(g.join("commondir")) {
        Ok(c) => g.join(c.trim()),
        Err(_) => g,
    })
}

/// Where all checkouts of a repository keep what they share (script numbers and local settings in state.json, teams, groups, the desk).
pub fn shared_state_dir(root: &Path) -> PathBuf {
    common_git_folder(root).map_or_else(|| own_state_dir(root), |c| git_state_subdir(&c))
}

/// Whether a path written from the project's root is in its memory folder, under either name.
pub fn in_memory_dir(rel: &str) -> bool {
    // Comment (constraint): git quotes a path with a space or a non-ASCII letter, and Windows finds the folder in any case
    let rel = rel.trim().trim_matches('"').replace('\\', "/");
    let first = rel.trim_start_matches("./").trim_start_matches('/').split('/').next().unwrap_or("");
    MEMORY_DIRS.iter().any(|d| d.eq_ignore_ascii_case(first))
}

/// A .gitignore or .gitattributes text with a line for the new folder beside each line about the old one, unless the text has it already.
// Comment (decision): the old line stays, since a machine with an older install makes the old folder again and its files must stay ignored or merged the same way; '.llm_harness*' also covers names such as .llm_harness-backup
pub fn renamed_lines(text: &str) -> String {
    let (bom, text) = text.strip_prefix('\u{feff}').map_or(("", text), |r| ("\u{feff}", r));
    let mut have: std::collections::HashSet<String> = text.split('\n').map(|l| l.trim_end_matches('\r').to_string()).collect();
    let mut out = Vec::new();
    for l in text.split('\n') {
        out.push(l.to_string());
        let (bang, rest) = l.strip_prefix('!').map_or(("", l), |r| ("!", r));
        let (lead, rest) = ["**/", "/"].iter().find_map(|p| rest.strip_prefix(*p).map(|r| (*p, r))).unwrap_or(("", rest));
        if let Some(tail) = rest.strip_prefix(OLD_DIR).filter(|t| t.trim().is_empty() || t.starts_with(['/', ' ', '\t', '*'])) {
            let new = format!("{bang}{lead}{NEW_DIR}{tail}");
            if have.insert(new.trim_end_matches('\r').to_string()) {
                out.push(new);
            }
        }
    }
    format!("{bom}{}", out.join("\n"))
}

/// The lock every run takes before it moves this project's memory folder, in the git folder all checkouts share; None without git, where the caller locks in the harness home.
// Comment (decision): 2026-12-23: a lock in the harness home let runs from two homes move one project at once, and the loser put back the old .gitignore, leaving the moved folder not ignored (rename-qa, 2 of 4 rounds); the project's git folder is what both runs share
// Comment (decision): 2026-12-23: without git a lock file beside the memory folder stayed in the project root after every move, where a later git add -A would commit it (rename-qa, 10 of 10), so there the lock stays in the harness home, and move_project_dir's re-check keeps runs from two homes safe; never inside the folder, since Windows refuses to rename a folder with a file open in it
pub fn move_lock_path(root: &Path) -> Option<PathBuf> {
    common_git_folder(root).map(|g| git_state_subdir(&g).join("memory_move.lock"))
}

/// Put back the files a failed move changed, but not one somebody changed since.
fn put_back(done: &[(std::path::PathBuf, String, String)]) {
    for (p, was, wrote) in done {
        if fs::read_to_string(p).is_ok_and(|t| t == *wrote) {
            let _ = fs::write(p, was);
        }
    }
}

/// Give the project's old folder the new name, once, with the lines of .gitignore and .gitattributes that speak of it.
/// The caller holds the state lock, so two chats never move at once.
// Comment (invariant): git files first, folder last: a crash between leaves the old folder in use and a second run finishes, while the other order would leave the renamed notes unignored; any failure puts the git files back, and a git file that cannot be read as text stops the move, since its lines could not follow
pub fn move_project_dir(root: &Path) -> Result<Moved, String> {
    let (new, old) = (root.join(NEW_DIR), root.join(OLD_DIR));
    if !old.is_dir() || !is_ours(&old) {
        return Ok(Moved::Nothing);
    }
    if new.exists() {
        return if is_ours(&new) { Ok(Moved::Both) } else { Err(format!("{NEW_DIR} exists and was not made by the harness, so {OLD_DIR} keeps its name")) };
    }
    let mut plan = Vec::new();
    let exclude = common_git_folder(root).map(|g| g.join("info").join("exclude"));
    for (n, p) in [(".gitignore", Some(root.join(".gitignore"))), (".gitattributes", Some(root.join(".gitattributes"))), ("info/exclude", exclude)] {
        let Some(p) = p else { continue };
        // Comment (constraint): a linked .gitignore is another folder's file, which a move here must not rewrite
        if fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()) || !p.is_file() {
            continue;
        }
        let text = fs::read_to_string(&p).map_err(|e| format!("{n} could not be read as UTF-8 text ({e}), so {OLD_DIR} keeps its name"))?;
        let now = renamed_lines(&text);
        if now != text {
            plan.push((p, text, now));
        }
    }
    for (i, (p, _, now)) in plan.iter().enumerate() {
        if let Err(e) = fs::write(p, now) {
            put_back(&plan[..i]);
            return Err(format!("{} could not be written ({e}); nothing changed", p.display()));
        }
    }
    // Comment (invariant): when another run moved the folder meanwhile, the lines written here are the ones the moved folder needs, so they stay
    let moved_by_another = || !old.exists() && new.is_dir();
    if new.exists() {
        if moved_by_another() {
            return Ok(Moved::Nothing);
        }
        put_back(&plan);
        return Err(format!("{NEW_DIR} appeared during the move; nothing changed"));
    }
    #[cfg(test)]
    let renamed = if TEST_RENAME_REFUSED.lock().unwrap_or_else(|e| e.into_inner()).as_deref() == Some(root) { Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "Access is denied. (os error 5)")) } else { fs::rename(&old, &new) };
    #[cfg(not(test))]
    let renamed = fs::rename(&old, &new);
    if let Err(e) = renamed {
        if moved_by_another() {
            return Ok(Moved::Nothing);
        }
        put_back(&plan);
        // Comment (constraint): Windows refuses to rename a folder while a program holds a file in it open (an editor, a virus scanner, Docker Desktop's file sharing for a running sandbox); the run goes on with the old folder, and the next run tries again
        return Err(format!("{OLD_DIR} could not be renamed to {NEW_DIR} ({e}); nothing changed, the harness goes on using {OLD_DIR}, and the next run tries again (on Windows a program holding a file in it open stops the rename: close it, or switch trust off for a running sandbox)"));
    }
    Ok(Moved::Moved)
}

/// The project root whose rename a test refuses, as Windows does for a folder a program holds open.
#[cfg(test)]
pub static TEST_RENAME_REFUSED: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

#[cfg(test)]
mod tests {
    use super::*;

    fn project(tag: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("storage_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        make_dirs(&p).unwrap();
        p
    }

    fn put(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        make_dirs(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    #[test]
    fn runs_moving_at_once_leave_the_moved_folder_ignored() {
        for round in 0..30 {
            let r = project(&format!("race{round}"));
            put(&r, ".llm_harness/git.json", r#"{"version": 1, "work_mode": "solo"}"#);
            put(&r, ".gitignore", ".llm_harness/\n");
            let start = std::sync::Arc::new(std::sync::Barrier::new(6));
            let runs: Vec<_> = (0..6)
                .map(|_| {
                    let (r, start) = (r.clone(), start.clone());
                    std::thread::spawn(move || {
                        start.wait();
                        move_project_dir(&r)
                    })
                })
                .collect();
            let got: Vec<_> = runs.into_iter().map(|t| t.join().unwrap()).collect();
            assert!(got.iter().all(Result::is_ok), "round {round}: {got:?}");
            assert_eq!(got.iter().filter(|g| **g == Ok(Moved::Moved)).count(), 1, "round {round}: {got:?}");
            assert!(r.join(NEW_DIR).is_dir() && !r.join(OLD_DIR).exists());
            assert_eq!(fs::read_to_string(r.join(".gitignore")).unwrap(), ".llm_harness/\n.terminal-only/\n", "round {round}");
            let _ = fs::remove_dir_all(&r);
        }
    }

    #[test]
    fn the_move_lock_is_in_the_project() {
        let r = project("movelock");
        assert_eq!(move_lock_path(&r), None, "without git the caller locks in the harness home");
        put(&r, ".git/HEAD", "ref: refs/heads/main\n");
        assert_eq!(move_lock_path(&r), Some(r.join(".git").join(STATE_DIR).join("memory_move.lock")));
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn state_folders_of_a_checkout_a_worktree_and_a_folder_without_git() {
        let r = project("state");
        let (main, wt, plain) = (r.join("app"), r.join("wt"), r.join("plain"));
        put(&main, ".git/HEAD", "ref: refs/heads/main\n");
        put(&main, ".git/worktrees/wt/commondir", "../..\n");
        put(&wt, ".git", &format!("gitdir: {}\n", main.join(".git/worktrees/wt").display()));
        make_dirs(&plain).unwrap();
        assert_eq!((own_state_dir(&main), shared_state_dir(&main)), (main.join(".git/terminal-only"), main.join(".git/terminal-only")));
        assert_eq!(own_state_dir(&wt), main.join(".git/worktrees/wt/terminal-only"));
        assert_eq!(shared_state_dir(&wt).parent().unwrap().canonicalize().unwrap(), main.join(".git").canonicalize().unwrap());
        let mem = plain.join(project_dir_name(&plain));
        assert_eq!((own_state_dir(&plain), shared_state_dir(&plain)), (mem.clone(), mem));
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn git_state_subdir_migrates_old_folder_once() {
        let r = project("statemigrate");
        put(&r, ".git/HEAD", "ref: refs/heads/main\n");
        put(&r, ".git/llm_harness/sessions.json", "{\"worker\":{}}\n");
        let resolved = own_state_dir(&r);
        assert_eq!(resolved, r.join(".git/terminal-only"));
        assert!(r.join(".git/terminal-only/sessions.json").is_file());
        assert!(!r.join(".git/llm_harness").exists());
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn a_state_folder_with_worktrees_keeps_its_name() {
        let r = project("statetrees");
        let git = r.join(".git").to_string_lossy().into_owned();
        assert_eq!(state_file(&git, &["runs", "x"]), r.join(".git/terminal-only/runs/x").to_string_lossy(), "nothing there yet: the new name");
        put(&r, ".git/llm_harness/worktrees/trust-a/.git", "gitdir: x\n");
        assert_eq!(state_file(&git, &["sessions.json"]), r.join(".git/llm_harness/sessions.json").to_string_lossy(), "git knows its worktrees by their path");
        assert!(r.join(".git/llm_harness/worktrees/trust-a/.git").is_file());
        let _ = fs::remove_dir_all(&r);
    }

    const GIT_JSON: &str = r#"{"version": 1, "work_mode": "solo"}"#;

    #[test]
    fn only_files_the_harness_writes_make_a_folder_ours() {
        let r = project("ours");
        for (i, (f, t)) in [
            ("git.json", GIT_JSON),
            ("notes.md", "<!-- llm_harness_notes_next_id: 4 -->\n - [N001] x\n"),
            ("tokens.json", r#"{"buckets": {"a@b": {"tokens": 1, "pastes": 2}}}"#),
            ("contracts.json", r#"{"C001": {"by": "x", "paths": [], "text": "t"}}"#),
            ("sessions/a.json", r#"{"name": "a", "machine": "m", "status": "unclaimed", "aim": "x"}"#),
        ].iter().enumerate() {
            put(&r, &format!("yes{i}/{f}"), t);
            assert!(is_ours(&r.join(format!("yes{i}"))), "{f}");
        }
        for (i, (f, t)) in [
            ("notes.md", "my notes\n"),
            ("goal.md", "win\n"),
            ("git.json", r#"{"version": 2, "branch": "main"}"#),
            ("git.json", r#"{"version": 1, "branch": "main"}"#),
            ("team.json", "[]"),
            ("tokens.json", r#"{"total": 5, "sessions": {}}"#),
            ("sessions/a.json", "{}"),
        ].iter().enumerate() {
            put(&r, &format!("no{i}/{f}"), t);
            assert!(!is_ours(&r.join(format!("no{i}"))), "{f} {t}");
        }
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn the_name_follows_the_folder_that_is_ours() {
        let r = project("name");
        assert_eq!((name_in(&r, false), name_in(&r, true)), (OLD_DIR, NEW_DIR), "a new project");
        put(&r, ".llm_harness/notes.md", "another tool's\n");
        assert_eq!(name_in(&r, true), NEW_DIR, "a foreign folder is not taken over");
        put(&r, ".llm_harness/git.json", GIT_JSON);
        assert_eq!(name_in(&r, true), OLD_DIR, "ours, not moved yet");
        put(&r, ".terminal-only/git.json", GIT_JSON);
        assert_eq!((name_in(&r, false), name_in(&r, true)), (NEW_DIR, NEW_DIR));
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn our_folder_moves_once_with_its_git_lines() {
        let r = project("move");
        put(&r, ".llm_harness/git.json", GIT_JSON);
        put(&r, ".gitignore", "target\r\n.llm_harness/*\n!.llm_harness/notes.md\n/.llm_harness\n.llm_harness-backup\n~/.llm_harness/x\n");
        assert_eq!(move_project_dir(&r), Ok(Moved::Moved));
        assert_eq!(fs::read_to_string(r.join(".gitignore")).unwrap(), "target\r\n.llm_harness/*\n.terminal-only/*\n!.llm_harness/notes.md\n!.terminal-only/notes.md\n/.llm_harness\n/.terminal-only\n.llm_harness-backup\n~/.llm_harness/x\n");
        assert!(r.join(".terminal-only/git.json").is_file() && !r.join(OLD_DIR).exists());
        assert_eq!(move_project_dir(&r), Ok(Moved::Nothing), "a second run changes nothing");
        put(&r, ".llm_harness/git.json", GIT_JSON);
        assert_eq!(move_project_dir(&r), Ok(Moved::Both));
        assert!(r.join(".llm_harness/git.json").is_file(), "with both present neither is touched");
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn a_foreign_folder_is_never_touched() {
        let r = project("foreign");
        put(&r, ".llm_harness/config.toml", "x = 1\n");
        put(&r, ".gitignore", ".llm_harness/*\n");
        assert_eq!(move_project_dir(&r), Ok(Moved::Nothing));
        assert_eq!(fs::read_to_string(r.join(".gitignore")).unwrap(), ".llm_harness/*\n");
        put(&r, ".llm_harness/git.json", GIT_JSON);
        put(&r, ".terminal-only/mine.txt", "x");
        assert!(move_project_dir(&r).is_err(), "a foreign folder under the new name blocks the move");
        assert!(r.join(".llm_harness/git.json").is_file());
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn a_move_that_cannot_finish_changes_nothing() {
        let r = project("half");
        put(&r, ".llm_harness/git.json", GIT_JSON);
        put(&r, ".gitignore", ".llm_harness/*\n");
        put(&r, ".gitattributes", ".llm_harness/notes.md merge=x\n");
        let ga = r.join(".gitattributes");
        let mut perm = fs::metadata(&ga).unwrap().permissions();
        perm.set_readonly(true);
        fs::set_permissions(&ga, perm.clone()).unwrap();
        // Comment (workaround): root writes a read-only file anyway, so there the test only sees the move succeed
        if fs::OpenOptions::new().write(true).open(&ga).is_err() {
            assert!(move_project_dir(&r).is_err());
            assert_eq!(fs::read_to_string(r.join(".gitignore")).unwrap(), ".llm_harness/*\n");
            assert!(r.join(".llm_harness/git.json").is_file());
        }
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(false);
        fs::set_permissions(&ga, perm).unwrap();
        fs::write(r.join(".gitignore"), b"\xff\xfe.\0l\0").unwrap();
        assert!(move_project_dir(&r).unwrap_err().contains("UTF-8"), "a UTF-16 .gitignore stops the move");
        assert!(r.join(".llm_harness/git.json").is_file());
        let gone = r.join("changed");
        fs::write(&gone, "someone else's").unwrap();
        put_back(&[(gone.clone(), "was".into(), "wrote".into())]);
        assert_eq!(fs::read_to_string(&gone).unwrap(), "someone else's", "an edit made meanwhile is kept");
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn ignore_lines_in_every_form_follow() {
        let once = renamed_lines("\u{feff}.llm_harness/*\n**/.llm_harness/\n.llm_harness*\nsrc/.llm_harness/x\n");
        assert_eq!(once, "\u{feff}.llm_harness/*\n.terminal-only/*\n**/.llm_harness/\n**/.terminal-only/\n.llm_harness*\n.terminal-only*\nsrc/.llm_harness/x\n");
        assert_eq!(renamed_lines(&once), once, "a line for the new name is never added twice");
        assert_eq!(renamed_lines(".terminal-only/\r\n.llm_harness/\r\n"), ".terminal-only/\r\n.llm_harness/\r\n");
    }

    #[test]
    fn a_worktree_moves_with_the_shared_exclude_and_leaves_a_linked_gitignore() {
        let r = project("wtmove");
        let (main, wt) = (r.join("app"), r.join("wt"));
        put(&main, ".git/HEAD", "ref: refs/heads/main\n");
        put(&main, ".git/info/exclude", ".llm_harness/\n");
        put(&main, ".git/worktrees/wt/commondir", "../..\n");
        put(&wt, ".git", &format!("gitdir: {}\n", main.join(".git/worktrees/wt").display()));
        put(&wt, ".llm_harness/git.json", GIT_JSON);
        put(&r, "shared.gitignore", ".llm_harness/*\n");
        #[cfg(unix)]
        std::os::unix::fs::symlink(r.join("shared.gitignore"), wt.join(".gitignore")).unwrap();
        assert_eq!(move_project_dir(&wt), Ok(Moved::Moved));
        assert_eq!(fs::read_to_string(main.join(".git/info/exclude")).unwrap(), ".llm_harness/\n.terminal-only/\n");
        assert_eq!(fs::read_to_string(r.join("shared.gitignore")).unwrap(), ".llm_harness/*\n");
        assert!(wt.join(".terminal-only/git.json").is_file());
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn the_installed_harness_is_no_project_and_a_clone_is() {
        let r = project("install");
        put(&r, ".llm_harness/git.json", &format!("\u{feff}{GIT_JSON}"));
        assert!(is_ours(&r.join(OLD_DIR)), "a BOM does not make it foreign");
        put(&r, ".llm_harness/bin/llm_harness.exe", "x");
        assert_eq!(move_project_dir(&r), Ok(Moved::Nothing), "the home folder never moves");
        put(&r, "clone/notes.md", "- [N004] The user can ask ChatGPT\n");
        put(&r, "older/git.json", r#"{"version": 1, "branches": {}, "tags_from": "x"}"#);
        put(&r, "other/notes.md", "- [Next] buy milk\n");
        assert!(is_ours(&r.join("clone")) && is_ours(&r.join("older")) && !is_ours(&r.join("other")));
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn both_names_are_memory_and_lookalikes_are_not() {
        for p in [".llm_harness/notes.md", "/.terminal-only/git.json", "./.llm_harness", ".terminal-only\\x", "\".llm_harness/a b\"", ".LLM_Harness/x"] {
            assert!(in_memory_dir(p), "{p}");
        }
        for p in [".terminal-only/git.json", ".LLM_HARNESS\\notes.md"] {
            assert!(crate::engine::r3::trustbits::trust_guarded(p), "a trusted chat must not edit {p}");
        }
        assert!(crate::engine::r1::git::is_memory_file(".terminal-only/notes.md") && crate::engine::r1::git::is_memory_file(".llm_harness/notes.md") && !crate::engine::r1::git::is_memory_file(".terminal-only-x/notes.md"));
        for p in [".llm_harness-backup/x", "src/.llm_harness/x", "docs/terminal-only.md", ""] {
            assert!(!in_memory_dir(p), "{p}");
        }
    }

    #[test]
    fn find_project_root_walks_up_from_subfolder_and_skips_install_dir() {
        let r = project("rootwalk");
        put(&r, "repo/.terminal-only/git.json", GIT_JSON);
        let sub = r.join("repo/src/deep");
        make_dirs(&sub).unwrap();
        assert_eq!(find_project_root(&sub), Some(r.join("repo")));
        put(&r, "home/.llm_harness/bin/llm_harness.exe", "x");
        let under_home = r.join("home/notes");
        make_dirs(&under_home).unwrap();
        assert_ne!(find_project_root(&under_home), Some(r.join("home")));
        let _ = fs::remove_dir_all(&r);
    }
}
