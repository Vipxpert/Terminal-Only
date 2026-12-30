// /llm_harness/rust/crates/harness-core/src/engine/r4/workspace.rs
//! harness.py L21930-21993: which project a script belongs to (the install home is never one) and entering it.

use super::stubs::{home_dir, projects_path, record_project};
use crate::engine::common::normcase;
use super::mode::set_mode;
use crate::engine::r1::{load_json, pyos::{os_path_abspath, os_path_dirname, os_path_isfile, os_path_join}};
use serde_json::{json, Value};
use std::path::Path;

/// os.path.expanduser("~"): HOME, or USERPROFILE on Windows.
pub(crate) fn user_home() -> String {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var(var).unwrap_or_else(|_| "~".into())
}

/// os.path.expanduser for '~' and '~/...' (a '~user' path stays as it is).
pub(crate) fn expanduser(p: &str) -> String {
    if p == "~" {
        return user_home();
    }
    match p.strip_prefix("~/").or_else(|| if cfg!(windows) { p.strip_prefix("~\\") } else { None }) {
        Some(rest) => os_path_join(&[&user_home(), rest]),
        None => p.to_string(),
    }
}

fn has_session(reg: &str, session: &str) -> bool {
    load_json(reg, json!({})).get(session).is_some()
}

/// The user's home folder, or the folder that holds the installed harness: the .llm_harness there is the harness's own install and per-user data, never a project's state.
pub fn is_install_home(d: &str) -> bool {
    let n = normcase(&os_path_abspath(d));
    n == normcase(&os_path_abspath(&user_home())) || n == normcase(&os_path_dirname(&os_path_abspath(&home_dir())))
}

/// The nearest folder up from start that holds harness state, when its session registry names this session; None otherwise (no project, a project that does not know the session, or the home folder).
pub fn registered_project(start: &str, session: &str) -> Option<String> {
    let mut d = start.to_string();
    while !d.is_empty() {
        // Comment (invariant): the walk up from a folder that is no project reaches the home folder, whose .llm_harness is the installed harness; it is never taken as a project, so a script pasted outside every project stops instead of running against the install
        if is_install_home(&d) {
            return registered_anywhere(session);
        }
        if Path::new(&os_path_join(&[&d, crate::storage::project_dir_name(Path::new(&d))])).is_dir() || Path::new(&os_path_join(&[&d, ".git"])).exists() {
            for reg in [crate::storage::state_file(&os_path_join(&[&d, ".git"]), &["sessions.json"]), os_path_join(&[&d, crate::storage::project_dir_name(Path::new(&d)), "sessions.json"])] {
                if has_session(&reg, session) {
                    return Some(d);
                }
            }
            return None;
        }
        let up = os_path_dirname(&d);
        d = if up != d { up } else { String::new() };
    }
    registered_anywhere(session)
}

/// The one project on this machine's project list whose session registry holds this session; None when none or several do. A script pasted at a terminal outside every project (the home folder) finds its workspace; one pasted inside another project still stops.
pub fn registered_anywhere(session: &str) -> Option<String> {
    // Comment (decision): a chat handed the user a script without @WORKSPACE and the user's terminal, in the home folder, refused it (2026-12-15); the project list already knows every project the harness ran in
    let mut hits: Vec<(String, String)> = Vec::new();
    let projects = load_json(&projects_path(), json!({})).get("projects").cloned().unwrap_or(Value::Null);
    let list: Vec<String> = match &projects {
        Value::Object(o) => o.keys().cloned().collect(),
        Value::Array(a) => a.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
        _ => Vec::new(),
    };
    for p in list {
        if session.is_empty() || !Path::new(&p).is_dir() || is_install_home(&p) {
            continue;
        }
        if [crate::storage::state_file(&os_path_join(&[&p, ".git"]), &["sessions.json"]), os_path_join(&[&p, crate::storage::project_dir_name(Path::new(&p)), "sessions.json"])].iter().any(|r| has_session(r, session)) {
            let k = normcase(&os_path_abspath(&p));
            match hits.iter_mut().find(|h| h.0 == k) {
                Some(h) => h.1 = p,
                None => hits.push((k, p)),
            }
        }
    }
    if hits.len() == 1 { Some(hits.remove(0).1) } else { None }
}

/// The refusal for a project folder that exists but can not be entered.
fn cannot_enter(full: &str, e: &std::io::Error) -> String {
    let why = if e.kind() == std::io::ErrorKind::PermissionDenied { "permission denied: the app or its sandbox may not enter it".to_string() } else { e.to_string() };
    format!("workspace folder cannot be opened: {} ({}) -> tell the user: open that folder as its own project in the app; nothing was run", full, why)
}

/// chdir into the project a script names. Returns an error message, or '' on success (Python's None).
pub fn enter_workspace(path: Option<&str>) -> String {
    let Some(path) = path.filter(|p| !p.is_empty()) else {
        let cwd = std::env::current_dir().map_or(String::new(), |p| p.to_string_lossy().to_string());
        return format!("missing '@WORKSPACE <project folder>' line -> add it as line 2 of the payload, e.g. '@WORKSPACE {}' (the folder this ran in; see @HELP REDO). A @REDO outside the project folder needs it too: script numbers belong to one project.", cwd);
    };
    let full = os_path_abspath(&expanduser(path));
    if !Path::new(&full).is_dir() {
        return format!("workspace folder does not exist: {}", full);
    }
    // Comment (decision): owner 2026-12-29 (backlog): an app whose sandbox may not enter the folder got a bare OSError; the refusal says what the owner can do
    if let Err(e) = std::env::set_current_dir(&full) {
        return cannot_enter(&full, &e);
    }
    // Comment (invariant): a .git folder counts only with a HEAD inside it (or as a file, for a worktree); a folder holding only harness state is no repository, and every git command would fail in it
    set_mode(if os_path_isfile(&os_path_join(&[".git", "HEAD"])) || os_path_isfile(".git") { "git" } else { "nogit" });
    super::mode::move_memory_folder();
    record_project(&full);
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expanduser_and_missing_workspace() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(expanduser("~"), user_home());
        assert_eq!(expanduser("a/~b"), "a/~b");
        assert!(enter_workspace(None).starts_with("missing '@WORKSPACE <project folder>' line"));
        assert!(enter_workspace(Some("/no/such/dir/r4")).starts_with("workspace folder does not exist: "));
        let refused = cannot_enter("/p", &std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        assert!(refused.contains("/p") && refused.contains("open that folder as its own project") && !refused.contains("OSError"));
    }
}
