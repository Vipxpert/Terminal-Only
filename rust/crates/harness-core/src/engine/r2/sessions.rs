// /llm_harness/rust/crates/harness-core/src/engine/r2/sessions.rs
// harness.py 6991-7290: the session registry, portable session manifests, touch_session and chat links.

use super::pyutil::*;
use super::state::*;
use super::stubs::*;
use crate::engine::common::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;

pub fn sessions_path() -> String {
    join(&[&g(&HARNESS_DIR), "sessions.json"])
}

/// Current user identity for portable session ownership: LLM_HARNESS_USER override, else pinned @GIT_ACCOUNT, else git user.email / user.name.
pub fn session_owner_id() -> String {
    let env_u = env_or("LLM_HARNESS_USER").trim().to_string();
    if !env_u.is_empty() {
        return env_u;
    }
    if g(&MODE) == "git" {
        let acc = vtext(vget(&git_policy(), "account")).trim().to_string();
        if !acc.is_empty() {
            return acc;
        }
        let em = run_git(&["config", "user.email"]).1.trim().to_string();
        if !em.is_empty() {
            return em;
        }
        let nm = run_git(&["config", "user.name"]).1.trim().to_string();
        if !nm.is_empty() {
            return nm;
        }
    }
    String::new()
}

/// socket.gethostname().
pub fn gethostname() -> String {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetComputerNameExW(kind: i32, buf: *mut u16, size: *mut u32) -> i32;
        }
        let mut buf = [0u16; 256];
        let mut n: u32 = buf.len() as u32;
        // ComputerNameDnsHostname = 1, what winsock's gethostname returns
        if unsafe { GetComputerNameExW(1, buf.as_mut_ptr(), &mut n) } != 0 {
            return String::from_utf16_lossy(&buf[..n as usize]);
        }
        return env_or("COMPUTERNAME");
    }
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn gethostname(name: *mut u8, len: usize) -> i32;
        }
        let mut buf = [0u8; 256];
        if unsafe { gethostname(buf.as_mut_ptr(), buf.len()) } == 0 {
            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            return String::from_utf8_lossy(&buf[..end]).into_owned();
        }
        return String::new();
    }
    #[allow(unreachable_code)]
    String::new()
}

/// Current machine label for cross-machine handoff notices (never replaces user ownership).
pub fn session_machine_id() -> String {
    let e = env_or("LLM_HARNESS_MACHINE");
    let v = if !e.is_empty() {
        e
    } else {
        let h = gethostname();
        if h.is_empty() { "local".to_string() } else { h }
    };
    v.trim().to_string()
}

/// True when a session belongs to the current user (or has no owner recorded yet, for legacy compatibility).
pub fn session_owned_by_me(rec: &Value, me_owner: Option<&str>) -> bool {
    if !rec.is_object() {
        return true;
    }
    let owner = vtext(vget(rec, "owner")).trim().to_string();
    let me = match me_owner {
        Some(m) => m.trim().to_string(),
        None => session_owner_id().trim().to_string(),
    };
    owner.is_empty() || me.is_empty() || owner.to_lowercase() == me.to_lowercase()
}

pub fn portable_sessions_dir() -> String {
    join(&[&g(&WORKSPACE_NOTES_DIR), "sessions"])
}

pub fn portable_session_path(name: &str) -> String {
    let safe = regex::Regex::new(r"[^\w.-]+").unwrap().replace_all(name.trim(), "_").into_owned();
    join(&[&portable_sessions_dir(), &(safe + ".json")])
}

pub fn _session_dirty_count(paths: &[String]) -> usize {
    if g(&MODE) != "git" || paths.is_empty() {
        return 0;
    }
    let mut args: Vec<String> = vec!["status".into(), "--porcelain".into(), "--".into()];
    args.extend(paths.iter().map(|p| p.trim_start_matches('/').to_string()));
    let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let (_, out, _) = run_git(&refs);
    splitlines(&out).iter().filter(|l| !l.trim().is_empty()).count()
}

use crate::session::PortableSessionMode;

/// Write a git-tracked portable session manifest (.llm_harness/sessions/<name>.json) carrying user-owned identity/brief/roles without machine-local locks, host IDs, or trust state.
pub fn write_portable_session(name: &str, rec: &Value, status: &str, dirty_files: i64) {
    // Comment (invariant): a worker's file is written by its leader alone; one from the worker's own branch would clash with it at the merge
    if name.is_empty() || !g(&INSPECT_DIR).is_empty() || g(&CLONE_ROLE) == "user" || super::carry::is_worker() {
        return;
    }
    // Comment (invariant): these files are committed, so the user's "Carry sessions" setting (on, redact, off) is obeyed at this one writer; it was read only by the separate native runner, and chats wrote briefs and links in full whatever it said (2026-12-22)
    let mode = carry_mode();
    if mode == PortableSessionMode::Off {
        return;
    }
    let pdir = portable_sessions_dir();
    makedirs(&pdir);
    let git = g(&MODE) == "git";
    let head = if git { run_git(&["rev-parse", "HEAD"]).1.trim().to_string() } else { String::new() };
    let branch = if git { run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1.trim().to_string() } else { String::new() };
    let owner = {
        let o = vtext(vget(rec, "owner"));
        if !o.is_empty() { o } else { session_owner_id() }
    };
    let roles = match vget(rec, "roles") {
        Value::Array(a) => Value::Array(a.clone()),
        _ => json!([]),
    };
    let link = if valid_link(vget(rec, "link").as_str()) { rec["link"].clone() } else { json!("") };
    let created_by = if truthy(vget(rec, "created_by")) { rec["created_by"].clone() } else { json!(name) };
    let or_empty = |k: &str| if truthy(vget(rec, k)) { rec[k].clone() } else { json!("") };
    let mut data = json!({
        "name": name,
        "owner": owner.trim(),
        "machine": session_machine_id(),
        "status": status,
        "aim": or_empty("aim"),
        "brief": or_empty("brief"),
        "created_by": created_by,
        "role": or_empty("role"),
        "roles": roles,
        "lens": or_empty("lens"),
        "link": link,
        "head": head,
        "branch": branch,
        "dirty_files": dirty_files,
        "updated_at": now(),
    });
    if let Some(o) = data.as_object_mut() {
        o.extend(super::carry::facts_out(name, rec, status, mode == PortableSessionMode::Redact));
    }
    if mode == PortableSessionMode::Redact {
        for k in ["machine", "link", "brief"] {
            data[k] = json!("");
        }
    }
    let _ = save_json(Path::new(&portable_session_path(name)), &data);
    forget_carried();
}

/// The user's "Carry sessions" setting: this machine's own choice, else the project's, else on.
fn carry_mode() -> PortableSessionMode {
    let read = |p: &str, k: &str| serde_json::from_value::<PortableSessionMode>(vget(&load_json(Path::new(p), json!({})), k).clone()).ok();
    read(&g(&STATE_PATH), "portable_sessions").or_else(|| read(&format!("{}/git.json", crate::storage::project_dir_name(Path::new("."))), "portable_sessions")).unwrap_or(PortableSessionMode::On)
}

/// Delete a session's portable manifest when @SESSION_END closes it.
pub fn remove_portable_session(name: &str) {
    if name.is_empty() || !g(&INSPECT_DIR).is_empty() || g(&CLONE_ROLE) == "user" {
        return;
    }
    let p = portable_session_path(name);
    if isfile(&p) {
        let _ = std::fs::remove_file(&p);
        forget_carried();
    }
}

static CARRIED: std::sync::Mutex<Option<(String, std::time::Instant, Vec<Value>)>> = std::sync::Mutex::new(None);

/// Read the carried session files again at the next question: this run wrote or removed one, or a pull may have brought some.
pub fn forget_carried() {
    *CARRIED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The carried session files of this project, by file name.
// Comment (constraint): every look at the registry reads them, about 16 times a run, and on an SSHFS drive each file is several round trips each time (2026-12-29). Only a pull and this computer's own hand-overs change them, so one reading stands for up to a minute, or until forget_carried
fn carried_sessions() -> Vec<Value> {
    let dir = std::path::absolute(portable_sessions_dir()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    if let Some((d, at, list)) = CARRIED.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        if !cfg!(test) && *d == dir && at.elapsed().as_secs() < 60 {
            return list.clone();
        }
    }
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    files.sort();
    let list: Vec<Value> = files.iter().filter(|p| p.is_file()).map(|p| load_json(p, Value::Null)).filter(|m| m.is_object() && truthy(vget(m, "name"))).collect();
    *CARRIED.lock().unwrap_or_else(|e| e.into_inner()) = Some((dir, std::time::Instant::now(), list.clone()));
    list
}

/// Overlay git-tracked portable session manifests (.llm_harness/sessions/*.json) into a session registry dict without importing machine-local scope locks or host IDs. Returns True if reg changed.
pub fn sync_portable_sessions(reg: &mut Value) -> bool {
    let carried = carried_sessions();
    if carried.is_empty() {
        return false;
    }
    let mut changed = false;
    let me_machine = session_machine_id();
    for m in carried {
        let name = vstr(&m["name"]);
        let m_ts = py_float(vget(&m, "updated_at"));
        let m_machine = vtext(vget(&m, "machine"));
        let or_e = |k: &str| if truthy(vget(&m, k)) { m[k].clone() } else { json!("") };
        if !reg.is_object() {
            *reg = json!({});
        }
        let local_is_dict = vget(reg, &name).is_object();
        if !local_is_dict {
            let mut rec = json!({
                "owner": or_e("owner"),
                "last_machine": m_machine,
                "aim": or_e("aim"),
                "brief": or_e("brief"),
                "created_by": if truthy(vget(&m, "created_by")) { m["created_by"].clone() } else { json!(name) },
                "last_active": m_ts,
                "unclaimed": vget(&m, "status").as_str() == Some("unclaimed"),
                "portable": true,
                "portable_synced_at": m_ts,
                "dirty_on_last_machine": py_int(vget(&m, "dirty_files")),
                "remote_head": or_e("head"),
                "remote_branch": or_e("branch"),
            });
            if truthy(vget(&m, "role")) {
                rec["role"] = m["role"].clone();
            }
            if truthy(vget(&m, "roles")) {
                rec["roles"] = m["roles"].clone();
            }
            if truthy(vget(&m, "lens")) {
                rec["lens"] = m["lens"].clone();
            }
            if valid_link(vget(&m, "link").as_str()) {
                rec["link"] = m["link"].clone();
            }
            super::carry::facts_in(&m, &mut rec);
            reg[&name] = rec;
            changed = true;
        } else {
            let local = &mut reg[&name];
            if !m_machine.is_empty()
                && m_machine != me_machine
                && m_ts > py_float(vget(local, "portable_synced_at"))
                && m_ts > py_float(vget(local, "last_active"))
            {
                local["owner"] = if truthy(vget(&m, "owner")) {
                    m["owner"].clone()
                } else if truthy(vget(local, "owner")) {
                    local["owner"].clone()
                } else {
                    json!("")
                };
                local["last_machine"] = json!(m_machine);
                if truthy(vget(&m, "aim")) {
                    local["aim"] = m["aim"].clone();
                }
                if truthy(vget(&m, "brief")) {
                    local["brief"] = m["brief"].clone();
                }
                local["unclaimed"] = json!(vget(&m, "status").as_str() == Some("unclaimed"));
                local["portable_synced_at"] = json!(m_ts);
                local["dirty_on_last_machine"] = json!(py_int(vget(&m, "dirty_files")));
                local["remote_head"] = or_e("head");
                local["remote_branch"] = or_e("branch");
                super::carry::facts_in(&m, local);
                changed = true;
            }
        }
    }
    changed
}

/// Load local sessions.json overlaid with git-tracked portable session manifests.
pub fn load_sessions_synced() -> Value {
    let mut reg = load_json(Path::new(&sessions_path()), json!({}));
    if !truthy(&reg) {
        reg = json!({});
    }
    sync_portable_sessions(&mut reg);
    reg
}

/// The pathspec that leaves the project's memory folder out, under its old and its new name.
// Comment (decision): @UNCLAIM records the commit it hands over at, then the harness commits its own memory files, so the next chat was told to check a commit that no one worked on (rename-qa, 2026-12-23)
fn not_memory() -> [String; 3] {
    [".".to_string(), format!(":(exclude){}", crate::storage::OLD_DIR), format!(":(exclude){}", crate::storage::NEW_DIR)]
}

fn print_git_log_since(head: &str) {
    let [all, old, new] = not_memory();
    let (lrc, lout, _) = run_git(&["log", "--oneline", "-n", "10", &format!("{head}..HEAD"), "--", &all, &old, &new]);
    if lrc == 0 && !lout.is_empty() {
        for ln in splitlines(&lout) {
            println!("  {ln}");
        }
    }
}

#[derive(Debug, PartialEq)]
enum OtherWorktree {
    Unclaimed { folder: String, aim: String },
    Unreadable { folder: String, reason: String },
    None,
}

/// Worktree paths from `git worktree list --porcelain`, skipping bare and prunable (gone) entries.
fn worktree_folders_from_porcelain(list: &str) -> Vec<String> {
    let norm = list.replace("\r\n", "\n");
    norm.split("\n\n")
        .filter(|b| !b.lines().any(|l| l.starts_with("prunable") || l.trim() == "bare"))
        .filter_map(|b| b.lines().find_map(|l| l.strip_prefix("worktree ")).map(|s| s.trim().to_string()))
        .filter(|p| !p.is_empty())
        .collect()
}

fn same_folder(a: &str, b: &str) -> bool {
    if let (Ok(ca), Ok(cb)) = (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        return normcase(&ca.to_string_lossy()) == normcase(&cb.to_string_lossy());
    }
    normcase(&abspath(a)) == normcase(&abspath(b))
}

fn plain_io_reason(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => "permission denied (the app or its sandbox may not read that folder)".to_string(),
        std::io::ErrorKind::NotFound => "that folder or its git state could not be found".to_string(),
        _ => "that folder could not be read".to_string(),
    }
}

/// Inspect another worktree folder for an UNCLAIMED session named `sess`, never mutating it and never raising a bare OSError.
// Comment (decision): owner 2026-12-29 (backlog): claiming an UNCLAIMED session from the wrong worktree silently opened a blank session; reading the other folder directly catches permission/sandbox blocks and reports them in plain words
fn inspect_worktree_unclaimed(folder: &str, sess: &str) -> OtherWorktree {
    let root = Path::new(folder);
    if let Err(e) = std::fs::read_dir(root) {
        if e.kind() != std::io::ErrorKind::NotFound {
            return OtherWorktree::Unreadable { folder: folder.to_string(), reason: plain_io_reason(&e) };
        }
        return OtherWorktree::None;
    }
    let dot = root.join(".git");
    let git_dir = match std::fs::metadata(&dot) {
        Ok(meta) if meta.is_dir() => dot,
        Ok(meta) if meta.is_file() => {
            let text = match std::fs::read_to_string(&dot) {
                Ok(t) => t,
                Err(e) => return OtherWorktree::Unreadable { folder: folder.to_string(), reason: plain_io_reason(&e) },
            };
            let Some(rel) = text.trim().strip_prefix("gitdir:").map(str::trim).filter(|s| !s.is_empty()) else {
                return OtherWorktree::Unreadable { folder: folder.to_string(), reason: "its git pointer file could not be read".to_string() };
            };
            root.join(rel)
        }
        Ok(_) => return OtherWorktree::None,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return OtherWorktree::None,
        Err(e) => return OtherWorktree::Unreadable { folder: folder.to_string(), reason: plain_io_reason(&e) },
    };
    for state_name in [crate::storage::STATE_DIR, crate::storage::OLD_STATE_DIR] {
        let sp = git_dir.join(state_name).join("sessions.json");
        match std::fs::read_to_string(&sp) {
            Ok(raw) => {
                let Ok(reg) = serde_json::from_str::<Value>(&raw) else {
                    return OtherWorktree::Unreadable { folder: folder.to_string(), reason: "its session registry could not be read".to_string() };
                };
                let rec = vget(&reg, sess);
                if rec.is_object() && truthy(vget(rec, "unclaimed")) {
                    return OtherWorktree::Unclaimed { folder: folder.to_string(), aim: vtext(vget(rec, "aim")) };
                }
                return OtherWorktree::None;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return OtherWorktree::Unreadable { folder: folder.to_string(), reason: plain_io_reason(&e) },
        }
    }
    OtherWorktree::None
}

fn check_other_worktrees(folders: &[String], here: &str, sess: &str) -> (Option<(String, String)>, Vec<(String, String)>) {
    let mut found = None;
    let mut unreadable = Vec::new();
    for folder in folders {
        if same_folder(folder, here) {
            continue;
        }
        match inspect_worktree_unclaimed(folder, sess) {
            OtherWorktree::Unclaimed { folder, aim } => {
                if found.is_none() {
                    found = Some((folder, aim));
                }
            }
            OtherWorktree::Unreadable { folder, reason } => unreadable.push((folder, reason)),
            OtherWorktree::None => {}
        }
    }
    (found, unreadable)
}

fn other_worktree_refusal_lines(sess: &str, folder: &str, aim: &str) -> [String; 2] {
    let aim_text = if aim.is_empty() { "(no aim recorded)" } else { aim };
    [
        format!("  [SESSION REFUSED] session {sess} is UNCLAIMED in another worktree of this project: {folder} (aim: {aim_text}). No session was opened in this folder."),
        format!("  -> To claim {sess}, open {folder} as the project in the app, or name that folder in '@WORKSPACE {folder}' when the app may enter it. Edits, git changes and @SCOPE in this script were held; nothing changed."),
    ]
}

fn other_worktree_unreadable_line(sess: &str, folder: &str, reason: &str) -> String {
    format!("  [SESSION NOTE] could not read other worktree {folder} while checking for session {sess}: {reason}. If {sess} was set up there, open {folder} as the project in the app.")
}

/// Record a session's latest script and activity time in the project's session registry; the first script that names an UNCLAIMED session claims it, and its brief prints once.
pub fn touch_session(p: &mut Value) -> Result<(), String> {
    crate::engine::r3::prefetch::prefetch_hold(p);
    let _lock = state_lock("touch_session")?;
    let sp = sessions_path();
    let mut reg = load_json(Path::new(&sp), json!({}));
    if !reg.is_object() {
        reg = json!({});
    }
    sync_portable_sessions(&mut reg);
    // Comment (decision): docs/specs/team-and-roles.md 1c: after a rename the old name stays an alias; the session's own chat, which still sends it, goes on under the new name, and no other chat may take it
    let hid = crate::engine::r3::host_session_id();
    match crate::engine::r2::names::alias_claim(&reg, &vstr(vget(p, "session")), &hid) {
        Some(Ok(holder)) => {
            // Comment (decision): a renamed chat that still sends its old name left an empty record under it; that record goes only when it is this chat's and holds no scope or uncommitted files, so another chat's record or real work is never lost
            let asked = vstr(vget(p, "session"));
            let dirty = !crate::engine::r2::events::own_uncommitted(&asked).is_empty();
            crate::engine::r2::names::clean_alias_leftover(&mut reg, &asked, &hid, dirty);
            println!("=== RENAMED: this session is now {holder} (the owner approved it); this run goes on as {holder}, so send @SESSION {holder} from now on ===");
            p["session"] = json!(holder);
        }
        Some(Err(why)) => {
            println!("  [SESSION REFUSED] {why}. Edits, git changes and @SCOPE in this script were held; nothing changed.");
            for (k, empty) in [("ops", json!([])), ("git", json!([])), ("scope", Value::Null), ("session", Value::Null)] {
                p[k] = empty;
            }
            return Ok(());
        }
        None => {}
    }
    let sess = vstr(vget(p, "session"));
    let known = has(&reg, &sess);
    if !known && !sess.is_empty() && g(&MODE) == "git" {
        let (rc, list, _) = run_git(&["worktree", "list", "--porcelain"]);
        if rc == 0 {
            let folders = worktree_folders_from_porcelain(&list);
            let here = abspath(".");
            let (found, unreadable) = check_other_worktrees(&folders, &here, &sess);
            for (folder, reason) in &unreadable {
                println!("{}", other_worktree_unreadable_line(&sess, folder, reason));
            }
            if let Some((folder, aim)) = found {
                for line in other_worktree_refusal_lines(&sess, &folder, &aim) {
                    println!("{line}");
                }
                for (k, empty) in [
                    ("ops", json!([])),
                    ("git", json!([])),
                    ("scope", Value::Null),
                    ("session", Value::Null),
                    ("handshake", json!(false)),
                ] {
                    p[k] = empty;
                }
                return Ok(());
            }
        }
    }
    if !known {
        let owners: Vec<String> = reg.as_object().unwrap().keys().cloned().collect();
        for owner in owners {
            let orec = &mut reg[&owner];
            let merged: Vec<Value> = vget(orec, "merged_from").as_array().cloned().unwrap_or_default();
            if merged.iter().any(|m| m.as_str() == Some(sess.as_str())) {
                orec["merged_from"] = Value::Array(merged.into_iter().filter(|m| m.as_str() != Some(sess.as_str())).collect());
                println!("=== MERGED: session {} was taken over by {}{} (its scope, notes and queues moved there); this chat starts again with nothing claimed: check @SESSIONS and ask the user before changing anything ===", sess, owner, chat_link(&owner));
            }
        }
    }
    let mut rec = if known { reg[&sess].clone() } else { json!({}) };
    // Comment (decision): kept so a machine note pinned to 'machine current' can tell chats that existed at the pin from later ones
    if !known {
        rec["created"] = json!(now());
    }
    let me_owner = session_owner_id();
    let me_machine = session_machine_id();
    let prev_machine = vtext(vget(&rec, "last_machine"));
    let was_portable = truthy(&vpop(&mut rec, "portable"));
    let dirty_remote = py_int(&vpop(&mut rec, "dirty_on_last_machine"));
    let remote_head = vtext(&vpop(&mut rec, "remote_head"));
    let remote_branch = vtext(&vpop(&mut rec, "remote_branch"));
    if !me_owner.is_empty() && !truthy(vget(&rec, "owner")) {
        rec["owner"] = json!(me_owner);
    }
    let claimed = if truthy(vget(p, "unclaimed_now")) { false } else { truthy(&vpop(&mut rec, "unclaimed")) };
    if claimed {
        rec["link_asked"] = json!(false);
        rec["claimed_at"] = json!(now());
        if vget(&rec, "prefetch").is_null() {
            crate::engine::r3::fallback::fallback_run(&sess, &rec, p);
        } else {
            crate::engine::r3::prefetch::prefetch_run(&mut rec, p);
        }
        // Comment (decision): owner 2026-12-16: when a manual web chat claims a session previously run in an auto-shell host (e.g. Claude Code), clear the sticky host so @L1_REFRESH and footers use chat mode instead of auto-shell rules
        if !agent_mode() {
            vpop(&mut rec, "host");
            vpop(&mut rec, "host_session_id");
        }
        println!("=== CLAIMED: this chat now holds session {}, set up by {} for: {} | brief: {} ===", sess, vget_or(&rec, "created_by", "?"), vget_or(&rec, "aim", ""), vget_or(&rec, "brief", ""));
        if !prev_machine.is_empty() && prev_machine != me_machine {
            let warn = if dirty_remote != 0 {
                format!(" -- WARNING: it had {} uncommitted file(s) on {}; park or commit them there if missing here", dirty_remote, prev_machine)
            } else {
                String::new()
            };
            let owner = vtext(vget(&rec, "owner"));
            println!("=== MOVED MACHINE: session {} last ran on {} (owner: {}){} ===", sess, prev_machine, if owner.is_empty() { "unset" } else { &owner }, warn);
            if !remote_head.is_empty() && g(&MODE) == "git" {
                let nowh = run_git(&["rev-parse", "HEAD"]);
                let br = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1;
                if nowh.0 == 0 && nowh.1 != remote_head {
                    let (lrc, lout, _) = run_git(&["log", "--oneline", "-n", "10", &format!("{remote_head}..HEAD")]);
                    if lrc == 0 && !lout.is_empty() {
                        println!("=== SINCE THE HANDOFF ({} -> {}): ===", if !remote_branch.is_empty() { remote_branch.clone() } else { cprefix(&remote_head, 7).to_string() }, br);
                        for ln in splitlines(&lout) {
                            println!("  {ln}");
                        }
                    }
                }
            }
        }
        if super::carry::claim(&mut rec, &reg, &sess) {
            p["portable_session_changed"] = json!(true);
        }
        if was_portable || isfile(&portable_session_path(&sess)) {
            write_portable_session(&sess, &rec, "active", 0);
            p["portable_session_changed"] = json!(true);
        }
    }
    // Comment (decision): owner 2026-12-27: a session is often taken up by surprise (its chat died, or a new window just used its name, or @TAKEOVER), so no chat was there to prepare reads; the record itself gives them then
    let taken = vpop(&mut rec, "taken_over");
    if truthy(&taken) {
        crate::engine::r3::fallback::fallback_run(&vtext(vget(&taken, "name")), &taken, p);
    } else if known && !claimed && !truthy(vget(p, "unclaimed_now")) && crate::engine::r3::fallback::new_chat(&rec, p) {
        crate::engine::r3::fallback::fallback_run(&sess, &rec, p);
    }
    rec["last_machine"] = json!(me_machine);
    // Comment (decision): facts wait while the session is unclaimed and print once to the chat that next runs it, whichever handoff stored them (@UNCLAIM, @SPLIT, @BORROW, @TAKEOVER or the user's --merge)
    if !truthy(vget(&rec, "unclaimed")) {
        let h = vpop(&mut rec, "handoff");
        if truthy(&h) {
            println!("=== HANDOFF FACTS (seen by the harness when {}'s work came to this chat): {} ===", vget_or(&h, "by", "?"), vget_or(&h, "text", ""));
            // Comment (decision): the brief describes the checkout at the handoff, so commits made since are named with their oneline subjects right here, because auto-shell chats cannot run raw git log (2026-12-16)
            let nowh = run_git(&["rev-parse", "HEAD"]);
            let br = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1;
            let hhead = vtext(vget(&h, "head"));
            if !hhead.is_empty() && nowh.0 == 0 && nowh.1 != hhead {
                let [all, old, new] = not_memory();
                let (rc, n, _) = run_git(&["rev-list", "--count", &format!("{hhead}..HEAD"), "--", &all, &old, &new]);
                let same = rc == 0 && vget(&h, "branch").as_str() == Some(br.as_str());
                let moved = if same {
                    format!("{} new commit(s) on {}", n, br)
                } else {
                    format!("the checkout moved from {} at {} to {} at {}", vget_or(&h, "branch", "None"), cprefix(&hhead, 7), br, cprefix(&nowh.1, 7))
                };
                if !same || n.trim() != "0" {
                    println!("=== SINCE THE HANDOFF: {}; check them before trusting the brief ===", moved);
                    print_git_log_since(&hhead);
                }
            }
        }
    }
    {
        let mut gap = SESSION_GAP.lock().unwrap();
        // Comment: r4 keeps SESSION_GAP as strings; a missing number stays absent, as Python's None
        for (k, v) in [("prev", vget(&rec, "last_script")), ("now", vget(p, "id"))] {
            if v.is_null() {
                gap.remove(k);
            } else {
                gap.insert(k.to_string(), py_str(v));
            }
        }
    }
    rec["last_active"] = json!(now());
    rec["last_script"] = vget(p, "id").clone();
    rec["runs"] = json!(py_int(vget(&rec, "runs")) + 1);
    rec["idle_runs"] = json!(if idle_script(p) { py_int(vget(&rec, "idle_runs")) + 1 } else { 0 });
    if truthy(vget(p, "session_aim")) {
        rec["aim"] = p["session_aim"].clone();
    }
    match crate::engine::r3::job_hint(&sess, &vtext(vget(&rec, "aim"))).filter(|_| !truthy(vget(&rec, "job"))) {
        Some(h) => rec["job_hint"] = json!(h),
        None => {
            if let Some(o) = rec.as_object_mut() {
                o.remove("job_hint");
            }
        }
    }
    if !vget(p, "session_tags").is_null() {
        let tags_aim = vget(&rec, "tags_aim");
        let behind = truthy(vget(&rec, "tags")) && !(tags_aim.is_null() || tags_aim == vget(&rec, "aim"));
        let lines = session_tags_set(&mut rec, p["session_tags"].as_str().unwrap_or(""));
        let mut tl = TAG_LINES.lock().unwrap();
        *tl = lines;
        if behind && tl.is_empty() {
            tl.push(format!("[TAGS] this session's tags, kept for its new aim: {}", tags_text(&rec["tags"])));
        }
        // Comment (decision): the aim and script number the tags were set under let the footer notice the work moving on (tags_check)
        rec["tags_aim"] = json!(vtext(vget(&rec, "aim")));
        rec["tags_num"] = json!(py_int(vget(p, "num")));
    }
    let mut used: BTreeSet<String> = BTreeSet::new();
    for src in [vget(&rec, "used"), vget(p, "used")] {
        if let Some(a) = src.as_array() {
            used.extend(a.iter().map(vstr));
        }
    }
    rec["used"] = json!(used.into_iter().collect::<Vec<_>>());
    reg[&sess] = rec;
    super::githolder::on_touch(&reg, &sess);
    let _ = save_json(Path::new(&sp), &reg);
    Ok(())
}

/// ' (chat: <address>)' for a session whose chat address is known, else ''.
pub fn chat_link(name: &str) -> String {
    let reg = load_json(Path::new(&sessions_path()), json!({}));
    let rec = vget(&reg, name);
    if valid_link(vget(rec, "link").as_str()) {
        format!(" (chat: {})", vstr(&rec["link"]))
    } else if truthy(vget(rec, "host_session_id")) {
        let host = vtext(vget(rec, "host"));
        format!(" (host: {} session {})", if host.is_empty() { "agent" } else { &host }, vstr(&rec["host_session_id"]))
    } else {
        String::new()
    }
}

pub fn _link_cancelled(ans: Option<&str>) -> bool {
    match ans {
        Some(a) => matches!(a.trim().to_lowercase().as_str(), "n" | "no" | "cancel" | "skip"),
        None => false,
    }
}

pub fn valid_link(link: Option<&str>) -> bool {
    match link {
        Some(l) if !l.is_empty() => regex::Regex::new(r"^https?://\S+$").unwrap().is_match(l.trim()),
        _ => false,
    }
}

/// Keep a chat's address in its session record; storing a web URL from a manual chat also clears any stale auto-shell host metadata.
pub fn store_chat_link(name: &str, address: &str) -> Result<(), String> {
    let _lock = state_lock("store_chat_link")?;
    let sp = sessions_path();
    let mut reg = load_json(Path::new(&sp), json!({}));
    if has(&reg, name) {
        reg[name]["link"] = json!(address.trim());
        reg[name]["link_asked"] = json!(true);
        if valid_link(Some(address)) && !agent_mode() {
            vpop(&mut reg[name], "host");
            vpop(&mut reg[name], "host_session_id");
        }
        let _ = save_json(Path::new(&sp), &reg);
    }
    Ok(())
}

/// At a terminal, until it is known: ask for this chat's address, so other chats can point the user back to it.
pub fn ask_chat_link(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Ok(());
    }
    let reg = load_json(Path::new(&sessions_path()), json!({}));
    let rec = vget(&reg, name).clone();
    // Comment (decision): a refused session was never opened in this folder, so never prompt for its chat link
    if !rec.is_object() {
        return Ok(());
    }
    // Comment (decision): a chat a host app runs (Claude Code, OpenCode) has no web page to paste, and its host session id already names it in listings, so the user running that chat's script at the terminal is not asked
    if valid_link(vget(&rec, "link").as_str()) || truthy(vget(&rec, "link_skipped")) || truthy(vget(&rec, "host_session_id")) {
        return Ok(());
    }
    let mut ans = ask_console(&format!("\nThis chat (session {}) needs its URL.\n  What this is: the URL is just a piece of text, the web page link of this chat. The harness only stores it on this machine so other chats can point you back to this page if you lose it. Nothing is opened or sent anywhere.\nPaste the URL from the browser's address bar, or type n to skip (you can add it later with @CHAT_LINK <URL>): ", name), false);
    let mut tries = 1;
    while ans.is_some() && !_link_cancelled(ans.as_deref()) && !valid_link(ans.as_deref()) && tries < 5 {
        ans = ask_console("  That is not a URL (it starts with http). Paste it again, or type n to skip: ", false);
        tries += 1;
    }
    let Some(a) = ans else { return Ok(()) };
    if _link_cancelled(Some(&a)) {
        {
            let _lock = state_lock("ask_chat_link")?;
            let sp = sessions_path();
            let mut reg = load_json(Path::new(&sp), json!({}));
            if has(&reg, name) {
                reg[name]["link_skipped"] = json!(true);
                let _ = save_json(Path::new(&sp), &reg);
            }
        }
        println!("  [SKIPPED] no URL was saved and this chat will not be asked again; add one any time with @CHAT_LINK <URL>");
        return Ok(());
    }
    if !valid_link(Some(&a)) {
        println!("  [NOT SAVED] no web address was given; you will be asked again on the next script, or use @CHAT_LINK <address>");
        return Ok(());
    }
    store_chat_link(name, &a)
}

/// @CHAT_LINK [<address>]: ask the user at the terminal for this chat's address (or set it when given), replacing any old address on file.
pub fn set_chat_link(name: &str, address: Option<String>) -> Result<(), String> {
    let reg = load_json(Path::new(&sessions_path()), json!({}));
    let rec = vget(&reg, name);
    let old = if valid_link(vget(rec, "link").as_str()) { vstr(&rec["link"]) } else { String::new() };
    println!("\n=== CHAT LINK ===");
    let mut address = address;
    if address.as_deref().unwrap_or("").is_empty() {
        println!("  current: {}", if old.is_empty() { "none" } else { &old });
        address = ask_console(&format!("\nPaste the new URL{}, or type n to cancel. (The URL is just a piece of text: the web page link of this chat, kept on this machine so you can find the page again.): ", if !old.is_empty() { " (Enter keeps the current one)" } else { "" }), false);
        if _link_cancelled(address.as_deref()) {
            println!("  [CANCELLED] nothing changed");
            return Ok(());
        }
        let Some(a) = address.clone() else {
            println!("  -> at a terminal, bare @CHAT_LINK asks the user directly; without one, send @CHAT_LINK <address>");
            return Ok(());
        };
        if !old.is_empty() && a.trim().is_empty() {
            println!("  kept as it was");
            return Ok(());
        }
        let mut tries = 1;
        while address.is_some() && !valid_link(address.as_deref()) && tries < 5 {
            address = ask_console("  That is not a URL (it starts with http). Paste it again, or type n to cancel: ", false);
            if _link_cancelled(address.as_deref()) {
                println!("  [CANCELLED] nothing changed");
                return Ok(());
            }
            if !old.is_empty() && address.as_deref().map(|a| a.trim().is_empty()).unwrap_or(false) {
                println!("  kept as it was");
                return Ok(());
            }
            tries += 1;
        }
        if address.as_deref().unwrap_or("").is_empty() || !valid_link(address.as_deref()) {
            println!("  [NOT SAVED] no web address was given. Nothing changed.");
            return Ok(());
        }
    }
    let address = address.unwrap_or_default();
    if !valid_link(Some(&address)) {
        println!("  [CHAT LINK REFUSED] that is not a web address (it starts with http). Nothing changed.");
        return Ok(());
    }
    store_chat_link(name, &address)?;
    let a = address.trim();
    println!("  [CHAT LINK] {} -> {}{}", name, a, if !old.is_empty() && old != a { format!("  (was {old})") } else { String::new() });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links() {
        assert!(valid_link(Some(" https://claude.ai/chat/x ")));
        assert!(!valid_link(Some("claude.ai/chat")));
        assert!(!valid_link(Some("https://a b")));
        assert!(!valid_link(None));
        assert!(_link_cancelled(Some(" No ")));
        assert!(!_link_cancelled(None));
    }

    #[test]
    fn owned_by_me() {
        assert!(session_owned_by_me(&json!({"owner": "A@x"}), Some("a@X")));
        assert!(!session_owned_by_me(&json!({"owner": "b"}), Some("a")));
        assert!(session_owned_by_me(&json!({}), Some("a")));
        assert!(session_owned_by_me(&json!(3), Some("a")));
    }

    #[test]
    fn worktree_porcelain_skips_bare_and_prunable() {
        let raw = "worktree /p/main\nHEAD aaa\nbranch refs/heads/main\n\nworktree /p/gone\nHEAD bbb\nprunable gitdir file points to non-existent location\n\nworktree /p/bare\nbare\n\nworktree /p/wt1\nHEAD ccc\nbranch refs/heads/feat\n";
        assert_eq!(worktree_folders_from_porcelain(raw), vec!["/p/main", "/p/wt1"]);
    }

    #[test]
    fn check_other_worktrees_finds_unclaimed_ignores_claimed_and_reports_unreadable_in_plain_words() {
        let base = std::env::temp_dir().join(format!("harness_other_wt_{}", crate::engine::r3::util::uuid4_hex()));
        let main_wt = base.join("main");
        let other_wt = base.join("wt1");
        let bad_wt = base.join("wt_bad");
        let wt1_git = main_wt.join(".git/worktrees/wt1");
        let bad_git = main_wt.join(".git/worktrees/wt_bad");
        std::fs::create_dir_all(wt1_git.join(crate::storage::STATE_DIR)).unwrap();
        std::fs::create_dir_all(bad_git.join(crate::storage::STATE_DIR).join("sessions.json")).unwrap();
        std::fs::create_dir_all(&other_wt).unwrap();
        std::fs::create_dir_all(&bad_wt).unwrap();
        std::fs::write(other_wt.join(".git"), format!("gitdir: {}\n", wt1_git.display())).unwrap();
        std::fs::write(bad_wt.join(".git"), format!("gitdir: {}\n", bad_git.display())).unwrap();
        std::fs::write(
            wt1_git.join(crate::storage::STATE_DIR).join("sessions.json"),
            serde_json::to_string(&json!({
                "pla-safety-qa": {"unclaimed": true, "aim": "review pla server safety"},
                "already-taken": {"unclaimed": false, "aim": "claimed here"}
            }))
            .unwrap(),
        )
        .unwrap();

        let folders = vec![
            main_wt.to_string_lossy().into_owned(),
            other_wt.to_string_lossy().into_owned(),
            bad_wt.to_string_lossy().into_owned(),
        ];
        let (found, unread) = check_other_worktrees(&folders, &main_wt.to_string_lossy(), "pla-safety-qa");
        assert_eq!(found, Some((other_wt.to_string_lossy().into_owned(), "review pla server safety".to_string())));
        assert_eq!(unread.len(), 1);
        assert_eq!(unread[0].0, bad_wt.to_string_lossy().into_owned());
        assert!(!unread[0].1.contains("OSError"), "{}", unread[0].1);

        let lines = other_worktree_refusal_lines("pla-safety-qa", &other_wt.to_string_lossy(), "review pla server safety").join("\n");
        assert!(lines.contains("[SESSION REFUSED]") && lines.contains("pla-safety-qa") && lines.contains("review pla server safety"), "{lines}");
        assert!(lines.contains(&other_wt.to_string_lossy().into_owned()) && lines.contains("open ") && lines.contains("@WORKSPACE "), "{lines}");

        let note = other_worktree_unreadable_line("pla-safety-qa", &unread[0].0, &unread[0].1);
        assert!(note.contains(&bad_wt.to_string_lossy().into_owned()) && !note.contains("OSError"), "{note}");

        let (claimed_other, _) = check_other_worktrees(&folders, &main_wt.to_string_lossy(), "already-taken");
        assert_eq!(claimed_other, None, "a claimed session in another worktree is not treated as UNCLAIMED");

        let (unknown, _) = check_other_worktrees(&folders, &main_wt.to_string_lossy(), "brand-new");
        assert_eq!(unknown, None);

        let perm = plain_io_reason(&std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied"));
        assert!(perm.contains("permission denied") && !perm.contains("OSError"), "{perm}");

        let _ = std::fs::remove_dir_all(&base);
    }
}
