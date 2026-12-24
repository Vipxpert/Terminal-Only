// /llm_harness/rust/crates/harness-desk/src/trust.rs
//! Native Rust `--trust` checkpoint lifecycle and `--trust review` engine (M7a):
//! creates isolated `trust/<session>-<ts>` checkpoint branches, lists checkpoint commits,
//! and applies `k` (keep/merge), `c` (keep + continue), `d` (discard preserving backup branch),
//! and `r <n>` (rollback to commit n with backup branch).

use harness_core::hunk::write_atomic;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustRecord {
    pub session: String,
    pub branch: String,
    pub base_branch: String,
    pub base_sha: String,
    #[serde(default)]
    pub sandbox: Option<String>,
    pub started_at: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustStore {
    pub active: Option<TrustRecord>,
}

pub fn trust_store_path(ws: &Path) -> PathBuf {
    harness_core::storage::own_state_dir(ws).join("trust_rs.json")
}

fn home_trust_path() -> Option<PathBuf> {
    if let Some(custom) = std::env::var_os("LLM_HARNESS_HOME") {
        return Some(PathBuf::from(custom).join("trust.json"));
    }
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|h| PathBuf::from(h).join(".llm_harness").join("trust.json"))
}

fn norm_trust_ws_key(ws: &Path) -> String {
    let raw = ws.to_string_lossy().replace('/', "\\");
    raw.trim_end_matches('\\').to_ascii_lowercase()
}

fn load_home_trust_record(ws: &Path) -> Option<TrustRecord> {
    let tr_path = home_trust_path()?;
    let raw = fs::read_to_string(&tr_path).ok()?;
    let serde_json::Value::Object(map) = serde_json::from_str(&raw).ok()? else {
        return None;
    };
    let target = norm_trust_ws_key(ws);
    for (k, val) in map {
        if norm_trust_ws_key(Path::new(&k)) != target {
            continue;
        }
        let until_expired = val
            .get("until")
            .and_then(|u| u.as_f64())
            .map(|u| {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs_f64())
                    .unwrap_or(0.0);
                u > 0.0 && u < now
            })
            .unwrap_or(false);
        let Some(cp) = val.get("checkpoint").and_then(|c| c.as_object()) else {
            continue;
        };
        let branch = cp
            .get("branch")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if branch.is_empty() || (branch.is_empty() && until_expired) {
            continue;
        }
        let session = val
            .get("session")
            .and_then(|x| x.as_str())
            .unwrap_or("trusted")
            .to_string();
        let base_branch = cp
            .get("base_branch")
            .and_then(|x| x.as_str())
            .unwrap_or("main")
            .to_string();
        let base_sha: String = cp
            .get("base_sha")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .chars()
            .take(12)
            .collect();
        let sandbox = val
            .get("sandbox")
            .and_then(|sb| {
                sb.as_str().map(|s| s.to_string()).or_else(|| {
                    sb.get("image")
                        .and_then(|i| i.as_str())
                        .map(|s| s.to_string())
                })
            })
            .filter(|s| !s.is_empty());
        let started_at = cp
            .get("since")
            .or_else(|| val.get("since"))
            .and_then(|x| x.as_f64())
            .unwrap_or(0.0) as u64;
        return Some(TrustRecord {
            session,
            branch,
            base_branch,
            base_sha,
            sandbox,
            started_at,
        });
    }
    None
}

fn sync_home_trust_record(ws: &Path, active: Option<&TrustRecord>) {
    // Comment (invariant): never touch the user's global ~/.llm_harness/trust.json for ephemeral std::env::temp_dir() test workspaces unless LLM_HARNESS_HOME is explicitly isolated.
    if std::env::var_os("LLM_HARNESS_HOME").is_none() && ws.starts_with(std::env::temp_dir()) {
        return;
    }
    let Some(tr_path) = home_trust_path() else {
        return;
    };
    if !tr_path.is_file() {
        return;
    }
    let Ok(raw) = fs::read_to_string(&tr_path) else {
        return;
    };
    let Ok(serde_json::Value::Object(mut map)) = serde_json::from_str(&raw) else {
        return;
    };
    let target = norm_trust_ws_key(ws);
    let existing_key = map
        .keys()
        .find(|k| norm_trust_ws_key(Path::new(k)) == target)
        .cloned();
    match active {
        None => {
            if let Some(k) = existing_key {
                map.remove(&k);
                if let Ok(txt) = serde_json::to_string_pretty(&serde_json::Value::Object(map)) {
                    let _ = write_atomic(&tr_path, txt.as_bytes());
                }
            }
        }
        Some(rec) => {
            let key = existing_key.unwrap_or(target);
            let mut entry = map
                .remove(&key)
                .and_then(|v| match v {
                    serde_json::Value::Object(o) => Some(o),
                    _ => None,
                })
                .unwrap_or_default();
            if entry.get("session").and_then(|s| s.as_str()) != Some(rec.session.as_str()) {
                entry.remove("host");
                entry.remove("host_session_id");
            }
            entry.insert("session".to_string(), serde_json::json!(rec.session));
            // Comment (invariant): the engine trusts only the host chat named here, so trust switched on without it (from the web page) applied to no chat
            if let Some((host, id)) = host_chat(ws, &rec.session) {
                entry.insert("host".to_string(), serde_json::json!(host));
                entry.insert("host_session_id".to_string(), serde_json::json!(id));
            }
            entry.insert("since".to_string(), serde_json::json!(rec.started_at as f64));
            entry.insert("until".to_string(), serde_json::Value::Null);
            if let Some(ref sb) = rec.sandbox {
                entry.insert("sandbox".to_string(), serde_json::json!({ "image": sb }));
            }
            entry.insert(
                "checkpoint".to_string(),
                serde_json::json!({
                    "branch": rec.branch,
                    "base_branch": rec.base_branch,
                    "base_sha": rec.base_sha,
                    "since": rec.started_at as f64,
                }),
            );
            map.insert(key, serde_json::Value::Object(entry));
            if let Ok(txt) = serde_json::to_string_pretty(&serde_json::Value::Object(map)) {
                let _ = write_atomic(&tr_path, txt.as_bytes());
            }
        }
    }
}

impl TrustStore {
    pub fn load(ws: &Path) -> Self {
        let local: Self = fs::read_to_string(trust_store_path(ws))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if local.active.is_some() {
            return local;
        }
        Self {
            active: load_home_trust_record(ws),
        }
    }

    pub fn save(&self, ws: &Path) -> Result<(), String> {
        let path = trust_store_path(ws);
        if let Some(parent) = path.parent() {
            harness_core::storage::make_dirs(parent).map_err(|e| format!("create trust dir failed: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("serialize trust store failed: {e}"))?;
        write_atomic(&path, json.as_bytes())?;
        sync_home_trust_record(ws, self.active.as_ref());
        Ok(())
    }
}

fn run_git(ws: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(ws)
        .output()
        .map_err(|e| format!("failed to run git {}: {e}", args.join(" ")))?;
    if !out.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The app and the app's own chat id a session last ran from, as the session list records them.
fn host_chat(ws: &Path, session: &str) -> Option<(String, String)> {
    let raw = fs::read_to_string(harness_core::storage::own_state_dir(ws).join("sessions.json")).ok()?;
    let doc: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let rec = doc.get(session)?;
    let text = |k: &str| rec.get(k).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string);
    Some((text("host").unwrap_or_else(|| "agent".into()), text("host_session_id")?))
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Start trusted checkpoint mode for `session` on a fresh `trust/<session>-<ts>` branch.
pub fn start_trust(
    ws: &Path,
    session: &str,
    sandbox: Option<String>,
) -> Result<TrustRecord, String> {
    let sess = session.trim();
    if sess.is_empty() {
        return Err("trust requires a session name".to_string());
    }
    let base_branch = run_git(ws, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    let base_sha = run_git(ws, &["rev-parse", "--short", "HEAD"])?;
    let ts = now_secs();
    let branch = format!("trust/{sess}-{ts}");
    run_git(ws, &["checkout", "-b", &branch])?;
    let rec = TrustRecord {
        session: sess.to_string(),
        branch,
        base_branch,
        base_sha,
        sandbox,
        started_at: ts,
    };
    let mut store = TrustStore::load(ws);
    store.active = Some(rec.clone());
    store.save(ws)?;
    Ok(rec)
}

/// Stop trusted mode without discarding commits on the current branch.
pub fn stop_trust(ws: &Path) -> Result<String, String> {
    let mut store = TrustStore::load(ws);
    let prev = store.active.take();
    store.save(ws)?;
    match prev {
        Some(r) => Ok(format!("trust off for '{}' (branch {})", r.session, r.branch)),
        None => Ok("trust was already off".to_string()),
    }
}

/// List commits created on the checkpoint branch since `base_sha` (oldest-first 1-based).
pub fn list_checkpoint_commits(ws: &Path, base_sha: &str) -> Result<Vec<(String, String)>, String> {
    let range = format!("{base_sha}..HEAD");
    let raw = run_git(ws, &["log", "--reverse", "--oneline", &range])?;
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.splitn(2, ' ');
        let sha = parts.next().unwrap_or("").to_string();
        let msg = parts.next().unwrap_or("").to_string();
        out.push((sha, msg));
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewAction {
    Keep,
    Continue,
    Discard,
    Rollback(usize),
    Quit,
}

/// Apply a `--trust review` action (`k`, `c`, `d`, `r <n>`, `q`) to the active checkpoint.
pub fn apply_review_action(ws: &Path, action: ReviewAction) -> Result<String, String> {
    let mut store = TrustStore::load(ws);
    let Some(rec) = store.active.clone() else {
        return Err("no active trust checkpoint to review".to_string());
    };
    let res = match action {
        ReviewAction::Quit => Ok("review cancelled; checkpoint unchanged".to_string()),
        ReviewAction::Keep => {
            run_git(ws, &["checkout", &rec.base_branch])?;
            run_git(ws, &["merge", "--no-edit", &rec.branch])?;
            let _ = run_git(ws, &["branch", "-d", &rec.branch]);
            store.active = None;
            store.save(ws)?;
            Ok(format!("KEPT: {} merged into {} and branch deleted", rec.branch, rec.base_branch))
        }
        ReviewAction::Continue => {
            run_git(ws, &["checkout", &rec.base_branch])?;
            run_git(ws, &["merge", "--no-edit", &rec.branch])?;
            let _ = run_git(ws, &["branch", "-d", &rec.branch]);
            let next = start_trust(ws, &rec.session, rec.sandbox.clone())?;
            Ok(format!(
                "KEPT & CONTINUING: {} merged into {}; new checkpoint {}",
                rec.branch, rec.base_branch, next.branch
            ))
        }
        ReviewAction::Discard => {
            run_git(ws, &["checkout", &rec.base_branch])?;
            store.active = None;
            store.save(ws)?;
            Ok(format!(
                "DISCARDED: back on {} (checkpoint kept on backup branch {})",
                rec.base_branch, rec.branch
            ))
        }
        ReviewAction::Rollback(n) => {
            let commits = list_checkpoint_commits(ws, &rec.base_sha)?;
            let target_sha = if n == 0 {
                rec.base_sha.clone()
            } else {
                commits
                    .get(n - 1)
                    .map(|(sha, _)| sha.clone())
                    .ok_or_else(|| format!("commit #{n} out of range (0..={})", commits.len()))?
            };
            let backup = format!("trust/backup-{}-{}", rec.session, now_secs());
            run_git(ws, &["branch", &backup])?;
            run_git(ws, &["reset", "--hard", &target_sha])?;
            Ok(format!(
                "ROLLED BACK {} to {} (later commits preserved on {})",
                rec.branch, target_sha, backup
            ))
        }
    };
    if let Ok(ref msg) = res {
        // Comment (invariant): emit --trust review completion to desk_done.jsonl so @WAIT_MSG inbox
        // and @DESK --wait listeners wake automatically when the user answers k/c/d/r.
        let approved = !matches!(action, ReviewAction::Discard | ReviewAction::Quit);
        if matches!(action, ReviewAction::Keep | ReviewAction::Continue | ReviewAction::Discard) {
            crate::queue::clear_review_items(ws, approved);
        }
        let _ = crate::queue::append_desk_done(
            ws,
            Some(&rec.session),
            "trust-review",
            &format!("--trust review ({msg})"),
            approved,
            0,
        );
    }
    res
}

/// Interactive `--trust review` loop over arbitrary I/O streams (unit-testable without a TTY).
pub fn run_trust_review_with_io<R: BufRead, W: Write>(
    ws: &Path,
    input: &mut R,
    out: &mut W,
) -> Result<String, String> {
    let store = TrustStore::load(ws);
    let Some(rec) = store.active else {
        writeln!(out, "No active trust checkpoint.").map_err(|e| e.to_string())?;
        return Ok("no active trust checkpoint".to_string());
    };
    let commits = list_checkpoint_commits(ws, &rec.base_sha)?;
    writeln!(
        out,
        "CHECKPOINT {} (base: {} @ {}):",
        rec.branch, rec.base_branch, rec.base_sha
    )
    .map_err(|e| e.to_string())?;
    for (idx, (sha, msg)) in commits.iter().enumerate() {
        writeln!(out, "  {}) {} {}", idx + 1, sha, msg).map_err(|e| e.to_string())?;
    }
    writeln!(out, "  0) start ({})", rec.base_sha).map_err(|e| e.to_string())?;
    writeln!(out, "choose: k (keep) | c (keep+continue) | d (discard) | r <n> (rollback) | q (quit)")
        .map_err(|e| e.to_string())?;
    write!(out, "choose: ").map_err(|e| e.to_string())?;
    out.flush().map_err(|e| e.to_string())?;

    let mut line = String::new();
    let _ = input.read_line(&mut line).map_err(|e| e.to_string())?;
    let trimmed = line.trim();
    let action = if trimmed.eq_ignore_ascii_case("k") {
        ReviewAction::Keep
    } else if trimmed.eq_ignore_ascii_case("c") {
        ReviewAction::Continue
    } else if trimmed.eq_ignore_ascii_case("d") {
        ReviewAction::Discard
    } else if trimmed.eq_ignore_ascii_case("q") || trimmed.is_empty() {
        ReviewAction::Quit
    } else if let Some(num) = trimmed.strip_prefix('r').or_else(|| trimmed.strip_prefix('R')) {
        let n: usize = num
            .trim()
            .parse()
            .map_err(|_| format!("invalid rollback index '{trimmed}'"))?;
        ReviewAction::Rollback(n)
    } else {
        return Err(format!("unknown review choice '{trimmed}'"));
    };
    let msg = apply_review_action(ws, action)?;
    writeln!(out, "{msg}").map_err(|e| e.to_string())?;
    Ok(msg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn a_session_names_its_host_chat() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("lh_host_chat_{nanos}"));
        let store = dir.join(".git").join("llm_harness");
        fs::create_dir_all(&store).unwrap();
        fs::write(store.join("sessions.json"), r#"{"s1": {"host": "claude-code", "host_session_id": "c-1"}, "pasted": {"aim": "x"}}"#).unwrap();
        assert_eq!(host_chat(&dir, "s1"), Some(("claude-code".to_string(), "c-1".to_string())));
        assert_eq!(host_chat(&dir, "pasted"), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn queued_review_needs_an_explicit_answer() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("lh_review_ask_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        run_git(&dir, &["init"]).unwrap();
        run_git(&dir, &["config", "user.email", "t@example.com"]).unwrap();
        run_git(&dir, &["config", "user.name", "Test"]).unwrap();
        fs::write(dir.join("a.txt"), "base\n").unwrap();
        run_git(&dir, &["add", "a.txt"]).unwrap();
        run_git(&dir, &["commit", "-m", "init"]).unwrap();
        start_trust(&dir, "s1", None).unwrap();
        fs::write(dir.join("b.txt"), "feat\n").unwrap();
        run_git(&dir, &["add", "b.txt"]).unwrap();
        run_git(&dir, &["commit", "-m", "feat: add b"]).unwrap();
        crate::queue::enqueue_item(&dir, "s1", "--trust review", false).unwrap();

        for answer in ["y\n", "q\n", ""] {
            let mut out = Vec::new();
            let n = crate::queue::process_pending_desk_with_io(&dir, &mut Cursor::new(answer.as_bytes().to_vec()), &mut out, |_| {
                panic!("a review is never run as a command")
            })
            .unwrap();
            let text = String::from_utf8(out).unwrap();
            assert_eq!(n, 0, "{answer:?} settles nothing: {text}");
            assert!(text.contains("feat: add b") && text.contains("still waits"), "{text}");
            assert!(TrustStore::load(&dir).active.is_some());
            assert_eq!(crate::queue::list_pending(&dir).len(), 1);
        }

        let mut out = Vec::new();
        let n = crate::queue::process_pending_desk_with_io(&dir, &mut Cursor::new(b"k\n".to_vec()), &mut out, |_| Ok(0)).unwrap();
        assert_eq!(n, 1);
        assert!(String::from_utf8(out).unwrap().contains("KEPT:"));
        assert!(TrustStore::load(&dir).active.is_none());
        assert!(crate::queue::list_pending(&dir).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn trust_checkpoint_keep_and_discard_lifecycle() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("lh_trust_test_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        run_git(&dir, &["init"]).unwrap();
        run_git(&dir, &["config", "user.email", "t@example.com"]).unwrap();
        run_git(&dir, &["config", "user.name", "Test"]).unwrap();
        fs::write(dir.join("a.txt"), "base\n").unwrap();
        run_git(&dir, &["add", "a.txt"]).unwrap();
        run_git(&dir, &["commit", "-m", "init"]).unwrap();

        let rec = start_trust(&dir, "s1", Some("rust:1".into())).unwrap();
        assert!(rec.branch.starts_with("trust/s1-"));
        fs::write(dir.join("b.txt"), "feat\n").unwrap();
        run_git(&dir, &["add", "b.txt"]).unwrap();
        run_git(&dir, &["commit", "-m", "feat: add b"]).unwrap();

        let mut input = Cursor::new(b"k\n".to_vec());
        let mut out = Vec::new();
        let msg = run_trust_review_with_io(&dir, &mut input, &mut out).unwrap();
        assert!(msg.starts_with("KEPT:"));
        assert!(dir.join("b.txt").is_file());
        assert!(TrustStore::load(&dir).active.is_none());

        // Start a second checkpoint and discard it; base branch stays clean and backup branch remains.
        let rec2 = start_trust(&dir, "s2", None).unwrap();
        fs::write(dir.join("c.txt"), "discarded\n").unwrap();
        run_git(&dir, &["add", "c.txt"]).unwrap();
        run_git(&dir, &["commit", "-m", "wip: c"]).unwrap();
        let dmsg = apply_review_action(&dir, ReviewAction::Discard).unwrap();
        assert!(dmsg.starts_with("DISCARDED:") && dmsg.contains(&rec2.branch));
        assert!(!dir.join("c.txt").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
