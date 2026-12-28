// /llm_harness/rust/crates/harness-core/src/engine/r1/verdicts.rs
//! harness.py L6058-6403: verdicts (@VERDICT, @VERDICTS, --confirm-verdict) and project-shared links to contracts in other projects.

use super::consts::{gv, MODE, WORKSPACE_NOTES_DIR};
use super::footer_git::FootText;
use super::git::run_git;
use super::io::{encode_surrogateescape, load_json, read_text, save_json, sha_of};
use super::payload::truthy;
use super::pyos::{os_path_isfile, os_path_join, py_splitlines};
use super::readonly::repo_files;
use super::refs::{ctx, CURRENT_SCRIPT, _VERDICT_SHOWN};
use super::scope::{resolve_scope, tree_key, tree_nodes};
use super::search::{verdict_items, verdicts_path};
use super::stubs::{agent_mode, arg_value, check_evidence, enter_workspace, evidence_text, folders_path, path_in, print, sessions_path, state_lock, CURRENT_SESSION};
use super::tree::legend_words;
use crate::engine::common::{localtime, sha1_hex, strftime};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::LazyLock;

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

fn sess() -> Option<String> {
    CURRENT_SESSION.lock().unwrap().clone()
}

fn script() -> Option<String> {
    CURRENT_SCRIPT.lock().unwrap().clone()
}

/// '%s' % x for a JSON value.
fn py_s(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => "None".into(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => (if *b { "True" } else { "False" }).into(),
        Some(x) => x.to_string(),
    }
}

/// v.get(k) or default, as text.
fn or_s(v: &Value, k: &str, default: &str) -> String {
    v.get(k).filter(|x| truthy(x)).map_or(default.to_string(), |x| py_s(Some(x)))
}

fn strs(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map_or(Vec::new(), |a| a.iter().filter_map(Value::as_str).map(String::from).collect())
}

/// s.split(None, 1)[1]: what follows the first word.
fn after_word(s: &str) -> &str {
    let s = s.trim_start();
    s.find(char::is_whitespace).map_or("", |i| s[i..].trim_start())
}

fn when_ago(age: f64) -> String {
    if age < 7200.0 {
        format!("{}m", (age / 60.0).floor() as i64)
    } else if age < 172800.0 {
        format!("{}h", (age / 3600.0).floor() as i64)
    } else {
        format!("{}d", (age / 86400.0).floor() as i64)
    }
}

/// The aim, path, note and verdict of a verdict, lower-cased, for word matches.
fn aim_text(v: &Value) -> String {
    ["aim", "path", "note", "verdict"].iter().map(|f| v.get(*f).filter(|x| truthy(x)).map_or(String::new(), |x| py_s(Some(x)))).collect::<Vec<_>>().join(" ").to_lowercase()
}

fn session_of(v: &Value) -> String {
    v.get("session").filter(|x| truthy(x)).map_or(String::new(), |x| py_s(Some(x)))
}

/// Y-m-d of a unix time.
// Comment (workaround): no time crate is allowed, so the date is the UTC one where Python's time.localtime gives the local date
pub fn utc_date(t: f64) -> String {
    let z = (t / 86400.0).floor() as i64 + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{:02}-{:02}", yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, d)
}

static ATT_TARGET_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([A-Za-z0-9_.-]+)::\s*(.+)$").unwrap());
static DESC_TAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\((.*)\)\s*$").unwrap());

fn attached_folders() -> Map<String, Value> {
    load_json(&folders_path(), json!({"folders": {}})).get("folders").and_then(Value::as_object).cloned().unwrap_or_default()
}

/// Fingerprints for a verdict on a file (or file#Class.method) inside a folder attached with @ATTACH: the folder is only read, and keys keep the 'name::' prefix; None when the name, the file or the scope is unknown (folders are not supported).
pub fn attached_inventory(name: &str, rest: &str) -> Option<Map<String, Value>> {
    let folders = attached_folders();
    let key = folders.keys().find(|k| k.to_lowercase() == name.to_lowercase()).cloned();
    let root = key.as_ref().and_then(|k| folders[k].get("path")).and_then(Value::as_str).unwrap_or("").to_string();
    let rest = rest.trim().trim_start_matches('/');
    if root.is_empty() || !Path::new(&root).is_dir() || rest.is_empty() || !Path::new(&root).join(rest.split('#').next().unwrap()).is_file() {
        return None;
    }
    let old = std::env::current_dir().ok()?;
    std::env::set_current_dir(&root).ok()?;
    let inv = verdict_inventory(rest);
    let _ = std::env::set_current_dir(&old);
    let key = key.unwrap();
    inv.filter(|m| !m.is_empty()).map(|m| m.into_iter().map(|(f, h)| (format!("{}::{}", key, f), h)).collect())
}

/// Fingerprints of what a verdict covers: a folder's files, a file, or one file#Class.method; None when the target does not exist.
pub fn verdict_inventory(target: &str) -> Option<Map<String, Value>> {
    if let Some(am) = ATT_TARGET_RE.captures(target) {
        return attached_inventory(&am[1], &am[2]);
    }
    let (path, scope) = target.split_once('#').unwrap_or((target, ""));
    let mut inv = Map::new();
    if !scope.is_empty() {
        if !os_path_isfile(path) {
            return None;
        }
        let lines: Vec<String> = read_text(path).ok()?.split('\n').map(String::from).collect();
        let (lo, hi, note) = resolve_scope(path, &lines, Some(scope));
        if note.map_or(false, |n| !n.is_empty()) {
            return None;
        }
        let hi = hi.min(lines.len());
        inv.insert(target.into(), json!(sha1_hex(&encode_surrogateescape(&lines[lo.min(hi)..hi].join("\n")))));
        return Some(inv);
    }
    if os_path_isfile(path) {
        inv.insert(path.into(), json!(sha_of(path)));
        return Some(inv);
    }
    if !Path::new(if path.is_empty() { "." } else { path }).is_dir() {
        return None;
    }
    let pat = if path.is_empty() { "**" } else { path };
    Some(repo_files(".").into_iter().filter(|f| path_in(f, pat)).map(|f| { let h = json!(sha_of(&f)); (f, h) }).collect())
}

/// (new, changed, deleted) files under a verdict since it was recorded.
pub fn verdict_changes(v: &Value, target: &str) -> (Vec<String>, Vec<String>, Vec<String>) {
    let inv = verdict_inventory(target).unwrap_or_default();
    let old = v.get("inventory").and_then(Value::as_object).cloned().unwrap_or_default();
    let new = inv.keys().filter(|f| !old.contains_key(*f)).cloned().collect();
    let changed = inv.iter().filter(|(f, h)| old.get(*f).map_or(false, |o| o != *h)).map(|(f, _)| f.clone()).collect();
    let gone = old.keys().filter(|f| !inv.contains_key(*f)).cloned().collect();
    (new, changed, gone)
}

/// The description of the tree node that names this path, from any tree file, or ''.
pub fn tree_description(target: &str) -> String {
    let base = target.split('#').next().unwrap().trim_matches('/');
    let name = base.rsplit('/').next().unwrap();
    let dir = os_path_join(&["docs", "trees"]);
    let mut files: Vec<String> = std::fs::read_dir(&dir).map_or(Vec::new(), |rd| {
        rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".txt") && !n.starts_with('.')).map(|n| os_path_join(&[&dir, &n])).collect()
    });
    files.sort();
    for t in files {
        let Ok(text) = read_text(&t) else { continue };
        let lines: Vec<String> = text.split('\n').map(String::from).collect();
        for (_, _, label) in tree_nodes(&lines) {
            let key = tree_key(&label);
            let key = key.trim_matches('/');
            if !key.is_empty() && (key == base || key == name || base.ends_with(&format!("/{}", key))) {
                if let Some(m) = DESC_TAIL.captures(&label) {
                    return m[1].chars().take(140).collect();
                }
            }
        }
    }
    String::new()
}

/// @VERDICT <folder, file or file#Class.method> | <verdict> | <note>: a conclusion about that area, fingerprinted so later changes mark it stale.
pub fn record_verdicts(p: &Value) {
    let Some(args) = p.get("verdicts").and_then(Value::as_array).filter(|a| !a.is_empty()) else { return };
    let me = sess();
    {
        let _lock = state_lock("record_verdicts");
        let mut data = load_json(&verdicts_path(), json!({"verdicts": {}}));
        if !data["verdicts"].is_object() {
            data["verdicts"] = json!({});
        }
        for arg in args.iter().filter_map(Value::as_str) {
            let parts: Vec<String> = arg.split('|').map(|x| x.trim().to_string()).collect();
            let target = parts[0].replace('\\', "/").trim_matches('/').to_string();
            let word = parts.get(1).cloned().unwrap_or_default();
            if target.to_lowercase().starts_with("link:") {
                record_link(&mut data, target.get(5..).unwrap_or("").trim(), &parts);
                continue;
            }
            if target.is_empty() || word.is_empty() {
                print(&format!("  [VERDICT REFUSED] expected '@VERDICT <path> | <verdict> | <note>' (or '| clear'): {}", arg));
                continue;
            }
            let key = format!("{}\t{}", target, me.clone().unwrap_or_default());
            if let Some(legacy) = data["verdicts"].get(&target).cloned().filter(|l| !l.is_null()) {
                if legacy.get("session").unwrap_or(&Value::Null) == &json!(me) {
                    data["verdicts"].as_object_mut().unwrap().remove(&target);
                    if data["verdicts"].get(&key).is_none() {
                        let mut l = legacy.clone();
                        l["path"] = json!(target);
                        data["verdicts"][key.as_str()] = l;
                    }
                }
            }
            if word.to_lowercase() == "clear" {
                let had = data["verdicts"].as_object_mut().unwrap().remove(&key).map_or(false, |v| truthy(&v));
                print(&if had { format!("  [VERDICT CLEARED] /{}", target) } else { format!("  [VERDICT] this chat has no verdict to clear at /{}", target) });
                continue;
            }
            let Some(inv) = verdict_inventory(&target) else {
                print(&format!("  [VERDICT REFUSED] /{} is not an existing folder, file or resolvable file#Class.method", target));
                continue;
            };
            let camps_all = data.get("campaigns").and_then(Value::as_object).cloned().unwrap_or_default();
            let camps: Vec<String> = camps_all.iter().filter(|(_, cv)| legend_words(cv).iter().any(|w| w.0 == word)).map(|(c, _)| c.clone()).collect();
            if !camps_all.is_empty() && camps.is_empty() {
                let legends = camps_all.iter().map(|(c, cv)| format!("{}: {}", c, legend_words(cv).iter().map(|w| w.0.clone()).collect::<Vec<_>>().join(", "))).collect::<Vec<_>>().join("; ");
                print(&format!("  -> '{}' is not a word of any active campaign's legend ({}); recorded as an ordinary verdict", word, legends));
            }
            // Comment (decision): a verdict is the AI's own reading; the session's latest check is kept beside it, so a later chat can tell a claim from a checked conclusion
            let live = me.as_deref().filter(|s| !s.is_empty());
            let ev = live.map(check_evidence);
            // Comment (decision): the owner wanted a feature's verdicts removable together once it is wrapped up (2026-12-14); the session's aim is kept as the label, so the AI never has to set one, and '@VERDICTS clear <words>' matches it
            let aim = live.and_then(|s| load_json(&sessions_path(), json!({})).get(s).and_then(|x| x.get("aim")).cloned());
            let note = parts.get(2..).map_or(String::new(), |x| x.join(" | "));
            let n_inv = inv.len();
            data["verdicts"][key.as_str()] = json!({"path": target, "verdict": word, "note": note, "session": me, "script": script(), "time": now(), "inventory": inv, "campaign": camps.first(), "by": "ai", "evidence": ev, "aim": aim});
            let mut others: Vec<String> = verdict_items(&data["verdicts"]).into_iter().filter(|(k, p, _)| *p == target && *k != key).map(|(_, _, v)| format!("{} ({})", py_s(v.get("verdict")), or_s(&v, "session", "none"))).collect();
            others.sort();
            print(&format!("  [VERDICT] /{}: {}{} ({} fingerprint(s) kept){}", target, word, if parts.len() > 2 { format!(" - {}", note) } else { String::new() }, n_inv, if others.is_empty() { String::new() } else { format!("; other chats' verdicts here: {}", others.join(", ")) }));
        }
        let _ = crate::storage::make_dirs(gv(&WORKSPACE_NOTES_DIR));
        save_json(&verdicts_path(), &data);
    }
    if gv(&MODE) == "git" && run_git(&["check-ignore", "-q", &verdicts_path().replace('\\', "/")]).0 == 0 {
        print(&format!("  -> {d}/verdicts.json is ignored by .gitignore, so verdicts will not travel with the project: add the line !{d}/verdicts.json", d = gv(&WORKSPACE_NOTES_DIR)));
    }
}

fn sorted_items(data: &Value) -> Vec<(String, String, Value)> {
    let mut rows = verdict_items(data);
    rows.sort_by(|x, y| (&x.1, session_of(&x.2)).cmp(&(&y.1, session_of(&y.2))));
    rows
}

fn stale_counts(new: &[String], changed: &[String], gone: &[String]) -> String {
    format!("{} new, {} changed, {} deleted since", new.len(), changed.len(), gone.len())
}

/// While reading code, show each verdict that covers it (once per run), with a stale warning when its area changed since. -> how many verdicts cover it, shown now or earlier in the run.
pub fn show_verdicts_for(rel: &str, scoped: &[String]) -> usize {
    let data = load_json(&verdicts_path(), json!({"verdicts": {}})).get("verdicts").cloned().unwrap_or(json!({}));
    let mut found = 0;
    for (key, target, v) in sorted_items(&data) {
        let base = target.split('#').next().unwrap();
        let covers = if target.contains('#') { scoped.contains(&target) } else { rel == base || rel.starts_with(&format!("{}/", base)) || base.is_empty() };
        if covers {
            found += 1;
        }
        if !covers || !_VERDICT_SHOWN.lock().unwrap().insert(key.clone()) {
            continue;
        }
        ctx("verdict", &format!("/{}", target), "shown", "covers code this run read");
        let (new, changed, gone) = verdict_changes(&v, &target);
        let stale = if new.is_empty() && changed.is_empty() && gone.is_empty() { String::new() } else { format!(" [STALE VERDICT: {}]", stale_counts(&new, &changed, &gone)) };
        let note = v.get("note").filter(|n| truthy(n)).map_or(String::new(), |n| format!(" - {}", py_s(Some(n))));
        print(&format!("  [VERDICT] /{}: {}{} (session {}){}{}", target, py_s(v.get("verdict")), note, or_s(&v, "session", "none"), verdict_provenance(&v), stale));
    }
    found
}

/// Where a verdict comes from: the AI's reading, with the check the harness saw in that session when it was recorded (or UNVERIFIED); verdicts from before provenance existed show nothing.
pub fn verdict_provenance(v: &Value) -> String {
    if let Some(c) = v.get("confirmed").filter(|c| truthy(c)) {
        let t = c.as_f64().or_else(|| c.as_str().and_then(|s| s.trim().parse().ok())).unwrap_or(0.0);
        return format!(" [confirmed by the user {}]", strftime("%Y-%m-%d", &localtime(t)));
    }
    if v.get("by").and_then(Value::as_str) == Some("ai") { format!(" [AI's reading]{}", evidence_text(v.get("evidence").unwrap_or(&Value::Null))) } else { String::new() }
}

/// User-only command: harness.py --workspace <folder> --confirm-verdict <path> [<session>]: marks that verdict as confirmed by the user, the one mark a script cannot set; a new @VERDICT on the path records a fresh reading without it.
pub fn confirm_verdict_cli() {
    // Comment (invariant): the AI writes every script, so only a command typed at the user's terminal can say the user confirmed something; a host chat (agent mode) is refused here and @RUN refuses the flag
    if agent_mode() {
        print("  [REFUSED] --confirm-verdict is the user's own mark, typed at their terminal; a chat cannot set it. Nothing changed.");
        return;
    }
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let Some(i) = args.iter().position(|a| a == "--confirm-verdict") else { return };
    let target = args.get(i + 1).cloned().unwrap_or_default().replace('\\', "/").trim_matches('/').to_string();
    let who = args.get(i + 2).filter(|a| !a.starts_with("--")).cloned().unwrap_or_default();
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() || target.is_empty() || target.starts_with("--") {
        print(&format!("usage: harness.py --workspace <project folder> --confirm-verdict <path> [<session>]{}", if err.is_empty() { String::new() } else { format!(" | {}", err) }));
        return;
    }
    let (verdict, by) = {
        let _lock = state_lock("confirm_verdict_cli");
        let mut data = load_json(&verdicts_path(), json!({"verdicts": {}}));
        let hits: Vec<(String, Value)> = verdict_items(data.get("verdicts").unwrap_or(&json!({}))).into_iter().filter(|(_, p, v)| *p == target && (who.is_empty() || v.get("session").and_then(Value::as_str) == Some(who.as_str()))).map(|(k, _, v)| (k, v)).collect();
        if hits.is_empty() {
            print(&format!("  [REFUSED] no verdict on /{}{}; @VERDICTS all lists them. Nothing changed.", target, if who.is_empty() { String::new() } else { format!(" by session {}", who) }));
            return;
        }
        if hits.len() > 1 {
            let mut names: Vec<String> = hits.iter().map(|h| or_s(&h.1, "session", "none")).collect();
            names.sort();
            print(&format!("  [REFUSED] several chats' verdicts on /{} ({}): name one, --confirm-verdict {} <session>. Nothing changed.", target, names.join(", "), target));
            return;
        }
        let (k, mut v) = hits.into_iter().next().unwrap();
        v["confirmed"] = json!(now());
        data["verdicts"][k.as_str()] = v.clone();
        save_json(&verdicts_path(), &data);
        (py_s(v.get("verdict")), or_s(&v, "session", "none"))
    };
    print(&format!("CONFIRMED: /{} [{}] by session {} now shows as confirmed by you; a new @VERDICT on it records a fresh reading without the mark", target, verdict, by));
}

/// @VERDICTS clear [<words>]: drop this chat's verdicts, only those whose aim, path or note holds every word when words are given; other chats' verdicts stay.
pub fn clear_verdicts(words: &str) {
    let want: Vec<String> = words.split_whitespace().map(|w| w.to_lowercase()).collect();
    let Some(me) = sess().filter(|s| !s.is_empty()) else {
        print("  [REFUSED] @VERDICTS clear needs this chat's @SESSION line: it clears only this chat's own verdicts. Nothing changed.");
        return;
    };
    let mut gone: Vec<String> = Vec::new();
    {
        let _lock = state_lock("clear_verdicts");
        let mut data = load_json(&verdicts_path(), json!({"verdicts": {}}));
        for (key, target, v) in verdict_items(&data["verdicts"]) {
            let text = aim_text(&v);
            if v.get("session").and_then(Value::as_str) == Some(me.as_str()) && want.iter().all(|w| text.contains(w.as_str())) {
                if let Some(o) = data["verdicts"].as_object_mut() {
                    o.remove(&key);
                }
                gone.push(target);
            }
        }
        if !gone.is_empty() {
            save_json(&verdicts_path(), &data);
        }
    }
    let matching = if want.is_empty() { String::new() } else { format!(" matching '{}'", words) };
    if gone.is_empty() {
        print(&format!("  [VERDICTS] this chat has no verdict{} to clear", matching));
    } else {
        gone.sort();
        print(&format!("  [VERDICTS CLEARED] {} of this chat's verdict(s){}: {}", gone.len(), matching, gone.iter().map(|g| format!("/{}", g)).collect::<Vec<_>>().join(", ")));
    }
}

fn session_value(v: &Value) -> Option<&Value> {
    v.get("session").filter(|s| !s.is_null())
}

/// Maximum live stale verdicts printed before collapsing the rest into a summary count.
const STALE_CAP: usize = 25;

/// True when a verdict targets a specific path that no longer exists on disk.
pub(crate) fn verdict_target_deleted(target: &str, root: &Path) -> bool {
    let base = target.split('#').next().unwrap_or("").trim();
    // Comment (invariant): 'name::path' lies in an attached folder, never under root; looked up under root every such verdict counted as deleted, so '@VERDICTS stale' hid it and '@VERDICTS prune-deleted' would have removed it; a folder that is not attached now, or cannot be read, says nothing about its files
    if let Some(am) = ATT_TARGET_RE.captures(base) {
        let folders = attached_folders();
        let dir = folders.iter().find(|(k, _)| k.to_lowercase() == am[1].to_lowercase()).and_then(|(_, v)| v.get("path")).and_then(Value::as_str).unwrap_or("");
        return Path::new(dir).is_dir() && !dir.is_empty() && !Path::new(dir).join(am[2].trim_start_matches('/')).exists();
    }
    !base.is_empty() && !root.join(base).exists()
}

/// @VERDICTS prune-deleted: remove verdicts whose target paths no longer exist on disk.
pub fn prune_deleted_verdicts() {
    let mut gone: Vec<String> = Vec::new();
    let root = Path::new(".");
    {
        let _lock = state_lock("prune_deleted_verdicts");
        let mut data = load_json(&verdicts_path(), json!({"verdicts": {}}));
        for (key, target, _v) in verdict_items(&data["verdicts"]) {
            if verdict_target_deleted(&target, root) {
                if let Some(o) = data["verdicts"].as_object_mut() {
                    o.remove(&key);
                }
                gone.push(target);
            }
        }
        if !gone.is_empty() {
            save_json(&verdicts_path(), &data);
        }
    }
    if gone.is_empty() {
        print("  [VERDICTS] no verdicts on deleted paths to prune");
    } else {
        gone.sort();
        let sample: Vec<String> = gone.iter().take(8).map(|g| format!("/{g}")).collect();
        let more = if gone.len() > 8 { format!(" (+{} more)", gone.len() - 8) } else { String::new() };
        print(&format!("  [VERDICTS PRUNED] {} verdict(s) on deleted paths: {}{}", gone.len(), sample.join(", "), more));
    }
}

/// @VERDICTS [all | stale [all] | prune-deleted | session <name> | find <words> | clear [<words>]]: verdicts as path, tree description and conclusion; a parent verdict hides children that say the same; stale defaults to the current session (use 'stale all' for repo-wide), collapses deleted paths, and caps long lists; find lists every chat's verdicts whose aim, path or note hold the words; clear drops this chat's own (clear_verdicts).
pub fn list_verdicts(arg: &str) {
    let data = load_json(&verdicts_path(), json!({"verdicts": {}})).get("verdicts").cloned().unwrap_or(json!({}));
    let a = arg.trim();
    let al = a.to_lowercase();
    if al == "links" {
        list_links();
        return;
    }
    if al == "clear" || al.starts_with("clear ") {
        clear_verdicts(a.get(5..).unwrap_or("").trim());
        return;
    }
    if al == "prune-deleted" || al == "prune" {
        prune_deleted_verdicts();
        return;
    }
    let is_stale_all = al == "stale all";
    let is_stale = al == "stale" || is_stale_all;
    let mut rows = sorted_items(&data);
    let mut hidden_other_stale = 0usize;
    let label;
    if al.starts_with("session ") {
        let who = after_word(a).trim().to_string();
        rows.retain(|r| r.2.get("session").and_then(Value::as_str) == Some(who.as_str()));
        label = format!("session {}", who);
    } else if al == "all" || is_stale_all {
        label = al.clone();
    } else if al == "stale" {
        if let Some(me) = sess().filter(|s| !s.is_empty()) {
            // Comment (decision): owner 2026-12-26: unbounded repo-wide '@VERDICTS stale' dumped ~90 historical/deleted entries during @PLAYBOOK review; scope default '@VERDICTS stale' to this session and require '@VERDICTS stale all' for repo-wide
            let mut mine = Vec::new();
            for r in rows {
                if r.2.get("session").and_then(Value::as_str) == Some(me.as_str()) {
                    mine.push(r);
                } else {
                    let (new, changed, gone) = verdict_changes(&r.2, &r.1);
                    if !(new.is_empty() && changed.is_empty() && gone.is_empty()) {
                        hidden_other_stale += 1;
                    }
                }
            }
            rows = mine;
            label = format!("stale, session {}", me);
        } else {
            label = "stale all".into();
        }
    } else if al.starts_with("find ") {
        // Comment (decision): owner 2026-12-14: a feature's verdicts are fetched by the words of its aim, every chat's, with the tree's description of each path, so the code to read is found from them
        let want: Vec<String> = after_word(a).to_lowercase().split_whitespace().map(String::from).collect();
        rows.retain(|r| {
            let t = aim_text(&r.2);
            want.iter().all(|w| t.contains(w.as_str()))
        });
        label = format!("find {}", want.join(" "));
    } else if let Some(me) = sess().filter(|s| !s.is_empty()) {
        rows.retain(|r| r.2.get("session").and_then(Value::as_str) == Some(me.as_str()));
        label = format!("session {}", me);
    } else {
        label = "all".into();
    }
    print(&format!("\n=== VERDICTS ({}) ===", label));
    let mut shown = 0usize;
    let mut capped = 0usize;
    let mut deleted_paths: Vec<String> = Vec::new();
    let root = Path::new(".");
    for (key, p, v) in &rows {
        let base = p.split('#').next().unwrap();
        let above: Vec<(&String, &Value)> = rows.iter().filter(|(k2, q, w)| k2 != key && !q.contains('#') && session_value(w) == session_value(v) && (base == q || base.starts_with(&format!("{}/", q)) || q.is_empty())).map(|(_, q, w)| (q, w)).collect();
        if let Some(first) = above.first() {
            let mut best = *first;
            for x in &above[1..] {
                if x.0.chars().count() > best.0.chars().count() {
                    best = *x;
                }
            }
            if best.1.get("verdict") == v.get("verdict") {
                continue;
            }
        }
        let (new, changed, gone) = verdict_changes(v, p);
        if is_stale && new.is_empty() && changed.is_empty() && gone.is_empty() {
            continue;
        }
        if is_stale && verdict_target_deleted(p, root) {
            deleted_paths.push(format!("/{p}"));
            continue;
        }
        if is_stale && shown >= STALE_CAP {
            capped += 1;
            continue;
        }
        let when = when_ago(now() - v.get("time").and_then(Value::as_f64).unwrap_or_else(now));
        let desc = tree_description(p);
        let slash = if !p.contains('#') && Path::new(if base.is_empty() { "." } else { base }).is_dir() { "/" } else { "" };
        let note = v.get("note").filter(|n| truthy(n)).map_or(String::new(), |n| format!(" {}", py_s(Some(n))));
        print(&format!("  /{}{} [{}]{}", p, slash, py_s(v.get("verdict")), note));
        print(&format!("      session {}, {} ago ({}){}{}", or_s(v, "session", "none"), when, or_s(v, "script", "?"), verdict_provenance(v), if desc.is_empty() { String::new() } else { format!(" | tree: {}", desc) }));
        if !(new.is_empty() && changed.is_empty() && gone.is_empty()) {
            let all: Vec<String> = new.iter().chain(&changed).chain(&gone).take(6).map(|f| format!("/{}", f)).collect();
            print(&format!("      [STALE VERDICT] {}: {}", stale_counts(&new, &changed, &gone), all.join(", ")));
        }
        shown += 1;
    }
    if capped > 0 {
        print(&format!("  (... and {} more stale verdict(s); use '@VERDICTS session <name>' or '@VERDICTS find <words>' to narrow)", capped));
    }
    if !deleted_paths.is_empty() {
        let sample: Vec<&str> = deleted_paths.iter().take(5).map(String::as_str).collect();
        let more = if deleted_paths.len() > 5 { format!(" (+{} more)", deleted_paths.len() - 5) } else { String::new() };
        print(&format!("  ({} stale verdict(s) on deleted paths collapsed: {}{} — run '@VERDICTS prune-deleted' to remove them)", deleted_paths.len(), sample.join(", "), more));
    }
    if hidden_other_stale > 0 {
        print(&format!("  ({} stale verdict(s) in other sessions hidden; '@VERDICTS stale all' lists all)", hidden_other_stale));
    }
    if shown == 0 && deleted_paths.is_empty() && hidden_other_stale == 0 {
        print("  (none)");
    }
}

static SSH_REMOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\w.-]+@([^:/]+):(.+)$").unwrap());
static SCHEME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-zA-Z+]+://").unwrap());
static DOT_GIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\.git/?$").unwrap());
static LINK_DECL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([A-Za-z0-9_.-]+)::\s*(.+?)\s*->\s*(.+)$").unwrap());

/// One spelling per repository: https://host/owner/repo(.git), ssh://git@host/owner/repo and git@host:owner/repo all become host/owner/repo, in lower case.
pub fn norm_remote(url: &str) -> String {
    let u = url.trim();
    let (host, path) = if let Some(m) = SSH_REMOTE.captures(u) {
        (m[1].to_string(), m[2].to_string())
    } else {
        let u = SCHEME.replace(u, "").to_string();
        let u = u.split_once('@').map_or(u.clone(), |(_, r)| r.to_string());
        let (h, p) = u.split_once('/').map_or((u.clone(), String::new()), |(h, p)| (h.to_string(), p.to_string()));
        (h.split(':').next().unwrap().to_string(), p)
    };
    let path = DOT_GIT.replace(path.trim_matches('/'), "").to_string();
    if !host.is_empty() && !path.is_empty() { format!("{}/{}", host, path).to_lowercase() } else { String::new() }
}

/// {remote name: normalized identity} of a git checkout, in git's order; empty when the folder has none.
pub fn folder_remotes(root: &str) -> Vec<(String, String)> {
    let (rc, out, _) = run_git(&["-C", root, "remote", "-v"]);
    let mut found: Vec<(String, String)> = Vec::new();
    if rc == 0 {
        for line in py_splitlines(&out) {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                let ident = norm_remote(parts[1]);
                match found.iter_mut().find(|f| f.0 == parts[0]) {
                    Some(f) => f.1 = ident,
                    None => found.push((parts[0].to_string(), ident)),
                }
            }
        }
    }
    found
}

/// (fingerprints, attach name, the copy compared against) for a link's upstream anchor, read from this machine's attached copy of that repository; fingerprints are None when no attached copy or no such anchor exists.
pub fn link_fingerprint(link: &Value) -> (Option<Map<String, Value>>, Option<String>, String) {
    let folders = attached_folders();
    let remote = py_s(link.get("remote"));
    // Comment (decision): the upstream project is found by its remote identity, never by the attach name, which is this machine's own label for its copy
    let mut names: Vec<&String> = folders.keys().collect();
    names.sort();
    let name = names.into_iter().find(|n| {
        let p = folders[n.as_str()].get("path").and_then(Value::as_str).unwrap_or("");
        !p.is_empty() && Path::new(p).is_dir() && folder_remotes(p).iter().any(|r| r.1 == remote)
    });
    let Some(name) = name.cloned() else {
        return (None, None, format!("no attached folder on this machine has the remote {} (attach your copy with @ATTACH <name> inspect <path>)", remote));
    };
    let path = folders[&name]["path"].as_str().unwrap_or("").to_string();
    let (rc, out, _) = run_git(&["-C", &path, "log", "-1", "--format=%h, %cr"]);
    let copy = if rc == 0 && !out.trim().is_empty() { format!("your copy '{}' (last commit {})", name, out.trim()) } else { format!("your copy '{}'", name) };
    let inv = attached_inventory(&name, link.get("anchor").and_then(Value::as_str).unwrap_or(""));
    let fp = inv.filter(|m| !m.is_empty()).map(|m| m.into_iter().map(|(k, h)| (k.splitn(2, "::").nth(1).unwrap_or("").to_string(), h)).collect());
    (fp, Some(name), copy)
}

/// ('needs review' | 'needs change' | 'confirmed' | 'unavailable', the copy compared against).
pub fn link_state(link: &Value) -> (String, String) {
    let (inv, _, copy) = link_fingerprint(link);
    let Some(inv) = inv else { return ("unavailable".into(), copy) };
    if link.get("state").and_then(Value::as_str) == Some("needs change") {
        return ("needs change".into(), copy);
    }
    let same = link.get("fingerprint") == Some(&Value::Object(inv));
    ((if same { "confirmed" } else { "needs review" }).into(), copy)
}

/// @VERDICT link:<name> | declare | <attached name>::<file or file#symbol> -> <paths here> [| remote <name>], then | confirmed | <note>, | needs change | <note> or | clear: a project-shared link to a contract in another project, kept under 'links' in verdicts.json apart from the per-chat verdicts.
pub fn record_link(data: &mut Value, name: &str, parts: &[String]) {
    if data.get("links").is_none() {
        data["links"] = json!({});
    }
    let word = parts.get(1).map_or(String::new(), |w| w.to_lowercase());
    let note = parts.iter().skip(2).filter(|p| !p.to_lowercase().starts_with("remote ")).cloned().collect::<Vec<_>>().join(" | ");
    if name.is_empty() || word.is_empty() {
        print("  [LINK REFUSED] expected '@VERDICT link:<name> | declare | <attached name>::<anchor> -> <paths here>', or '| confirmed | <note>', '| needs change | <note>', '| clear'");
        return;
    }
    if word == "declare" {
        let Some(m) = LINK_DECL.captures(parts.get(2).map_or("", String::as_str)) else {
            print("  [LINK REFUSED] declare needs '<attached name>::<file or file#symbol> -> <paths in this project, separated by commas>'");
            return;
        };
        let folders = attached_folders();
        let Some(key) = folders.keys().find(|k| k.to_lowercase() == m[1].to_lowercase()).cloned() else {
            print(&format!("  [LINK REFUSED] no attached folder named '{}' on this machine (attach it first: @ATTACH <name> inspect <path>)", &m[1]));
            return;
        };
        let remotes = folder_remotes(folders[&key].get("path").and_then(Value::as_str).unwrap_or(""));
        let want = parts.iter().skip(3).find(|p| p.to_lowercase().starts_with("remote ")).map(|p| after_word(p).trim().to_string());
        // Comment (decision): the upstream is an explicitly chosen canonical remote; with several remotes and none named the link is refused rather than guessed from 'origin'
        let ident = match want.filter(|w| !w.is_empty()) {
            Some(w) => remotes.iter().find(|r| r.0 == w).map(|r| r.1.clone()),
            None => {
                let distinct: BTreeSet<&String> = remotes.iter().map(|r| &r.1).collect();
                if distinct.len() == 1 { remotes.first().map(|r| r.1.clone()) } else { None }
            }
        };
        let Some(ident) = ident.filter(|i| !i.is_empty()) else {
            let mut names: Vec<&str> = remotes.iter().map(|r| r.0.as_str()).collect();
            names.sort();
            let joined = names.join(", ");
            print(&format!("  [LINK REFUSED] name the upstream remote of '{}' with '| remote <name>' (its remotes: {})", key, if joined.is_empty() { "none: it is not a git checkout with a remote".to_string() } else { joined }));
            return;
        };
        let down: Vec<String> = m[3].split(',').filter(|d| !d.trim().is_empty()).map(|d| d.trim().replace('\\', "/").trim_matches('/').to_string()).collect();
        let anchor = m[2].trim().trim_start_matches('/').to_string();
        let mut link = json!({"remote": ident, "anchor": anchor, "downstream": down, "state": "confirmed", "note": "declared", "session": sess(), "script": script(), "time": now()});
        let (inv, _, copy) = link_fingerprint(&link);
        let Some(inv) = inv else {
            print(&format!("  [LINK REFUSED] {} is not an existing file or resolvable file#symbol in {}", anchor, copy));
            return;
        };
        link["fingerprint"] = Value::Object(inv);
        data["links"][name] = link;
        print(&format!("  [LINK DECLARED] {}: {} {} -> {} (confirmed against {})", name, ident, anchor, down.join(", "), copy));
        return;
    }
    let Some(mut link) = data["links"].get(name).cloned().filter(|l| !l.is_null()) else {
        print(&format!("  [LINK REFUSED] no link named '{}' in this project (declare it first)", name));
        return;
    };
    let with_note = if note.is_empty() { String::new() } else { format!(" - {}", note) };
    match word.as_str() {
        "clear" => {
            data["links"].as_object_mut().unwrap().remove(name);
            print(&format!("  [LINK CLEARED] {}", name));
        }
        "confirmed" | "confirm" => {
            let (inv, _, copy) = link_fingerprint(&link);
            let Some(inv) = inv else {
                print(&format!("  [LINK REFUSED] cannot confirm {}: its anchor {} was not found in {}", name, py_s(link.get("anchor")), copy));
                return;
            };
            for (k, v) in [("fingerprint", Value::Object(inv)), ("state", json!("confirmed")), ("note", json!(note)), ("session", json!(sess())), ("script", json!(script())), ("time", json!(now()))] {
                link[k] = v;
            }
            data["links"][name] = link;
            print(&format!("  [LINK CONFIRMED] {} against {}{}", name, copy, with_note));
        }
        "needs change" | "needs-change" => {
            // Comment (decision): the confirmed fingerprint stays, so the link keeps asking for attention until someone confirms it after the downstream work; editing the downstream code never clears it
            for (k, v) in [("state", json!("needs change")), ("note", json!(note)), ("session", json!(sess())), ("script", json!(script())), ("time", json!(now()))] {
                link[k] = v;
            }
            data["links"][name] = link;
            print(&format!("  [LINK NEEDS CHANGE] {}{}", name, with_note));
        }
        _ => print(&format!("  [LINK REFUSED] a link verdict is declare, confirmed, needs change or clear, not '{}'", word)),
    }
}

fn project_links() -> Map<String, Value> {
    load_json(&verdicts_path(), json!({})).get("links").and_then(Value::as_object).cloned().unwrap_or_default()
}

/// @VERDICTS links: every project-shared link with its state and the copy it was compared against.
pub fn list_links() {
    let links = project_links();
    print("\n=== LINKS (project-shared, kept in the project's verdicts.json) ===");
    if links.is_empty() {
        print("  (none)");
        return;
    }
    let mut names: Vec<&String> = links.keys().collect();
    names.sort();
    for name in names {
        let link = &links[name];
        let (state, copy) = link_state(link);
        print(&format!("  {} [{}] {} {} -> {}", name, state.to_uppercase(), py_s(link.get("remote")), py_s(link.get("anchor")), strs(link.get("downstream")).join(", ")));
        let note = link.get("note").filter(|n| truthy(n)).map_or(String::new(), |n| format!(": {}", py_s(Some(n))));
        print(&format!("      last verdict by {}{} | compared against {}", or_s(link, "session", "?"), note, copy));
    }
}

/// (name, link, state, compared copy, downstream paths) of one link due.
pub type LinkDue = (String, Value, String, String, Vec<String>);

/// The links whose notice this chat gets (signal link-due, footer LINK): only links whose downstream paths this chat's write scope covers, and only while they need review (the upstream anchor changed since it was confirmed) or a change (until someone confirms it again).
pub fn links_due() -> Vec<LinkDue> {
    let links = project_links();
    let Some(me) = sess().filter(|s| !s.is_empty()) else { return Vec::new() };
    if links.is_empty() {
        return Vec::new();
    }
    let sessions = load_json(&sessions_path(), json!({}));
    let sc = strs(sessions.get(&me).and_then(|s| s.get("scope")).and_then(|s| s.get("paths")));
    let mut names: Vec<&String> = links.keys().collect();
    names.sort();
    let mut out = Vec::new();
    for name in names {
        let link = &links[name];
        let down = strs(link.get("downstream"));
        if !down.iter().any(|d| sc.iter().any(|s| path_in(d, s) || path_in(s, d))) {
            continue;
        }
        let (state, copy) = link_state(link);
        if state == "needs review" || state == "needs change" {
            out.push((name.clone(), link.clone(), state, copy, down));
        }
    }
    out
}

/// Footer rule LINK (signal link-due): one line per link due; it never says the downstream code is broken.
pub fn _foot_link(_why: &str) -> FootText {
    let mut out = Vec::new();
    for (name, link, state, copy, down) in links_due() {
        if state == "needs review" {
            out.push(format!("LINK {} NEEDS REVIEW: {} in {} changed since this project last confirmed it (compared against {}); used here by {}; no compatibility conclusion is made: read the change, then @VERDICT link:{} | confirmed | <why it still holds> or | needs change | <what must change>", name, py_s(link.get("anchor")), py_s(link.get("remote")), copy, down.join(", "), name));
        } else {
            out.push(format!("LINK {} NEEDS CHANGE: {} (by {}); used here by {}; after the work, @VERDICT link:{} | confirmed | <note>", name, or_s(&link, "note", "no note"), or_s(&link, "session", "?"), down.join(", "), name));
        }
    }
    FootText::Many(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    #[test]
    fn verdict_target_deleted_detects_missing_paths_only() {
        let dir = std::env::temp_dir().join(format!("verdict-del-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(dir.join("alive.rs"), "fn main() {}\n").unwrap();
        assert!(!verdict_target_deleted("alive.rs", &dir));
        assert!(!verdict_target_deleted("alive.rs#main", &dir));
        assert!(!verdict_target_deleted("", &dir));
        assert!(!verdict_target_deleted("no-such-attached-folder::/src/a.rs", &dir), "a file of an attached folder is not looked up in this project");
        assert!(verdict_target_deleted("gone.rs", &dir));
        assert!(verdict_target_deleted("gone_dir/file.rs#sym", &dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn remotes_and_dates_match_python() {
        let d = json!({
            "urls": ["https://GitHub.com/Owner/Repo.git", "git@github.com:owner/repo.git", "ssh://git@host:22/o/r/", "https://user@host/o/r", "", "host", "file:///x/y.git", " git@h:o/r.git/ "],
            "times": [0.0, 86399.0, 951782400.0, 1766275200.5, 4102444800.0]
        });
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let py = format!("import sys, json, time; sys.path.insert(0, {:?} + '/archive'); import harness as h\nd = json.load(sys.stdin)\nprint(json.dumps({{'remotes': [h.norm_remote(u) for u in d['urls']], 'dates': [time.strftime('%Y-%m-%d', time.gmtime(t)) for t in d['times']]}}))", root);
        let Ok(mut child) = Command::new("python3").arg("-c").arg(&py).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else { return };
        child.stdin.take().unwrap().write_all(d.to_string().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let got = json!({
            "remotes": d["urls"].as_array().unwrap().iter().map(|u| norm_remote(u.as_str().unwrap())).collect::<Vec<_>>(),
            "dates": d["times"].as_array().unwrap().iter().map(|t| utc_date(t.as_f64().unwrap())).collect::<Vec<_>>()
        });
        for k in want.as_object().unwrap().keys() {
            assert_eq!(got[k], want[k], "field {}", k);
        }
    }
}
