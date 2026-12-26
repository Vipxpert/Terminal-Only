// /llm_harness/rust/crates/harness-core/src/maintenance.rs
//! User-only backup, restore, project-state reset, and harness-state reset.

use crate::storage::{self, is_ours, make_dirs, own_state_dir, shared_state_dir, MEMORY_DIRS};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const HARNESS_CONFIG_FILES: &[&str] = &[
    "trust.json",
    "pace.json",
    "projects.json",
    "peers.json",
    "experimental_context.json",
    "session_surgery.json",
];

const HARNESS_RESET_FILES: &[&str] = &[
    "trust.json",
    "pace.json",
    "projects.json",
    "peers.json",
    "user_runs.json",
    "user_messages.json",
    "peer_messages.json",
];

const HARNESS_RESET_DIRS: &[&str] = &["desk", "runs", "install_copy"];

pub fn now_stamp() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    format!("{secs}")
}

pub fn harness_home_dir() -> PathBuf {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".llm_harness")
}

pub fn default_backups_dir() -> PathBuf {
    harness_home_dir().join(".backups")
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<usize, String> {
    if !src.is_dir() {
        return Ok(0);
    }
    make_dirs(dst).map_err(|e| format!("create {}: {e}", dst.display()))?;
    let mut copied = 0usize;
    let rd = fs::read_dir(src).map_err(|e| format!("read {}: {e}", src.display()))?;
    for entry in rd.flatten() {
        let p = entry.path();
        let name = entry.file_name();
        let s = name.to_string_lossy();
        if s == ".backups" || s == "bin" {
            continue;
        }
        let target = dst.join(&name);
        let ft = match entry.file_type() {
            Ok(t) => t,
            Err(_) => continue,
        };
        if ft.is_dir() {
            copied += copy_dir_recursive(&p, &target)?;
        } else if ft.is_file() {
            fs::copy(&p, &target).map_err(|e| format!("copy {} -> {}: {e}", p.display(), target.display()))?;
            copied += 1;
        }
    }
    Ok(copied)
}

fn project_memory_dir(ws: &Path) -> Option<(String, PathBuf)> {
    for name in MEMORY_DIRS {
        let p = ws.join(name);
        if p.is_dir() && (name == storage::NEW_DIR || is_ours(&p)) {
            return Some((name.to_string(), p));
        }
    }
    None
}

/// Snapshot a project's memory folder (.terminal-only/.llm_harness) and local runtime state into `backups_dir`.
pub fn backup_project(ws: &Path, backups_dir: &Path, stamp: &str) -> Result<PathBuf, String> {
    let abs = std::path::absolute(ws).unwrap_or_else(|_| ws.to_path_buf());
    let proj_name = abs.file_name().and_then(|n| n.to_str()).unwrap_or("project");
    let safe_name: String = proj_name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    let dst = backups_dir.join(format!("project-{safe_name}-{stamp}"));
    make_dirs(&dst).map_err(|e| format!("create backup dir: {e}"))?;
    let mem = project_memory_dir(&abs);
    let mem_name = mem.as_ref().map(|(n, _)| n.clone()).unwrap_or_default();
    if let Some((_, ref mem_path)) = mem {
        copy_dir_recursive(mem_path, &dst.join("memory"))?;
    }
    let state = own_state_dir(&abs);
    if state.is_dir() {
        copy_dir_recursive(&state, &dst.join("state"))?;
    }
    let manifest = json!({
        "kind": "project",
        "workspace": abs.to_string_lossy(),
        "stamp": stamp,
        "memory_dir": mem_name,
        "state_dir": state.to_string_lossy(),
    });
    fs::write(dst.join("manifest.json"), serde_json::to_string_pretty(&manifest).unwrap_or_default())
        .map_err(|e| format!("write manifest.json: {e}"))?;
    Ok(dst)
}

/// Snapshot global harness settings and knowledge library from `home_dir` into `backups_dir`.
pub fn backup_harness(home_dir: &Path, backups_dir: &Path, stamp: &str) -> Result<PathBuf, String> {
    let dst = backups_dir.join(format!("harness-{stamp}"));
    make_dirs(&dst).map_err(|e| format!("create backup dir: {e}"))?;
    for f in HARNESS_CONFIG_FILES {
        let src = home_dir.join(f);
        if src.is_file() {
            fs::copy(&src, dst.join(f)).map_err(|e| format!("copy {f}: {e}"))?;
        }
    }
    let kb = home_dir.join("knowledge");
    if kb.is_dir() {
        copy_dir_recursive(&kb, &dst.join("knowledge"))?;
    }
    let manifest = json!({
        "kind": "harness",
        "home_dir": home_dir.to_string_lossy(),
        "stamp": stamp,
    });
    fs::write(dst.join("manifest.json"), serde_json::to_string_pretty(&manifest).unwrap_or_default())
        .map_err(|e| format!("write manifest.json: {e}"))?;
    Ok(dst)
}

/// Restore a backup directory created by `backup_project` or `backup_harness`.
pub fn restore_backup(backup_dir: &Path) -> Result<String, String> {
    let raw = fs::read_to_string(backup_dir.join("manifest.json"))
        .map_err(|e| format!("read manifest.json in {}: {e}", backup_dir.display()))?;
    let m: Value = serde_json::from_str(&raw).map_err(|e| format!("parse manifest.json: {e}"))?;
    match m.get("kind").and_then(Value::as_str).unwrap_or("") {
        "project" => {
            let ws = PathBuf::from(m.get("workspace").and_then(Value::as_str).unwrap_or(""));
            if ws.as_os_str().is_empty() {
                return Err("manifest missing workspace".into());
            }
            let mem_name = m.get("memory_dir").and_then(Value::as_str).unwrap_or("");
            let mem_src = backup_dir.join("memory");
            if mem_src.is_dir() && !mem_name.is_empty() {
                copy_dir_recursive(&mem_src, &ws.join(mem_name))?;
            }
            let state_dst = PathBuf::from(m.get("state_dir").and_then(Value::as_str).unwrap_or(""));
            let state_src = backup_dir.join("state");
            if state_src.is_dir() && !state_dst.as_os_str().is_empty() {
                copy_dir_recursive(&state_src, &state_dst)?;
            }
            Ok(format!("restored project backup to {}", ws.display()))
        }
        "harness" => {
            let home = PathBuf::from(m.get("home_dir").and_then(Value::as_str).unwrap_or(""));
            if home.as_os_str().is_empty() {
                return Err("manifest missing home_dir".into());
            }
            make_dirs(&home).map_err(|e| format!("create {}: {e}", home.display()))?;
            for f in HARNESS_CONFIG_FILES {
                let src = backup_dir.join(f);
                if src.is_file() {
                    fs::copy(&src, home.join(f)).map_err(|e| format!("restore {f}: {e}"))?;
                }
            }
            let kb_src = backup_dir.join("knowledge");
            if kb_src.is_dir() {
                copy_dir_recursive(&kb_src, &home.join("knowledge"))?;
            }
            Ok(format!("restored harness backup to {}", home.display()))
        }
        other => Err(format!("unknown backup kind '{other}'")),
    }
}

/// Reset a project's runtime state (`full=false`, keeping `.terminal-only/`) or full project state (`full=true`), backing up first.
pub fn reset_project(ws: &Path, backups_dir: &Path, full: bool, stamp: &str) -> Result<(PathBuf, Vec<String>), String> {
    let abs = std::path::absolute(ws).unwrap_or_else(|_| ws.to_path_buf());
    let backup = backup_project(&abs, backups_dir, stamp)?;
    let mut removed = Vec::new();
    let own = own_state_dir(&abs);
    if own.is_dir() {
        fs::remove_dir_all(&own).map_err(|e| format!("remove {}: {e}", own.display()))?;
        removed.push(own.to_string_lossy().into_owned());
    }
    let shared = shared_state_dir(&abs);
    if full && shared != own && shared.is_dir() {
        fs::remove_dir_all(&shared).map_err(|e| format!("remove {}: {e}", shared.display()))?;
        removed.push(shared.to_string_lossy().into_owned());
    }
    if full {
        if let Some((_, mem_path)) = project_memory_dir(&abs) {
            fs::remove_dir_all(&mem_path).map_err(|e| format!("remove {}: {e}", mem_path.display()))?;
            removed.push(mem_path.to_string_lossy().into_owned());
        }
    }
    Ok((backup, removed))
}

/// Reset global harness runtime state in `home_dir` while keeping binaries, rules, playbooks, and knowledge; backs up first.
pub fn reset_harness(home_dir: &Path, backups_dir: &Path, stamp: &str) -> Result<(PathBuf, Vec<String>), String> {
    let backup = backup_harness(home_dir, backups_dir, stamp)?;
    let mut removed = Vec::new();
    for f in HARNESS_RESET_FILES {
        let p = home_dir.join(f);
        if p.is_file() {
            fs::remove_file(&p).map_err(|e| format!("remove {}: {e}", p.display()))?;
            removed.push(p.to_string_lossy().into_owned());
        }
    }
    for d in HARNESS_RESET_DIRS {
        let p = home_dir.join(d);
        if p.is_dir() {
            fs::remove_dir_all(&p).map_err(|e| format!("remove {}: {e}", p.display()))?;
            removed.push(p.to_string_lossy().into_owned());
        }
    }
    Ok((backup, removed))
}

/// CLI handler: `--backup [project|harness|all]`
pub fn backup_cli() -> Result<i32, String> {
    let argv = crate::engine::r2::pyutil::sys_argv();
    let mode = argv.iter().position(|a| a == "--backup").and_then(|i| argv.get(i + 1)).filter(|s| !s.starts_with('-')).map(|s| s.to_lowercase()).unwrap_or_else(|| "all".into());
    let stamp = now_stamp();
    let backups = default_backups_dir();
    let ws = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    match mode.as_str() {
        "project" => {
            let p = backup_project(&ws, &backups, &stamp)?;
            println!("  [BACKUP] project saved to {}", p.display());
        }
        "harness" => {
            let p = backup_harness(&harness_home_dir(), &backups, &stamp)?;
            println!("  [BACKUP] harness settings saved to {}", p.display());
        }
        "all" => {
            let p1 = backup_project(&ws, &backups, &stamp)?;
            let p2 = backup_harness(&harness_home_dir(), &backups, &stamp)?;
            println!("  [BACKUP] project saved to {}", p1.display());
            println!("  [BACKUP] harness settings saved to {}", p2.display());
        }
        other => {
            println!("Usage: --backup [project|harness|all] (got '{other}')");
            return Ok(1);
        }
    }
    Ok(0)
}

/// CLI handler: `--restore <backup-dir>`
pub fn restore_cli() -> Result<i32, String> {
    let argv = crate::engine::r2::pyutil::sys_argv();
    let dir = argv.iter().position(|a| a == "--restore").and_then(|i| argv.get(i + 1)).cloned().unwrap_or_default();
    if dir.is_empty() {
        println!("Usage: --restore <backup-folder>");
        return Ok(1);
    }
    let msg = restore_backup(Path::new(&dir))?;
    println!("  [RESTORED] {msg}");
    Ok(0)
}

/// CLI handler: `--reset-project [runtime|all] [--yes]`
pub fn reset_project_cli() -> Result<i32, String> {
    let argv = crate::engine::r2::pyutil::sys_argv();
    let yes = argv.iter().any(|a| a == "--yes" || a == "-y");
    let mode = argv.iter().position(|a| a == "--reset-project").and_then(|i| argv.get(i + 1)).filter(|s| !s.starts_with('-')).map(|s| s.to_lowercase()).unwrap_or_else(|| "runtime".into());
    let full = match mode.as_str() {
        "runtime" => false,
        "all" => true,
        other => {
            println!("Usage: --reset-project [runtime|all] [--yes] (got '{other}')");
            return Ok(1);
        }
    };
    let ws = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    if !yes {
        let what = if full { "runtime state AND .terminal-only/ project memory" } else { "local runtime state (sessions, locks, desk queue; keeps .terminal-only/)" };
        let prompt = format!("  Reset {what} for {}? A backup will be saved first. [y/N]: ", ws.display());
        if crate::engine::r1::journal::ask_console(&prompt, true).as_deref() != Some("y") {
            println!("  [CANCELLED] nothing changed.");
            return Ok(0);
        }
    }
    let (backup, removed) = reset_project(&ws, &default_backups_dir(), full, &now_stamp())?;
    println!("  [BACKUP] saved to {}", backup.display());
    println!("  [RESET PROJECT] removed {} path(s){}", removed.len(), if removed.is_empty() { String::new() } else { format!(": {}", removed.join(", ")) });
    Ok(0)
}

/// CLI handler: `--reset-harness [--yes]`
pub fn reset_harness_cli() -> Result<i32, String> {
    let argv = crate::engine::r2::pyutil::sys_argv();
    let yes = argv.iter().any(|a| a == "--yes" || a == "-y");
    let home = harness_home_dir();
    if !yes {
        let prompt = format!("  Reset global harness runtime state in {} (keeps binaries, rules, playbooks, knowledge)? A backup will be saved first. [y/N]: ", home.display());
        if crate::engine::r1::journal::ask_console(&prompt, true).as_deref() != Some("y") {
            println!("  [CANCELLED] nothing changed.");
            return Ok(0);
        }
    }
    let (backup, removed) = reset_harness(&home, &default_backups_dir(), &now_stamp())?;
    println!("  [BACKUP] saved to {}", backup.display());
    println!("  [RESET HARNESS] removed {} item(s)", removed.len());
    Ok(0)
}

/// Remove Terminal-Only hooks from Claude Code, Codex, Antigravity, and OpenCode without touching binaries or projects.
pub fn uninstall_hooks(home_dir: &Path, xdg_config: Option<&Path>) -> Vec<String> {
    let mut notes = Vec::new();
    let py = if cfg!(windows) { "python" } else { "python3" };
    for (label, script) in [
        ("Claude Code", "install_hooks.py"),
        ("Codex", "install_codex_hooks.py"),
        ("Antigravity", "install_antigravity_hooks.py"),
    ] {
        let p = home_dir.join(script);
        if p.is_file() {
            match std::process::Command::new(py).arg(&p).arg("--uninstall").output() {
                Ok(out) if out.status.success() => notes.push(format!("{label}: hooks removed")),
                Ok(out) => notes.push(format!("{label}: uninstall exited {} ({})", out.status.code().unwrap_or(1), String::from_utf8_lossy(&out.stderr).trim())),
                Err(e) => notes.push(format!("{label}: could not run {script} ({e})")),
            }
        }
    }
    let oc_base = xdg_config.map(PathBuf::from).unwrap_or_else(|| {
        std::env::var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                let u = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_else(|_| ".".into());
                PathBuf::from(u).join(".config")
            })
    });
    let oc_idx = oc_base.join("opencode/plugins/terminal-only/index.ts");
    if oc_idx.is_file() {
        let disabled = oc_base.join("opencode/plugins/terminal-only/index.ts.disabled");
        match fs::rename(&oc_idx, &disabled) {
            Ok(_) => notes.push("OpenCode: plugin disabled (index.ts -> index.ts.disabled)".into()),
            Err(e) => notes.push(format!("OpenCode: could not disable plugin ({e})")),
        }
    }
    if notes.is_empty() {
        notes.push("no installed host hooks found".into());
    }
    notes
}

/// Uninstall Terminal-Only globally: disconnect all AI host hooks, save a final settings backup outside `home_dir`, and remove `home_dir`.
/// Never touches any project repository or its `.terminal-only/` / `.git/` project state.
pub fn uninstall_all(home_dir: &Path, backup_parent: &Path, xdg_config: Option<&Path>, stamp: &str) -> Result<(PathBuf, Vec<String>, bool), String> {
    let hook_notes = uninstall_hooks(home_dir, xdg_config);
    let backup = backup_harness(home_dir, backup_parent, stamp)?;
    let mut partial = false;
    if home_dir.is_dir() {
        if fs::remove_dir_all(home_dir).is_err() {
            // On Windows the running executable inside home_dir/bin/ may be locked; remove everything else cleanly.
            partial = true;
            if let Ok(rd) = fs::read_dir(home_dir) {
                for ent in rd.flatten() {
                    let p = ent.path();
                    if p.is_dir() {
                        let _ = fs::remove_dir_all(&p);
                    } else {
                        let _ = fs::remove_file(&p);
                    }
                }
            }
        }
    }
    Ok((backup, hook_notes, partial))
}

/// CLI handler: `--uninstall [hooks|all] [--yes]`
pub fn uninstall_cli() -> Result<i32, String> {
    let argv = crate::engine::r2::pyutil::sys_argv();
    let yes = argv.iter().any(|a| a == "--yes" || a == "-y");
    let mode = argv.iter().position(|a| a == "--uninstall").and_then(|i| argv.get(i + 1)).filter(|s| !s.starts_with('-')).map(|s| s.to_lowercase()).unwrap_or_else(|| "hooks".into());
    let home = harness_home_dir();
    match mode.as_str() {
        "hooks" => {
            if !yes {
                let prompt = "  Disconnect Terminal-Only hooks from Claude Code, Codex, Antigravity and OpenCode (keeps binaries and all project states untouched)? [y/N]: ";
                if crate::engine::r1::journal::ask_console(prompt, true).as_deref() != Some("y") {
                    println!("  [CANCELLED] nothing changed.");
                    return Ok(0);
                }
            }
            for line in uninstall_hooks(&home, None) {
                println!("  [UNINSTALL HOOKS] {line}");
            }
            println!("  Note: Terminal-Only binaries and all project states (.terminal-only/) were NOT touched.");
        }
        "all" => {
            if !yes {
                let prompt = format!("  Uninstall Terminal-Only from {} and disconnect all AI hooks? Your project repositories and their .terminal-only/ project states will NOT be touched. A final settings backup will be saved first. [y/N]: ", home.display());
                if crate::engine::r1::journal::ask_console(&prompt, true).as_deref() != Some("y") {
                    println!("  [CANCELLED] nothing changed.");
                    return Ok(0);
                }
            }
            let backup_parent = std::env::temp_dir().join("terminal-only-uninstall-backups");
            let (bk, notes, partial) = uninstall_all(&home, &backup_parent, None, &now_stamp())?;
            for line in notes {
                println!("  [UNINSTALL HOOKS] {line}");
            }
            println!("  [BACKUP] final harness settings saved to {}", bk.display());
            if partial {
                println!("  [UNINSTALL] removed harness files; close this terminal and delete {} to remove the running binary.", home.display());
            } else {
                println!("  [UNINSTALL] removed {}", home.display());
            }
            println!("  Note: Your project repositories and their .terminal-only/ project states were NOT touched (use --reset-project all inside a project if you want to remove project state too).");
        }
        other => {
            println!("Usage: --uninstall [hooks|all] [--yes] (got '{other}')");
            return Ok(1);
        }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_restore_and_reset_project_round_trip() {
        let base = std::env::temp_dir().join(format!("maint-proj-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let ws = base.join("myproj");
        let backups = base.join("backups");
        make_dirs(&ws.join(".git/llm_harness")).unwrap();
        make_dirs(&ws.join(".terminal-only")).unwrap();
        fs::write(ws.join(".terminal-only/notes.md"), "- [N001] keep me\n").unwrap();
        fs::write(ws.join(".git/llm_harness/sessions.json"), "{\"worker\":{}}\n").unwrap();

        // Runtime reset migrates/clears .git/terminal-only/ and keeps .terminal-only/
        let (bk1, rem1) = reset_project(&ws, &backups, false, "100").unwrap();
        assert!(bk1.join("manifest.json").is_file());
        assert!(!rem1.is_empty());
        assert!(ws.join(".terminal-only/notes.md").is_file());
        assert!(!ws.join(".git/terminal-only").exists() && !ws.join(".git/llm_harness").exists());

        // Restore brings .git/terminal-only/sessions.json back
        restore_backup(&bk1).unwrap();
        assert!(ws.join(".git/terminal-only/sessions.json").is_file());

        // Full reset removes both after backing up
        let (bk2, _) = reset_project(&ws, &backups, true, "200").unwrap();
        assert!(!ws.join(".terminal-only").exists());
        assert!(!ws.join(".git/terminal-only").exists());
        restore_backup(&bk2).unwrap();
        assert_eq!(fs::read_to_string(ws.join(".terminal-only/notes.md")).unwrap(), "- [N001] keep me\n");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn reset_harness_clears_runtime_and_keeps_binaries_and_rules() {
        let base = std::env::temp_dir().join(format!("maint-home-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let home = base.join(".llm_harness");
        let backups = home.join(".backups");
        make_dirs(&home.join("bin")).unwrap();
        make_dirs(&home.join("desk")).unwrap();
        make_dirs(&home.join("knowledge")).unwrap();
        fs::write(home.join("bin/llm_harness.exe"), "bin").unwrap();
        fs::write(home.join("workflow_commands.txt"), "rules").unwrap();
        fs::write(home.join("trust.json"), "{\"x\":1}").unwrap();
        fs::write(home.join("pace.json"), "{\"level\":\"autonomous\"}").unwrap();
        fs::write(home.join("desk/item.json"), "{}").unwrap();
        fs::write(home.join("knowledge/rust.txt"), "kb").unwrap();

        let (bk, rem) = reset_harness(&home, &backups, "300").unwrap();
        assert!(bk.join("trust.json").is_file());
        assert!(!rem.is_empty());
        assert!(home.join("bin/llm_harness.exe").is_file());
        assert!(home.join("workflow_commands.txt").is_file());
        assert!(home.join("knowledge/rust.txt").is_file());
        assert!(!home.join("trust.json").exists());
        assert!(!home.join("desk").exists());

        restore_backup(&bk).unwrap();
        assert_eq!(fs::read_to_string(home.join("trust.json")).unwrap(), "{\"x\":1}");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn uninstall_all_disables_hooks_saves_backup_and_leaves_projects_untouched() {
        let base = std::env::temp_dir().join(format!("maint-uninst-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let home = base.join(".llm_harness");
        let xdg = base.join("xdg");
        let bk_parent = base.join("outside_backups");
        let proj = base.join("my_project");
        make_dirs(&home).unwrap();
        make_dirs(&xdg.join("opencode/plugins/terminal-only")).unwrap();
        make_dirs(&proj.join(".terminal-only")).unwrap();
        fs::write(home.join("pace.json"), "{\"level\":\"autonomous\"}").unwrap();
        fs::write(xdg.join("opencode/plugins/terminal-only/index.ts"), "export default {}").unwrap();
        fs::write(proj.join(".terminal-only/notes.md"), "- [N001] keep").unwrap();

        let (bk, notes, partial) = uninstall_all(&home, &bk_parent, Some(&xdg), "400").unwrap();
        assert!(!partial);
        assert!(notes.iter().any(|n| n.contains("OpenCode: plugin disabled")));
        assert!(!xdg.join("opencode/plugins/terminal-only/index.ts").exists());
        assert!(xdg.join("opencode/plugins/terminal-only/index.ts.disabled").is_file());
        assert!(bk.join("pace.json").is_file());
        assert!(!home.exists());
        assert_eq!(fs::read_to_string(proj.join(".terminal-only/notes.md")).unwrap(), "- [N001] keep");

        let _ = fs::remove_dir_all(&base);
    }
}
