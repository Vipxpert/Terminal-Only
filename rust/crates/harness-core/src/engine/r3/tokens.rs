// /port-r2/rust/crates/harness-core/src/engine/r3/tokens.rs
// harness.py 17431-17537: the token counter of copied output (per account@machine bucket and per session), and lock_holders.

use super::stubs::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use serde_json::{json, Map, Value};
use std::path::Path;

pub fn tokens_path() -> String {
    join(&[&g(&WORKSPACE_NOTES_DIR), "tokens.json"])
}

/// Heuristic token count (~4 chars/token) for harness output sent to the AI.
pub fn estimate_tokens(text: &str) -> i64 {
    if text.is_empty() { 0 } else { ((clen(text) as i64 + 3) / 4).max(1) }
}

// Comment (workaround): Git Credential Manager lists a token (PAT) sign-in under the placeholder name 'Personal Access Token', which is not a GitHub login, so it is never used as the account in a token bucket's label
pub const TOKEN_PLACEHOLDER_ACCOUNTS: &[&str] = &["personal access token"];

/// The signed-in account names without Credential Manager's placeholder for token sign-ins.
pub fn usable_accounts(accounts: &[String]) -> Vec<String> {
    accounts.iter().filter(|a| !TOKEN_PLACEHOLDER_ACCOUNTS.contains(&a.trim().to_lowercase().as_str())).cloned().collect()
}

/// This machine's name, as Python's socket.gethostname().
// Comment (workaround): std has no gethostname; the hostname file stands in on POSIX
fn hostname() -> String {
    std::fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()).unwrap_or_default()
}

/// '<github_account>@<machine>' so uploaded token totals stay separated per preferred GitHub account + machine pair.
pub fn token_bucket_key() -> String {
    let mut acct = String::new();
    if g(&MODE) == "git" {
        let info = remote_login_info();
        if truthy(vget(&info, "scheme")) && truthy(vget(&info, "host")) {
            acct = run_git(&["config", "--get", &format!("credential.{}://{}.username", vtext(&info["scheme"]), vtext(&info["host"]))]).1.trim().to_string();
            if acct.is_empty() {
                let accts = usable_accounts(&known_accounts(&vtext(&info["host"])).0);
                if accts.len() == 1 {
                    acct = accts[0].clone();
                }
            }
        }
        if acct.is_empty() {
            acct = run_git(&["config", "--get", "user.name"]).1.trim().to_string();
        }
    }
    let first = |ks: &[&str]| ks.iter().filter_map(|k| env(k)).find(|v| !v.is_empty());
    if acct.is_empty() {
        acct = first(&["USERNAME", "USER"]).unwrap_or_else(|| "local".into());
    }
    let host = first(&["COMPUTERNAME", "HOSTNAME"]).unwrap_or_else(|| { let h = hostname(); if h.is_empty() { "local".into() } else { h } });
    format!("{acct}@{}", host.trim())
}

fn counts(v: &Value) -> Map<String, Value> {
    let mut m = Map::new();
    for k in ["tokens", "pastes", "chars", "last_tok", "last_chars"] {
        m.insert(k.into(), json!(py_int(vget(v, k))));
    }
    m
}

pub fn _normalize_tokens_doc(data: &Value) -> Value {
    if !data.is_object() {
        return json!({"buckets": {}});
    }
    let mut buckets = Map::new();
    if let Some(raw) = vget(data, "buckets").as_object() {
        for (bkey, bval) in raw {
            if !bval.is_object() {
                continue;
            }
            let (acct, mach) = bkey.split_once('@').map(|(a, m)| (a.to_string(), m.to_string())).unwrap_or((bkey.clone(), String::new()));
            let mut sessions = Map::new();
            if let Some(rs) = vget(bval, "sessions").as_object() {
                for (sk, sv) in rs {
                    if sv.is_object() {
                        sessions.insert(sk.clone(), Value::Object(counts(sv)));
                    }
                }
            }
            let mut entry = Map::new();
            entry.insert("account".into(), json!(if truthy(vget(bval, "account")) { py_str(&bval["account"]) } else if !acct.is_empty() { acct } else { "local".into() }));
            entry.insert("machine".into(), json!(if truthy(vget(bval, "machine")) { py_str(&bval["machine"]) } else if !mach.is_empty() { mach } else { "local".into() }));
            entry.extend(counts(bval));
            entry.insert("sessions".into(), Value::Object(sessions));
            if truthy(vget(bval, "last_session")) {
                entry.insert("last_session".into(), json!(py_str(&bval["last_session"])));
            }
            buckets.insert(bkey.clone(), Value::Object(entry));
        }
    }
    if buckets.is_empty() && ["tokens", "pastes", "chars"].iter().any(|k| py_int(vget(data, k)) > 0) {
        let mut e = Map::new();
        e.insert("account".into(), json!("legacy"));
        e.insert("machine".into(), json!("local"));
        e.extend(counts(data));
        e.insert("sessions".into(), json!({}));
        buckets.insert("legacy@local".into(), Value::Object(e));
    }
    json!({"buckets": buckets})
}

fn add(v: &mut Value, k: &str, n: i64) {
    v[k] = json!(py_int(vget(v, k)) + n);
}

/// Accumulate estimated tokens in .llm_harness/tokens.json under <account>@<machine> and per session; a replay replaces the previous paste's count. -> (this_tok, session_tok, bucket_tok, project_tok, project_pastes, bucket_key, session).
pub fn record_copied_tokens(text: &str, replay: bool, bucket_key: Option<&str>, session: Option<&str>) -> (i64, i64, i64, i64, i64, String, String) {
    let tok = estimate_tokens(text);
    let bkey = bucket_key.map(|s| s.to_string()).filter(|s| !s.is_empty()).unwrap_or_else(token_bucket_key);
    let sess = session.map(|s| s.to_string()).filter(|s| !s.is_empty()).or_else(|| CURRENT_SESSION.lock().unwrap().clone().filter(|s| !s.is_empty())).unwrap_or_else(|| "default".into());
    if !isdir(".git") && !isdir(&g(&WORKSPACE_NOTES_DIR)) {
        return (tok, tok, tok, tok, 1, bkey, sess);
    }
    // Comment (workaround): Python's state_lock raised here; the counter is a convenience, so a lock that cannot be had leaves it as it was and reports this paste alone
    let Ok(_lock) = state_lock("record_copied_tokens") else { return (tok, tok, tok, tok, 1, bkey, sess) };
    let mut doc = _normalize_tokens_doc(&load_json(Path::new(&tokens_path()), json!({"buckets": {}})));
    let (acct, mach) = bkey.split_once('@').map(|(a, m)| (a.to_string(), m.to_string())).unwrap_or((bkey.clone(), String::new()));
    let n = clen(text) as i64;
    if doc["buckets"].get(&bkey).is_none() {
        doc["buckets"][&bkey] = json!({"account": if acct.is_empty() { "local".to_string() } else { acct }, "machine": if mach.is_empty() { "local".to_string() } else { mach }, "tokens": 0, "pastes": 0, "chars": 0, "last_tok": 0, "last_chars": 0, "sessions": {}});
    }
    if doc["buckets"][&bkey]["sessions"].get(&sess).is_none() {
        doc["buckets"][&bkey]["sessions"][&sess] = json!({"tokens": 0, "pastes": 0, "chars": 0, "last_tok": 0, "last_chars": 0});
    }
    if tok > 0 {
        let b = &mut doc["buckets"][&bkey];
        let s_pastes = py_int(&b["sessions"][&sess]["pastes"]);
        if replay && s_pastes > 0 {
            let prev_tok = py_int(&b["sessions"][&sess]["last_tok"]);
            let prev_chars = py_int(&b["sessions"][&sess]["last_chars"]);
            for (obj, ktok, kch) in [("s", "tokens", "chars"), ("b", "tokens", "chars")] {
                let target = if obj == "s" { &mut b["sessions"][&sess] } else { &mut *b };
                target[ktok] = json!((py_int(&target[ktok]) - prev_tok).max(0) + tok);
                target[kch] = json!((py_int(&target[kch]) - prev_chars).max(0) + n);
            }
        } else {
            for obj in ["s", "b"] {
                let target = if obj == "s" { &mut b["sessions"][&sess] } else { &mut *b };
                add(target, "tokens", tok);
                add(target, "pastes", 1);
                add(target, "chars", n);
            }
        }
        for obj in ["s", "b"] {
            let target = if obj == "s" { &mut b["sessions"][&sess] } else { &mut *b };
            target["last_tok"] = json!(tok);
            target["last_chars"] = json!(n);
        }
        b["last_session"] = json!(sess);
        makedirs(&g(&WORKSPACE_NOTES_DIR));
        let _ = save_json(Path::new(&tokens_path()), &doc);
    }
    let b = &doc["buckets"][&bkey];
    let sess_tok = py_int(&b["sessions"][&sess]["tokens"]).max(tok);
    let bucket_tok = py_int(&b["tokens"]).max(tok);
    let all: Vec<&Value> = doc["buckets"].as_object().map(|o| o.values().collect()).unwrap_or_default();
    let proj_tok = all.iter().map(|v| py_int(&v["tokens"])).sum::<i64>().max(tok);
    let proj_pastes = all.iter().map(|v| py_int(&v["pastes"])).sum::<i64>().max(1);
    (tok, sess_tok, bucket_tok, proj_tok, proj_pastes, bkey, sess)
}

/// Names of processes whose working folder is inside this folder (Python needed the optional psutil package); [] when it is missing.
// Comment (workaround): no psutil in Rust and no crate may be added, so this is Python's psutil-missing path: nothing is reported
pub fn lock_holders(folder: &str) -> Vec<String> {
    let _ = folder;
    vec![]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_bits() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("abc"), 1);
        assert_eq!(estimate_tokens("abcdefghi"), 3);
        assert_eq!(usable_accounts(&["Personal Access Token ".into(), "octo".into()]), vec!["octo"]);
        let d = _normalize_tokens_doc(&json!({"tokens": 5, "pastes": 1}));
        assert_eq!(d["buckets"]["legacy@local"]["tokens"], 5);
        let d = _normalize_tokens_doc(&json!({"buckets": {"me@pc": {"tokens": 3, "sessions": {"s": {"pastes": 2}, "bad": 1}}}}));
        assert_eq!(d["buckets"]["me@pc"]["account"], "me");
        assert_eq!(d["buckets"]["me@pc"]["machine"], "pc");
        assert_eq!(d["buckets"]["me@pc"]["sessions"]["s"]["pastes"], 2);
        assert!(d["buckets"]["me@pc"]["sessions"].get("bad").is_none());
        assert!(lock_holders(".").is_empty());
    }
}
