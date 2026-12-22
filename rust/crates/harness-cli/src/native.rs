// /llm_harness/rust/crates/harness-cli/src/native.rs
//! Native Rust `@SCRIPT` execution engine (M1c): executes read-only probes
//! (`@LIST_DIR`, `@LIST_RECURSIVE`, `@FIND`, `@GREP`, `@PROBE`) and file edits
//! (`@FILE`+`@HUNK`, `@NEW_FILE`, `@NEW_FILE from`, `@TEXT_REPLACE`, `@DELETE_FILE`,
//! `@RENAME`) directly without Python.

use harness_core::hunk::{
    apply_line_edits, apply_text_replace, apply_whole_line_hunk, write_atomic,
};
use harness_core::script::{parse_script, Directive, HunkBody};
use harness_core::session::{
    load_portable_sessions, remove_portable_session, resolve_portable_mode, session_owned_by_me,
    write_portable_session, LocalOverrides, PortableSessionManifest, PortableSessionMode,
    ProjectPolicy,
};
use harness_core::VERSION;
use harness_fs::edit::{apply_file_delete, apply_file_rename, apply_new_file_from};
use harness_fs::probe::{
    find_files, grep_files, list_dir, list_recursive, probe_lines, probe_scope, xref_symbol,
};
use harness_desk::queue::{enqueue_item, try_launch_desk_tab, wait_for_inbox};
use harness_desk::runner::{
    run_block_capture_with_timeout, run_in_docker_sandbox, run_shell_capture_with_timeout,
    RunOutcome,
};
use harness_desk::trust::TrustStore;
use harness_desk::terminal::{drain_console_input, run_post_script_copy};
use harness_fs::edit::{
    restore_undo_snapshot, save_undo_snapshot, UndoSnapshot,
};
use harness_git::git::{
    git_commit_paths, git_create_branch, git_current_branch, git_diff_stat, git_log_oneline,
    git_pull_ff, git_status_porcelain,
};
use harness_git::messages::MessageQueue;
use harness_git::scope::{SessionRecord, SessionRegistry};
use harness_git::worktree::{create_trust_worktree, remove_trust_worktree};
use harness_rules::contracts::{Contract, ContractStore};
use harness_rules::footer::{parse_standing_rules, render_footer};
use harness_rules::kb::search_kb;
use harness_rules::layered::LayeredState;
use harness_rules::notes::Note;
use harness_rules::verdicts::VerdictStore;
use harness_tree::check::check_tree;
use harness_tree::parser::{normalize_tree_glyphs, probe_tree};
use harness_tree::symbols::sync_file_symbols;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn resolve_rel(ws: &Path, rel: &str) -> Result<PathBuf, String> {
    let trimmed = rel.trim().trim_start_matches('/');
    if trimmed.is_empty() || trimmed.contains("..") {
        return Err(format!("unsafe relative path: {rel}"));
    }
    Ok(ws.join(trimmed))
}

/// Resolve a `@TREE` target path, defaulting empty, `/`, or `prune` tokens to `/docs/trees/tree_master.txt`.
fn resolve_tree_target(raw: &str) -> &str {
    let t = raw.trim();
    if t.is_empty() || t == "/" || t.eq_ignore_ascii_case("prune") {
        "/docs/trees/tree_master.txt"
    } else {
        t
    }
}

fn git_out(ws: &Path, args: &[&str]) -> String {
    std::process::Command::new("git")
        .arg("-C")
        .arg(ws)
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// Effective `portable_sessions` mode: machine-local state.json over the project's git.json, default on.
fn portable_mode(ws: &Path) -> PortableSessionMode {
    let proj: ProjectPolicy = fs::read_to_string(ws.join(harness_core::storage::project_dir_name(&ws)).join("git.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let loc: LocalOverrides = fs::read_to_string(ws.join(".git").join("llm_harness").join("state.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    resolve_portable_mode(&proj, &loc)
}

/// Who owns a session, as harness.py's session_owner_id: LLM_HARNESS_USER, the pinned account, then git user.email / user.name.
fn portable_owner(ws: &Path) -> String {
    if let Ok(u) = std::env::var("LLM_HARNESS_USER") {
        if !u.trim().is_empty() {
            return u.trim().to_string();
        }
    }
    let proj: ProjectPolicy = fs::read_to_string(ws.join(harness_core::storage::project_dir_name(&ws)).join("git.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if let Some(a) = proj.account.filter(|a| !a.trim().is_empty()) {
        return a.trim().to_string();
    }
    for key in ["user.email", "user.name"] {
        let v = git_out(ws, &["config", key]);
        if !v.is_empty() {
            return v;
        }
    }
    String::new()
}

/// This machine's label for hand-off notices, as harness.py's session_machine_id.
// Comment (constraint): Python takes socket.gethostname() and Windows' COMPUTERNAME may differ from it in case, so machine labels are compared case-insensitively
fn machine_id() -> String {
    for k in ["LLM_HARNESS_MACHINE", "COMPUTERNAME", "HOSTNAME"] {
        if let Ok(v) = std::env::var(k) {
            if !v.trim().is_empty() {
                return v.trim().to_string();
            }
        }
    }
    fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "local".to_string())
}

/// Write `sessions/<name>.json` in the project's memory folder for a session, keeping the owner, brief, creator and link an earlier manifest recorded; Ok(false) when portable sessions are off.
fn export_portable_session(
    ws: &Path,
    name: &str,
    rec: &SessionRecord,
    status: &str,
    brief: Option<&str>,
    created_by: Option<&str>,
) -> Result<bool, String> {
    let prev = load_portable_sessions(ws).ok().and_then(|all| all.get(name).cloned());
    let prev_owner = prev.as_ref().map(|p| p.owner.clone()).unwrap_or_default();
    let created = created_by
        .map(str::to_string)
        .filter(|c| !c.is_empty())
        .or_else(|| prev.as_ref().map(|p| p.created_by.clone()).filter(|c| !c.is_empty()))
        .unwrap_or_else(|| name.to_string());
    let m = PortableSessionManifest {
        name: name.to_string(),
        owner: if prev_owner.trim().is_empty() { portable_owner(ws) } else { prev_owner },
        machine: machine_id(),
        status: status.to_string(),
        aim: rec.aim.clone(),
        brief: brief
            .map(str::to_string)
            .unwrap_or_else(|| prev.as_ref().map(|p| p.brief.clone()).unwrap_or_default()),
        created_by: created,
        role: rec.roles.first().cloned().unwrap_or_default(),
        roles: rec.roles.clone(),
        lens: rec.lens.clone().unwrap_or_default(),
        link: prev.as_ref().map(|p| p.link.clone()).unwrap_or_default(),
        head: git_out(ws, &["rev-parse", "HEAD"]),
        branch: git_current_branch(ws).unwrap_or_default(),
        dirty_files: rec.dirty_files.len(),
        updated_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0),
    };
    write_portable_session(ws, &m, portable_mode(ws)).map_err(|e| format!("portable session write failed: {e}"))
}

/// The first script naming a session another chat or machine left UNCLAIMED takes it over: it joins the local registry, the manifest turns active, and a move between machines is reported with the hand-off's uncommitted files and the commits since.
// Comment (decision): the owner asked whether sessions follow them across machines (2026-12-19); harness.py did, the native runner wrote and read nothing, so a session handed off under Rust was lost on the other machine
fn claim_portable_session(ws: &Path, sessions_file: &Path, name: &str) -> Result<String, String> {
    let Some(m) = load_portable_sessions(ws).ok().and_then(|all| all.get(name).cloned()) else {
        return Ok(String::new());
    };
    if m.status != "unclaimed" || !session_owned_by_me(&m.owner, &portable_owner(ws)) {
        return Ok(String::new());
    }
    let mut reg = SessionRegistry::load(sessions_file);
    let rec = reg
        .sessions
        .entry(name.to_string())
        .or_insert_with(|| SessionRecord {
            aim: m.aim.clone(),
            roles: if m.roles.is_empty() {
                vec!["worker".to_string(), "advisor".to_string()]
            } else {
                m.roles.clone()
            },
            lens: if m.lens.is_empty() { None } else { Some(m.lens.clone()) },
            worker_limit: None,
            scope: None,
            dirty_files: Vec::new(),
        })
        .clone();
    reg.save(sessions_file)?;
    let mut text = format!(
        "=== CLAIMED: this chat now holds session {name}, set up by {} for: {} | brief: {} ===\n",
        if m.created_by.is_empty() { "?" } else { m.created_by.as_str() },
        m.aim,
        m.brief
    );
    if !m.machine.is_empty() && !m.machine.eq_ignore_ascii_case(&machine_id()) {
        let warn = if m.dirty_files > 0 {
            format!(
                " -- WARNING: it had {} uncommitted file(s) on {}; park or commit them there if missing here",
                m.dirty_files, m.machine
            )
        } else {
            String::new()
        };
        text.push_str(&format!(
            "=== MOVED MACHINE: session {name} last ran on {} (owner: {}){warn} ===\n",
            m.machine,
            if m.owner.is_empty() { "unset" } else { m.owner.as_str() }
        ));
        let head = git_out(ws, &["rev-parse", "HEAD"]);
        if !m.head.is_empty() && !head.is_empty() && head != m.head {
            let log = git_out(ws, &["log", "--oneline", "-n", "10", &format!("{}..HEAD", m.head)]);
            if !log.is_empty() {
                let from = if m.branch.is_empty() { &m.head[..7.min(m.head.len())] } else { m.branch.as_str() };
                text.push_str(&format!(
                    "=== SINCE THE HANDOFF ({from} -> {}): ===\n",
                    git_current_branch(ws).unwrap_or_default()
                ));
                for ln in log.lines() {
                    text.push_str(&format!("  {ln}\n"));
                }
            }
        }
    }
    export_portable_session(ws, name, &rec, "active", Some(&m.brief), Some(&m.created_by))?;
    Ok(text)
}

fn next_history_num(history_dir: &Path) -> u64 {
    fs::read_dir(history_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            e.path()
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.parse::<u64>().ok())
        })
        .max()
        .unwrap_or(0)
        + 1
}

fn parse_grep_pattern(raw: &str) -> (String, bool, bool) {
    let s = raw.trim();
    if s.starts_with('/') {
        if let Some(end) = s.rfind('/') {
            if end > 0 {
                let pat = &s[1..end];
                let flags = &s[end + 1..];
                return (pat.to_string(), true, flags.contains('i'));
            }
        }
    }
    (s.to_string(), false, false)
}

/// Execute a parsed `@SCRIPT` payload natively in Rust, writing formatted output to `out`.
pub fn execute_native(payload: &str, default_ws: &Path) -> Result<String, String> {
    let script = parse_script(payload)?;
    let title = script
        .header
        .as_ref()
        .map(|h| format!("[{}: {}]", h.action_letters, h.title))
        .unwrap_or_else(|| "[NATIVE]".to_string());

    let mut ws = default_ws.to_path_buf();
    for d in &script.directives {
        if let Directive::Workspace(p) = d {
            ws = PathBuf::from(p);
        }
    }

    let mut out = String::new();
    out.push_str(&format!("=== llm_harness v{VERSION} (rust) | EXECUTING {title} ===\n"));
    out.push_str(&format!("  Workspace: {}\n", ws.display()));

    let mut current_file: Option<String> = None;
    let mut current_session = String::from("default");
    let mut current_aim = String::new();
    let mut scorecard: Vec<String> = Vec::new();
    let mut undo_files: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut any_run_failed = false;
    let mut wait_msg_ran = false;
    let mut want_full_l1 = false;
    let trash_dir = ws.join(".git").join("llm_harness").join("trash");
    let history_dir = ws.join(".git").join("llm_harness").join("history_rs");
    // Comment (decision): owner 2026-12-19: one session state for both harnesses, so Rust works on the live sessions.json (SessionRegistry::save merges under Python's state.lock); sessions_rs.json is no longer read
    let sessions_file = ws.join(".git").join("llm_harness").join("sessions.json");
    let messages_file = ws.join(".git").join("llm_harness").join("messages_rs.json");
    let contracts_file = ws.join(harness_core::storage::project_dir_name(&ws)).join("contracts_rs.json");
    let verdicts_file = ws.join(harness_core::storage::project_dir_name(&ws)).join("verdicts_rs.json");
    let layered_file = ws.join(".git").join("llm_harness").join("layered_rs.json");

    // Comment (order): persist `<num>.script` before running directives so a mid-script
    // `@HUNK` mismatch or refusal can still be replayed via `@REDO <num>`.
    let is_redo_only = script
        .directives
        .iter()
        .any(|d| matches!(d, Directive::Redo { .. }));
    let script_num = next_history_num(&history_dir);
    if !is_redo_only {
        let _ = write_atomic(&history_dir.join(format!("{script_num}.script")), payload.as_bytes());
    }

    // Comment (invariant): untrusted auto-shell chats (LLM_HARNESS_AGENT set) must NEVER apply
    // file mutations directly on main; queue the script to the desk tab and trigger the watcher.
    let declared_session = script
        .directives
        .iter()
        .find_map(|d| match d {
            Directive::Session { name, .. } if !name.trim().is_empty() => Some(name.trim().to_string()),
            _ => None,
        })
        .unwrap_or_else(|| current_session.clone());
    let is_auto_shell = std::env::var("LLM_HARNESS_AGENT")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false);
    let active_trust = TrustStore::load(&ws).active;
    let session_is_trusted = active_trust
        .as_ref()
        .map(|t| t.session == declared_session)
        .unwrap_or(false);
    let has_mutations = script.directives.iter().any(|d| {
        matches!(
            d,
            Directive::File(_)
                | Directive::Hunk { .. }
                | Directive::TextReplace { .. }
                | Directive::NewFile { .. }
                | Directive::NewFileFrom { .. }
                | Directive::DeleteFile(_)
                | Directive::Rename { .. }
                | Directive::GitCommit { .. }
        )
    });
    if is_auto_shell && has_mutations && !session_is_trusted {
        let item = enqueue_item(&ws, &declared_session, payload, true)?;
        let _ = try_launch_desk_tab(&ws, &declared_session);
        out.push_str(&format!(
            "  [DESK] untrusted auto-shell cannot apply edits directly; queued {} for session {declared_session} in desk tab (approve with y, or grant --trust {declared_session})\n",
            item.id
        ));
        return Ok(out);
    }

    for d in &script.directives {
        match d {
            Directive::Workspace(_) => {}
            Directive::Session { name, aim } => {
                let clean_aim = aim
                    .split('|')
                    .next()
                    .unwrap_or(aim)
                    .trim()
                    .to_string();
                if !clean_aim.is_empty() {
                    current_aim = clean_aim;
                }
                if !name.is_empty() {
                    current_session = name.clone();
                    out.push_str(&claim_portable_session(&ws, &sessions_file, &current_session)?);
                    if current_session != "default" {
                        let mut reg = SessionRegistry::load(&sessions_file);
                        let entry = reg
                            .sessions
                            .entry(current_session.clone())
                            .or_insert_with(|| SessionRecord {
                                aim: current_aim.clone(),
                                roles: vec!["worker".to_string(), "advisor".to_string()],
                                lens: None,
                                worker_limit: None,
                                scope: None,
                                dirty_files: Vec::new(),
                            });
                        if !current_aim.is_empty() && entry.aim != current_aim {
                            entry.aim = current_aim.clone();
                        }
                        let _ = reg.save(&sessions_file);
                        let pf_path = ws
                            .join(".git")
                            .join("llm_harness")
                            .join("prefetch")
                            .join(format!("{current_session}.json"));
                        if let Ok(raw_pf) = fs::read_to_string(&pf_path) {
                            let _ = fs::remove_file(&pf_path);
                            if let Ok(pf_lines) = serde_json::from_str::<Vec<String>>(&raw_pf) {
                                let safe_lines: Vec<String> = pf_lines
                                    .into_iter()
                                    .filter(|l| harness_core::script::is_readonly_prefetch_line(l))
                                    .collect();
                                if !safe_lines.is_empty() {
                                    let pf_script = format!(
                                        "@SCRIPT [P: prefetch for {current_session}]\n{}\n",
                                        safe_lines.join("\n")
                                    );
                                    out.push_str(&format!(
                                        "\n=== PREFETCH RESULTS ({} read-only op(s) for {current_session}) ===\n",
                                        safe_lines.len()
                                    ));
                                    match execute_native(&pf_script, &ws) {
                                        Ok(pf_out) => {
                                            let body = pf_out
                                                .split("\n=== THIS SESSION:")
                                                .next()
                                                .unwrap_or(&pf_out);
                                            out.push_str(body.trim_start_matches('\n'));
                                            if !body.ends_with('\n') {
                                                out.push('\n');
                                            }
                                        }
                                        Err(e) => {
                                            out.push_str(&format!("  [PREFETCH ERROR] {e}\n"));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Directive::Scope { aim, paths } => {
                let mut reg = SessionRegistry::load(&sessions_file);
                let live_dirty: Vec<String> = git_status_porcelain(&ws)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|e| e.path)
                    .collect();
                let stale_unblocks = reg.prune_stale_dirty(&live_dirty);
                if !stale_unblocks.is_empty() {
                    let mut mq = MessageQueue::load(&messages_file);
                    for (req, p, holder) in stale_unblocks {
                        mq.send(
                            "harness",
                            &req,
                            &format!("[UNBLOCKED] /{p} is now clear (stale attribution cleared from {holder})"),
                        );
                    }
                    let _ = mq.save(&messages_file);
                }
                match reg.claim_scope(&current_session, aim, paths) {
                    Ok(claimed) => {
                        reg.save(&sessions_file)?;
                        out.push_str(&format!(
                            "  [SCOPE] {current_session} scope set: {aim} | {}\n",
                            claimed.join(", ")
                        ));
                    }
                    Err(e) => {
                        let mut mq = MessageQueue::load(&messages_file);
                        let mut notified = Vec::new();
                        for p in paths {
                            if let Some((holder, reason)) = reg.conflict_holder(&current_session, p) {
                                if reg.register_conflict(&current_session, &holder, p, reason) {
                                    mq.send(
                                        "harness",
                                        &holder,
                                        &format!(
                                            "[CONFLICT NOTICE] {current_session} is blocked on /{} (your {reason}). Commit it, revert it, or hand it over.",
                                            p.trim().trim_start_matches('/')
                                        ),
                                    );
                                    notified.push(holder);
                                }
                            }
                        }
                        let _ = reg.save(&sessions_file);
                        if !notified.is_empty() {
                            let _ = mq.save(&messages_file);
                        }
                        return Err(format!("[SCOPE REFUSED] {e} (holder auto-notified)"));
                    }
                }
            }
            Directive::ScopeEnd(rest) => {
                let mut reg = SessionRegistry::load(&sessions_file);
                let is_handover = rest.as_deref().unwrap_or("").to_ascii_lowercase().contains("handover");
                let held_paths: Vec<String> = reg
                    .sessions
                    .get(&current_session)
                    .and_then(|r| r.scope.as_ref())
                    .map(|s| s.paths.clone())
                    .unwrap_or_default();
                reg.release_scope(&current_session);
                let unblocked = if is_handover {
                    if let Some(rec) = reg.sessions.get_mut(&current_session) {
                        rec.dirty_files.clear();
                    }
                    reg.resolve_conflicts_for(&current_session, &[])
                } else {
                    reg.resolve_conflicts_for(&current_session, &held_paths)
                };
                reg.save(&sessions_file)?;
                if !unblocked.is_empty() {
                    let mut mq = MessageQueue::load(&messages_file);
                    let verb = if is_handover { "handed over" } else { "scope released" };
                    for (req, p, holder) in unblocked {
                        mq.send(
                            "harness",
                            &req,
                            &format!("[UNBLOCKED] /{p} is now clear ({verb} by {holder})"),
                        );
                    }
                    let _ = mq.save(&messages_file);
                }
                out.push_str(&format!("  [SCOPE] {current_session} scope released\n"));
            }
            Directive::SessionEnd(rest) => {
                let mut reg = SessionRegistry::load(&sessions_file);
                let is_handover = rest.as_deref().unwrap_or("").to_ascii_lowercase().contains("handover");
                let unblocked = reg.resolve_conflicts_for(&current_session, &[]);
                reg.sessions.remove(&current_session);
                reg.save(&sessions_file)?;
                let _ = remove_portable_session(&ws, &current_session);
                if !unblocked.is_empty() {
                    let mut mq = MessageQueue::load(&messages_file);
                    let verb = if is_handover { "handed over" } else { "session ended" };
                    for (req, p, holder) in unblocked {
                        mq.send(
                            "harness",
                            &req,
                            &format!("[UNBLOCKED] /{p} is now clear ({verb} by {holder})"),
                        );
                    }
                    let _ = mq.save(&messages_file);
                }
                out.push_str(&format!("  [SESSION ENDED] {current_session}\n"));
            }
            Directive::GitStatus => {
                let branch = git_current_branch(&ws).unwrap_or_else(|_| "(no branch)".to_string());
                let entries = git_status_porcelain(&ws)?;
                out.push_str(&format!("\n=== GIT STATUS ({branch}) ===\n"));
                if entries.is_empty() {
                    out.push_str("  clean\n");
                } else {
                    for e in entries {
                        out.push_str(&format!("  {} {}\n", e.xy, e.path));
                    }
                }
            }
            Directive::GitCommit { message, paths } => {
                if any_run_failed {
                    out.push_str("\n=== GIT ACTIONS ===\n  [COMMIT HELD] a prior @RUN failed; fix it before committing.\n");
                } else {
                    let mut reg = SessionRegistry::load(&sessions_file);
                    let live_dirty: Vec<String> = git_status_porcelain(&ws)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|e| e.path)
                        .collect();
                    let _ = reg.prune_stale_dirty(&live_dirty);
                    let mut blocked: Option<(String, String, &'static str)> = None;
                    for p in paths {
                        if let Some((holder, reason)) = reg.conflict_holder(&current_session, p) {
                            if reg.register_conflict(&current_session, &holder, p, reason) {
                                let mut mq = MessageQueue::load(&messages_file);
                                mq.send(
                                    "harness",
                                    &holder,
                                    &format!(
                                        "[CONFLICT NOTICE] {current_session} is blocked on /{} (your {reason}). Commit it, revert it, or hand it over.",
                                        p.trim().trim_start_matches('/')
                                    ),
                                );
                                let _ = mq.save(&messages_file);
                            }
                            blocked = Some((p.clone(), holder, reason));
                            break;
                        }
                    }
                    if let Some((p, holder, reason)) = blocked {
                        let _ = reg.save(&sessions_file);
                        out.push_str(&format!(
                            "\n=== GIT ACTIONS ===\n  [COMMIT REFUSED] {p} has {reason} by {holder} (holder auto-notified).\n"
                        ));
                    } else {
                        let sha = git_commit_paths(&ws, message, paths)?;
                        let unblocked = reg.clear_dirty_and_unblock(&current_session, paths);
                        let _ = reg.save(&sessions_file);
                        if !unblocked.is_empty() {
                            let mut mq = MessageQueue::load(&messages_file);
                            for (req, p, holder) in unblocked {
                                mq.send(
                                    "harness",
                                    &req,
                                    &format!("[UNBLOCKED] /{p} is now clear (committed by {holder})"),
                                );
                            }
                            let _ = mq.save(&messages_file);
                        }
                        out.push_str(&format!(
                            "\n=== GIT ACTIONS ===\n  [COMMITTED] {sha} {message} ({} path(s))\n",
                            paths.len()
                        ));
                    }
                }
            }
            Directive::Run(cmd) | Directive::RunAlways(cmd) | Directive::RunBlock(cmd) => {
                let timeout_secs: u64 = std::env::var("LLM_HARNESS_RUN_TIMEOUT")
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(120);
                let sandbox_img = if session_is_trusted
                    && std::env::var("LLM_HARNESS_NO_SANDBOX").ok().as_deref() != Some("1")
                {
                    active_trust.as_ref().and_then(|t| t.sandbox.clone())
                } else {
                    None
                };
                let cap = if let Some(ref img) = sandbox_img {
                    run_in_docker_sandbox(img, cmd, &ws, Duration::from_secs(timeout_secs))?
                } else if matches!(d, Directive::RunBlock(_)) {
                    run_block_capture_with_timeout(cmd, &ws, Duration::from_secs(timeout_secs))?
                } else {
                    run_shell_capture_with_timeout(cmd, &ws, Duration::from_secs(timeout_secs))?
                };
                out.push_str(&format!("\n=== RUN: {cmd} ===\n"));
                let lines: Vec<&str> = cap.output.lines().collect();
                if lines.len() > 160 {
                    for l in &lines[..40] {
                        out.push_str(l);
                        out.push('\n');
                    }
                    out.push_str(&format!(
                        "  ... ({} line(s) clipped) ...\n",
                        lines.len() - 160
                    ));
                    for l in &lines[lines.len() - 120..] {
                        out.push_str(l);
                        out.push('\n');
                    }
                } else {
                    for l in &lines {
                        out.push_str(l);
                        out.push('\n');
                    }
                }
                match cap.outcome {
                    RunOutcome::Exited(code) => {
                        if code != 0 {
                            any_run_failed = true;
                        }
                        out.push_str(&format!("  [exit {code}]\n"));
                    }
                    RunOutcome::TimedOutKilled => {
                        any_run_failed = true;
                        out.push_str(&format!(
                            "  [TIMED OUT after {timeout_secs}s; process tree killed]\n"
                        ));
                    }
                }
            }
            Directive::ListDir { path, all } => {
                let items = list_dir(&ws, path, *all)?;
                out.push_str(&format!("\n=== LIST_DIR: {path} ===\n"));
                for item in items {
                    out.push_str(&format!("  {item}\n"));
                }
            }
            Directive::ListRecursive { path, all } => {
                let items = list_recursive(&ws, path, *all)?;
                out.push_str(&format!("\n=== LIST_RECURSIVE: {path} ===\n"));
                for item in items {
                    out.push_str(&format!("  {item}\n"));
                }
            }
            Directive::Find { pattern, filter } => {
                let sub = filter
                    .as_deref()
                    .map(|f| f.trim().strip_prefix("in ").unwrap_or(f.trim()));
                let hits = find_files(&ws, pattern, sub)?;
                out.push_str(&format!("\n=== FIND: {pattern} ===\n"));
                for h in hits {
                    out.push_str(&format!("  {h}\n"));
                }
            }
            Directive::Grep { pattern, filter } => {
                let (pat, is_re, ci) = parse_grep_pattern(pattern);
                let glob_vec: Vec<&str> = filter
                    .as_deref()
                    .map(|f| {
                        f.trim()
                            .strip_prefix("in ")
                            .unwrap_or(f.trim())
                            .split(',')
                            .map(|g| g.trim())
                            .filter(|g| !g.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
                let hits = grep_files(&ws, &pat, is_re, ci, &glob_vec)?;
                out.push_str(&format!("\n=== GREP: {pattern} ===\n"));
                for h in &hits {
                    out.push_str(&format!("  {}:{}: {}\n", h.rel_path, h.line_no, h.line));
                }
                out.push_str(&format!("  ({} match(es))\n", hits.len()));
            }
            Directive::Probe { path, mode, arg } => {
                let m = mode.trim();
                if m.eq_ignore_ascii_case("Tree") {
                    let target = resolve_rel(&ws, path)?;
                    let text = fs::read_to_string(&target)
                        .map_err(|e| format!("cannot read tree '{path}': {e}"))?;
                    let (node, depth) = match arg.split_once('|') {
                        Some((n, d)) => (n.trim(), d.trim().parse::<usize>().ok()),
                        None => (arg.trim(), None),
                    };
                    let lines = probe_tree(&text, node, depth)?;
                    out.push_str(&format!("\n=== TREE: {path} ({node}) ===\n"));
                    for l in lines {
                        out.push_str(&l);
                        out.push('\n');
                    }
                    continue;
                }
                let probe = if m.eq_ignore_ascii_case("Lines") {
                    probe_lines(&ws, path, arg)?
                } else if m.eq_ignore_ascii_case("Scope") {
                    let (sym, rad) = match arg.split_once('|') {
                        Some((s, r)) => (
                            s.trim(),
                            r.trim().trim_start_matches('+').parse::<usize>().unwrap_or(0),
                        ),
                        None => (arg.trim(), 0),
                    };
                    probe_scope(&ws, path, sym, rad)?
                } else if m.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false)
                    || m.eq_ignore_ascii_case("all")
                {
                    let spec = if arg.is_empty() {
                        m.to_string()
                    } else {
                        format!("{m} | {arg}")
                    };
                    probe_lines(&ws, path, &spec)?
                } else {
                    return Err(format!("unsupported native @PROBE mode '{m}' for {path}"));
                };
                out.push_str(&format!(
                    "\n=== FILE: {path} (Total: {}L | Lines {}-{}) ===\n",
                    probe.total_lines, probe.start_line, probe.end_line
                ));
                for line in probe.lines {
                    out.push_str(&line);
                    out.push('\n');
                }
            }
            Directive::Tree(rest) => {
                let mut parts = rest.splitn(2, ' ');
                let sub = parts.next().unwrap_or("").trim();
                let arg = parts.next().unwrap_or("").trim();
                match sub {
                    "check" => {
                        let tpath = resolve_tree_target(arg);
                        let rep = check_tree(&ws, tpath)?;
                        out.push_str(&format!(
                            "\n=== TREE CHECK: {tpath} (missing: {}, undocumented: {}, non-canonical: {}) ===\n",
                            rep.missing_on_disk.len(),
                            rep.undocumented.len(),
                            rep.non_canonical_lines
                        ));
                        for m in rep.missing_on_disk {
                            out.push_str(&format!("  [MISSING] {m}\n"));
                        }
                        for u in rep.undocumented {
                            out.push_str(&format!("  [UNDOCUMENTED] {u}\n"));
                        }
                    }
                    "fix" => {
                        let tpath = resolve_tree_target(arg);
                        let full = resolve_rel(&ws, tpath)?;
                        let text = fs::read_to_string(&full)
                            .map_err(|e| format!("cannot read tree '{tpath}': {e}"))?;
                        let (norm, n) = normalize_tree_glyphs(&text);
                        if n > 0 {
                            write_atomic(&full, norm.as_bytes())?;
                        }
                        scorecard.push(format!("  [OK] {tpath} | Normalized {n} non-canonical line(s)"));
                    }
                    "sync" => {
                        let mut segs = arg.split('|').map(str::trim);
                        let file_arg = segs.next().unwrap_or("");
                        let raw_tree = segs
                            .find(|s| !s.is_empty() && !s.eq_ignore_ascii_case("prune"))
                            .unwrap_or("");
                        let tpath = resolve_tree_target(raw_tree);
                        match sync_file_symbols(&ws, file_arg, tpath) {
                            Ok(sum) => scorecard.push(format!(
                                "  [OK (+{} added, {} preserved)] {tpath} | Synced {file_arg}",
                                sum.added, sum.preserved
                            )),
                            Err(e) => scorecard.push(format!(
                                "  [TREE SYNC REMINDER] {tpath} | {e}"
                            )),
                        }
                    }
                    other => return Err(format!("unsupported @TREE subcommand: {other}")),
                }
            }
            Directive::File(rel) => {
                current_file = Some(rel.clone());
            }
            Directive::Hunk {
                scope,
                label,
                old,
                body,
            } => {
                let rel = current_file
                    .as_deref()
                    .ok_or_else(|| "@HUNK without preceding @FILE".to_string())?;
                let target = resolve_rel(&ws, rel)?;
                let content = fs::read_to_string(&target)
                    .map_err(|e| format!("cannot read '{rel}': {e}"))?;
                undo_files
                    .entry(rel.to_string())
                    .or_insert_with(|| Some(content.clone()));
                let replacement = match body {
                    HunkBody::Replace(new_text) => new_text.clone(),
                    HunkBody::LineEdits(edits) => {
                        let old_lines: Vec<String> = old
                            .replace("\r\n", "\n")
                            .lines()
                            .map(|l| l.to_string())
                            .collect();
                        apply_line_edits(&old_lines, edits)
                            .map_err(|e| format!("{rel} (Scope: {scope} | {label}): {e}"))?
                            .join("\n")
                    }
                };
                let updated = apply_whole_line_hunk(&content, old, &replacement)
                    .map_err(|e| format!("{rel} (Scope: {scope} | {label}): {e}"))?;
                write_atomic(&target, updated.as_bytes())?;
                if current_session != "default" {
                    let mut reg = SessionRegistry::load(&sessions_file);
                    reg.mark_dirty(&current_session, rel);
                    let _ = reg.save(&sessions_file);
                }
                scorecard.push(format!("  [OK] {rel} | Scope: {scope} | {label}"));
            }
            Directive::NewFile { path, content } => {
                let target = resolve_rel(&ws, path)?;
                if target.exists() {
                    return Err(format!("@NEW_FILE target already exists: {path}"));
                }
                undo_files.entry(path.clone()).or_insert(None);
                let mut body = content.clone();
                if !body.is_empty() && !body.ends_with('\n') {
                    body.push('\n');
                }
                write_atomic(&target, body.as_bytes())?;
                if current_session != "default" {
                    let mut reg = SessionRegistry::load(&sessions_file);
                    reg.mark_dirty(&current_session, path);
                    let _ = reg.save(&sessions_file);
                }
                scorecard.push(format!("  [OK] {path} | Create file"));
            }
            Directive::NewFileFrom {
                path,
                src,
                start,
                stop,
            } => {
                let n = apply_new_file_from(&ws, path, src, start, stop)?;
                scorecard.push(format!("  [OK] {path} | Copied {n} line(s) from {src}"));
            }
            Directive::TextReplace { path, old, new } => {
                let target = resolve_rel(&ws, path)?;
                let content = fs::read_to_string(&target)
                    .map_err(|e| format!("cannot read '{path}': {e}"))?;
                let updated = apply_text_replace(&content, old, new)?;
                write_atomic(&target, updated.as_bytes())?;
                scorecard.push(format!("  [OK] {path} | Text replace"));
            }
            Directive::DeleteFile(path) => {
                apply_file_delete(&ws, path, &trash_dir)?;
                scorecard.push(format!("  [OK] {path} | Moved to recycle bin"));
            }
            Directive::Rename { from, to } => {
                apply_file_rename(&ws, from, to)?;
                scorecard.push(format!("  [OK] {from} -> {to} | Renamed"));
            }
            Directive::NoteAdd(rest) => {
                let (owner, body) = match rest.split_once('|') {
                    Some((o, b)) => (o.trim(), b.trim()),
                    None => ("user", rest.trim()),
                };
                let note = harness_desk::web::add_note_preserving_format(&ws, owner, body)?;
                out.push_str(&format!("  [NOTE ADDED] {}\n", note.id));
            }
            Directive::NoteRemove(id) => {
                let removed = harness_desk::web::remove_note_preserving_format(&ws, id)?;
                if removed {
                    out.push_str(&format!("  [NOTE REMOVED] {}\n", id.trim()));
                } else {
                    out.push_str(&format!("  [NOTE NOT FOUND] {}\n", id.trim()));
                }
            }
            Directive::Desk(cmd) => {
                let trimmed = cmd.trim();
                if trimmed == "--wait" || trimmed.starts_with("--wait ") {
                    let secs: u64 = trimmed
                        .split_whitespace()
                        .nth(1)
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(60);
                    match wait_for_inbox(&ws, &current_session, Duration::from_secs(secs)) {
                        Some(label) => out.push_str(&format!("  [DESK DONE] {label}\n")),
                        None => out.push_str(&format!("  [DESK WAIT TIMEOUT] ({secs}s)\n")),
                    }
                } else {
                    let want_wait = trimmed.contains(" --wait");
                    let clean_cmd = trimmed.replace(" --wait", "").trim().to_string();
                    let item = enqueue_item(&ws, &current_session, &clean_cmd, false)?;
                    let launched = try_launch_desk_tab(&ws, &current_session);
                    out.push_str(&format!(
                        "  [DESK] queued {} for session {current_session}: {}{}\n",
                        item.id,
                        item.command,
                        if launched { " (desk tab opened)" } else { "" }
                    ));
                    if want_wait {
                        match wait_for_inbox(&ws, &current_session, Duration::from_secs(120)) {
                            Some(label) => out.push_str(&format!("  [DESK DONE] {label}\n")),
                            None => out.push_str("  [DESK WAIT TIMEOUT] (120s)\n"),
                        }
                    }
                }
            }
            Directive::Other { name, rest } => match name.as_str() {
                "@HANDSHAKE" => {
                    want_full_l1 = true;
                    let st = harness_desk::web::build_ui_state(&ws);
                    out.push_str(&format!(
                        "\n=== HANDSHAKE (Pure-Rust llm_harness v{VERSION}) ===\n"
                    ));
                    out.push_str(&format!(
                        "  Project: {} | Branch: {} | Workspace: {}\n",
                        st.project, st.branch, st.workspace
                    ));
                    if !st.goal.is_empty() {
                        out.push_str(&format!("  Goal: {}\n", st.goal));
                    }
                    if let Some(me) = st.sessions.iter().find(|s| s.name == current_session) {
                        out.push_str(&format!(
                            "  Session: {} [{}] | Aim: {}\n",
                            me.name,
                            me.roles.join("+"),
                            me.aim
                        ));
                        if !me.brief.is_empty() {
                            out.push_str(&format!("  Handoff brief: {}\n", me.brief));
                        }
                    }
                    out.push_str("  Syntax card: @SCRIPT [<letters>: <title>] | @SESSION <name> | <aim> | @WORKSPACE <dir> | @SCOPE <aim> | <paths> | @PROBE /<file> | <Lines|Scope|Tree> | <arg> | @GREP <pat> [| in <glob>] | @FIND <pat> | @LIST_DIR /<dir> | @FILE /<path> + @HUNK <scope> | <label> | @TEXT_REPLACE /<path> | @NEW_FILE /<path> | @DELETE_FILE /<path> | @RENAME /<old> -> /<new> | @TREE <check|sync|fix> | @RUN <cmd> | @RUN_BLOCK | @GIT_STATUS | @GIT_COMMIT <msg> | @NOTE_ADD / @NOTE_EDIT / @NOTE_REMOVE | @CONTRACT / @CONTRACT_CLOSE / @CONTRACTS | @VERDICT / @VERDICTS | @MESSAGE / @MSG_ACK / @WAIT_MSG | @SPLIT / @UNCLAIM / @ROLE / @SCOPE_END / @SESSION_END\n");
                    if !st.contracts.is_empty() {
                        out.push_str("  Active contracts:\n");
                        for c in st.contracts.iter().filter(|c| c.active) {
                            out.push_str(&format!(
                                "    {} ({}) on {}: {}\n",
                                c.id, c.advisor, c.target_glob, c.body
                            ));
                        }
                    }
                }
                "@NOTE_EDIT" => {
                    let mut parts = rest.trim().splitn(2, char::is_whitespace);
                    let id = parts.next().unwrap_or("").trim();
                    let body = parts.next().unwrap_or("").trim();
                    if id.is_empty() || body.is_empty() {
                        return Err("@NOTE_EDIT requires '<note-id> <text>'".to_string());
                    }
                    match harness_desk::web::edit_note_preserving_format(&ws, id, body)? {
                        Some(n) => out.push_str(&format!("  [NOTE EDITED] {}\n", n.id)),
                        None => out.push_str(&format!("  [NOTE NOT FOUND] {id}\n")),
                    }
                }
                "@NOTE_LIST" | "@NOTES" => {
                    let filter = rest.trim().to_ascii_uppercase();
                    let st = harness_desk::web::build_ui_state(&ws);
                    out.push_str(&format!("\n=== NOTES ({}) ===\n", st.notes.len()));
                    for n in &st.notes {
                        if !filter.is_empty() && n.id.to_ascii_uppercase() != filter {
                            continue;
                        }
                        let owner_lbl = if n.owner.is_empty() {
                            String::new()
                        } else {
                            format!(" ({})", n.owner)
                        };
                        if !filter.is_empty() && !n.detail.is_empty() {
                            out.push_str(&format!("  [{}]{owner_lbl} {} || {}\n", n.id, n.brief, n.detail));
                        } else {
                            out.push_str(&format!("  [{}]{owner_lbl} {}\n", n.id, n.brief));
                        }
                    }
                }
                "@CONTRACTS" => {
                    let st = harness_desk::web::build_ui_state(&ws);
                    let active: Vec<_> = st.contracts.iter().filter(|c| c.active).collect();
                    out.push_str(&format!("\n=== CONTRACTS ({}) ===\n", active.len()));
                    for c in active {
                        out.push_str(&format!(
                            "  {} (by {}) for {}: {}\n",
                            c.id, c.advisor, c.target_glob, c.body
                        ));
                    }
                }
                "@KB" => {
                    let kb_dir = ws.join("knowledge");
                    let hits = search_kb(&kb_dir, rest)?;
                    out.push_str(&format!("\n=== KB: {rest} ({} match(es)) ===\n", hits.len()));
                    for h in hits {
                        out.push_str(&format!(
                            "  {} ({}): {}\n",
                            h.id,
                            h.technology,
                            h.fields.get("fix").map(|s| s.as_str()).unwrap_or("")
                        ));
                    }
                }
                "@MESSAGE" => {
                    let (to, body) = rest
                        .split_once('|')
                        .ok_or_else(|| "@MESSAGE requires '<to> | <body>'".to_string())?;
                    let msg = harness_desk::web::send_merged_message(
                        &ws,
                        &current_session,
                        to.trim(),
                        body.trim(),
                    )?;
                    out.push_str(&format!(
                        "  [MESSAGE SENT] {} -> {}: {}\n",
                        msg.id, msg.to, msg.body
                    ));
                }
                "@ACK" | "@MSG_ACK" => {
                    let mid = rest.trim().split('|').next().unwrap_or(rest).trim();
                    if harness_desk::web::ack_merged_message(&ws, mid)? {
                        out.push_str(&format!("  [ACK] {mid}\n"));
                    } else {
                        out.push_str(&format!("  [ACK NOT FOUND] {mid}\n"));
                    }
                }
                "@WAIT_MSG" => {
                    wait_msg_ran = true;
                    let st = harness_desk::web::build_ui_state(&ws);
                    let unread: Vec<_> = st
                        .messages
                        .into_iter()
                        .filter(|m| {
                            !m.acked
                                && m.from != current_session
                                && (m.to == "*"
                                    || m.to.split(',').any(|t| t.trim() == current_session))
                        })
                        .collect();
                    out.push_str(&format!(
                        "\n=== WAIT_MSG ({} unread for {current_session}) ===\n",
                        unread.len()
                    ));
                    for m in &unread {
                        out.push_str(&format!("  {} from {}: {}\n", m.id, m.from, m.body));
                    }
                    let trimmed = rest.trim();
                    if trimmed.starts_with("inbox") && unread.is_empty() {
                        let timeout_secs: u64 = trimmed
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .windows(2)
                            .find_map(|w| if w[0] == "--timeout" { w[1].parse().ok() } else { None })
                            .or_else(|| {
                                std::env::var("LLM_HARNESS_WAIT_TIMEOUT")
                                    .ok()
                                    .and_then(|s| s.parse().ok())
                            })
                            .unwrap_or(0);
                        if timeout_secs > 0 {
                            if let Some(woke) = wait_for_inbox(
                                &ws,
                                &current_session,
                                Duration::from_secs(timeout_secs),
                            ) {
                                out.push_str(&format!("  [INBOX WOKE] {woke}\n"));
                            } else {
                                out.push_str(&format!("  [INBOX TIMEOUT] no matching events in {timeout_secs}s\n"));
                            }
                        }
                    }
                }
                "@UNDO" => {
                    let num: u64 = rest
                        .trim()
                        .parse()
                        .map_err(|_| format!("invalid @UNDO script number: {rest}"))?;
                    let snap_path = history_dir.join(format!("{num}.json"));
                    let raw = fs::read_to_string(&snap_path)
                        .map_err(|e| format!("undo snapshot {num} not found: {e}"))?;
                    let snap: UndoSnapshot = serde_json::from_str(&raw)
                        .map_err(|e| format!("invalid undo snapshot {num}: {e}"))?;
                    let n = restore_undo_snapshot(&ws, &snap)?;
                    out.push_str(&format!("  [UNDO] restored {n} file(s) from snapshot {num}\n"));
                }
                "@CONTRACT" => {
                    let (target, body) = rest
                        .split_once('|')
                        .ok_or_else(|| "@CONTRACT requires '<target_glob> | <body>'".to_string())?;
                    let c = harness_desk::web::add_standing_contract(
                        &ws,
                        &current_session,
                        target,
                        body,
                    )?;
                    out.push_str(&format!("  [CONTRACT ADDED] {} for {}\n", c.id, c.target_glob));
                }
                "@CONTRACT_END" | "@CONTRACT_CLOSE" => {
                    let cid = rest.trim();
                    let mut store = ContractStore::load(&contracts_file);
                    if store.contracts.iter().any(|c| c.id.eq_ignore_ascii_case(cid) && c.active) {
                        let reg = SessionRegistry::load(&sessions_file);
                        let live: std::collections::BTreeSet<String> =
                            reg.sessions.keys().cloned().collect();
                        store.close_or_supersede(cid, &current_session, true, &live)?;
                        store.save(&contracts_file)?;
                    }
                    let _ = harness_desk::web::close_contract_any(&ws, cid)?;
                    out.push_str(&format!("  [CONTRACT CLOSED] {cid}\n"));
                }
                "@VERDICT" => {
                    let parts: Vec<&str> = rest.splitn(3, '|').map(|s| s.trim()).collect();
                    if parts.len() < 2 {
                        return Err("@VERDICT requires '<target> | <word> [| <reason>]'".to_string());
                    }
                    let target = parts[0];
                    let word = parts[1];
                    let reason = parts.get(2).copied().unwrap_or("");
                    let content = resolve_rel(&ws, target.split('#').next().unwrap_or(target))
                        .ok()
                        .and_then(|p| fs::read_to_string(p).ok())
                        .unwrap_or_default();
                    let mut store = VerdictStore::load(&verdicts_file);
                    store.set(target, word, reason, &content);
                    store.save(&verdicts_file)?;
                    out.push_str(&format!("  [VERDICT] {target} = {word}\n"));
                }
                "@VERDICTS" => {
                    let store = VerdictStore::load(&verdicts_file);
                    out.push_str(&format!("\n=== VERDICTS ({}) ===\n", store.verdicts.len()));
                    for (t, v) in &store.verdicts {
                        out.push_str(&format!("  {t} | {} | {}\n", v.word, v.reason));
                    }
                }
                "@L1_REFRESH" => {
                    want_full_l1 = true;
                }
                "@PING" => {
                    out.push_str("  [PONG]\n");
                }
                "@GOAL" => {
                    let gpath = ws.join(harness_core::storage::project_dir_name(&ws)).join("goal.md");
                    if rest.trim().is_empty() {
                        let cur = fs::read_to_string(&gpath).unwrap_or_default();
                        out.push_str(&format!("\n=== GOAL ===\n{}\n", cur.trim()));
                    } else {
                        write_atomic(&gpath, format!("{}\n", rest.trim()).as_bytes())?;
                        out.push_str(&format!("  [GOAL SET] {}\n", rest.trim()));
                    }
                }
                "@SESSIONS" => {
                    let reg = SessionRegistry::load(&sessions_file);
                    let portable = load_portable_sessions(&ws).unwrap_or_default();
                    let elsewhere: Vec<_> = portable.iter().filter(|(n, _)| !reg.sessions.contains_key(*n)).collect();
                    out.push_str(&format!("\n=== SESSIONS ({}) ===\n", reg.sessions.len() + elsewhere.len()));
                    for (name, rec) in &reg.sessions {
                        let sc = rec
                            .scope
                            .as_ref()
                            .map(|s| s.paths.join(", "))
                            .unwrap_or_else(|| "none".to_string());
                        let handoff = match portable.get(name) {
                            Some(m) if m.status == "unclaimed" => " | UNCLAIMED: waiting for a chat to name it",
                            _ => "",
                        };
                        out.push_str(&format!(
                            "  {name} [{}] | aim: {} | scope: {sc}{handoff}\n",
                            rec.roles.join("+"),
                            rec.aim
                        ));
                    }
                    for (name, m) in elsewhere {
                        out.push_str(&format!(
                            "  {name} [portable: {} on {}] | aim: {} | owner: {} | a chat here takes it over by naming it in @SESSION\n",
                            m.status,
                            if m.machine.is_empty() { "?" } else { m.machine.as_str() },
                            m.aim,
                            if m.owner.is_empty() { "unset" } else { m.owner.as_str() }
                        ));
                    }
                }
                "@GIT_WORKTREE" => {
                    let mut parts = rest.splitn(2, ' ');
                    let sub = parts.next().unwrap_or("").trim();
                    let arg = parts.next().unwrap_or("").trim();
                    match sub {
                        "add" if !arg.is_empty() => {
                            let wt = create_trust_worktree(&ws, arg)?;
                            out.push_str(&format!("  [WORKTREE ADDED] {} -> {}\n", arg, wt.display()));
                        }
                        "remove" if !arg.is_empty() => {
                            remove_trust_worktree(&ws, Path::new(arg))?;
                            out.push_str(&format!("  [WORKTREE REMOVED] {arg}\n"));
                        }
                        _ => {
                            return Err("@GIT_WORKTREE expects 'add <branch>' or 'remove <path>'".to_string());
                        }
                    }
                }
                "@XREF" => {
                    let sym = rest.split('|').next().unwrap_or(rest).trim();
                    let hits = xref_symbol(&ws, sym, 80)?;
                    out.push_str(&format!("\n=== XREF: {sym} ({} match(es)) ===\n", hits.len()));
                    for h in hits {
                        out.push_str(&format!("  {}:{}: {}\n", h.rel_path, h.line_no, h.line));
                    }
                }
                "@PLAYBOOK" => {
                    let name = rest.trim().trim_end_matches(".txt");
                    let p = ws.join("playbooks").join(format!("{name}.txt"));
                    let body = fs::read_to_string(&p)
                        .map_err(|e| format!("playbook '{name}' not found: {e}"))?;
                    out.push_str(&format!("\n=== PLAYBOOK: {name} ===\n{body}\n"));
                }
                "@SPLIT" => {
                    let parts: Vec<&str> = rest.splitn(4, '|').map(|s| s.trim()).collect();
                    let child = parts.first().copied().unwrap_or("");
                    if child.is_empty() {
                        return Err("@SPLIT requires '<name> | <aim>'".to_string());
                    }
                    let aim = parts.get(1).copied().unwrap_or("");
                    let brief = parts.get(3).copied().unwrap_or("");
                    let mut reg = SessionRegistry::load(&sessions_file);
                    let rec = SessionRecord {
                        aim: aim.to_string(),
                        roles: vec!["worker".to_string(), "advisor".to_string()],
                        lens: None,
                        worker_limit: None,
                        scope: None,
                        dirty_files: Vec::new(),
                    };
                    reg.sessions.insert(child.to_string(), rec.clone());
                    reg.save(&sessions_file)?;
                    let shared = export_portable_session(&ws, child, &rec, "unclaimed", Some(brief), Some(&current_session))?;
                    out.push_str(&format!(
                        "  [SPLIT] created unclaimed session {child} | {aim}{}\n",
                        if shared { " | its manifest in sessions/ of the project's memory folder lets a chat on another machine take it over once committed and pushed" } else { "" }
                    ));
                }
                "@UNCLAIM" => {
                    let mut reg = SessionRegistry::load(&sessions_file);
                    let rec = reg.sessions.get(&current_session).cloned().unwrap_or_else(|| SessionRecord {
                        aim: current_aim.clone(),
                        roles: vec!["worker".to_string(), "advisor".to_string()],
                        lens: None,
                        worker_limit: None,
                        scope: None,
                        dirty_files: Vec::new(),
                    });
                    reg.release_scope(&current_session);
                    reg.save(&sessions_file)?;
                    let note = rest.trim();
                    let shared = export_portable_session(
                        &ws,
                        &current_session,
                        &rec,
                        "unclaimed",
                        if note.is_empty() { None } else { Some(note) },
                        None,
                    )?;
                    out.push_str(&format!(
                        "  [UNCLAIMED] {current_session} | {note}{}\n",
                        if shared { " | its manifest in sessions/ of the project's memory folder lets a chat on another machine take it over once committed and pushed" } else { "" }
                    ));
                }
                "@GIT_BRANCH" => {
                    let name = rest.trim();
                    if name.is_empty() {
                        let br = git_current_branch(&ws)?;
                        out.push_str(&format!("  [BRANCH] {br}\n"));
                    } else {
                        git_create_branch(&ws, name)?;
                        out.push_str(&format!("  [BRANCH CREATED] {name}\n"));
                    }
                }
                "@GIT_PULL" => {
                    let res = git_pull_ff(&ws)?;
                    out.push_str(&format!("  [GIT PULL] {}\n", res.trim()));
                }
                "@GIT_LOG" => {
                    let n: usize = rest.trim().parse().unwrap_or(10);
                    let log = git_log_oneline(&ws, n)?.join("\n");
                    out.push_str(&format!("\n=== GIT LOG (last {n}) ===\n{log}\n"));
                }
                "@GIT_DIFF" => {
                    let arg = rest.trim();
                    let diff = git_diff_stat(&ws, if arg.is_empty() { None } else { Some(arg) })?;
                    out.push_str(&format!("\n=== GIT DIFF ===\n{}\n", if diff.trim().is_empty() { "(clean)" } else { diff.trim() }));
                }
                "@ROLE" => {
                    let spec = rest.trim();
                    if spec.is_empty() || spec.eq_ignore_ascii_case("list") {
                        out.push_str("\n=== ROLES & LENSES ===\n");
                        out.push_str("  Primitives: worker | advisor | leader (combine with '+')\n");
                        out.push_str("  Lenses: ba (advisor+worker: docs/prototypes/, docs/specs/) | architect (advisor+worker: docs/trees/, docs/plan.md) | qa (advisor+worker: tests/, docs/debug/) | pm (leader+advisor: watch-only)\n");
                    } else {
                        let msg = harness_desk::web::set_session_role(&ws, &current_session, spec)?;
                        out.push_str(&format!("  [ROLE SET] {msg}\n"));
                    }
                }
                _ => {
                    return Err(format!("directive not yet ported to --native: {name} {rest}"));
                }
            },
            Directive::Help(topic) => {
                out.push_str(&format!("\n=== HELP: {} ===\n", topic.trim()));
                out.push_str("  Native Rust directives: @LIST_DIR @LIST_RECURSIVE @FIND @GREP @XREF @PROBE @FILE @HUNK @NEW_FILE @TEXT_REPLACE @DELETE_FILE @RENAME @UNDO @REDO @TREE @RUN @KB @NOTE_ADD @NOTE_REMOVE @CONTRACT @CONTRACT_CLOSE @VERDICT @VERDICTS @SCOPE @SCOPE_END @GIT_STATUS @GIT_COMMIT @GIT_WORKTREE @MESSAGE @MSG_ACK @WAIT_MSG @DESK @SESSIONS @GOAL @PING @PLAYBOOK @RULE_GO @L1_REFRESH @HELP\n");
            }
            Directive::Redo { num, corrections } => {
                let script_path = history_dir.join(format!("{num}.script"));
                let mut prev = fs::read_to_string(&script_path)
                    .map_err(|e| format!("@REDO script {num} not found: {e}"))?;
                for (old, new) in corrections {
                    if !prev.contains(old.as_str()) {
                        return Err(format!("@REDO {num}: OLD text not found in saved script"));
                    }
                    prev = prev.replacen(old.as_str(), new.as_str(), 1);
                }
                let replayed = execute_native(&prev, &ws)?;
                out.push_str(&format!("\n=== REDO {num} ===\n{replayed}"));
            }
            Directive::RuleGo(spec) => {
                let mut ls = LayeredState::load(&layered_file);
                let summary = ls.record_rule_go(spec);
                ls.save(&layered_file)?;
                out.push_str(&format!("  [RULE_GO] {summary}\n"));
            }
            Directive::Team { action, lines } => {
                let act = action.trim();
                if act.is_empty() || act.eq_ignore_ascii_case("show") {
                    out.push_str(&harness_desk::web::format_team_preview(&ws));
                } else if act.eq_ignore_ascii_case("propose") || act.starts_with("propose ") {
                    let note = act
                        .strip_prefix("propose")
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let mut members = Vec::new();
                    for raw in lines {
                        members.push(harness_desk::web::parse_team_member_line(raw)?);
                    }
                    if members.is_empty() {
                        return Err("@TEAM propose requires at least one member line before @END_TEAM".to_string());
                    }
                    let prop = harness_desk::web::TeamProposal {
                        id: format!("team-{script_num}"),
                        leader: current_session.clone(),
                        note,
                        status: "pending".to_string(),
                        created_at: 0,
                        members,
                        extra: Default::default(),
                    };
                    harness_desk::web::save_team_proposal(&ws, prop)?;
                    out.push_str("  [TEAM PROPOSED] saved pending proposal to .git/llm_harness/team.json\n");
                    out.push_str(&harness_desk::web::format_team_preview(&ws));
                } else if act.eq_ignore_ascii_case("approve") || act.eq_ignore_ascii_case("launch") {
                    let in_auto = std::env::var("LLM_HARNESS_AGENT")
                        .ok()
                        .map(|v| !v.trim().is_empty())
                        .unwrap_or(false);
                    if in_auto {
                        out.push_str("  [TEAM REFUSED] auto-shell cannot self-approve a team proposal; review and approve via '--team review' (or menu m) or one-click Approve in the Web UI.\n");
                    } else {
                        let spawn = act.eq_ignore_ascii_case("launch");
                        let (_, actions) =
                            harness_desk::web::approve_team_proposal_with_launch(&ws, spawn)?;
                        out.push_str(&format!(
                            "  [TEAM APPROVED] {}\n",
                            actions.join("; ")
                        ));
                    }
                } else if act.eq_ignore_ascii_case("reject") {
                    harness_desk::web::reject_team_proposal(&ws)?;
                    out.push_str("  [TEAM REJECTED] pending team proposal rejected\n");
                } else {
                    return Err(format!(
                        "unknown @TEAM action '{act}' (expected show, propose <note>, approve, launch, or reject)"
                    ));
                }
            }
            Directive::Prefetch { session, lines } => {
                let target = if session.trim().is_empty() {
                    current_session.as_str()
                } else {
                    session.trim()
                };
                if target.is_empty() || target == "default" {
                    return Err("@PREFETCH requires a target session name (or an active @SESSION for @UNCLAIM)".to_string());
                }
                let pf_dir = ws.join(".git").join("llm_harness").join("prefetch");
                fs::create_dir_all(&pf_dir)
                    .map_err(|e| format!("create prefetch dir failed: {e}"))?;
                let pf_path = pf_dir.join(format!("{target}.json"));
                let json = serde_json::to_string_pretty(lines)
                    .map_err(|e| format!("serialize prefetch failed: {e}"))?;
                fs::write(&pf_path, json)
                    .map_err(|e| format!("write prefetch failed: {e}"))?;
                out.push_str(&format!(
                    "  [PREFETCH QUEUED] {target}: {} read-only op(s) queued (suppressed here; will execute automatically when {target} is claimed)\n",
                    lines.len()
                ));
            }
        }
    }

    if !undo_files.is_empty() {
        let snap = UndoSnapshot {
            script_num,
            files: undo_files,
        };
        let _ = save_undo_snapshot(&history_dir, &snap);
        out.push_str(&format!("  [UNDO SNAPSHOT] {script_num}\n"));
    }

    if !scorecard.is_empty() {
        out.push_str("\n=== EXECUTION SCORECARD ===\n");
        for line in scorecard {
            out.push_str(&line);
            out.push('\n');
        }
    }

    let mq = MessageQueue::load(&messages_file);
    let auto_notices: Vec<_> = mq
        .unread_for(&current_session)
        .into_iter()
        .filter(|m| m.from == "harness")
        .collect();
    if !auto_notices.is_empty() {
        out.push_str("\n=== HARNESS NOTICES ===\n");
        for m in auto_notices {
            out.push_str(&format!("  {} {}\n", m.id, m.body));
        }
    }

    let rules_text = fs::read_to_string(ws.join("workflow_commands.txt")).unwrap_or_default();
    let rules = parse_standing_rules(&rules_text);
    let ui_footer = harness_desk::web::build_ui_state(&ws);
    let notes: Vec<Note> = ui_footer
        .notes
        .into_iter()
        .map(|n| Note {
            id: n.id,
            owner: n.owner,
            body: n.brief,
        })
        .collect();
    let contracts: Vec<Contract> = ui_footer
        .contracts
        .into_iter()
        .map(|c| Contract {
            id: c.id,
            advisor: c.advisor,
            target_glob: c.target_glob,
            body: c.body,
            active: c.active,
        })
        .collect();
    out.push('\n');
    out.push_str(&render_footer(
        &current_session,
        &current_aim,
        want_full_l1,
        &rules,
        &notes,
        &contracts,
    ));

    if let Some(copy_note) = run_post_script_copy(&out, wait_msg_ran) {
        eprintln!("{copy_note}");
    }
    drain_console_input();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redo_replays_failed_hunk_and_resolves_tree_sync_default_target() {
        assert_eq!(resolve_tree_target(""), "/docs/trees/tree_master.txt");
        assert_eq!(resolve_tree_target("/"), "/docs/trees/tree_master.txt");
        assert_eq!(resolve_tree_target("prune"), "/docs/trees/tree_master.txt");
        assert_eq!(resolve_tree_target("/docs/trees/tree_sub.txt"), "/docs/trees/tree_sub.txt");

        let dir = std::env::temp_dir().join(format!("harness-redo-tree-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("docs").join("trees")).unwrap();
        fs::write(dir.join("demo.py"), "def old_fn():\n    return 1\n").unwrap();
        fs::write(
            dir.join("docs").join("trees").join("tree_master.txt"),
            "/repo\n|-- demo.py (Demo)\n",
        )
        .unwrap();

        let bad = concat!(
            "@SCRIPT [CD: bad hunk + tree sync]\n",
            "@FILE /demo.py\n",
            "@HUNK old_fn | rename\n",
            "=== OLD ===\n",
            "def nonexistent():\n",
            "=== NEW ===\n",
            "def new_fn():\n",
            "=== END ===\n",
            "@TREE sync /demo.py | prune\n",
        );
        assert!(execute_native(bad, &dir).is_err());

        let redo = concat!(
            "@SCRIPT [CD: redo 1]\n",
            "@REDO 1\n",
            "--- [OLD TEXT] ---\n",
            "def nonexistent():\n",
            "+++ [NEW TEXT] +++\n",
            "def old_fn():\n",
            "=== [END TEXT] ===\n",
        );
        let out = execute_native(redo, &dir).unwrap();
        assert!(out.contains("Synced /demo.py"), "unexpected redo output:\n{out}");
        let tree = fs::read_to_string(dir.join("docs").join("trees").join("tree_master.txt")).unwrap();
        assert!(tree.contains("new_fn()"), "tree not synced on redo:\n{tree}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sessions_hand_off_between_machines_through_portable_manifests() {
        let dir = std::env::temp_dir().join(format!("harness-portable-test-{}", std::process::id()));
        let other = std::env::temp_dir().join(format!("harness-portable-other-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&other);
        fs::create_dir_all(&dir).unwrap();
        let mpath = dir.join(harness_core::storage::project_dir_name(&dir)).join("sessions").join("beta.json");

        let split = "@SCRIPT [P: split]\n@SESSION alpha | build x\n@SPLIT beta | do y | | brief text\n";
        execute_native(split, &dir).unwrap();
        let m: PortableSessionManifest = serde_json::from_str(&fs::read_to_string(&mpath).unwrap()).unwrap();
        assert_eq!((m.status.as_str(), m.created_by.as_str(), m.brief.as_str(), m.aim.as_str()), ("unclaimed", "alpha", "brief text", "do y"));

        // the hand-off was made on another machine, with two files left uncommitted there
        let moved = PortableSessionManifest { machine: "other-pc-zz".to_string(), dirty_files: 2, ..m };
        fs::write(&mpath, serde_json::to_string(&moved).unwrap()).unwrap();
        let out = execute_native("@SCRIPT [P: claim]\n@SESSION beta | do y\n", &dir).unwrap();
        assert!(out.contains("=== CLAIMED: this chat now holds session beta, set up by alpha"), "{out}");
        assert!(out.contains("MOVED MACHINE: session beta last ran on other-pc-zz") && out.contains("2 uncommitted file(s)"), "{out}");
        let m: PortableSessionManifest = serde_json::from_str(&fs::read_to_string(&mpath).unwrap()).unwrap();
        assert_eq!(m.status, "active");
        let again = execute_native("@SCRIPT [P: again]\n@SESSION beta | do y\n", &dir).unwrap();
        assert!(!again.contains("CLAIMED"), "an active session is claimed only once:\n{again}");

        execute_native("@SCRIPT [P: unclaim]\n@SESSION beta | do y\n@UNCLAIM going home\n", &dir).unwrap();
        let m: PortableSessionManifest = serde_json::from_str(&fs::read_to_string(&mpath).unwrap()).unwrap();
        assert_eq!((m.status.as_str(), m.brief.as_str()), ("unclaimed", "going home"));

        // a checkout that has only the pulled manifest lists the session
        fs::create_dir_all(other.join(harness_core::storage::project_dir_name(&other)).join("sessions")).unwrap();
        fs::copy(&mpath, other.join(harness_core::storage::project_dir_name(&other)).join("sessions").join("beta.json")).unwrap();
        let listed = execute_native("@SCRIPT [P: list]\n@SESSIONS\n", &other).unwrap();
        assert!(listed.contains("beta [portable: unclaimed on"), "{listed}");

        execute_native("@SCRIPT [P: end]\n@SESSION beta | do y\n@SESSION_END\n", &dir).unwrap();
        assert!(!mpath.exists(), "@SESSION_END removes the manifest");
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&other);
    }

    #[test]
    fn executes_read_and_edit_script_end_to_end() {
        let dir = std::env::temp_dir().join(format!("harness-native-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let script = concat!(
            "@SCRIPT [CD: native e2e]\n",
            "@NEW_FILE /demo.py\n",
            "def add(a, b):\n",
            "    return a + b\n",
            "@END_NEW_FILE\n",
            "@FILE /demo.py\n",
            "@HUNK add | multiply instead\n",
            "=== OLD ===\n",
            "    return a + b\n",
            "=== NEW ===\n",
            "    return a * b\n",
            "=== END ===\n",
            "@TEXT_REPLACE /demo.py\n",
            "=== OLD ===\n",
            "def add\n",
            "=== NEW ===\n",
            "def mul\n",
            "=== END ===\n",
            "@LIST_DIR /\n",
            "@PROBE /demo.py | Scope | mul\n",
            "@GREP return | in *.py\n",
            "@RENAME /demo.py -> /math_ops.py\n",
            "@DELETE_FILE /math_ops.py\n",
        );

        let out = execute_native(script, &dir).unwrap();
        assert!(out.contains("=== EXECUTION SCORECARD ==="));
        assert!(out.contains("def mul(a, b):"));
        assert!(out.contains("return a * b"));
        assert!(!dir.join("math_ops.py").exists());
        assert!(dir.join(".git/llm_harness/trash/math_ops.py").is_file());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn native_handshake_and_cross_store_webui_parity() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-pure-rust-{nanos}"));
        fs::create_dir_all(dir.join(harness_core::storage::project_dir_name(&dir))).unwrap();
        fs::create_dir_all(dir.join(".git/llm_harness")).unwrap();
        fs::write(dir.join(harness_core::storage::project_dir_name(&dir)).join("goal.md"), "Ship pure-Rust harness\n").unwrap();
        fs::write(
            dir.join(harness_core::storage::project_dir_name(&dir)).join("notes.md"),
            "<!-- llm_harness_notes_next_id: 10 -->\n- [N009] [pin: *] Keep Rust canonical\n",
        )
        .unwrap();

        let script = concat!(
            "@SCRIPT [PN: pure-rust handshake & state]\n",
            "@SESSION rust-ui | Build Web UI | tags: rust, web\n",
            "@HANDSHAKE\n",
            "@NOTE_ADD own | Todo: finish cutover || Zero Python\n",
            "@NOTE_EDIT N010 Todo: finish cutover || Verified in Rust\n",
            "@CONTRACT rust/** | Pure Rust only\n",
            "@CONTRACTS\n",
            "@NOTE_LIST N010\n",
            "@MESSAGE worker-b | Ready for claim\n",
        );
        let out = execute_native(script, &dir).unwrap();
        assert!(out.contains("=== HANDSHAKE (Pure-Rust llm_harness"), "{out}");
        assert!(out.contains("Goal: Ship pure-Rust harness"), "{out}");
        assert!(out.contains("[NOTE ADDED] N010") && out.contains("[NOTE EDITED] N010"), "{out}");
        assert!(out.contains("[CONTRACT ADDED] C001"), "{out}");
        assert!(out.contains("Verified in Rust"), "{out}");

        let ui = harness_desk::web::build_ui_state(&dir);
        let s = ui.sessions.iter().find(|x| x.name == "rust-ui").unwrap();
        assert_eq!(s.aim, "Build Web UI");
        assert_eq!(ui.active_contracts, 1);
        assert!(ui.messages.iter().any(|m| m.id == "M-001" && m.to == "worker-b"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn team_propose_show_and_approve_end_to_end() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-team-e2e-{nanos}"));
        fs::create_dir_all(dir.join(".git/llm_harness")).unwrap();
        fs::create_dir_all(dir.join(harness_core::storage::project_dir_name(&dir))).unwrap();

        let propose = concat!(
            "@SCRIPT [P: propose team]\n",
            "@SESSION lead-1 | Lead team\n",
            "@TEAM propose Parallel M3 port\n",
            "new w-git | worker | claude-code | Port git | rust/crates/harness-git/**\n",
            "@END_TEAM\n",
        );
        let out = execute_native(propose, &dir).unwrap();
        assert!(out.contains("[TEAM PROPOSED]"), "{out}");
        assert!(out.contains("=== TEAM PROPOSAL ==="), "{out}");
        assert!(out.contains("[NEW] w-git | role: worker | host: claude-code"), "{out}");

        let show = execute_native("@SCRIPT [P: show]\n@SESSION lead-1 | Lead team\n@TEAM show\n", &dir).unwrap();
        assert!(show.contains("status: pending"), "{show}");

        // Approve directly (outside auto-shell)
        std::env::remove_var("LLM_HARNESS_AGENT");
        let approved = execute_native("@SCRIPT [P: approve]\n@SESSION lead-1 | Lead team\n@TEAM approve\n", &dir).unwrap();
        assert!(approved.contains("[TEAM APPROVED]") && approved.contains("created w-git"), "{approved}");

        let prop = harness_desk::web::load_team_proposal(&dir).unwrap();
        assert_eq!(prop.status, "approved");
        // Verify leader wakeup message was delivered on approve
        let ui = harness_desk::web::build_ui_state(&dir);
        assert!(
            ui.messages
                .iter()
                .any(|m| m.to == "lead-1" && m.body.contains("[TEAM APPROVED]")),
            "expected leader wakeup message, got: {:?}",
            ui.messages
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn split_prefetch_suppressed_on_queue_and_runs_once_on_claim() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-prefetch-e2e-{nanos}"));
        fs::create_dir_all(dir.join(".git/llm_harness")).unwrap();
        fs::create_dir_all(dir.join(harness_core::storage::project_dir_name(&dir))).unwrap();
        fs::write(dir.join("hello.txt"), "line one\nPREFETCH_MARKER_42\nline three\n").unwrap();

        let split_script = concat!(
            "@SCRIPT [P: split with prefetch]\n",
            "@SESSION lead-1 | Split task\n",
            "@PREFETCH child-1\n",
            "@PROBE /hello.txt | Lines | 1-3\n",
            "@END_PREFETCH\n",
        );
        let split_out = execute_native(split_script, &dir).unwrap();
        assert!(split_out.contains("[PREFETCH QUEUED] child-1: 1 read-only op(s)"), "{split_out}");
        assert!(!split_out.contains("PREFETCH_MARKER_42"), "splitter output must suppress prefetch content: {split_out}");

        // Claiming child-1 automatically executes the queued read-only probe
        let claim_out = execute_native("@SCRIPT [P: claim]\n@SESSION child-1 | Start work\n", &dir).unwrap();
        assert!(claim_out.contains("=== PREFETCH RESULTS (1 read-only op(s) for child-1) ==="), "{claim_out}");
        assert!(claim_out.contains("PREFETCH_MARKER_42"), "{claim_out}");

        // Subsequent run under child-1 must not re-run prefetch
        let second_out = execute_native("@SCRIPT [P: next]\n@SESSION child-1 | Continue\n", &dir).unwrap();
        assert!(!second_out.contains("PREFETCH RESULTS"), "prefetch should run only once: {second_out}");

        // Bare @PREFETCH right before @UNCLAIM defaults to the current session and warms the next chat on claim
        let unclaim_script = concat!(
            "@SCRIPT [P: unclaim with prefetch]\n",
            "@SESSION child-1 | Continue\n",
            "@PREFETCH\n",
            "@PROBE /hello.txt | Lines | 2-2\n",
            "@END_PREFETCH\n",
            "@UNCLAIM Decisions: keep hello.txt. Left: finish work.\n",
        );
        let unclaim_out = execute_native(unclaim_script, &dir).unwrap();
        assert!(unclaim_out.contains("[PREFETCH QUEUED] child-1: 1 read-only op(s)"), "{unclaim_out}");
        assert!(!unclaim_out.contains("PREFETCH_MARKER_42"), "{unclaim_out}");

        let resume_out = execute_native("@SCRIPT [P: resume]\n@SESSION child-1 | Resume work\n", &dir).unwrap();
        assert!(resume_out.contains("=== PREFETCH RESULTS (1 read-only op(s) for child-1) ==="), "{resume_out}");
        assert!(resume_out.contains("PREFETCH_MARKER_42"), "{resume_out}");

        let _ = fs::remove_dir_all(&dir);
    }
}
