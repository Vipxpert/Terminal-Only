// /llm_harness/rust/crates/harness-core/src/engine/r1/checks.rs
//! harness.py L815-901 (Stage: Syntax checks and rollback): restore a pre-image, run an external tool, and syntax-check
//! the files a script changed.

use super::io::{norm_nl, read_bytes, read_text, sha_of, write_bytes};
use super::odict::ODict;
use super::pyos::*;
use super::stubs::{print, run_project_checks};
use std::collections::{HashMap, HashSet};
use std::process::Command;

/// pre[rel]: the file's bytes before the script (None when it did not exist) and its permission bits.
#[derive(Clone, Debug, Default)]
pub struct PreImage {
    pub raw: Option<Vec<u8>>,
    pub mode: Option<u32>,
}

pub fn restore_pre(rel: &str, raw: Option<&[u8]>, mode: Option<u32>) {
    let Some(raw) = raw else {
        if os_path_isfile(rel) {
            let _ = std::fs::remove_file(rel);
        }
        return;
    };
    write_bytes(rel, raw).unwrap_or_else(|e| panic!("OSError: {}", e));
    #[cfg(unix)]
    if let Some(m) = mode {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(rel, std::fs::Permissions::from_mode(m));
    }
    #[cfg(not(unix))]
    let _ = mode;
}

/// Run an external tool; returncode None means the tool is not installed. Output is text as Python's text mode reads it (UTF-8 with replacement, universal newlines).
pub fn run_tool(args: &[&str], cwd: Option<&str>) -> (Option<i32>, String, String) {
    let mut c = Command::new(args[0]);
    c.args(&args[1..]);
    if let Some(d) = cwd {
        c.current_dir(d);
    }
    match c.output() {
        Ok(o) => {
            #[cfg(unix)]
            let code = {
                use std::os::unix::process::ExitStatusExt;
                o.status.code().or_else(|| o.status.signal().map(|s| -s)).unwrap_or(-1)
            };
            #[cfg(not(unix))]
            let code = o.status.code().unwrap_or(-1);
            (Some(code), norm_nl(&String::from_utf8_lossy(&o.stdout)), norm_nl(&String::from_utf8_lossy(&o.stderr)))
        }
        Err(_) => (None, String::new(), String::new()),
    }
}

// Comment (decision): harness.py compiles a changed .py file with its own interpreter; the Rust program asks the python on PATH to do the same compile, and says UNCHECKED when there is none
const PY_COMPILE: &str = "import sys, warnings\nwarnings.simplefilter('ignore')\ntry:\n    compile(open(sys.argv[1], 'rb').read(), sys.argv[1], 'exec', dont_inherit=True)\nexcept Exception as e:\n    sys.stdout.write(str(e))\n    sys.exit(1)\n";

fn first_line_or(s: &str, dflt: &str) -> String {
    s.trim().lines().next().unwrap_or(dflt).to_string()
}

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// True for Microsoft Store App Execution Alias stubs under WindowsApps.
pub fn is_win_store_python_stub(path: &str) -> bool {
    let low = path.replace('\\', "/").to_lowercase();
    low.contains("/windowsapps/")
}

/// Locate a real Python interpreter for syntax checks, skipping Windows Store alias stubs.
pub fn find_syntax_python() -> Option<String> {
    let names = if cfg!(windows) { ["python", "python3"] } else { ["python3", "python"] };
    for name in names {
        if let Some(p) = super::super::common::which(name) {
            if !cfg!(windows) || !is_win_store_python_stub(&p) {
                return Some(p);
            }
        }
    }
    None
}

/// Syntax-check changed files; restore the pre-image on Python or gofmt syntax errors. -> ({rel: status}, rolled_back)
pub fn check_files(changed: &[String], pre: &HashMap<String, PreImage>) -> (ODict<String>, HashSet<String>) {
    let (mut status, mut rolled) = (ODict::new(), HashSet::new());
    let restore = |rel: &str| {
        let p = pre.get(rel).cloned().unwrap_or_default();
        restore_pre(rel, p.raw.as_deref(), p.mode);
    };
    for rel in changed {
        if !os_path_isfile(rel) {
            status.insert(rel, "DELETED".to_string());
            continue;
        }
        if rel.ends_with(".py") {
            let Some(py) = find_syntax_python() else {
                status.insert(rel, "UNCHECKED (python not found)".to_string());
                continue;
            };
            let (rc, out, err) = run_tool(&[&py, "-c", PY_COMPILE, rel], None);
            if rc == Some(0) {
                status.insert(rel, "PASS".to_string());
            } else if rc.is_none() || rc == Some(9009) {
                // Comment (workaround): Windows App Execution Alias stubs (python3.exe) exit 9009 with empty stdout; never roll back valid Python files for a missing interpreter
                status.insert(rel, "UNCHECKED (python not found)".to_string());
            } else {
                restore(rel);
                rolled.insert(rel.clone());
                let raw = if !out.trim().is_empty() { &out } else { &err };
                let msg = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                status.insert(rel, format!("SYNTAX ERROR -> restored ({})", cut(&msg, 160)));
            }
        } else if rel.ends_with(".go") {
            let before = sha_of(rel);
            let (rc, out, err) = run_tool(&["gofmt", "-e", "-w", rel], None);
            match rc {
                None => status.insert(rel, "UNCHECKED (gofmt not found)".to_string()),
                Some(c) if c != 0 => {
                    let msg = first_line_or(if err.is_empty() { &out } else { &err }, "syntax error");
                    restore(rel);
                    rolled.insert(rel.clone());
                    status.insert(rel, format!("GOFMT ERROR -> restored ({})", cut(&msg, 160)));
                }
                _ if sha_of(rel) != before => {
                    // Comment (invariant): re-log formatted bytes in writes.log so concurrent @RUN scope checks recognize gofmt's rewrite as a harness write
                    if let Ok(formatted) = std::fs::read(rel) {
                        super::io::log_harness_write(rel, &formatted);
                    }
                    status.insert(rel, "PASS (formatted by gofmt, e.g. spaces from the chat turned back into tabs)".to_string());
                }
                _ => status.insert(rel, "PASS".to_string()),
            }
        } else if rel.ends_with(".json") {
            // Comment (constraint): the message is serde_json's, not json.loads' ("Expecting value: line 1 column 1 (char 0)")
            match read_text(rel).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).map_err(|e| e.to_string())) {
                Ok(_) => status.insert(rel, "PASS".to_string()),
                Err(e) => status.insert(rel, format!("WARN_JSON ({})", cut(&e, 120))),
            }
        } else {
            status.insert(rel, "UNCHECKED".to_string());
        }
    }
    let _ = read_bytes;
    let go_files: Vec<&String> = changed.iter().filter(|f| f.ends_with(".go") && os_path_isfile(f) && !rolled.contains(*f)).collect();
    let mut mod_dir: Option<String> = None;
    for gf in &go_files {
        let mut d = os_path_dirname(&os_path_abspath(gf));
        while !d.is_empty() && d != os_path_dirname(&d) && mod_dir.is_none() {
            if os_path_isfile(&os_path_join(&[&d, "go.mod"])) {
                mod_dir = Some(d.clone());
            }
            d = os_path_dirname(&d);
        }
    }
    if let Some(md) = mod_dir {
        let (rc, out, err) = run_tool(&["go", "build", "./..."], Some(&md));
        match rc {
            None => {
                for gf in &go_files {
                    if let Some(s) = status.get_mut(gf) {
                        s.push_str(" | build UNCHECKED (go not found)");
                    }
                }
            }
            Some(c) if c != 0 => {
                let err_txt = (if err.is_empty() { &out } else { &err }).trim().to_string();
                for gf in &go_files {
                    status.insert(gf, format!("BUILD_PENDING ({})", cut(&first_line_or(&err_txt, "error"), 160)));
                }
                print(&format!("\n=== COMPILER DIAGNOSTICS ===\n{}", err_txt));
            }
            _ => {}
        }
    }
    // Comment: r2's run_project_checks keeps the status as a JSON object; its entries come back into the ordered status
    let mut sv = serde_json::Value::Object(status.iter().map(|(k, v)| (k.clone(), serde_json::Value::String(v.clone()))).collect());
    let rl: Vec<String> = rolled.iter().cloned().collect();
    run_project_checks(changed, &mut sv, &rl);
    if let Some(o) = sv.as_object() {
        for (k, v) in o {
            if let Some(s) = v.as_str() {
                status.insert(k, s.to_string());
            }
        }
    }
    (status, rolled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools() {
        assert_eq!(run_tool(&["no-such-tool-xyz"], None).0, None);
        let (rc, out, _) = run_tool(&["sh", "-c", "printf 'a\\r\\nb'; exit 3"], None);
        if cfg!(unix) {
            assert_eq!((rc, out.as_str()), (Some(3), "a\nb"));
        }
        assert!(is_win_store_python_stub(r"C:\Users\Admin\AppData\Local\Microsoft\WindowsApps\python3.exe"));
        assert!(!is_win_store_python_stub(r"C:\Python312\python.exe"));
        assert!(!is_win_store_python_stub("/usr/bin/python3"));
    }
}
