// /llm_harness/rust/crates/harness-cli/src/menu.rs
//! Pure-Rust interactive Terminal CLI menu (`--menu` / `--launch`) with direct
//! browser Web UI launcher (`w`), desk queue watcher (`d`), trust checkpoint review (`t`),
//! static UI export (`e`), zero-Python hook installer (`s`), and native workspace tools (`1`-`6`, `u`).

use crate::native::execute_native;
use harness_core::VERSION;
use harness_desk::updater::{default_install_bin_path, run_self_update};
use harness_rules::kb::search_kb;
use harness_tree::check::check_tree;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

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

/// Run the pure-Rust interactive Terminal CLI menu against arbitrary I/O streams (unit-testable without a TTY).
pub fn run_menu_with_io<R, W, FUi>(
    ws: &Path,
    input: &mut R,
    out: &mut W,
    mut open_ui: FUi,
) -> Result<(), String>
where
    R: BufRead,
    W: Write,
    FUi: FnMut(&Path) -> Result<(), String>,
{
    loop {
        writeln!(out, "\n=== Terminal-Only (llm_harness v{VERSION} | Pure Rust) ===").map_err(|e| e.to_string())?;
        writeln!(out, "  Workspace: {}\n", ws.display()).map_err(|e| e.to_string())?;
        writeln!(out, "  w) Launch Web UI (browser CLI)").map_err(|e| e.to_string())?;
        writeln!(out, "  d) Desk watcher (approve queued agent requests)").map_err(|e| e.to_string())?;
        writeln!(out, "  t) Trust checkpoint status / review").map_err(|e| e.to_string())?;
        writeln!(out, "  m) Team proposal (preview / approve / reject)").map_err(|e| e.to_string())?;
        writeln!(out, "  s) Switch host hooks to native Rust binary (zero-Python)").map_err(|e| e.to_string())?;
        writeln!(out, "  1) Sessions (list active & unclaimed)").map_err(|e| e.to_string())?;
        writeln!(out, "  2) Notes (list workspace notes)").map_err(|e| e.to_string())?;
        writeln!(out, "  3) Check architecture tree").map_err(|e| e.to_string())?;
        writeln!(out, "  4) Search shared knowledge (KB)").map_err(|e| e.to_string())?;
        writeln!(out, "  5) Set session role / lens").map_err(|e| e.to_string())?;
        writeln!(out, "  6) Paste & run @SCRIPT natively").map_err(|e| e.to_string())?;
        writeln!(out, "  e) Export Phase 1 static Web UI bundle").map_err(|e| e.to_string())?;
        writeln!(out, "  u) Update llm_harness binary (GitHub Releases)").map_err(|e| e.to_string())?;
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
                    } else {
                        harness_desk::web::run_desk_script_or_cmd(ws, item)
                    }
                });
                if let Err(e) = res {
                    writeln!(out, "  [DESK ERROR] {e}").map_err(|e| e.to_string())?;
                }
            }
            "t" | "trust" => {
                if let Err(e) = harness_desk::trust::run_trust_review_with_io(ws, input, out) {
                    writeln!(out, "  [TRUST ERROR] {e}").map_err(|e| e.to_string())?;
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
                let st = harness_desk::web::build_ui_state(ws);
                writeln!(out, "=== SESSIONS ({}) ===", st.sessions.len()).map_err(|e| e.to_string())?;
                if st.sessions.is_empty() {
                    writeln!(out, "  (no sessions registered yet)").map_err(|e| e.to_string())?;
                }
                for s in &st.sessions {
                    let sc = if s.scope_paths.is_empty() {
                        "none".to_string()
                    } else {
                        s.scope_paths.join(", ")
                    };
                    writeln!(
                        out,
                        "  {} [{} | {}] | aim: {} | scope: {sc}",
                        s.name,
                        s.roles.join("+"),
                        s.status,
                        if s.aim.is_empty() { &s.brief } else { &s.aim }
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
            "2" => {
                let st = harness_desk::web::build_ui_state(ws);
                writeln!(out, "=== NOTES ({}) ===", st.notes.len()).map_err(|e| e.to_string())?;
                for n in &st.notes {
                    if n.owner.is_empty() {
                        writeln!(out, "  {}: {}", n.id, n.brief).map_err(|e| e.to_string())?;
                    } else {
                        writeln!(out, "  {} ({}): {}", n.id, n.owner, n.brief).map_err(|e| e.to_string())?;
                    }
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
                    match harness_desk::web::set_session_role(ws, &sess, &role) {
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
            "m" | "team" => {
                write!(out, "{}", harness_desk::web::format_team_preview(ws))
                    .map_err(|e| e.to_string())?;
                if let Some(tp) = harness_desk::web::load_team_proposal(ws) {
                    if tp.status == "pending" {
                        let ans = prompt_line(
                            input,
                            out,
                            "Approve (y), Approve + launch worktrees (l), Reject (r), Enter = back: ",
                        )
                        .map_err(|e| e.to_string())?
                        .unwrap_or_default();
                        match ans.to_ascii_lowercase().as_str() {
                            "y" | "yes" | "l" | "launch" => {
                                let spawn = matches!(ans.to_ascii_lowercase().as_str(), "l" | "launch");
                                match harness_desk::web::approve_team_proposal_with_launch(ws, spawn) {
                                    Ok((_, actions)) => writeln!(out, "  [TEAM APPROVED] {}", actions.join("; "))
                                        .map_err(|e| e.to_string())?,
                                    Err(e) => writeln!(out, "  [TEAM ERROR] {e}")
                                        .map_err(|e| e.to_string())?,
                                }
                            }
                            "r" | "reject" => match harness_desk::web::reject_team_proposal(ws) {
                                Ok(_) => writeln!(out, "  [TEAM REJECTED]").map_err(|e| e.to_string())?,
                                Err(e) => writeln!(out, "  [TEAM ERROR] {e}").map_err(|e| e.to_string())?,
                            },
                            _ => {}
                        }
                    }
                }
            }
            "e" | "export" => {
                let dir_in = prompt_line(input, out, "Export directory [ui_dist]: ")
                    .map_err(|e| e.to_string())?
                    .unwrap_or_default();
                let out_dir = if dir_in.is_empty() {
                    ws.join("ui_dist")
                } else {
                    PathBuf::from(dir_in)
                };
                match harness_desk::web::export_static_bundle(ws, &out_dir) {
                    Ok(()) => writeln!(out, "  [EXPORTED] {}", out_dir.display()).map_err(|e| e.to_string())?,
                    Err(e) => writeln!(out, "  [EXPORT ERROR] {e}").map_err(|e| e.to_string())?,
                }
            }
            "u" => match default_install_bin_path().and_then(|dst| {
                run_self_update("Vipxpert/Terminal-Only", &dst, None, false)
            }) {
                Ok(msg) => writeln!(out, "  [UPDATED] {msg}").map_err(|e| e.to_string())?,
                Err(e) => writeln!(out, "  [UPDATE ERROR] {e}").map_err(|e| e.to_string())?,
            },
            "" => {}
            other => {
                writeln!(out, "  unknown choice '{other}' (use w, d, t, s, 1-6, e, u, or q)").map_err(|e| e.to_string())?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Cursor;

    #[test]
    fn menu_dispatches_web_ui_native_sessions_and_trust_status() {
        let dir = std::env::temp_dir().join(format!("harness-menu-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let mut input = Cursor::new(b"w\n1\nt\nq\n".to_vec());
        let mut out = Vec::new();
        let mut ui_called = false;

        run_menu_with_io(&dir, &mut input, &mut out, |_| {
            ui_called = true;
            Ok(())
        })
        .unwrap();

        let text = String::from_utf8(out).unwrap();
        assert!(ui_called, "w should invoke Web UI launcher");
        assert!(text.contains("w) Launch Web UI (browser CLI)"));
        assert!(text.contains("=== SESSIONS (0) ==="));
        assert!(text.contains("No active trust checkpoint."));
        assert!(!text.contains("harness.py"), "legacy Python menu item must be removed");
        let _ = fs::remove_dir_all(&dir);
    }
}
