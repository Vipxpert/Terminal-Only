// /llm_harness/rust/crates/harness-core/src/engine/r4/skills_ui.rs
//! harness.py L23807-23995: opening a skill, the skills and playbooks listings, and installing skills from a source.

use super::layered::py_str;
use super::skills::{approval_now, playbook_files, script_files, skill_answer, skill_approvals_path, skill_check, skill_file_hashes, skill_front, skill_layer_dirs, skill_project_key, skill_state, skill_tags, skills_all, session_tags_now, walk_sorted};
use super::stubs::{home_dir, print};
use super::tag_match::{library_match, tags_text};
use crate::engine::common::{normcase, now};
use crate::engine::r1::pyos::{os_path_abspath, os_path_basename, os_path_dirname, os_path_isfile, os_path_join, os_path_normpath, os_path_realpath, os_path_relpath};
use crate::engine::r1::{load_json, run_git, save_json, truthy};
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;

pub(crate) fn cwd() -> String {
    std::env::current_dir().map_or(String::new(), |d| d.to_string_lossy().to_string())
}

fn read_lossy(p: &str) -> Option<String> {
    std::fs::read(p).ok().map(|b| String::from_utf8_lossy(&b).to_string())
}

pub(crate) fn warns(r: &Value) -> Vec<String> {
    r["warn"].as_array().map_or(Vec::new(), |a| a.iter().map(py_str).collect())
}

fn first(v: &[String], n: usize) -> String {
    v.iter().take(n).cloned().collect::<Vec<_>>().join(", ")
}

/// @PLAYBOOK <skill> prints its instructions, its check notes and its files; @PLAYBOOK <skill>/<path> prints one of its files. -> False when no skill has that name.
pub fn open_skill(key: &str, skills: &[Value]) -> bool {
    let k = key.replace('\\', "/");
    let (nm, rest) = k.split_once('/').unwrap_or((&k, ""));
    let Some(r) = skills.iter().find(|s| py_str(&s["name"]).to_lowercase() == nm.to_lowercase()) else { return false };
    let (name, layer, dir) = (py_str(&r["name"]), py_str(&r["layer"]), py_str(&r["dir"]));
    let (st, ch) = skill_state(r);
    if st != "approved" {
        // Comment (decision): an unapproved or changed skill shows only its name, description and check notes (docs/plan-library.md decision 9): its instructions reach a chat only after the owner read them at the terminal
        print(&format!("--- skill {} ({} layer, {}): {} ---", name, layer, dir, if st == "unapproved" { "not approved for this project yet" } else { "changed since the owner approved it" }));
        let desc = py_str(&r["desc"]);
        print(&format!("  description: {}", if desc.is_empty() { "(none)".to_string() } else { desc }));
        let ch: Vec<String> = ch.as_array().unwrap().iter().map(py_str).collect();
        if !ch.is_empty() {
            print(&format!("  what changed: {}", ch.iter().take(12).cloned().collect::<Vec<_>>().join("; ")));
        }
        for w in warns(r) {
            print(&format!("  [SKILL CHECK] {}", w));
        }
        print(&format!("  [SKILL NOT APPROVED] only the owner approves a skill, at their terminal, after seeing its files and scripts: python \"{}\" --skills \"{}\" approve {} -> tell the user in one line and go on without it", os_path_join(&[&home_dir(), "harness.py"]), cwd(), name));
        return true;
    }
    if !rest.is_empty() {
        let root = os_path_realpath(&dir);
        let full = os_path_realpath(&os_path_join(&[&root, rest]));
        if !full.starts_with(&format!("{}{}", root, std::path::MAIN_SEPARATOR)) || !os_path_isfile(&full) {
            print(&format!("  the skill {} has no file {} (@PLAYBOOK {} lists its files)", name, rest, name));
            return true;
        }
        let text = read_lossy(&full).unwrap_or_else(|| panic!("OSError: {}", full));
        print(&format!("--- {}/{} ---", name, rest));
        let n = text.chars().count();
        print(&(text.chars().take(60000).collect::<String>() + if n > 60000 { "\n  (cut at 60000 characters)" } else { "" }));
        return true;
    }
    print(&format!("--- skill {} ({} layer, {}) ---", name, layer, dir));
    for w in warns(r) {
        print(&format!("  [SKILL CHECK] {}", w));
    }
    print(py_str(&r["body"]).trim_matches('\n'));
    let mut paths = Vec::new();
    walk_sorted(&dir, &mut paths);
    let files: Vec<String> = paths.iter().map(|p| os_path_relpath(p, &dir).replace('\\', "/")).filter(|r| r != "SKILL.md").collect();
    if !files.is_empty() {
        // Comment (decision): a skill's scripts get no way around the harness (docs/plan-library.md vision): they run through @RUN, its sandbox and its allowlist like any command
        print(&format!("  files in this skill (open one with @PLAYBOOK {}/<path>; run its scripts with @RUN like any command): {}{}", name, first(&files, 40), if files.len() > 40 { format!(" and {} more", files.len() - 40) } else { String::new() }));
    }
    true
}

/// The skills part of @PLAYBOOK: those that fit the session's tags with their layer and description, a count of the rest, and the hidden ones.
pub fn print_skills(skills: &[Value], notes: &Value) {
    let notes: Vec<String> = notes.as_array().map_or(Vec::new(), |a| a.iter().map(py_str).collect());
    if skills.is_empty() && notes.is_empty() {
        let d = skill_layer_dirs();
        print(&format!("  skills: none here (a skill is a folder with SKILL.md in the project's .agents/skills or .claude/skills, in {}, or in {})", d[2].1, d[3].1));
        return;
    }
    let stags = session_tags_now();
    let tagged = stags.as_object().map_or(false, |o| o.values().any(truthy));
    let fit: Vec<&Value> = skills.iter().filter(|s| !tagged || library_match(&stags, &skill_tags(s)).is_some()).collect();
    print(&format!("  skills{} (open one with @PLAYBOOK <name>):", if tagged { format!(" that fit this session's tags ({})", tags_text(&stags)) } else { String::new() }));
    for s in &fit {
        let st = skill_state(s).0;
        let w = warns(s);
        let flag = if st == "approved" { String::new() } else { format!("  [{}]", if st == "unapproved" { "not approved yet" } else { "changed since approved" }) };
        let nf = if w.is_empty() { String::new() } else { format!("  [{} check note(s): open it to see them]", w.len()) };
        print(&format!("    {:<22} {:<8} {}{}{}", py_str(&s["name"]), py_str(&s["layer"]), py_str(&s["desc"]).chars().take(200).collect::<String>(), flag, nf));
    }
    let rest: Vec<String> = skills.iter().filter(|s| !fit.contains(s)).map(|s| py_str(&s["name"])).collect();
    if !rest.is_empty() {
        print(&format!("    ({} more do not fit these tags: {})", rest.len(), first(&rest, 12)));
    }
    for n in notes {
        print(&format!("  [SKILL HIDDEN] {}", n));
    }
}

/// @PLAYBOOK [<name>]: without a name, the playbooks and when to use each, then the skills that fit the session's tags; with a name, a playbook's steps or a skill's instructions (<skill>/<path> for one of its files).
pub fn print_playbook(name: &str) {
    let books = playbook_files();
    let (skills, notes) = skills_all();
    print("\n=== PLAYBOOK ===");
    let key = name.trim();
    if let Some(b) = books.iter().find(|b| b.0 == key.to_lowercase()) {
        print(&b.1);
        return;
    }
    if !key.is_empty() && open_skill(key, &skills) {
        return;
    }
    if !key.is_empty() {
        print(&format!("  no playbook or skill named '{}'.", key));
    }
    if books.is_empty() {
        print("  no playbooks are installed here (the playbooks folder next to harness.py is missing or empty); run setup again from an up-to-date copy of the harness");
    } else {
        print("  playbooks (open one with @PLAYBOOK <name>):");
        let use_re = Regex::new(r"(?m)^#\s*use when:\s*(.*)$").unwrap();
        for (n, text) in &books {
            print(&format!("    {:<14} {}", n, use_re.captures(text).map_or(String::new(), |m| m[1].trim().to_string())));
        }
    }
    print_skills(&skills, &notes);
}

/// An install source -> (what git clones or the folder copied, ref, path inside it): a GitHub link, optionally https://github.com/<owner>/<repo>/tree/<ref>/<path>, or any git URL or folder, with '#<ref>' to pin a branch, tag or commit.
pub fn skill_source_parse(src: &str) -> (String, String, String) {
    let re = Regex::new(r"^https://github\.com/([^/\s]+)/([^/\s#]+?)(?:\.git)?(?:/tree/([^/\s#]+)(?:/([^#]*))?)?/?(?:#(\S+))?$").unwrap();
    if let Some(m) = re.captures(src.trim()) {
        let g = |i: usize| m.get(i).map_or("", |x| x.as_str()).to_string();
        let r = if !g(5).is_empty() { g(5) } else { g(3) };
        return (format!("https://github.com/{}/{}.git", g(1), g(2)), r, g(4).trim_matches('/').to_string());
    }
    let s = src.trim();
    let (base, r) = s.split_once('#').unwrap_or((s, ""));
    (base.to_string(), r.to_string(), String::new())
}

/// The first line of a LICENSE or COPYING file in this folder, '' when there is none.
pub fn license_line(folder: &str) -> String {
    for n in ["LICENSE", "LICENSE.md", "LICENSE.txt", "COPYING", "LICENCE"] {
        let p = os_path_join(&[folder, n]);
        if os_path_isfile(&p) {
            let text = read_lossy(&p).unwrap_or_else(|| panic!("OSError: {}", p));
            for line in text.split_inclusive('\n') {
                if !line.trim().is_empty() {
                    return line.trim().trim_matches('#').trim().chars().take(80).collect();
                }
            }
            return String::new();
        }
    }
    String::new()
}

fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    crate::storage::make_dirs(dst)?;
    for ent in std::fs::read_dir(src)?.flatten() {
        if ent.file_name() == ".git" {
            continue;
        }
        let (s, d) = (ent.path(), dst.join(ent.file_name()));
        if s.is_dir() { copy_tree(&s, &d)? } else { std::fs::copy(&s, &d).map(|_| ())? }
    }
    Ok(())
}

/// --skills <folder> install <source> [<path>] [--to harness|personal|project] (docs/plan-library.md decision 10): clone the source at its pinned ref (or copy a plain folder), find the skills in it, show each one's source, commit, author, license, files, scripts and check notes, and at the owner's typed y copy them into the chosen layer, record them in that layer's skills.lock.json and approve them for this project. A folder already there that this source did not install is left alone. -> 0 installed, 3 not, 1 nothing to install.
pub fn skills_install(source: &str, sub: &str, to: &str) -> i32 {
    let (url, rf, path) = skill_source_parse(source);
    let path = (if sub.is_empty() { path } else { sub.to_string() }).replace('\\', "/").trim_matches('/').to_string();
    let d = skill_layer_dirs();
    let dest_root = match to { "project" => os_path_join(&[".agents", "skills"]), "personal" => d[2].1.clone(), _ => d[3].1.clone() };
    let tmp = std::env::temp_dir().join(format!("harness-skill-{}-{}", std::process::id(), (now() * 1e6) as u64));
    let _ = crate::storage::make_dirs(&tmp);
    let code = install_in(&url, &rf, &path, &dest_root, &tmp.to_string_lossy());
    let _ = std::fs::remove_dir_all(&tmp);
    code
}

fn install_in(url: &str, rf: &str, path: &str, dest_root: &str, tmp: &str) -> i32 {
    let lock_path = os_path_join(&[dest_root, "skills.lock.json"]);
    let mut lock = load_json(&lock_path, json!({}));
    if !lock.is_object() {
        lock = json!({});
    }
    let (repo, commit) = if Path::new(url).is_dir() && !Path::new(&os_path_join(&[url, ".git"])).exists() {
        (os_path_abspath(url), String::new())
    } else {
        let repo = os_path_join(&[tmp, "repo"]);
        #[allow(unused_unsafe)]
        unsafe {
            std::env::set_var("GIT_TERMINAL_PROMPT", "0")
        };
        let (mut code, mut out, mut err) = run_git(&["clone", "--quiet", url, &repo]);
        if code == 0 && !rf.is_empty() {
            (code, out, err) = run_git(&["-C", &repo, "checkout", "--quiet", rf]);
        }
        if code != 0 {
            let msg = if err.is_empty() { out } else { err };
            let t = msg.trim();
            let tail: String = t.chars().skip(t.chars().count().saturating_sub(300)).collect();
            print(&format!("  [NOT INSTALLED] could not get {}{}: {}", url, if rf.is_empty() { String::new() } else { format!(" at {}", rf) }, tail));
            return 1;
        }
        let c = run_git(&["-C", &repo, "rev-parse", "HEAD"]).1.trim().to_string();
        (repo, c)
    };
    let c10 = commit.chars().take(10).collect::<String>();
    let base = if path.is_empty() { repo.clone() } else { os_path_join(&[&repo, path]) };
    let cands: Vec<String> = if os_path_isfile(&os_path_join(&[&base, "SKILL.md"])) {
        vec![base.clone()]
    } else {
        let mut v = Vec::new();
        for b in [base.clone(), os_path_join(&[&base, "skills"])] {
            if !Path::new(&b).is_dir() {
                continue;
            }
            let mut names: Vec<String> = std::fs::read_dir(&b).map_or(Vec::new(), |rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect());
            names.sort();
            v.extend(names.iter().filter(|n| os_path_isfile(&os_path_join(&[&b, n, "SKILL.md"]))).map(|n| os_path_join(&[&b, n])));
        }
        v
    };
    if cands.is_empty() {
        print(&format!("  [NOT INSTALLED] no SKILL.md in {}{} (give the path of a skill or of a folder of skills after the source)", url, if path.is_empty() { String::new() } else { format!("/{}", path) }));
        return 1;
    }
    let mut plan: Vec<Value> = Vec::new();
    print(&format!("  Installing copies these skills into {}, records where they came from in {}, and lets AI chats in {} read them; their scripts still run only through @RUN:", dest_root, lock_path, cwd()));
    for c in &cands {
        let name = os_path_basename(&os_path_normpath(c));
        let text = read_lossy(&os_path_join(&[c, "SKILL.md"])).unwrap_or_default().replace('\r', "");
        let (meta, _) = skill_front(&text);
        let md = meta.get("metadata").filter(|m| m.is_object()).cloned().unwrap_or(json!({}));
        let target = os_path_join(&[dest_root, &name]);
        if Path::new(&target).exists() && lock.get(&name).and_then(|l| l.get("source")).map(py_str).as_deref() != Some(url) {
            print(&format!("  {}: a folder of that name is already in {} and was not installed from this source, so it is left as it is", name, dest_root));
            continue;
        }
        let rel = os_path_relpath(c, &repo).replace('\\', "/");
        let pick = |v: Option<&Value>| v.filter(|x| truthy(x)).map(py_str);
        let author = pick(md.get("author")).or_else(|| pick(meta.get("author"))).or_else(|| {
            let a = if commit.is_empty() { String::new() } else { run_git(&["-C", &repo, "log", "-1", "--format=%an", "--", if rel == "." { "." } else { &rel }]).1.trim().to_string() };
            Some(a).filter(|a| !a.is_empty())
        }).unwrap_or_else(|| "unknown".into());
        let lic = pick(meta.get("license")).or_else(|| Some(license_line(c)).filter(|l| !l.is_empty())).unwrap_or_else(|| license_line(&repo));
        let files: Vec<String> = skill_file_hashes(c).keys().filter(|k| !k.starts_with(".git/")).cloned().collect();
        let scripts = script_files(&files);
        let replaces = lock.get(&name).map_or(String::new(), |l| format!(": REPLACES the copy installed at {}", l.get("commit").filter(|c| truthy(c)).map_or("?".into(), py_str).chars().take(10).collect::<String>()));
        print(&format!("  {}{}", name, replaces));
        print(&format!("      from {}{}{}, by {}", url, if commit.is_empty() { String::new() } else { format!(" at {}", c10) }, if rel != "." { format!(" ({})", rel) } else { String::new() }, author));
        // Comment (decision): a skill with no license is shown loudly, never refused: using it privately is the owner's call, sharing it is not (decision 10)
        print(&format!("      license: {}", if lic.is_empty() { "NONE FOUND: ask its author before you share it or ship it with anything".to_string() } else { lic.clone() }));
        print(&format!("      {}", pick(meta.get("description")).unwrap_or_else(|| "(no description)".into()).chars().take(300).collect::<String>()));
        print(&format!("      files: {}", first(&files, 40)));
        if !scripts.is_empty() {
            print(&format!("      scripts: {}", scripts.join(", ")));
        }
        for w in skill_check(&name, &meta, &text, c) {
            print(&format!("      [SKILL CHECK] {}", w));
        }
        plan.push(json!({"name": name, "src": c, "target": target, "rel": rel, "author": author, "license": if lic.is_empty() { "unknown".to_string() } else { lic }}));
    }
    if plan.is_empty() {
        print("  [NOT INSTALLED] nothing left to install");
        return 1;
    }
    let names: Vec<String> = plan.iter().map(|p| py_str(&p["name"])).collect();
    let ans = skill_answer(&names);
    if ans != "y" && ans != "yes" {
        print("  [NOT INSTALLED] nothing changed");
        return 3;
    }
    let _ = crate::storage::make_dirs(dest_root);
    for p in &plan {
        let target = py_str(&p["target"]);
        if Path::new(&target).exists() {
            std::fs::remove_dir_all(&target).unwrap_or_else(|e| panic!("OSError: {}", e));
        }
        copy_tree(Path::new(&py_str(&p["src"])), Path::new(&target)).unwrap_or_else(|e| panic!("OSError: {}", e));
        lock[py_str(&p["name"])] = json!({"source": url, "ref": rf, "commit": commit, "path": p["rel"], "author": p["author"], "license": p["license"], "installed": approval_now()});
    }
    save_json(&lock_path, &lock);
    // Comment (decision): the owner read the same list an approval shows before typing y, so the install approves the skills for this project; other projects still ask
    let mut led = load_json(&skill_approvals_path(), json!({}));
    if !led.is_object() {
        led = json!({});
    }
    let pk = skill_project_key();
    if !led.get(&pk).map_or(false, Value::is_object) {
        led[&pk] = json!({});
    }
    let low: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
    let dest_key = normcase(&os_path_realpath(dest_root));
    for s in skills_all().0 {
        let n = py_str(&s["name"]).to_lowercase();
        if low.contains(&n) && normcase(&os_path_realpath(&os_path_dirname(&py_str(&s["dir"])))) == dest_key {
            led[&pk][&n] = json!({"hash": s["hash"], "dir": s["dir"], "files": s["files"], "layer": s["layer"], "at": approval_now()});
        }
    }
    save_json(&skill_approvals_path(), &led);
    print(&format!("  [INSTALLED] {} into {}{}, approved for this project (other projects ask with --skills <folder> approve)", names.join(", "), dest_root, if commit.is_empty() { String::new() } else { format!(" at {}", c10) }));
    0
}
