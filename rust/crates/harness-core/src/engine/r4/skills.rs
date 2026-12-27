// /llm_harness/rust/crates/harness-core/src/engine/r4/skills.rs
//! harness.py L23542-23806: playbooks, the skill layers and switches, SKILL.md frontmatter, skill hashes, the owner's approvals, the quality check and the list of skills a project sees.

use super::layered::py_str;
use super::stubs::{ask_line, home_dir, print, sessions_path, CURRENT_SESSION};
use super::tag_match::{tag_resolve, ItemTags};
use super::tags::TAG_KINDS;
use super::workspace::expanduser;
use crate::engine::common::{dumps, localtime, normcase, now, sha1_hex, strftime};
use crate::engine::r1::pyos::{os_path_abspath, os_path_dirname, os_path_join, os_path_realpath, os_path_relpath};
use crate::engine::r1::{gv, load_json, save_json, truthy, SELF_PATH, WORKSPACE_NOTES_DIR};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::IsTerminal;

/// The playbooks: the 'playbooks' folder next to the running harness.py (LLM_HARNESS_PLAYBOOKS overrides it for tests).
pub fn playbooks_dir() -> String {
    std::env::var("LLM_HARNESS_PLAYBOOKS").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| os_path_join(&[&os_path_dirname(&os_path_abspath(&SELF_PATH)), "playbooks"]))
}

fn sorted_names(folder: &str) -> Option<Vec<String>> {
    let mut v: Vec<String> = std::fs::read_dir(folder).ok()?.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    v.sort();
    Some(v)
}

/// {name: text} for every playbooks/<name>.txt, without the automatic first-line header (in file name order).
pub fn playbook_files() -> Vec<(String, String)> {
    let (mut out, folder) = (Vec::new(), playbooks_dir());
    let Some(names) = sorted_names(&folder) else { return out };
    let head = Regex::new(r"^#\s*/\S+").unwrap();
    for n in names.into_iter().filter(|n| n.ends_with(".txt")) {
        let Ok(raw) = std::fs::read(os_path_join(&[&folder, &n])) else { continue };
        let text = String::from_utf8_lossy(&raw).replace('\r', "");
        let mut lines: Vec<&str> = text.split('\n').collect();
        if lines.first().map_or(false, |l| head.is_match(l)) {
            lines.remove(0);
        }
        let stem = n[..n.len() - 4].to_string();
        let body = lines.join("\n").trim_matches('\n').to_string();
        match out.iter_mut().find(|o: &&mut (String, String)| o.0 == stem) {
            Some(o) => o.1 = body,
            None => out.push((stem, body)),
        }
    }
    out
}

/// [(layer, folder)], highest first (docs/plan-library.md decision 8): the project's .agents/skills then .claude/skills, the owner's personal ~/.agents/skills (LLM_HARNESS_PERSONAL_SKILLS moves it), the harness library's 'skills' folder next to the running harness.py (LLM_HARNESS_SKILLS moves it).
pub fn skill_layer_dirs() -> Vec<(String, String)> {
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let personal = env("LLM_HARNESS_PERSONAL_SKILLS").unwrap_or_else(|| os_path_join(&[&expanduser("~"), ".agents", "skills"]));
    let harness = env("LLM_HARNESS_SKILLS").unwrap_or_else(|| os_path_join(&[&os_path_dirname(&os_path_abspath(&SELF_PATH)), "skills"]));
    vec![("project".into(), os_path_join(&[".agents", "skills"])), ("project".into(), os_path_join(&[".claude", "skills"])), ("personal".into(), personal), ("harness".into(), harness)]
}

pub fn skills_config_path() -> String {
    os_path_join(&[&gv(&WORKSPACE_NOTES_DIR), "skills.json"])
}

/// This project's skill switches, set by the owner with --skills: {'layers_off': ['personal' and/or 'harness'], 'off': [global skill names]}.
pub fn skills_config() -> Value {
    let c = load_json(&skills_config_path(), json!({}));
    let low = |k: &str| -> Vec<String> { c.get(k).filter(|v| truthy(v)).and_then(Value::as_array).map_or(Vec::new(), |a| a.iter().map(|x| py_str(x).to_lowercase()).collect()) };
    json!({"layers_off": low("layers_off"), "off": low("off")})
}

/// A SKILL.md's frontmatter -> ({key: value, 'metadata': {key: value}}, the body after it); a folded or literal value (> or |) is joined into one line; anything else YAML can say is ignored.
pub fn skill_front(text: &str) -> (Map<String, Value>, String) {
    let Some(m) = Regex::new(r"(?s)\A---[ \t]*\n(.*?)\n---[ \t]*(?:\n|\z)").unwrap().captures(text) else { return (Map::new(), text.to_string()) };
    let km_re = Regex::new(r"^([A-Za-z0-9_.-]+)\s*:\s*(.*)$").unwrap();
    let (mut meta, mut block, mut fold): (Map<String, Value>, Option<String>, Option<String>) = (Map::new(), None, None);
    for line in m[1].split('\n') {
        let s = line.trim();
        let ind = line.len() - line.trim_start().len();
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        if let Some(f) = fold.as_ref().filter(|_| ind > 0) {
            let v = format!("{} {}", py_str(&meta[f]), s).trim().to_string();
            meta.insert(f.clone(), json!(v));
            continue;
        }
        fold = None;
        let Some(km) = km_re.captures(s) else { continue };
        let (k, v) = (km[1].to_lowercase(), km[2].trim().trim_matches(|c| c == '\'' || c == '"').to_string());
        if let Some(b) = block.as_ref().filter(|_| ind > 0) {
            meta[b.as_str()][&k] = json!(v);
            continue;
        }
        block = None;
        if k == "metadata" && v.is_empty() {
            meta.insert(k.clone(), json!({}));
            block = Some(k);
        } else if [">", "|", ">-", "|-", ">+", "|+"].contains(&v.as_str()) {
            meta.insert(k.clone(), json!(""));
            fold = Some(k);
        } else {
            meta.insert(k, json!(v));
        }
    }
    let end = m.get(0).unwrap().end();
    (meta, text[end..].to_string())
}

pub(crate) fn walk_sorted(dir: &str, out: &mut Vec<String>) {
    let Some(names) = sorted_names(dir) else { return };
    let (mut dirs, mut files) = (Vec::new(), Vec::new());
    for n in names {
        let p = os_path_join(&[dir, &n]);
        if std::path::Path::new(&p).is_dir() { dirs.push(p) } else { files.push(p) }
    }
    out.extend(files);
    for d in dirs {
        walk_sorted(&d, out);
    }
}

/// {path in the skill: content hash} for every file of a skill folder (a file over 256 KB by size and time), so an approval can say which files changed.
pub fn skill_file_hashes(folder: &str) -> Map<String, Value> {
    let mut paths = Vec::new();
    walk_sorted(folder, &mut paths);
    let mut out = Map::new();
    for p in paths {
        let v = match std::fs::metadata(&p) {
            Ok(st) if st.len() > 262144 => format!("{}:{}", st.len(), st.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())),
            Ok(_) => std::fs::read(&p).map_or("?".to_string(), |b| sha1_hex(&b)[..12].to_string()),
            Err(_) => "?".to_string(),
        };
        out.insert(os_path_relpath(&p, folder).replace('\\', "/"), json!(v));
    }
    out
}

/// A skill folder's hash over its file names and contents, so the ledger and the owner's approval notice any change.
pub fn skill_hash(folder: &str, files: Option<&Map<String, Value>>) -> String {
    let owned;
    let files = match files {
        Some(f) => f,
        None => {
            owned = skill_file_hashes(folder);
            &owned
        }
    };
    let pairs: Vec<Value> = files.iter().map(|(k, v)| json!([k, v])).collect();
    sha1_hex(dumps(&Value::Array(pairs), None, false).as_bytes())[..12].to_string()
}

/// The owner's skill approvals, kept in the harness home (outside every project, so no project and no chat edits them): {project folder: {skill: {hash, dir, files, layer, at}}}.
pub fn skill_approvals_path() -> String {
    os_path_join(&[&home_dir(), "skill_approvals.json"])
}

pub fn skill_project_key() -> String {
    normcase(&os_path_realpath(&std::env::current_dir().map_or(String::new(), |d| d.to_string_lossy().to_string())))
}

/// ('approved', []), ('unapproved', []) or ('changed', [what changed since the owner approved it]) for a skill in this project (docs/plan-library.md decision 9).
pub fn skill_state(r: &Value) -> (Value, Value) {
    let led = load_json(&skill_approvals_path(), json!({}));
    let (here, name) = (skill_project_key(), py_str(&r["name"]).to_lowercase());
    let a = led.get(&here).and_then(|p| p.get(&name)).filter(|a| truthy(a)).cloned();
    // Comment (decision): PM-410 R2 (owner via the leader, 2026-12-24): an approval counts for the project, so a worktree of it shares one given in another checkout, while the skill's text there is the approved one (the same hash) and it is read from the same place in that checkout
    if !a.as_ref().is_some_and(|a| a.get("hash") == r.get("hash") && a.get("dir") == r.get("dir")) {
        let rel = |dir: &Value, root: &str| normcase(&py_str(dir)).strip_prefix(root).map(|s| s.trim_start_matches(['/', '\\']).replace('\\', "/"));
        let mine = rel(&r["dir"], &here);
        for (root, _) in crate::engine::r3::messages::sibling_checkouts() {
            let key = normcase(&os_path_realpath(&root));
            let Some(b) = (key != here).then(|| led.get(&key).and_then(|p| p.get(&name))).flatten().filter(|b| truthy(b)) else { continue };
            if b.get("hash") == r.get("hash") && (b.get("dir") == r.get("dir") || (mine.is_some() && rel(&b["dir"], &key) == mine)) {
                return (json!("approved"), json!([]));
            }
        }
    }
    let Some(a) = a else { return (json!("unapproved"), json!([])) };
    if a.get("hash") == r.get("hash") && a.get("dir") == r.get("dir") {
        return (json!("approved"), json!([]));
    }
    let keys = |v: Option<&Value>| -> BTreeMap<String, Value> { v.and_then(Value::as_object).map_or(BTreeMap::new(), |o| o.iter().map(|(k, v)| (k.clone(), v.clone())).collect()) };
    let (old, new) = (keys(a.get("files")), keys(r.get("files")));
    let mut ch: Vec<String> = new.keys().filter(|f| !old.contains_key(*f)).map(|f| format!("added {}", f)).collect();
    ch.extend(old.keys().filter(|f| !new.contains_key(*f)).map(|f| format!("removed {}", f)));
    ch.extend(new.iter().filter(|(f, v)| old.get(*f).map_or(false, |o| o != *v)).map(|(f, _)| format!("changed {}", f)));
    if a.get("dir") != r.get("dir") {
        ch.insert(0, format!("now read from {}, approved from {}", py_str(&r["dir"]), a.get("dir").map_or("None".into(), py_str)));
    }
    (json!("changed"), json!(ch))
}

#[cfg(test)]
pub type SkillAnswerHook = Box<dyn FnMut(&[String]) -> String + Send>;
#[cfg(test)]
pub static TEST_SKILL_ANSWER: std::sync::Mutex<Option<SkillAnswerHook>> = std::sync::Mutex::new(None);

/// The owner's y or n to approving these skills, typed at a terminal; '' with no one there.
pub fn skill_answer(names: &[String]) -> String {
    #[cfg(test)]
    if let Some(f) = TEST_SKILL_ANSWER.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        return f(names);
    }
    // Comment (decision): approval is typed at the owner's terminal only, never taken from the environment or a pipe, since a chat's @RUN could set either (decision 9: chat approval cannot be enforced); the tests call skills_approve with this function replaced
    if !std::io::stdin().is_terminal() {
        print("  (no one at a terminal to answer, so nothing is approved)");
        return String::new();
    }
    ask_line(&format!("  Approve {} for this project? (y/N) ", names.join(", "))).unwrap_or_default().trim().to_lowercase()
}

pub(crate) fn approval_now() -> String {
    strftime("%Y-%m-%d %H:%M", &localtime(now()))
}

pub(crate) fn script_files(files: &[String]) -> Vec<String> {
    files.iter().filter(|f| f.starts_with("scripts/") || [".py", ".sh", ".ps1", ".cmd", ".bat", ".js", ".ts"].iter().any(|e| f.to_lowercase().ends_with(e))).cloned().collect()
}

/// --skills <folder> approve|revoke <name>|project|all: approve shows each skill not yet approved (or changed since) with its description, what changed, its files, its scripts and its check notes, then asks the owner once for all of them; revoke forgets the approval. -> 0 done, 3 not approved, 1 no such skill.
pub fn skills_approve(verb: &str, what: &str) -> i32 {
    let skills = skills_all().0;
    let w = what.to_lowercase();
    let pick: Vec<&Value> = skills.iter().filter(|s| w == "all" || (w == "project" && s["layer"] == "project") || py_str(&s["name"]).to_lowercase() == w).collect();
    if pick.is_empty() {
        print(&format!("  no skill named {} here (--skills <folder> lists them)", what));
        return 1;
    }
    let mut led = load_json(&skill_approvals_path(), json!({}));
    if !led.is_object() {
        led = json!({});
    }
    let pk = skill_project_key();
    if !led.get(&pk).map_or(false, Value::is_object) {
        led[&pk] = json!({});
    }
    let names = |v: &[&Value]| v.iter().map(|s| py_str(&s["name"])).collect::<Vec<_>>().join(", ");
    if verb == "revoke" {
        for s in &pick {
            led[&pk].as_object_mut().unwrap().remove(&py_str(&s["name"]).to_lowercase());
        }
        save_json(&skill_approvals_path(), &led);
        print(&format!("  [SKILLS] approval taken back for {}; a chat can no longer open them here", names(&pick)));
        return 0;
    }
    let todo: Vec<&Value> = pick.iter().copied().filter(|s| skill_state(s).0 != "approved").collect();
    if todo.is_empty() {
        print(&format!("  [SKILLS] already approved here: {}", names(&pick)));
        return 0;
    }
    print(&format!("  Approving lets AI chats in {} read these skills' instructions; their scripts still run only through @RUN, like any command:", std::env::current_dir().map_or(String::new(), |d| d.to_string_lossy().to_string())));
    for s in &todo {
        let (st, ch) = skill_state(s);
        print(&format!("  {} ({} layer, {}){}", py_str(&s["name"]), py_str(&s["layer"]), py_str(&s["dir"]), if st == "changed" { ": CHANGED since you approved it" } else { "" }));
        let desc: String = py_str(&s["desc"]).chars().take(300).collect();
        print(&format!("      {}", if desc.is_empty() { "(no description)".to_string() } else { desc }));
        for c in ch.as_array().unwrap().iter().take(20) {
            print(&format!("      {}", py_str(c)));
        }
        let files: Vec<String> = s["files"].as_object().map_or(Vec::new(), |o| o.keys().cloned().collect());
        print(&format!("      files: {}{}", files.iter().take(40).cloned().collect::<Vec<_>>().join(", "), if files.len() > 40 { format!(" and {} more", files.len() - 40) } else { String::new() }));
        let scripts = script_files(&files);
        if !scripts.is_empty() {
            print(&format!("      scripts: {}", scripts.join(", ")));
        }
        for x in s["warn"].as_array().cloned().unwrap_or_default() {
            print(&format!("      [SKILL CHECK] {}", py_str(&x)));
        }
    }
    let ans = skill_answer(&todo.iter().map(|s| py_str(&s["name"])).collect::<Vec<_>>());
    if ans != "y" && ans != "yes" {
        print("  [NOT APPROVED] nothing changed");
        return 3;
    }
    for s in &todo {
        led[&pk][py_str(&s["name"]).to_lowercase()] = json!({"hash": s["hash"], "dir": s["dir"], "files": s["files"], "layer": s["layer"], "at": approval_now()});
    }
    save_json(&skill_approvals_path(), &led);
    print(&format!("  [APPROVED] {} for this project; a change to any of their files asks you again", names(&todo)));
    0
}

/// The light quality check (docs/plan-library.md milestone 2): a name that is set, valid and the folder's name, a description, SKILL.md under 500 lines, and files the body names (relative links and references/, scripts/ or assets/ paths) that exist. -> notes, empty when it passes.
pub fn skill_check(folder_name: &str, meta: &Map<String, Value>, text: &str, folder: &str) -> Vec<String> {
    let get = |k: &str| meta.get(k).filter(|v| truthy(v)).map_or(String::new(), py_str);
    let (mut out, name, desc) = (Vec::new(), get("name"), get("description"));
    if name.is_empty() {
        out.push("no name in its frontmatter".to_string());
    } else if name != folder_name {
        out.push(format!("its name '{}' is not its folder's name '{}'", name, folder_name));
    } else if !Regex::new(r"^[a-z0-9]+(-[a-z0-9]+)*$").unwrap().is_match(&name) || name.chars().count() > 64 {
        out.push(format!("its name '{}' is not lower-case words joined by hyphens (64 characters at most)", name));
    }
    if desc.is_empty() {
        out.push("no description, so nothing says when to use it".into());
    } else if desc.chars().count() > 1024 {
        out.push(format!("its description is {} characters (1024 at most)", desc.chars().count()));
    }
    let n = text.matches('\n').count() + 1;
    if n > 500 {
        out.push(format!("SKILL.md is {} lines (keep it under 500 and move detail to references/)", n));
    }
    let mut refs: BTreeSet<String> = Regex::new(r"\]\(([^)#\s]+)\)").unwrap().captures_iter(text).map(|c| c[1].to_string()).collect();
    refs.extend(Regex::new(r"`((?:references|scripts|assets)/[^`\s]+)`").unwrap().captures_iter(text).map(|c| c[1].to_string()));
    let scheme = Regex::new(r"^[a-z]+:").unwrap();
    let missing: Vec<String> = refs.into_iter().filter(|r| !scheme.is_match(r) && !std::path::Path::new(&os_path_join(&[folder, r])).exists()).collect();
    if !missing.is_empty() {
        out.push(format!("it names files it does not have: {}", missing.iter().take(5).cloned().collect::<Vec<_>>().join(", ")));
    }
    out
}

/// The skills this project can use, highest layer first, and the notes on the hidden ones (docs/plan-library.md decision 8): a skill is a folder with SKILL.md; a same-name skill in a lower layer is hidden, never merged; a project skill's metadata 'terminal-only-replaces: <names>' hides those global skills here; the owner's --skills switches hide a layer or a single global skill. -> ([skill records], [notes]).
pub fn skills_all() -> (Vec<Value>, Value) {
    let cfg = skills_config();
    let off_layers: Vec<String> = cfg["layers_off"].as_array().unwrap().iter().map(py_str).collect();
    let (mut found, mut order, mut notes): (BTreeMap<String, Value>, Vec<String>, Vec<String>) = (BTreeMap::new(), Vec::new(), Vec::new());
    for (layer, d) in skill_layer_dirs() {
        if off_layers.contains(&layer) {
            continue;
        }
        let Some(names) = sorted_names(&d) else { continue };
        for n in names {
            let folder = os_path_join(&[&d, &n]);
            let sp = os_path_join(&[&folder, "SKILL.md"]);
            if !std::path::Path::new(&sp).is_file() {
                continue;
            }
            let Ok(raw) = std::fs::read(&sp) else { continue };
            let text = String::from_utf8_lossy(&raw).replace('\r', "");
            let key = n.to_lowercase();
            if let Some(f) = found.get(&key) {
                // Comment (decision): the higher layer wins and the lower copy is hidden with a note, never merged (decision 8); no host's own precedence is copied, since they disagree
                notes.push(format!("{} in {} is hidden by the {} skill of the same name in {}", n, d, py_str(&f["layer"]), os_path_dirname(&py_str(&f["dir"]))));
                continue;
            }
            let (meta, body) = skill_front(&text);
            let md = meta.get("metadata").filter(|m| m.is_object()).cloned().unwrap_or(json!({}));
            let fh = skill_file_hashes(&folder);
            let warn = skill_check(&n, &meta, &text, &folder);
            let hash = skill_hash(&folder, Some(&fh));
            found.insert(key.clone(), json!({"name": n, "layer": layer, "dir": folder, "desc": meta.get("description").filter(|v| truthy(v)).cloned().unwrap_or(json!("")), "meta": meta, "md": md, "body": body, "warn": warn, "files": fh, "hash": hash}));
            order.push(key);
        }
    }
    let mut hidden: Vec<(String, String)> = Vec::new();
    let sep = Regex::new(r"[,\s]+").unwrap();
    for k in &order {
        let r = &found[k];
        if r["layer"] == "project" {
            let rep = r["md"].get("terminal-only-replaces").filter(|v| truthy(v)).map_or(String::new(), py_str);
            for t in sep.split(&rep) {
                let t = t.trim().to_lowercase();
                if !t.is_empty() && found.get(&t).map_or(false, |f| f["layer"] != "project") {
                    let why = format!("replaced here by the project skill {}", py_str(&r["name"]));
                    match hidden.iter_mut().find(|h| h.0 == t) {
                        Some(h) => h.1 = why,
                        None => hidden.push((t, why)),
                    }
                }
            }
        }
    }
    for t in cfg["off"].as_array().unwrap().iter().map(py_str) {
        if let Some(f) = found.get(&t).filter(|f| f["layer"] != "project") {
            if !hidden.iter().any(|h| h.0 == t) {
                hidden.push((t.clone(), format!("switched off for this project (--skills ... on {} brings it back)", py_str(&f["name"]))));
            }
        }
    }
    for t in &order {
        if let Some(h) = hidden.iter().find(|h| &h.0 == t) {
            notes.push(format!("{} ({}) is hidden: {}", py_str(&found[t]["name"]), py_str(&found[t]["layer"]), h.1));
        }
    }
    (order.iter().filter(|k| !hidden.iter().any(|h| &h.0 == *k)).map(|k| found[k].clone()).collect(), json!(notes))
}

/// A skill's official tags by kind: the words of its metadata 'terminal-only-tags' (or a top-level 'tags') that are official names or other names; a skill naming none fits every session.
pub fn skill_tags(r: &Value) -> ItemTags {
    let mut got: ItemTags = TAG_KINDS.iter().map(|k| (k.to_string(), BTreeSet::new())).collect();
    let src = r["md"].get("terminal-only-tags").filter(|v| truthy(v)).or_else(|| r["meta"].get("tags").filter(|v| truthy(v))).map_or(String::new(), py_str);
    for w in src.trim_matches(|c| c == '[' || c == ']').split(',') {
        if let (Some(hit), Some(kind), _) = tag_resolve(w, false) {
            got.get_mut(&kind).unwrap().insert(hit);
        }
    }
    got
}

pub fn session_tags_now() -> Value {
    let me = CURRENT_SESSION.lock().unwrap().clone().filter(|s| !s.is_empty());
    let rec = me.and_then(|m| load_json(&sessions_path(), json!({})).get(&m).filter(|r| truthy(r)).cloned()).unwrap_or(json!({}));
    rec.get("tags").filter(|t| truthy(t)).cloned().unwrap_or(json!({}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn skills_match_python() {
        // Comment (constraint): the knowledge folder env and the cached tag list are process-wide (see suite_ports::library_tags)
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let base = std::env::temp_dir().join("r4_skills");
        let _ = std::fs::remove_dir_all(&base);
        let w = |p: &str, t: &str| {
            let f = base.join(p);
            crate::storage::make_dirs(f.parent().unwrap()).unwrap();
            std::fs::write(f, t).unwrap();
        };
        w("harness/alpha/SKILL.md", "---\nname: alpha\ndescription: >\n  first line\n  second line\nmetadata:\n  terminal-only-tags: python, rust\n  author: 'Someone'\ntags: [docker]\n---\nBody [ref](references/a.md) and `scripts/run.py` and [web](https://x.y)\n");
        w("harness/alpha/references/a.md", "x\r\n");
        w("harness/alpha/scripts/z/deep.txt", "deep");
        w("harness/beta/SKILL.md", "no frontmatter here\n");
        w("harness/Gamma/SKILL.md", "---\nname: gamma\n---\nbody\n");
        w("personal/beta/SKILL.md", "---\nname: beta\ndescription: \"personal beta\"\n# comment\n---\n");
        w("personal/notaskill/readme.txt", "x");
        let b = base.to_string_lossy().to_string();
        let (h, p) = (format!("{}/harness", b), format!("{}/personal", b));
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        #[allow(unused_unsafe)]
        unsafe {
            std::env::set_var("LLM_HARNESS_SKILLS", &h);
            std::env::set_var("LLM_HARNESS_PERSONAL_SKILLS", &p);
        }
        let py = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\nsk, notes = h.skills_all()\nprint(json.dumps([sk, notes, [{{k: sorted(v) for k, v in h.skill_tags(s).items()}} for s in sk], list(h.skill_front('---\\nmetadata:\\nkey: |\\n  a\\n   b\\nx: 1\\n---')), list(h.playbook_files().items())]))", root);
        let Ok(out) = Command::new("python3").arg("-c").arg(&py).env("LLM_HARNESS_SKILLS", &h).env("LLM_HARNESS_PERSONAL_SKILLS", &p).env("LLM_HARNESS_PLAYBOOKS", format!("{}/playbooks", root)).output() else { return };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        #[allow(unused_unsafe)] unsafe { std::env::set_var("LLM_HARNESS_KNOWLEDGE", format!("{}/knowledge", root)) }; crate::engine::r4::tags::_TAG_REGISTRY.lock().unwrap().clear(); let (sk, notes) = skills_all();
        assert_eq!(json!(sk), want[0], "skills_all");
        assert_eq!(notes, want[1], "skills_all notes");
        assert_eq!(json!(sk.iter().map(skill_tags).collect::<Vec<_>>()), want[2], "skill_tags");
        let (m, body) = skill_front("---\nmetadata:\nkey: |\n  a\n   b\nx: 1\n---");
        assert_eq!(json!([m, body]), want[3], "skill_front");
        #[allow(unused_unsafe)]
        unsafe {
            std::env::set_var("LLM_HARNESS_PLAYBOOKS", format!("{}/playbooks", root))
        };
        assert_eq!(json!(playbook_files()), want[4], "playbook_files");
    }
}
