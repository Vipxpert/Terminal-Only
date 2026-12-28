// /llm_harness/rust/crates/harness-core/src/engine/r3/trustcli.rs
// harness.py 19493-19714: the user's --trust (on with a checkpoint and maybe a sandbox, off, show, review), --rules and --agent-allow.

use super::stubs::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;

fn args_after(flag: &str) -> Vec<String> {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let i = args.iter().position(|a| a == flag).unwrap_or(0);
    let (mut rest, mut j) = (vec![], i + 1);
    while j < args.len() {
        if args[j] == "--workspace" {
            j += 2;
            continue;
        }
        rest.push(args[j].clone());
        j += 1;
    }
    rest
}

/// When --trust off runs on a clean checkpoint branch with 0 commits ahead of its base, switch back to base and delete the empty branch. -> true if cleaned up.
fn cleanup_empty_checkpoint(cp: &Value) -> bool {
    if g(&MODE) != "git" {
        return false;
    }
    let br = py_str(vget(cp, "branch"));
    let base = py_str(vget(cp, "base"));
    if br.is_empty() || base.is_empty() || br == base {
        return false;
    }
    let cur = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1.trim().to_string();
    if cur != br {
        return false;
    }
    let ahead = run_git(&["rev-list", "--count", &format!("{base}..{br}")]).1.trim().to_string();
    if ahead != "0" {
        return false;
    }
    let excl = format!(":(exclude){}", g(&WORKSPACE_NOTES_DIR));
    let dirty = run_git(&["status", "--porcelain", "--", ".", excl.as_str()]).1;
    if !dirty.trim().is_empty() {
        return false;
    }
    let parked = park_tokens(&run_git(&["diff", "--name-only", "HEAD", &base]).1.lines().map(String::from).collect::<Vec<_>>());
    let (code, _, _) = run_git(&["checkout", &base]);
    if truthy(&parked) {
        unpark_tokens(&parked, code == 0);
    }
    if code != 0 {
        return false;
    }
    let _ = run_git(&["branch", "-d", &br]);
    println!("  [CHECKPOINT] empty checkpoint {br} had no commits, so switched back to {base} and deleted it");
    true
}

/// User-only command: harness.py --workspace <folder> --trust <session> [hours] [--sandbox <docker image> | --no-sandbox] | off | show | review.
pub fn trust_cli() {
    let mut rest = args_after("--trust");
    // Comment (invariant): only the person at the terminal turns trust on; a run from a host chat (agent mode) is refused here, and @RUN refuses the flag too
    if agent_mode() {
        println!("  [REFUSED] --trust is the user's own switch, typed at their terminal or picked in the menu; a chat cannot set it. Nothing changed.");
        return;
    }
    let mut image: Option<String> = None;
    let no_sb = rest.iter().any(|a| a == "--no-sandbox");
    rest.retain(|a| a != "--no-sandbox");
    if let Some(k) = rest.iter().position(|a| a == "--sandbox") {
        let img = rest.get(k + 1).map(|s| s.trim().to_string()).unwrap_or_default();
        rest.drain(k..(k + 2).min(rest.len()));
        if img.is_empty() {
            println!("  [REFUSED] --sandbox needs a Docker image, for example --sandbox python:3.12-slim. Nothing changed.");
            return;
        }
        image = Some(img);
    }
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() {
        println!("usage: harness.py --workspace <project folder> --trust <session> [hours] [--sandbox <docker image>] | off | show | review | {err}");
        return;
    }
    let mut data = load_json(Path::new(&trust_path()), json!({}));
    if !data.is_object() {
        data = json!({});
    }
    let key = trust_key();
    let word = rest.first().cloned().unwrap_or_else(|| "show".into());
    let wl = word.to_lowercase();
    if wl == "off" {
        if truthy(vget(vget(&data, &key), "sandbox")) {
            sandbox_stop();
        }
        let cp = vget(vget(&data, &key), "checkpoint").clone();
        // Comment (decision): ending trust keeps its checkpoint when it holds commits or uncommitted work so the user can still review/keep/discard/roll back; an empty, clean checkpoint switches back to base and is deleted so wrap-up leaves the repo on main
        if truthy(&cp) && !cleanup_empty_checkpoint(&cp) {
            data[&key] = json!({"checkpoint": cp});
        } else {
            data.as_object_mut().unwrap().remove(&key);
        }
        makedirs(&home_dir());
        save_trust(&key, data.get(&key).cloned());
    } else if ["review", "keep", "discard", "rollback"].contains(&wl.as_str()) {
        return checkpoint_cli(&mut data, &key, &wl, &rest[1..]);
    } else if wl != "show" {
        let hours: Option<f64> = match rest.get(1) { Some(h) => Some(h.trim().parse::<f64>().unwrap_or(-1.0)), None => None };
        let rec = vget(&load_json(Path::new(&sessions_path()), json!({})), &word).clone();
        if hours.map(|h| h <= 0.0).unwrap_or(false) {
            println!("  [REFUSED] hours must be a number above 0 (leave it out for no end time). Nothing changed.");
            return;
        }
        if !truthy(&rec) {
            println!("  [REFUSED] there is no session named {word} in this project. Nothing changed.");
            return;
        }
        let host_id = trust_host_id(&rec);
        if host_id.is_empty() {
            println!("  [REFUSED] session {word} has no host chat (Claude Code, OpenCode): only a chat a host app runs can be trusted, since a pasted chat already runs every script at your terminal. Nothing changed.");
            return;
        }
        if g(&MODE) != "git" || run_git(&["rev-parse", "--verify", "--quiet", "HEAD"]).0 != 0 {
            if let Some(e) = trust_git_setup() {
                println!("  [REFUSED] trust keeps the chat's work on a git checkpoint, and {e}. Trust was not switched on.");
                return;
            }
        }
        let old_cp = vget(vget(&data, &key), "checkpoint").clone();
        let (cp, e) = checkpoint_start(&word, if truthy(&old_cp) { Some(&old_cp) } else { None });
        if let Some(e) = e {
            println!("  [REFUSED] {e}. Trust was not switched on and nothing changed.");
            return;
        }
        if truthy(vget(vget(&data, &key), "sandbox")) {
            sandbox_stop();
        }
        let (mut sb, mut auto, mut told) = (Value::Null, false, false);
        // Comment (decision): owner 2026-12-06: trust gets a sandbox by default when the project has an image that fits it and Docker answers, so the trusted chat can run its own tests in the container; --no-sandbox keeps @RUN to the allowlist, Docker missing or down only warns and trust goes on without one, and LLM_SKIP_DOCKER=1 (the test runner) keeps tests off Docker
        if image.is_none() && !no_sb && env("LLM_SKIP_DOCKER").as_deref() != Some("1") {
            let mut fit = sandbox_hint(None).0;
            // Comment (decision): Docker Desktop cannot mount a network drive, so trust in a project on sshfs (Y:) started Docker, waited, and only then fell back (Gemini's report, 2026-12-12); a project on a network drive skips the sandbox before Docker is touched
            if fit.is_some() && path_on_network(".") {
                told = true;
                print(&format!("  [NO SANDBOX] this project is on a network drive ({}), which Docker Desktop cannot mount, so trust goes on without the {} sandbox and Docker is not started: its @RUN runs only what you allow with --agent-allow, on this machine", abspath("."), fit.clone().unwrap()));
                fit = None;
            }
            // Comment (decision): inside Antigravity's Windows sandbox, docker cannot reach Docker Desktop directly (2026-12-16); with a desk tab available, the live outside-sandbox desk tab proxies Docker @RUN safely, and only without a desk does Antigravity skip Docker
            if fit.is_some() && vtext(vget(&rec, "host")).to_lowercase() == "antigravity" && !desk_available() {
                told = true;
                print(&format!("  [NO SANDBOX] Antigravity runs inside its own terminal sandbox and no desk tab is available to proxy Docker, so trust goes on without the {} sandbox: its @RUN runs only what you allow with --agent-allow, on this machine", fit.clone().unwrap()));
                fit = None;
            }
            if let Some(f) = fit {
                // Comment (decision): a minimal install offers Docker Desktop here, where it is first needed (the owner, 2026-12-10)
                if !docker_installed() && setup_interactive() && setup_ask(&format!("Docker is not installed, and the {f} sandbox for this chat needs it. Install Docker Desktop now?")) {
                    if let Some(w) = ensure_docker(180.0) {
                        print(&format!("  WARNING: {w}"));
                    }
                }
                let (up, down) = if docker_installed() { docker_up(180.0) } else { (false, "Docker is not installed".to_string()) };
                if up {
                    image = Some(f.clone());
                    auto = true;
                    print(&format!("  Docker answers, so the chat gets a sandbox with {f}, the image that fits this project (--no-sandbox keeps its @RUN to your allowlist on this machine instead)"));
                } else {
                    told = true;
                    let d = if down.is_empty() { "Docker did not answer".to_string() } else { down };
                    print(&format!("  [NO SANDBOX] {}, so trust goes on without the {f} sandbox: its @RUN runs only what you allow with --agent-allow, on this machine; once Docker runs, switch trust on again to get the sandbox", d.split_whitespace().collect::<Vec<_>>().join(" ")));
                }
            }
        }
        // Comment (decision): owner 2026-12-23: a c or p keeps the container for the same chat and image (keep.rs trust_off), and trust takes it back when it still runs with the mounts a fresh start would give; otherwise it starts anew as before
        if let Some(img) = image.clone() {
            match crate::engine::r3::sandbox::sandbox_keep_or_start(&word, &img, &abspath("."), &|s: &str| print(s)) {
                Err(e) if auto => {
                    told = true;
                    print(&format!("  [NO SANDBOX] the {img} sandbox did not start ({e}), so trust goes on without it: its @RUN runs only what you allow with --agent-allow, on this machine"));
                    image = None;
                }
                Err(e) => {
                    if let Some(c) = &cp {
                        data[&key] = json!({"checkpoint": c});
                        makedirs(&home_dir());
                        save_trust(&key, data.get(&key).cloned());
                    }
                    print(&format!("  [REFUSED] {e}. Trust was not switched on{}.", cp.as_ref().map(|c| format!(" (the project stays on its checkpoint branch {})", py_str(&c["branch"]))).unwrap_or_default()));
                    return;
                }
                Ok(_) => sb = json!({"image": img, "container": sandbox_name()}),
            }
        }
        let now_t = now();
        data[&key] = json!({"session": word, "host": if truthy(vget(&rec, "host")) { rec["host"].clone() } else { json!("agent") }, "host_session_id": host_id, "since": now_t, "until": hours.map(|h| json!(now_t + h * 3600.0)).unwrap_or(Value::Null), "sandbox": sb, "checkpoint": cp});
        makedirs(&home_dir());
        save_trust(&key, data.get(&key).cloned());
        if image.is_none() && !told {
            match sandbox_hint(None) {
                (_, Some(why)) => print(&format!("  [NO SANDBOX] its @RUN runs only what you allow with --agent-allow, on this machine ({why})")),
                (Some(_), None) => print(&format!("  [NO SANDBOX] its @RUN runs only what you allow with --agent-allow, on this machine; to let it build and test in a container instead: {}", trust_offer(&word))),
                _ => {}
            }
        }
    }
    let t = vget(&data, &key).clone();
    // Comment (invariant): --trust off keeps the checkpoint alone in the entry (no session), so an entry without a session is trust switched off, not trust with no end time
    if truthy(vget(&t, "session")) && (vget(&t, "until").is_null() || py_float(&t["until"]) > now()) {
        print(&format!("TRUST for {}: session {} ({} session {}) applies its own edits and commits {}. The harness still refuses its push, a rebase or conflicting pull, branches, tags, accounts, remotes and changes to .git, .llm_harness, .claude, .opencode, .codex and .agents, and its terminal questions wait for you. {} Switch off: --trust off", abspath("."), py_str(&t["session"]), py_str(vget(&t, "host")), py_str(&t["host_session_id"]), trust_until_text(&t), trust_run_text(&t, true)));
    } else {
        print(&format!("TRUST for {}: off (auto-shell chats hand you their edit and commit scripts)", abspath(".")));
    }
    let cp = vget(vget(&data, &key), "checkpoint").clone();
    if truthy(&cp) {
        let base = py_str(&cp["base_branch"]);
        println!("CHECKPOINT: trusted work goes to branch {}, started from {base} at {}; --trust review shows it and asks: keep it (merge into {base}), keep it and go on trusting, discard it (back to {base}, the work stays on its branch) or roll it back to one of its commits", py_str(&cp["branch"]), cprefix(&vtext(&cp["base_sha"]), 7));
    }
}

/// User-only command: harness.py --workspace <folder> --rules [list] | discard <id> project|machine [reason] | restore <id> project|machine.
pub fn rules_cli() {
    let rest = args_after("--rules");
    if agent_mode() {
        println!("  [REFUSED] --rules is the user's own command, typed at their terminal; a chat discards a rule for its own session with @RULE_DISCARD. Nothing changed.");
        return;
    }
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() {
        println!("usage: harness.py --workspace <project folder> --rules [list] | discard <id> project|machine [reason] | restore <id> project|machine | {err}");
        return;
    }
    let cat = rule_catalog(None);
    let path = join(&[&home_dir(), "rules_discarded.json"]);
    let word = rest.first().map(|w| w.to_lowercase()).unwrap_or_else(|| "list".into());
    if word == "discard" || word == "restore" {
        if rest.len() < 3 || !["project", "machine"].contains(&rest[2].to_lowercase().as_str()) {
            println!("usage: --rules discard <id> project|machine [reason] | --rules restore <id> project|machine. Nothing changed.");
            return;
        }
        let Some(rid) = cat.iter().map(|(k, _)| k).find(|r| r.to_lowercase() == rest[1].to_lowercase()).cloned() else {
            println!("  [REFUSED] there is no advisory rule named {} (standing rules can never be discarded); --rules lists them. Nothing changed.", rest[1]);
            return;
        };
        let where_ = rest[2].to_lowercase();
        let mut data = load_json(Path::new(&path), json!({}));
        if !data.is_object() {
            data = json!({});
        }
        let pkey = normcase(&abspath("."));
        let boxv: &mut Value = if where_ == "machine" {
            if !data["machine"].is_object() {
                data["machine"] = json!({});
            }
            &mut data["machine"]
        } else {
            if !data["projects"].is_object() {
                data["projects"] = json!({});
            }
            if !data["projects"][&pkey].is_object() {
                data["projects"][&pkey] = json!({});
            }
            &mut data["projects"][&pkey]
        };
        if word == "discard" {
            let why = rest[3..].join(" ");
            boxv[&rid] = json!({"why": if why.is_empty() { "the user discarded it".to_string() } else { why }, "at": now()});
        } else {
            boxv.as_object_mut().unwrap().remove(&rid);
        }
        makedirs(&home_dir());
        let _ = save_json(Path::new(&path), &data);
        println!("  [RULE {}] {rid} for {}", if word == "discard" { "DISCARDED" } else { "RESTORED" }, if where_ == "machine" { "this machine (every project)".to_string() } else { format!("this project ({})", abspath(".")) });
    } else if word != "list" {
        println!("usage: --rules [list] | discard <id> project|machine [reason] | restore <id> project|machine. Nothing changed.");
        return;
    }
    let (mach, proj) = rule_wide();
    println!("ADVISORY RULES (a chat keeps one in its rules print with @RULE_EXPAND and drops it for its session with @RULE_DISCARD; --rules discard <id> project|machine [reason] keeps one out of every chat here or on this machine, --rules restore <id> project|machine brings it back):");
    for (rid, (_signals, text)) in &cat {
        let st = if mach.get(rid).is_some() { format!("discarded for this machine: {}", py_str(vget(&mach[rid], "why"))) } else if proj.get(rid).is_some() { format!("discarded for this project: {}", py_str(vget(&proj[rid], "why"))) } else { "on".into() };
        println!("  [{rid}] {st} | {}{}", cprefix(text, 100), if clen(text) > 100 { "..." } else { "" });
    }
    // Comment (decision): owner 2026-12-09 (README "Layered rules", fact 10): where each rule stands is kept per session and shown to the user, so the user's own listing shows every session's layered rule positions
    let reg = load_json(Path::new(&sessions_path()), json!({}));
    let mut rows: Vec<(String, Value, String, Value)> = vec![];
    let mut names: Vec<&String> = reg.as_object().map(|o| o.keys().collect()).unwrap_or_default();
    names.sort();
    for s in names {
        let rec = &reg[s.as_str()];
        if let Some(lp) = vget(rec, "layer_pos").as_object() {
            let mut ks: Vec<&String> = lp.keys().collect();
            ks.sort();
            for k in ks {
                rows.push((s.clone(), rec.clone(), k.clone(), lp[k].clone()));
            }
        }
    }
    if !rows.is_empty() {
        println!("LAYERED RULES (where each session's rules stand: core/ the rules print's own, the rest layered skills and notes; a chat moves a skill rule or a note with @RULE_GO, signals move them on their own, and a new session starts each at its first layer):");
        for (s, rec, k, p) in rows {
            if k.starts_with("core/") {
                let shown = truthy(vget(&p, "shown")) && p["shown"] == *vget(&rec, "l1_anchor");
                println!("  [{k}] {s}: at layer {}{}", py_str(vget(&p, "at")), if shown { "; printed in full in this rules window" } else { "" });
                continue;
            }
            let where_ = if truthy(vget(&p, "off")) { "discarded for this session".to_string() } else { format!("at layer {} (path {})", py_str(vget(&p, "at")), strs(vget(&p, "path")).join(" > ")) };
            println!("  [{k}] {s}: {where_}{}", if truthy(vget(&p, "why")) { format!("; {}", py_str(&p["why"])) } else { String::new() });
        }
    }
}

/// User-only command: harness.py --workspace <folder> --agent-allow <program> [<argument pattern>] | list | clear.
pub fn agent_allow_cli() {
    let rest = args_after("--agent-allow");
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() || rest.is_empty() {
        println!("usage: harness.py --workspace <project folder> --agent-allow <program> [<argument pattern>] | list | clear{}", if err.is_empty() { String::new() } else { format!(" | {err}") });
        return;
    }
    makedirs(&g(&HARNESS_DIR));
    let mut data = load_json(Path::new(&agent_allow_path()), json!({"entries": []}));
    if !truthy(&data) {
        data = json!({"entries": []});
    }
    let w0 = rest[0].to_lowercase();
    if w0 == "clear" {
        data["entries"] = json!([]);
        let _ = save_json(Path::new(&agent_allow_path()), &data);
    } else if w0 == "defaults" && rest.len() > 1 && ["on", "off"].contains(&rest[1].to_lowercase().as_str()) {
        data["defaults"] = json!(rest[1].to_lowercase() == "on");
        let _ = save_json(Path::new(&agent_allow_path()), &data);
    } else if w0 != "list" {
        let (exe, pattern) = (rest[0].clone(), rest[1..].join(" "));
        if exe.contains('/') || exe.contains('\\') {
            println!("  [REFUSED] give the program by name (for example pytest), not by path. Nothing changed.");
            return;
        }
        // Comment (workaround): Python checked the pattern with re.compile; the regex crate is the nearest check (it has no lookaround, so such a pattern counts as invalid here), and its error text differs
        if let Err(e) = Regex::new(&pattern) {
            if !pattern.contains('*') && !pattern.contains('?') {
                println!("  [REFUSED] the argument pattern is neither a * wildcard nor a valid regular expression ({e}). Nothing changed.");
                return;
            }
        }
        let low = exe.to_lowercase();
        let name = low.strip_suffix(".exe").map(String::from).unwrap_or(low.clone());
        let mut entries: Vec<Value> = vget(&data, "entries").as_array().cloned().unwrap_or_default().into_iter().filter(|e| !(e["exe"] == name.as_str() && e["args"] == pattern.as_str())).collect();
        entries.push(json!({"exe": name, "args": pattern}));
        data["entries"] = json!(entries);
        let _ = save_json(Path::new(&agent_allow_path()), &data);
    }
    println!("AGENT-MODE @RUN ALLOWLIST for {} on this machine (the whole argument string must match a pattern, read as a * wildcard, where a trailing ' *' also takes no arguments, or as a regular expression; no shell, no shell operators; runs in the project folder):", abspath("."));
    let entries = vget(&data, "entries").as_array().cloned().unwrap_or_default();
    for e in &entries {
        let a = vget(e, "args");
        println!("  {}  {}", py_str(vget(e, "exe")), if truthy(a) { py_str(a) } else { "(no arguments)".into() });
    }
    if entries.is_empty() {
        println!("  (no entries of your own)");
    }
    if data.get("defaults").map(truthy).unwrap_or(true) {
        println!("BUILT-IN DEFAULTS (builds, tests and installs from the project's own manifest or lockfile; only for a chat you have not trusted, since it cannot change what they run; --agent-allow defaults off removes them):");
        for (exe, p) in DEFAULT_AGENT_ALLOW.iter() {
            println!("  {exe}  {p}");
        }
    } else {
        println!("BUILT-IN DEFAULTS: off for this project (--agent-allow defaults on brings them back)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trustcli_bits() {
        let a = args_after("--never-given-r3");
        assert!(a.len() <= crate::engine::r2::pyutil::sys_argv().into_iter().count());
    }
}
