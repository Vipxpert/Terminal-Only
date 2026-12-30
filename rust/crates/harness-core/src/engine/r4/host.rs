// /llm_harness/rust/crates/harness-core/src/engine/r4/host.rs
//! harness.py L19908-20253: the host's project settings trimmed for a Terminal-Only project (HOST TRIM), the --new-turn and --turn-end hook commands, and which standing rules a prompt turn already briefed.

use super::stubs::*;
use crate::engine::common::{dumps, normcase};
use crate::engine::r1::{gv, load_json, save_json, truthy, user_runs_line, HARNESS_DIR, MODE, SHARED_DIR, USER_RUNS_ROOM, WORKSPACE_NOTES_DIR};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;

fn join(a: &str, b: &str) -> String {
    Path::new(a).join(b).to_string_lossy().to_string()
}

fn dirname(p: &str) -> String {
    Path::new(p).parent().map_or(String::new(), |d| d.to_string_lossy().to_string())
}

fn abspath(p: &str) -> String {
    std::path::absolute(p).map_or(p.to_string(), |x| x.to_string_lossy().to_string())
}

fn env_set(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.is_empty())
}

/// os.path.expanduser("~")
fn home() -> String {
    env_set(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_else(|| "~".into())
}

/// open(path, encoding="utf-8").read(): universal newlines.
fn py_read(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|t| t.replace("\r\n", "\n").replace('\r', "\n"))
}

/// The text as Python's text mode writes it (\n becomes os.linesep).
fn py_text(s: &str) -> String {
    if cfg!(windows) { s.replace('\n', "\r\n") } else { s.to_string() }
}

fn panic_text(e: Box<dyn std::any::Any + Send>) -> String {
    e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default()
}

/// try: f() except Exception: pass
fn quietly<F: FnOnce()>(f: F) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
}

/// The plugins the user's Claude Code settings switch on (CLAUDE_CONFIG_DIR, else ~/.claude), those whose id has no dot, since a dot would split the settings key. -> a sorted list, empty when there is no readable settings file.
pub fn claude_plugin_ids() -> Vec<String> {
    // Comment (decision): from Claude Code's docs as relayed by the user (ChatGPT, 2026-12-09): enabledPlugins false in .claude/settings.local.json switches a plugin off for this project only, its skills, agents, hooks and MCP servers together; in a Terminal-Only project none of those can be used, since the PreToolUse hook refuses every tool but the harness call
    let cfg = env_set("CLAUDE_CONFIG_DIR").unwrap_or_else(|| join(&home(), ".claude"));
    let data = load_json(&join(&cfg, "settings.json"), json!({}));
    let Some(plugs) = data.get("enabledPlugins").and_then(Value::as_object) else { return Vec::new() };
    let mut out: Vec<String> = plugs.iter().filter(|(p, on)| **on == Value::Bool(true) && !p.contains('.')).map(|(p, _)| p.clone()).collect();
    out.sort();
    out
}

static SAFE_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]+$").unwrap());
static MCP_HEADER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^\[\s*mcp_servers\s*\.\s*"?([^".\]\s]+)"?"#).unwrap());
static MCP_TABLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[\s*mcp_servers\s*\]").unwrap());

/// The MCP server ids in the user's Codex config (CODEX_HOME, else ~/.codex), those that need no quoting. -> a sorted list, empty when there is no readable config.
// Comment (workaround): no TOML crate is allowed; the ids are read from [mcp_servers.<id>] headers and the keys of a [mcp_servers] table, where Python loads the whole file with tomllib (and returns [] for a file it cannot parse)
pub fn codex_mcp_ids() -> Vec<String> {
    let home = env_set("CODEX_HOME").unwrap_or_else(|| join(&home(), ".codex"));
    let Some(text) = py_read(&join(&home, "config.toml")) else { return Vec::new() };
    let (mut ids, mut in_table) = (BTreeSet::new(), false);
    for line in text.split('\n') {
        let t = line.trim();
        if t.starts_with('#') || t.is_empty() {
            continue;
        }
        if t.starts_with('[') {
            in_table = MCP_TABLE.is_match(t);
            if let Some(m) = MCP_HEADER.captures(t) {
                ids.insert(m[1].to_string());
            }
            continue;
        }
        if in_table {
            if let Some((k, _)) = t.split_once('=') {
                ids.insert(k.trim().split('.').next().unwrap_or("").trim().trim_matches('"').to_string());
            }
        }
    }
    ids.into_iter().filter(|s| SAFE_ID.is_match(s)).collect()
}

/// Codex's project config with the harness's marked trim block taken out (off), or put in at the end without any table the user's own lines already name. -> the new text, or None when the result would not be valid TOML or Python cannot check it.
pub fn trim_toml(text: &str, off: bool) -> Option<String> {
    let (a, b) = HOST_TRIM_MARK;
    let mut lines: Vec<String> = text.split('\n').map(String::from).collect();
    while let Some(i) = lines.iter().position(|l| l == a) {
        let j = lines[i..].iter().position(|l| l == b).map_or(lines.len() - 1, |k| i + k);
        lines.drain(i..=j);
    }
    let base = lines.join("\n").trim_matches('\n').to_string();
    let plain = || if base.is_empty() { String::new() } else { format!("{}\n", base) };
    if off {
        return Some(plain());
    }
    let head: Vec<&str> = CODEX_TOP.iter().copied().filter(|kv| !Regex::new(&format!(r"(?m)^\s*{}\s*=", regex::escape(kv.split('=').next().unwrap().trim()))).unwrap().is_match(&base)).collect();
    let mut tables: Vec<(String, String)> = CODEX_LEAN.iter().map(|k| {
        let (t, kv) = k.rsplit_once('.').unwrap();
        (t.to_string(), kv.replace('=', " = "))
    }).collect();
    tables.extend(codex_mcp_ids().into_iter().map(|s| (format!("mcp_servers.{}", s), "enabled = false".to_string())));
    let mcp_table = Regex::new(r"(?m)^\s*\[\s*mcp_servers\s*\]").unwrap();
    let mut done: Vec<(String, Vec<String>)> = Vec::new();
    for (table, kv) in tables {
        let (table, kv) = match table.strip_prefix("skills.") {
            Some(rest) => ("skills".to_string(), format!("{}.{}", rest, kv)),
            None => (table, kv),
        };
        let top = if table.starts_with("mcp_servers.") { table.clone() } else { table.split('.').next().unwrap().to_string() };
        let named = Regex::new(&format!(r"(?m)^\s*(\[\[?\s*)?{}\b", regex::escape(&top))).unwrap();
        if named.is_match(&base) || (table.starts_with("mcp_servers.") && mcp_table.is_match(&base)) {
            continue;
        }
        match done.iter_mut().find(|d| d.0 == table) {
            Some(d) => d.1.push(kv),
            None => done.push((table, vec![kv])),
        }
    }
    let mut block: Vec<String> = Vec::new();
    for (table, kvs) in &done {
        block.push(format!("[{}]", table));
        block.extend(kvs.iter().cloned());
    }
    if block.is_empty() && head.is_empty() {
        return Some(plain());
    }
    let mut parts: Vec<String> = Vec::new();
    if !head.is_empty() {
        parts.push([vec![a], head, vec![b]].concat().join("\n"));
    }
    if !base.is_empty() {
        parts.push(base.clone());
    }
    if !block.is_empty() {
        parts.push([vec![a.to_string()], block, vec![b.to_string()]].concat().join("\n"));
    }
    // Comment (workaround): no TOML crate is allowed, so the result is not parsed back as Python's tomllib check does; a config the user already broke is trimmed where Python would leave it alone
    Some(parts.join("\n\n") + "\n")
}

fn _json_at<'a>(data: &'a mut Value, dotted: &str, make: bool) -> (Option<&'a mut Map<String, Value>>, String) {
    let parts: Vec<&str> = dotted.split('.').collect();
    let last = parts[parts.len() - 1].to_string();
    let mut bx = data;
    for p in &parts[..parts.len() - 1] {
        let m = match bx {
            Value::Object(m) => m,
            _ => return (None, last),
        };
        if make && !m.contains_key(*p) {
            m.insert(p.to_string(), json!({}));
        }
        bx = match m.get_mut(*p) {
            Some(v @ Value::Object(_)) => v,
            _ => return (None, last),
        };
    }
    match bx {
        Value::Object(m) => (Some(m), last),
        _ => (None, last),
    }
}

fn _json_prune(data: &mut Value, dotted: &str) {
    let parts: Vec<&str> = dotted.split('.').collect();
    for n in (1..=parts.len()).rev() {
        if let (Some(bx), key) = _json_at(data, &parts[..n].join("."), false) {
            if bx.get(&key).map_or(false, |v| *v == json!({}) || *v == json!([])) {
                bx.remove(&key);
            }
        }
    }
}

/// Adds the spec's keys the user has not set and its list entries not there yet (or, off, removes exactly what the record says was added). -> (changed, the new record).
pub fn trim_json(data: &mut Value, spec: &Value, mine: &Value, off: bool) -> (bool, Option<Value>) {
    let mut changed = false;
    let arr = |v: Option<&Value>| v.and_then(Value::as_array).cloned().unwrap_or_default();
    if off {
        for k in arr(mine.get("keys")).iter().filter_map(Value::as_str) {
            if let (Some(bx), key) = _json_at(data, k, false) {
                if bx.remove(&key).is_some() {
                    changed = true;
                }
            }
            _json_prune(data, k);
        }
        for (path, items) in mine.get("lists").and_then(Value::as_object).cloned().unwrap_or_default() {
            if let (Some(bx), key) = _json_at(data, &path, false) {
                if let Some(Value::Array(lst)) = bx.get_mut(&key) {
                    for it in items.as_array().cloned().unwrap_or_default() {
                        if let Some(i) = lst.iter().position(|x| *x == it) {
                            lst.remove(i);
                            changed = true;
                        }
                    }
                }
            }
            _json_prune(data, &path);
        }
        return (changed, None);
    }
    let mut keys: Vec<String> = arr(mine.get("keys")).iter().filter_map(Value::as_str).map(String::from).collect();
    let mut lists: Map<String, Value> = mine.get("lists").and_then(Value::as_object).cloned().unwrap_or_default();
    let spec_keys = spec.get("keys").and_then(Value::as_object).cloned().unwrap_or_default();
    let spec_lists = spec.get("lists").and_then(Value::as_object).cloned().unwrap_or_default();
    for (k, v) in &spec_keys {
        if let (Some(bx), key) = _json_at(data, k, true) {
            if !bx.contains_key(&key) {
                bx.insert(key, v.clone());
                keys.push(k.clone());
                changed = true;
            }
        }
    }
    for (path, items) in &spec_lists {
        let (Some(bx), key) = _json_at(data, path, true) else { continue };
        let Value::Array(lst) = bx.entry(key).or_insert(json!([])) else { continue };
        for it in items.as_array().cloned().unwrap_or_default() {
            if !lst.contains(&it) {
                lst.push(it.clone());
                if let Value::Array(added) = lists.entry(path.clone()).or_insert(json!([])) {
                    added.push(it);
                }
                changed = true;
            }
        }
    }
    for path in spec_lists.keys().chain(spec_keys.keys()) {
        _json_prune(data, path);
    }
    let keys: BTreeSet<String> = keys.into_iter().collect();
    (changed, Some(json!({"keys": keys, "lists": lists})))
}

/// In a Terminal-Only project (the new-turn hook runs only there, and swarm_launch for a worker's worktree): the host's project settings keep tools and skill lists the agent cannot use here out of its context (HOST_TRIM). Only what the user has not set is added, recorded in host_trim.json (Codex: one marked block), and LLM_HARNESS_HOST_TRIM=0 takes back exactly that; a file git tracks, or one that does not parse, is left untouched. -> a line to print when something changed, else None.
pub fn host_context_trim(agent: &str, root: Option<&str>, rec_path: Option<&str>) -> Option<String> {
    let mut spec = HOST_TRIM().get(agent)?.clone();
    if agent == "claude-code" {
        let plugs = claude_plugin_ids();
        if !plugs.is_empty() {
            for p in plugs {
                spec["keys"][format!("enabledPlugins.{}", p).as_str()] = json!(false);
            }
            spec["says"] = json!(format!("{}; your plugins switched off here", spec["says"].as_str().unwrap_or("")));
        }
    }
    let root = abspath(root.filter(|r| !r.is_empty()).unwrap_or("."));
    let rec_path = rec_path.map(String::from).unwrap_or_else(|| abspath(&join(&gv(&HARNESS_DIR), "host_trim.json")));
    let mut rec = load_json(&rec_path, json!({}));
    if !rec.is_object() {
        rec = json!({});
    }
    let file = spec["file"].as_str().unwrap_or("").to_string();
    let path = join(&root, &file);
    let rkey = normcase(&path);
    let mine = rec.get(&rkey).filter(|m| truthy(m)).cloned().unwrap_or(json!({}));
    let off = std::env::var("LLM_HARNESS_HOST_TRIM").map_or(false, |v| v == "0");
    let rel = if cfg!(windows) { file.replace('\\', "/") } else { file.clone() };
    if (off && !truthy(&mine)) || (!off && mine.get("tracked").map_or(false, truthy)) {
        return None;
    }
    let mut text = String::new();
    if Path::new(&path).exists() {
        text = py_read(&path)?;
        // Comment (decision): a host file the project shares through git belongs to everyone who clones it, so the harness leaves it alone and says so once
        if !off && gv(&MODE) == "git" {
            let out = std::process::Command::new("git").args(["-C", &root, "ls-files", "--", &rel]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output();
            if out.map_or(false, |o| !String::from_utf8_lossy(&o.stdout).trim().is_empty()) {
                rec[rkey.as_str()] = json!({"tracked": true});
                save_json(&rec_path, &rec);
                return Some(format!("  HOST TRIM skipped: {} is shared through git, so the harness leaves it alone, and this host's unusable tools stay in the chat's context", rel));
            }
        }
    }
    let (changed, mine_new, new) = if spec.get("toml") == Some(&json!(true)) {
        let new = trim_toml(&text, off);
        let changed = new.as_deref().map_or(false, |n| n != text);
        (changed, if new.is_some() && !off { Some(json!({"block": true})) } else { None }, new.unwrap_or_default())
    } else {
        let mut data: Value = if text.trim().is_empty() { json!({}) } else { serde_json::from_str(&text).ok()? };
        if !data.is_object() {
            return None;
        }
        let (changed, mine_new) = trim_json(&mut data, &spec, &mine, off);
        (changed, mine_new, dumps(&data, Some(2), false) + "\n")
    };
    if off {
        if let Some(o) = rec.as_object_mut() {
            o.remove(&rkey);
        }
        save_json(&rec_path, &rec);
    }
    if !changed {
        return None;
    }
    if off && matches!(new.trim(), "" | "{}") {
        let _ = std::fs::remove_file(&path);
    } else {
        let _ = crate::storage::make_dirs(dirname(&path));
        let tmp = format!("{}.tmp", path);
        std::fs::write(&tmp, py_text(&new)).unwrap_or_else(|e| panic!("OSError: {}", e));
        std::fs::rename(&tmp, &path).unwrap_or_else(|e| panic!("OSError: {}", e));
    }
    if off {
        return Some(format!("  HOST TRIM taken back (LLM_HARNESS_HOST_TRIM=0): {} holds only the user's own settings again; this applies from the next chat started here", rel));
    }
    rec[rkey.as_str()] = mine_new.unwrap_or(Value::Null);
    save_json(&rec_path, &rec);
    // Comment (decision): a machine-local file the user never asked to share, so git ignores it through the repository's own exclude list, which every worktree shares
    if gv(&MODE) == "git" {
        let excl = join(&join(&dirname(&gv(&SHARED_DIR)), "info"), "exclude");
        let line = format!("/{}", rel);
        let have = if Path::new(&excl).is_file() { py_read(&excl).unwrap_or_default() } else { String::new() };
        if !have.split('\n').any(|l| l == line) {
            let _ = crate::storage::make_dirs(dirname(&excl));
            let add = format!("{}{}\n", if have.is_empty() || have.ends_with('\n') { "" } else { "\n" }, line);
            use std::io::Write as _;
            let mut f = std::fs::OpenOptions::new().append(true).create(true).open(&excl).unwrap_or_else(|e| panic!("OSError: {}", e));
            let _ = f.write_all(py_text(&add).as_bytes());
        }
    }
    Some(format!("  HOST TRIM: {} now keeps what this host cannot use in a Terminal-Only project out of the chat's context ({}); it applies from the next chat started here, and LLM_HARNESS_HOST_TRIM=0 takes it back", rel, spec["says"].as_str().unwrap_or("")))
}

fn setdefault<'a>(m: &'a mut Value, k: &str, d: Value) -> &'a mut Value {
    if m.get(k).is_none() {
        m[k] = d;
    }
    &mut m[k]
}

/// data.setdefault("hosts", {}).setdefault(hid, {"turn": 0, "events": []}), as a copy the caller writes back.
fn host_rec(data: &mut Value, hid: &str) -> Value {
    setdefault(setdefault(data, "hosts", json!({})), hid, json!({"turn": 0, "events": []})).clone()
}

/// %s of a JSON value as Python prints it (a string bare, anything else as its JSON text).
fn pct_s(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), String::from)
}

fn _ensure_antigravity_desk(sess: Option<&str>) {
    // Comment (decision): Antigravity's PreInvocation hook runs outside the terminal sandbox, where Windows Terminal and Explorer COM work and child tabs survive; open the chat's desk tab here on both turn start and continues (2026-12-16)
    let Some(sess) = sess.filter(|s| !s.is_empty()) else { return };
    if std::env::var("LLM_HARNESS_AGENT").map_or(false, |v| v == "antigravity") && desk_available() && desk_follow_on(None) {
        let rec = load_json(&desk_tab_path(sess), json!({}));
        if !desk_tab_alive(&rec) {
            let cwd = std::env::current_dir().map_or(String::new(), |d| d.to_string_lossy().to_string());
            quietly(|| { desk_open(sess, &cwd); });
        }
    }
}

/// Called by the native Antigravity PreInvocation hook (--hook-turn antigravity), which runs outside the terminal sandbox,
/// to open the bound session's desk tab automatically on the host desktop.
pub fn ensure_antigravity_desk_for(ws: &str, sess: &str) {
    if sess.is_empty() || ws.is_empty() {
        return;
    }
    if !enter_workspace(Some(ws)).is_empty() {
        return;
    }
    if desk_available() && desk_follow_on(None) {
        let rec = load_json(&desk_tab_path(sess), json!({}));
        if !desk_tab_alive(&rec) {
            quietly(|| { desk_open(sess, ws); });
        }
    }
}

/// Host-hook command: harness.py --workspace <folder> --new-turn [<event id>]. Starts a new prompt turn, so the next harness run in agent mode briefs the full standing rules once; the same event id twice counts once, so a retried hook never starts two turns.
pub fn new_turn_cli() {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let Some(i) = args.iter().position(|a| a == "--new-turn") else { return };
    let event = args.get(i + 1).filter(|a| !a.starts_with("--")).cloned().unwrap_or_default();
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() {
        print(&format!("usage: harness.py --workspace <project folder> --new-turn [<event id>] | {}", err));
        return;
    }
    let hid = host_session_id();
    // Comment (order): @SAID's note (r3/said.rs) comes first, before a repeated event continues, so every message of the user's is noted; it is silent
    crate::engine::r3::said::note_from_env();
    let _ = crate::storage::make_dirs(gv(&HARNESS_DIR));
    let mut continued = false;
    let (t, there) = {
        let _lock = state_lock("new_turn_cli");
        let mut data = load_json(&agent_turn_path(), json!({}));
        if !truthy(&data) {
            data = json!({});
        }
        let mut t = host_rec(&mut data, &hid);
        // Comment (decision): N094 rule 4: follow @SESSION_NAME renames via sessions.json aliases and host_session_id so agent_turn.json never keeps printing a stale session name
        let stored = t.get("session").filter(|s| truthy(s)).map(pct_s);
        let resolved = crate::engine::r2::advisors::resolve_session_for_host(stored.as_deref(), &hid);
        // Comment (decision): this checkout's registry may hold only a leftover of the chat's old name while the renamed session lives in another worktree (seen live 2026-12-30); that session is named, and its wake-up is read in its own folder below
        let elsewhere = crate::engine::r2::advisors::session_elsewhere_for_host(&[stored.as_deref().unwrap_or(""), resolved.as_deref().unwrap_or("")], &hid);
        let resolved = elsewhere.as_ref().map(|(_, n)| n.clone()).or(resolved);
        let renamed = resolved.is_some() && resolved != stored;
        if let Some(ref name) = resolved {
            if renamed {
                t["session"] = json!(name);
            }
        }
        let events: Vec<Value> = t.get("events").and_then(Value::as_array).cloned().unwrap_or_default();
        // Comment (decision): --last-only compares with the previous event alone, for a host whose prompt key repeats when the user repeats a prompt (Antigravity keys a prompt by the user's input, so a second "yes" later in the chat must still brief)
        let seen: &[Value] = if args.iter().any(|a| a == "--last-only") { &events[events.len().saturating_sub(1)..] } else { &events };
        if !event.is_empty() && seen.contains(&json!(event)) {
            continued = true;
            if renamed {
                data["hosts"][hid.as_str()] = t.clone();
                save_json(&agent_turn_path(), &data);
            }
        } else {
            t["turn"] = json!(t.get("turn").and_then(Value::as_i64).unwrap_or(0) + 1);
            t["turn_at"] = json!(crate::engine::common::now());
            if !event.is_empty() {
                let mut ev = events.clone();
                ev.push(json!(event));
                t["events"] = json!(ev[ev.len().saturating_sub(50)..].to_vec());
            }
            data["hosts"][hid.as_str()] = t.clone();
            save_json(&agent_turn_path(), &data);
        }
        (t, elsewhere.map(|(folder, _)| folder))
    };
    let turn = t.get("turn").and_then(Value::as_i64).unwrap_or(0);
    let tsess = t.get("session").filter(|s| truthy(s)).map(pct_s);
    if continued {
        print(&format!("AGENT TURN {} continues (event {} was already counted)", turn, event));
        _ensure_antigravity_desk(tsess.as_deref());
        return;
    }
    session_surgery_chat(&hid, tsess.as_deref(), None);
    let brings = if !compact_on() {
        "briefs the full standing rules once"
    } else if experimental_context() {
        "brings the goal, notes, session state and any new or changed rule; the unchanged standing rules come in full on a chat's first run, after a compaction or on @L1_REFRESH"
    } else {
        "brings the goal, session state and any new or changed rule; the unchanged standing rules and the user's notes come in full on a chat's first run, after a compaction or on @L1_REFRESH"
    };
    let sess_label = match &tsess {
        Some(s) => s.clone(),
        None => {
            // Comment (decision): listing unclaimed sessions right in turn 1 avoids a blind @SESSIONS round-trip on a fresh chat (2026-12-16)
            let reg = load_sessions_synced();
            let mut names: Vec<(&String, &Value)> = reg.as_object().map_or(Vec::new(), |o| o.iter().collect());
            names.sort_by(|x, y| x.0.cmp(y.0));
            let uncl: Vec<(String, String)> = names.into_iter().filter(|(_, r)| r.is_object() && r.get("unclaimed").map_or(false, truthy) && session_owned_by_me(r, None)).map(|(n, r)| (n.clone(), r.get("aim").and_then(Value::as_str).unwrap_or("").chars().take(60).collect())).collect();
            if uncl.is_empty() {
                "none yet: name one with @SESSION <name> | <aim> (@SESSIONS lists them)".to_string()
            } else {
                let s = uncl.iter().take(5).map(|(n, a)| if a.is_empty() { n.clone() } else { format!("{} ({})", n, a) }).collect::<Vec<_>>().join("; ");
                format!("none yet: name one with @SESSION <name> | <aim> | UNCLAIMED: {} (@SESSIONS lists all)", s)
            }
        }
    };
    print(&format!("AGENT TURN {} starts{}: the next harness run in it {} | harness session: {}", turn, if hid.is_empty() { String::new() } else { format!(" for host session {}", hid) }, brings, sess_label));
    let agent = std::env::var("LLM_HARNESS_AGENT").unwrap_or_default();
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| host_context_trim(&agent, None, None))) {
        Ok(Some(trim)) => print(&trim),
        Ok(None) => {}
        Err(e) => print(&format!("  HOST TRIM skipped: {}", panic_text(e))),
    }
    quietly(checkpoint_highlight);
    // Comment (decision): when the user approves a --trust review (p/k/c) or runs a desk item and then sends a plain chat message, the AI should see it right at prompt start instead of waiting for a later harness script footer (2026-12-11)
    if let Some(s) = tsess {
        *CURRENT_SESSION.lock().unwrap() = Some(s.clone());
        // Comment (decision): N094: when a background @WAIT_MSG inbox ended since the last run, carry what woke it in this prompt hook (marking delivered only what fit); otherwise stay silent and fall through to the unchanged user_runs_line preview
        // Comment (order): the woke record sits in the shared state, but the messages, receipts and desk runs are the session's own folder's, so the hook stays in that folder for the rest of its run: a held output marks what it showed delivered only after it went out (messages::settle_deliveries), which reads the messages of the folder the run is in by then
        let entered = there.as_deref().is_some_and(|f| enter_workspace(Some(f)).is_empty());
        let woke = if there.is_some() && !entered { String::new() } else { std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::engine::r2::advisors::wake_content(&s, &hid))).unwrap_or_default() };
        if !woke.is_empty() {
            print(&woke);
        } else {
            *USER_RUNS_ROOM.lock().unwrap() = Some(6000);
            // Comment (decision): Antigravity's PreInvocation hook does not always surface injectSteps.systemMessage to the model (seen live 2026-12-11); preview with mark_seen=False so hosts that do render it see it at prompt start while hosts that drop it still receive it in the next script footer
            quietly(|| user_runs_line(false));
            *USER_RUNS_ROOM.lock().unwrap() = None;
        }
        _ensure_antigravity_desk(Some(&s));
    }
}

/// Host-hook command: harness.py --workspace <folder> --turn-end. The host's end-of-turn hook (Claude Code's Stop) marks the chat's prompt turn ended, so its desk tab shows it done and waiting for the user instead of working.
pub fn turn_end_cli() {
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() {
        print(&format!("usage: harness.py --workspace <project folder> --turn-end | {}", err));
        return;
    }
    let hid = host_session_id();
    if hid.is_empty() {
        print("TURN END skipped: no host session to mark");
        return;
    }
    let _ = crate::storage::make_dirs(gv(&HARNESS_DIR));
    {
        let _lock = state_lock("turn_end_cli");
        let mut data = load_json(&agent_turn_path(), json!({}));
        if !truthy(&data) {
            data = json!({});
        }
        let mut t = host_rec(&mut data, &hid);
        t["ended_at"] = json!(crate::engine::common::now());
        data["hosts"][hid.as_str()] = t;
        save_json(&agent_turn_path(), &data);
    }
    print(&format!("TURN ENDED for host session {}", hid));
}

fn current_session() -> Option<String> {
    CURRENT_SESSION.lock().unwrap().clone().filter(|s| !s.is_empty())
}

/// Agent mode only: the tags of standing rules this prompt turn already briefed and that have not changed or newly triggered since, so the footer does not repeat them. The first run of a turn for a session records the briefing (rule fingerprint and why it is expanded) and hides nothing; the chat flow always gets an empty set. briefs maps a tag to its brief's conditions (Python's briefs[tag][0]).
pub fn agent_quiet(rules: &[(String, String)], briefs: &HashMap<String, Vec<String>>) -> HashSet<String> {
    if !agent_mode() {
        return HashSet::new();
    }
    let Some(me) = current_session() else { return HashSet::new() };
    let hid = host_session_id();
    let turn_n = load_json(&agent_turn_path(), json!({})).get("hosts").and_then(|h| h.get(&hid)).and_then(|t| t.get("turn")).and_then(Value::as_i64).unwrap_or(0);
    let turn = format!("{}:{}", hid, turn_n);
    let mut now = Map::new();
    for (tag, body) in rules {
        let why = briefs.get(tag).map_or(String::new(), |c| layer_brief_reason(&c.iter().map(String::as_str).collect::<Vec<_>>()));
        now.insert(tag.clone(), json!(format!("{}|{}", rule_hash(body), why)));
    }
    let snap = {
        let _lock = state_lock("agent_quiet");
        let mut reg = load_json(&sessions_path(), json!({}));
        let Some(rec) = reg.get_mut(&me).filter(|r| !r.is_null()) else { return HashSet::new() };
        if rec.get("turn_seen") != Some(&json!(turn)) {
            rec["turn_seen"] = json!(turn);
            rec["turn_rules"] = Value::Object(now.clone());
            save_json(&sessions_path(), &reg);
            return HashSet::new();
        }
        rec.get("turn_rules").filter(|v| truthy(v)).cloned().unwrap_or(json!({}))
    };
    now.into_iter().filter(|(tag, v)| snap.get(tag) == Some(v)).map(|(tag, _)| tag).collect()
}

/// The user's current prompt in this auto-shell chat, as its turn number; '' in a manual chat, which has no turns.
pub fn prompt_mark() -> String {
    let hid = host_session_id();
    if !agent_mode() || hid.is_empty() {
        return String::new();
    }
    load_json(&agent_turn_path(), json!({})).get("hosts").and_then(|x| x.get(&hid)).and_then(|h| h.get("turn")).map(|t| t.to_string()).unwrap_or_default()
}

/// True when this auto-shell run is not the first of the user's current prompt in this session, so the footer's goal, notes and rules were printed already in this prompt. Marks the prompt as briefed.
pub fn footer_repeat() -> bool {
    let hid = host_session_id();
    if !(agent_mode() && !hid.is_empty()) {
        return false;
    }
    let mut data = load_json(&agent_turn_path(), json!({}));
    if !truthy(&data) {
        data = json!({});
    }
    let mut h = data.get("hosts").and_then(|x| x.get(&hid)).filter(|x| truthy(x)).cloned().unwrap_or(json!({}));
    let mark = format!("{}:{}", pct_s(h.get("turn").unwrap_or(&json!(0))), current_session().unwrap_or_default());
    if h.get("footer_mark") == Some(&json!(mark)) {
        return true;
    }
    h["footer_mark"] = json!(mark);
    setdefault(&mut data, "hosts", json!({}))[hid.as_str()] = h;
    let _ = crate::storage::make_dirs(gv(&HARNESS_DIR));
    save_json(&agent_turn_path(), &data);
    false
}

fn seen_suffix() -> &'static str {
    if agent_audience() { "_agent" } else { "" }
}

/// The rule fingerprints this chat saw last, read without replacing them (rules_seen replaces them).
pub fn rules_seen_peek() -> Value {
    let rec = current_session().and_then(|s| load_json(&sessions_path(), json!({})).get(&s).cloned()).filter(|r| truthy(r)).unwrap_or(json!({}));
    rec.get(&format!("rules_seen{}", seen_suffix())).filter(|v| truthy(v)).cloned().unwrap_or(json!({}))
}

/// (rule fingerprints this chat saw last time, the mode it saw them in), replaced by the current ones; after a switch to git the no-git record is read once. Without a session nothing is kept.
pub fn rules_seen(rules: &[(String, String)]) -> (Value, Option<Value>) {
    let Some(me) = current_session() else { return (json!({}), None) };
    let body = || -> (Value, Option<Value>) {
        let _lock = state_lock("rules_seen");
        let mut reg = load_json(&sessions_path(), json!({}));
        let Some(rec) = reg.get_mut(&me).filter(|r| !r.is_null()) else { return (json!({}), None) };
        // Comment (decision): the rule text differs by audience (an auto-shell session prints the agent variant, also when the user runs its script in their own terminal; every other session the manual one), so each audience keeps its own last-seen fingerprints; one shared record flagged [CHANGED] on every switch between them and forced a full reprint
        let sfx = seen_suffix();
        let mode = gv(&MODE);
        let mut old = rec.get(&format!("rules_seen{}", sfx)).filter(|v| !v.is_null()).cloned();
        let mut old_mode = rec.get(&format!("rules_mode{}", sfx)).cloned().unwrap_or(json!(mode));
        if old.is_none() && mode == "git" {
            let prior = load_json(&join(&gv(&WORKSPACE_NOTES_DIR), "sessions.json"), json!({})).get(&me).filter(|p| truthy(p)).cloned().unwrap_or(json!({}));
            old = prior.get(&format!("rules_seen{}", sfx)).filter(|v| !v.is_null()).cloned();
            old_mode = json!("nogit");
        }
        rec[format!("rules_seen{}", sfx).as_str()] = Value::Object(rules.iter().map(|(t, b)| (t.clone(), json!(rule_hash(b)))).collect());
        rec[format!("rules_mode{}", sfx).as_str()] = json!(mode);
        save_json(&sessions_path(), &reg);
        match old.filter(|o| truthy(o)) {
            Some(o) => (o, Some(old_mode)),
            None => (json!({}), None),
        }
    };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)).unwrap_or((json!({}), None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    #[test]
    fn host_trim_matches_python() {
        let (a, b) = HOST_TRIM_MARK;
        let spec = json!({"keys": {"a.b": 1, "c": true}, "lists": {"permissions.deny": ["X", "Y"]}});
        let d = json!({
            "ids": codex_mcp_ids(),
            "toml": [["", false], ["model = \"o3\"", false], ["web_search = \"live\"\n[features]\nx = 1\n", false],
                     [format!("{}\nweb_search = \"disabled\"\n{}\n\nmodel = 1\n", a, b), true], [format!("{}\nweb_search = \"disabled\"\n{}\n\nmodel = 1\n", a, b), false],
                     ["[skills]\nfoo = 1\n[[apps]]\n", false], [format!("x = 1\n{}\n[tools]\n", a), false]],
            "json": [{"data": {}, "spec": spec, "mine": {}, "off": false},
                     {"data": {"a": {"b": 5}, "permissions": {"deny": ["Y"]}}, "spec": spec, "mine": {}, "off": false},
                     {"data": {"a": {"b": 1}, "c": true, "permissions": {"deny": ["X", "Y", "Z"]}}, "spec": spec, "mine": {"keys": ["a.b", "c"], "lists": {"permissions.deny": ["X", "Y"]}}, "off": true},
                     {"data": {"a": 3}, "spec": {"keys": {"a.b": 1}, "lists": {"p.q": [1]}}, "mine": {}, "off": false}]
        });
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let py = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\nd = json.load(sys.stdin)\nh.codex_mcp_ids = lambda: d['ids']\nout = {{'toml': [h.trim_toml(t, off) for t, off in d['toml']], 'json': []}}\nfor c in d['json']:\n    data = c['data']; ch, rec = h.trim_json(data, c['spec'], c['mine'], c['off']); out['json'].append([ch, rec, data])\nprint(json.dumps(out))", root);
        let Ok(mut child) = Command::new("python3").arg("-c").arg(&py).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else { return };
        child.stdin.take().unwrap().write_all(d.to_string().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let toml: Vec<Value> = d["toml"].as_array().unwrap().iter().map(|c| json!(trim_toml(c[0].as_str().unwrap(), c[1].as_bool().unwrap()))).collect();
        let jsn: Vec<Value> = d["json"].as_array().unwrap().iter().map(|c| {
            let mut data = c["data"].clone();
            let (ch, rec) = trim_json(&mut data, &c["spec"], &c["mine"], c["off"].as_bool().unwrap());
            json!([ch, rec, data])
        }).collect();
        assert_eq!(json!(toml), want["toml"], "toml");
        assert_eq!(json!(jsn), want["json"], "json");
    }
}
