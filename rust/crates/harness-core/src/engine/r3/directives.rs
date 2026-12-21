// /port-r2/rust/crates/harness-core/src/engine/r3/directives.rs
// harness.py 14232-14471: @AGENT_ALLOW, @INSPECT, @ATTACH and @PEER, each changed only on the user's answer at the terminal.

use super::stubs::*;
use super::peers::*;
use super::*;
use super::util::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::LazyLock;

/// os.path.expanduser: a leading ~ (alone or before a separator) becomes the home folder.
pub fn expanduser(p: &str) -> String {
    match p.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') || rest.starts_with('\\') => format!("{}{rest}", expand_home()),
        _ => p.to_string(),
    }
}

fn unquote(s: &str) -> String {
    s.trim().trim_matches('"').trim_matches('\'').to_string()
}

fn said_yes(ans: &str) -> bool {
    ["", "y", "yes"].contains(&ans.trim().to_lowercase().as_str())
}

fn clean_name(s: &str) -> String {
    static RX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^A-Za-z0-9_.-]+").unwrap());
    RX.replace_all(s, "-").trim_matches('-').to_string()
}

fn doc_of(path: &str, key: &str) -> Value {
    let d = load_json(Path::new(path), json!({key: {}}));
    let mut d = if truthy(&d) { d } else { json!({key: {}}) };
    if !d[key].is_object() {
        d[key] = json!({});
    }
    d
}

fn sorted_items(m: &Value) -> Vec<(String, Value)> {
    let mut v: Vec<(String, Value)> = m.as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

fn find_key(m: &Value, name: &str) -> Option<String> {
    m.as_object().and_then(|o| o.keys().find(|k| k.to_lowercase() == name.to_lowercase()).cloned())
}

fn info_path(info: &Value) -> String {
    if info.is_object() { py_str(vget(info, "path")) } else if truthy(info) { py_str(info) } else { String::new() }
}

/// Runs f under the peer-bus lock; a lock that cannot be had is printed, and f does not run.
// Comment (workaround): Python's file_lock raised out of the directive; here its error is printed and nothing changes
fn under_peer_lock(f: impl FnOnce()) -> bool {
    match peer_bus_lock() {
        Ok(_l) => {
            f();
            true
        }
        Err(e) => {
            println!("  {e}");
            false
        }
    }
}

/// @AGENT_ALLOW <program> [<argument pattern>] | list | clear: the in-script form of --agent-allow; only the user's answer at the terminal changes this project's agent-mode @RUN allowlist.
pub fn agent_allow_directive(p: &Value) {
    let raw = vtext(vget(p, "agent_allow")).trim().to_string();
    let mut data = load_json(Path::new(&agent_allow_path()), json!({"entries": []}));
    if !truthy(&data) {
        data = json!({"entries": []});
    }
    let show = |data: &Value| {
        println!("  [AGENT_ALLOW] allowlist for {}:", abspath("."));
        let es = vget(data, "entries").as_array().cloned().unwrap_or_default();
        for e in &es {
            let args = vget(e, "args");
            println!("    {}  {}", py_str(vget(e, "exe")), if truthy(args) { py_str(args) } else { "(no arguments)".into() });
        }
        if es.is_empty() {
            println!("    (empty: agent mode refuses every @RUN)");
        }
    };
    if raw.is_empty() || raw.to_lowercase() == "list" {
        return show(&data);
    }
    if agent_mode() {
        println!("  [AGENT_ALLOW REFUSED] auto-shell cannot change its own allowlist; ask the user to send @AGENT_ALLOW in a chat script.");
        return;
    }
    if truthy(vget(p, "side")) || truthy(vget(p, "repeatable")) {
        println!("  [AGENT_ALLOW REFUSED] a @SIDE or @REPEATABLE script cannot change the allowlist. Nothing changed.");
        return;
    }
    let (question, change): (String, Option<(String, String)>) = if raw.to_lowercase() == "clear" {
        ("\nThe AI asks to CLEAR this project's agent-mode allowlist.\nPress Enter to agree, or type n to cancel: ".into(), None)
    } else {
        let mut bits = raw.splitn(2, char::is_whitespace);
        let exe = bits.next().unwrap_or("").to_string();
        let pattern = bits.next().map(|s| s.trim_start().to_string()).unwrap_or_default();
        if exe.contains('/') || exe.contains('\\') {
            println!("  [AGENT_ALLOW REFUSED] give the program by name (for example pytest), not by path. Nothing changed.");
            return;
        }
        // Comment (workaround): Python checked the pattern with re.compile; the regex crate's syntax is the nearest check here (it has no lookaround), and its error text differs
        if let Err(e) = Regex::new(&pattern) {
            println!("  [AGENT_ALLOW REFUSED] the argument pattern is not a valid regular expression ({e}). Nothing changed.");
            return;
        }
        let low = exe.to_lowercase();
        let name = low.strip_suffix(".exe").map(|s| s.to_string()).unwrap_or(low.clone());
        let q = format!("\nThe AI asks to allow auto-shell to run '{name}' with arguments matching '{}' in {}.\n  What this is: it lets the auto-shell AI run that program through the harness, with no shell; the arguments must match the pattern in full.\n  If you agree: the AI can run it on its own in this project until you clear the list (@AGENT_ALLOW clear).\nPress Enter to agree, or type n to cancel: ", if pattern.is_empty() { "(none)" } else { &pattern }, abspath("."));
        (q, Some((name, pattern)))
    };
    // Comment (decision): only the user's answer at the terminal widens or clears the agent-mode allowlist, so an AI can never grant itself a command
    let Some(ans) = ask_console(&question, true) else {
        println!("  [AGENT_ALLOW NOT CHANGED] it needs you at a terminal to answer. Nothing changed.");
        return;
    };
    if !said_yes(&ans) {
        println!("  [AGENT_ALLOW NOT CHANGED] you answered no.");
        return;
    }
    makedirs(&g(&HARNESS_DIR));
    data["entries"] = match change {
        None => json!([]),
        Some((n, pt)) => {
            let mut kept: Vec<Value> = vget(&data, "entries").as_array().cloned().unwrap_or_default().into_iter().filter(|e| !(e["exe"] == n.as_str() && e["args"] == pt.as_str())).collect();
            kept.push(json!({"exe": n, "args": pt}));
            json!(kept)
        }
    };
    let _ = save_json(Path::new(&agent_allow_path()), &data);
    show(&data);
}

/// @INSPECT on|off <folder> | list: the in-script form of --inspect; only the user's answer at the terminal changes the registry.
pub fn inspect_directive(p: &Value) {
    let raw = vtext(vget(p, "inspect")).trim().to_string();
    let mut reg = load_json(Path::new(&inspect_registry_path()), json!({}));
    if !reg.is_object() {
        reg = json!({});
    }
    if raw.is_empty() || raw.to_lowercase() == "list" {
        let mut keys: Vec<String> = reg.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        println!("  [INSPECT] {} folder(s) in inspect mode{}", keys.len(), if keys.is_empty() { String::new() } else { format!(": {}", keys.join(", ")) });
        return;
    }
    if agent_mode() {
        println!("  [INSPECT REFUSED] auto-shell cannot switch inspect mode; ask the user to send @INSPECT in a chat script.");
        return;
    }
    if truthy(vget(p, "side")) || truthy(vget(p, "repeatable")) {
        println!("  [INSPECT REFUSED] a @SIDE or @REPEATABLE script cannot change inspect mode. Nothing changed.");
        return;
    }
    static RX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(on|off)\s+(.+)$").unwrap());
    let m = RX.captures(&raw).map(|c| (c[1].to_lowercase(), c[2].to_string()));
    let Some((mode, folder)) = m.filter(|(_, f)| isdir(&expanduser(&unquote(f)))) else {
        println!("  [INSPECT REFUSED] expected @INSPECT on|off <existing project folder>, or @INSPECT list.");
        return;
    };
    let full = normcase(&abspath(&expanduser(&unquote(&folder))));
    // Comment (decision): only the user's answer at the terminal changes inspect mode, in both directions, so an AI can neither leave a folder it must not touch nor lift the protection
    let Some(ans) = ask_console(&format!("\nThe AI asks to switch inspect mode {} for {full}.\n  What this is: inspect mode makes the harness treat that folder as read-only: all its state is kept outside it, and edits, @RUN, git changes and undo there are refused.\n  If you agree: the setting is saved on this machine and stays until switched again (ON protects the folder, OFF lets the harness write there).\nPress Enter to agree, or type n to cancel: ", mode.to_uppercase()), true) else {
        println!("  [INSPECT NOT CHANGED] it needs you at a terminal to answer. Nothing changed.");
        return;
    };
    if said_yes(&ans) {
        if mode == "on" {
            reg[&full] = json!(true);
        } else {
            reg.as_object_mut().unwrap().remove(&full);
        }
        makedirs(&dirname(&inspect_registry_path()));
        let _ = save_json(Path::new(&inspect_registry_path()), &reg);
        println!("  [INSPECT {}] {full}", mode.to_uppercase());
    } else {
        println!("  [INSPECT NOT CHANGED] you answered no.");
    }
}

pub fn folders_path() -> String {
    join(&[&peer_dir(), "folders.json"])
}

/// @ATTACH <name> inspect|normal <path> | list | remove <name>: the folders a session may work with, each with a mode; only the user's answer at the terminal changes the list.
pub fn attach_directive(p: &Value) {
    let raw = vtext(vget(p, "attach")).trim().to_string();
    let doc = doc_of(&folders_path(), "folders");
    let folders = doc["folders"].clone();
    if raw.is_empty() || raw.to_lowercase() == "list" {
        let items = sorted_items(&folders);
        if items.is_empty() {
            println!("  [ATTACH] none attached (attach with: @ATTACH <name> inspect|normal <path>)");
            return;
        }
        println!("  [ATTACH] {} attached:", items.len());
        for (n, info) in items {
            println!("    {n} -> {} ({})", py_str(vget(&info, "path")), py_str(vget(&info, "mode")));
        }
        return;
    }
    if agent_mode() {
        println!("  [ATTACH REFUSED] auto-shell cannot attach or change folders; ask the user to send @ATTACH in a chat script.");
        return;
    }
    if truthy(vget(p, "side")) || truthy(vget(p, "repeatable")) {
        println!("  [ATTACH REFUSED] a @SIDE or @REPEATABLE script cannot change attached folders. Nothing changed.");
        return;
    }
    static RM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:remove|rm|detach)\s+(\S+)\s*$").unwrap());
    if let Some(c) = RM.captures(&raw) {
        let Some(name) = find_key(&folders, &c[1]) else {
            println!("  [ATTACH NOT FOUND] {}", &c[1]);
            return;
        };
        let Some(ans) = ask_console(&format!("\nThe AI asks to detach folder '{name}'.\nPress Enter to agree, or type n to keep it: "), true) else {
            println!("  [ATTACH NOT CHANGED] it needs you at a terminal to answer. Nothing changed.");
            return;
        };
        if said_yes(&ans) {
            if under_peer_lock(|| {
                let mut d2 = doc_of(&folders_path(), "folders");
                d2["folders"].as_object_mut().unwrap().remove(&name);
                let _ = save_json(Path::new(&folders_path()), &d2);
            }) {
                println!("  [ATTACH REMOVED] {name}");
            }
        } else {
            println!("  [ATTACH NOT CHANGED] you answered no; '{name}' stays attached.");
        }
        return;
    }
    static ADD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(\S+)\s+(inspect|normal)\s+(.+)$").unwrap());
    let Some(c) = ADD.captures(&raw) else {
        println!("  [ATTACH REFUSED] expected @ATTACH <name> inspect|normal <path>, @ATTACH list, or @ATTACH remove <name>.");
        return;
    };
    let name = clean_name(&c[1]);
    let mode = c[2].to_lowercase();
    let target = abspath(&unquote(&c[3]));
    if name.is_empty() || !isdir(&target) {
        println!("  [ATTACH REFUSED] name '{}' invalid or folder does not exist: {}", &c[1], c[3].trim());
        return;
    }
    let cur = find_key(&folders, &name);
    if let Some(k) = &cur {
        if _norm_ws(&vtext(vget(&folders[k], "path"))) == _norm_ws(&target) && folders[k]["mode"] == mode.as_str() {
            println!("  [ATTACH] '{k}' is already attached as {mode} -> {target}; nothing to ask");
            return;
        }
    }
    // Comment (decision): a script can propose a folder and its mode, but only the user's answer at the terminal creates or changes it, so an AI can never turn an inspect folder into a normal one by itself
    let Some(ans) = ask_console(&format!("\nThe AI asks to attach folder '{name}' as {} -> {target}.\n  What this is: an attached folder lets this session read that folder by name (INSPECT = read only; NORMAL = it may also edit files you have claimed there).\n  If you agree: the folder is listed on this machine until you detach it; nothing in the folder changes by attaching.\nPress Enter to agree, or type n to cancel: ", mode.to_uppercase()), true) else {
        println!("  [ATTACH NOT CHANGED] it needs you at a terminal to answer. Nothing changed.");
        return;
    };
    if said_yes(&ans) {
        let key = cur.unwrap_or(name);
        if !under_peer_lock(|| {
            let mut d2 = doc_of(&folders_path(), "folders");
            d2["folders"][&key] = json!({"path": target, "mode": mode, "added_at": now()});
            let _ = save_json(Path::new(&folders_path()), &d2);
        }) {
            return;
        }
        println!("  [ATTACH REGISTERED] {key} -> {target} ({mode})");
        // Comment (decision): a chat read @HELP ATTACH as 'attached folders are read-only' and wrote a normal attached folder's files through @RUN instead (2026-12-18); the registration now says what the mode allows and how
        let k = &key;
        println!("  -> {}", if mode == "inspect" { format!("read only: @GREP, @FIND, @LIST_DIR, @LIST_RECURSIVE and @PROBE with '{k}::' paths; nothing is written there") } else { format!("read with '{k}::' paths, and edit there the harness way: @SCOPE <aim> | {k}::/<path>, then @FILE {k}::/<path> with @HUNK, or @NEW_FILE {k}::/<path> (journaled outside the folder, undone with @UNDO <n> | {k}::); never write its files through @RUN") });
    } else {
        println!("  [ATTACH NOT CHANGED] you answered no; nothing attached.");
    }
}

/// @PEER <alias> <workspace_path> | list | remove <alias>: register, list, or remove peer workspaces inside a script with user confirmation at the terminal.
pub fn peer_directive(p: &Value) {
    let raw = vtext(vget(p, "peer")).trim().to_string();
    if raw.is_empty() || raw.to_lowercase() == "list" {
        let items = sorted_items(&doc_of(&peers_path(), "peers")["peers"]);
        if items.is_empty() {
            println!("  [PEER] none registered (register with: @PEER <alias> <workspace_path>)");
            return;
        }
        println!("  [PEER] {} registered:", items.len());
        for (alias, info) in items {
            println!("    {alias} -> {}", info_path(&info));
        }
        return;
    }
    if agent_mode() {
        println!("  [PEER REFUSED] auto-shell cannot register or remove peer workspaces; ask the user to run @PEER in a chat script.");
        return;
    }
    if truthy(vget(p, "side")) || truthy(vget(p, "repeatable")) {
        println!("  [PEER REFUSED] a @SIDE or @REPEATABLE script cannot change peer registrations. Nothing changed.");
        return;
    }
    static RM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:remove|rm|delete)\s+(\S+)\s*$").unwrap());
    if let Some(c) = RM.captures(&raw) {
        let alias = clean_name(&c[1]);
        let Some(victim) = find_key(&doc_of(&peers_path(), "peers")["peers"], &alias) else {
            println!("  [PEER NOT FOUND] {alias}");
            return;
        };
        let Some(ans) = ask_console(&format!("\nThe AI asks to remove peer workspace '{victim}'.\nPress Enter to agree, or type n to keep it: "), true) else {
            println!("  [PEER NOT CHANGED] it needs you at a terminal to answer. Nothing changed.");
            return;
        };
        if said_yes(&ans) {
            let mut gone: Option<String> = None;
            if under_peer_lock(|| {
                let mut doc = doc_of(&peers_path(), "peers");
                gone = find_key(&doc["peers"], &alias);
                if let Some(v) = &gone {
                    doc["peers"].as_object_mut().unwrap().remove(v);
                    let _ = save_json(Path::new(&peers_path()), &doc);
                }
            }) {
                println!("  [PEER REMOVED] {}", gone.unwrap_or_else(|| "None".into()));
            }
        } else {
            println!("  [PEER NOT CHANGED] you answered no; '{victim}' stays registered.");
        }
        return;
    }
    static ADD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\S+)\s+(.+)$").unwrap());
    let Some(c) = ADD.captures(&raw) else {
        println!("  [PEER REFUSED] expected @PEER <alias> <workspace_path>, @PEER list, or @PEER remove <alias>.");
        return;
    };
    let alias = clean_name(&c[1]);
    let target_ws = abspath(&unquote(&c[2]));
    if alias.is_empty() || !isdir(&target_ws) {
        println!("  [PEER REFUSED] alias '{}' invalid or workspace folder does not exist: {}", &c[1], c[2].trim());
        return;
    }
    let peers = doc_of(&peers_path(), "peers")["peers"].clone();
    let existing = find_key(&peers, &alias);
    if let Some(k) = &existing {
        let cur_p = info_path(&peers[k]);
        if _norm_ws(&cur_p) == _norm_ws(&target_ws) {
            println!("  [PEER] '{k}' is already registered -> {cur_p}; nothing to ask");
            return;
        }
    }
    // Comment (decision): a script can propose a peer workspace link, but only the user's answer at the terminal creates or updates it
    let Some(ans) = ask_console(&format!("\nThe AI asks to register peer workspace '{alias}' -> {target_ws}.\n  What this is: a peer workspace lets sessions in two project folders send each other messages.\n  If you agree: the link is saved on this machine; nothing in either project changes, and you can remove it with @PEER remove.\nPress Enter to agree, or type n to cancel: "), true) else {
        println!("  [PEER NOT CHANGED] it needs you at a terminal to answer. Nothing changed.");
        return;
    };
    if said_yes(&ans) {
        let key_name = existing.unwrap_or(alias);
        if under_peer_lock(|| {
            let mut doc = doc_of(&peers_path(), "peers");
            doc["peers"][&key_name] = json!({"path": target_ws, "added_at": now()});
            let _ = save_json(Path::new(&peers_path()), &doc);
        }) {
            println!("  [PEER REGISTERED] {key_name} -> {target_ws}");
        }
    } else {
        println!("  [PEER NOT CHANGED] you answered no; nothing registered.");
    }
}
