// /llm_harness/rust/crates/harness-core/src/engine/r1/consts.rs
//! harness.py L1-50: version, workspace paths, caps and the hunk marker spellings.

use super::pyos::{os_path_abspath, os_path_dirname, os_path_join};
use std::sync::{LazyLock, Mutex, RwLock};

/// A module global harness.py reassigns at run time (rule 4): read with gv, set with gset.
pub type Global = LazyLock<RwLock<String>>;

pub fn gv(g: &Global) -> String {
    g.read().unwrap().clone()
}

pub fn gset(g: &Global, v: &str) {
    *g.write().unwrap() = v.to_string();
}

// when this run's phases began, for run_timing_log
// Comment (decision): a Vec keeps the insertion order the Python dict has, which run_timing_log prints in
pub static RUN_MARKS: LazyLock<Mutex<serde_json::Map<String, serde_json::Value>>> = LazyLock::new(|| Mutex::new(serde_json::Map::from_iter([("import".to_string(), serde_json::json!(super::super::common::now()))])));

pub const VERSION: &str = "3.21";
pub static WORKSPACE_NOTES_DIR: Global = LazyLock::new(|| RwLock::new(crate::storage::project_dir_name(std::path::Path::new(".")).into()));
pub static MODE: Global = LazyLock::new(|| RwLock::new("git".into()));
pub static HARNESS_DIR: Global = LazyLock::new(|| RwLock::new(os_path_join(&[".git", "llm_harness"])));
pub static SHARED_DIR: Global = LazyLock::new(|| RwLock::new(gv(&HARNESS_DIR)));
pub static GIT_DIR: Global = LazyLock::new(|| RwLock::new(".git".into()));
pub static HISTORY_DIR: Global = LazyLock::new(|| RwLock::new(os_path_join(&[&gv(&HARNESS_DIR), "history"])));
pub static STATE_PATH: Global = LazyLock::new(|| RwLock::new(os_path_join(&[&gv(&HARNESS_DIR), "state.json"])));
pub static CONFIG_PATH: Global = LazyLock::new(|| RwLock::new(os_path_join(&[&gv(&HARNESS_DIR), "config.json"])));
pub static GRAPH_PATH: Global = LazyLock::new(|| RwLock::new(os_path_join(&[&gv(&HARNESS_DIR), "graph.json"])));
pub static WORKSPACE_NOTES_PATH: Global = LazyLock::new(|| RwLock::new(os_path_join(&[&gv(&WORKSPACE_NOTES_DIR), "notes.md"])));
pub static GOAL_PATH: Global = LazyLock::new(|| RwLock::new(os_path_join(&[&gv(&WORKSPACE_NOTES_DIR), "goal.md"])));
// Comment (decision): the Rust program has no __file__; SELF_PATH is the running executable, and LLM_HARNESS_SELF (when set) names the file callers run instead, so workflow_commands.txt is found beside the install
pub static SELF_PATH: LazyLock<String> = LazyLock::new(|| {
    std::env::var("LLM_HARNESS_SELF").ok().filter(|s| !s.is_empty()).map(|s| os_path_abspath(&s)).unwrap_or_else(|| {
        let exe = std::env::current_exe().map(|p| os_path_abspath(&p.to_string_lossy())).unwrap_or_default();
        installed_beside(&exe).map_or(exe, |x| x.0)
    })
});

/// The launcher and the code file of the install whose bin folder holds this program: (harness.py, harness_core.py).
// Comment (decision): Windows Terminal starts a desk tab's engine without the launcher's LLM_HARNESS_SELF, so the tab took bin/ for the install: its code stamp never matched the chat's, every script called the tab older and could not open one (2026-12-22)
fn installed_beside(exe: &str) -> Option<(String, String)> {
    let bin = os_path_dirname(exe);
    if std::path::Path::new(&bin).file_name()? != "bin" {
        return None;
    }
    let dir = os_path_dirname(&bin);
    let (launcher, core) = (os_path_join(&[&dir, "harness.py"]), os_path_join(&[&dir, "harness_core.py"]));
    let is_file = |p: &str| std::path::Path::new(p).is_file();
    if is_file(&launcher) {
        return Some((launcher.clone(), if is_file(&core) { core } else { launcher }));
    }
    // Comment (decision): an install without harness.py is told by the rules file beside bin; the launcher's name still stands for the install folder, and the program is its own code file
    is_file(&os_path_join(&[&dir, "workflow_commands.txt"])).then(|| (launcher, exe.to_string()))
}

#[cfg(test)]
#[test]
fn an_installed_engine_names_its_launcher() {
    let d = std::env::temp_dir().join(format!("harness-beside-{}", std::process::id()));
    crate::storage::make_dirs(d.join("bin")).unwrap();
    let exe = d.join("bin").join("llm_harness_engine").to_string_lossy().into_owned();
    assert_eq!(installed_beside(&exe), None, "no launcher beside bin");
    let (launcher, core) = (d.join("harness.py"), d.join("harness_core.py"));
    std::fs::write(d.join("workflow_commands.txt"), "").unwrap();
    assert_eq!(installed_beside(&exe), Some((launcher.to_string_lossy().into_owned(), exe.clone())), "an install without harness.py is one by its rules file");
    std::fs::write(&launcher, "").unwrap();
    std::fs::write(&core, "").unwrap();
    assert_eq!(installed_beside(&exe), Some((launcher.to_string_lossy().into_owned(), core.to_string_lossy().into_owned())));
    assert_eq!(installed_beside(&d.join("debug").join("llm_harness_engine").to_string_lossy()), None, "a development build is no install");
    let _ = std::fs::remove_dir_all(&d);
}
pub static SELF_DIR: LazyLock<String> = LazyLock::new(|| os_path_dirname(&SELF_PATH));
// Comment (decision): installed, harness.py is the launcher (harness_launcher.py), which runs this code from harness_core.py in its own globals and names that file in HARNESS_CODE; SELF_PATH stays the file every caller runs, and CODE_PATH is the file holding this code, which install comparisons and the self-edit backup read
// Comment (decision): the launcher that starts this engine sets LLM_HARNESS_CODE to the installed harness_core.py, as it hands Python HARNESS_CODE, so the install check compares the checkout's harness.py with that file and not with the launcher
pub static CODE_PATH: LazyLock<String> = LazyLock::new(|| {
    let set = |k: &str| std::env::var(k).ok().filter(|s| !s.is_empty());
    if let Some(s) = set("LLM_HARNESS_CODE") {
        return os_path_abspath(&s);
    }
    let exe = std::env::current_exe().map(|p| os_path_abspath(&p.to_string_lossy())).unwrap_or_default();
    installed_beside(&exe).filter(|_| set("LLM_HARNESS_SELF").is_none()).map_or_else(|| SELF_PATH.clone(), |x| x.1)
});
// Comment (decision): a development build runs from rust/target/<profile>/, where no workflow_commands.txt or knowledge folder sits beside it, so the run printed no standing rules and the test suites failed on that alone; up to three folders up, the first that holds workflow_commands.txt (the repository root) is taken, so a dev build reads the repository's rules as harness.py run from the repository does; an install keeps both beside the executable, which is checked first
pub static RULES_DIR: LazyLock<String> = LazyLock::new(|| {
    let mut d = std::path::PathBuf::from(&*SELF_DIR);
    for _ in 0..4 {
        if d.join("workflow_commands.txt").is_file() {
            return d.to_string_lossy().into_owned();
        }
        if !d.pop() {
            break;
        }
    }
    SELF_DIR.clone()
});
pub static RULES_PATH: LazyLock<String> = LazyLock::new(|| os_path_join(&[&RULES_DIR, "workflow_commands.txt"]));
pub const TREE_MASTER: &str = "docs/trees/tree_master.txt";
pub const MAX_HISTORY: usize = 50;
pub const PROBE_CAP: usize = 500;
pub const XREF_CAP: usize = 80;
pub const LIST_CAP: usize = 400;
pub const GREP_CAP: usize = 150;
pub const RUN_HEAD: usize = 40;
pub const RUN_TAIL: usize = 120;
pub const RUN_TIMEOUT: u64 = 300;
pub const SKIP_DIRS: &[&str] = &[".git", crate::storage::NEW_DIR, crate::storage::OLD_DIR, "venv", ".venv", "node_modules", "__pycache__", "dist", "build", "target", ".next"];
pub const BT3: &str = "```";
// Comment (constraint): spelled in pieces, as harness.py does, so a harness payload carrying this source never decodes the token itself
pub const SENT_BT3: &str = concat!("@@", "BT3", "@@");
// Comment (decision): a Gemini chat left the harness to write a file holding a PowerShell here-string, whose closing quote-at line ends the script's own here-string (2026-12-10); this token stands for that closing pair and is decoded like the backticks
pub const SENT_HSEND: &str = concat!("@@", "HSEND", "@@");
pub const T_MID: &str = "\u{251c}\u{2500}\u{2500} ";
pub const T_END: &str = "\u{2514}\u{2500}\u{2500} ";
pub const T_BAR: &str = "\u{2502}";
pub const OLD_M: &str = "=== OLD ===";
pub const NEW_M: &str = "=== NEW ===";
pub const END_M: &str = "=== END ===";
pub const TXT_OLD: &str = "=== OLD ===";
pub const TXT_NEW: &str = "=== NEW ===";
pub const TXT_END: &str = "=== END ===";
pub const LINE_M: &str = "=== LINE EDITS ===";
// Comment (decision): a line of its own inside OLD that stands for every line between the ones around it, so a long block is deleted or moved without reciting it; a bare '...' would clash with Python's ellipsis lines in stubs
pub const ELIDE_M: &str = "=== ... ===";
// Comment (decision): uniform === markers avoid ---/+++ left-right typos; keep legacy markers and +++ ... --- typos accepted so existing sessions never break mid-flight
pub const OLD_MS: &[&str] = &[OLD_M, "--- [OLD CODE] ---", "=== [OLD CODE] ==="];
pub const NEW_MS: &[&str] = &[NEW_M, "+++ [NEW CODE] +++", "+++ [NEW CODE] ---", "=== [NEW CODE] ==="];
pub const LINE_MS: &[&str] = &[LINE_M, "+++ [LINE EDITS] +++", "+++ [LINE EDITS] ---", "=== [LINE EDITS] ==="];
pub const END_MS: &[&str] = &[END_M, "=== [END HUNK] ==="];
pub const TXT_OLD_MS: &[&str] = &[TXT_OLD, "--- [OLD TEXT] ---", "=== [OLD TEXT] ==="];
pub const TXT_NEW_MS: &[&str] = &[TXT_NEW, "+++ [NEW TEXT] +++", "+++ [NEW TEXT] ---", "=== [NEW TEXT] ==="];
pub const TXT_END_MS: &[&str] = &[TXT_END, "=== [END TEXT] ==="];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_paths() {
        let s = super::super::pyos::SEP;
        assert_eq!(gv(&STATE_PATH), format!(".git{s}llm_harness{s}state.json"));
        assert_eq!(gv(&GOAL_PATH), format!("{}{s}goal.md", crate::storage::project_dir_name(std::path::Path::new("."))));
        assert_eq!(T_END.chars().count(), 4);
    }
}

// Comment: harness.py L5498; reassigned by apply_clone_role (r4)
pub static TREE_HASHES_PATH: Global = LazyLock::new(|| RwLock::new(os_path_join(&[crate::storage::project_dir_name(std::path::Path::new(".")), "tree_hashes.json"])));
