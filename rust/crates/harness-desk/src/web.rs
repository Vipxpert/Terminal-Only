// /llm_harness/rust/crates/harness-desk/src/web.rs
//! Terminal-Only Web UI server & Phase 1 static bundle exporter (`C004`, `docs/specs/web-ui.md`).
//! Zero external HTTP crate dependencies: uses `std::net::TcpListener` bound to `127.0.0.1`
//! by default (opt-in `--lan` -> `0.0.0.0`) with a per-run bearer token.

use crate::queue::{append_desk_done, list_pending, own_state_dir, queue_dir, shared_state_dir, sibling_checkouts, DeskItem};
use crate::runner::{run_shell_capture_with_timeout, RunOutcome};
use crate::trust::{
    apply_review_action, list_checkpoint_commits, start_trust, stop_trust, ReviewAction,
    TrustRecord, TrustStore,
};
use globset::Glob;
use harness_core::hunk::write_atomic;
use harness_core::session::{
    resolve_portable_mode, resolve_work_mode, LocalOverrides, PortableSessionMode, ProjectPolicy,
    WorkMode,
};
use harness_git::git::{git_current_branch, git_status_porcelain};
use harness_git::messages::MessageQueue;
use harness_git::scope::{resolve_role_or_lens, ScopeClaim, SessionRecord, SessionRegistry};
use harness_rules::contracts::ContractStore;
use harness_rules::notes::{add_note, parse_notes, remove_note};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::hash_map::RandomState;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_BODY_BYTES: usize = 256 * 1024;
const EMBEDDED_LOGO: &[u8] = include_bytes!("../../../../docs/assets/logo.png");
const EMBEDDED_SPA: &str = include_str!("ui.html");

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiPoint {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiSession {
    pub name: String,
    pub aim: String,
    pub brief: String,
    pub roles: Vec<String>,
    pub lens: Option<String>,
    pub scope_aim: String,
    pub scope_paths: Vec<String>,
    pub dirty_files: Vec<String>,
    pub status: String,
    pub unclaimed: bool,
    pub parent: Option<String>,
    pub last_script: String,
    pub last_active_ms: u64,
    pub machine: String,
    pub host: String,
    /// The session that set this one up, when the owner talks to it directly, so it stands under them and not under that session.
    pub set_up_by: Option<String>,
    pub chat_link: String,
    /// How its chat runs: "auto-shell" (a host runs it, it has a host session id), "manual" (only a chat address), or "" when unknown.
    pub kind: String,
    /// The knowledge tags the session record keeps (its @SESSION line's '| tags:').
    pub tags: Vec<String>,
    /// Its job in words (such as "page developer"), from the record of a worker an approved team opened; the record's role stays the privilege.
    pub job: String,
    /// The names of the skills it holds.
    pub skills: Vec<String>,
    /// The harness's suggestion for a session without a job; never the role itself.
    pub job_hint: String,
    /// What the role owes and how far it is (working, waiting, delivered, handed, ended); None when the record has none.
    pub duty: Option<UiDuty>,
    /// Every role it holds, the first being the headline and the colour (docs/specs/team-and-roles.md 1); an older record's job and duty read as a list of one, and job and duty above stay the first entry's.
    pub jobs: Vec<UiJob>,
    /// Its area in free words, empty when the record has none.
    pub area: String,
    /// Its older names, each leading to it (a hand-over to an old name still finds this card).
    pub aliases: Vec<String>,
    /// A new name it asks for, waiting for the owner's yes or no; None when it asks for none.
    pub rename: Option<UiRename>,
    /// The folder it works in when that is another checkout of this repository; empty for this one.
    pub checkout: String,
    pub contract_ids: Vec<String>,
    pub unread_in: usize,
    pub unread_out: usize,
    pub pos_h: UiPoint,
    pub pos_v: UiPoint,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiContract {
    pub id: String,
    pub advisor: String,
    pub paths: Vec<String>,
    pub target_glob: String,
    pub body: String,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiMessage {
    pub id: String,
    pub from: String,
    pub to: String,
    pub body: String,
    pub acked: bool,
    pub stage: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiCommit {
    pub sha: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiTrust {
    pub active: Option<TrustRecord>,
    pub commits: Vec<UiCommit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiDeskDone {
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub approved: bool,
    #[serde(default)]
    pub exit: i32,
    #[serde(default)]
    pub at: u64,
    #[serde(default)]
    pub output: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiNote {
    pub id: String,
    pub owner: String,
    pub body: String,
    pub brief: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiSettings {
    pub work_mode: String,
    pub portable_sessions: String,
    pub steward: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TeamMember {
    pub name: String,
    #[serde(default = "default_team_role")]
    pub role: String,
    #[serde(default)]
    pub aim: String,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default = "default_team_host")]
    pub host: String,
    /// `"new"` (open a new worker/session) or `"reuse"` (assign an existing idle chat).
    #[serde(default = "default_team_mode")]
    pub mode: String,
    #[serde(default)]
    pub reuse_session: Option<String>,
    /// The engine's other member fields (why, skills, prefetch...), kept as they are.
    // Comment (invariant): the engine compares what the owner was shown with what is approved, so a page save must hand back every field it does not edit.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

// Comment (decision): leader PM-312: a member's role is a role, never a privilege, so one saved without a role is a developer, the role 'worker' stands for
fn default_team_role() -> String {
    "developer".to_string()
}

fn default_team_host() -> String {
    "claude-code".to_string()
}

fn default_team_mode() -> String {
    "new".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TeamProposal {
    #[serde(default = "default_team_id")]
    pub id: String,
    #[serde(default)]
    pub leader: String,
    #[serde(default)]
    pub note: String,
    #[serde(default = "default_team_status")]
    pub status: String,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub members: Vec<TeamMember>,
    /// The engine's other proposal fields (candidates...), passed to the page and kept on a save.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

fn default_team_id() -> String {
    "team-1".to_string()
}

fn default_team_status() -> String {
    "pending".to_string()
}

/// The project's memory folder (goal, notes, contracts, git.json, portable sessions), by the name the engine uses for it.
// Comment (invariant): harness_core::storage names the folder in one place (.llm_harness, or .terminal-only once moved); the home ~/.llm_harness and .git/terminal-only keep their names.
fn mem_dir(ws: &Path) -> PathBuf {
    ws.join(harness_core::storage::project_dir_name(ws))
}

/// Where the page draws one member of the pending team proposal, laid out with the real sessions.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct UiTeamPos {
    pub parent: Option<String>,
    pub pos_h: UiPoint,
    pub pos_v: UiPoint,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiState {
    pub project: String,
    pub workspace: String,
    pub is_current: bool,
    pub goal: String,
    pub branch: String,
    pub last_active_ms: u64,
    pub dirty: bool,
    pub dirty_count: usize,
    pub has_waiting: bool,
    pub has_dirty: bool,
    pub has_unwrapped: bool,
    pub goal_pos_h: UiPoint,
    pub goal_pos_v: UiPoint,
    pub sessions: Vec<UiSession>,
    pub waiting: Vec<DeskItem>,
    pub desk_done: Vec<UiDeskDone>,
    pub trust: UiTrust,
    pub active_contracts: usize,
    pub unread_messages: usize,
    pub contracts: Vec<UiContract>,
    pub messages: Vec<UiMessage>,
    pub notes: Vec<UiNote>,
    pub settings: UiSettings,
    /// The open proposal the page shows: the one its 'N open: next' chose, else the newest.
    pub team_proposal: Option<TeamProposal>,
    /// Every open proposal, newest first: id, leader, note, member count, and why it is outdated (null while it can be approved).
    pub team_open: Vec<serde_json::Value>,
    /// The session that holds the project's git duty (docs/specs/team-and-roles.md 1d), from the shared state's 'git_holder'; None when it has none.
    pub git_holder: Option<UiGitHolder>,
    /// The project's groups as the engine keeps them, each member with its checkout's folder name.
    pub groups: Vec<serde_json::Value>,
    /// The card positions the user set by hand on this machine.
    pub page_layout: PageLayout,
    /// Per layout ("horizontal", "vertical"): every card's spot by page id when the user's own layout shows; empty when nothing was saved.
    pub page_restored: BTreeMap<String, BTreeMap<String, UiPoint>>,
    /// The project's memory folder name, for the page's own wording.
    pub project_dir: String,
    /// One slot per member of a pending proposal, in member order; empty otherwise.
    pub team_positions: Vec<UiTeamPos>,
    pub reusable_sessions: Vec<String>,
    /// The roles Set role suggests, from the engine's definitions.
    pub role_choices: Vec<UiRoleChoice>,
}

/// How far a message got, by its slowest reader: sent (nobody has read it), delivered (read, not answered), else that reader's answer (acked, accepted, rejected...).
fn msg_stage<'a>(acked: bool, receipts: impl IntoIterator<Item = &'a serde_json::Value>) -> String {
    let states: Vec<&str> = receipts.into_iter().map(|r| r.get("state").and_then(|s| s.as_str()).unwrap_or("queued")).collect();
    let open = |s: &str| !acked && states.contains(&s);
    if open("queued") || (states.is_empty() && !acked) {
        return "sent".into();
    }
    if open("delivered") {
        return "delivered".into();
    }
    match states.first() {
        Some(s) if !["ack", "queued", "delivered"].contains(s) => s.to_string(),
        _ => "acked".into(),
    }
}

fn sessions_store_path(workspace: &Path) -> PathBuf {
    own_state_dir(workspace).join("sessions.json")
}

fn messages_store_path(workspace: &Path) -> PathBuf {
    own_state_dir(workspace).join("messages_rs.json")
}

pub fn home_harness_dir() -> Option<PathBuf> {
    if let Some(custom) = std::env::var_os("LLM_HARNESS_HOME") {
        return Some(PathBuf::from(custom));
    }
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|h| PathBuf::from(h).join(".llm_harness"))
}

fn norm_ws_key(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('/', "\\");
    raw.trim_end_matches('\\').to_ascii_lowercase()
}

fn norm_rel_path(raw: &str) -> String {
    let main_part = raw.split('#').next().unwrap_or(raw);
    main_part
        .trim()
        .trim_start_matches('/')
        .replace('\\', "/")
}

fn strip_ansi(text: &str) -> String {
    let Ok(re) = Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]") else {
        return text.to_string();
    };
    re.replace_all(text, "").into_owned()
}

fn split_note_layers(body: &str) -> (String, String) {
    if let Some((b, d)) = body.split_once(" || ") {
        (b.trim().to_string(), d.trim().to_string())
    } else {
        (body.trim().to_string(), String::new())
    }
}

fn normalize_note_entry(id: String, raw_owner: String, raw_body: String) -> UiNote {
    let mut owner = raw_owner.trim().to_string();
    let mut clean_body = raw_body.trim().to_string();
    // Comment (workaround): harness.py encodes pinned/session notes as `- [N008] [own: sess] | body` or `- [N011] [pin: *] body`.
    while clean_body.starts_with('[') {
        let Some(end) = clean_body.find(']') else {
            break;
        };
        let tag = clean_body[1..end].trim();
        if !(tag.starts_with("own:") || tag.starts_with("pin:") || tag == "own") {
            break;
        }
        if owner.is_empty() {
            owner = tag.to_string();
        } else {
            owner = format!("{owner}, {tag}");
        }
        let rest = clean_body[end + 1..].trim_start();
        clean_body = rest.strip_prefix('|').unwrap_or(rest).trim().to_string();
    }
    let (brief, detail) = split_note_layers(&clean_body);
    UiNote {
        id,
        owner,
        body: clean_body,
        brief,
        detail,
    }
}

pub fn add_note_preserving_format(workspace: &Path, owner: &str, body: &str) -> Result<UiNote, String> {
    let path = mem_dir(workspace).join("notes.md");
    let existing = fs::read_to_string(&path).unwrap_or_default();
    let re_counter = Regex::new(r"<!--\s*llm_harness_notes_next_id:\s*(\d+)\s*-->").unwrap();
    if let Some(cap) = re_counter.captures(&existing) {
        let cur_next = cap[1].parse::<u32>().unwrap_or(1);
        let max_existing = parse_notes(&existing)
            .iter()
            .filter_map(|n| n.id.strip_prefix('N')?.parse::<u32>().ok())
            .max()
            .unwrap_or(0);
        let id_num = cur_next.max(max_existing + 1);
        let id = format!("N{:03}", id_num);
        let new_next = id_num + 1;
        let updated_head = re_counter
            .replace(
                &existing,
                format!("<!-- llm_harness_notes_next_id: {new_next} -->"),
            )
            .into_owned();
        let prefix = if owner.is_empty() || owner == "user" {
            String::new()
        } else if owner.starts_with("own") || owner.starts_with("pin:") {
            format!("[{owner}] ")
        } else {
            format!("({owner}) ")
        };
        let mut out = updated_head;
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&format!("- [{id}] {prefix}{}\n", body.trim()));
        write_atomic(&path, out.as_bytes())?;
        return Ok(normalize_note_entry(
            id,
            if owner == "user" { String::new() } else { owner.to_string() },
            body.trim().to_string(),
        ));
    }
    let n = add_note(workspace, owner, body)?;
    Ok(normalize_note_entry(n.id, n.owner, n.body))
}

pub fn edit_note_preserving_format(
    workspace: &Path,
    id: &str,
    new_body: &str,
) -> Result<Option<UiNote>, String> {
    let clean_body = new_body.trim();
    if clean_body.is_empty() {
        return Err("note body cannot be empty".to_string());
    }
    let path = mem_dir(workspace).join("notes.md");
    let Ok(existing) = fs::read_to_string(&path) else {
        return Ok(None);
    };
    let target_id = id.trim().to_ascii_uppercase();
    let needle = format!("- [{target_id}]");
    let mut updated_lines = Vec::new();
    let mut edited: Option<UiNote> = None;
    for raw in existing.lines() {
        let line = raw.trim_end_matches('\r');
        if edited.is_none() && line.trim_start().to_ascii_uppercase().starts_with(&needle) {
            let after_id = line.trim_start()[needle.len()..].trim_start();
            let mut prefix_tags = Vec::new();
            let mut cursor = after_id;
            if !clean_body.starts_with('[') && !clean_body.starts_with('(') {
                if cursor.starts_with('(') {
                    if let Some(end) = cursor.find(')') {
                        prefix_tags.push(cursor[..=end].to_string());
                        cursor = cursor[end + 1..].trim_start();
                    }
                }
                while cursor.starts_with('[') {
                    let Some(end) = cursor.find(']') else {
                        break;
                    };
                    let inner = cursor[1..end].trim();
                    if !(inner.starts_with("own") || inner.starts_with("pin:")) {
                        break;
                    }
                    prefix_tags.push(cursor[..=end].to_string());
                    let rest = cursor[end + 1..].trim_start();
                    cursor = rest.strip_prefix('|').unwrap_or(rest).trim_start();
                }
            }
            let prefix_str = if prefix_tags.is_empty() {
                String::new()
            } else {
                format!("{} ", prefix_tags.join(" "))
            };
            let rebuilt_rest = format!("{prefix_str}{clean_body}");
            updated_lines.push(format!("- [{target_id}] {rebuilt_rest}"));
            let parsed_one = parse_notes(&format!("- [{target_id}] {rebuilt_rest}\n"));
            edited = parsed_one
                .into_iter()
                .next()
                .map(|n| normalize_note_entry(n.id, n.owner, n.body))
                .or_else(|| Some(normalize_note_entry(target_id.clone(), String::new(), clean_body.to_string())));
        } else {
            updated_lines.push(line.to_string());
        }
    }
    let Some(note) = edited else {
        return Ok(None);
    };
    let mut out = updated_lines.join("\n");
    out.push('\n');
    write_atomic(&path, out.as_bytes())?;
    Ok(Some(note))
}

pub fn remove_note_preserving_format(workspace: &Path, id: &str) -> Result<bool, String> {
    let path = mem_dir(workspace).join("notes.md");
    let Ok(existing) = fs::read_to_string(&path) else {
        return Ok(false);
    };
    if existing.contains("llm_harness_notes_next_id:") {
        let needle = format!("- [{}]", id.trim().to_ascii_uppercase());
        let mut kept = Vec::new();
        let mut removed = false;
        for raw in existing.lines() {
            let line = raw.trim_end_matches('\r');
            if line.trim_start().to_ascii_uppercase().starts_with(&needle) {
                removed = true;
            } else {
                kept.push(line);
            }
        }
        if !removed {
            return Ok(false);
        }
        let mut out = kept.join("\n");
        out.push('\n');
        write_atomic(&path, out.as_bytes())?;
        return Ok(true);
    }
    remove_note(workspace, id)
}

fn glob_matches_path(pattern: &str, candidate: &str) -> bool {
    let pat = norm_rel_path(pattern);
    let cand = norm_rel_path(candidate);
    if pat.is_empty() || cand.is_empty() {
        return false;
    }
    if pat == cand {
        return true;
    }
    let prefix = pat
        .strip_suffix("/**")
        .or_else(|| pat.strip_suffix("/*"))
        .unwrap_or(&pat);
    if !prefix.contains('*') && !prefix.contains('?') {
        if cand == prefix || cand.starts_with(&format!("{prefix}/")) {
            return true;
        }
    }
    if let Ok(g) = Glob::new(&pat) {
        if g.compile_matcher().is_match(&cand) {
            return true;
        }
    }
    false
}

fn load_notes(workspace: &Path) -> Vec<UiNote> {
    let raw = fs::read_to_string(mem_dir(workspace).join("notes.md"))
        .unwrap_or_default();
    if raw.trim().is_empty() {
        return Vec::new();
    }
    let parsed = parse_notes(&raw);
    if !parsed.is_empty() {
        return parsed
            .into_iter()
            .map(|n| normalize_note_entry(n.id, n.owner, n.body))
            .collect();
    }
    // Comment (workaround): parse legacy Python notes.md formats (`## N004 ...`, `- N004: ...`, or `- **N004** ...`) when bracketed `- [N001]` lines are absent.
    let re_head = Regex::new(r"^(?:##+|[-*])\s+\*?\*?\[?(N\d{3,})\]?\*?\*?(?:\s*\(([^)]*)\))?[:\s-]*(.*)$").unwrap();
    let mut notes: Vec<UiNote> = Vec::new();
    let mut cur: Option<(String, String, Vec<String>)> = None;
    for raw_line in raw.lines() {
        let line = raw_line.trim_end_matches('\r');
        if let Some(cap) = re_head.captures(line.trim()) {
            if let Some((id, owner, lines)) = cur.take() {
                let body = lines.join(" ").trim().to_string();
                if !body.is_empty() {
                    let (brief, detail) = split_note_layers(&body);
                    notes.push(UiNote { id, owner, body, brief, detail });
                }
            }
            let id = cap[1].to_string();
            let owner = cap.get(2).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
            let first = cap.get(3).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
            let mut lines = Vec::new();
            if !first.is_empty() {
                lines.push(first);
            }
            cur = Some((id, owner, lines));
        } else if let Some((_, _, ref mut lines)) = cur {
            let t = line.trim();
            if !t.is_empty() && !t.starts_with("# ") {
                lines.push(t.to_string());
            }
        }
    }
    if let Some((id, owner, lines)) = cur {
        let body = lines.join(" ").trim().to_string();
        if !body.is_empty() {
            let (brief, detail) = split_note_layers(&body);
            notes.push(UiNote { id, owner, body, brief, detail });
        }
    }
    notes
}

fn summarize_script_label(script: &str) -> String {
    for raw in script.lines() {
        let t = raw.trim();
        if t.is_empty() || t.starts_with("@SESSION ") || t.starts_with("@WORKSPACE ") {
            continue;
        }
        if let Some(rest) = t.strip_prefix("@SCRIPT ") {
            return rest.trim().to_string();
        }
        return t.chars().take(120).collect();
    }
    "script".to_string()
}

fn load_merged_waiting(workspace: &Path) -> Vec<DeskItem> {
    list_pending(workspace)
}

/// Latest completed desk/user runs (newest first, capped at 30), merging `desk_done.jsonl`,
/// live `.git/terminal-only/desk/*.done.json`, and `~/.llm_harness/user_runs.json`.
fn load_desk_done(workspace: &Path) -> Vec<UiDeskDone> {
    let mut items: Vec<UiDeskDone> = Vec::new();
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();

    let jsonl_path = shared_state_dir(workspace).join("desk_done.jsonl");
    if let Ok(raw) = fs::read_to_string(&jsonl_path) {
        for line in raw.lines() {
            let t = line.trim();
            if t.is_empty() {
                continue;
            }
            if let Ok(d) = serde_json::from_str::<UiDeskDone>(t) {
                if !d.id.is_empty() {
                    seen_ids.insert(d.id.clone());
                }
                items.push(d);
            }
        }
    }

    let desk_dir = shared_state_dir(workspace).join("desk");
    if let Ok(rd) = fs::read_dir(&desk_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            let Some(fname) = p.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !fname.ends_with(".done.json") {
                continue;
            }
            let stem = fname.trim_end_matches(".done.json");
            let Ok(raw) = fs::read_to_string(&p) else {
                continue;
            };
            let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
                continue;
            };
            let req_val = fs::read_to_string(desk_dir.join(format!("{stem}.json")))
                .ok()
                .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
            let id = req_val
                .as_ref()
                .and_then(|r| r.get("id").and_then(|x| x.as_str()))
                // Comment (invariant): a done file is named <session>.<id>, so with no request file its id is the part after the first dot, the id desk_done.jsonl keeps for the same run
                .unwrap_or_else(|| stem.split_once('.').map_or(stem, |(_, i)| i))
                .to_string();
            if !seen_ids.insert(id.clone()) {
                continue;
            }
            let session = req_val
                .as_ref()
                .and_then(|r| r.get("session").and_then(|x| x.as_str()).map(|s| s.to_string()))
                .or_else(|| stem.split_once('.').map(|(s, _)| s.to_string()));
            let label = req_val
                .as_ref()
                .and_then(|r| {
                    r.get("script")
                        .or_else(|| r.get("command"))
                        .and_then(|x| x.as_str())
                        .map(summarize_script_label)
                })
                .unwrap_or_else(|| id.clone());
            let state = val.get("state").and_then(|x| x.as_str()).unwrap_or("ran");
            let approved = !matches!(state, "denied" | "rejected" | "cancelled");
            let exit = val.get("exit").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
            let at = val.get("at").and_then(|x| x.as_f64()).unwrap_or(0.0) as u64;
            let output = val
                .get("output")
                .and_then(|x| x.as_array())
                .map(|arr| {
                    let tail: Vec<String> = arr
                        .iter()
                        .rev()
                        .take(32)
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .filter_map(|v| v.as_str().map(strip_ansi))
                        .collect();
                    tail.join("\n")
                })
                .unwrap_or_default();
            items.push(UiDeskDone {
                session,
                id,
                label,
                approved,
                exit,
                at,
                output,
            });
        }
    }

    if let Some(home) = home_harness_dir() {
        let ur_path = home.join("user_runs.json");
        if let Ok(raw) = fs::read_to_string(&ur_path) {
            if let Ok(serde_json::Value::Object(map)) = serde_json::from_str(&raw) {
                let target_key = norm_ws_key(workspace);
                for (k, v) in map {
                    if norm_ws_key(Path::new(&k)) != target_key {
                        continue;
                    }
                    if let Some(arr) = v.as_array() {
                        for (idx, run) in arr.iter().rev().take(15).enumerate() {
                            let at = run.get("at").and_then(|x| x.as_f64()).unwrap_or(0.0) as u64;
                            let id = format!("ur-{at}-{idx}");
                            if !seen_ids.insert(id.clone()) {
                                continue;
                            }
                            let label = run
                                .get("what")
                                .and_then(|x| x.as_str())
                                .unwrap_or("terminal run")
                                .to_string();
                            let session = run
                                .get("session")
                                .and_then(|x| x.as_str())
                                .filter(|s| !s.is_empty())
                                .map(|s| s.to_string());
                            let output = run
                                .get("lines")
                                .and_then(|x| x.as_array())
                                .map(|lines| {
                                    lines
                                        .iter()
                                        .take(24)
                                        .filter_map(|l| l.as_str().map(strip_ansi))
                                        .collect::<Vec<_>>()
                                        .join("\n")
                                })
                                .unwrap_or_default();
                            items.push(UiDeskDone {
                                session,
                                id,
                                label,
                                approved: true,
                                exit: 0,
                                at,
                                output,
                            });
                        }
                    }
                }
            }
        }
    }

    items.sort_by(|a, b| b.at.cmp(&a.at));
    items.truncate(30);
    items
}

fn load_merged_contracts(workspace: &Path) -> Vec<UiContract> {
    let mut by_id: BTreeMap<String, UiContract> = BTreeMap::new();
    let rs_store = ContractStore::load(&mem_dir(workspace).join("contracts_rs.json"));
    for c in rs_store.contracts {
        let paths: Vec<String> = c
            .target_glob
            .split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
        by_id.insert(
            c.id.clone(),
            UiContract {
                id: c.id,
                advisor: c.advisor,
                paths,
                target_glob: c.target_glob,
                body: c.body,
                active: c.active,
            },
        );
    }

    let py_path = mem_dir(workspace).join("contracts.json");
    if let Ok(raw) = fs::read_to_string(&py_path) {
        if let Ok(serde_json::Value::Object(map)) = serde_json::from_str(&raw) {
            for (id, val) in map {
                if by_id.contains_key(&id) {
                    continue;
                }
                let advisor = val
                    .get("by")
                    .or_else(|| val.get("advisor"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("advisor")
                    .to_string();
                let paths: Vec<String> = val
                    .get("paths")
                    .and_then(|x| x.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|p| p.as_str().map(|s| s.trim().to_string()))
                            .filter(|s| !s.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
                let target_glob = if paths.is_empty() {
                    val.get("target_glob")
                        .and_then(|x| x.as_str())
                        .unwrap_or("*")
                        .to_string()
                } else {
                    paths.join(", ")
                };
                let body = val
                    .get("text")
                    .or_else(|| val.get("body"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                let kind = val.get("kind").and_then(|x| x.as_str()).unwrap_or("standing");
                let active = val
                    .get("active")
                    .and_then(|x| x.as_bool())
                    .unwrap_or(kind != "closed" && kind != "inactive");
                by_id.insert(
                    id.clone(),
                    UiContract {
                        id,
                        advisor,
                        paths,
                        target_glob,
                        body,
                        active,
                    },
                );
            }
        }
    }
    by_id.into_values().collect()
}

/// What a message id gets on a page of another checkout that has a message by the same id; the folder's name in the letters valid_id allows.
fn checkout_mark(folder: &Path) -> String {
    let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    format!("_in_{}", name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect::<String>())
}

/// This checkout's messages, with what the user and the sessions of the repository's other checkouts wrote each other.
fn load_merged_messages(workspace: &Path) -> Vec<UiMessage> {
    let mut out = checkout_messages(workspace);
    for (folder, _) in sibling_checkouts(workspace) {
        for mut m in checkout_messages(&folder) {
            if (m.from != "you" && m.to != "you") || m.id.starts_with("PM-") {
                continue;
            }
            // Comment (constraint): each checkout numbers its messages itself, so two can share an id
            if out.iter().any(|x| x.id == m.id) {
                m.id += &checkout_mark(&folder);
            }
            out.push(m);
        }
    }
    out
}

/// The same words, however their lines are broken.
fn same_words(a: &str, b: &str) -> bool {
    a.split_whitespace().eq(b.split_whitespace())
}

fn checkout_messages(workspace: &Path) -> Vec<UiMessage> {
    let mut out: Vec<UiMessage> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();

    // Comment (constraint): the reading chat marks only the engine's copy (messages.json), so how far a message sent here got is read there; the page's own copy said "sent" for ever
    let engine: serde_json::Value = fs::read_to_string(own_state_dir(workspace).join("messages.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let engine_copy = |id: &str| engine["msgs"].as_array().into_iter().flatten().find(|m| m["id"] == id);
    let rs_q = MessageQueue::load(&messages_store_path(workspace));
    for m in rs_q.messages {
        seen.insert(m.id.clone());
        let copy = engine_copy(&m.id);
        let acked = m.acked || copy.is_some_and(py_msg_is_acked);
        let stage = msg_stage(acked, copy.and_then(|c| c["receipts"].as_object()).into_iter().flat_map(|rc| rc.values()));
        out.push(UiMessage {
            id: m.id,
            from: m.from,
            to: m.to,
            body: m.body,
            acked,
            stage,
        });
    }

    let py_msg_path = own_state_dir(workspace).join("messages.json");
    if let Ok(raw) = fs::read_to_string(&py_msg_path) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
            let arr_opt = val
                .as_array()
                .or_else(|| val.get("messages").and_then(|x| x.as_array()))
                .or_else(|| val.get("msgs").and_then(|x| x.as_array()));
            if let Some(arr) = arr_opt {
                for (i, item) in arr.iter().enumerate() {
                    let id = item
                        .get("id")
                        .and_then(|x| x.as_str())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| format!("PY-{:03}", i + 1));
                    if !seen.insert(id.clone()) {
                        continue;
                    }
                    let from = item
                        .get("from")
                        .or_else(|| item.get("sender"))
                        .and_then(|x| x.as_str())
                        .unwrap_or("session")
                        .to_string();
                    let receipts_obj = item.get("receipts").and_then(|x| x.as_object());
                    let broadcast = item
                        .get("broadcast")
                        .and_then(|x| x.as_bool())
                        .unwrap_or(false);
                    let to = item
                        .get("to")
                        .or_else(|| item.get("target"))
                        .and_then(|x| x.as_str())
                        .map(|s| s.to_string())
                        .or_else(|| {
                            receipts_obj.and_then(|rc| {
                                if rc.is_empty() {
                                    None
                                } else {
                                    Some(rc.keys().cloned().collect::<Vec<_>>().join(", "))
                                }
                            })
                        })
                        .unwrap_or_else(|| if broadcast { "*".to_string() } else { "you".to_string() });
                    let body = item
                        .get("body")
                        .or_else(|| item.get("text"))
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    let acked = item
                        .get("acked")
                        .or_else(|| item.get("handled"))
                        .or_else(|| item.get("seen"))
                        .and_then(|x| x.as_bool())
                        .unwrap_or_else(|| {
                            receipts_obj
                                .filter(|rc| !rc.is_empty())
                                .map(|rc| {
                                    rc.values().all(|r| {
                                        let st = r
                                            .get("state")
                                            .and_then(|x| x.as_str())
                                            .unwrap_or("queued");
                                        !matches!(st, "queued" | "delivered")
                                    })
                                })
                                .unwrap_or(false)
                        });
                    if !body.is_empty() {
                        let stage = msg_stage(acked, receipts_obj.into_iter().flat_map(|rc| rc.values()));
                        out.push(UiMessage { id, from, to, body, acked, stage });
                    }
                }
            }
        }
    }

    if let Some(home) = home_harness_dir() {
        let pm_path = home.join("peer_messages.json");
        if let Ok(raw) = fs::read_to_string(&pm_path) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                let target_ws = norm_ws_key(workspace);
                if let Some(arr) = val.get("msgs").and_then(|x| x.as_array()) {
                    for item in arr {
                        let from_ws = item
                            .get("from_ws")
                            .and_then(|x| x.as_str())
                            .map(|s| norm_ws_key(Path::new(s)))
                            .unwrap_or_default();
                        let to_ws = item
                            .get("to_ws")
                            .and_then(|x| x.as_str())
                            .map(|s| norm_ws_key(Path::new(s)))
                            .unwrap_or_default();
                        if from_ws != target_ws && to_ws != target_ws {
                            continue;
                        }
                        let Some(id) = item.get("id").and_then(|x| x.as_str()).map(|s| s.to_string()) else {
                            continue;
                        };
                        if !seen.insert(id.clone()) {
                            continue;
                        }
                        let from = item
                            .get("from_session")
                            .or_else(|| item.get("from_alias"))
                            .and_then(|x| x.as_str())
                            .unwrap_or("peer")
                            .to_string();
                        let to = item
                            .get("to_session")
                            .or_else(|| item.get("to_alias"))
                            .and_then(|x| x.as_str())
                            .unwrap_or("peer")
                            .to_string();
                        let body = item
                            .get("text")
                            .or_else(|| item.get("body"))
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string();
                        let acked = item
                            .get("acked")
                            .or_else(|| item.get("seen"))
                            .and_then(|x| x.as_bool())
                            .unwrap_or_else(|| {
                                item.get("receipt")
                                    .and_then(|r| r.get("state"))
                                    .and_then(|s| s.as_str())
                                    .map(|st| !matches!(st, "queued" | "delivered"))
                                    .unwrap_or(false)
                            });
                        if !body.is_empty() {
                            let stage = msg_stage(acked, item.get("receipt"));
                            out.push(UiMessage { id, from, to, body, acked, stage });
                        }
                    }
                }
            }
        }
    }

    if std::env::var_os("LLM_HARNESS_HOME").is_some() || !workspace.starts_with(std::env::temp_dir()) {
        if let Some(home) = home_harness_dir() {
            let um_path = home.join("user_messages.json");
            if let Ok(raw) = fs::read_to_string(&um_path) {
                if let Ok(serde_json::Value::Object(map)) = serde_json::from_str(&raw) {
                    let target_ws = norm_ws_key(workspace);
                    for (k, val) in map {
                        if norm_ws_key(Path::new(&k)) != target_ws {
                            continue;
                        }
                        if let Some(arr) = val.as_array() {
                            for item in arr {
                                let to = item
                                    .get("session")
                                    .and_then(|x| x.as_str())
                                    .unwrap_or("")
                                    .trim()
                                    .to_string();
                                let body = item
                                    .get("text")
                                    .and_then(|x| x.as_str())
                                    .unwrap_or("")
                                    .trim()
                                    .to_string();
                                if to.is_empty() || body.is_empty() {
                                    continue;
                                }
                                if out.iter().any(|m| m.from == "you" && m.to == to && same_words(&m.body, &body)) {
                                    continue;
                                }
                                let at_ms = (item.get("at").and_then(|x| x.as_f64()).unwrap_or(0.0) * 1000.0) as u64;
                                let id = format!("UM-{at_ms}");
                                if !seen.insert(id.clone()) {
                                    continue;
                                }
                                let acked = item
                                    .get("seen")
                                    .and_then(|x| x.as_array())
                                    .map(|s| !s.is_empty())
                                    .unwrap_or(false);
                                out.push(UiMessage {
                                    id,
                                    from: "you".to_string(),
                                    to,
                                    body,
                                    acked,
                                    stage: if acked { "delivered" } else { "sent" }.to_string(),
                                });
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

fn load_merged_trust(workspace: &Path) -> UiTrust {
    let active = TrustStore::load(workspace).active;
    let commits = match active.as_ref() {
        Some(rec) if !rec.base_sha.is_empty() => list_checkpoint_commits(workspace, &rec.base_sha)
            .unwrap_or_default()
            .into_iter()
            .map(|(sha, message)| UiCommit { sha, message })
            .collect(),
        _ => Vec::new(),
    };
    UiTrust { active, commits }
}

/// Who holds the project's git duty, since when and by what.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiGitHolder {
    pub session: String,
    pub since: String,
    pub by: String,
}

/// The shared state's 'git_holder', or None when it is missing or names no session.
// Comment (decision): leader PM-277: the engine records the holder beside the page, so a field it has not written yet reads as empty, never guessed
fn read_git_holder(workspace: &Path) -> Option<UiGitHolder> {
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(shared_state_dir(workspace).join("state.json")).ok()?).ok()?;
    let g = v.get("git_holder")?.as_object()?;
    let t = |k: &str| match g.get(k) {
        Some(serde_json::Value::String(s)) => s.trim().to_string(),
        Some(serde_json::Value::Null) | None => String::new(),
        Some(o) => o.to_string(),
    };
    let session = t("session");
    (!session.is_empty()).then(|| UiGitHolder { session, since: t("since"), by: t("by") })
}

fn load_ui_settings(workspace: &Path) -> UiSettings {
    let proj_path = mem_dir(workspace).join("git.json");
    let loc_path = shared_state_dir(workspace).join("state.json");
    let proj: ProjectPolicy = fs::read_to_string(&proj_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let loc: LocalOverrides = fs::read_to_string(&loc_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let work_mode = resolve_work_mode(&proj, &loc).map_or("unset", WorkMode::word).to_string();
    let portable_sessions = match resolve_portable_mode(&proj, &loc) {
        PortableSessionMode::On => "on".to_string(),
        PortableSessionMode::Redact => "redact".to_string(),
        PortableSessionMode::Off => "off".to_string(),
    };
    let mut steward = fs::read_to_string(own_state_dir(workspace).join("steward.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.get("on").and_then(|b| b.as_bool()))
        .unwrap_or(false);
    if !steward && workspace.join("docs").join("backlog.md").is_file() {
        steward = true;
    }
    UiSettings {
        work_mode,
        portable_sessions,
        steward,
    }
}

fn normalize_roles_and_lens(
    roles_raw: Vec<String>,
    role_str: Option<&str>,
    lens_str: Option<&str>,
) -> (Vec<String>, Option<String>) {
    let mut roles: Vec<String> = roles_raw
        .into_iter()
        .filter(|r| !r.trim().is_empty())
        .collect();
    let mut lens: Option<String> = lens_str
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let Some(spec) = role_str.map(|s| s.trim()).filter(|s| !s.is_empty()) {
        for part in spec.split('+') {
            let p = part.trim();
            match p {
                "worker" | "advisor" | "leader" => {
                    if !roles.iter().any(|r| r == p) {
                        roles.push(p.to_string());
                    }
                }
                "ba" | "architect" | "qa" | "pm" => {
                    if lens.is_none() {
                        lens = Some(p.to_string());
                    }
                }
                _ => {}
            }
        }
    }
    if roles.is_empty() {
        roles = vec!["worker".to_string(), "advisor".to_string()];
    }
    (roles, lens)
}

fn status_rank(st: &str) -> u8 {
    match st {
        "waiting" => 0,
        "running" => 1,
        "unclaimed" => 2,
        "idle" => 3,
        _ => 4,
    }
}

/// The height the page's card for this session takes, by how many flag rows it shows.
/// A session's request for a new name, as the engine records it (msg-redirect PM-327: rename {to, why, at}, approved once the owner said yes while it was busy).
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct UiRename {
    pub to: String,
    pub why: String,
    pub at: String,
    /// The owner said yes while the session was busy: it takes the name once it is idle.
    pub approved: bool,
    /// The engine's one rename question (names::rename_question), as the terminal and the desk tab ask it.
    pub question: String,
}

fn read_rename(v: Option<&serde_json::Value>) -> Option<UiRename> {
    let v = v?;
    let s = |k: &str| v.get(k).map(|x| x.as_str().map(str::to_string).unwrap_or_else(|| if x.is_null() { String::new() } else { x.to_string() })).unwrap_or_default().trim().to_string();
    let to = s("to");
    (!to.is_empty()).then(|| UiRename { to, why: s("why"), at: s("at"), approved: v.get("approved").and_then(|x| x.as_bool()).unwrap_or(false), question: s("question") })
}

/// The engine's words for the owner's answer to a rename: '--session-name <session> yes' or 'no', nothing else.
fn rename_answer_words(sess: &str, answer: &str) -> Result<Vec<String>, String> {
    let (sess, answer) = (sess.trim(), answer.trim());
    if !valid_id(sess) {
        return Err("a valid session is required".into());
    }
    if answer != "yes" && answer != "no" {
        return Err("the answer to a rename is yes or no".into());
    }
    Ok(vec!["--session-name".into(), sess.into(), answer.into()])
}

/// Answers a session's rename request from its card, through the engine's own command.
// Comment (decision): msg-redirect PM-327: the engine owns the rename (it applies a yes only once the session is idle), so the page never writes the record itself
pub fn answer_session_rename(workspace: &Path, sess: &str, answer: &str) -> Result<String, String> {
    let words = rename_answer_words(sess, answer)?;
    let refs: Vec<&str> = words.iter().map(|w| w.as_str()).collect();
    let out = run_engine_command(&session_home(workspace, sess.trim()), &refs)?;
    if let Some(l) = out.lines().find(|l| l.contains("NOT CHANGED") || l.contains("REFUSED")) {
        return Err(l.trim().to_string());
    }
    Ok(out.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("answered").to_string())
}

fn est_card_h(s: &UiSession) -> i32 {
    // Comment (invariant): count every chip the page's nodeFlagsHtml draws (the app chip always, machine and tags when shown), about two to a row, or the layout puts cards on top of each other.
    let mut flags = 1i32;
    if !s.machine.is_empty() && s.kind != "manual" {
        flags += 1;
    }
    if !s.tags.is_empty() {
        flags += 1;
    }
    if !s.skills.is_empty() {
        flags += 1;
    }
    if !s.dirty_files.is_empty() {
        flags += 1;
    }
    if !s.scope_paths.is_empty() {
        flags += 1;
    }
    if s.unclaimed {
        flags += 1;
    }
    // Comment (invariant): every card now leads with its role line, plus a second line when it owes something or was handed over; the page draws both above the name.
    let owes = s.duty.as_ref().is_some_and(|d| !d.owes.is_empty() || (d.state == "handed" && !d.to.is_empty()));
    // Comment (invariant): the page adds a 'next:' line while a role waits with a due step, and one row of chips for the roles after the headline
    let due = s.jobs.iter().any(|j| j.duty.state == "waiting" && !j.duty.due.is_empty()) || s.duty.as_ref().is_some_and(|d| d.state == "waiting" && !d.due.is_empty());
    let no_role = s.job.is_empty() && !s.jobs.iter().any(|j| !j.role.is_empty());
    160 + if owes { 16 } else { 0 } + if due || no_role { 20 } else { 0 } + if s.jobs.len() > 1 { 20 } else { 0 } + if s.rename.is_some() { 20 } else { 0 } + 26 * ((flags + 1) / 2).min(3)
}

/// Lays the pending proposal's preview cards out with the real sessions (a reuse preview under the card it reuses, a new one under the leader), so they take tree slots instead of a row of their own; the real sessions keep only their new positions.
fn layout_with_team_preview(sessions: &mut Vec<UiSession>, tp: &TeamProposal) -> (UiPoint, UiPoint, Vec<UiTeamPos>) {
    let real = sessions.len();
    let known: BTreeSet<String> = sessions.iter().map(|s| s.name.clone()).collect();
    for (idx, m) in tp.members.iter().enumerate() {
        let reuse = m.reuse_session.clone().filter(|r| m.mode == "reuse" && known.contains(r));
        let parent = reuse.or_else(|| Some(tp.leader.clone()).filter(|l| known.contains(l)));
        sessions.push(UiSession {
            // Comment (invariant): a slot name no session can hold, since a reuse member may carry the reused session's own name and the layout keys parents by name.
            name: format!("team:{idx}"),
            aim: m.aim.clone(),
            brief: String::new(),
            roles: Vec::new(),
            lens: None,
            scope_aim: String::new(),
            scope_paths: m.files.clone(),
            dirty_files: Vec::new(),
            status: "waiting".to_string(),
            unclaimed: true,
            parent,
            last_script: String::new(),
            last_active_ms: 0,
            machine: String::new(),
            host: m.host.clone(),
            set_up_by: None,
            chat_link: String::new(), kind: String::new(), tags: Vec::new(), job: String::new(), skills: Vec::new(), job_hint: String::new(), duty: None, jobs: Vec::new(), area: String::new(), aliases: Vec::new(), rename: None,
            checkout: String::new(),
            contract_ids: Vec::new(),
            unread_in: 0,
            unread_out: 0,
            pos_h: UiPoint::default(),
            pos_v: UiPoint::default(),
        });
    }
    let (goal_h, goal_v) = compute_tree_positions(sessions);
    let slots = sessions
        .drain(real..)
        .map(|s| UiTeamPos { parent: s.parent, pos_h: s.pos_h, pos_v: s.pos_v })
        .collect();
    (goal_h, goal_v, slots)
}

/// A session's duty as its record keeps it (docs/specs/team-and-roles.md 1b): a missing field stays empty, so the page shows it as unknown.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiDuty {
    pub owes: String,
    pub state: String,
    pub to: String,
    pub why: String,
    pub accepted: String,
    /// What the chat says it delivered; its own report, never the owner's confirmation.
    pub result: String,
    /// The next step the role owes; the card makes it stand out while the role waits for the owner.
    pub due: String,
    pub at: String,
}

/// One role a session holds and its duty, as an entry of the record's 'jobs' keeps them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiJob {
    pub role: String,
    #[serde(flatten)]
    pub duty: UiDuty,
}

/// A record's roles, the headline first: its 'jobs' list, or else an older record's 'job' and 'duty' as a list of one; none when it has neither.
fn read_jobs(list: Option<&serde_json::Value>, job: &str, duty: Option<&UiDuty>) -> Vec<UiJob> {
    if let Some(l) = list.and_then(|x| x.as_array()).filter(|l| !l.is_empty()) {
        return l.iter().filter(|e| e.is_object()).map(|e| UiJob { role: e.get("role").and_then(|x| x.as_str()).unwrap_or("").trim().to_string(), duty: read_duty(Some(e)).unwrap_or_default() }).collect();
    }
    match duty {
        Some(d) => vec![UiJob { role: job.to_string(), duty: d.clone() }],
        None if !job.is_empty() => vec![UiJob { role: job.to_string(), duty: UiDuty::default() }],
        None => Vec::new(),
    }
}

/// One role the Set role box suggests: a duty or a lens as workflow_commands.txt defines it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiRoleChoice {
    pub name: String,
    /// "duty" (a role with a delivery and an end) or "lens:<role>".
    pub kind: String,
    pub text: String,
}

/// The roles the engine defines, duties first, each name once.
// Comment (decision): the page keeps no copy of the role list (docs/specs/team-and-roles.md 1b); it comes from the engine's own readers of workflow_commands.txt.
pub fn role_choices(rules_text: Option<&str>) -> Vec<UiRoleChoice> {
    use harness_core::engine::r3::{duty::l1_duties, roles::l1_lenses};
    let mut out: Vec<UiRoleChoice> = l1_duties(rules_text).into_iter().map(|d| UiRoleChoice { name: d.name, kind: "duty".into(), text: d.text }).collect();
    for (name, role, _tag, text) in l1_lenses(rules_text) {
        if !out.iter().any(|c| c.name == name) {
            out.push(UiRoleChoice { name, kind: format!("lens:{role}"), text });
        }
    }
    out
}

// Comment (workaround): the engine finds workflow_commands.txt beside its own program; a desk started from another program falls back to the installed copy in the home harness folder.
fn role_choices_here() -> Vec<UiRoleChoice> {
    let found = role_choices(None);
    if !found.is_empty() {
        return found;
    }
    home_harness_dir().and_then(|h| fs::read_to_string(h.join("workflow_commands.txt")).ok()).map(|t| role_choices(Some(&t))).unwrap_or_default()
}

fn read_duty(v: Option<&serde_json::Value>) -> Option<UiDuty> {
    let d = v?.as_object()?;
    let t = |k: &str| d.get(k).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    let at = match d.get("at") {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Null) | None => String::new(),
        Some(o) => o.to_string(),
    };
    Some(UiDuty { owes: t("owes"), state: t("state"), to: t("to"), why: t("why"), accepted: t("accepted"), result: t("result"), due: t("due"), at })
}

/// The words of the engine's own --session-role command that sets a session's role.
fn session_job_words(sess: &str, job: &str) -> Result<Vec<String>, String> {
    let (sess, job) = (sess.trim(), job.trim());
    if !valid_id(sess) {
        return Err("a valid session name is required".into());
    }
    if job.is_empty() || job.chars().count() > 60 || job.starts_with('-') || job.chars().any(|c| c.is_control()) {
        return Err("a role of 1 to 60 characters is required".into());
    }
    Ok(vec!["--session-role".into(), sess.into(), job.into()])
}

/// Sets a session's role from its card.
// Comment (decision): the owner's change goes through the engine's --session-role command, which checks it, never through a write to the session record here (owner, 2026-12-22).
pub fn set_session_job(workspace: &Path, sess: &str, job: &str) -> Result<String, String> {
    change_session_job(workspace, sess, "set", job, "")
}

/// The engine's --session-role words for one change: set the headline role, add one ('+role') or take one away ('-role').
fn session_job_op_words(sess: &str, op: &str, job: &str) -> Result<Vec<String>, String> {
    let mut w = session_job_words(sess, job)?;
    if job.trim().starts_with('+') {
        return Err("a role of 1 to 60 characters is required".into());
    }
    match op {
        "" | "set" => {}
        "add" => w[2] = format!("+{}", w[2]),
        "remove" => w[2] = format!("-{}", w[2]),
        _ => return Err(format!("unknown role change '{op}': set, add, remove or change")),
    }
    Ok(w)
}

/// Sets, adds, takes away or changes one of a session's roles from its card.
// Comment (decision): leader PM-290: the engine's '--session-role <session> +<role>' adds and '-<role>' takes away; changing one of several is taking it away and adding the new one, from one dialog, and both are checked before either runs
pub fn change_session_job(workspace: &Path, sess: &str, op: &str, job: &str, from: &str) -> Result<String, String> {
    if op == "change" {
        let (gone, added) = (session_job_op_words(sess, "remove", from)?, session_job_op_words(sess, "add", job)?);
        let a = run_session_role(workspace, sess, gone)?;
        let b = run_session_role(workspace, sess, added)?;
        return Ok(format!("{a}; {b}"));
    }
    run_session_role(workspace, sess, session_job_op_words(sess, op, job)?)
}

fn run_session_role(workspace: &Path, sess: &str, words: Vec<String>) -> Result<String, String> {
    let refs: Vec<&str> = words.iter().map(|w| w.as_str()).collect();
    let out = run_engine_command(&session_home(workspace, sess.trim()), &refs)?;
    if let Some(l) = out.lines().find(|l| l.contains("NOT CHANGED")) {
        return Err(l.trim().to_string());
    }
    Ok(out.lines().find(|l| l.trim_start().starts_with("SESSION ROLE")).unwrap_or("role set").trim().to_string())
}

/// The card positions the user set by hand, per layout, and the set they had before (dragging while a preset shows starts a new set).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageLayout {
    #[serde(default)]
    pub horizontal: BTreeMap<String, UiPoint>,
    #[serde(default)]
    pub vertical: BTreeMap<String, UiPoint>,
    #[serde(default)]
    pub earlier_horizontal: BTreeMap<String, UiPoint>,
    #[serde(default)]
    pub earlier_vertical: BTreeMap<String, UiPoint>,
}

/// One change to the kept layout: spots to set, keys to drop, a new set (the old becomes the earlier one), or the two sets swapped.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct LayoutSaveRequest {
    pub layout: String,
    #[serde(default)]
    pub spots: BTreeMap<String, UiPoint>,
    #[serde(default)]
    pub remove: Vec<String>,
    #[serde(default)]
    pub start_new: bool,
    #[serde(default)]
    pub swap_earlier: bool,
}

fn page_layout_path(workspace: &Path) -> PathBuf {
    // Comment (decision): kept on this machine beside team.json, per project: browser storage belongs to one address and port, so a new port lost it, and the project's memory folder is committed, so every drag would be a commit.
    shared_state_dir(workspace).join("page_layout.json")
}

pub fn load_page_layout(workspace: &Path) -> PageLayout {
    fs::read_to_string(page_layout_path(workspace)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Applies one change to the kept layout and writes it; a saved card whose session is gone keeps its spot, so it returns there.
pub fn save_page_layout(workspace: &Path, req: &LayoutSaveRequest) -> Result<PageLayout, String> {
    let mut l = load_page_layout(workspace);
    let (cur, earlier) = match req.layout.as_str() {
        "horizontal" => (&mut l.horizontal, &mut l.earlier_horizontal),
        "vertical" => (&mut l.vertical, &mut l.earlier_vertical),
        other => return Err(format!("unknown layout {other:?}")),
    };
    if req.swap_earlier {
        std::mem::swap(cur, earlier);
    }
    if req.start_new && !cur.is_empty() {
        *earlier = std::mem::take(cur);
    }
    for (k, p) in &req.spots {
        if k.is_empty() || k.len() > 300 {
            return Err("invalid card key".into());
        }
        cur.insert(k.clone(), *p);
    }
    for k in &req.remove {
        cur.remove(k);
    }
    let path = page_layout_path(workspace);
    let dir = path.parent().unwrap_or(workspace).to_path_buf();
    harness_core::storage::make_dirs(&dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(&l).map_err(|e| e.to_string())?;
    harness_git::shared_state::with_state_lock(&dir, harness_git::shared_state::LOCK_WAIT, || write_atomic(&path, text.as_bytes()))?;
    Ok(l)
}

/// A card the layout keeper places: its page id, its kept key (name|checkout, goal, team:<member name>), its slot in the normal layout and its size.
struct LayoutCard {
    id: String,
    key: String,
    slot: UiPoint,
    w: i32,
    h: i32,
}

/// Each card's spot when the user's own layout shows: a saved card where it was put, any other at its normal slot moved along the layout's axis until it overlaps no card; empty when nothing was saved.
fn restore_layout(saved: &BTreeMap<String, UiPoint>, cards: &[LayoutCard], vertical: bool) -> BTreeMap<String, UiPoint> {
    let mut out = BTreeMap::new();
    if saved.is_empty() {
        return out;
    }
    let mut placed: Vec<(UiPoint, i32, i32)> = Vec::new();
    for c in cards {
        if let Some(p) = saved.get(&c.key) {
            out.insert(c.id.clone(), *p);
            placed.push((*p, c.w, c.h));
        }
    }
    for c in cards.iter().filter(|c| !saved.contains_key(&c.key)) {
        let mut p = c.slot;
        for _ in 0..2000 {
            let hit = placed.iter().any(|(q, w, h)| p.x < q.x + w + 24 && p.x + c.w + 24 > q.x && p.y < q.y + h + 24 && p.y + c.h + 24 > q.y);
            if !hit {
                break;
            }
            if vertical {
                p.y += 24;
            } else {
                p.x += 24;
            }
        }
        out.insert(c.id.clone(), p);
        placed.push((p, c.w, c.h));
    }
    out
}

fn compute_tree_positions(sessions: &mut [UiSession]) -> (UiPoint, UiPoint) {
    let goal_w = 330i32;
    let goal_h = 72i32;
    let node_w = 208i32;
    let node_h = 122i32;
    let gap_x = 40i32;
    // Comment (invariant): keep >=108px vertical gap between relation rows so 64px message bubbles fit inside the inter-row corridor even below 3-flag (190px) cards.
    let gap_y = 108i32;

    let known: BTreeSet<String> = sessions.iter().map(|s| s.name.clone()).collect();
    let parent_map: BTreeMap<String, Option<String>> = sessions
        .iter()
        .map(|s| {
            let p = s
                .parent
                .as_ref()
                .filter(|pn| *pn != &s.name && known.contains(*pn))
                .cloned();
            (s.name.clone(), p)
        })
        .collect();

    for s in sessions.iter_mut() {
        if let Some(clean_p) = parent_map.get(&s.name) {
            s.parent = clean_p.clone();
        }
    }

    let depth_of = |start: &str| -> usize {
        let mut d = 1usize;
        let mut cur = start;
        let mut visited = BTreeSet::new();
        visited.insert(cur.to_string());
        while let Some(Some(p)) = parent_map.get(cur) {
            if !visited.insert(p.clone()) || d >= 6 {
                break;
            }
            d += 1;
            cur = p;
        }
        d
    };

    let mut depth_buckets: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (idx, s) in sessions.iter().enumerate() {
        depth_buckets.entry(depth_of(&s.name)).or_default().push(idx);
    }
    let widest_cnt = depth_buckets.values().map(|r| r.len()).max().unwrap_or(1) as i32;
    let widest_px = (widest_cnt * node_w + (widest_cnt - 1).max(0) * gap_x).max(goal_w);
    let canvas_w = (widest_px + 96).max(960);
    let goal_pos_h = UiPoint {
        x: ((canvas_w - goal_w) / 2).max(48),
        y: 28,
    };
    let mut x_of: BTreeMap<String, i32> = BTreeMap::new();
    let mut row_y = 28 + goal_h.max(108) + 76;
    for (&depth, raw_indices) in &depth_buckets {
        let mut max_h = node_h;
        if depth == 1 {
            let cnt = raw_indices.len() as i32;
            let row_w = cnt * node_w + (cnt - 1).max(0) * gap_x;
            let start_x = ((canvas_w - row_w) / 2).max(48);
            for (col, &idx) in raw_indices.iter().enumerate() {
                let x = start_x + (col as i32) * (node_w + gap_x);
                sessions[idx].pos_h = UiPoint { x, y: row_y };
                x_of.insert(sessions[idx].name.clone(), x);
                max_h = max_h.max(est_card_h(&sessions[idx]));
            }
        } else {
            // Comment (invariant): always center each child group at its parent's horizontal midpoint unless it would clash with a preceding child group on the same layer.
            let mut groups: BTreeMap<(i32, String), Vec<usize>> = BTreeMap::new();
            for &idx in raw_indices {
                let p_name = sessions[idx].parent.clone().unwrap_or_default();
                let p_cx = sessions[idx]
                    .parent
                    .as_deref()
                    .and_then(|p| x_of.get(p).copied())
                    .map(|px| px + node_w / 2)
                    .unwrap_or(canvas_w / 2);
                groups.entry((p_cx, p_name)).or_default().push(idx);
            }
            let mut cursor_x = 48i32;
            for ((p_cx, _), grp) in groups {
                let cnt = grp.len() as i32;
                let grp_w = cnt * node_w + (cnt - 1).max(0) * gap_x;
                let desired_left = (p_cx - grp_w / 2).max(48);
                let start_x = desired_left.max(cursor_x);
                for (col, &idx) in grp.iter().enumerate() {
                    let x = start_x + (col as i32) * (node_w + gap_x);
                    sessions[idx].pos_h = UiPoint { x, y: row_y };
                    x_of.insert(sessions[idx].name.clone(), x);
                    max_h = max_h.max(est_card_h(&sessions[idx]));
                }
                cursor_x = start_x + grp_w + gap_x;
            }
        }
        row_y += max_h + gap_y;
    }

    let goal_pos_v = UiPoint { x: 28, y: 24 };
    let mut children_of: BTreeMap<Option<String>, Vec<usize>> = BTreeMap::new();
    for (idx, s) in sessions.iter().enumerate() {
        children_of.entry(s.parent.clone()).or_default().push(idx);
    }
    let mut cy = 24 + 108 + 24;
    let mut placed = BTreeSet::new();
    fn place_vertical(
        parent_key: Option<String>,
        indent: i32,
        children_of: &BTreeMap<Option<String>, Vec<usize>>,
        sessions: &mut [UiSession],
        placed: &mut BTreeSet<usize>,
        cy: &mut i32,
    ) {
        if let Some(kids) = children_of.get(&parent_key) {
            for &idx in kids {
                if !placed.insert(idx) {
                    continue;
                }
                sessions[idx].pos_v = UiPoint {
                    x: 70 + indent * 42,
                    y: *cy,
                };
                *cy += est_card_h(&sessions[idx]) + 24;
                let name = sessions[idx].name.clone();
                place_vertical(
                    Some(name),
                    (indent + 1).min(5),
                    children_of,
                    sessions,
                    placed,
                    cy,
                );
            }
        }
    }
    place_vertical(None, 0, &children_of, sessions, &mut placed, &mut cy);
    for idx in 0..sessions.len() {
        if placed.insert(idx) {
            sessions[idx].pos_v = UiPoint { x: 70, y: cy };
            cy += est_card_h(&sessions[idx]) + 24;
        }
    }

    (goal_pos_h, goal_pos_v)
}

/// This checkout's session records with those of the repository's other checkouts, and the folder of each that lives elsewhere: a chat that moved shows where it ran last.
fn repo_sessions(workspace: &Path) -> (serde_json::Map<String, serde_json::Value>, BTreeMap<String, PathBuf>) {
    let read = |state: &Path| match fs::read_to_string(state.join("sessions.json")).ok().and_then(|raw| serde_json::from_str(&raw).ok()) {
        Some(serde_json::Value::Object(m)) => m,
        _ => serde_json::Map::new(),
    };
    let at = |v: &serde_json::Value| v.get("last_active").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let mut all = read(&own_state_dir(workspace));
    let mut elsewhere = BTreeMap::new();
    for (folder, state) in sibling_checkouts(workspace) {
        for (name, rec) in read(&state) {
            if rec.is_object() && all.get(&name).is_none_or(|have| at(&rec) > at(have)) {
                all.insert(name.clone(), rec);
                elsewhere.insert(name, folder.clone());
            }
        }
    }
    (all, elsewhere)
}

/// The checkout whose records hold a session, so an action on it from any page of the repository changes the right one.
fn session_home(workspace: &Path, name: &str) -> PathBuf {
    repo_sessions(workspace).1.remove(name).unwrap_or_else(|| workspace.to_path_buf())
}

fn load_merged_sessions(
    workspace: &Path,
    real_dirty_paths: &[String],
    waiting: &[DeskItem],
    contracts: &[UiContract],
    messages: &[UiMessage],
) -> (Vec<UiSession>, UiPoint, UiPoint) {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

    let mut map: BTreeMap<String, UiSession> = BTreeMap::new();

    let rs_reg = SessionRegistry::load(&sessions_store_path(workspace));
    for (name, rec) in rs_reg.sessions {
        let (scope_aim, scope_paths) = match rec.scope {
            Some(sc) => (sc.aim, sc.paths),
            None => (String::new(), Vec::new()),
        };
        map.insert(
            name.clone(),
            UiSession {
                name,
                aim: rec.aim,
                brief: String::new(),
                roles: if rec.roles.is_empty() {
                    vec!["worker".to_string(), "advisor".to_string()]
                } else {
                    rec.roles
                },
                lens: rec.lens,
                scope_aim,
                scope_paths,
                dirty_files: rec.dirty_files,
                status: String::new(),
                unclaimed: false,
                parent: None,
                last_script: String::new(),
                last_active_ms: 0,
                machine: String::new(),
                host: String::new(),
                set_up_by: None,
                chat_link: String::new(), kind: String::new(), tags: Vec::new(), job: String::new(), skills: Vec::new(), job_hint: String::new(), duty: None, jobs: Vec::new(), area: String::new(), aliases: Vec::new(), rename: None,
                checkout: String::new(),
                contract_ids: Vec::new(),
                unread_in: 0,
                unread_out: 0,
                pos_h: UiPoint::default(),
                pos_v: UiPoint::default(),
            },
        );
    }

    let (records, elsewhere) = repo_sessions(workspace);
    map.retain(|name, _| !elsewhere.contains_key(name));
    {
        {
            let py_map = records;
            for (name, val) in py_map {
                let Some(obj) = val.as_object() else {
                    continue;
                };
                let aim = obj
                    .get("aim")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                let brief = obj
                    .get("brief")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                let roles_arr: Vec<String> = obj
                    .get("roles")
                    .and_then(|x| x.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|r| r.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                let role_str = obj.get("role").and_then(|x| x.as_str());
                let lens_str = obj.get("lens").and_then(|x| x.as_str());
                let (roles, lens) = normalize_roles_and_lens(roles_arr, role_str, lens_str);

                let (py_scope_aim, py_scope_paths) = match obj.get("scope") {
                    Some(serde_json::Value::Object(sc)) => {
                        let sa = sc
                            .get("aim")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string();
                        let sp: Vec<String> = sc
                            .get("paths")
                            .or_else(|| sc.get("files"))
                            .and_then(|x| x.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|p| p.as_str().map(norm_rel_path))
                                    .filter(|p| !p.is_empty())
                                    .collect()
                            })
                            .unwrap_or_default();
                        (sa, sp)
                    }
                    _ => (String::new(), Vec::new()),
                };

                let unclaimed = obj
                    .get("unclaimed")
                    .and_then(|x| x.as_bool())
                    .unwrap_or(false);
                let parent = obj
                    .get("split_from")
                    .or_else(|| obj.get("parent"))
                    .or_else(|| obj.get("created_by"))
                    .and_then(|x| x.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty() && s != &name);
                let last_script = obj
                    .get("last_script")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                let last_active_sec = obj
                    .get("last_active")
                    .or_else(|| obj.get("created"))
                    .and_then(|x| x.as_f64())
                    .unwrap_or(0.0);
                let last_active_ms = if last_active_sec > 10_000_000_000.0 {
                    last_active_sec as u64
                } else if last_active_sec > 0.0 {
                    (last_active_sec * 1000.0) as u64
                } else {
                    0
                };
                let machine = obj
                    .get("last_machine")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                let host = obj
                    .get("host")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                let chat_link = obj
                    .get("link")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                let machine = if machine.is_empty() { obj.get("machine").and_then(|x| x.as_str()).unwrap_or("").to_string() } else { machine };
                // Comment (decision): no record field says auto-shell or manual yet; a host session id means a host runs the chat, a chat address alone means the owner pastes into it, and neither stays unknown, never guessed.
                let kind = if obj.get("host_session_id").and_then(|x| x.as_str()).is_some_and(|s| !s.is_empty()) {
                    "auto-shell"
                } else if !chat_link.is_empty() {
                    "manual"
                } else {
                    ""
                }
                .to_string();
                let tags: Vec<String> = match obj.get("tags") {
                    Some(serde_json::Value::Array(a)) => a.iter().filter_map(|t| t.as_str()).map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect(),
                    Some(serde_json::Value::String(s)) => s.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect(),
                    _ => Vec::new(),
                };
                let job = obj.get("job").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
                let job_hint = obj.get("job_hint").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
                let rename = read_rename(obj.get("rename"));
                let duty = read_duty(obj.get("duty"));
                let jobs = read_jobs(obj.get("jobs"), &job, duty.as_ref());
                // Comment (decision): leader PM-277: the engine is built beside the page, so a record with 'jobs' gives job and duty from its first entry, and every older reader of job and duty keeps working
                let (job, duty) = match jobs.first().filter(|_| obj.get("jobs").and_then(|x| x.as_array()).is_some_and(|l| !l.is_empty())) {
                    Some(f) => (f.role.clone(), Some(f.duty.clone())),
                    None => (job, duty),
                };
                let area = obj.get("area").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
                let aliases: Vec<String> = obj
                    .get("aliases")
                    .and_then(|x| x.as_array())
                    .map(|a| a.iter().filter_map(|t| t.as_str()).map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect())
                    .unwrap_or_default();
                let skills: Vec<String> = obj
                    .get("skills")
                    .and_then(|x| x.as_array())
                    .map(|a| a.iter().filter_map(|t| t.as_str()).map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect())
                    .unwrap_or_default();
                let session_key = name.clone();

                if let Some(existing) = map.get_mut(&name) {
                    if existing.aim.is_empty() && !aim.is_empty() {
                        existing.aim = aim;
                    }
                    if existing.brief.is_empty() {
                        existing.brief = brief;
                    }
                    if existing.lens.is_none() && lens.is_some() {
                        existing.lens = lens;
                    }
                    if existing.roles.iter().any(|r| r.contains('+')) && !roles.is_empty() {
                        existing.roles = roles;
                    }
                    if existing.scope_paths.is_empty() && !py_scope_paths.is_empty() {
                        existing.scope_aim = py_scope_aim;
                        existing.scope_paths = py_scope_paths;
                    }
                    existing.unclaimed |= unclaimed;
                    if existing.parent.is_none() {
                        existing.parent = parent;
                    }
                    if existing.last_script.is_empty() {
                        existing.last_script = last_script;
                    }
                    existing.last_active_ms = existing.last_active_ms.max(last_active_ms);
                    if existing.machine.is_empty() {
                        existing.machine = machine;
                    }
                    if existing.host.is_empty() {
                        existing.host = host;
                    }
                    if existing.chat_link.is_empty() {
                        existing.chat_link = chat_link;
                    }
                } else {
                    map.insert(
                        name.clone(),
                        UiSession {
                            name,
                            aim,
                            brief,
                            roles,
                            lens,
                            scope_aim: py_scope_aim,
                            scope_paths: py_scope_paths,
                            dirty_files: Vec::new(),
                            status: String::new(),
                            unclaimed,
                            parent,
                            last_script,
                            last_active_ms,
                            machine,
                            host,
                            set_up_by: None,
                            chat_link, kind: String::new(), tags: Vec::new(), job: String::new(), skills: Vec::new(), job_hint: String::new(), duty: None, jobs: Vec::new(), area: String::new(), aliases: Vec::new(), rename: None,
                            checkout: String::new(),
                            contract_ids: Vec::new(),
                            unread_in: 0,
                            unread_out: 0,
                            pos_h: UiPoint::default(),
                            pos_v: UiPoint::default(),
                        },
                    );
                }
                // Comment (decision): owner 2026-12-29 (N100): a chat they talk to stands directly under them, whoever set it up; the engine's tree decides it by the same rule
                let front = {
                    use harness_core::engine::r2::sessiontree::{own_chat, set_up_by};
                    let rec = serde_json::json!(obj);
                    set_up_by(&session_key, &rec).filter(|_| own_chat(&rec))
                };
                if let Some(s) = map.get_mut(&session_key) {
                    if front.is_some() && s.parent == front {
                        s.parent = None;
                    }
                    s.set_up_by = front;
                    s.kind = kind;
                    s.tags = tags;
                    s.job = job;
                    s.skills = skills;
                    s.job_hint = job_hint;
                    s.duty = duty;
                    s.jobs = jobs;
                    s.area = area;
                    s.aliases = aliases;
                    s.rename = rename;
                }
            }
        }
    }

    let portable_dir = mem_dir(workspace).join("sessions");
    if let Ok(rd) = fs::read_dir(&portable_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&p) else {
                continue;
            };
            let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
                continue;
            };
            let Some(name) = val
                .get("name")
                .and_then(|x| x.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let aim = val.get("aim").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let brief = val.get("brief").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let unclaimed = val.get("status").and_then(|x| x.as_str()) == Some("unclaimed");
            let machine = val.get("machine").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let chat_link = val.get("link").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let parent = val
                .get("created_by")
                .and_then(|x| x.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty() && s != &name);
            let updated_sec = val.get("updated_at").and_then(|x| x.as_f64()).unwrap_or(0.0);
            let updated_ms = if updated_sec > 0.0 {
                (updated_sec * 1000.0) as u64
            } else {
                0
            };
            let roles_arr: Vec<String> = val
                .get("roles")
                .and_then(|x| x.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|r| r.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            let (roles, lens) = normalize_roles_and_lens(
                roles_arr,
                val.get("role").and_then(|x| x.as_str()),
                val.get("lens").and_then(|x| x.as_str()),
            );

            if let Some(ex) = map.get_mut(&name) {
                if ex.aim.is_empty() && !aim.is_empty() {
                    ex.aim = aim;
                }
                if ex.brief.is_empty() && !brief.is_empty() {
                    ex.brief = brief;
                }
                if ex.machine.is_empty() && !machine.is_empty() {
                    ex.machine = machine;
                }
                if ex.chat_link.is_empty() && !chat_link.is_empty() {
                    ex.chat_link = chat_link;
                }
                if ex.parent.is_none() && ex.set_up_by.is_none() {
                    ex.parent = parent;
                }
                ex.unclaimed |= unclaimed;
                ex.last_active_ms = ex.last_active_ms.max(updated_ms);
            } else {
                map.insert(
                    name.clone(),
                    UiSession {
                        name,
                        aim,
                        brief,
                        roles,
                        lens,
                        scope_aim: String::new(),
                        scope_paths: Vec::new(),
                        dirty_files: Vec::new(),
                        status: String::new(),
                        unclaimed,
                        parent,
                        last_script: String::new(),
                        last_active_ms: updated_ms,
                        machine,
                        host: String::new(),
                        set_up_by: None,
                        chat_link, kind: String::new(), tags: Vec::new(), job: String::new(), skills: Vec::new(), job_hint: String::new(), duty: None, jobs: Vec::new(), area: String::new(), aliases: Vec::new(), rename: None,
                        checkout: String::new(),
                        contract_ids: Vec::new(),
                        unread_in: 0,
                        unread_out: 0,
                        pos_h: UiPoint::default(),
                        pos_v: UiPoint::default(),
                    },
                );
            }
        }
    }

    let mut sessions: Vec<UiSession> = map.into_values().collect();
    for s in &mut sessions {
        if let Some(folder) = elsewhere.get(&s.name) {
            s.checkout = folder.to_string_lossy().into_owned();
        } else if !s.scope_paths.is_empty() {
            for dp in real_dirty_paths {
                if s.scope_paths.iter().any(|sp| glob_matches_path(sp, dp))
                    && !s.dirty_files.iter().any(|existing| norm_rel_path(existing) == *dp)
                {
                    s.dirty_files.push(dp.clone());
                }
            }
        }

        let has_wait = waiting.iter().any(|w| w.session == s.name);
        let age_ms = if s.last_active_ms > 0 && now_ms >= s.last_active_ms {
            Some(now_ms - s.last_active_ms)
        } else {
            None
        };
        s.status = if has_wait {
            "waiting".to_string()
        } else if s.unclaimed {
            "unclaimed".to_string()
        } else if !s.dirty_files.is_empty()
            || (!s.scope_paths.is_empty() && age_ms.map(|a| a <= 21_600_000).unwrap_or(true))
            || age_ms.map(|a| a <= 900_000).unwrap_or(false)
        {
            "running".to_string()
        } else if age_ms.map(|a| a >= 259_200_000).unwrap_or(false) {
            "stale".to_string()
        } else {
            "idle".to_string()
        };

        let mut matched_contracts = Vec::new();
        let candidate_paths: Vec<&String> =
            s.scope_paths.iter().chain(s.dirty_files.iter()).collect();
        for c in contracts.iter().filter(|c| c.active) {
            let matches_path = !candidate_paths.is_empty()
                && c.paths
                    .iter()
                    .any(|pat| candidate_paths.iter().any(|cp| glob_matches_path(pat, cp)));
            if matches_path || c.advisor == s.name {
                matched_contracts.push(c.id.clone());
            }
        }
        s.contract_ids = matched_contracts;

        s.unread_in = messages
            .iter()
            .filter(|m| {
                !m.acked
                    && m.from != s.name
                    && (m.to == "*" || m.to.split(',').any(|t| t.trim() == s.name))
            })
            .count();
        s.unread_out = messages
            .iter()
            .filter(|m| !m.acked && m.from == s.name)
            .count();
    }

    sessions.sort_by(|a, b| {
        status_rank(&a.status)
            .cmp(&status_rank(&b.status))
            .then_with(|| b.last_active_ms.cmp(&a.last_active_ms))
            .then_with(|| a.name.cmp(&b.name))
    });

    let (goal_pos_h, goal_pos_v) = compute_tree_positions(&mut sessions);
    (sessions, goal_pos_h, goal_pos_v)
}

fn build_ui_state_with_flag(workspace: &Path, is_current: bool) -> UiState {
    let project = workspace
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("project")
        .to_string();
    let goal = fs::read_to_string(mem_dir(workspace).join("goal.md"))
        .unwrap_or_default()
        .trim()
        .to_string();
    let branch = git_current_branch(workspace).unwrap_or_else(|_| "main".to_string());
    let status = git_status_porcelain(workspace).unwrap_or_default();
    // Comment (invariant): exclude .llm_harness/* memory files from dirty counts to match harness.py git_dirty().
    let real_dirty_paths: Vec<String> = status
        .into_iter()
        .map(|e| norm_rel_path(&e.path))
        .filter(|p| !p.is_empty() && !harness_core::storage::in_memory_dir(p))
        .collect();
    let dirty_count = real_dirty_paths.len();

    let waiting = load_merged_waiting(workspace);
    let contracts = load_merged_contracts(workspace);
    let active_contracts = contracts.iter().filter(|c| c.active).count();
    let messages = load_merged_messages(workspace);
    let unread_messages = messages.iter().filter(|m| !m.acked).count();
    let (mut sessions, mut goal_pos_h, mut goal_pos_v) = load_merged_sessions(
        workspace,
        &real_dirty_paths,
        &waiting,
        &contracts,
        &messages,
    );
    let has_waiting = !waiting.is_empty();
    let has_dirty = dirty_count > 0;
    let has_unwrapped = sessions
        .iter()
        .any(|s| !s.dirty_files.is_empty() || !s.scope_paths.is_empty() || s.unclaimed);

    let trust = load_merged_trust(workspace);
    let desk_done = load_desk_done(workspace);
    let notes = load_notes(workspace);
    let settings = load_ui_settings(workspace);
    let (team_proposal, team_open) = page_team(workspace);
    let team_positions = match team_proposal.as_ref().filter(|tp| tp.status == "pending" && !tp.members.is_empty()) {
        Some(tp) => {
            let (gh, gv, slots) = layout_with_team_preview(&mut sessions, tp);
            goal_pos_h = gh;
            goal_pos_v = gv;
            slots
        }
        None => Vec::new(),
    };
    let page_layout = load_page_layout(workspace);
    let mut page_restored = BTreeMap::new();
    for (axis, vertical, saved) in [("horizontal", false, &page_layout.horizontal), ("vertical", true, &page_layout.vertical)] {
        let pick = |h: UiPoint, v: UiPoint| if vertical { v } else { h };
        let mut cards = vec![LayoutCard { id: "goal".into(), key: "goal".into(), slot: pick(goal_pos_h, goal_pos_v), w: 330, h: 108 }];
        cards.extend(sessions.iter().map(|s| LayoutCard { id: s.name.clone(), key: format!("{}|{}", s.name, s.checkout), slot: pick(s.pos_h, s.pos_v), w: 208, h: est_card_h(s) }));
        if let Some(tp) = team_proposal.as_ref().filter(|_| !team_positions.is_empty()) {
            cards.extend(tp.members.iter().zip(&team_positions).enumerate().map(|(i, (m, p))| LayoutCard { id: format!("team:{i}"), key: format!("team:{}", m.name), slot: pick(p.pos_h, p.pos_v), w: 208, h: 190 }));
        }
        page_restored.insert(axis.to_string(), restore_layout(saved, &cards, vertical));
    }
    let trust_review_sess = trust
        .active
        .as_ref()
        .filter(|_| !trust.commits.is_empty())
        .map(|a| a.session.as_str());
    let reusable_sessions: Vec<String> = sessions
        .iter()
        .filter(|s| {
            s.dirty_files.is_empty()
                && !waiting.iter().any(|w| w.session == s.name)
                && trust_review_sess != Some(s.name.as_str())
                && matches!(s.status.as_str(), "idle" | "unclaimed" | "stale")
        })
        .map(|s| s.name.clone())
        .collect();
    let max_sess_ms = sessions.iter().map(|s| s.last_active_ms).max().unwrap_or(0);
    let max_done_ms = desk_done
        .iter()
        .map(|d| d.at.saturating_mul(1000))
        .max()
        .unwrap_or(0);
    let last_active_ms = max_sess_ms.max(max_done_ms);

    UiState {
        project,
        workspace: workspace.display().to_string(),
        is_current,
        goal,
        branch,
        last_active_ms,
        dirty: has_dirty,
        dirty_count,
        has_waiting,
        has_dirty,
        has_unwrapped,
        goal_pos_h,
        goal_pos_v,
        sessions,
        waiting,
        desk_done,
        trust,
        active_contracts,
        unread_messages,
        contracts,
        messages,
        notes,
        settings,
        team_proposal,
        team_open,
        git_holder: read_git_holder(workspace),
        groups: load_groups(workspace),
        page_layout,
        page_restored,
        project_dir: harness_core::storage::project_dir_name(workspace).to_string(),
        team_positions,
        reusable_sessions,
        role_choices: role_choices_here(),
    }
}

fn team_proposal_path(workspace: &Path) -> PathBuf {
    shared_state_dir(workspace).join("team.json")
}

/// The groups in the shared `.git/terminal-only/groups.json`, which only the engine writes.
fn load_groups(workspace: &Path) -> Vec<serde_json::Value> {
    let raw = fs::read_to_string(team_proposal_path(workspace).with_file_name("groups.json")).unwrap_or_default();
    let doc: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
    let mut groups: Vec<serde_json::Value> = doc.as_object().map(|o| o.values().cloned().collect()).unwrap_or_default();
    for m in groups.iter_mut().filter_map(|g| g["members"].as_array_mut()).flatten() {
        m["folder"] = Path::new(m["ws"].as_str().unwrap_or("")).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default().into();
    }
    groups
}

/// Pin, unpin, add, remove or delete in a group, through the engine, which knows every checkout's sessions.
fn change_group(workspace: &Path, req: &GroupRequest) -> Result<serde_json::Value, String> {
    let part = |s: &str| s.replace(['|', '\n', '\r'], " ").trim().to_string();
    let entry = match req.action.as_str() {
        "unpin" | "delete" => format!("{} {}", req.action, part(&req.group)),
        "pin" | "add" | "remove" => format!("{} {} | {} | {}", req.action, part(&req.group), part(&req.session), part(&req.folder)),
        _ => return Err("unknown group action".into()),
    };
    let text = run_engine_command(workspace, &["--group", &entry])?;
    match text.split_once("[GROUP REFUSED] ") {
        Some((_, why)) => Err(why.lines().next().unwrap_or("").to_string()),
        None => Ok(serde_json::json!({"groups": load_groups(workspace)})),
    }
}

/// Load the newest open proposal of the shared `.git/terminal-only/team.json` (if present and valid).
pub fn load_team_proposal(workspace: &Path) -> Option<TeamProposal> {
    load_team_proposals(workspace).into_iter().next()
}

/// Every open proposal of the shared `.git/terminal-only/team.json`, newest first, in the page's form.
pub fn load_team_proposals(workspace: &Path) -> Vec<TeamProposal> {
    let Some(doc) = fs::read_to_string(team_proposal_path(workspace)).ok().and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok()) else {
        return Vec::new();
    };
    // Comment (decision): owner N046: a proposal leaves the page once it is answered, withdrawn or anything else but open, or has no members left
    let Some(props) = doc.get("proposals").and_then(|p| p.as_object()) else {
        return serde_json::from_value::<TeamProposal>(doc).ok().filter(|p| p.status == "pending" && !p.members.is_empty()).into_iter().collect();
    };
    let at = |p: &serde_json::Value| p["updated_at"].as_f64().or(p["created_at"].as_f64()).unwrap_or(0.0);
    let mut open: Vec<(&String, &serde_json::Value)> = props
        .iter()
        .filter(|(_, p)| p["mode"] == "team" && p["status"] == "proposed" && p["members"].as_array().is_some_and(|m| !m.is_empty()))
        .collect();
    open.sort_by(|a, b| at(b.1).total_cmp(&at(a.1)));
    open.into_iter()
        .filter_map(|(id, p)| {
            let mut p = p.clone();
            p["id"] = id.as_str().into();
            p["status"] = "pending".into();
            p["created_at"] = (p["created_at"].as_f64().unwrap_or(0.0) as u64).into();
            if p.get("note").is_none() {
                p["note"] = p["request"].as_str().unwrap_or("").into();
            }
            for m in p["members"].as_array_mut().into_iter().flatten() {
                if m.get("files").is_none() && m["paths"].is_array() {
                    m["files"] = m["paths"].clone();
                }
            }
            serde_json::from_value(p).ok()
        })
        .collect()
}

/// Open proposal `id`, or the newest open one when no id is given; an id that is no longer open is refused, never swapped for another.
fn open_team_proposal(workspace: &Path, id: Option<&str>) -> Result<TeamProposal, String> {
    let open = load_team_proposals(workspace);
    match id.filter(|i| !i.is_empty()) {
        None => open.into_iter().next().ok_or_else(|| "no team proposal found in .git/terminal-only/team.json".to_string()),
        Some(i) => open.into_iter().find(|p| p.id == i).ok_or_else(|| format!("team proposal '{i}' is no longer open: it was answered or withdrawn elsewhere")),
    }
}

/// Which open proposal the page shows, as its 'N open: next' last chose; the newest when none was chosen or that one is no longer open.
static TEAM_SHOWN: std::sync::LazyLock<std::sync::Mutex<Option<String>>> = std::sync::LazyLock::new(Default::default);

/// Keep the proposal a poll names ('team' query parameter) as the one the page shows.
fn remember_team_shown(query: &str) {
    if let Some(id) = query_param(query, "team").filter(|i| valid_id(i)) {
        if let Ok(mut s) = TEAM_SHOWN.lock() {
            *s = Some(id.to_string());
        }
    }
}

/// The open proposal the page shows and every open one, newest first, as the page lists them, each marked by the engine when outdated.
// Comment (constraint): only the engine knows the chats of every checkout, so the outdated mark comes from it, and it is asked only while a proposal is open
fn page_team(workspace: &Path) -> (Option<TeamProposal>, Vec<serde_json::Value>) {
    let open = load_team_proposals(workspace);
    if open.is_empty() {
        return (None, Vec::new());
    }
    let marks = desk_web(workspace, &["team"]).ok();
    let mark = |id: &str| marks.as_ref().and_then(|v| v["proposals"].as_array()?.iter().find(|p| p["id"] == id)?["outdated"].as_str().map(String::from));
    let shown = TEAM_SHOWN.lock().ok().and_then(|s| s.clone());
    let mut tp = shown.and_then(|id| open.iter().find(|p| p.id == id)).unwrap_or(&open[0]).clone();
    tp.extra.remove("outdated");
    if let Some(why) = mark(&tp.id) {
        tp.extra.insert("outdated".into(), why.into());
    }
    let list = open.iter().map(|p| serde_json::json!({"id": p.id, "leader": p.leader, "note": p.note, "members": p.members.len(), "outdated": mark(&p.id)})).collect();
    (Some(tp), list)
}

/// team.json with prop put in the engine's form: every proposal under its id, "proposed" for a pending one, a member's files as "paths".
// Comment (invariant): the engine and the page share this file; the page wrote one bare proposal, which the engine read as an empty record and then overwrote, and it could not show one a chat had made (2026-12-22)
fn team_record_with(path: &Path, prop: &TeamProposal) -> Result<String, String> {
    let mut doc = fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .filter(|d| d["proposals"].is_object())
        .unwrap_or_else(|| serde_json::json!({"proposals": {}}));
    let mut entry = doc["proposals"][&prop.id].take();
    if !entry.is_object() {
        entry = serde_json::json!({"request": prop.note, "reason": "", "reusable_chats": []});
    }
    let fields = serde_json::to_value(prop).map_err(|e| e.to_string())?;
    for (k, v) in fields.as_object().into_iter().flatten() {
        entry[k] = v.clone();
    }
    entry["mode"] = "team".into();
    if prop.status == "pending" {
        entry["status"] = "proposed".into();
    }
    entry["updated_at"] = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64()).into();
    for m in entry["members"].as_array_mut().into_iter().flatten() {
        m["paths"] = m["files"].clone();
    }
    doc["proposals"][&prop.id] = entry;
    serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())
}

/// Save or update `.git/terminal-only/team.json` under `shared_state::with_state_lock`.
/// The member form's refusal of a privilege given as a role, by the engine's own rule; None when every role passes.
fn member_role_refused(members: &[TeamMember]) -> Option<String> {
    members.iter().find_map(|m| harness_core::engine::r2::team::privilege_as_role(&m.role).map(|why| format!("member '{}': {why}", m.name)))
}

/// The privilege an approved member's session gets: its role when the harness knows it as a privilege or lens (leader, qa, ba), else worker, the privilege a developer or any role in the owner's own words delivers with.
// Comment (decision): leader PM-312: a member's role is its job's words (the engine's member_facts puts it on `job`), so it is never handed to the privilege resolver as it stands
fn member_privilege(role: &str) -> String {
    if resolve_role_or_lens(role.trim()).is_ok() { role.trim().to_string() } else { "worker".to_string() }
}

/// Puts an approved member's role (and skills) on its session record as the engine's own approve does, so the session passes the role gate.
// Comment (constraint): the page's SessionRegistry has no field for the job, so the record is changed as raw JSON after the registry's own writes; leader PM-320: without it a member approved on the page has no role and cannot work
fn record_member_job(workspace: &Path, sess: &str, m: &TeamMember) {
    let path = sessions_store_path(&session_home(workspace, sess));
    let Some(mut reg) = fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()) else { return };
    let Some(rec) = reg.get_mut(sess).filter(|r| r.is_object()) else { return };
    harness_core::engine::r2::team::member_facts(&serde_json::to_value(m).unwrap_or_default(), rec);
    if let Ok(text) = serde_json::to_string_pretty(&reg) {
        let _ = fs::write(&path, text);
    }
}

pub fn save_team_proposal(workspace: &Path, mut prop: TeamProposal) -> Result<TeamProposal, String> {
    let path = team_proposal_path(workspace);
    let dir = path.parent().unwrap_or(workspace);
    if prop.id.trim().is_empty() {
        prop.id = "team-1".to_string();
    }
    if prop.status.trim().is_empty() {
        prop.status = "pending".to_string();
    }
    if let Some(why) = member_role_refused(&prop.members) {
        return Err(format!("{why}; nothing was saved"));
    }
    // Comment (invariant): a save writes only an open proposal: one answered elsewhere stays answered, and a new one from the page (created_at 0) takes a free id rather than write over it
    let rec: serde_json::Value = fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    if rec["proposals"].get(&prop.id).is_some_and(|p| p["status"] != "proposed") {
        if prop.created_at != 0 {
            return Err(format!("team proposal '{}' was already answered or withdrawn, so it is not saved", prop.id));
        }
        prop.id = (2..).map(|n| format!("team-{n}")).find(|k| rec["proposals"].get(k).is_none()).unwrap_or_default();
    }
    if prop.created_at == 0 {
        prop.created_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
    }
    for m in &mut prop.members {
        m.name = m.name.trim().to_string();
        m.role = if m.role.trim().is_empty() {
            "worker".to_string()
        } else {
            m.role.trim().to_string()
        };
        m.aim = m.aim.trim().to_string();
        m.host = if m.host.trim().is_empty() {
            "claude-code".to_string()
        } else {
            m.host.trim().to_string()
        };
        m.mode = if m.mode.eq_ignore_ascii_case("reuse") {
            "reuse".to_string()
        } else {
            "new".to_string()
        };
        m.files = m
            .files
            .iter()
            .map(|f| norm_rel_path(f))
            .filter(|f| !f.is_empty())
            .collect();
        if m.mode == "new" {
            m.reuse_session = None;
        } else {
            m.reuse_session = m
                .reuse_session
                .as_ref()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
        }
        // Comment (invariant): owner N050: a member's prefetch runs in its new chat's first script, so a save keeps only what the engine's @PREFETCH filter calls read-only
        if let Some(pf) = m.extra.get_mut("prefetch") {
            let lines: Vec<String> = pf.as_array().map(|a| a.iter().filter_map(|l| l.as_str()).map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()).unwrap_or_default();
            if let Some(bad) = lines.iter().find(|l| !harness_core::engine::r3::prefetch::is_readonly_prefetch_line(l)) {
                return Err(format!("{}: '{bad}' is not a read-only @PREFETCH line (@PROBE, @GREP, @FIND, @LIST_DIR, @XREF, @KB, @GIT_STATUS)", m.name));
            }
            *pf = serde_json::json!(lines);
        }
    }
    prop.members.retain(|m| !m.name.is_empty());
    // Comment (invariant): the outdated mark is the engine's answer at each read, so a page save of the proposal it was shown on never stores it
    prop.extra.remove("outdated");
    harness_git::shared_state::with_state_lock(
        dir,
        harness_git::shared_state::LOCK_WAIT,
        || write_atomic(&path, team_record_with(&path, &prop)?.as_bytes()),
    )?;
    Ok(prop)
}

/// Render a plain-text preview of `.git/terminal-only/team.json` and currently reusable
/// sessions for terminal / manual-chat confirmation (`N031`).
pub fn format_team_preview(workspace: &Path) -> String {
    let ui = build_ui_state(workspace);
    let mut out = String::from("=== TEAM PROPOSAL ===\n");
    match ui.team_proposal {
        None => {
            out.push_str("  (no team proposal in .git/terminal-only/team.json)\n");
        }
        Some(tp) => {
            let leader = if tp.leader.trim().is_empty() {
                "you"
            } else {
                tp.leader.trim()
            };
            out.push_str(&format!(
                "  id: {} | status: {} | leader: {}\n",
                tp.id, tp.status, leader
            ));
            if !tp.note.trim().is_empty() {
                out.push_str(&format!("  note: {}\n", tp.note.trim()));
            }
            if tp.members.is_empty() {
                out.push_str("  members: (none)\n");
            } else {
                out.push_str(&format!("  members ({}):\n", tp.members.len()));
                for (idx, m) in tp.members.iter().enumerate() {
                    let tag = if m.mode == "reuse" { "REUSE" } else { "NEW" };
                    let target = m.reuse_session.as_deref().unwrap_or(m.name.as_str());
                    let files = if m.files.is_empty() {
                        "none".to_string()
                    } else {
                        m.files.join(", ")
                    };
                    out.push_str(&format!(
                        "    {}) [{}] {} | role: {} | host: {} | aim: {} | files: {}\n",
                        idx + 1,
                        tag,
                        target,
                        m.role,
                        m.host,
                        if m.aim.is_empty() { "(none)" } else { m.aim.as_str() },
                        files
                    ));
                }
            }
            if tp.status == "pending" {
                out.push_str(
                    "  -> approve in terminal with '--team review' (or '--team approve' / menu m), or one-click Approve in Web UI\n",
                );
            }
        }
    }
    if ui.reusable_sessions.is_empty() {
        out.push_str("  reusable sessions: none\n");
    } else {
        out.push_str(&format!(
            "  reusable sessions ({}): {}\n",
            ui.reusable_sessions.len(),
            ui.reusable_sessions.join(", ")
        ));
    }
    out
}

fn copy_work_mode_to_worktree(main_ws: &Path, wt_path: &Path) {
    // Comment (decision): backlog 2026-12-20 -- worktrees created for swarm/team workers lacked work_mode, causing WORK MODE NOT SET refusals; inherit the main checkout's resolved work_mode into the worktree's .llm_harness/git.json
    if let Some(mode) = WorkMode::from_word(&load_ui_settings(main_ws).work_mode) {
        let wt_policy_path = mem_dir(&wt_path).join("git.json");
        let mut wt_proj: ProjectPolicy = fs::read_to_string(&wt_policy_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if wt_proj.work_mode.is_none() {
            wt_proj.work_mode = Some(mode);
            if let Some(parent) = wt_policy_path.parent() {
                let _ = harness_core::storage::make_dirs(parent);
            }
            if let Ok(text) = serde_json::to_string_pretty(&wt_proj) {
                let _ = fs::write(&wt_policy_path, text);
            }
        }
    }
}

/// The command for a team member's host, `<host>[:<model>]` as in `@SPLIT ... | run`; None when the host is unknown or does not take that model.
fn headless_host_command(host: &str, prompt: &str) -> Option<(&'static str, Vec<String>)> {
    let (host, model) = match host.trim().split_once(':') {
        Some((h, m)) => (h, Some(m)),
        None => (host.trim(), None),
    };
    let host = host.to_ascii_lowercase();
    let (bin, args): (&'static str, Vec<String>) = match host.as_str() {
        "claude" | "claude-code" => ("claude", vec!["-p".into(), prompt.into()]),
        "codex" => ("codex", vec!["exec".into(), prompt.into()]),
        "opencode" => (
            "opencode",
            vec!["run".into(), "--standalone".into(), prompt.into()],
        ),
        "agy" | "antigravity" => ("agy", vec!["-p".into(), prompt.into()]),
        _ => return None,
    };
    let Some(model) = model else {
        return Some((bin, args));
    };
    use harness_core::engine::r2::swarm::{swarm_model_problem, swarm_with_model};
    let host = if bin == "claude" { "claude-code" } else { host.as_str() };
    if swarm_model_problem(host, model).is_some() {
        return None;
    }
    let whole = std::iter::once(bin.to_string()).chain(args).collect();
    let mut cmd = swarm_with_model(whole, host, Some(model), true);
    Some((bin, cmd.split_off(1)))
}

/// Approve the pending `.git/terminal-only/team.json` proposal in one step without
/// spawning external host CLIs (safe for unit tests and manual session handoff).
pub fn approve_team_proposal(workspace: &Path) -> Result<(TeamProposal, Vec<String>), String> {
    approve_team_proposal_with_launch(workspace, false)
}

/// Approve the pending `.git/terminal-only/team.json` proposal:
/// - `new` members become unclaimed sessions (with optional scope claim); when
///   `spawn_workers` is true and the workspace is a git repo, each headless worker
///   also gets an isolated worktree (inheriting `work_mode`) and a detached host launch.
/// - `reuse` members receive a handoff message with their new aim/role/files so they join on next run.
pub fn approve_team_proposal_with_launch(
    workspace: &Path,
    spawn_workers: bool,
) -> Result<(TeamProposal, Vec<String>), String> {
    approve_team_proposal_id(workspace, None, spawn_workers)
}

/// Approve open proposal `id` (the newest open one when None), as approve_team_proposal_with_launch does.
// Comment (invariant): the page sends the id it shows, so with several open proposals the owner's approval never lands on another one
pub fn approve_team_proposal_id(workspace: &Path, id: Option<&str>, spawn_workers: bool) -> Result<(TeamProposal, Vec<String>), String> {
    let done = approve_open(workspace, id, spawn_workers)?;
    clear_desk_approvals(workspace, &done.0);
    Ok(done)
}

/// Cancel the leader's waiting desk requests that would approve this proposal, now that it was answered here.
// Comment (decision): leader PM-233: an answer in one place clears the proposal in the others at once; the engine finds and cancels them, since the desk is its own
fn clear_desk_approvals(workspace: &Path, prop: &TeamProposal) {
    let leader = prop.leader.trim();
    if !leader.is_empty() && leader != "you" {
        let _ = desk_web(workspace, &["team-done", leader, &prop.id]);
    }
}

fn approve_open(workspace: &Path, id: Option<&str>, spawn_workers: bool) -> Result<(TeamProposal, Vec<String>), String> {
    let mut prop = open_team_proposal(workspace, id)?;
    // Comment (invariant): the terminal's --team approve and the menu approve through here as well, so an outdated proposal is refused on every path, not only on the page
    if let Ok(Some(why)) = team_outdated(workspace, &prop.id) {
        return Err(format!("team proposal '{}' is outdated: {why}. Its leader proposes it again", prop.id));
    }
    // Comment (invariant): leader PM-312: a proposal saved before the rule may still give a privilege as a member's role, and the role gate would hold such a member back, so it is refused here as on save
    if let Some(why) = member_role_refused(&prop.members) {
        return Err(format!("team proposal '{}' is not approved: {why}. Its leader proposes it again", prop.id));
    }
    if prop.status != "pending" {
        return Err(format!("team proposal is already {}", prop.status));
    }
    if prop.members.is_empty() {
        return Err("team proposal has no members to approve".to_string());
    }
    let leader = if prop.leader.trim().is_empty() {
        "you".to_string()
    } else {
        prop.leader.trim().to_string()
    };
    let mut actions = Vec::new();
    // Comment (decision): the chat that proposed the team opens its workers, each with what it must read first (@PREFETCH); a session made here would take the worker's name and start with nothing read
    let leader_opens = fs::read_to_string(team_proposal_path(workspace))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .is_some_and(|d| d["proposals"][&prop.id]["leader_opens"] == true);
    if leader_opens {
        prop.status = "approved".to_string();
        let id = prop.id.clone();
        let saved = save_team_proposal(workspace, prop)?;
        let msg = format!("[TEAM APPROVED] {id}: the user approved it on the web page and may have changed it there, so read '@TEAM show {id}' first, then open each new member with @SPLIT and its @PREFETCH block");
        send_merged_message(workspace, "user", &leader, &msg)?;
        actions.push(format!("{leader} was told to open the {} member(s)", saved.members.len()));
        return Ok((saved, actions));
    }
    for m in &prop.members {
        if m.mode == "reuse" {
            let target = m.reuse_session.as_deref().unwrap_or(m.name.as_str()).trim();
            if target.is_empty() {
                continue;
            }
            let files_txt = if m.files.is_empty() {
                "none".to_string()
            } else {
                m.files.join(", ")
            };
            let body = format!(
                "[TEAM APPROVED] Reused as {} ({}) | aim: {} | files: {}",
                m.role, m.host, m.aim, files_txt
            );
            let _ = send_merged_message(workspace, &leader, target, &body)?;
            let _ = set_session_role(workspace, target, &member_privilege(&m.role));
            record_member_job(workspace, target, m);
            actions.push(format!("reused {target} ({})", m.role));
        } else {
            let brief = format!(
                "Team proposal {} (host: {}){}",
                prop.id,
                m.host,
                if m.files.is_empty() {
                    String::new()
                } else {
                    format!(" | scope: {}", m.files.join(", "))
                }
            );
            let req = CreateSessionRequest {
                name: m.name.clone(),
                aim: if m.aim.is_empty() {
                    format!("Team member ({})", m.role)
                } else {
                    m.aim.clone()
                },
                role: member_privilege(&m.role),
                parent: prop.leader.trim().to_string(),
                brief: brief.clone(),
            };
            let session_name = match create_unclaimed_session(workspace, req) {
                Ok(created) => {
                    if !m.files.is_empty() {
                        let _ = set_session_scope(workspace, &created, &m.aim, &m.files);
                    }
                    actions.push(format!("created {created} ({})", m.role));
                    created
                }
                Err(_) => {
                    let _ = set_session_role(workspace, &m.name, &member_privilege(&m.role));
                    actions.push(format!("updated {} ({})", m.name, m.role));
                    m.name.clone()
                }
            };
            record_member_job(workspace, &session_name, m);
            if spawn_workers && workspace.join(".git").exists() {
                let branch = format!("swarm/{leader}/{session_name}");
                match harness_git::worktree::create_trust_worktree(workspace, &branch) {
                    Ok(wt_path) => {
                        copy_work_mode_to_worktree(workspace, &wt_path);
                        let prompt = format!(
                            "Claim session {session_name} with @SESSION {session_name} | {} and complete: {}",
                            m.aim, brief
                        );
                        if let Some((bin, args)) = headless_host_command(&m.host, &prompt) {
                            match std::process::Command::new(bin)
                                .args(&args)
                                .current_dir(&wt_path)
                                .stdin(std::process::Stdio::null())
                                .stdout(std::process::Stdio::null())
                                .stderr(std::process::Stdio::null())
                                .spawn()
                            {
                                Ok(child) => actions.push(format!(
                                    "launched {session_name} via {bin} (pid {}) in {}",
                                    child.id(),
                                    wt_path.display()
                                )),
                                Err(_) => actions.push(format!(
                                    "worktree ready for {session_name} at {} (host CLI '{bin}' not on PATH)",
                                    wt_path.display()
                                )),
                            }
                        } else {
                            actions.push(format!(
                                "worktree ready for {session_name} at {} (not launched: '{}' is not a host, or not a model it takes)",
                                wt_path.display(),
                                m.host
                            ));
                        }
                    }
                    Err(e) => actions.push(format!(
                        "worktree skipped for {session_name} ({e})"
                    )),
                }
            }
        }
    }
    prop.status = "approved".to_string();
    let leader_notify = prop.leader.trim().to_string();
    let prop_id = prop.id.clone();
    let saved = save_team_proposal(workspace, prop)?;
    if !leader_notify.is_empty() && leader_notify != "you" {
        let msg = format!("[TEAM APPROVED] {prop_id} | {}", actions.join("; "));
        let _ = send_merged_message(workspace, "user", &leader_notify, &msg);
    }
    Ok((saved, actions))
}

/// Reject the pending `.git/terminal-only/team.json` proposal and notify the leader.
pub fn reject_team_proposal(workspace: &Path) -> Result<TeamProposal, String> {
    reject_team_proposal_id(workspace, None)
}

/// Reject open proposal `id` (the newest open one when None).
pub fn reject_team_proposal_id(workspace: &Path, id: Option<&str>) -> Result<TeamProposal, String> {
    let mut prop = open_team_proposal(workspace, id)?;
    prop.status = "rejected".to_string();
    let leader_notify = prop.leader.trim().to_string();
    let prop_id = prop.id.clone();
    let saved = save_team_proposal(workspace, prop)?;
    if !leader_notify.is_empty() && leader_notify != "you" {
        let msg = format!("[TEAM REJECTED] {prop_id} was rejected by the user");
        let _ = send_merged_message(workspace, "user", &leader_notify, &msg);
    }
    clear_desk_approvals(workspace, &saved);
    Ok(saved)
}

/// Build a live `UiState` snapshot from the workspace's git, sessions, desk queue, and contracts.
pub fn build_ui_state(workspace: &Path) -> UiState {
    build_ui_state_with_flag(workspace, true)
}

/// Discover local harness projects on this machine (`primary_workspace` first, followed by
/// existing non-UNC, non-swarm local checkouts in `~/.llm_harness/projects.json`).
pub fn discover_projects(primary_workspace: &Path) -> Vec<UiState> {
    let mut out = vec![build_ui_state_with_flag(primary_workspace, true)];
    let primary_key = norm_ws_key(primary_workspace);
    let Some(home) = home_harness_dir() else {
        return out;
    };
    let Ok(raw) = fs::read_to_string(home.join("projects.json")) else {
        return out;
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return out;
    };
    let Some(proj_map) = val.get("projects").and_then(|p| p.as_object()) else {
        return out;
    };

    let mut candidates: Vec<(u64, PathBuf)> = Vec::new();
    let mut seen = BTreeSet::new();
    seen.insert(primary_key);

    for (raw_path, meta) in proj_map {
        let trimmed = raw_path.trim();
        if trimmed.is_empty() || trimmed.starts_with("\\\\") || trimmed.starts_with("//") {
            continue;
        }
        let lower = trimmed.replace('/', "\\").to_ascii_lowercase();
        if lower.contains(".swarm\\") {
            continue;
        }
        let p = PathBuf::from(trimmed);
        let key = norm_ws_key(&p);
        if !seen.insert(key) {
            continue;
        }
        if !p.join(".git").exists()
            && !harness_core::storage::MEMORY_DIRS.iter().any(|d| p.join(d).exists())
            && !p.join(".terminal-only").exists()
        {
            continue;
        }
        let last_used = meta
            .get("last_used")
            .and_then(|x| x.as_f64())
            .unwrap_or(0.0) as u64;
        candidates.push((last_used, p));
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in candidates.into_iter().take(10) {
        out.push(build_ui_state_with_flag(&path, false));
    }
    out
}

/// Phase 1 static bundle exporter: writes `projects.json`, `homeData.js`, `index.html`, and `assets/logo.png` into `out_dir`.
pub fn export_static_bundle(workspace: &Path, out_dir: &Path) -> Result<(), String> {
    harness_core::storage::make_dirs(out_dir).map_err(|e| format!("create export dir failed: {e}"))?;
    let states = discover_projects(workspace);
    let projects_json = serde_json::to_string_pretty(&states)
        .map_err(|e| format!("serialize projects.json failed: {e}"))?;
    write_atomic(&out_dir.join("projects.json"), projects_json.as_bytes())?;

    let home_js = format!("window.homeData = {};\n", projects_json);
    write_atomic(&out_dir.join("homeData.js"), home_js.as_bytes())?;

    let assets_dir = out_dir.join("assets");
    harness_core::storage::make_dirs(&assets_dir).map_err(|e| format!("create export assets dir failed: {e}"))?;
    let logo_disk = workspace.join("docs/assets/logo.png");
    let logo_bytes = fs::read(&logo_disk).unwrap_or_else(|_| EMBEDDED_LOGO.to_vec());
    write_atomic(&assets_dir.join("logo.png"), &logo_bytes)?;

    let static_tag = "<script src=\"homeData.js\"></script>";
    let index_html = if let Some(pos) = EMBEDDED_SPA.find("</head>") {
        let mut out = String::with_capacity(EMBEDDED_SPA.len() + static_tag.len());
        out.push_str(&EMBEDDED_SPA[..pos]);
        out.push_str(static_tag);
        out.push_str(&EMBEDDED_SPA[pos..]);
        out
    } else {
        format!("{static_tag}\n{EMBEDDED_SPA}")
    };
    write_atomic(&out_dir.join("index.html"), index_html.as_bytes())?;
    Ok(())
}

/// Generate a per-process hex token using stdlib OS-seeded RandomState plus time and PID.
pub fn generate_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id() as u64;
    let mut h1 = RandomState::new().build_hasher();
    h1.write_u128(nanos);
    h1.write_u64(pid);
    let mut h2 = RandomState::new().build_hasher();
    h2.write_u64(pid.rotate_left(17));
    h2.write_u128(nanos.wrapping_mul(0x9e3779b97f4a7c15));
    format!("{:016x}{:016x}", h1.finish(), h2.finish())
}

/// Which version of the page this is; an open page that hears another one from the server loads itself again.
fn page_id(html: &str) -> String {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    h.write(html.as_bytes());
    format!("{:016x}", h.finish())
}

fn inject_bootstrap(html: &str, token: &str) -> String {
    let bootstrap = format!(
        "<script>window.__HARNESS_API__={{token:\"{token}\",live:true,page:\"{}\"}};</script>",
        page_id(html)
    );
    if let Some(pos) = html.find("</head>") {
        let mut out = String::with_capacity(html.len() + bootstrap.len());
        out.push_str(&html[..pos]);
        out.push_str(&bootstrap);
        out.push_str(&html[pos..]);
        return out;
    }
    format!("{bootstrap}\n{html}")
}

// Comment (decision): the page served is the one built into this program, so the page and its server always fit; reading the project's ui.html first showed the owner main's old page for hours after a newer one was installed (message states, 2026-12-22). LLM_HARNESS_LIVE_UI=1 reads the project's file, for work on the page itself.
fn load_spa_html(workspace: &Path, token: &str) -> String {
    spa_html(workspace, token, live_ui())
}

fn live_ui() -> bool {
    std::env::var("LLM_HARNESS_LIVE_UI").is_ok_and(|v| v == "1")
}

fn spa_source(workspace: &Path, live: bool) -> std::borrow::Cow<'static, str> {
    let own = if live { fs::read_to_string(workspace.join("rust/crates/harness-desk/src/ui.html")).ok() } else { None };
    own.map(Into::into).unwrap_or(EMBEDDED_SPA.into())
}

fn spa_html(workspace: &Path, token: &str, live: bool) -> String {
    inject_bootstrap(&spa_source(workspace, live), token)
}

#[cfg(test)]
mod spa_source_tests {
    use super::*;

    #[test]
    fn a_projects_old_page_is_shown_only_when_asked_for() {
        let ws = std::env::temp_dir().join(format!("spa_source_{}", std::process::id()));
        let dir = ws.join("rust/crates/harness-desk/src");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("ui.html"), "<html><head></head>OLD PAGE</html>").unwrap();
        let shown = spa_html(&ws, "t", false);
        assert!(!shown.contains("OLD PAGE") && shown.contains("msgStage"));
        assert!(spa_html(&ws, "t", true).contains("OLD PAGE"));
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn the_page_keys_kept_card_spots_as_the_server_does() {
        // Comment (invariant): build_ui_state keys kept spots as goal, <name>|<checkout> and team:<member name>; the page's layKey must give the same strings, or a restore finds nothing and fails silently.
        let lay_key = EMBEDDED_SPA.lines().find(|l| l.starts_with("function layKey(")).expect("ui.html has layKey");
        for form in ["'goal'", "'team:'+((n.teamMember&&n.teamMember.name)||'')", "n.id+'|'+(n.checkout||'')"] {
            assert!(lay_key.contains(form), "layKey lost {form}");
        }
        assert!(EMBEDDED_SPA.contains("id:'goal',root:true") && EMBEDDED_SPA.contains("id:s.name,") && EMBEDDED_SPA.contains("id:'team:'+idx,"));
    }

    /// One function of the page: from its line to its closing line, or to the next top-level line for a one-line function.
    fn spa_fn(name: &str) -> &'static str {
        let at = EMBEDDED_SPA.find(&format!("\nfunction {name}(")).unwrap_or_else(|| panic!("ui.html has no function {name}")) + 1;
        let rest = &EMBEDDED_SPA[at..];
        let end = ["\n}\n", "\nfunction ", "\n// ", "\nvar "].iter().filter_map(|m| rest[1..].find(m).map(|e| e + 1 + if *m == "\n}\n" { 2 } else { 0 })).min().unwrap_or(rest.len());
        &rest[..end]
    }

    #[test]
    fn a_card_leads_with_its_first_role_and_shows_the_due_step_only_while_it_waits() {
        assert!(EMBEDDED_SPA.contains("jobs:s.jobs||[]") && EMBEDDED_SPA.contains("aliases:s.aliases||[]"), "the page keeps every role and the older names");
        let head = spa_fn("roleHeadHtml");
        assert!(head.contains("dueHtml(n)") && head.contains("moreRolesHtml(n)"), "{head}");
        assert!(spa_fn("dueHtml").contains("j.state==='waiting'&&j.due"), "the due step stands out only while a role waits");
        assert!(spa_fn("moreRolesHtml").contains("slice(1)"), "roles after the headline are small chips");
        assert!(EMBEDDED_SPA.contains("JSON.stringify(n.jobs)+'/'+n.area"), "a change to any role redraws the card");
    }

    #[test]
    fn the_filters_go_role_then_state_then_privilege_and_match_any_role() {
        assert!(EMBEDDED_SPA.contains("jobAndDutyFilters(kids,grp,dd)+grp('role','Privilege'"), "privilege comes after role and state");
        let f = spa_fn("jobAndDutyFilters");
        assert!(f.find("grp('job','Role'").unwrap() < f.find("grp('duty','State'").unwrap(), "role first, then state");
        let m = spa_fn("matchNode");
        assert!(m.contains("jobRoles(n).some") && m.contains("waitsForMe(n)") && m.contains("jobStates(n).indexOf(s)"), "{m}");
        assert!(f.contains("jobRoles(n)") && f.contains("jobStates(n)") && f.contains("filter(waitsForMe)") && f.contains("data-act=\"tf-me\""), "counts cover every role and 'waiting for me' is one click");
        assert!(spa_fn("waitsForMe").contains("indexOf('waiting')") && spa_fn("jobStates").contains("n.jobs.map"));
    }

    #[test]
    fn every_role_handed_over_draws_its_line_to_the_session_that_took_it_even_by_an_older_name() {
        let h = spa_fn("handOvers");
        assert!(h.contains("n.jobs.length?n.jobs") && h.contains("j.state==='handed'") && h.contains("n.aliases"), "{h}");
        assert!(h.contains("if(!at[a])at[a]=n.id"), "a card's own name wins over another card's older name");
        let draw = spa_fn("drawEdgesAndBubbles");
        assert!(draw.contains("handOvers(ns).forEach") && draw.contains("h.role+' handed over'"), "the line names the role that finished");
        assert!(!draw.contains("du.state!=='handed'"), "no second, headline-only path");
    }

    #[test]
    fn the_git_holders_card_has_a_small_badge_found_also_by_an_older_name() {
        let b = spa_fn("gitBadge");
        assert!(b.contains("STATE.git_holder") && b.contains("n.aliases") && b.contains("git-badge"), "{b}");
        assert!(EMBEDDED_SPA.contains("+cBadge+gitBadge(n)+"), "the badge sits beside the name on the card");
        assert!(EMBEDDED_SPA.contains("JSON.stringify((STATE&&STATE.git_holder)||null)"), "a move of the duty redraws the cards");
    }

    #[test]
    fn the_member_form_offers_roles_never_a_privilege_and_keeps_the_members_own_role_and_chat() {
        let spa = EMBEDDED_SPA;
        assert!(spa.contains("listWith(['developer','leader','ui-advisor','architect','ba','qa','pm'],m.role)"), "roles only, with the member's own among them");
        assert!(!spa.contains("listWith(['worker'") && !spa.contains("value||'worker'"), "worker is never offered or saved as a role");
        assert!(spa.contains("(as proposed)</option>"), "the member's own reuse chat stays selected when it is not among the idle ones");
    }

    #[test]
    fn a_rename_request_asks_the_owner_on_the_card_and_answers_through_the_engine() {
        let f = spa_fn("renameHtml");
        assert!(f.contains("asks to be renamed") && f.contains("data-act=\"sess-rename\"") && f.contains("data-ans=\"'+a+'\"") && f.contains("b('yes','Yes')+b('no','No')") && f.contains("once it is idle"), "{f}");
        assert!(EMBEDDED_SPA.contains("+noRoleHtml(n)+renameHtml(n)+dueHtml(n)"), "the question shows on the card");
        assert!(EMBEDDED_SPA.contains("act==='sess-rename'){apiCall('POST','/api/sessions/rename',{session:el.getAttribute('data-sess'),answer:el.getAttribute('data-ans')})"), "the answer goes to the engine's command");
        assert!(EMBEDDED_SPA.contains("rename:s.rename||null") && EMBEDDED_SPA.contains("JSON.stringify(n.rename||null)"), "a new request redraws the card");
    }

    #[test]
    fn a_card_with_no_role_says_it_cannot_work_offers_its_suggestion_and_is_one_filter_click_away() {
        let n = spa_fn("noRoleHtml");
        assert!(n.contains("no role: it cannot work until it has one") && n.contains("n-due") && n.contains("data-act=\"sess-job-hint\"") && n.contains("n.job_hint"), "{n}");
        assert!(EMBEDDED_SPA.contains("act==='sess-job-hint'){apiCall('POST','/api/sessions/job'"), "the suggestion is set through the engine's own command, like Set role");
        assert!(spa_fn("jobAndDutyFilters").contains("data-act=\"tf-norole\"") && EMBEDDED_SPA.contains("act==='tf-norole'"), "one click finds them");
    }

    #[test]
    fn the_owner_sets_adds_changes_or_takes_away_a_role_on_the_card() {
        assert!(EMBEDDED_SPA.contains("data-act=\"sess-job-add\"") && EMBEDDED_SPA.contains("+jobRowsHtml(n,dis)+"), "Add sits beside Set role, and every role has its row");
        let rows = spa_fn("jobRowsHtml");
        assert!(rows.contains("data-act=\"sess-job-change\"") && rows.contains("data-act=\"sess-job-remove\""), "{rows}");
        let ch = spa_fn("roleChange");
        assert!(ch.contains("'/api/sessions/job'") && ch.contains("op:op") && ch.contains("from:op==='change'?from:''"), "{ch}");
    }

    #[test]
    fn no_card_or_row_has_a_colour_strip_on_a_side() {
        // Comment (invariant): owner N055: no colour strip on a side of any card or row, anywhere; a 1px hairline between panes is no strip
        for side in ["border-left:", "border-right:"] {
            for (at, _) in EMBEDDED_SPA.match_indices(side) {
                let v: String = EMBEDDED_SPA[at + side.len()..].chars().take_while(|c| *c != ';' && *c != '}' && *c != '"').collect();
                assert!(v.starts_with("1px") || v.starts_with('0') || v == "none", "a side strip: {side}{v}");
            }
        }
        assert!(!EMBEDDED_SPA.contains("t-node rc") && !EMBEDDED_SPA.contains(".t-node.rc"));
    }

    #[test]
    fn every_eased_change_goes_through_one_helper_that_reduced_motion_switches_off() {
        assert_eq!(EMBEDDED_SPA.matches(".animate(").count(), 1, "only play animates");
        assert!(spa_fn("play").contains(".animate(") && spa_fn("play").contains("motionMs()"));
        assert!(spa_fn("motionMs").contains("'--t'") && EMBEDDED_SPA.contains("@media (prefers-reduced-motion:reduce){:root{--t:0s}}"));
        assert!(spa_fn("syncParts").contains("if(e.html!==p.html)"), "only a changed part is rewritten, so nothing flickers");
    }

    #[test]
    fn channel_rows_come_from_the_engine_and_answer_through_the_desk() {
        let rows = spa_fn("chRows");
        assert!(rows.contains("e.row||e.id") && rows.contains("e.step") && !rows.contains(".sort("), "the engine decides rows; the page sorts nothing");
        assert_eq!(EMBEDDED_SPA.matches("'/api/desk/answer'").count(), 1, "one answer path, the desk's own");
        let keys = spa_fn("chKeys");
        assert!(keys.contains("if(!rowFree(r))return [];") && keys.contains("{key:'stop',label:'Stop',drop:true"), "buttons only on a free first step; Stop is never the default");
        let free = spa_fn("rowFree");
        assert!(free.contains("!h.why") && free.contains("!ANSWERED[h.id]") && free.contains("!h.running"));
        assert!(spa_fn("chooseKey").contains("k.def?deskAnswer(sess,id,key):askFirst(sess,r,k)"));
        assert!(spa_fn("chPart").contains("r.steps.slice(1)") && spa_fn("chPart").contains("then: "));
    }

    #[test]
    fn a_prompt_borrows_the_console_and_the_dialog_survives_a_poll() {
        assert!(spa_fn("chArrive").contains("if(!conRow(s))conShow(s,r.id)"), "a new prompt never takes the console from another open prompt");
        assert!(spa_fn("conShow").contains("conView(id).on"), "a closed or ended prompt gives the console back as it was");
        assert!(spa_fn("conTurn").contains("cvSave()") && spa_fn("cvSave").contains("localStorage.setItem"));
        assert!(spa_fn("askDlg").contains("document.body.insertAdjacentHTML"), "the one dialog lives outside the cards a poll rebuilds");
        assert!(spa_fn("askHolds").contains("r.head.id===a.id") && spa_fn("renderTree").contains("if(CH_ASK&&!askHolds(CH_ASK))askDlg().close();"));
        assert!(spa_fn("conTarget").contains("l.length===1?l[0]:null"));
    }

    #[test]
    fn the_projects_page_shows_only_a_count_that_leads_to_the_card() {
        let home = spa_fn("renderHome");
        assert!(!home.contains("wait-approve") && !home.contains("Waiting on you"), "no approval list on the Projects page");
        assert!(home.contains(" waiting for you: show next") && home.contains("data-act=\"wait-open\""));
        assert!(!EMBEDDED_SPA.contains("act==='wait-approve'") && !EMBEDDED_SPA.contains("PEEK"));
        assert!(EMBEDDED_SPA.contains("showCard(sn)") && spa_fn("showCard").contains("CH_FOUND=id") && spa_fn("showNextWait").contains("showCard(id)"));
    }

    #[test]
    fn the_page_server_makes_folders_only_through_make_dirs() {
        // Comment (constraint): on an SSHFS drive a folder that already exists answers access denied and create_dir_all fails, so the page's own code goes through harness_core::storage::make_dirs; only test setup may call create_dir_all
        let needle = concat!("create_", "dir_all(");
        for line in include_str!("web.rs").lines().filter(|l| l.contains(needle)) {
            assert!(line.trim_end().ends_with(".unwrap();"), "outside a test: {}", line.trim());
        }
    }

    #[test]
    fn every_open_proposal_is_one_next_away_and_answers_name_it() {
        assert!(EMBEDDED_SPA.contains("data-act=\"team-next\"") && EMBEDDED_SPA.contains("act==='team-next'"));
        assert!(EMBEDDED_SPA.contains("'/api/team/approve',{id:") && EMBEDDED_SPA.contains("'/api/team/reject',{id:"));
        assert!(EMBEDDED_SPA.contains("'/api/projects'+teamQ()"), "each poll names the proposal shown");
    }

    #[test]
    fn the_consoles_button_keeps_on_and_off_across_reloads() {
        let line = EMBEDDED_SPA.lines().find(|l| l.contains("act==='tog-cons'")).expect("the Consoles button");
        assert!(line.contains("conTurn(s.name,!any)") && !line.contains("NODE_CONS={}"), "every console turned on or off is kept, as the card's own button keeps it");
    }

    #[test]
    fn the_member_form_opens_with_the_members_own_role_chat_and_prefetch() {
        assert!(EMBEDDED_SPA.contains("listWith(['developer','leader','ui-advisor','architect','ba','qa','pm'],m.role)"));
        assert!(spa_fn("listWith").contains("own&&l.indexOf(own)<0?[own].concat(l):l"));
        assert!(EMBEDDED_SPA.contains("' (as proposed)</option>'"), "a reuse chat that is not idle now still shows as the member's own");
        assert!(EMBEDDED_SPA.contains("id=\"tmPrefetch\"") && EMBEDDED_SPA.contains("prefetch:(document.getElementById('tmPrefetch').value||'')"));
        assert!(EMBEDDED_SPA.contains("<summary class=\"g-flag\">Prefetch: '"), "a proposed member's prefetch opens on its card");
    }
}

#[derive(Debug, Deserialize)]
struct IdRequest {
    id: String,
}

#[derive(Debug, Deserialize)]
struct SendMessageRequest {
    #[serde(default)]
    from: String,
    to: String,
    body: String,
}

#[derive(Debug, Deserialize)]
struct TrustStartRequest {
    session: String,
    #[serde(default)]
    sandbox: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TrustReviewRequest {
    action: String,
    #[serde(default)]
    index: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct AddNoteRequest {
    #[serde(default)]
    owner: String,
    body: String,
}

#[derive(Debug, Deserialize)]
struct ApproveDeskRequest {
    id: String,
    #[serde(default)]
    review_action: Option<String>,
    #[serde(default)]
    index: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct SetRoleRequest {
    session: String,
    role: String,
    /// For a role: set (the default), add, remove or change.
    #[serde(default)]
    op: String,
    /// The role a change replaces.
    #[serde(default)]
    from: String,
}

#[derive(Debug, Deserialize)]
struct SessionRequest {
    session: String,
}

#[derive(Debug, Deserialize)]
struct EditNoteRequest {
    id: String,
    body: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateSessionRequest {
    pub name: String,
    #[serde(default)]
    pub aim: String,
    #[serde(default)]
    pub brief: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub parent: String,
}

#[derive(Debug, Deserialize)]
struct SetScopeRequest {
    session: String,
    #[serde(default)]
    aim: String,
    #[serde(default)]
    paths: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct AddContractRequest {
    #[serde(default)]
    advisor: String,
    paths: String,
    body: String,
}

#[derive(Debug, Default, Deserialize)]
pub struct UpdateSettingsRequest {
    #[serde(default)]
    pub goal: Option<String>,
    #[serde(default)]
    pub work_mode: Option<String>,
    #[serde(default)]
    pub portable_sessions: Option<String>,
    #[serde(default)]
    pub steward: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct KbSearchRequest {
    query: String,
}

#[derive(Debug, Deserialize)]
struct GroupRequest {
    action: String,
    group: String,
    #[serde(default)]
    session: String,
    #[serde(default)]
    folder: String,
}

#[derive(Debug, Deserialize)]
struct SwitchRequest {
    name: String,
    value: String,
}

#[derive(Debug, Deserialize)]
struct AllowlistRequest {
    action: String,
    #[serde(default)]
    program: String,
    #[serde(default)]
    args: String,
}

/// The knowledge library a project's searches read: its own folder, else the installed one.
pub fn knowledge_dir(workspace: &Path) -> PathBuf {
    let own = workspace.join("knowledge");
    if own.is_dir() { own } else { home_harness_dir().unwrap_or_default().join("knowledge") }
}

/// The projects this computer has used, newest first, straight from projects.json.
// Comment (constraint): no folder is touched here, since a listed network or sleeping drive can hold a call for minutes; a folder is only checked once the user picks it
pub fn registered_projects() -> Vec<(PathBuf, f64)> {
    let doc = home_harness_dir()
        .and_then(|h| fs::read_to_string(h.join("projects.json")).ok())
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .unwrap_or_default();
    let mut out: Vec<(PathBuf, f64)> = doc
        .get("projects")
        .and_then(|p| p.as_object())
        .map(|m| {
            m.iter()
                .filter(|(k, _)| !k.trim().is_empty() && !k.to_ascii_lowercase().contains(".swarm"))
                .map(|(k, v)| (PathBuf::from(k.trim()), v.get("last_used").and_then(|x| x.as_f64()).unwrap_or(0.0)))
                .collect()
        })
        .unwrap_or_default();
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out
}

/// Install the native hooks of Claude Code and Antigravity in the user's home folder. -> one line per app.
pub fn switch_host_hooks(workspace: &Path) -> Result<Vec<String>, String> {
    let target_root = if std::env::var_os("LLM_HARNESS_HOME").is_some() || workspace.starts_with(std::env::temp_dir()) {
        workspace.to_path_buf()
    } else {
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_else(|| workspace.to_path_buf())
    };
    let bin_path = locate_rust_harness_bin(workspace)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "llm_harness".to_string());
    let mut installed = Vec::new();
    for agent in ["antigravity", "claude-code"] {
        let p = crate::hooks::install_host_hooks(&target_root, agent, &bin_path).map_err(|e| format!("{agent}: {e}"))?;
        installed.push(format!("{agent} -> {}", p.display()));
    }
    Ok(installed)
}

fn allowed_local_workspaces(primary: &Path) -> Vec<PathBuf> {
    let mut out = vec![primary.to_path_buf()];
    let mut seen = BTreeSet::new();
    seen.insert(norm_ws_key(primary));
    let Some(home) = home_harness_dir() else {
        return out;
    };
    let Ok(raw) = fs::read_to_string(home.join("projects.json")) else {
        return out;
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return out;
    };
    let Some(proj_map) = val.get("projects").and_then(|p| p.as_object()) else {
        return out;
    };
    for raw_path in proj_map.keys() {
        let trimmed = raw_path.trim();
        if trimmed.is_empty() || trimmed.starts_with("\\\\") || trimmed.starts_with("//") {
            continue;
        }
        if trimmed.replace('/', "\\").to_ascii_lowercase().contains(".swarm\\") {
            continue;
        }
        let p = PathBuf::from(trimmed);
        if seen.insert(norm_ws_key(&p)) && (p.join(".git").exists() || harness_core::storage::MEMORY_DIRS.iter().any(|d| p.join(d).exists())) {
            out.push(p);
        }
    }
    out
}

fn resolve_target_workspace(primary: &Path, requested: &str) -> Result<PathBuf, &'static str> {
    let req = requested.trim();
    if req.is_empty() {
        return Ok(primary.to_path_buf());
    }
    let req_key = norm_ws_key(Path::new(req));
    for cand in allowed_local_workspaces(primary) {
        if norm_ws_key(&cand) == req_key {
            return Ok(cand);
        }
    }
    Err("unregistered workspace")
}

fn sync_user_terminal_message(workspace: &Path, to: &str, body: &str) {
    if std::env::var_os("LLM_HARNESS_HOME").is_none() && workspace.starts_with(std::env::temp_dir()) {
        return;
    }
    let Some(home) = home_harness_dir() else {
        return;
    };
    let um_path = home.join("user_messages.json");
    let mut doc: serde_json::Map<String, serde_json::Value> = fs::read_to_string(&um_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    // Comment (constraint): the chat looks under the engine's own key for its folder; any other spelling of the folder is never read
    let key = harness_core::engine::r2::deskact::norm_real_path(&workspace.to_string_lossy());
    let mut arr: Vec<serde_json::Value> = doc
        .remove(&key)
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    if arr.len() >= 9 {
        let drop_n = arr.len() - 9;
        arr.drain(0..drop_n);
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    let clipped: String = body.trim().replace("\r\n", "\n").chars().take(2000).collect();
    arr.push(serde_json::json!({
        "at": now,
        "session": to,
        "text": clipped,
        "seen": [],
    }));
    doc.insert(key, serde_json::Value::Array(arr));
    if let Ok(txt) = serde_json::to_string_pretty(&serde_json::Value::Object(doc)) {
        let _ = write_atomic(&um_path, txt.as_bytes());
    }
}

/// Send a message from any page of the repository: it is stored in the checkout each reader works in.
// Comment (decision): owner 2026-12-28: "That message send doesn't work?"; the page was open on the main folder and kept the message there, while the session it showed works in a worktree and reads only its own folder
pub fn send_merged_message(workspace: &Path, from: &str, to: &str, msg_body: &str) -> Result<harness_git::messages::Message, String> {
    let mut homes: Vec<(PathBuf, Vec<&str>)> = Vec::new();
    for t in to.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        let home = if t == "*" { workspace.to_path_buf() } else { session_home(workspace, t) };
        match homes.iter_mut().find(|(h, _)| *h == home) {
            Some((_, names)) => names.push(t),
            None => homes.push((home, vec![t])),
        }
    }
    let mut first = None;
    for (home, names) in &homes {
        let sent = send_in_checkout(home, from, &names.join(", "), msg_body)?;
        first.get_or_insert(sent);
    }
    first.ok_or_else(|| "no reader is named".to_string())
}

fn send_in_checkout(
    workspace: &Path,
    from: &str,
    to: &str,
    msg_body: &str,
) -> Result<harness_git::messages::Message, String> {
    let mpath = messages_store_path(workspace);
    if let Some(parent) = mpath.parent() {
        harness_core::storage::make_dirs(parent).map_err(|e| e.to_string())?;
    }
    let py_path = own_state_dir(workspace).join("messages.json");
    let mut py_doc: serde_json::Value = fs::read_to_string(&py_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| serde_json::json!({ "seq": 0, "msgs": [] }));
    let py_seq = py_doc
        .get("seq")
        .and_then(|x| x.as_u64())
        .unwrap_or(0) as u32;

    let mut q = MessageQueue::load(&mpath);
    if py_seq > q.next_id {
        q.next_id = py_seq;
    }
    let msg = q.send(from, to, msg_body);
    q.save(&mpath)?;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    let broadcast = to == "*";
    let targets: Vec<&str> = if broadcast {
        Vec::new()
    } else {
        to.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).collect()
    };
    let mut receipts = serde_json::Map::new();
    for t in &targets {
        receipts.insert(
            (*t).to_string(),
            serde_json::json!({ "state": "queued", "note": "", "time": now }),
        );
    }
    if let Some(obj) = py_doc.as_object_mut() {
        obj.insert("seq".to_string(), serde_json::json!(q.next_id));
        let arr = obj
            .entry("msgs".to_string())
            .or_insert_with(|| serde_json::json!([]))
            .as_array_mut();
        if let Some(list) = arr {
            list.push(serde_json::json!({
                "id": msg.id,
                "from": from,
                "text": msg_body,
                "key": format!("webui|{from}|{to}|{msg_body}"),
                "time": now,
                "broadcast": broadcast,
                "receipts": receipts,
            }));
        }
        if let Ok(txt) = serde_json::to_string_pretty(&py_doc) {
            let _ = write_atomic(&py_path, txt.as_bytes());
        }
    }

    if from == "you" && !broadcast {
        for t in &targets {
            sync_user_terminal_message(workspace, t, msg_body);
        }
    }
    Ok(msg)
}

fn py_msg_is_acked(item: &serde_json::Value) -> bool {
    item.get("acked")
        .or_else(|| item.get("handled"))
        .and_then(|b| b.as_bool())
        .unwrap_or_else(|| {
            item.get("receipts")
                .and_then(|x| x.as_object())
                .filter(|rc| !rc.is_empty())
                .map(|rc| {
                    rc.values().all(|r| {
                        let st = r.get("state").and_then(|x| x.as_str()).unwrap_or("queued");
                        !matches!(st, "queued" | "delivered")
                    })
                })
                .unwrap_or(false)
        })
}

pub fn ack_merged_message(workspace: &Path, id: &str) -> Result<bool, String> {
    match ack_or_delete_message(workspace, id, false) {
        Ok(()) => Ok(true),
        Err(("404 Not Found", _)) => Ok(false),
        Err((_, e)) => Err(e.to_string()),
    }
}

pub fn delete_merged_message(workspace: &Path, id: &str) -> Result<(), String> {
    ack_or_delete_message(workspace, id, true).map_err(|(_, e)| e.to_string())
}

fn ack_or_delete_message(workspace: &Path, id: &str, delete: bool) -> Result<(), (&'static str, &'static str)> {
    let id = id.trim();
    let others = sibling_checkouts(workspace);
    if let Some((folder, plain)) = others.iter().find_map(|(f, _)| Some((f, id.strip_suffix(checkout_mark(f).as_str())?))) {
        return ack_or_delete_in(folder, plain, delete);
    }
    let here = ack_or_delete_in(workspace, id, delete);
    if !matches!(here, Err(("404 Not Found", _))) {
        return here;
    }
    match others.iter().find(|(f, _)| checkout_messages(f).iter().any(|m| m.id.eq_ignore_ascii_case(id))) {
        Some((folder, _)) => ack_or_delete_in(folder, id, delete),
        None => here,
    }
}

fn ack_or_delete_in(
    workspace: &Path,
    id: &str,
    delete: bool,
) -> Result<(), (&'static str, &'static str)> {
    let mut hit = false;
    let mpath = messages_store_path(workspace);
    if mpath.is_file() {
        let mut q = MessageQueue::load(&mpath);
        if let Some(idx) = q
            .messages
            .iter()
            .position(|m| m.id.eq_ignore_ascii_case(id.trim()))
        {
            if delete {
                if q.messages[idx].acked {
                    return Err(("409 Conflict", "cannot delete handled message"));
                }
                q.messages.remove(idx);
            } else {
                q.messages[idx].acked = true;
            }
            q.save(&mpath)
                .map_err(|_| ("500 Internal Server Error", "failed saving messages_rs.json"))?;
            hit = true;
        }
    }

    let py_path = own_state_dir(workspace).join("messages.json");
    if let Ok(raw) = fs::read_to_string(&py_path) {
        if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&raw) {
            let key = if val.get("msgs").and_then(|x| x.as_array()).is_some() {
                Some("msgs")
            } else if val.get("messages").and_then(|x| x.as_array()).is_some() {
                Some("messages")
            } else {
                None
            };
            if let Some(k) = key {
                if let Some(arr) = val.get_mut(k).and_then(|x| x.as_array_mut()) {
                    if let Some(idx) = arr.iter().position(|m| {
                        m.get("id")
                            .and_then(|x| x.as_str())
                            .map(|s| s.eq_ignore_ascii_case(id.trim()))
                            .unwrap_or(false)
                    }) {
                        let already = py_msg_is_acked(&arr[idx]);
                        if delete {
                            if already && !hit {
                                return Err(("409 Conflict", "cannot delete handled message"));
                            }
                            arr.remove(idx);
                        } else if let Some(obj) = arr[idx].as_object_mut() {
                            obj.insert("acked".to_string(), serde_json::Value::Bool(true));
                            if let Some(rc) = obj.get_mut("receipts").and_then(|x| x.as_object_mut()) {
                                for r in rc.values_mut() {
                                    if let Some(ro) = r.as_object_mut() {
                                        ro.insert("state".to_string(), serde_json::json!("ack"));
                                    }
                                }
                            }
                        }
                        if let Ok(txt) = serde_json::to_string_pretty(&val) {
                            let _ = write_atomic(&py_path, txt.as_bytes());
                            hit = true;
                        }
                    }
                }
            }
        }
    }
    if hit {
        return Ok(());
    }

    if id.trim().to_ascii_uppercase().starts_with("PM-") {
        if let Some(home) = home_harness_dir() {
            let pm_path = home.join("peer_messages.json");
            if let Ok(raw) = fs::read_to_string(&pm_path) {
                if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&raw) {
                    if let Some(arr) = val.get_mut("msgs").and_then(|x| x.as_array_mut()) {
                        if let Some(idx) = arr.iter().position(|m| {
                            m.get("id")
                                .and_then(|x| x.as_str())
                                .map(|s| s.eq_ignore_ascii_case(id.trim()))
                                .unwrap_or(false)
                        }) {
                            let already = arr[idx]
                                .get("acked")
                                .and_then(|b| b.as_bool())
                                .unwrap_or(false);
                            if delete {
                                if already {
                                    return Err(("409 Conflict", "cannot delete handled message"));
                                }
                                arr.remove(idx);
                            } else if let Some(obj) = arr[idx].as_object_mut() {
                                obj.insert("acked".to_string(), serde_json::Value::Bool(true));
                                if let Some(ro) = obj.get_mut("receipt").and_then(|x| x.as_object_mut()) {
                                    ro.insert("state".to_string(), serde_json::json!("ack"));
                                }
                            }
                            if let Ok(txt) = serde_json::to_string_pretty(&val) {
                                let _ = write_atomic(&pm_path, txt.as_bytes());
                                return Ok(());
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(ms_str) = id
        .trim()
        .strip_prefix("UM-")
        .or_else(|| id.trim().strip_prefix("um-"))
    {
        if let Ok(target_ms) = ms_str.parse::<u64>() {
            if let Some(home) = home_harness_dir() {
                let um_path = home.join("user_messages.json");
                if let Ok(raw) = fs::read_to_string(&um_path) {
                    if let Ok(serde_json::Value::Object(mut map)) = serde_json::from_str(&raw) {
                        let target_ws = norm_ws_key(workspace);
                        let ws_key = map
                            .keys()
                            .find(|k| norm_ws_key(Path::new(k)) == target_ws)
                            .cloned();
                        if let Some(k) = ws_key {
                            if let Some(arr) = map.get_mut(&k).and_then(|x| x.as_array_mut()) {
                                if let Some(idx) = arr.iter().position(|m| {
                                    let ms = (m.get("at").and_then(|x| x.as_f64()).unwrap_or(0.0)
                                        * 1000.0)
                                        as u64;
                                    ms == target_ms
                                }) {
                                    let already = arr[idx]
                                        .get("seen")
                                        .and_then(|x| x.as_array())
                                        .map(|s| !s.is_empty())
                                        .unwrap_or(false);
                                    if delete {
                                        if already {
                                            return Err((
                                                "409 Conflict",
                                                "cannot delete handled message",
                                            ));
                                        }
                                        arr.remove(idx);
                                    } else if let Some(obj) = arr[idx].as_object_mut() {
                                        let sess = obj
                                            .get("session")
                                            .and_then(|x| x.as_str())
                                            .unwrap_or("webui")
                                            .to_string();
                                        obj.insert("seen".to_string(), serde_json::json!([sess]));
                                    }
                                    if let Ok(txt) =
                                        serde_json::to_string_pretty(&serde_json::Value::Object(map))
                                    {
                                        let _ = write_atomic(&um_path, txt.as_bytes());
                                        return Ok(());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    Err(("404 Not Found", "not found"))
}

pub fn add_standing_contract(
    workspace: &Path,
    advisor_raw: &str,
    paths_raw: &str,
    body_raw: &str,
) -> Result<UiContract, String> {
    let advisor = if advisor_raw.trim().is_empty() {
        "proj-advisor"
    } else {
        advisor_raw.trim()
    };
    if !valid_id(advisor) {
        return Err("invalid advisor session name".to_string());
    }
    let paths: Vec<String> = paths_raw
        .split(',')
        .map(norm_rel_path)
        .filter(|p| !p.is_empty())
        .collect();
    if paths.is_empty() {
        return Err("at least one target path or glob is required".to_string());
    }
    let body = body_raw.trim();
    if body.is_empty() {
        return Err("contract text is required".to_string());
    }
    if body.chars().count() > 800 {
        return Err("standing contract text exceeds 800-character cap".to_string());
    }

    let seq_path = own_state_dir(workspace).join("contracts_seq.json");
    let seq_n = fs::read_to_string(&seq_path)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.get("n").and_then(|x| x.as_u64()))
        .unwrap_or(0) as u32;

    let py_path = mem_dir(workspace).join("contracts.json");
    let mut py_map: serde_json::Map<String, serde_json::Value> = fs::read_to_string(&py_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let max_py = py_map
        .keys()
        .filter_map(|k| k.strip_prefix('C')?.parse::<u32>().ok())
        .max()
        .unwrap_or(0);

    let rs_path = mem_dir(workspace).join("contracts_rs.json");
    let mut rs_store = ContractStore::load(&rs_path);
    let max_rs = rs_store
        .contracts
        .iter()
        .filter_map(|c| c.id.strip_prefix('C')?.parse::<u32>().ok())
        .max()
        .unwrap_or(0)
        .max(rs_store.next_id);

    let next_n = seq_n.max(max_py).max(max_rs) + 1;
    let id = format!("C{:03}", next_n);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);

    if let Some(p) = seq_path.parent() {
        let _ = harness_core::storage::make_dirs(p);
    }
    let _ = write_atomic(
        &seq_path,
        serde_json::json!({ "n": next_n }).to_string().as_bytes(),
    );

    py_map.insert(
        id.clone(),
        serde_json::json!({
            "by": advisor,
            "paths": paths,
            "text": body,
            "kind": "standing",
            "opener": advisor,
            "at": now,
        }),
    );
    if let Some(p) = py_path.parent() {
        harness_core::storage::make_dirs(p).map_err(|e| e.to_string())?;
    }
    let py_txt = serde_json::to_string_pretty(&serde_json::Value::Object(py_map))
        .map_err(|e| e.to_string())?;
    write_atomic(&py_path, py_txt.as_bytes())?;

    let target_glob = paths.join(", ");
    rs_store.next_id = next_n;
    rs_store.contracts.push(harness_rules::contracts::Contract {
        id: id.clone(),
        advisor: advisor.to_string(),
        target_glob: target_glob.clone(),
        body: body.to_string(),
        active: true,
    });
    let _ = rs_store.save(&rs_path);

    Ok(UiContract {
        id,
        advisor: advisor.to_string(),
        paths,
        target_glob,
        body: body.to_string(),
        active: true,
    })
}

pub fn close_contract_any(workspace: &Path, id: &str) -> Result<bool, String> {
    let target = id.trim();
    if !valid_id(target) {
        return Err("invalid contract id".to_string());
    }
    let mut found = false;

    let rs_path = mem_dir(workspace).join("contracts_rs.json");
    if rs_path.is_file() {
        let mut rs_store = ContractStore::load(&rs_path);
        for c in &mut rs_store.contracts {
            if c.id.eq_ignore_ascii_case(target) && c.active {
                c.active = false;
                found = true;
            }
        }
        if found {
            rs_store.save(&rs_path)?;
        }
    }

    for py_path in [
        mem_dir(workspace).join("contracts.json"),
        own_state_dir(workspace).join("contracts.json"),
    ] {
        if let Ok(raw) = fs::read_to_string(&py_path) {
            if let Ok(serde_json::Value::Object(mut map)) = serde_json::from_str(&raw) {
                let hit = map
                    .keys()
                    .find(|k| k.eq_ignore_ascii_case(target))
                    .cloned();
                if let Some(k) = hit {
                    map.remove(&k);
                    found = true;
                    let txt = serde_json::to_string_pretty(&serde_json::Value::Object(map))
                        .map_err(|e| e.to_string())?;
                    write_atomic(&py_path, txt.as_bytes())?;
                }
            }
        }
    }
    Ok(found)
}

pub fn create_unclaimed_session(
    workspace: &Path,
    req: CreateSessionRequest,
) -> Result<String, String> {
    let name = req.name.trim();
    if !valid_id(name) || name.eq_ignore_ascii_case("goal") || name.eq_ignore_ascii_case("you") {
        return Err("valid session name (letters, digits, '-', '_') is required".to_string());
    }
    let aim = req.aim.trim();
    if aim.is_empty() {
        return Err("session aim is required".to_string());
    }
    let st_now = build_ui_state(workspace);
    if st_now.sessions.iter().any(|s| s.name.eq_ignore_ascii_case(name)) {
        return Err(format!("session '{name}' already exists"));
    }
    let role_spec = if req.role.trim().is_empty() {
        "worker+advisor"
    } else {
        req.role.trim()
    };
    let (roles, lens, worker_limit) = resolve_role_or_lens(role_spec)?;
    let parent = req.parent.trim();
    let creator = if !parent.is_empty() && valid_id(parent) {
        parent
    } else {
        name
    };
    let brief = req.brief.trim();

    let sfile = sessions_store_path(workspace);
    if let Some(p) = sfile.parent() {
        harness_core::storage::make_dirs(p).map_err(|e| e.to_string())?;
    }
    let mut reg = SessionRegistry::load(&sfile);
    reg.sessions.insert(
        name.to_string(),
        SessionRecord {
            aim: aim.to_string(),
            roles: roles.clone(),
            lens: lens.clone(),
            worker_limit,
            scope: None,
            dirty_files: Vec::new(),
        },
    );
    reg.save(&sfile)?;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    let machine = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_default();

    let state_dir = sfile.parent().unwrap_or(workspace);
    let _ = harness_git::shared_state::with_state_lock(
        state_dir,
        harness_git::shared_state::LOCK_WAIT,
        || {
            let mut doc = harness_git::shared_state::read_object(&sfile)?.unwrap_or_default();
            let slot = doc
                .entry(name.to_string())
                .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
            if let serde_json::Value::Object(py_rec) = slot {
                py_rec.insert("aim".to_string(), serde_json::json!(aim));
                py_rec.insert("unclaimed".to_string(), serde_json::Value::Bool(true));
                py_rec.insert("brief".to_string(), serde_json::json!(brief));
                py_rec.insert("created_by".to_string(), serde_json::json!(creator));
                py_rec.insert("last_active".to_string(), serde_json::json!(now));
                py_rec.insert("role".to_string(), serde_json::json!(role_spec));
                py_rec.insert("roles".to_string(), serde_json::json!(roles));
                if let Some(ref l) = lens {
                    py_rec.insert("lens".to_string(), serde_json::json!(l));
                }
                if !machine.is_empty() {
                    py_rec.insert("last_machine".to_string(), serde_json::json!(machine));
                }
            }
            let txt = harness_git::shared_state::to_python_json(&serde_json::Value::Object(doc))?;
            write_atomic(&sfile, txt.as_bytes())
        },
    );

    if st_now.settings.portable_sessions != "off" {
        let pdir = mem_dir(workspace).join("sessions");
        let _ = harness_core::storage::make_dirs(&pdir);
        let portable_doc = serde_json::json!({
            "name": name,
            "machine": if st_now.settings.portable_sessions == "redact" { "" } else { machine.as_str() },
            "status": "unclaimed",
            "aim": aim,
            "brief": brief,
            "created_by": creator,
            "role": role_spec,
            "roles": roles,
            "lens": lens.unwrap_or_default(),
            "link": "",
            "branch": st_now.branch,
            "dirty_files": 0,
            "updated_at": now,
        });
        if let Ok(txt) = serde_json::to_string_pretty(&portable_doc) {
            let _ = write_atomic(&pdir.join(format!("{name}.json")), txt.as_bytes());
        }
    }

    Ok(name.to_string())
}

pub fn end_session_clean(workspace: &Path, sess: &str) -> Result<(), (&'static str, String)> {
    let home = session_home(workspace, sess.trim());
    let workspace = home.as_path();
    let target = sess.trim();
    if !valid_id(target) {
        return Err(("400 Bad Request", "invalid session id".to_string()));
    }
    let st_now = build_ui_state(workspace);
    let Some(found) = st_now.sessions.iter().find(|s| s.name == target) else {
        return Err(("404 Not Found", format!("session '{target}' not found")));
    };
    if !found.dirty_files.is_empty() {
        return Err((
            "409 Conflict",
            format!(
                "session '{target}' has {} uncommitted file(s); commit or revert before ending",
                found.dirty_files.len()
            ),
        ));
    }

    let sfile = sessions_store_path(workspace);
    if sfile.is_file() {
        let mut reg = SessionRegistry::load(&sfile);
        if reg.sessions.remove(target).is_some() {
            reg.save(&sfile)
                .map_err(|e| ("500 Internal Server Error", e))?;
        }
    }
    let legacy_rs = own_state_dir(workspace).join("sessions_rs.json");
    if legacy_rs.is_file() {
        let mut legacy_reg = SessionRegistry::load(&legacy_rs);
        if legacy_reg.sessions.remove(target).is_some() {
            let _ = legacy_reg.save(&legacy_rs);
        }
    }

    let portable_file = mem_dir(workspace)
        .join("sessions")
        .join(format!("{target}.json"));
    if portable_file.is_file() {
        let _ = fs::remove_file(&portable_file);
    }
    Ok(())
}

pub fn set_session_scope(
    workspace: &Path,
    sess: &str,
    aim_raw: &str,
    raw_paths: &[String],
) -> Result<Vec<String>, String> {
    let target = sess.trim();
    if !valid_id(target) {
        return Err("invalid session id".to_string());
    }
    let clean_paths: Vec<String> = raw_paths
        .iter()
        .flat_map(|s| s.split(','))
        .map(norm_rel_path)
        .filter(|p| !p.is_empty())
        .collect();

    let home = session_home(workspace, target);
    let workspace = home.as_path();
    let sfile = sessions_store_path(workspace);
    if let Some(p) = sfile.parent() {
        harness_core::storage::make_dirs(p).map_err(|e| e.to_string())?;
    }
    let mut reg = SessionRegistry::load(&sfile);
    let st_now = build_ui_state(workspace);
    for s in st_now.sessions.iter().filter(|s| s.checkout.is_empty()) {
        reg.sessions
            .entry(s.name.clone())
            .or_insert_with(|| SessionRecord {
                aim: s.aim.clone(),
                roles: s.roles.clone(),
                lens: s.lens.clone(),
                worker_limit: None,
                scope: (!s.scope_paths.is_empty()).then_some(ScopeClaim {
                    aim: s.scope_aim.clone(),
                    paths: s.scope_paths.clone(),
                }),
                dirty_files: s.dirty_files.clone(),
            });
    }

    let scope_aim = if aim_raw.trim().is_empty() {
        reg.sessions
            .get(target)
            .map(|r| r.aim.clone())
            .filter(|a| !a.is_empty())
            .unwrap_or_else(|| "Web UI scope grant".to_string())
    } else {
        aim_raw.trim().to_string()
    };

    let claimed = if clean_paths.is_empty() {
        reg.release_scope(target);
        Vec::new()
    } else {
        reg.claim_scope(target, &scope_aim, &clean_paths)?
    };
    reg.save(&sfile)?;
    Ok(claimed)
}

pub fn update_ui_settings(
    workspace: &Path,
    req: UpdateSettingsRequest,
) -> Result<UiSettings, String> {
    if let Some(goal) = req.goal {
        let gdir = mem_dir(workspace);
        harness_core::storage::make_dirs(&gdir).map_err(|e| e.to_string())?;
        let trimmed = goal.trim();
        let content = if trimmed.is_empty() {
            String::new()
        } else {
            format!("{trimmed}\n")
        };
        write_atomic(&gdir.join("goal.md"), content.as_bytes())?;
    }

    if req.work_mode.is_some() || req.portable_sessions.is_some() {
        let next_wm = match req.work_mode {
            Some(wm) => Some(WorkMode::from_word(&wm).ok_or_else(|| format!("invalid work_mode '{wm}' (expected one-machine|solo|collab)"))?.word()),
            None => None,
        };
        let next_pm = match req.portable_sessions {
            Some(pm) => Some(match pm.trim().to_ascii_lowercase().as_str() {
                "on" => "on",
                "redact" => "redact",
                "off" => "off",
                other => {
                    return Err(format!(
                        "invalid portable_sessions '{other}' (expected on|redact|off)"
                    ))
                }
            }),
            None => None,
        };
        harness_core::session::update_git_policy_json(workspace, |map| {
            if let Some(w) = next_wm {
                map.insert("work_mode".to_string(), serde_json::json!(w));
            }
            if let Some(p) = next_pm {
                map.insert("portable_sessions".to_string(), serde_json::json!(p));
            }
        })
        .map_err(|e| e.to_string())?;
    }

    if let Some(on) = req.steward {
        let st_path = own_state_dir(workspace).join("steward.json");
        if let Some(p) = st_path.parent() {
            harness_core::storage::make_dirs(p).map_err(|e| e.to_string())?;
        }
        let txt = serde_json::json!({ "on": on }).to_string();
        write_atomic(&st_path, txt.as_bytes())?;
    }

    Ok(load_ui_settings(workspace))
}

fn is_loopback_host(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let no_scheme = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .unwrap_or(trimmed);
    let authority = no_scheme
        .split(&['/', '?', '#'][..])
        .next()
        .unwrap_or("");
    let host = if let Some(rest) = authority.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    matches!(
        host.to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost" | "::1"
    )
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() || ab.is_empty() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    let prefix = format!("{key}=");
    query.split('&').find_map(|kv| kv.strip_prefix(&prefix))
}

fn cookie_param<'a>(cookie_header: &'a str, key: &str) -> Option<&'a str> {
    let prefix = format!("{key}=");
    cookie_header
        .split(';')
        .find_map(|kv| kv.trim().strip_prefix(&prefix))
}

fn read_json_body(
    reader: &mut BufReader<TcpStream>,
    content_len: usize,
) -> Result<Vec<u8>, (&'static str, &'static [u8])> {
    if content_len == 0 {
        return Ok(Vec::new());
    }
    if content_len > MAX_BODY_BYTES {
        return Err(("413 Payload Too Large", b"{\"ok\":false,\"error\":\"body too large\"}"));
    }
    let mut buf = vec![0u8; content_len];
    reader
        .read_exact(&mut buf)
        .map_err(|_| ("400 Bad Request", b"{\"ok\":false,\"error\":\"incomplete body\"}" as &[u8]))?;
    Ok(buf)
}

fn send_json(stream: &mut TcpStream, status: &str, val: serde_json::Value) {
    let body = serde_json::to_vec(&val).unwrap_or_else(|_| b"{}".to_vec());
    send_http(stream, status, "application/json", &body);
}

fn parse_review_action(raw: &str, index: Option<usize>) -> Result<ReviewAction, &'static str> {
    let act_raw = raw.trim().to_ascii_lowercase();
    if act_raw == "k" || act_raw == "keep" {
        Ok(ReviewAction::Keep)
    } else if act_raw == "c" || act_raw == "continue" {
        Ok(ReviewAction::Continue)
    } else if act_raw == "d" || act_raw == "discard" {
        Ok(ReviewAction::Discard)
    } else if act_raw == "q" || act_raw == "quit" {
        Ok(ReviewAction::Quit)
    } else if act_raw == "r" || act_raw == "rollback" {
        index
            .map(ReviewAction::Rollback)
            .ok_or("rollback requires index")
    } else {
        Err("unknown review action")
    }
}

/// Update a session's 3-primitive role set or lens in canonical `.git/terminal-only/sessions.json`
/// under `state.lock`, preserving existing session aim and enforcing held-scope role boundaries.
pub fn set_session_role(workspace: &Path, sess: &str, role: &str) -> Result<String, String> {
    let sess = sess.trim();
    let role = role.trim();
    if !valid_id(sess) || role.is_empty() {
        return Err("valid session and role are required".to_string());
    }
    let home = session_home(workspace, sess);
    let workspace = home.as_path();
    let sfile = sessions_store_path(workspace);
    if let Some(parent) = sfile.parent() {
        harness_core::storage::make_dirs(parent).map_err(|e| e.to_string())?;
    }
    let mut reg = SessionRegistry::load(&sfile);
    if !reg.sessions.contains_key(sess) {
        let st_now = build_ui_state(workspace);
        if let Some(found) = st_now.sessions.into_iter().find(|s| s.name == sess) {
            reg.sessions.insert(
                sess.to_string(),
                harness_git::scope::SessionRecord {
                    aim: found.aim,
                    roles: found.roles,
                    lens: found.lens,
                    worker_limit: None,
                    scope: (!found.scope_paths.is_empty()).then_some(
                        harness_git::scope::ScopeClaim {
                            aim: found.scope_aim,
                            paths: found.scope_paths,
                        },
                    ),
                    dirty_files: found.dirty_files,
                },
            );
        }
    }
    let msg = reg.set_role(sess, role)?;
    reg.save(&sfile)?;
    let state_dir = sfile.parent().unwrap_or(workspace);
    let _ = harness_git::shared_state::with_state_lock(
        state_dir,
        harness_git::shared_state::LOCK_WAIT,
        || {
            let mut doc = harness_git::shared_state::read_object(&sfile)?.unwrap_or_default();
            if let Some(entry) = doc.get_mut(sess).and_then(|v| v.as_object_mut()) {
                entry.insert("role".to_string(), serde_json::json!(role));
                let txt =
                    harness_git::shared_state::to_python_json(&serde_json::Value::Object(doc))?;
                write_atomic(&sfile, txt.as_bytes())?;
            }
            Ok(())
        },
    );
    Ok(msg)
}

fn deny_desk_item(workspace: &Path, id: &str) -> Result<(), &'static str> {
    let p = queue_dir(workspace).join(format!("{id}.json"));
    if let Ok(raw) = fs::read_to_string(&p) {
        let item = serde_json::from_str::<DeskItem>(&raw).ok();
        fs::remove_file(&p).map_err(|_| "failed to remove queue item")?;
        // Comment (invariant): record denial in desk_done.jsonl so @WAIT_MSG inbox listeners wake up just like terminal n.
        if let Some(it) = item {
            let _ = append_desk_done(workspace, Some(&it.session), &it.id, &it.command, false, 1);
        }
        return Ok(());
    }
    let desk_dir = shared_state_dir(workspace).join("desk");
    if let Ok(rd) = fs::read_dir(&desk_dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !fname.ends_with(".json") || fname.ends_with(".done.json") {
                continue;
            }
            let stem = fname.trim_end_matches(".json");
            let matches_suffix = stem == id || stem.ends_with(&format!(".{id}"));
            if !matches_suffix {
                continue;
            }
            let done_path = desk_dir.join(format!("{stem}.done.json"));
            if done_path.exists() {
                return Err("not found");
            }
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
            let done_json = serde_json::json!({
                "state": "denied",
                "exit": 1,
                "at": now,
                "output": ["Denied from Web UI"]
            });
            let sess = stem.split_once('.').map(|(s, _)| s);
            write_atomic(&done_path, done_json.to_string().as_bytes())
                .map_err(|_| "failed to record desk denial")?;
            let _ = append_desk_done(workspace, sess, id, "desk script", false, 1);
            return Ok(());
        }
    }
    Err("not found")
}

/// Execute a non-review `DeskItem` (`--run <cmd>` or `@SCRIPT` payload) from CLI `--desk-watch` or `--menu`.
pub fn run_desk_script_or_cmd(workspace: &Path, item: &DeskItem) -> Result<i32, String> {
    let argv = crate::queue::queued_argv(workspace, &item.session, &item.id);
    if !argv.is_empty() {
        // The command keeps this terminal: its own questions are the user's to answer
        let st = desk_engine(workspace, &item.session, &item.id)?.arg("--workspace").arg(workspace).args(&argv).status().map_err(|e| format!("could not start the harness: {e}"))?;
        return Ok(st.code().unwrap_or(1));
    }
    if let Some(cmd) = item.command.strip_prefix("--run ") {
        let cap = run_shell_capture_with_timeout(cmd, workspace, DESK_RUN_LIMIT)?;
        Ok(match cap.outcome {
            RunOutcome::Exited(c) => c,
            RunOutcome::TimedOutKilled => 124,
        })
    } else if item.is_script || item.command.trim_start().starts_with("@SCRIPT") {
        let (code, out) = run_desk_script(workspace, &item.session, &item.id, &item.command)?;
        print!("{out}");
        Ok(code)
    } else {
        Ok(0)
    }
}

fn locate_rust_harness_bin(workspace: &Path) -> Option<PathBuf> {
    if let Some(custom) = std::env::var_os("LLM_HARNESS_BIN") {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let is_lh = exe
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("llm_harness"))
            .unwrap_or(false);
        if is_lh && exe.is_file() {
            return Some(exe);
        }
    }
    let bin_name = if cfg!(windows) {
        "llm_harness.exe"
    } else {
        "llm_harness"
    };
    if let Some(home) = home_harness_dir() {
        let installed = home.join("bin").join(bin_name);
        if installed.is_file() {
            return Some(installed);
        }
    }
    for rel in [
        format!("rust/target/release/{bin_name}"),
        format!("rust/target/debug/{bin_name}"),
    ] {
        let cand = workspace.join(rel);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Run one of the engine's own user commands for this project. -> what it printed; a refusal or a usage line is an error.
// Comment (constraint): the engine keeps its project in globals and in the current folder, which this server's threads share, so each command gets a process of its own
fn run_engine_command(workspace: &Path, words: &[&str]) -> Result<String, String> {
    let bin = locate_rust_harness_bin(workspace).ok_or("the llm_harness program was not found")?;
    let out = Command::new(&bin)
        .args(["--engine", "--workspace"])
        .arg(workspace)
        .args(words)
        .current_dir(workspace)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("could not start {}: {e}", bin.display()))?;
    let text = strip_ansi(&String::from_utf8_lossy(&out.stdout));
    if let Some(l) = text.lines().find(|l| l.contains("[REFUSED]") || l.starts_with("usage:")) {
        return Err(l.trim().to_string());
    }
    if !out.status.success() {
        return Err(format!("{} failed: {}", words[0], String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(text)
}

#[derive(serde::Deserialize)]
struct ContextRequest {
    session: String,
    /// 1 is the newest context, 2 the one before it.
    #[serde(default)]
    window: usize,
    /// One piece's id, to get its text.
    #[serde(default)]
    piece: String,
}

/// What a chat's context is expected to hold (the engine's --context-view), or one piece's text.
fn chat_context(workspace: &Path, req: &ContextRequest) -> Result<serde_json::Value, String> {
    let (session, piece) = (req.session.trim(), req.piece.trim());
    if session.is_empty() || session.starts_with('-') || piece.starts_with('-') {
        return Err("name a session".into());
    }
    let word = if piece.is_empty() { req.window.max(1).to_string() } else { piece.to_string() };
    let text = run_engine_command(workspace, &["--context-view", session, &word, "--json"])?;
    let v: serde_json::Value = serde_json::from_str(text.trim()).map_err(|e| format!("the context could not be read: {e}"))?;
    match v.get("error").and_then(|e| e.as_str()) {
        Some(e) => Err(e.to_string()),
        None => Ok(v),
    }
}

/// The switches the page offers: name, the engine's option, and its values.
const ENGINE_SWITCHES: &[(&str, &str, &[&str])] = &[
    ("compact", "--compact", &["on", "off"]),
    ("auto", "--auto", &["on", "off"]),
    ("pace", "--pace", &["autonomous", "milestone", "step", "default"]),
    ("step", "--step", &["on", "off"]),
    ("experimental_context", "--experimental-context", &["on", "off"]),
    ("session_surgery", "--session-surgery", &["off", "shadow", "on"]),
];

/// The value in a switch's own report, such as "STEP MODE IS OFF for".
fn switch_value(report: &str, values: &[&str]) -> Option<String> {
    let word = report.split_once(" IS ")?.1.split_whitespace().next()?.to_lowercase();
    values.contains(&word.as_str()).then_some(word)
}

fn engine_switches(workspace: &Path) -> Result<serde_json::Value, String> {
    let read = |s: &(&str, &str, &[&str])| -> Result<(String, serde_json::Value), String> {
        let text = run_engine_command(workspace, &[s.1])?;
        let v = switch_value(&text, s.2).ok_or_else(|| format!("{} gave no state", s.1))?;
        Ok((s.0.to_string(), v.into()))
    };
    let all: Result<serde_json::Map<_, _>, String> = thread::scope(|t| {
        let jobs: Vec<_> = ENGINE_SWITCHES.iter().map(|s| t.spawn(move || read(s))).collect();
        jobs.into_iter().map(|j| j.join().unwrap_or_else(|_| Err("a switch could not be read".into()))).collect()
    });
    Ok(all?.into())
}

fn set_engine_switch(workspace: &Path, req: &SwitchRequest) -> Result<serde_json::Value, String> {
    let s = ENGINE_SWITCHES.iter().find(|s| s.0 == req.name).ok_or("unknown switch")?;
    if !s.2.contains(&req.value.as_str()) {
        return Err(format!("{} takes: {}", s.0, s.2.join(", ")));
    }
    run_engine_command(workspace, &[s.1, &req.value])?;
    engine_switches(workspace)
}

/// The engine's allowlist report as data: the user's own entries and the built-in ones.
fn parse_allowlist(report: &str) -> serde_json::Value {
    let (own, built_in) = report.split_once("BUILT-IN DEFAULTS").unwrap_or((report, ""));
    let rows = |t: &str| -> Vec<String> { t.lines().skip(1).filter_map(|l| l.strip_prefix("  ")).filter(|l| !l.starts_with('(')).map(|l| l.trim_end().to_string()).collect() };
    let built_in = rows(built_in);
    serde_json::json!({"own": rows(own.trim_start()), "defaults_on": !built_in.is_empty(), "defaults": built_in})
}

fn change_allowlist(workspace: &Path, req: &AllowlistRequest) -> Result<serde_json::Value, String> {
    let (program, args) = (req.program.trim(), req.args.trim());
    let words: Vec<&str> = match req.action.as_str() {
        "clear" => vec!["--agent-allow", "clear"],
        "add" => {
            // Comment (constraint): the engine reads the first word as list, clear or defaults before it reads it as a program
            let reserved = matches!(program.to_lowercase().as_str(), "" | "list" | "clear" | "defaults");
            if reserved || program.starts_with('-') || program.contains(char::is_whitespace) {
                return Err("give one program by name, such as pytest".into());
            }
            if args == "--workspace" {
                return Err("--workspace cannot be the whole argument pattern".into());
            }
            if args.is_empty() { vec!["--agent-allow", program] } else { vec!["--agent-allow", program, args] }
        }
        _ => return Err("unknown action".into()),
    };
    run_engine_command(workspace, &words).map(|t| parse_allowlist(&t))
}

fn tree_check(workspace: &Path) -> Result<serde_json::Value, String> {
    let r = harness_tree::check::check_tree(workspace, "/docs/trees/tree_master.txt")?;
    Ok(serde_json::json!({"missing": r.missing_on_disk, "undocumented": r.undocumented, "badly_formatted": r.non_canonical_lines}))
}

fn knowledge_search(workspace: &Path, query: &str) -> Result<serde_json::Value, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("type a technology or a symptom".into());
    }
    let hits = harness_rules::kb::search_kb(&knowledge_dir(workspace), q)?;
    let field = |h: &harness_rules::kb::KbEntry, k: &str| h.fields.get(k).cloned().unwrap_or_default();
    let shown: Vec<_> = hits.iter().take(20).map(|h| serde_json::json!({"id": h.id, "technology": h.technology, "symptom": field(h, "symptom"), "fix": field(h, "fix")})).collect();
    Ok(serde_json::json!({"found": hits.len(), "hits": shown}))
}

/// Read a request's JSON body, answering the client itself when it cannot be used.
fn json_request<T: serde::de::DeserializeOwned>(reader: &mut BufReader<TcpStream>, content_len: usize, stream: &mut TcpStream) -> Option<T> {
    match read_json_body(reader, content_len) {
        Ok(b) => match serde_json::from_slice(&b) {
            Ok(req) => return Some(req),
            Err(_) => send_json(stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid json"})),
        },
        Err((st, msg)) => send_http(stream, st, "application/json", msg),
    }
    None
}

#[derive(Debug, Deserialize)]
struct DeskConsoleRequest {
    sessions: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct DeskAnswerRequest {
    session: String,
    id: String,
    key: String,
}

#[derive(Debug, Deserialize)]
struct DeskTellRequest {
    session: String,
    text: String,
}

/// The engine's --desk-web: what the desk tab of a chat shows and what its keys do, as JSON.
// Comment (constraint): a process of its own per call, since the engine keeps one project in its globals and this server answers for many at once
fn desk_web(workspace: &Path, words: &[&str]) -> Result<serde_json::Value, String> {
    if words[1..].iter().any(|w| w.is_empty() || w.starts_with('-')) {
        return Err("a session, an id or a text is missing".into());
    }
    let bin = locate_rust_harness_bin(workspace).ok_or("the llm_harness program was not found")?;
    let out = Command::new(&bin)
        .args(["--engine", "--workspace"])
        .arg(workspace)
        .arg("--desk-web")
        .args(words)
        .current_dir(workspace)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("could not start {}: {e}", bin.display()))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let said = text.lines().rev().find_map(|l| serde_json::from_str::<serde_json::Value>(l).ok().filter(|v| v.is_object()));
    let Some(v) = said else {
        return Err(format!("the desk did not answer: {}", strip_ansi(&String::from_utf8_lossy(&out.stderr)).trim()));
    };
    match v.get("error").and_then(|e| e.as_str()) {
        Some(e) => Err(e.to_string()),
        None => Ok(v),
    }
}

/// Why the engine says open proposal `id` can no longer be approved, or None while it can.
fn team_outdated(workspace: &Path, id: &str) -> Result<Option<String>, String> {
    let v = desk_web(workspace, &["team"])?;
    Ok(v["proposals"].as_array().and_then(|a| a.iter().find(|p| p["id"] == id)).and_then(|p| p["outdated"].as_str()).map(String::from))
}

/// Answer a request from the page: a run starts and is followed in its chat's console, so this returns at once.
fn answer_desk(workspace: &Path, req: &DeskAnswerRequest) -> Result<serde_json::Value, String> {
    if !valid_id(&req.id) {
        return Err("invalid id".into());
    }
    // Comment: requests queued by the page or by its own trust command are plain files the engine's desk does not know
    if queue_dir(workspace).join(format!("{}.json", req.id)).is_file() {
        return match req.key.as_str() {
            "y" => approve_desk_item(workspace, &req.id, None, None).map(|(exit, output)| serde_json::json!({"state": "ran", "exit": exit, "output": output})).map_err(|(_, e)| e),
            "n" => deny_desk_item(workspace, &req.id).map(|_| serde_json::json!({"state": "cancelled"})).map_err(|e| e.to_string()),
            _ => Err("this request takes y or n".into()),
        };
    }
    if req.key == "stop" {
        return desk_web(workspace, &["stop", &req.session, &req.id]);
    }
    desk_web(workspace, &["answer", &req.session, &req.id, &req.key])
}

fn send_result(stream: &mut TcpStream, res: Result<serde_json::Value, String>) {
    match res {
        Ok(v) => send_json(stream, "200 OK", serde_json::json!({"ok": true, "result": v})),
        Err(e) => send_json(stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e})),
    }
}

/// How long an approved command may take: an install that builds the programs needs minutes.
const DESK_RUN_LIMIT: Duration = Duration::from_secs(1200);

/// The engine, started as the user for a chat's request they answered with yes.
fn desk_engine(workspace: &Path, session: &str, id: &str) -> Result<Command, String> {
    let bin = locate_rust_harness_bin(workspace).ok_or("the llm_harness program was not found (build it with rust/build.cmd or set LLM_HARNESS_BIN)")?;
    let engine = bin.with_file_name(if cfg!(windows) { "llm_harness_engine.exe" } else { "llm_harness_engine" });
    let mut c = if engine.is_file() {
        Command::new(engine)
    } else {
        let mut c = Command::new(bin);
        c.arg("--engine");
        c
    };
    for k in harness_core::engine::r2::desk::DESK_AGENT_ENV {
        c.env_remove(k);
    }
    c.current_dir(workspace).env("LLM_HARNESS_NO_COPY", "1").env("LLM_HARNESS_DESK_SESSION", session).env("LLM_HARNESS_DESK_APPROVED", "1").env("LLM_HARNESS_RUN_LABEL", format!("the chat's script {id}, approved with y in the menu or on the web page"));
    Ok(c)
}

fn run_desk_script(workspace: &Path, session: &str, id: &str, script: &str) -> Result<(i32, String), String> {
    // Comment (constraint): with --workspace on its command line the engine prints its handshake and never reads the script, which names its own workspace
    let mut child = desk_engine(workspace, session, id)?
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not start the harness: {e}"))?;
    if let Some(mut sin) = child.stdin.take() {
        let _ = sin.write_all(script.as_bytes());
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("failed waiting on native desk script: {e}"))?;
    let mut combined = String::from_utf8_lossy(&out.stdout).into_owned();
    let err_txt = String::from_utf8_lossy(&out.stderr);
    if !err_txt.trim().is_empty() {
        if !combined.ends_with('\n') && !combined.is_empty() {
            combined.push('\n');
        }
        combined.push_str(&err_txt);
    }
    let code = out.status.code().unwrap_or(1);
    Ok((code, strip_ansi(&combined)))
}

// Comment (invariant): approve executes only the queued DeskItem loaded from disk by validated id, never raw command text supplied in the HTTP body.
fn approve_desk_item(
    workspace: &Path,
    id: &str,
    review_action: Option<&str>,
    index: Option<usize>,
) -> Result<(i32, String), (&'static str, String)> {
    let p = queue_dir(workspace).join(format!("{id}.json"));
    if let Ok(raw) = fs::read_to_string(&p) {
        let item = serde_json::from_str::<DeskItem>(&raw)
            .map_err(|e| ("500 Internal Server Error", format!("invalid queue item: {e}")))?;

        let (code, output) = if item.command.starts_with("--trust review") {
            // Comment (invariant): a review has no default answer: the page's Approve button sends none, and reading that as keep merged trusted work unseen (2026-12-22)
            let Some(choice) = review_action else {
                return Err((
                    "400 Bad Request",
                    "Nothing changed: choose Keep, Keep & continue, Discard or Rollback on the trust checkpoint panel".to_string(),
                ));
            };
            let action = parse_review_action(choice, index)
                .map_err(|e| ("400 Bad Request", e.to_string()))?;
            // apply_review_action records the answer and clears the queued review itself (cancel and rollback leave it waiting)
            let msg = apply_review_action(workspace, action)
                .map_err(|e| ("400 Bad Request", e))?;
            return Ok((0, msg));
        } else if let Some(cmd) = item.command.strip_prefix("--run ") {
            let cap = run_shell_capture_with_timeout(cmd, workspace, DESK_RUN_LIMIT)
                .map_err(|e| ("500 Internal Server Error", e))?;
            let exit_code = match cap.outcome {
                RunOutcome::Exited(c) => c,
                RunOutcome::TimedOutKilled => 124,
            };
            (exit_code, cap.output)
        } else if item.is_script || item.command.trim_start().starts_with("@SCRIPT") {
            run_desk_script(workspace, &item.session, &item.id, &item.command)
                .map_err(|e| ("500 Internal Server Error", e))?
        } else {
            (0, String::new())
        };

        let _ = fs::remove_file(&p);
        // Comment (decision): leader PM-482: an install approved from the page's queue ran and was logged, but left no <session>.<id>.done.json, the one desk event a chat's '@WAIT_MSG inbox' watches, so the waiting chat never woke; the result goes there too, with its last lines
        let lines: Vec<&str> = output.lines().collect();
        let at = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        let done = shared_state_dir(workspace).join("desk").join(format!("{}.{}.done.json", harness_core::engine::r2::desk::desk_name(&item.session), item.id));
        let _ = write_atomic(&done, serde_json::json!({"state": "ran", "exit": code, "at": at, "output": lines[lines.len().saturating_sub(40)..]}).to_string().as_bytes());
        let _ = append_desk_done(workspace, Some(&item.session), &item.id, &item.command, true, code);
        return Ok((code, output));
    }

    let desk_dir = shared_state_dir(workspace).join("desk");
    if let Ok(rd) = fs::read_dir(&desk_dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !fname.ends_with(".json") || fname.ends_with(".done.json") {
                continue;
            }
            let stem = fname.trim_end_matches(".json");
            if !(stem == id || stem.ends_with(&format!(".{id}"))) {
                continue;
            }
            let done_path = desk_dir.join(format!("{stem}.done.json"));
            if done_path.exists() {
                return Err(("404 Not Found", "not found".to_string()));
            }
            let raw = fs::read_to_string(&path)
                .map_err(|e| ("500 Internal Server Error", e.to_string()))?;
            let val: serde_json::Value = serde_json::from_str(&raw)
                .map_err(|e| ("500 Internal Server Error", e.to_string()))?;
            let sess = val
                .get("session")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string())
                .or_else(|| stem.split_once('.').map(|(s, _)| s.to_string()))
                .unwrap_or_else(|| "session".to_string());
            let argv = crate::queue::live_argv(&val);
            if !argv.is_empty() {
                let what = if argv.starts_with(&["--trust".to_string(), "review".to_string()]) { "choose Keep, Keep & continue, Discard or Rollback on the trust checkpoint panel" } else { "this command asks its questions at a terminal: answer it in the chat's desk tab or in the run.cmd menu (Answer requests)" };
                return Err(("400 Bad Request", format!("Nothing ran: {what}")));
            }
            let (code, output, label) = if let Some(sc) = val.get("script").and_then(|x| x.as_str()) {
                let lbl = summarize_script_label(sc);
                let (c, out) = run_desk_script(workspace, &sess, id, sc)
                    .map_err(|e| ("500 Internal Server Error", e))?;
                (c, out, lbl)
            } else if let Some(cmd) = val
                .get("command")
                .and_then(|x| x.as_str())
                .and_then(|c| c.strip_prefix("--run "))
            {
                let cap = run_shell_capture_with_timeout(cmd, workspace, DESK_RUN_LIMIT)
                    .map_err(|e| ("500 Internal Server Error", e))?;
                let c = match cap.outcome {
                    RunOutcome::Exited(ec) => ec,
                    RunOutcome::TimedOutKilled => 124,
                };
                (c, strip_ansi(&cap.output), format!("--run {cmd}"))
            } else {
                (0, String::new(), id.to_string())
            };
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
            let lines: Vec<&str> = output.lines().collect();
            let done_json = serde_json::json!({
                "state": "ran",
                "exit": code,
                "at": now,
                "output": lines,
            });
            let _ = write_atomic(&done_path, done_json.to_string().as_bytes());
            let _ = append_desk_done(workspace, Some(&sess), id, &label, true, code);
            return Ok((code, output));
        }
    }

    Err(("404 Not Found", "not found".to_string()))
}

fn send_http_with_cookie(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    set_cookie: Option<&str>,
) {
    // Comment (constraint): send Referrer-Policy: no-referrer so the initial ?token= URL never leaks to external font requests; nosniff and DENY harden local responses.
    let cookie_line = match set_cookie {
        Some(c) => format!("Set-Cookie: {c}\r\n"),
        None => String::new(),
    };
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\n{cookie_line}Connection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn send_http(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    send_http_with_cookie(stream, status, content_type, body, None);
}

/// Handle a single HTTP request on `stream` in strict loopback mode (used by unit tests).
pub fn handle_connection(stream: TcpStream, workspace: &Path, token: &str) {
    handle_connection_with_mode(stream, workspace, token, false);
}

/// Handle a single HTTP request on `stream`, enforcing loopback Host/Origin checks unless `allow_lan`.
pub fn handle_connection_with_mode(
    mut stream: TcpStream,
    workspace: &Path,
    token: &str,
    allow_lan: bool,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut req_line = String::new();
    if reader.read_line(&mut req_line).is_err() || req_line.is_empty() {
        return;
    }
    let parts: Vec<&str> = req_line.split_whitespace().collect();
    if parts.len() < 2 {
        return;
    }
    let method = parts[0];
    let target = parts[1];
    let (path, query) = target.split_once('?').unwrap_or((target, ""));

    let mut header_token = String::new();
    let mut header_workspace = String::new();
    let mut cookie_header = String::new();
    let mut host_header = String::new();
    let mut origin_header = String::new();
    let mut content_len: usize = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() || line == "\r\n" || line == "\n" || line.is_empty()
        {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("x-harness-token") {
                header_token = val.to_string();
            } else if key.eq_ignore_ascii_case("x-harness-workspace") {
                header_workspace = val.to_string();
            } else if key.eq_ignore_ascii_case("cookie") {
                cookie_header = val.to_string();
            } else if key.eq_ignore_ascii_case("host") {
                host_header = val.to_string();
            } else if key.eq_ignore_ascii_case("origin") {
                origin_header = val.to_string();
            } else if key.eq_ignore_ascii_case("content-length") {
                content_len = val.parse::<usize>().unwrap_or(usize::MAX);
            }
        }
    }

    // Comment (constraint): block DNS rebinding from public web pages targeting 127.0.0.1 by rejecting non-loopback Host or Origin headers unless --lan is enabled.
    if !allow_lan {
        if !is_loopback_host(&host_header)
            || (!origin_header.is_empty() && !is_loopback_host(&origin_header))
        {
            send_json(
                &mut stream,
                "403 Forbidden",
                serde_json::json!({"ok": false, "error": "forbidden host or origin"}),
            );
            return;
        }
    }

    let query_token = query_param(query, "token").unwrap_or("");
    let authed = constant_time_eq(&header_token, token) || constant_time_eq(query_token, token);

    if method == "GET" && path.starts_with("/assets/") {
        let name = path.trim_start_matches("/assets/");
        if name.is_empty() || name.contains("..") || name.contains('/') || name.contains('\\') {
            send_http(&mut stream, "400 Bad Request", "text/plain; charset=utf-8", b"invalid asset");
            return;
        }
        let ctype = if name.ends_with(".png") {
            "image/png"
        } else if name.ends_with(".svg") {
            "image/svg+xml"
        } else if name.ends_with(".jpg") || name.ends_with(".jpeg") {
            "image/jpeg"
        } else if name.ends_with(".webp") {
            "image/webp"
        } else if name.ends_with(".ico") {
            "image/x-icon"
        } else {
            "application/octet-stream"
        };
        let disk_path = workspace.join("docs").join("assets").join(name);
        if let Ok(bytes) = fs::read(&disk_path) {
            send_http(&mut stream, "200 OK", ctype, &bytes);
            return;
        }
        if name == "logo.png" {
            send_http(&mut stream, "200 OK", "image/png", EMBEDDED_LOGO);
            return;
        }
        send_http(&mut stream, "404 Not Found", "text/plain; charset=utf-8", b"asset not found");
        return;
    }

    match (method, path) {
        ("GET", "/") | ("GET", "/index.html") => {
            let cookie_token = cookie_param(&cookie_header, "harness_token").unwrap_or("");
            let query_ok = constant_time_eq(query_token, token);
            // Comment (decision): allow the HttpOnly SameSite=Strict cookie on HTML reloads after ui.html strips ?token=, while keeping /api/* strictly gated on X-Harness-Token (or ?token=).
            let page_authed = authed || constant_time_eq(cookie_token, token);
            if !page_authed {
                send_http(
                    &mut stream,
                    "401 Unauthorized",
                    "text/plain; charset=utf-8",
                    b"Missing or invalid token (?token=...)",
                );
                return;
            }
            let html = load_spa_html(workspace, token);
            let set_cookie = query_ok.then(|| {
                format!("harness_token={token}; HttpOnly; SameSite=Strict; Path=/")
            });
            send_http_with_cookie(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                html.as_bytes(),
                set_cookie.as_deref(),
            );
        }
        _ => {
            if !authed {
                send_http(&mut stream, "401 Unauthorized", "application/json", b"{\"error\":\"unauthorized\"}");
                return;
            }
            let primary_ws = workspace;
            let resolved_ws = match resolve_target_workspace(primary_ws, &header_workspace) {
                Ok(p) => p,
                Err(e) => {
                    send_json(&mut stream, "403 Forbidden", serde_json::json!({"ok": false, "error": e}));
                    return;
                }
            };
            let workspace = resolved_ws.as_path();

            match (method, path) {
                ("GET", "/api/page") => {
                    send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "id": page_id(&spa_source(primary_ws, live_ui()))}));
                }
                ("GET", "/api/state") => {
                    remember_team_shown(query);
                    let st = build_ui_state(workspace);
                    let body = serde_json::to_vec(&st).unwrap_or_else(|_| b"{}".to_vec());
                    send_http(&mut stream, "200 OK", "application/json", &body);
                }
                ("GET", "/api/projects") => {
                    remember_team_shown(query);
                    let projects = discover_projects(primary_ws);
                    let body = serde_json::to_vec(&projects).unwrap_or_else(|_| b"[]".to_vec());
                    send_http(&mut stream, "200 OK", "application/json", &body);
                }
                ("POST", "/api/desk/deny") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let id = if !body.is_empty() {
                        serde_json::from_slice::<IdRequest>(&body).ok().map(|r| r.id)
                    } else {
                        query_param(query, "id").map(|s| s.to_string())
                    }
                    .unwrap_or_default();
                    if !valid_id(&id) {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid id"}));
                        return;
                    }
                    match deny_desk_item(workspace, &id) {
                        Ok(()) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "id": id})),
                        Err("not found") => send_json(&mut stream, "404 Not Found", serde_json::json!({"ok": false, "error": "not found"})),
                        Err(e) => send_json(&mut stream, "500 Internal Server Error", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/desk/approve") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let (id, review_action, index) = if !body.is_empty() {
                        match serde_json::from_slice::<ApproveDeskRequest>(&body) {
                            Ok(req) => (req.id, req.review_action, req.index),
                            Err(_) => {
                                send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid json"}));
                                return;
                            }
                        }
                    } else {
                        (
                            query_param(query, "id").unwrap_or("").to_string(),
                            query_param(query, "review_action").map(|s| s.to_string()),
                            query_param(query, "index").and_then(|s| s.parse::<usize>().ok()),
                        )
                    };
                    if !valid_id(&id) {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid id"}));
                        return;
                    }
                    match approve_desk_item(workspace, &id, review_action.as_deref(), index) {
                        Ok((exit, output)) => send_json(
                            &mut stream,
                            "200 OK",
                            serde_json::json!({"ok": true, "id": id, "exit": exit, "output": output}),
                        ),
                        Err((st, e)) => send_json(&mut stream, st, serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/messages/send") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let Ok(req) = serde_json::from_slice::<SendMessageRequest>(&body) else {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid json"}));
                        return;
                    };
                    let from = if req.from.trim().is_empty() { "you" } else { req.from.trim() };
                    let to = req.to.trim();
                    let msg_body = req.body.trim();
                    if to.is_empty() || msg_body.is_empty() {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "to and body are required"}));
                        return;
                    }
                    match send_merged_message(workspace, from, to, msg_body) {
                        Ok(msg) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "message": msg})),
                        Err(e) => send_json(&mut stream, "500 Internal Server Error", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/messages/ack") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let id = if !body.is_empty() {
                        serde_json::from_slice::<IdRequest>(&body).ok().map(|r| r.id)
                    } else {
                        query_param(query, "id").map(|s| s.to_string())
                    }
                    .unwrap_or_default();
                    if !valid_id(&id) {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid id"}));
                        return;
                    }
                    match ack_or_delete_message(workspace, &id, false) {
                        Ok(()) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "id": id})),
                        Err((st, e)) => send_json(&mut stream, st, serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/messages/delete") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let id = if !body.is_empty() {
                        serde_json::from_slice::<IdRequest>(&body).ok().map(|r| r.id)
                    } else {
                        query_param(query, "id").map(|s| s.to_string())
                    }
                    .unwrap_or_default();
                    if !valid_id(&id) {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid id"}));
                        return;
                    }
                    match ack_or_delete_message(workspace, &id, true) {
                        Ok(()) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "id": id})),
                        Err((st, e)) => send_json(&mut stream, st, serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/trust/start") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let Ok(req) = serde_json::from_slice::<TrustStartRequest>(&body) else {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid json"}));
                        return;
                    };
                    let sess = req.session.trim();
                    if !valid_id(sess) {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid session id"}));
                        return;
                    }
                    match start_trust(workspace, sess, req.sandbox.filter(|s| !s.trim().is_empty())) {
                        Ok(rec) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "record": rec})),
                        Err(e) => send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/trust/stop") => {
                    match stop_trust(workspace) {
                        Ok(msg) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "message": msg})),
                        Err(e) => send_json(&mut stream, "500 Internal Server Error", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/trust/review") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let Ok(req) = serde_json::from_slice::<TrustReviewRequest>(&body) else {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid json"}));
                        return;
                    };
                    let action = match parse_review_action(&req.action, req.index) {
                        Ok(a) => a,
                        Err(e) => {
                            send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e}));
                            return;
                        }
                    };
                    match apply_review_action(workspace, action) {
                        Ok(msg) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "message": msg})),
                        Err(e) => send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/contracts/add") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let Ok(req) = serde_json::from_slice::<AddContractRequest>(&body) else {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid json"}));
                        return;
                    };
                    match add_standing_contract(workspace, &req.advisor, &req.paths, &req.body) {
                        Ok(c) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "contract": c})),
                        Err(e) => send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/contracts/close") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let id = if !body.is_empty() {
                        serde_json::from_slice::<IdRequest>(&body).ok().map(|r| r.id)
                    } else {
                        query_param(query, "id").map(|s| s.to_string())
                    }
                    .unwrap_or_default();
                    match close_contract_any(workspace, &id) {
                        Ok(true) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "id": id})),
                        Ok(false) => send_json(&mut stream, "404 Not Found", serde_json::json!({"ok": false, "error": "not found"})),
                        Err(e) => send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/notes/add") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let Ok(req) = serde_json::from_slice::<AddNoteRequest>(&body) else {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid json"}));
                        return;
                    };
                    let note_body = req.body.trim();
                    if note_body.is_empty() {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "body is required"}));
                        return;
                    }
                    let owner = if req.owner.trim().is_empty() { "user" } else { req.owner.trim() };
                    match add_note_preserving_format(workspace, owner, note_body) {
                        Ok(n) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "note": {"id": n.id, "owner": n.owner, "body": n.body, "brief": n.brief, "detail": n.detail}})),
                        Err(e) => send_json(&mut stream, "500 Internal Server Error", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/notes/edit") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let Ok(req) = serde_json::from_slice::<EditNoteRequest>(&body) else {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid json"}));
                        return;
                    };
                    if !valid_id(&req.id) {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid id"}));
                        return;
                    }
                    match edit_note_preserving_format(workspace, &req.id, &req.body) {
                        Ok(Some(n)) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "note": n})),
                        Ok(None) => send_json(&mut stream, "404 Not Found", serde_json::json!({"ok": false, "error": "not found"})),
                        Err(e) => send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/notes/remove") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let id = if !body.is_empty() {
                        serde_json::from_slice::<IdRequest>(&body).ok().map(|r| r.id)
                    } else {
                        query_param(query, "id").map(|s| s.to_string())
                    }
                    .unwrap_or_default();
                    if !valid_id(&id) {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid id"}));
                        return;
                    }
                    match remove_note_preserving_format(workspace, &id) {
                        Ok(true) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "id": id})),
                        Ok(false) => send_json(&mut stream, "404 Not Found", serde_json::json!({"ok": false, "error": "not found"})),
                        Err(e) => send_json(&mut stream, "500 Internal Server Error", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/settings") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let Ok(req) = serde_json::from_slice::<UpdateSettingsRequest>(&body) else {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid json"}));
                        return;
                    };
                    match update_ui_settings(workspace, req) {
                        Ok(s) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "settings": s})),
                        Err(e) => send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("GET", "/api/unfinished") => {
                    let res = run_engine_command(workspace, &["--unfinished"]).map(|t| t.trim_end().into());
                    send_result(&mut stream, res);
                }
                ("POST", "/api/context") => {
                    if let Some(req) = json_request::<ContextRequest>(&mut reader, content_len, &mut stream) {
                        send_result(&mut stream, chat_context(workspace, &req));
                    }
                }
                ("GET", "/api/tree-check") => send_result(&mut stream, tree_check(workspace)),
                ("POST", "/api/kb/search") => {
                    if let Some(req) = json_request::<KbSearchRequest>(&mut reader, content_len, &mut stream) {
                        send_result(&mut stream, knowledge_search(workspace, &req.query));
                    }
                }
                ("GET", "/api/allowlist") => {
                    let res = run_engine_command(workspace, &["--agent-allow", "list"]).map(|t| parse_allowlist(&t));
                    send_result(&mut stream, res);
                }
                ("POST", "/api/allowlist") => {
                    if let Some(req) = json_request::<AllowlistRequest>(&mut reader, content_len, &mut stream) {
                        send_result(&mut stream, change_allowlist(workspace, &req));
                    }
                }
                ("POST", "/api/desk/console") => {
                    if let Some(req) = json_request::<DeskConsoleRequest>(&mut reader, content_len, &mut stream) {
                        let words: Vec<&str> = std::iter::once("state").chain(req.sessions.iter().map(|s| s.as_str())).collect();
                        send_result(&mut stream, desk_web(workspace, &words));
                    }
                }
                ("POST", "/api/desk/answer") => {
                    if let Some(req) = json_request::<DeskAnswerRequest>(&mut reader, content_len, &mut stream) {
                        send_result(&mut stream, answer_desk(workspace, &req));
                    }
                }
                ("POST", "/api/desk/tell") => {
                    if let Some(req) = json_request::<DeskTellRequest>(&mut reader, content_len, &mut stream) {
                        // Comment: a space first, so a line that starts with a dash is text and never an option
                        send_result(&mut stream, desk_web(workspace, &["tell", &req.session, &format!(" {}", req.text)]));
                    }
                }
                ("GET", "/api/switches") => send_result(&mut stream, engine_switches(workspace)),
                ("POST", "/api/groups") => {
                    if let Some(req) = json_request::<GroupRequest>(&mut reader, content_len, &mut stream) {
                        send_result(&mut stream, change_group(workspace, &req));
                    }
                }
                ("POST", "/api/switches") => {
                    if let Some(req) = json_request::<SwitchRequest>(&mut reader, content_len, &mut stream) {
                        send_result(&mut stream, set_engine_switch(workspace, &req));
                    }
                }
                ("POST", "/api/hooks/switch-rust") => {
                    match switch_host_hooks(workspace) {
                        Ok(installed) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "installed": installed})),
                        Err(e) => send_json(&mut stream, "500 Internal Server Error", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/sessions/create") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let Ok(req) = serde_json::from_slice::<CreateSessionRequest>(&body) else {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid json"}));
                        return;
                    };
                    match create_unclaimed_session(workspace, req) {
                        Ok(name) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "session": name})),
                        Err(e) => send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/sessions/end") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let sess = if !body.is_empty() {
                        serde_json::from_slice::<SessionRequest>(&body).ok().map(|r| r.session)
                    } else {
                        query_param(query, "session").map(|s| s.to_string())
                    }
                    .unwrap_or_default();
                    match end_session_clean(workspace, &sess) {
                        Ok(()) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "session": sess})),
                        Err((st, e)) => send_json(&mut stream, st, serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/sessions/scope") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let Ok(req) = serde_json::from_slice::<SetScopeRequest>(&body) else {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid json"}));
                        return;
                    };
                    match set_session_scope(workspace, &req.session, &req.aim, &req.paths) {
                        Ok(paths) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "paths": paths})),
                        Err(e) => send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/sessions/rename") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let req: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
                    match answer_session_rename(workspace, req["session"].as_str().unwrap_or(""), req["answer"].as_str().unwrap_or("")) {
                        Ok(m) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "message": m})),
                        Err(e) => send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/sessions/job") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let Ok(req) = serde_json::from_slice::<SetRoleRequest>(&body) else {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid json"}));
                        return;
                    };
                    match change_session_job(workspace, &req.session, &req.op, &req.role, &req.from) {
                        Ok(m) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "message": m})),
                        Err(e) => send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/sessions/role") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let Ok(req) = serde_json::from_slice::<SetRoleRequest>(&body) else {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid json"}));
                        return;
                    };
                    let sess = req.session.trim();
                    let role = req.role.trim();
                    match set_session_role(workspace, sess, role) {
                        Ok(m) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "message": m})),
                        Err(e) => send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/sessions/release") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let sess = if !body.is_empty() {
                        serde_json::from_slice::<SessionRequest>(&body).ok().map(|r| r.session)
                    } else {
                        query_param(query, "session").map(|s| s.to_string())
                    }
                    .unwrap_or_default();
                    if !valid_id(&sess) {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid session id"}));
                        return;
                    }
                    if let Err(e) = set_session_scope(workspace, &sess, "", &[]) {
                        send_json(&mut stream, "500 Internal Server Error", serde_json::json!({"ok": false, "error": e}));
                        return;
                    }
                    send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "session": sess}));
                }
                ("POST", "/api/layout/save") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let Ok(req) = serde_json::from_slice::<LayoutSaveRequest>(&body) else {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid layout json"}));
                        return;
                    };
                    match save_page_layout(workspace, &req) {
                        Ok(l) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "page_layout": l})),
                        Err(e) => send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/team/save") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let Ok(prop) = serde_json::from_slice::<TeamProposal>(&body) else {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid team proposal json"}));
                        return;
                    };
                    match save_team_proposal(workspace, prop) {
                        Ok(saved) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "team_proposal": saved})),
                        Err(e) => send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/team/approve") => {
                    let body = read_json_body(&mut reader, content_len).unwrap_or_default();
                    let req = serde_json::from_slice::<serde_json::Value>(&body).unwrap_or_default();
                    let launch = req["launch"].as_bool().unwrap_or(false);
                    let id = req["id"].as_str().filter(|i| !i.is_empty()).map(String::from);
                    // Comment (invariant): an outdated proposal takes no approval; a check that cannot run refuses too, since the owner's y must not pass unchecked
                    let refused = match team_outdated(workspace, &id.clone().or_else(|| load_team_proposal(workspace).map(|p| p.id)).unwrap_or_default()) {
                        Ok(None) => None,
                        Ok(Some(why)) => Some(format!("this proposal is outdated: {why}. Its leader proposes it again")),
                        Err(e) => Some(format!("whether this proposal is still current could not be checked: {e}")),
                    };
                    if let Some(e) = refused {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e}));
                        return;
                    }
                    match approve_team_proposal_id(workspace, id.as_deref(), launch) {
                        Ok((saved, actions)) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "team_proposal": saved, "actions": actions})),
                        Err(e) => send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/team/reject") => {
                    let body = read_json_body(&mut reader, content_len).unwrap_or_default();
                    let id = serde_json::from_slice::<serde_json::Value>(&body).ok().and_then(|v| v["id"].as_str().filter(|i| !i.is_empty()).map(String::from));
                    match reject_team_proposal_id(workspace, id.as_deref()) {
                        Ok(saved) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "team_proposal": saved})),
                        Err(e) => send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/workspace/pick") => {
                    match pick_workspace_folder() {
                        Ok(Some(path)) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "path": path, "cancelled": false})),
                        Ok(None) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "path": "", "cancelled": true})),
                        Err(e) => send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                ("POST", "/api/workspace/init") => {
                    let body = match read_json_body(&mut reader, content_len) {
                        Ok(b) => b,
                        Err((st, msg)) => {
                            send_http(&mut stream, st, "application/json", msg);
                            return;
                        }
                    };
                    let Ok(val) = serde_json::from_slice::<serde_json::Value>(&body) else {
                        send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": "invalid json"}));
                        return;
                    };
                    let raw_path = val.get("path").and_then(|v| v.as_str()).unwrap_or("");
                    let goal = val.get("goal").and_then(|v| v.as_str());
                    match init_workspace_project(raw_path, goal, true) {
                        Ok(proj) => send_json(&mut stream, "200 OK", serde_json::json!({"ok": true, "project": proj})),
                        Err(e) => send_json(&mut stream, "400 Bad Request", serde_json::json!({"ok": false, "error": e})),
                    }
                }
                _ => {
                    send_http(&mut stream, "404 Not Found", "text/plain; charset=utf-8", b"Not Found");
                }
            }
        }
    }
}

/// Open a native OS folder-picker dialog so the user can choose a workspace path in the Web UI.
pub fn pick_workspace_folder() -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        let script = "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.FolderBrowserDialog; $d.Description = 'Select project folder to initialize'; if ($d.ShowDialog() -eq 'OK') { [Console]::Out.Write($d.SelectedPath) }";
        let out = Command::new("powershell")
            .args(["-NoProfile", "-Sta", "-Command", script])
            .output()
            .map_err(|e| format!("folder picker failed: {e}"))?;
        let chosen = String::from_utf8_lossy(&out.stdout).trim().to_string();
        return Ok(if chosen.is_empty() { None } else { Some(chosen) });
    }
    #[cfg(target_os = "macos")]
    {
        let out = Command::new("osascript")
            .args(["-e", "POSIX path of (choose folder with prompt \"Select project folder to initialize\")"])
            .output()
            .map_err(|e| format!("folder picker failed: {e}"))?;
        if !out.status.success() {
            return Ok(None);
        }
        let chosen = String::from_utf8_lossy(&out.stdout).trim().to_string();
        return Ok(if chosen.is_empty() { None } else { Some(chosen) });
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(out) = Command::new("zenity")
            .args(["--file-selection", "--directory", "--title=Select project folder to initialize"])
            .output()
        {
            if out.status.success() {
                let chosen = String::from_utf8_lossy(&out.stdout).trim().to_string();
                return Ok(if chosen.is_empty() { None } else { Some(chosen) });
            }
            return Ok(None);
        }
        if let Ok(out) = Command::new("kdialog")
            .args(["--getexistingdirectory", "."])
            .output()
        {
            if out.status.success() {
                let chosen = String::from_utf8_lossy(&out.stdout).trim().to_string();
                return Ok(if chosen.is_empty() { None } else { Some(chosen) });
            }
            return Ok(None);
        }
        Err("no native folder picker available (enter path manually)".into())
    }
}

/// Initialize a project workspace for Terminal-Only using safe fingerprinted storage resolution
/// (creates `.terminal-only` for new folders without hijacking any foreign `.llm_harness`).
pub fn init_workspace_project(
    raw_path: &str,
    goal: Option<&str>,
    register_home: bool,
) -> Result<UiState, String> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err("project path is required".into());
    }
    let ws = PathBuf::from(trimmed);
    if !ws.is_dir() {
        return Err(format!("directory does not exist: {}", ws.display()));
    }
    let store_dir = mem_dir(&ws); // Comment (invariant): the folder and goal.md the engine reads; .terminal-only/goal.txt, written here before, reached no chat
    harness_core::storage::make_dirs(&store_dir)
        .map_err(|e| format!("create {} failed: {e}", store_dir.display()))?;
    let git_json = store_dir.join("git.json");
    if !git_json.exists() {
        write_atomic(&git_json, br#"{"version": 1, "work_mode": "solo"}"#)?;
    }
    if let Some(g) = goal.map(str::trim).filter(|s| !s.is_empty()) {
        write_atomic(&store_dir.join("goal.md"), format!("{g}\n").as_bytes())?;
    }
    if register_home {
        if let Some(home) = home_harness_dir() {
            let _ = harness_core::storage::make_dirs(&home);
            let reg_path = home.join("projects.json");
            let mut root = fs::read_to_string(&reg_path)
                .ok()
                .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                .unwrap_or_else(|| serde_json::json!({"projects": {}}));
            if !root.get("projects").and_then(|v| v.as_object()).is_some() {
                root["projects"] = serde_json::json!({});
            }
            let now_s = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
            let key = ws.to_string_lossy().to_string();
            if let Some(map) = root.get_mut("projects").and_then(|v| v.as_object_mut()) {
                map.insert(key, serde_json::json!({"last_used": now_s}));
            }
            if let Ok(text) = serde_json::to_string_pretty(&root) {
                let _ = write_atomic(&reg_path, text.as_bytes());
            }
        }
    }
    Ok(build_ui_state_with_flag(&ws, false))
}

pub fn open_browser(url: &str) {
    #[cfg(windows)]
    {
        let _ = Command::new("cmd").args(["/c", "start", "", url]).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(url).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = Command::new("xdg-open").arg(url).spawn();
    }
}

/// Bind and run the blocking local Web UI HTTP server, the only one of this user: an earlier one stops, and this one stops when a later one starts.
pub fn serve_ui(workspace: &Path, port: u16, lan: bool, auto_open: bool) -> Result<(), String> {
    use crate::one_server::{is_child, run_updated, stamp, take_place, watch, Busy, End};
    let child = is_child();
    let exe = std::env::current_exe().ok();
    // Comment (order): the program's stamp is taken before the wait for the address, or an update during that wait would count as the version that runs
    let first = exe.as_deref().and_then(stamp);
    let place = take_place(workspace, port, lan, child)?;
    let (listener, token) = (place.listener, place.token);
    let addr: SocketAddr = listener
        .local_addr()
        .map_err(|e| format!("local_addr failed: {e}"))?;
    let url = format!("http://127.0.0.1:{}/?token={token}", addr.port());
    println!("Terminal Only Web UI listening on {url}");
    if place.took_over {
        println!("  It took over from the page server that ran before; pages already open go on with this one.");
    }
    if lan {
        println!("  (LAN bind enabled on 0.0.0.0:{}; keep token private)", addr.port());
    }
    println!("  Press Ctrl+C to stop.");
    if auto_open {
        open_browser(&url);
    }
    let ws = harness_core::storage::find_project_root(workspace)
        .unwrap_or_else(|| workspace.to_path_buf());
    let (busy, end) = (Busy::default(), std::sync::Arc::new(std::sync::Mutex::new(None)));
    watch(place.id, addr.port(), exe.clone(), first, busy.clone(), end.clone());
    let mut why = None;
    for stream in listener.incoming() {
        why = end.lock().unwrap_or_else(|e| e.into_inner()).take();
        if why.is_some() {
            break;
        }
        let Ok(stream) = stream else { continue };
        let ws_c = ws.clone();
        let tok_c = token.clone();
        let one = busy.one();
        thread::spawn(move || {
            let _one = one;
            handle_connection_with_mode(stream, &ws_c, &tok_c, lan);
        });
    }
    // Comment (order): the address is freed first, since the next server waits for it; then what was asked of this one, such as an approved command, finishes
    drop(listener);
    busy.wait();
    match (why, exe) {
        (Some(End::Updated), Some(exe)) => {
            println!("  The harness was updated; the page server starts again with the new version.");
            run_updated(&exe, &ws, lan, child)
        }
        (Some(End::Replaced(by)), _) if by.is_empty() => {
            println!("  Stopped, as asked.");
            Ok(())
        }
        (Some(End::Replaced(by)), _) => {
            println!("  Stopped: another page server was started for {by}, and only one runs at a time.");
            Ok(())
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::enqueue_item;

    fn send_raw(port: u16, req: &str) -> String {
        let mut s = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
        s.write_all(req.as_bytes()).unwrap();
        let mut resp = String::new();
        s.read_to_string(&mut resp).unwrap();
        resp
    }

    #[test]
    fn team_member_host_may_name_a_model() {
        let cmd = |h: &str| headless_host_command(h, "p").map(|(b, a)| format!("{b} {}", a.join(" ")));
        assert_eq!(cmd("claude").as_deref(), Some("claude -p p"));
        assert_eq!(cmd("Claude:Opus-X").as_deref(), Some("claude --model Opus-X -p p"));
        assert_eq!(cmd("codex:gpt-x").as_deref(), Some("codex -c model=gpt-x exec p"));
        assert_eq!(cmd("opencode:acme/m1").as_deref(), Some("opencode run --model acme/m1 --standalone p"));
        assert_eq!((cmd("agy:x"), cmd("claude:--evil"), cmd("other")), (None, None, None));
    }

    #[test]
    fn saved_card_spots_come_back_and_new_cards_find_a_free_spot() {
        let card = |id: &str, key: &str, x: i32, y: i32| LayoutCard { id: id.into(), key: key.into(), slot: UiPoint { x, y }, w: 208, h: 164 };
        let mut saved = BTreeMap::new();
        saved.insert("a|".to_string(), UiPoint { x: 600, y: 400 });
        saved.insert("gone|".to_string(), UiPoint { x: 900, y: 900 });
        for vertical in [false, true] {
            let cards = vec![card("a", "a|", 48, 186), card("b", "b|", 600, 400), card("team:0", "team:fresh", 48, 186)];
            let out = restore_layout(&saved, &cards, vertical);
            assert_eq!(out["a"], UiPoint { x: 600, y: 400 });
            assert_eq!(out.len(), 3, "a saved card whose session is gone breaks nothing");
            let r: Vec<UiPoint> = ["a", "b", "team:0"].iter().map(|k| out[*k]).collect();
            for i in 0..3 {
                for j in i + 1..3 {
                    let (p, q) = (r[i], r[j]);
                    assert!(p.x + 208 <= q.x || q.x + 208 <= p.x || p.y + 164 <= q.y || q.y + 164 <= p.y, "{p:?} and {q:?} overlap (vertical: {vertical})");
                }
            }
        }
        assert!(restore_layout(&BTreeMap::new(), &[card("a", "a|", 1, 1)], false).is_empty());
    }

    #[test]
    fn a_layout_save_keeps_the_earlier_custom_layout_and_missing_cards() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-layout-{nanos}"));
        fs::create_dir_all(dir.join(".git/terminal-only")).unwrap();
        fs::write(dir.join(".git/terminal-only/sessions.json"), r#"{"s1":{"aim":"A","last_active":1797650000.0}}"#).unwrap();
        let fresh = TeamMember { name: "fresh".into(), role: "developer".into(), aim: "x".into(), files: vec![], host: "claude-code".into(), mode: "new".into(), reuse_session: None, extra: Default::default() };
        let prop = TeamProposal { id: "t".into(), leader: "s1".into(), note: String::new(), status: "pending".into(), created_at: 0, members: vec![fresh], extra: Default::default() };
        save_team_proposal(&dir, prop).unwrap();
        let spots = |pairs: &[(&str, i32, i32)]| pairs.iter().map(|(k, x, y)| (k.to_string(), UiPoint { x: *x, y: *y })).collect::<BTreeMap<_, _>>();
        let h = |sp: BTreeMap<String, UiPoint>| LayoutSaveRequest { layout: "horizontal".into(), spots: sp, ..Default::default() };
        save_page_layout(&dir, &h(spots(&[("s1|", 700, 500), ("gone|", 1, 1)]))).unwrap();
        let st = build_ui_state(&dir);
        assert_eq!(st.page_restored["horizontal"]["s1"], UiPoint { x: 700, y: 500 });
        assert!(st.page_restored["vertical"].is_empty(), "the other layout is untouched");
        assert!(st.page_layout.horizontal.contains_key("gone|"));
        let l = save_page_layout(&dir, &LayoutSaveRequest { start_new: true, ..h(spots(&[("team:fresh", 900, 600)])) }).unwrap();
        assert_eq!(l.horizontal.len(), 1);
        assert!(l.earlier_horizontal.contains_key("s1|"), "a drag over a preset keeps the earlier layout");
        assert_eq!(build_ui_state(&dir).page_restored["horizontal"]["team:0"], UiPoint { x: 900, y: 600 });
        let l = save_page_layout(&dir, &LayoutSaveRequest { swap_earlier: true, ..h(BTreeMap::new()) }).unwrap();
        assert!(l.horizontal.contains_key("s1|") && l.earlier_horizontal.contains_key("team:fresh"));
        let l = save_page_layout(&dir, &LayoutSaveRequest { remove: vec!["s1|".into()], ..h(BTreeMap::new()) }).unwrap();
        assert!(!l.horizontal.contains_key("s1|") && l.horizontal.contains_key("gone|"));
        assert!(save_page_layout(&dir, &LayoutSaveRequest { layout: "diagonal".into(), ..Default::default() }).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_page_reads_a_project_whose_memory_folder_has_the_new_name() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-new-dir-{nanos}"));
        let new = dir.join(harness_core::storage::NEW_DIR);
        fs::create_dir_all(&new).unwrap();
        fs::write(new.join("notes.md"), "<!-- llm_harness_notes_next_id: 1 -->\n").unwrap();
        fs::write(new.join("goal.md"), "Goal in the new folder\n").unwrap();
        let st = build_ui_state(&dir);
        assert_eq!(st.project_dir, harness_core::storage::NEW_DIR);
        assert_eq!(st.goal, "Goal in the new folder");
        let old_only = dir.join("old");
        // Comment (constraint): with the move on, an old folder counts only when it holds what the harness writes (storage::is_ours)
        fs::create_dir_all(old_only.join(".llm_harness")).unwrap();
        fs::write(old_only.join(".llm_harness/notes.md"), "<!-- llm_harness_notes_next_id: 2 -->\n - [N001] x\n").unwrap();
        assert_eq!(build_ui_state(&old_only).project_dir, ".llm_harness");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_card_reads_every_role_with_the_first_as_headline_and_an_older_record_as_one() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-card-jobs-{nanos}"));
        fs::create_dir_all(dir.join(".git/terminal-only")).unwrap();
        let recs = r#"{
            "two":{"aim":"A","role":"worker","area":"ui","aliases":["page-dev"],"job":"old words","jobs":[{"role":"developer","owes":"the roles page","state":"waiting","due":"look at the filters","at":"x"},{"role":"qa","state":"working"}],"last_active":1797650000.0},
            "old":{"aim":"B","role":"worker","job":"ui-advisor","duty":{"owes":"design","state":"handed","to":"page-dev"},"last_active":1797640000.0},
            "bare":{"aim":"C","role":"worker","last_active":1797630000.0}
        }"#;
        fs::write(dir.join(".git/terminal-only/sessions.json"), recs).unwrap();
        let st = build_ui_state(&dir);
        let get = |n: &str| st.sessions.iter().find(|s| s.name == n).unwrap().clone();
        let (two, old, bare) = (get("two"), get("old"), get("bare"));
        assert_eq!(two.jobs.iter().map(|j| j.role.as_str()).collect::<Vec<_>>(), vec!["developer", "qa"]);
        assert_eq!((two.job.as_str(), two.duty.clone().unwrap().due.as_str()), ("developer", "look at the filters"), "the first entry is the headline, over an older job field");
        assert_eq!((two.area.as_str(), two.aliases.clone()), ("ui", vec!["page-dev".to_string()]));
        assert!(old.jobs.len() == 1 && old.jobs[0].role == "ui-advisor" && old.jobs[0].duty.to == "page-dev", "an older record's job and duty read as a list of one");
        assert!(bare.jobs.is_empty() && bare.area.is_empty() && bare.aliases.is_empty() && bare.duty.is_none(), "a missing field reads as empty");
        assert!(est_card_h(&two) > est_card_h(&old), "the due line and the further roles take room");
        assert!(est_card_h(&bare) > est_card_h(&old) - 16, "a card with no role has its line that says so");
        let wire = serde_json::to_value(&two.jobs[0]).unwrap();
        assert_eq!((wire["role"].as_str(), wire["due"].as_str(), wire["state"].as_str()), (Some("developer"), Some("look at the filters"), Some("waiting")), "a role reaches the page flat");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_page_reads_the_git_holder_from_the_shared_state_and_none_when_it_is_missing() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-git-holder-{nanos}"));
        fs::create_dir_all(dir.join(".git/terminal-only")).unwrap();
        fs::write(dir.join(".git/terminal-only/sessions.json"), r#"{"a":{"aim":"A","role":"worker","last_active":1797650000.0}}"#).unwrap();
        assert_eq!(build_ui_state(&dir).git_holder, None, "no state file: no holder");
        let state = shared_state_dir(&dir).join("state.json");
        fs::write(&state, r#"{"git_holder":{"session":"a","since":1797650000.5,"by":"the first session"}}"#).unwrap();
        assert_eq!(build_ui_state(&dir).git_holder, Some(UiGitHolder { session: "a".into(), since: "1797650000.5".into(), by: "the first session".into() }));
        fs::write(&state, r#"{"git_holder":{"session":" "}}"#).unwrap();
        assert_eq!(build_ui_state(&dir).git_holder, None, "a holder with no session is none");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_member_form_refuses_a_privilege_given_as_a_role() {
        let m = |role: &str| serde_json::from_value::<TeamMember>(serde_json::json!({"name": "w2", "role": role})).unwrap();
        let e = member_role_refused(&[m("developer"), m("worker")]).unwrap();
        assert!(e.contains("w2") && e.contains("developer"), "{e}");
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-old-prop-{nanos}"));
        fs::create_dir_all(dir.join(".git/terminal-only")).unwrap();
        let prop: TeamProposal = serde_json::from_value(serde_json::json!({"id": "", "leader": "lead", "status": "", "members": [{"name": "w1", "mode": "new", "role": "developer", "host": "claude-code", "aim": "a", "files": []}], "created_at": 0})).unwrap();
        assert!(save_team_proposal(&dir, TeamProposal { members: vec![m("worker")], ..prop.clone() }).unwrap_err().ends_with("; nothing was saved"));
        save_team_proposal(&dir, prop).unwrap();
        let path = team_proposal_path(&dir);
        fs::write(&path, fs::read_to_string(&path).unwrap().replace("\"developer\"", "\"worker\"")).unwrap();
        let err = approve_team_proposal(&dir).unwrap_err();
        assert!(err.contains("is not approved") && err.contains("developer for worker"), "a proposal saved before the rule is refused at approve: {err}");
        let _ = fs::remove_dir_all(&dir);
        assert!(member_role_refused(&[m("advisor")]).is_some());
        assert_eq!(member_role_refused(&[m("leader"), m("page developer"), m("qa")]), None, "leader and the owner's own words pass");
        assert_eq!((member_privilege("developer"), member_privilege("page developer"), member_privilege("leader"), member_privilege("qa")), ("worker".into(), "worker".into(), "leader".into(), "qa".into()), "a role's words never reach the privilege resolver as a privilege");
    }

    #[test]
    fn a_role_is_added_taken_away_or_changed_only_through_the_engines_own_command() {
        assert_eq!(session_job_op_words(" adv ", "add", "qa").unwrap(), vec!["--session-role", "adv", "+qa"]);
        assert_eq!(session_job_op_words("adv", "remove", "qa").unwrap(), vec!["--session-role", "adv", "-qa"]);
        assert_eq!(session_job_op_words("adv", "set", "qa").unwrap(), session_job_words("adv", "qa").unwrap());
        assert!(session_job_op_words("adv", "bogus", "qa").is_err() && session_job_op_words("adv", "add", "+qa").is_err() && session_job_op_words("adv", "add", "-qa").is_err());
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-role-change-{nanos}"));
        fs::create_dir_all(dir.join(".git/terminal-only")).unwrap();
        fs::write(dir.join(".git/terminal-only/sessions.json"), r#"{"adv":{"aim":"A","role":"worker","job":"developer"}}"#).unwrap();
        let before = fs::read_to_string(dir.join(".git/terminal-only/sessions.json")).unwrap();
        assert!(change_session_job(&dir, "adv", "change", "qa", " ").is_err(), "a change names the role it replaces, and nothing runs without it");
        assert_eq!(fs::read_to_string(dir.join(".git/terminal-only/sessions.json")).unwrap(), before, "the page never writes the record");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_message_of_several_lines_shows_its_lines_as_text_and_says_what_is_folded() {
        let f = include_str!("ui.html");
        for rule in [".m-txt{font:500 11.1px/1.36 var(--font-sans);color:var(--ink-body);white-space:pre-wrap;", ".msg-body{font-size:12.2px;color:var(--ink-body);line-height:1.42;white-space:pre-wrap;"] {
            assert!(f.contains(rule), "indentation and empty lines stay: {rule}");
        }
        assert!(f.contains("<div class=\"m-txt\">'+esc(m.body)+'</div>'+foldNote(m.body,2,") && f.contains("<div class=\"msg-body\">'+esc(m.body)+'</div>'+foldNote(m.body,3,"), "the text goes through esc, and a fold says so");
        assert!(f.contains("function foldNote(body,shown,how){var k=String(body||'').split('\\n').length-shown;"), "the note counts the hidden lines");
        // Comment: '+m.body+' alone also appears in the bubble's cache key (rk), which is no markup; these are the forms that would put the text into the page as HTML
        assert!(!f.contains(">'+m.body+'") && !f.contains("'+m.body+'<") && !f.contains("innerHTML=m.body"), "a message's text is never markup");
    }

    #[test]
    fn a_card_reads_a_rename_request_and_answers_it_only_yes_or_no_through_the_engine() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-card-rename-{nanos}"));
        fs::create_dir_all(dir.join(".git/terminal-only")).unwrap();
        let recs = r#"{
            "w1":{"aim":"A","role":"worker","job":"developer","rename":{"to":"page-dev","why":"it builds the page","at":1797650000.5,"question":"Rename session w1 to page-dev?"},"last_active":1797650000.0},
            "w2":{"aim":"B","role":"worker","job":"developer","rename":{"to":"api-dev","why":"","approved":true},"last_active":1797640000.0},
            "w3":{"aim":"C","role":"worker","job":"developer","rename":{"to":" "},"last_active":1797630000.0}
        }"#;
        fs::write(dir.join(".git/terminal-only/sessions.json"), recs).unwrap();
        let st = build_ui_state(&dir);
        let get = |n: &str| st.sessions.iter().find(|s| s.name == n).unwrap().clone();
        assert_eq!(get("w1").rename, Some(UiRename { to: "page-dev".into(), why: "it builds the page".into(), at: "1797650000.5".into(), question: "Rename session w1 to page-dev?".into(), approved: false }));
        assert!(include_str!("ui.html").contains("(r.question?esc(r.question):'asks to be renamed '"), "the page prints the engine's own question, the old words only for an older record");
        assert!(get("w2").rename.unwrap().approved);
        assert_eq!(get("w3").rename, None, "a request with no name is none");
        assert!(est_card_h(&get("w1")) > est_card_h(&get("w3")), "the question has its line");
        assert_eq!(rename_answer_words(" w1 ", "yes").unwrap(), vec!["--session-name", "w1", "yes"]);
        assert!(rename_answer_words("w1", "maybe").is_err() && rename_answer_words("w1", "YES --grant").is_err() && rename_answer_words("", "no").is_err());
        assert!(answer_session_rename(&dir, "w1", "later").is_err(), "a wrong answer never reaches the engine");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_card_reads_role_duty_and_hint_and_sets_a_role_only_through_the_engine() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-card-duty-{nanos}"));
        fs::create_dir_all(dir.join(".git/terminal-only")).unwrap();
        let recs = r#"{
            "adv":{"aim":"A","role":"advisor","job":"ui-advisor","duty":{"owes":"the page design","state":"handed","to":"dev","accepted":"owner M-12: looks right","result":"docs/prototypes/page.html","at":1797650000.5},"last_active":1797650000.0},
            "dev":{"aim":"B","role":"worker","job":"developer","last_active":1797640000.0},
            "new":{"aim":"C","role":"worker","job_hint":"qa","duty":{"state":"waiting"},"last_active":1797630000.0}
        }"#;
        fs::write(dir.join(".git/terminal-only/sessions.json"), recs).unwrap();
        let st = build_ui_state(&dir);
        let get = |n: &str| st.sessions.iter().find(|s| s.name == n).unwrap().clone();
        let (adv, dev, new) = (get("adv"), get("dev"), get("new"));
        let d = adv.duty.clone().unwrap();
        assert_eq!((d.owes.as_str(), d.state.as_str(), d.to.as_str()), ("the page design", "handed", "dev"));
        assert_eq!(d.at, "1797650000.5");
        assert_eq!((d.accepted.as_str(), d.result.as_str()), ("owner M-12: looks right", "docs/prototypes/page.html"));
        assert_eq!(get("dev").duty, None);
        assert!(dev.duty.is_none() && dev.job == "developer", "no duty stays none; the page counts a job without one as working");
        assert!(new.job.is_empty() && new.job_hint == "qa", "a hint is never the role");
        assert_eq!(new.duty.unwrap().owes, "", "a missing field stays empty");
        assert!(est_card_h(&adv) > est_card_h(&dev), "a handed-over card has its owes line");
        assert_eq!(session_job_words(" adv ", "ui-advisor").unwrap(), vec!["--session-role", "adv", "ui-advisor"]);
        assert!(session_job_words("", "qa").is_err() && session_job_words("adv", " ").is_err() && session_job_words("adv", "--grant").is_err());
        let before = fs::read_to_string(dir.join(".git/terminal-only/sessions.json")).unwrap();
        let _ = set_session_job(&dir, "dev", "page developer");
        assert_eq!(fs::read_to_string(dir.join(".git/terminal-only/sessions.json")).unwrap(), before, "the page never writes the role into the record itself");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn set_role_suggests_the_engines_duties_then_its_lenses_each_once() {
        let text = "- **L1 Duty - `[ui-advisor]` (accepted):** `design, prototype, contract`\n- **L1 Duty - `[developer]`:** `working code`\n- **L1 Lens - `[ui-advisor]` (advisor; design):** `same name`\n- **L1 Lens - `[reviewer]` (advisor+worker; review):** `reads diffs`\n";
        let got = role_choices(Some(text));
        let names: Vec<&str> = got.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["ui-advisor", "developer", "reviewer"]);
        assert_eq!((got[0].kind.as_str(), got[0].text.as_str()), ("duty", "design, prototype, contract"));
        assert_eq!(got[2].kind, "lens:advisor");
        let repo = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../workflow_commands.txt")).expect("workflow_commands.txt at the repository root");
        assert!(role_choices(Some(&repo)).iter().any(|c| c.name == "ui-advisor" && c.kind == "duty"), "the repository's rules define the UI advisor duty");
    }

    #[test]
    fn a_card_shows_its_job_and_skills_only_when_the_record_has_them() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-card-job-{nanos}"));
        fs::create_dir_all(dir.join(".git/terminal-only")).unwrap();
        fs::write(
            dir.join(".git/terminal-only/sessions.json"),
            r#"{"w":{"aim":"A","role":"worker","job":"page developer","skills":["web-ui","rust"],"last_active":1797650000.0},"plain":{"aim":"B","role":"worker","last_active":1797640000.0}}"#,
        )
        .unwrap();
        let st = build_ui_state(&dir);
        let get = |n: &str| st.sessions.iter().find(|s| s.name == n).unwrap().clone();
        let (w, plain) = (get("w"), get("plain"));
        assert_eq!(w.job, "page developer");
        assert_eq!(w.skills, vec!["web-ui", "rust"]);
        assert!(w.roles.iter().any(|r| r == "worker"), "the privilege stays apart from the job");
        assert!(plain.job.is_empty() && plain.skills.is_empty(), "no guess for a record without them");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_card_says_how_its_chat_runs_where_and_with_which_tags() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-card-fields-{nanos}"));
        fs::create_dir_all(dir.join(".git/terminal-only")).unwrap();
        fs::write(
            dir.join(".git/terminal-only/sessions.json"),
            r#"{"auto":{"aim":"A","host":"claude-code","host_session_id":"abc","machine":"PC-1","tags":["rust","web-ui"],"last_active":1797650000.0},"hand":{"aim":"B","link":"https://claude.ai/chat/x","tags":"docs, review","last_active":1797640000.0},"bare":{"aim":"C","last_active":1797630000.0}}"#,
        )
        .unwrap();
        let st = build_ui_state(&dir);
        let get = |n: &str| st.sessions.iter().find(|s| s.name == n).unwrap().clone();
        let (auto, hand, bare) = (get("auto"), get("hand"), get("bare"));
        assert_eq!((auto.kind.as_str(), auto.host.as_str(), auto.machine.as_str()), ("auto-shell", "claude-code", "PC-1"));
        assert_eq!(auto.tags, vec!["rust", "web-ui"]);
        assert_eq!(hand.kind, "manual");
        assert_eq!(hand.tags, vec!["docs", "review"]);
        assert_eq!(bare.kind, "", "unknown stays unknown");
        assert!(bare.tags.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_open_proposal_is_reachable_newest_first_and_answers_go_by_id() {
        let dir = std::env::temp_dir().join(format!("harness-team-open-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".git/terminal-only")).unwrap();
        let p = |status: &str, at: f64| serde_json::json!({"mode": "team", "status": status, "leader": "", "request": "r", "updated_at": at, "created_at": at, "members": [{"name": "w1", "paths": ["a.txt"]}]});
        let rec = serde_json::json!({"proposals": {"A": p("proposed", 1.0), "B": p("proposed", 2.0), "team-1": p("approved", 3.0)}});
        fs::write(team_proposal_path(&dir), rec.to_string()).unwrap();
        let ids = |d: &Path| load_team_proposals(d).into_iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids(&dir), ["B", "A"]);
        reject_team_proposal_id(&dir, Some("A")).unwrap();
        assert_eq!(ids(&dir), ["B"], "the older one was answered and the newer one stays open");
        assert!(reject_team_proposal_id(&dir, Some("A")).unwrap_err().contains("no longer open"));
        let mut old: TeamProposal = serde_json::from_value(serde_json::json!({"id": "A", "created_at": 1, "members": [{"name": "w1"}]})).unwrap();
        assert!(save_team_proposal(&dir, old.clone()).unwrap_err().contains("already answered"));
        old.id = "team-1".into();
        old.created_at = 0;
        assert_eq!(save_team_proposal(&dir, old).unwrap().id, "team-2", "a new proposal from the page never writes over an answered one");
        assert_eq!(ids(&dir), ["team-2", "B"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_page_save_never_stores_the_outdated_mark() {
        let dir = std::env::temp_dir().join(format!("harness-team-outdated-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".git/terminal-only")).unwrap();
        let prop: TeamProposal = serde_json::from_value(serde_json::json!({"id": "t1", "members": [{"name": "w1"}], "outdated": "w1 is gone"})).unwrap();
        assert!(prop.extra.contains_key("outdated"));
        save_team_proposal(&dir, prop).unwrap();
        let raw = fs::read_to_string(team_proposal_path(&dir)).unwrap();
        assert!(raw.contains("\"t1\"") && !raw.contains("outdated"), "{raw}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_page_save_keeps_the_engines_member_and_proposal_fields() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-team-keep-{nanos}"));
        fs::create_dir_all(dir.join(".git/terminal-only")).unwrap();
        let member = serde_json::json!({"name": "page-ui", "role": "UI developer", "aim": "Cards", "paths": ["a.rs"], "host": "claude-code", "mode": "new",
            "why": "no free candidate shares a.rs", "skills": ["web-ui"], "prefetch": ["@PROBE /a.rs | Lines | all"]});
        let cand = serde_json::json!({"session": "old", "also": [], "app": "claude-code", "kind": "manual", "machine": "", "wake": "owner", "usable": false, "busy": null, "aim": "x", "files": ["a.rs"], "closed_worker": true, "idle_hours": 3.5});
        let rec = serde_json::json!({"proposals": {"t1": {"id": "t1", "mode": "team", "status": "proposed", "leader": "lead", "request": "Do it", "created_at": 5.5, "members": [member], "candidates": [cand.clone()]}}});
        fs::write(team_proposal_path(&dir), rec.to_string()).unwrap();
        let mut p = load_team_proposal(&dir).expect("the open proposal");
        assert_eq!(p.extra["candidates"][0], cand, "the page receives the candidates");
        assert_eq!(p.members[0].extra["skills"], serde_json::json!(["web-ui"]));
        p.members[0].aim = "Cards, edited".to_string();
        save_team_proposal(&dir, p).unwrap();
        let after: serde_json::Value = serde_json::from_str(&fs::read_to_string(team_proposal_path(&dir)).unwrap()).unwrap();
        let saved = &after["proposals"]["t1"];
        assert_eq!(saved["members"][0]["aim"], "Cards, edited");
        assert_eq!(saved["members"][0]["why"], "no free candidate shares a.rs");
        assert_eq!(saved["members"][0]["prefetch"], serde_json::json!(["@PROBE /a.rs | Lines | all"]));
        assert_eq!(saved["members"][0]["skills"], serde_json::json!(["web-ui"]));
        assert_eq!(saved["members"][0]["paths"], serde_json::json!(["a.rs"]));
        assert_eq!(saved["candidates"][0], cand);
        assert_eq!(saved["status"], "proposed");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn team_preview_cards_take_tree_slots_clear_of_real_cards() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-team-layout-{nanos}"));
        fs::create_dir_all(dir.join(".git/terminal-only")).unwrap();
        fs::create_dir_all(dir.join(".llm_harness")).unwrap();
        fs::write(
            dir.join(".git/terminal-only/sessions.json"),
            r#"{"lead-1":{"aim":"Lead","roles":["leader","worker"],"last_active":1797650000.0},"idle-chat":{"aim":"Old work","roles":["worker"],"last_active":1000.0},"w-a":{"aim":"A","roles":["worker"],"last_active":1797640000.0},"w-b":{"aim":"B","roles":["worker"],"last_active":1797630000.0}}"#,
        )
        .unwrap();
        let before = build_ui_state(&dir);
        assert!(before.team_positions.is_empty());
        let member = |name: &str, mode: &str, reuse: Option<&str>| TeamMember {
            name: name.to_string(),
            role: "developer".to_string(),
            aim: "Part".to_string(),
            files: vec!["src/a.rs".to_string()],
            host: "claude-code".to_string(),
            mode: mode.to_string(),
            reuse_session: reuse.map(str::to_string),
            extra: Default::default(),
        };
        let prop = TeamProposal {
            id: "team-layout".to_string(),
            leader: "lead-1".to_string(),
            note: String::new(),
            status: "pending".to_string(),
            created_at: 0,
            extra: Default::default(),
            members: vec![member("fresh", "new", None), member("idle-chat", "reuse", Some("idle-chat")), member("fresh-2", "new", None)],
        };
        save_team_proposal(&dir, prop).unwrap();
        let st = build_ui_state(&dir);
        assert_eq!(st.team_positions.len(), 3);
        assert_eq!(st.sessions.len(), before.sessions.len(), "previews never become sessions");
        assert_eq!(st.has_unwrapped, before.has_unwrapped);
        assert_eq!(st.reusable_sessions, before.reusable_sessions);
        assert_eq!(st.team_positions[0].parent.as_deref(), Some("lead-1"));
        assert_eq!(st.team_positions[1].parent.as_deref(), Some("idle-chat"));
        let reused = st.sessions.iter().find(|s| s.name == "idle-chat").unwrap();
        assert!(st.team_positions[1].pos_h.y > reused.pos_h.y && st.team_positions[1].pos_v.y > reused.pos_v.y);
        let preview_h = 190;
        for horizontal in [true, false] {
            let at = |p: &UiTeamPos| if horizontal { p.pos_h } else { p.pos_v };
            let mut rects: Vec<(UiPoint, i32)> = st
                .sessions
                .iter()
                .map(|s| (if horizontal { s.pos_h } else { s.pos_v }, est_card_h(s)))
                .collect();
            for (i, p) in st.team_positions.iter().enumerate() {
                let (a, ah) = (at(p), preview_h);
                for (b, bh) in &rects {
                    let clear = a.x + 208 <= b.x || b.x + 208 <= a.x || a.y + ah <= b.y || b.y + bh <= a.y;
                    assert!(clear, "preview {i} at {a:?} overlaps a card at {b:?} (horizontal: {horizontal})");
                }
                rects.push((a, ah));
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn team_proposal_save_edit_and_approve_lifecycle() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-team-ui-{nanos}"));
        fs::create_dir_all(dir.join(".git/terminal-only")).unwrap();
        fs::create_dir_all(dir.join(".llm_harness")).unwrap();
        fs::write(
            dir.join(".git/terminal-only/sessions.json"),
            r#"{"lead-1":{"aim":"Lead port","roles":["leader","worker"],"last_active":1797650000.0},"idle-chat":{"aim":"Old work","roles":["worker"],"last_active":1000.0}}"#,
        )
        .unwrap();

        let st0 = build_ui_state(&dir);
        assert!(
            st0.reusable_sessions.iter().any(|s| s == "idle-chat"),
            "idle session with no dirty files must be reusable: {:?}",
            st0.reusable_sessions
        );

        let prop = TeamProposal {
            id: "team-port".to_string(),
            leader: "lead-1".to_string(),
            note: "Port remaining modules".to_string(),
            status: "pending".to_string(),
            created_at: 0,
            extra: Default::default(),
            members: vec![
                TeamMember {
                    name: "port-r3".to_string(),
                    role: "developer".to_string(),
                    aim: "Port clipboard & desk".to_string(),
                    files: vec!["rust/crates/harness-desk/src/terminal.rs".to_string()],
                    host: "claude-code".to_string(),
                    mode: "new".to_string(),
                    reuse_session: None, extra: Default::default(),
                },
                TeamMember {
                    name: "qa-rev".to_string(),
                    role: "qa".to_string(),
                    aim: "Review parity tests".to_string(),
                    files: vec!["tests/**".to_string()],
                    host: "manual".to_string(),
                    mode: "reuse".to_string(),
                    reuse_session: Some("idle-chat".to_string()), extra: Default::default(),
                },
            ],
        };
        let saved = save_team_proposal(&dir, prop).unwrap();
        assert_eq!(saved.members.len(), 2);

        let (approved, actions) = approve_team_proposal(&dir).unwrap();
        assert_eq!(approved.status, "approved");
        assert_eq!(actions.len(), 2);

        let st1 = build_ui_state(&dir);
        assert!(st1.sessions.iter().any(|s| s.name == "port-r3" && s.unclaimed));
        let raw: serde_json::Value = serde_json::from_str(&fs::read_to_string(sessions_store_path(&session_home(&dir, "port-r3"))).unwrap()).unwrap();
        assert_eq!(harness_core::engine::r3::duty::gate_job(&raw["port-r3"]), "developer", "a member approved on the page has its role as its job and passes the role gate: {}", raw["port-r3"]);
        assert!(st1
            .messages
            .iter()
            .any(|m| m.to == "idle-chat" && m.body.contains("[TEAM APPROVED]")));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn exports_static_bundle_and_serves_tokenized_api() {
        let dir = std::env::temp_dir().join(format!("harness-web-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".llm_harness")).unwrap();
        fs::write(dir.join(".llm_harness/goal.md"), "Ship Rust Web UI\n").unwrap();
        fs::write(dir.join(".llm_harness/notes.md"), "<!-- llm_harness_notes_next_id: 2 -->\n - [N001] x\n").unwrap();

        let out_dir = dir.join("dist_ui");
        export_static_bundle(&dir, &out_dir).unwrap();
        assert!(out_dir.join("projects.json").is_file());
        assert!(out_dir.join("homeData.js").is_file());
        assert!(out_dir.join("index.html").is_file());
        assert!(out_dir.join("assets/logo.png").is_file());
        let idx_html = fs::read_to_string(out_dir.join("index.html")).unwrap();
        assert!(idx_html.contains("homeData.js"), "missing homeData.js tag");

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let ws_clone = dir.clone();
        let tok = "test-secret-token";

        let handle = thread::spawn(move || {
            for stream in listener.incoming().take(5).flatten() {
                handle_connection(stream, &ws_clone, tok);
            }
        });

        // 1. Unauthorized /api/state -> 401
        let mut s1 = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
        s1.write_all(b"GET /api/state HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let mut r1 = String::new();
        s1.read_to_string(&mut r1).unwrap();
        assert!(r1.starts_with("HTTP/1.1 401"), "expected 401, got: {r1}");

        // 2. Authorized /api/state -> 200 with goal JSON
        let mut s2 = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
        s2.write_all(
            b"GET /api/state HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: test-secret-token\r\n\r\n",
        )
        .unwrap();
        let mut r2 = String::new();
        s2.read_to_string(&mut r2).unwrap();
        assert!(r2.starts_with("HTTP/1.1 200"), "expected 200, got: {r2}");
        assert!(r2.contains("Ship Rust Web UI"), "missing goal in JSON: {r2}");
        assert!(r2.contains("\"contracts\":[]"), "missing contracts array: {r2}");
        assert!(r2.contains("\"messages\":[]"), "missing messages array: {r2}");

        let r3 = send_raw(
            port,
            "GET /?token=test-secret-token HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(r3.starts_with("HTTP/1.1 200"), "expected 200 HTML, got: {r3}");
        assert!(r3.contains("X-Content-Type-Options: nosniff"), "missing nosniff header");
        assert!(r3.contains("X-Frame-Options: DENY"), "missing X-Frame-Options header");
        assert!(r3.contains("Referrer-Policy: no-referrer"), "missing Referrer-Policy header");
        assert!(r3.contains("Set-Cookie: harness_token=test-secret-token; HttpOnly; SameSite=Strict; Path=/"), "missing reload cookie");
        assert!(r3.contains("window.__HARNESS_API__") && r3.contains("data-act=\"ch-key\""), "missing live SPA markers");

        let r4 = send_raw(
            port,
            "GET / HTTP/1.1\r\nHost: localhost\r\nCookie: harness_token=test-secret-token\r\n\r\n",
        );
        assert!(r4.starts_with("HTTP/1.1 200") && r4.contains("window.__HARNESS_API__"), "expected cookie reload 200, got: {r4}");

        let r5 = send_raw(
            port,
            "GET /api/state HTTP/1.1\r\nHost: localhost\r\nCookie: harness_token=test-secret-token\r\n\r\n",
        );
        assert!(r5.starts_with("HTTP/1.1 401"), "cookie alone must not authorize /api/state, got: {r5}");

        handle.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn desk_deny_validates_id_and_wakes_done_log() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-web-deny-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let item = enqueue_item(&dir, "ui-qa", "--run pytest", false).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let ws = dir.clone();
        let tok = "tok-deny";
        let handle = thread::spawn(move || {
            for stream in listener.incoming().take(3).flatten() {
                handle_connection(stream, &ws, tok);
            }
        });

        let r_trav = send_raw(
            port,
            "POST /api/desk/deny?id=../evil HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-deny\r\nContent-Length: 0\r\n\r\n",
        );
        assert!(r_trav.starts_with("HTTP/1.1 400"), "got: {r_trav}");

        let r_slash = send_raw(
            port,
            "POST /api/desk/deny?id=a/b HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-deny\r\nContent-Length: 0\r\n\r\n",
        );
        assert!(r_slash.starts_with("HTTP/1.1 400"), "got: {r_slash}");

        let body = format!("{{\"id\":\"{}\"}}", item.id);
        let req = format!(
            "POST /api/desk/deny HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-deny\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let r_ok = send_raw(port, &req);
        assert!(r_ok.starts_with("HTTP/1.1 200"), "got: {r_ok}");
        assert!(list_pending(&dir).is_empty());
        let done = fs::read_to_string(shared_state_dir(&dir).join("desk_done.jsonl")).unwrap();
        assert!(done.contains("\"approved\":false") && done.contains("ui-qa"));

        handle.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn messages_send_ack_and_delete_lifecycle() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-web-msg-{nanos}"));
        fs::create_dir_all(&dir).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let ws = dir.clone();
        let tok = "tok-msg";
        let handle = thread::spawn(move || {
            for stream in listener.incoming().take(5).flatten() {
                handle_connection(stream, &ws, tok);
            }
        });

        let b1 = r#"{"from":"you","to":"ui-dev","body":"first note"}"#;
        let r1 = send_raw(
            port,
            &format!("POST /api/messages/send HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-msg\r\nContent-Length: {}\r\n\r\n{b1}", b1.len()),
        );
        assert!(r1.starts_with("HTTP/1.1 200") && r1.contains("M-001"), "got: {r1}");

        let d1 = r#"{"id":"M-001"}"#;
        let rd1 = send_raw(
            port,
            &format!("POST /api/messages/delete HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-msg\r\nContent-Length: {}\r\n\r\n{d1}", d1.len()),
        );
        assert!(rd1.starts_with("HTTP/1.1 200"), "got: {rd1}");

        let b2 = r#"{"from":"ui-qa","to":"ui-dev","body":"second note"}"#;
        let r2 = send_raw(
            port,
            &format!("POST /api/messages/send HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-msg\r\nContent-Length: {}\r\n\r\n{b2}", b2.len()),
        );
        assert!(r2.starts_with("HTTP/1.1 200") && r2.contains("M-002"), "got: {r2}");

        let a2 = r#"{"id":"M-002"}"#;
        let ra2 = send_raw(
            port,
            &format!("POST /api/messages/ack HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-msg\r\nContent-Length: {}\r\n\r\n{a2}", a2.len()),
        );
        assert!(ra2.starts_with("HTTP/1.1 200"), "got: {ra2}");

        let rd2 = send_raw(
            port,
            &format!("POST /api/messages/delete HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-msg\r\nContent-Length: {}\r\n\r\n{a2}", a2.len()),
        );
        assert!(rd2.starts_with("HTTP/1.1 409"), "expected 409, got: {rd2}");

        handle.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn trust_api_and_desk_done_roundtrip() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-web-trust-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            let st = Command::new("git").args(args).current_dir(&dir).status().unwrap();
            assert!(st.success(), "git {:?} failed", args);
        };
        git(&["init"]);
        git(&["config", "user.email", "t@example.com"]);
        git(&["config", "user.name", "Test"]);
        fs::write(dir.join("seed.txt"), "base\n").unwrap();
        git(&["add", "seed.txt"]);
        git(&["commit", "-m", "init"]);
        append_desk_done(&dir, Some("ui-qa"), "item-1", "pytest", false, 1).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let ws = dir.clone();
        let tok = "tok-trust";
        let handle = thread::spawn(move || {
            for stream in listener.incoming().take(3).flatten() {
                handle_connection(stream, &ws, tok);
            }
        });

        let bs = r#"{"session":"ui-dev","sandbox":"rust:1"}"#;
        let rs = send_raw(
            port,
            &format!("POST /api/trust/start HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-trust\r\nContent-Length: {}\r\n\r\n{bs}", bs.len()),
        );
        assert!(rs.starts_with("HTTP/1.1 200") && rs.contains("trust/ui-dev-"), "got: {rs}");

        let st = send_raw(
            port,
            "GET /api/state HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-trust\r\n\r\n",
        );
        assert!(st.starts_with("HTTP/1.1 200") && st.contains("item-1") && st.contains("trust/ui-dev-"), "got: {st}");

        let bd = r#"{"action":"d"}"#;
        let rd = send_raw(
            port,
            &format!("POST /api/trust/review HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-trust\r\nContent-Length: {}\r\n\r\n{bd}", bd.len()),
        );
        assert!(rd.starts_with("HTTP/1.1 200") && rd.contains("DISCARDED"), "got: {rd}");

        handle.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn blocks_dns_rebinding_and_links_notes_api() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-web-notes-{nanos}"));
        fs::create_dir_all(&dir).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let ws = dir.clone();
        let tok = "tok-notes";
        let handle = thread::spawn(move || {
            for stream in listener.incoming().take(5).flatten() {
                handle_connection(stream, &ws, tok);
            }
        });

        let r_host = send_raw(
            port,
            "GET /api/state HTTP/1.1\r\nHost: evil.example.com\r\nX-Harness-Token: tok-notes\r\n\r\n",
        );
        assert!(r_host.starts_with("HTTP/1.1 403"), "expected 403 host, got: {r_host}");

        let r_orig = send_raw(
            port,
            "GET /api/state HTTP/1.1\r\nHost: localhost\r\nOrigin: https://evil.example.com\r\nX-Harness-Token: tok-notes\r\n\r\n",
        );
        assert!(r_orig.starts_with("HTTP/1.1 403"), "expected 403 origin, got: {r_orig}");

        let bn = r#"{"body":"Check live UI"}"#;
        let rn = send_raw(
            port,
            &format!("POST /api/notes/add HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-notes\r\nContent-Length: {}\r\n\r\n{bn}", bn.len()),
        );
        assert!(rn.starts_with("HTTP/1.1 200") && rn.contains("N001"), "got: {rn}");

        let rs = send_raw(
            port,
            "GET /api/state HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-notes\r\n\r\n",
        );
        assert!(rs.starts_with("HTTP/1.1 200") && rs.contains("Check live UI"), "got: {rs}");

        let br = r#"{"id":"N001"}"#;
        let rr = send_raw(
            port,
            &format!("POST /api/notes/remove HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-notes\r\nContent-Length: {}\r\n\r\n{br}", br.len()),
        );
        assert!(rr.starts_with("HTTP/1.1 200"), "got: {rr}");

        handle.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn approving_a_chats_team_leaves_opening_the_workers_to_that_chat() {
        let root = std::env::temp_dir().join(format!("harness-team-leader-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (main, wt) = (root.join("app"), root.join("app.lead"));
        let git = main.join(".git/worktrees/lead");
        for d in [main.join(".git/terminal-only"), git.clone(), wt.clone()] {
            fs::create_dir_all(d).unwrap();
        }
        fs::write(git.join("commondir"), main.join(".git").display().to_string()).unwrap();
        fs::write(wt.join(".git"), format!("gitdir: {}\n", git.display())).unwrap();
        fs::write(main.join(".git/terminal-only/sessions.json"), r#"{"lead":{"aim":"Lead","roles":["leader"],"last_active":1797650000.0}}"#).unwrap();
        let m = serde_json::json!({"name": "w1", "mode": "new", "role": "developer", "host": "claude-code", "aim": "Port it", "paths": ["a/**"]});
        let rec = serde_json::json!({"proposals": {"t": {"id": "t", "leader": "lead", "request": "r", "mode": "team", "status": "proposed", "leader_opens": true, "members": [m], "created_at": 1.5, "updated_at": 1.5}}});
        fs::write(main.join(".git/terminal-only/team.json"), rec.to_string()).unwrap();
        assert_eq!(load_team_proposal(&wt).expect("seen from the worktree").members[0].aim, "Port it");
        let (done, actions) = approve_team_proposal_with_launch(&main, true).unwrap();
        assert!(done.status == "approved" && actions[0].contains("lead was told"), "{actions:?}");
        let st = build_ui_state(&main);
        assert!(!st.sessions.iter().any(|s| s.name == "w1"), "no session takes the worker's name");
        assert!(st.messages.iter().any(|m| m.to == "lead" && m.body.contains("@TEAM show t")));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_approved_desk_run_leaves_the_result_the_waiting_chat_wakes_on_and_shows_once() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-web-run-done-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let item = enqueue_item(&dir, "s1", "--run echo installed", false).unwrap();
        let (code, _) = approve_desk_item(&dir, &item.id, None, None).unwrap();
        assert_eq!(code, 0);
        let done = shared_state_dir(&dir).join("desk").join(format!("s1.{}.done.json", item.id));
        let d: serde_json::Value = serde_json::from_str(&fs::read_to_string(&done).expect("the done file the inbox wait watches")).unwrap();
        assert_eq!((d["state"].as_str(), d["exit"].as_i64()), (Some("ran"), Some(0)), "{d}");
        assert!(d["at"].as_f64().unwrap_or(0.0) > 0.0 && d["output"].to_string().contains("installed"), "{d}");
        assert_eq!(load_desk_done(&dir).iter().filter(|x| x.id == item.id).count(), 1, "the page lists the run once");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn approving_a_review_without_a_choice_changes_nothing() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-web-review-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let item = enqueue_item(&dir, "s1", "--trust review", false).unwrap();
        let err = approve_desk_item(&dir, &item.id, None, None).unwrap_err();
        assert!(err.0.starts_with("400") && err.1.contains("Nothing changed"), "{err:?}");
        assert_eq!(list_pending(&dir).len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_page_reads_the_projects_groups_with_each_members_folder() {
        let dir = std::env::temp_dir().join(format!("harness-groups-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".git/terminal-only")).unwrap();
        assert!(load_groups(&dir).is_empty());
        fs::write(dir.join(".git/terminal-only/groups.json"), r#"{"web":{"name":"web","topic":"t","members":[{"session":"api","ws":"/x/app.lead"}],"rep":null}}"#).unwrap();
        let got = build_ui_state(&dir).groups;
        assert_eq!((got.len(), got[0]["members"][0]["folder"].as_str()), (1, Some("app.lead")));
        assert!(change_group(&dir, &GroupRequest { action: "new".into(), group: "x".into(), session: String::new(), folder: String::new() }).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_page_shows_and_changes_the_sessions_of_every_checkout() {
        let root = std::env::temp_dir().join(format!("harness-checkouts-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (main, wt, gone) = (root.join("app"), root.join("app.lead"), root.join("app/.git/worktrees/gone"));
        let git = main.join(".git/worktrees/lead");
        for d in [main.join(".git/terminal-only"), git.join("terminal-only"), gone.join("terminal-only"), wt.clone()] {
            fs::create_dir_all(d).unwrap();
        }
        fs::write(git.join("commondir"), "../..\n").unwrap();
        fs::write(git.join("gitdir"), format!("{}\n", wt.join(".git").display())).unwrap();
        fs::write(wt.join(".git"), format!("gitdir: {}\n", git.display())).unwrap();
        fs::write(gone.join("gitdir"), format!("{}\n", root.join("removed/.git").display())).unwrap();
        fs::write(gone.join("terminal-only/sessions.json"), r#"{"ghost":{"aim":"x","last_active":9000.0}}"#).unwrap();
        fs::write(main.join(".git/terminal-only/sessions.json"), r#"{"lead":{"aim":"old","last_active":1000.0,"last_script":"S-1"},"other":{"aim":"stays","last_active":5000.0}}"#).unwrap();
        fs::write(git.join("terminal-only/sessions.json"), r#"{"lead":{"aim":"new","roles":["leader","worker"],"last_active":2000.0,"last_script":"S-9"},"helper":{"aim":"help","created_by":"lead","last_active":2000.0},"front":{"aim":"review","created_by":"lead","host_session_id":"h2","last_active":2000.0},"bg":{"aim":"build","created_by":"lead","swarm":{"host":"antigravity"},"host_session_id":"h3","last_active":2000.0},"other":{"aim":"older copy","last_active":10.0}}"#).unwrap();

        let st = build_ui_state(&main);
        let of = |n: &str| st.sessions.iter().find(|s| s.name == n).unwrap_or_else(|| panic!("{n} is missing"));
        assert_eq!((of("lead").last_script.as_str(), of("lead").aim.as_str(), of("lead").roles.contains(&"leader".to_string())), ("S-9", "new", true), "the newer record wins");
        assert_eq!(of("helper").parent.as_deref(), Some("lead"));
        assert_eq!((of("front").parent.as_deref(), of("front").set_up_by.as_deref()), (None, Some("lead")), "a chat the owner talks to stands under them");
        assert_eq!((of("bg").parent.as_deref(), of("bg").set_up_by.as_deref()), (Some("lead"), None), "a background worker stands under its leader");
        assert!(of("helper").pos_h.y > of("lead").pos_h.y, "a worker stands under its leader");
        assert!(of("helper").checkout.ends_with("app.lead") && of("other").checkout.is_empty() && of("other").aim == "stays");
        assert!(st.sessions.iter().all(|s| s.name != "ghost"), "a worktree whose folder is gone shows nothing");
        assert!(build_ui_state(&wt).sessions.iter().any(|s| s.name == "other" && s.checkout.ends_with("app")), "and the worktree's page shows the main folder's");

        set_session_scope(&main, "helper", "a job", &["src/a.rs".to_string()]).unwrap();
        let (m, w) = (fs::read_to_string(main.join(".git/terminal-only/sessions.json")).unwrap(), fs::read_to_string(git.join("terminal-only/sessions.json")).unwrap());
        assert!(w.contains("src/a.rs") && !m.contains("helper"), "the change goes where the session lives: {m}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_worktrees_page_keeps_its_own_messages_and_shares_the_team() {
        let root = std::env::temp_dir().join(format!("harness-wt-state-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (main, wt) = (root.join("app"), root.join("app.lead"));
        let (git, own) = (main.join(".git/worktrees/lead"), main.join(".git/worktrees/lead/terminal-only"));
        for d in [main.join(".git/terminal-only"), own.clone(), wt.join("src")] {
            fs::create_dir_all(d).unwrap();
        }
        fs::write(git.join("commondir"), "../..\n").unwrap();
        fs::write(git.join("gitdir"), format!("{}\n", wt.join(".git").display())).unwrap();
        fs::write(wt.join(".git"), format!("gitdir: {}\n", git.display())).unwrap();

        send_merged_message(&wt, "user", "lead", "hello from the page").unwrap();
        assert!(fs::read_to_string(own.join("messages.json")).unwrap().contains("hello from the page"));
        let shows = |ws: &Path| build_ui_state(ws).messages.iter().any(|m| m.body.contains("hello from the page"));
        assert!(shows(&wt) && !shows(&main), "a message stays with its checkout, as the engine keeps it");

        let st = update_ui_settings(&wt, UpdateSettingsRequest { goal: None, work_mode: None, portable_sessions: None, steward: Some(true) }).unwrap();
        assert!(st.steward && own.join("steward.json").is_file() && !load_ui_settings(&main).steward);

        let c = add_standing_contract(&wt, "lead", "src/**", "keep it small").unwrap();
        assert!(own.join("contracts_seq.json").is_file() && build_ui_state(&wt).contracts.iter().any(|x| x.id == c.id));

        assert_eq!(page_layout_path(&wt).parent().unwrap().canonicalize().unwrap(), main.join(".git/terminal-only").canonicalize().unwrap(), "the layout and the team are the project's");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn desk_approve_and_sessions_role_api() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-web-appr-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let item = enqueue_item(&dir, "ui-qa", "--run echo web_approve_ok", false).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let ws = dir.clone();
        let tok = "tok-appr";
        let handle = thread::spawn(move || {
            for stream in listener.incoming().take(5).flatten() {
                handle_connection(stream, &ws, tok);
            }
        });

        let r_bad = send_raw(
            port,
            "POST /api/desk/approve?id=../evil HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-appr\r\nContent-Length: 0\r\n\r\n",
        );
        assert!(r_bad.starts_with("HTTP/1.1 400"), "got: {r_bad}");

        let ba = format!("{{\"id\":\"{}\"}}", item.id);
        let r_ok = send_raw(
            port,
            &format!("POST /api/desk/approve HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-appr\r\nContent-Length: {}\r\n\r\n{ba}", ba.len()),
        );
        assert!(r_ok.starts_with("HTTP/1.1 200") && r_ok.contains("web_approve_ok") && r_ok.contains("\"exit\":0"), "got: {r_ok}");
        assert!(list_pending(&dir).is_empty());
        let done = fs::read_to_string(shared_state_dir(&dir).join("desk_done.jsonl")).unwrap();
        assert!(done.contains("\"approved\":true") && done.contains("ui-qa"));

        let br = r#"{"session":"ui-dev","role":"qa"}"#;
        let r_role = send_raw(
            port,
            &format!("POST /api/sessions/role HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-appr\r\nContent-Length: {}\r\n\r\n{br}", br.len()),
        );
        assert!(r_role.starts_with("HTTP/1.1 200") && r_role.contains("ui-dev -> qa"), "got: {r_role}");

        let r_st = send_raw(
            port,
            "GET /api/state HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-appr\r\n\r\n",
        );
        assert!(r_st.starts_with("HTTP/1.1 200") && r_st.contains("\"lens\":\"qa\""), "got: {r_st}");

        let brel = r#"{"session":"ui-dev"}"#;
        let r_rel = send_raw(
            port,
            &format!("POST /api/sessions/release HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-appr\r\nContent-Length: {}\r\n\r\n{brel}", brel.len()),
        );
        assert!(r_rel.starts_with("HTTP/1.1 200") && r_rel.contains("ui-dev"), "got: {r_rel}");

        handle.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn merges_legacy_python_stores_and_computes_view_model() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-web-real-{nanos}"));
        fs::create_dir_all(dir.join(".llm_harness/sessions")).unwrap();
        fs::create_dir_all(dir.join(".git/terminal-only/desk")).unwrap();

        let git = |args: &[&str]| {
            let st = Command::new("git").args(args).current_dir(&dir).status().unwrap();
            assert!(st.success(), "git {:?} failed", args);
        };
        git(&["init"]);
        git(&["config", "user.email", "t@example.com"]);
        git(&["config", "user.name", "Test"]);
        fs::create_dir_all(dir.join("rust/crates/harness-desk/src")).unwrap();
        fs::write(dir.join("rust/crates/harness-desk/src/web.rs"), "fn main() {}\n").unwrap();
        fs::write(dir.join(".llm_harness/tokens.json"), "{}\n").unwrap();
        git(&["add", "rust/crates/harness-desk/src/web.rs", ".llm_harness/tokens.json"]);
        git(&["commit", "-m", "init"]);

        // Modify both a real file and a .llm_harness memory file: only the real file should count.
        fs::write(dir.join("rust/crates/harness-desk/src/web.rs"), "fn main() { println!(\"hi\"); }\n").unwrap();
        fs::write(dir.join(".llm_harness/tokens.json"), "{\"t\":1}\n").unwrap();

        fs::write(
            dir.join(".llm_harness/contracts.json"),
            r#"{"C004":{"by":"ui-advisor","paths":["rust/crates/harness-desk/**","docs/specs/web-ui.md"],"text":"Modern CLI SPA","kind":"standing"}}"#,
        )
        .unwrap();
        fs::write(
            dir.join(".llm_harness/notes.md"),
            "<!-- llm_harness_notes_next_id: 37 -->\n- [N036] [own: proj-advisor] | Todo: ship real data || Wire Python & Rust stores\n",
        )
        .unwrap();

        let now_sec = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64();
        fs::write(
            dir.join(".git/terminal-only/sessions.json"),
            serde_json::json!({
                "lead-ui": {
                    "aim": "Coordinate Web UI polish",
                    "role": "leader+advisor",
                    "last_active": now_sec,
                    "last_script": "P-100",
                    "scope": ""
                },
                "desk-worker": {
                    "aim": "Implement web.rs view-model",
                    "role": "worker+qa",
                    "created_by": "lead-ui",
                    "last_active": now_sec,
                    "last_script": "CR-101",
                    "scope": {
                        "aim": "Patch web.rs",
                        "paths": ["rust/crates/harness-desk/**"]
                    }
                }
            })
            .to_string(),
        )
        .unwrap();

        fs::write(
            dir.join(".llm_harness/sessions/handoff-doc.json"),
            r#"{"name":"handoff-doc","machine":"Admin-PC","status":"unclaimed","aim":"Sync docs","brief":"Finish spec","created_by":"handoff-doc","updated_at":1797500000.0}"#,
        )
        .unwrap();

        // One pending Python desk script and one already-completed (.done.json) script.
        fs::write(
            dir.join(".git/terminal-only/desk/desk-worker.1001.json"),
            r#"{"id":"1001","session":"desk-worker","script":"@SCRIPT [R: cargo test]\n@RUN cargo test\n","at":1797650000.0}"#,
        )
        .unwrap();
        fs::write(
            dir.join(".git/terminal-only/desk/lead-ui.1000.json"),
            r#"{"id":"1000","session":"lead-ui","script":"@SCRIPT [P: probe]\n","at":1797640000.0}"#,
        )
        .unwrap();
        fs::write(
            dir.join(".git/terminal-only/desk/lead-ui.1000.done.json"),
            "{\"state\":\"ran\",\"exit\":0,\"at\":1797640005.0,\"output\":[\"\\u001b[32m  [ASSIGNED] P-99\\u001b[0m\"]}",
        )
        .unwrap();

        let st = build_ui_state(&dir);
        assert_eq!(st.dirty_count, 1, "memory file must be excluded from dirty_count");
        assert!(st.has_waiting && st.has_dirty && st.has_unwrapped);
        assert_eq!(st.active_contracts, 1);
        assert_eq!(st.waiting.len(), 1);
        assert_eq!(st.waiting[0].id, "1001");
        assert!(
            st.desk_done.iter().any(|d| d.id == "1000" && d.output.contains("[ASSIGNED] P-99") && !d.output.contains("\u{1b}")),
            "expected ANSI-stripped desk_done output: {:?}",
            st.desk_done
        );
        assert_eq!(st.notes.len(), 1);
        assert_eq!(st.notes[0].owner, "own: proj-advisor");
        assert_eq!(st.notes[0].brief, "Todo: ship real data");
        assert_eq!(st.notes[0].detail, "Wire Python & Rust stores");
        let added = add_note_preserving_format(&dir, "user", "Verify counter || Keep 38").unwrap();
        assert_eq!(added.id, "N037");
        let notes_after = fs::read_to_string(dir.join(".llm_harness/notes.md")).unwrap();
        assert!(notes_after.contains("llm_harness_notes_next_id: 38"));
        let edited = edit_note_preserving_format(&dir, "N036", "Todo: updated brief || Updated detail")
            .unwrap()
            .unwrap();
        assert_eq!(edited.owner, "own: proj-advisor");
        assert_eq!(edited.brief, "Todo: updated brief");
        assert_eq!(edited.detail, "Updated detail");
        assert!(remove_note_preserving_format(&dir, "N037").unwrap());

        let worker = st.sessions.iter().find(|s| s.name == "desk-worker").unwrap();
        let lead = st.sessions.iter().find(|s| s.name == "lead-ui").unwrap();
        let handoff = st.sessions.iter().find(|s| s.name == "handoff-doc").unwrap();
        assert_eq!(worker.status, "waiting");
        assert_eq!(worker.lens.as_deref(), Some("qa"));
        assert_eq!(worker.contract_ids, vec!["C004".to_string()]);
        assert_eq!(worker.dirty_files, vec!["rust/crates/harness-desk/src/web.rs".to_string()]);
        assert_eq!(worker.parent.as_deref(), Some("lead-ui"));
        assert!(worker.pos_h.y > lead.pos_h.y, "child session must be placed on deeper row than parent");
        assert_eq!(handoff.status, "unclaimed");
        assert!(handoff.parent.is_none(), "self created_by must not become a self-parent cycle");

        // Role mutation must refuse dropping worker primitive while Python scope is held, and sync sessions.json when valid.
        assert!(
            set_session_role(&dir, "desk-worker", "advisor").is_err(),
            "must refuse non-worker role while Python sessions.json scope is held"
        );
        let role_msg = set_session_role(&dir, "lead-ui", "architect").unwrap();
        assert!(role_msg.contains("architect"));
        let py_after: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(dir.join(".git/terminal-only/sessions.json")).unwrap()).unwrap();
        assert_eq!(py_after["lead-ui"]["lens"].as_str(), Some("architect"));

        // Verify harness.py messages.json receipts map parsing and ack update.
        fs::write(
            dir.join(".git/terminal-only/messages.json"),
            r#"{"seq":4,"msgs":[{"id":"M-004","from":"lead-ui","text":"Check receipts","time":1797650000.0,"broadcast":false,"receipts":{"desk-worker":{"state":"delivered","note":"","time":1797650001.0}}}]}"#,
        )
        .unwrap();
        let st_msg = build_ui_state(&dir);
        let m4 = st_msg.messages.iter().find(|m| m.id == "M-004").unwrap();
        assert_eq!(m4.to, "desk-worker");
        assert!(!m4.acked);
        ack_or_delete_message(&dir, "M-004", false).unwrap();
        let st_msg_after = build_ui_state(&dir);
        assert!(st_msg_after.messages.iter().find(|m| m.id == "M-004").unwrap().acked);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn full_modern_cli_mutations_contracts_sessions_settings_and_workspace_guard() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("harness-web-mcli-{nanos}"));
        fs::create_dir_all(&dir).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let ws = dir.clone();
        let tok = "tok-mcli";
        let handle = thread::spawn(move || {
            for stream in listener.incoming().take(8).flatten() {
                handle_connection(stream, &ws, tok);
            }
        });

        // 1. Unregistered X-Harness-Workspace -> 403 Forbidden
        let r_unreg = send_raw(
            port,
            "GET /api/state HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-mcli\r\nX-Harness-Workspace: /unregistered/evil/path\r\n\r\n",
        );
        assert!(r_unreg.starts_with("HTTP/1.1 403"), "expected 403, got: {r_unreg}");

        // 2. Settings + Goal update -> 200
        let b_set = r#"{"goal":"Modern CLI parity","work_mode":"solo","portable_sessions":"redact","steward":true}"#;
        let r_set = send_raw(
            port,
            &format!("POST /api/settings HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-mcli\r\nContent-Length: {}\r\n\r\n{b_set}", b_set.len()),
        );
        assert!(r_set.starts_with("HTTP/1.1 200") && r_set.contains("\"steward\":true"), "got: {r_set}");
        let gp_doc: serde_json::Value = serde_json::from_str(&fs::read_to_string(dir.join(harness_core::storage::project_dir_name(&dir)).join("git.json")).unwrap()).unwrap();
        assert_eq!(gp_doc["version"], serde_json::json!(1));
        assert_eq!(gp_doc["work_mode"], serde_json::json!("solo"));
        assert!(!dir.join(".git/terminal-only/solo.json").exists(), "solo.json mirror must not be written");

        // 3. Add standing contract -> C001
        let b_ca = r#"{"advisor":"proj-advisor","paths":"rust/crates/**, docs/specs/web-ui.md","body":"Keep SPA DRY"}"#;
        let r_ca = send_raw(
            port,
            &format!("POST /api/contracts/add HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-mcli\r\nContent-Length: {}\r\n\r\n{b_ca}", b_ca.len()),
        );
        assert!(r_ca.starts_with("HTTP/1.1 200") && r_ca.contains("C001"), "got: {r_ca}");

        // 4. Create unclaimed session -> 200
        let b_sc = r#"{"name":"ui-worker","aim":"Wire contracts UI","brief":"Check C001","role":"worker+advisor","parent":"proj-advisor"}"#;
        let r_sc = send_raw(
            port,
            &format!("POST /api/sessions/create HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-mcli\r\nContent-Length: {}\r\n\r\n{b_sc}", b_sc.len()),
        );
        assert!(r_sc.starts_with("HTTP/1.1 200") && r_sc.contains("ui-worker"), "got: {r_sc}");

        // 5. Claim scope on ui-worker -> 200
        let b_sp = r#"{"session":"ui-worker","aim":"Edit web.rs","paths":["rust/crates/harness-desk/src/web.rs"]}"#;
        let r_sp = send_raw(
            port,
            &format!("POST /api/sessions/scope HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-mcli\r\nContent-Length: {}\r\n\r\n{b_sp}", b_sp.len()),
        );
        assert!(r_sp.starts_with("HTTP/1.1 200") && r_sp.contains("web.rs"), "got: {r_sp}");

        // 6. Verify /api/state reflects goal, settings, contract match C001, and session scope
        let r_st = send_raw(
            port,
            "GET /api/state HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-mcli\r\n\r\n",
        );
        assert!(
            r_st.starts_with("HTTP/1.1 200")
                && r_st.contains("Modern CLI parity")
                && r_st.contains("\"portable_sessions\":\"redact\"")
                && r_st.contains("\"contract_ids\":[\"C001\"]"),
            "got: {r_st}"
        );

        // 7. Close contract C001 & end session ui-worker -> 200
        let b_cc = r#"{"id":"C001"}"#;
        let r_cc = send_raw(
            port,
            &format!("POST /api/contracts/close HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-mcli\r\nContent-Length: {}\r\n\r\n{b_cc}", b_cc.len()),
        );
        assert!(r_cc.starts_with("HTTP/1.1 200"), "got: {r_cc}");

        let b_se = r#"{"session":"ui-worker"}"#;
        let r_se = send_raw(
            port,
            &format!("POST /api/sessions/end HTTP/1.1\r\nHost: localhost\r\nX-Harness-Token: tok-mcli\r\nContent-Length: {}\r\n\r\n{b_se}", b_se.len()),
        );
        assert!(r_se.starts_with("HTTP/1.1 200"), "got: {r_se}");

        handle.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_chats_team_proposal_shows_on_the_page_and_saving_keeps_the_others() {
        let dir = std::env::temp_dir().join(format!("web_team_shared_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".git").join("terminal-only")).unwrap();
        let chat = |id: &str, status: &str, at: f64| serde_json::json!({"id": id, "leader": "lead", "request": "split the port", "mode": "team", "reason": "two areas", "status": status, "members": [{"name": "w1", "mode": "new", "role": "developer", "host": "codex", "aim": "a", "paths": ["src/a.rs"]}], "reusable_chats": [], "created_at": at});
        fs::write(team_proposal_path(&dir), serde_json::json!({"proposals": {"t1": chat("t1", "proposed", 5.5), "t2": chat("t2", "approved", 9.5)}}).to_string()).unwrap();

        let mut p = load_team_proposal(&dir).expect("the open proposal");
        assert_eq!((p.id.as_str(), p.status.as_str(), p.note.as_str()), ("t1", "pending", "split the port"));
        assert_eq!(p.members[0].files, ["src/a.rs"]);

        p.status = "approved".into();
        save_team_proposal(&dir, p).unwrap();
        let rec: serde_json::Value = serde_json::from_str(&fs::read_to_string(team_proposal_path(&dir)).unwrap()).unwrap();
        assert_eq!(rec["proposals"]["t2"]["status"], "approved");
        let t1 = &rec["proposals"]["t1"];
        assert_eq!((&t1["status"], &t1["reason"], &t1["members"][0]["paths"][0]), (&"approved".into(), &"two areas".into(), &"src/a.rs".into()));
        assert!(t1["updated_at"].as_f64().unwrap() > 9.5);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_an_open_proposal_with_members_shows_and_its_prefetch_stays_read_only() {
        let dir = std::env::temp_dir().join(format!("web_team_gone_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".git").join("terminal-only")).unwrap();
        let chat = |status: &str, members: serde_json::Value| serde_json::json!({"proposals": {"t1": {"id": "t1", "leader": "lead", "mode": "team", "status": status, "members": members, "created_at": 1.0}}});
        let one = serde_json::json!([{"name": "w1", "mode": "reuse", "role": "page developer", "host": "codex", "aim": "a", "paths": ["src/a.rs"], "reuse_session": "w1", "prefetch": ["@PROBE /src/a.rs | Lines | 1-40"]}]);
        for (status, members) in [("approved", one.clone()), ("rejected", one.clone()), ("withdrawn", one.clone()), ("proposed", serde_json::json!([]))] {
            fs::write(team_proposal_path(&dir), chat(status, members).to_string()).unwrap();
            assert!(load_team_proposal(&dir).is_none(), "a {status} proposal leaves the page");
        }
        fs::write(team_proposal_path(&dir), chat("proposed", one).to_string()).unwrap();
        let mut p = load_team_proposal(&dir).expect("the open proposal");
        assert_eq!((p.members[0].role.as_str(), p.members[0].reuse_session.as_deref()), ("page developer", Some("w1")), "the form gets the member's own role and chat");
        p.members[0].extra.insert("prefetch".into(), serde_json::json!(["@GREP nodesList | in src/**", "  ", "@RUN rm -rf src"]));
        assert!(save_team_proposal(&dir, p.clone()).unwrap_err().contains("@RUN rm -rf src"), "a line that is not read-only is refused");
        p.members[0].extra.insert("prefetch".into(), serde_json::json!(["@GREP nodesList | in src/**", "  "]));
        save_team_proposal(&dir, p).unwrap();
        assert_eq!(load_team_proposal(&dir).unwrap().members[0].extra["prefetch"], serde_json::json!(["@GREP nodesList | in src/**"]));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn workspace_init_writes_where_chats_read_and_keeps_foreign_files() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("web_init_ws_{nanos}"));
        fs::create_dir_all(dir.join(".llm_harness")).unwrap();
        fs::write(dir.join(".llm_harness").join("foreign.yaml"), "tool: other\n").unwrap();

        let st = init_workspace_project(&dir.to_string_lossy(), Some("Build cleanly"), false)
            .expect("init workspace");
        assert!(dir.join(harness_core::storage::project_dir_name(&dir)).join("git.json").is_file());
        assert_eq!(st.goal.trim(), "Build cleanly");
        assert!(dir.join(".llm_harness").join("foreign.yaml").is_file());
        // Comment (invariant): with the move on, a foreign .llm_harness is never written to: the project gets .terminal-only beside it
        if harness_core::storage::MOVE_ON {
            assert!(!dir.join(".llm_harness").join("git.json").exists());
            assert_eq!(harness_core::storage::project_dir_name(&dir), harness_core::storage::NEW_DIR);
        }
        assert_eq!(st.workspace, dir.to_string_lossy().to_string());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_marquee_serves_every_cut_off_line() {
        let page = EMBEDDED_SPA;
        assert_eq!(page.matches("function marquee(").count(), 1, "one marquee function");
        assert_eq!(page.matches("marquee();").count(), 1, "one start call");
        let (a, b) = (page.find("// marquee: begin").unwrap(), page.find("// marquee: end").unwrap());
        let (block, outside) = (&page[a..b], format!("{}{}", &page[..a], &page[b + "// marquee: end".len()..]));
        assert!(!outside.contains("marquee"), "a view carries its own marquee code");
        assert!(!outside.contains("scrollLeft") && !page.contains("_scT"), "the hover scroll is gone");
        for want in ["PAUSE=1800", "SPEED=0.12", "HOLD=1100", "GAP=32", "[data-no-marquee]", "-webkit-line-clamp", "IntersectionObserver", "selectionchange", "document.hidden", "data-id"] {
            assert!(block.contains(want), "marquee lacks {want}");
        }
        assert!(block.contains("matchMedia('(prefers-reduced-motion: reduce)')"), "the function honours reduced motion");
        let rm = page.find("@media (prefers-reduced-motion: reduce){").expect("reduced-motion rule");
        let rule = &page[rm..rm + page[rm..].find("}}").unwrap()];
        assert!(rule.contains(".mq-run") && rule.contains(".mq-loop::after{content:none"), "{rule}");
        assert_eq!(page.matches(".mq-loop::after{").count(), 2, "one copy rule and its reduced-motion override");
        for sel in [".meta-sub{", ".goal-pill span{", ".n-name{", ".m-route{"] {
            let at = page.find(sel).unwrap();
            let r = &page[at..at + page[at..].find('}').unwrap()];
            assert!(r.contains("overflow:hidden") && r.contains("text-overflow:ellipsis") && !r.contains("overflow-x:auto") && !r.contains("mask-image"), "{r}");
        }
    }
}
