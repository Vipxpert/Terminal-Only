// /llm_harness/rust/crates/harness-core/src/engine/r2/hookreach.rs
//! G6 of tests/hook_parity_test.py: a tool call from a chat outside every Terminal-Only project that reaches into one (a path argument inside it, or a known project's folder named in any argument) is refused, as adapters/claude-code/pretooluse_hook.py reached_project does.

use serde_json::Value;
use std::path::{Path, PathBuf};

/// The argument names that carry a path, compared without case (pretooluse_hook.py PATH_KEYS).
pub const PATH_KEYS: [&str; 9] = ["file_path", "path", "notebook_path", "cwd", "directory", "absolutepath", "targetfile", "directorypath", "searchpath"];

fn clean(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn same(a: &Path, b: &Path) -> bool {
    let n = |p: &Path| {
        let s = p.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_string();
        if cfg!(windows) { s.to_lowercase() } else { s }
    };
    n(a) == n(b)
}

// Comment (invariant): both names of the state folder inside .git, new first, matching harness_project.py STATE_DIRS
const STATE_DIRS: [&str; 2] = ["terminal-only", "llm_harness"];

fn has_state(git_dir: &Path) -> bool {
    STATE_DIRS.iter().any(|n| git_dir.join(n).is_dir())
}

/// Whether a folder's git repository holds the harness's machine state: .git/terminal-only or .git/llm_harness, or in a worktree the worktree's git folder or the main one (harness_project.py git_state).
fn git_state(cur: &Path) -> bool {
    let g = cur.join(".git");
    if g.is_dir() {
        return has_state(&g);
    }
    let Ok(line) = std::fs::read_to_string(&g) else { return false };
    let Some(rest) = line.trim().strip_prefix("gitdir:") else { return false };
    let gd = cur.join(rest.trim());
    if has_state(&gd) {
        return true;
    }
    std::fs::read_to_string(gd.join("commondir")).map(|c| has_state(&gd.join(c.trim()))).unwrap_or(false)
}

/// The Terminal-Only project a folder belongs to: the nearest folder at or above it with a memory folder under either name (not an install) or the harness's machine state, never the home folder itself (harness_project.py harness_root).
pub fn project_root(start: &Path, home: &Path) -> Option<PathBuf> {
    for cur in clean(start).ancestors() {
        let memory = crate::storage::MEMORY_DIRS.iter().any(|n| {
            let m = cur.join(n);
            m.is_dir() && !m.join("harness.py").is_file() && !crate::storage::is_install(&m)
        });
        // Comment (invariant): ~/.llm_harness is the install and sits in the home folder, so without the home check every folder under home was one project rooted at home
        if (memory || git_state(cur)) && !same(cur, home) {
            return Some(cur.to_path_buf());
        }
    }
    None
}

fn drive_root(p: &Path) -> Option<PathBuf> {
    if let Some(std::path::Component::Prefix(pre)) = p.components().next() {
        let mut root = PathBuf::from(pre.as_os_str());
        root.push(std::path::MAIN_SEPARATOR.to_string());
        return Some(root);
    }
    // Also recognise Windows drive-letter paths (e.g. X:\proj) when tested on non-Windows hosts
    let s = p.to_string_lossy();
    let b = s.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        return Some(PathBuf::from(format!("{}\\", &s[..2])));
    }
    None
}

fn norm_match(p: &Path) -> String {
    clean(p).to_string_lossy().replace('\\', "/").trim_end_matches('/').to_lowercase()
}

/// The listed project cwd lies in when its drive cannot be reached now, or None (pretooluse_hook.py unreachable_project / auto_shell_hook.ps1 Find-ListedRoot). Reads projects.json only when the drive root is missing so ordinary calls stay fast.
pub fn unreachable_project(cwd: &Path, harness_home: &Path) -> Option<PathBuf> {
    let root = drive_root(cwd)?;
    if root.is_dir() {
        return None;
    }
    let raw = std::fs::read_to_string(harness_home.join("projects.json")).ok()?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    let full = norm_match(cwd);
    for p in v.get("projects").and_then(Value::as_object)?.keys() {
        let one = norm_match(Path::new(p));
        if !one.is_empty() && (full == one || full.starts_with(&format!("{one}/"))) {
            return Some(PathBuf::from(p));
        }
    }
    None
}

/// The projects in the harness's project list (projects.json under harness_home) that are still the root of a project.
pub fn known_projects(harness_home: &Path, home: &Path) -> Vec<PathBuf> {
    let raw = std::fs::read_to_string(harness_home.join("projects.json")).unwrap_or_default();
    let v: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
    let mut out = vec![];
    for p in v.get("projects").and_then(Value::as_object).map(|o| o.keys().cloned().collect::<Vec<_>>()).unwrap_or_default() {
        let pb = PathBuf::from(&p);
        if pb.is_dir() && project_root(&pb, home).is_some_and(|r| same(&r, &pb)) {
            out.push(pb);
        }
    }
    out
}

fn strings(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
        Value::Object(o) => o.values().for_each(|x| strings(x, out)),
        _ => {}
    }
}

/// The project a tool call from outside every project reaches into, or None: a path argument inside one, or a known project's folder named in any argument (as an absolute path, or relative to cwd when it lies below it, two levels deep or more).
pub fn reached_project(cwd: &Path, tool_input: &Value, harness_home: &Path, home: &Path) -> Option<PathBuf> {
    if let Some(o) = tool_input.as_object() {
        for (k, v) in o {
            let Some(s) = v.as_str().filter(|s| !s.trim().is_empty()) else { continue };
            if !PATH_KEYS.contains(&k.to_lowercase().as_str()) {
                continue;
            }
            let p = Path::new(s);
            let full = if p.is_absolute() { p.to_path_buf() } else { cwd.join(p) };
            if let Some(r) = project_root(&full, home) {
                return Some(r);
            }
        }
    }
    let mut parts = vec![];
    strings(tool_input, &mut parts);
    let text = parts.join("\n").replace('\\', "/").to_lowercase();
    if text.is_empty() {
        return None;
    }
    let low = |p: &Path| p.to_string_lossy().replace('\\', "/").to_lowercase().trim_end_matches('/').to_string();
    for p in known_projects(harness_home, home) {
        let mut forms = vec![low(&p)];
        if let Ok(rel) = clean(&p).strip_prefix(clean(cwd)) {
            let r = low(rel);
            if r.contains('/') {
                forms.push(r);
            }
        }
        if forms.iter().any(|f| !f.is_empty() && text.contains(f.as_str())) {
            return Some(p);
        }
    }
    None
}

/// The deny reason, word for word as pretooluse_hook.py gives it.
pub fn outside_deny_reason(cwd: &Path, hit: &Path, tool: &str) -> String {
    let (c, h) = (cwd.display(), hit.display());
    format!("Terminal-Only auto-shell: this chat runs in {c}, outside the Terminal-Only project {h}, so the project's guard does not cover it and the {} call into that project is refused. Open the chat in {h} itself (start Claude Code in that folder), where it works through the harness.", if tool.is_empty() { "requested" } else { tool })
}

/// For a hook: when cwd is in no project and the call reaches into one, the reason to deny it. Reads LLM_HARNESS_HOME (else ~/.llm_harness) for the project list.
pub fn outside_decision(cwd: &Path, tool: &str, tool_input: &Value) -> Option<String> {
    let home = ["USERPROFILE", "HOME"].iter().filter_map(std::env::var_os).find(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_default();
    if project_root(cwd, &home).is_some() {
        return None;
    }
    let hh = std::env::var_os("LLM_HARNESS_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| home.join(".llm_harness"));
    reached_project(cwd, tool_input, &hh, &home).map(|hit| outside_deny_reason(cwd, &hit, tool))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lh-hookreach-{tag}-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    // The same five cases as tests/pretool_hook_test.py (from outside, an edit, a relative read, a shell command naming the folder absolutely and relatively, and one that names neither).
    #[test]
    fn a_call_from_outside_into_a_project_is_refused_as_python_refuses_it() {
        let base = temp("out");
        let (home, hh) = (base.join("home"), base.join("home/.llm_harness"));
        let deep = base.join("work/app");
        std::fs::create_dir_all(deep.join(".llm_harness")).unwrap();
        std::fs::create_dir_all(&hh).unwrap();
        std::fs::write(hh.join("projects.json"), json!({"projects": {deep.to_string_lossy(): {"last_used": 1}}}).to_string()).unwrap();
        let reach = |tin: Value| reached_project(&base, &tin, &hh, &home);
        assert_eq!(reach(json!({"file_path": deep.join("main.py").to_string_lossy(), "old_string": "a"})), Some(deep.clone()), "an edit of a file inside");
        assert_eq!(reach(json!({"file_path": "work/app/main.py"})), Some(deep.clone()), "a relative path into the project");
        assert_eq!(reach(json!({"command": format!("Set-Content '{}' x", deep.join("a.txt").to_string_lossy().replace('/', "\\"))})), Some(deep.clone()), "a shell command naming the folder");
        assert_eq!(reach(json!({"command": "cd work/app && rm -rf src"})), Some(deep.clone()), "named relative to the chat's folder");
        assert_eq!(reach(json!({"command": "ls work/other && echo app"})), None, "a command that names neither");
        let why = outside_deny_reason(&base, &deep, "Edit");
        assert!(why.contains("outside the Terminal-Only project") && why.contains("the Edit call into that project is refused") && why.contains(&deep.display().to_string()), "{why}");
    }

    #[test]
    fn a_project_by_machine_state_counts_and_the_home_folder_never_does() {
        let base = temp("root");
        let home = base.join("home");
        std::fs::create_dir_all(home.join(".llm_harness")).unwrap();
        std::fs::write(home.join(".llm_harness/harness.py"), "").unwrap();
        assert_eq!(project_root(&home.join("docs/x.txt"), &home), None, "the install in the home folder is no project");
        let st = base.join("state");
        std::fs::create_dir_all(st.join(".git/llm_harness")).unwrap();
        assert_eq!(project_root(&st.join("src/a.rs"), &home), Some(st.clone()), "only .git/llm_harness");
        let wt = base.join("wt");
        std::fs::create_dir_all(st.join(".git/worktrees/wt")).unwrap();
        std::fs::write(st.join(".git/worktrees/wt/commondir"), "../..").unwrap();
        std::fs::create_dir_all(&wt).unwrap();
        std::fs::write(wt.join(".git"), format!("gitdir: {}", st.join(".git/worktrees/wt").display())).unwrap();
        assert_eq!(project_root(&wt, &home), Some(wt.clone()), "a worktree whose main repository holds the state");

        // .git/terminal-only in plain checkout, worktree's own gitdir, and commondir
        let st2 = base.join("state-to");
        std::fs::create_dir_all(st2.join(".git/terminal-only")).unwrap();
        assert_eq!(project_root(&st2.join("src/a.rs"), &home), Some(st2.clone()), "plain checkout with .git/terminal-only");
        let wt_own = base.join("wt-own");
        let st3 = base.join("state-empty");
        std::fs::create_dir_all(st3.join(".git/worktrees/wt-own/terminal-only")).unwrap();
        std::fs::write(st3.join(".git/worktrees/wt-own/commondir"), "../..").unwrap();
        std::fs::create_dir_all(&wt_own).unwrap();
        std::fs::write(wt_own.join(".git"), format!("gitdir: {}", st3.join(".git/worktrees/wt-own").display())).unwrap();
        assert_eq!(project_root(&wt_own, &home), Some(wt_own.clone()), "worktree with .git/terminal-only in its own gitdir");
        let wt_common = base.join("wt-common");
        std::fs::create_dir_all(st2.join(".git/worktrees/wt-common")).unwrap();
        std::fs::write(st2.join(".git/worktrees/wt-common/commondir"), "../..").unwrap();
        std::fs::create_dir_all(&wt_common).unwrap();
        std::fs::write(wt_common.join(".git"), format!("gitdir: {}", st2.join(".git/worktrees/wt-common").display())).unwrap();
        assert_eq!(project_root(&wt_common, &home), Some(wt_common.clone()), "worktree with .git/terminal-only in commondir");
    }

    #[test]
    fn a_listed_project_on_an_unreachable_drive_is_found_only_when_drive_is_missing() {
        let base = temp("unreach");
        let hh = base.join("hh");
        std::fs::create_dir_all(&hh).unwrap();
        std::fs::write(hh.join("projects.json"), json!({"projects": {r"Q:\missing\app": {"last_used": 1}}}).to_string()).unwrap();
        assert_eq!(unreachable_project(Path::new(r"Q:\missing\app\src"), &hh), Some(PathBuf::from(r"Q:\missing\app")));
        assert_eq!(unreachable_project(Path::new(r"Q:\other\app"), &hh), None);
        assert_eq!(unreachable_project(&base, &hh), None, "existing drive or non-drive path never hits projects.json");
    }
}
