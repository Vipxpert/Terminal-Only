// /llm_harness/rust/crates/harness-cli/src/menu.rs
//! Native Rust interactive Terminal CLI menu (`--menu` / `--launch`) with a direct
//! option to launch the browser Web UI (`w`), native Rust CLI commands (`1`-`7`, `u`),
//! and legacy Python menu fallback (`l`).

use crate::native::execute_native;
use harness_core::VERSION;
use harness_desk::updater::{default_install_bin_path, run_self_update};
use harness_git::scope::SessionRegistry;
use harness_rules::kb::search_kb;
use harness_rules::notes::parse_notes;
use harness_tree::check::check_tree;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::Path;

fn prompt_line<R: BufRead, W: Write>(input: &mut R, out: &mut W, label: &str) -> io::Result<Option<String>> {
    write!(out, "{label}")?;
    out.flush()?;
    let mut line = String::new();
    let n = input.read_line(&mut line)?;
    if n == 0 {
        return Ok(None);
    }
    Ok(Some(line.trim().to_string()))
}

/// Run the interactive Terminal CLI menu against arbitrary I/O streams (unit-testable without a TTY).
pub fn run_menu_with_io<R, W, FUi, FLegacy>(
    ws: &Path,
    input: &mut R,
    out: &mut W,
    mut open_ui: FUi,
    mut open_legacy: FLegacy,
) -> Result<(), String>
where
    R: BufRead,
    W: Write,
    FUi: FnMut(&Path) -> Result<(), String>,
    FLegacy: FnMut(&Path) -> Result<(), String>,
{
    loop {
        writeln!(out, "\n=== Terminal-Only (llm_harness v{VERSION} | Rust) ===").map_err(|e| e.to_string())?;
        writeln!(out, "  Workspace: {}\n", ws.display()).map_err(|e| e.to_string())?;
        writeln!(out, "  w) Launch Web UI (browser CLI)").map_err(|e| e.to_string())?;
        writeln!(out, "  d) Desk watcher (approve queued agent requests)").map_err(|e| e.to_string())?;
        writeln!(out, "  s) Switch this project to native Rust hooks (zero-Python)").map_err(|e| e.to_string())?;
        writeln!(out, "  1) Sessions (list active & unclaimed)").map_err(|e| e.to_string())?;
        writeln!(out, "  2) Notes (list workspace notes)").map_err(|e| e.to_string())?;
        writeln!(out, "  3) Check architecture tree").map_err(|e| e.to_string())?;
        writeln!(out, "  4) Search shared knowledge (KB)").map_err(|e| e.to_string())?;
        writeln!(out, "  5) Set session role / lens").map_err(|e| e.to_string())?;
        writeln!(out, "  6) Paste & run @SCRIPT natively").map_err(|e| e.to_string())?;
        writeln!(out, "  u) Update llm_harness binary (GitHub Releases)").map_err(|e| e.to_string())?;
        writeln!(out, "  l) Legacy Terminal CLI menu (harness.py)").map_err(|e| e.to_string())?;
        writeln!(out, "  q) Quit\n").map_err(|e| e.to_string())?;

        let Some(choice) = prompt_line(input, out, "choose: ").map_err(|e| e.to_string())? else {
            return Ok(());
        };
        match choice.to_ascii_lowercase().as_str() {
            "q" | "quit" | "exit" => return Ok(()),
            "w" | "ui" | "web" => {
                if let Err(e) = open_ui(ws) {
                    writeln!(out, "  [UI ERROR] {e}").map_err(|e| e.to_string())?;
                }
            }
            "d" | "desk" => {
                let res = harness_desk::queue::process_pending_desk_with_io(ws, input, out, |item| {
                    if item.command.starts_with("--trust review") {
                        let mut dummy = std::io::Cursor::new(b"k\n".to_vec());
                        let mut buf = Vec::new();
                        harness_desk::trust::run_trust_review_with_io(ws, &mut dummy, &mut buf)?;
                        Ok(0)
                    } else if let Some(cmd) = item.command.strip_prefix("--run ") {
                        let cap = harness_desk::runner::run_shell_capture_with_timeout(
                            cmd,
                            ws,
                            std::time::Duration::from_secs(120),
                        )?;
                        match cap.outcome {
                            harness_desk::runner::RunOutcome::Exited(c) => Ok(c),
                            harness_desk::runner::RunOutcome::TimedOutKilled => Ok(124),
                        }
                    } else {
                        Ok(0)
                    }
                });
                if let Err(e) = res {
                    writeln!(out, "  [DESK ERROR] {e}").map_err(|e| e.to_string())?;
                }
            }
            "s" | "switch" => {
                let bin = std::env::current_exe()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|_| "llm_harness".to_string());
                for agent in ["antigravity", "claude-code"] {
                    match harness_desk::hooks::install_host_hooks(ws, agent, &bin) {
                        Ok(p) => writeln!(out, "  [SWITCHED] {agent} -> {}", p.display()).map_err(|e| e.to_string())?,
                        Err(e) => writeln!(out, "  [SWITCH ERROR] {agent}: {e}").map_err(|e| e.to_string())?,
                    }
                }
            }
            "1" => {
                let sfile = ws.join(".git").join("llm_harness").join("sessions_rs.json");
                let reg = SessionRegistry::load(&sfile);
                writeln!(out, "=== SESSIONS ({}) ===", reg.sessions.len()).map_err(|e| e.to_string())?;
                if reg.sessions.is_empty() {
                    writeln!(out, "  (none registered in Rust registry yet)").map_err(|e| e.to_string())?;
                }
                for (name, rec) in &reg.sessions {
                    let sc = rec
                        .scope
                        .as_ref()
                        .map(|s| s.paths.join(", "))
                        .unwrap_or_else(|| "none".to_string());
                    writeln!(out, "  {name} [{}] | aim: {} | scope: {sc}", rec.roles.join("+"), rec.aim)
                        .map_err(|e| e.to_string())?;
                }
            }
            "2" => {
                let raw = fs::read_to_string(ws.join(".llm_harness").join("notes.md")).unwrap_or_default();
                let notes = parse_notes(&raw);
                writeln!(out, "=== NOTES ({}) ===", notes.len()).map_err(|e| e.to_string())?;
                for n in notes {
                    writeln!(out, "  {} ({}): {}", n.id, n.owner, n.body).map_err(|e| e.to_string())?;
                }
            }
            "3" => match check_tree(ws, "/docs/trees/tree_master.txt") {
                Ok(rep) => {
                    writeln!(
                        out,
                        "=== TREE CHECK (missing: {}, undocumented: {}, non-canonical: {}) ===",
                        rep.missing_on_disk.len(),
                        rep.undocumented.len(),
                        rep.non_canonical_lines
                    )
                    .map_err(|e| e.to_string())?;
                }
                Err(e) => writeln!(out, "  [TREE ERROR] {e}").map_err(|e| e.to_string())?,
            },
            "4" => {
                if let Some(q) = prompt_line(input, out, "KB query: ").map_err(|e| e.to_string())? {
                    match search_kb(&ws.join("knowledge"), &q) {
                        Ok(hits) => {
                            writeln!(out, "=== KB ({} match(es)) ===", hits.len()).map_err(|e| e.to_string())?;
                            for h in hits {
                                writeln!(
                                    out,
                                    "  {} ({}): {}",
                                    h.id,
                                    h.technology,
                                    h.fields.get("fix").map(|s| s.as_str()).unwrap_or("")
                                )
                                .map_err(|e| e.to_string())?;
                            }
                        }
                        Err(e) => writeln!(out, "  [KB ERROR] {e}").map_err(|e| e.to_string())?,
                    }
                }
            }
            "5" => {
                let sess = prompt_line(input, out, "Session name: ").map_err(|e| e.to_string())?.unwrap_or_default();
                let role = prompt_line(input, out, "Role or lens (worker|advisor|leader|ba|architect|qa|pm): ")
                    .map_err(|e| e.to_string())?
                    .unwrap_or_default();
                if !sess.is_empty() && !role.is_empty() {
                    let sfile = ws.join(".git").join("llm_harness").join("sessions_rs.json");
                    let mut reg = SessionRegistry::load(&sfile);
                    match reg.set_role(&sess, &role).and_then(|m| reg.save(&sfile).map(|_| m)) {
                        Ok(m) => writeln!(out, "  [ROLE SET] {m}").map_err(|e| e.to_string())?,
                        Err(e) => writeln!(out, "  [ROLE REFUSED] {e}").map_err(|e| e.to_string())?,
                    }
                }
            }
            "6" => {
                writeln!(out, "Paste @SCRIPT lines and finish with a single line containing END:").map_err(|e| e.to_string())?;
                out.flush().map_err(|e| e.to_string())?;
                let mut buf = String::new();
                loop {
                    let mut line = String::new();
                    let n = input.read_line(&mut line).map_err(|e| e.to_string())?;
                    if n == 0 || line.trim() == "END" {
                        break;
                    }
                    buf.push_str(&line);
                }
                if !buf.trim().is_empty() {
                    match execute_native(&buf, ws) {
                        Ok(res) => writeln!(out, "{res}").map_err(|e| e.to_string())?,
                        Err(e) => writeln!(out, "  [SCRIPT ERROR] {e}").map_err(|e| e.to_string())?,
                    }
                }
            }
            "u" => match default_install_bin_path().and_then(|dst| {
                run_self_update("Vipxpert/Terminal-Only", &dst, None, false)
            }) {
                Ok(msg) => writeln!(out, "  [UPDATED] {msg}").map_err(|e| e.to_string())?,
                Err(e) => writeln!(out, "  [UPDATE ERROR] {e}").map_err(|e| e.to_string())?,
            },
            "l" => {
                if let Err(e) = open_legacy(ws) {
                    writeln!(out, "  [LEGACY MENU ERROR] {e}").map_err(|e| e.to_string())?;
                }
            }
            "" => {}
            other => {
                writeln!(out, "  unknown choice '{other}' (use w, 1-6, u, l, or q)").map_err(|e| e.to_string())?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn menu_dispatches_web_ui_native_sessions_and_legacy_fallback() {
        let dir = std::env::temp_dir().join(format!("harness-menu-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let mut input = Cursor::new(b"w\n1\nl\nq\n".to_vec());
        let mut out = Vec::new();
        let mut ui_called = false;
        let mut legacy_called = false;

        run_menu_with_io(
            &dir,
            &mut input,
            &mut out,
            |_| {
                ui_called = true;
                Ok(())
            },
            |_| {
                legacy_called = true;
                Ok(())
            },
        )
        .unwrap();

        let text = String::from_utf8(out).unwrap();
        assert!(ui_called, "w should invoke Web UI launcher");
        assert!(legacy_called, "l should invoke legacy menu fallback");
        assert!(text.contains("w) Launch Web UI (browser CLI)"));
        assert!(text.contains("=== SESSIONS (0) ==="));
        let _ = fs::remove_dir_all(&dir);
    }
}
