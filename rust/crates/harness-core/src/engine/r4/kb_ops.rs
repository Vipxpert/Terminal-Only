// /llm_harness/rust/crates/harness-core/src/engine/r4/kb_ops.rs
//! harness.py L22966-23088: @KB add, the knowledge hints when a script touches a file, and which library technologies a project or file uses.

use super::kb_facts::{kb_can_contribute_global, kb_file_facts, kb_inbox_dir, kb_library, kb_project_dir, kb_project_facts, KbFacts, _KB_LIBRARY};
use super::knowledge::{kb_entries, kb_format_problems, kb_parse_text, knowledge_dir};
use super::layered::py_str;
use super::mode::is_harness_clone;
use super::stubs::{print, sessions_path, state_lock, working_set_add, CURRENT_SESSION};
use crate::engine::r1::pyos::{os_path_isfile, os_path_join};
use crate::engine::r1::{gv, load_json, save_json, truthy, HARNESS_DIR};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::Write;

/// '@KB add [global] <technology>', the entry, @END_KB: check the entries and save project-specific knowledge in .llm_harness/knowledge/<tech>.txt (tracked in the project), or global knowledge in kb_inbox when requested by a Terminal-Only owner/contributor.
pub fn kb_add(tech: Option<&str>, text: &str) {
    // Comment (decision): project-relevant knowledge should be tracked inside each project (.llm_harness/knowledge), while full global knowledge stays in llm_harness and only Terminal-Only owners/contributors may contribute globally (2026-12-11)
    let mut raw_tech = tech.unwrap_or("").trim().to_string();
    let glob = Regex::new(r"(?i)^global\s+").unwrap();
    let want_global = glob.is_match(&raw_tech);
    if want_global {
        raw_tech = glob.replace(&raw_tech, "").trim().to_string();
    }
    let name = Regex::new(r"[^a-z0-9_.+-]+").unwrap().replace_all(&raw_tech.to_lowercase(), "-").trim_matches(|c| c == '-' || c == '.').to_string();
    print(&format!("\n=== KB ADD: {} ===", tech.filter(|t| !t.is_empty()).unwrap_or("?")));
    let can_global = kb_can_contribute_global();
    let shown = if name.is_empty() { "<technology>" } else { name.as_str() };
    if want_global && !can_global {
        print(&format!("  [KB REFUSED] only a contributor or owner of Terminal-Only can contribute to global knowledge; use '@KB add {}' to save project-specific knowledge in knowledge/{}.txt of the project's memory folder", shown, shown));
        return;
    }
    let new = kb_parse_text(text, &format!("{}.txt", if name.is_empty() { "unknown" } else { name.as_str() }));
    let mut probs: Vec<String> = Vec::new();
    if name.is_empty() {
        probs.push("no technology: '@KB add <technology>' names the library file it belongs to (vite, python, unity ...)".into());
    }
    if new.is_empty() {
        probs.push("no entry: start it with a line '## <id>' (lowercase words joined by hyphens), then one 'field: value' line per field".into());
    }
    probs.extend(kb_format_problems(text, None, true));
    let known: HashSet<String> = kb_entries(None).iter().map(|e| py_str(&e["id"])).collect();
    for e in &new {
        let id = py_str(&e["id"]);
        if known.contains(&id) {
            probs.push(format!("{}: this id is already in the library; read it with @KB {} and add only what it lacks, under a new id", id, id));
        }
    }
    if !probs.is_empty() {
        print(&format!("  [KB REFUSED] nothing was added: {}", probs.iter().take(8).cloned().collect::<Vec<_>>().join(" | ")));
        return;
    }
    let lib_tech = kb_entries(Some(&knowledge_dir())).into_iter().find(|e| py_str(&e["file"]) == format!("{}.txt", name)).map_or(name.clone(), |e| py_str(&e["tech"]));
    let to_global = want_global || (is_harness_clone(".") && can_global);
    let folder = if to_global { kb_inbox_dir() } else { kb_project_dir() };
    let _ = crate::storage::make_dirs(&folder);
    let path = os_path_join(&[&folder, &format!("{}.txt", name)]);
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path).unwrap_or_else(|e| panic!("OSError: {}", e));
    let size = f.metadata().map_or(0, |m| m.len());
    let mut body = format!("{}\n{}\n", if size > 0 { String::new() } else { format!("# tech: {}\n", lib_tech) }, text.trim_matches('\n'));
    // Comment (workaround): Python writes this file in text mode, which turns each newline into os.linesep
    if cfg!(windows) {
        body = body.replace('\n', "\r\n");
    }
    f.write_all(body.as_bytes()).unwrap_or_else(|e| panic!("OSError: {}", e));
    _KB_LIBRARY.lock().unwrap().clear();
    // Comment (constraint): kb_entries keeps a folder's entries for 2 seconds, so without this the entry just added was not found by an @KB in the next 2 seconds (rename-qa, 2026-12-23)
    super::knowledge::kb_forget_cache();
    let ids: Vec<String> = new.iter().map(|e| py_str(&e["id"])).collect();
    let _ = working_set_add("kb", &ids);
    if to_global {
        print(&format!("  [KB ADDED] {}, kept in {} (global inbox) and searchable now with @KB; a chat in the harness repository folds it into knowledge/{}.txt and commits it, which is how it reaches other machines", ids.join(", "), path, name));
    } else {
        print(&format!("  [KB ADDED] {}, tracked in {} (project-specific) and searchable now with @KB", ids.join(", "), path));
    }
}

fn strs(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).cloned().unwrap_or_default().iter().map(py_str).collect()
}

/// A file a script read or changed shows which library technologies it uses (the same detection as the project-wide [KNOWLEDGE] line, applied to that file): name the entries of that technology this session read or added before, or, with none, say the library has some; one line per technology per rules window, and the unread hint once per session.
pub fn kb_touch(rels: &[String]) {
    let Some(me) = CURRENT_SESSION.lock().unwrap().clone().filter(|s| !s.is_empty()) else { return };
    if gv(&HARNESS_DIR).is_empty() {
        return;
    }
    let mut uniq: Vec<&String> = Vec::new();
    for r in rels {
        if !uniq.contains(&r) && os_path_isfile(r) && !r.replace('\\', "/").trim_start_matches('/').starts_with("knowledge/") {
            uniq.push(r);
        }
    }
    if uniq.is_empty() {
        return;
    }
    let entries: Vec<Value> = kb_library().into_iter().filter(|e| !e.get("obsolete").map_or(false, truthy)).collect();
    let mut techs: BTreeMap<String, String> = BTreeMap::new();
    for rel in uniq {
        for (tech, why) in kb_active(&entries, Some(&kb_file_facts(rel))) {
            // Comment (decision): a '*' technology (chat interfaces, the compactor, starter) matches every file and would speak on every edit; the project-wide [KNOWLEDGE] line already names it
            if why != "every project" {
                techs.entry(tech).or_insert_with(|| rel.clone());
            }
        }
    }
    if techs.is_empty() {
        return;
    }
    let mut out: Vec<String> = Vec::new();
    {
        let _lock = state_lock("kb_touch");
        let mut reg = load_json(&sessions_path(), json!({}));
        let Some(rec) = reg.get_mut(&me).filter(|r| r.is_object()) else { return };
        let mut ws = rec.get("working_set").filter(|w| truthy(w)).cloned().unwrap_or(json!({}));
        let (held, mut told) = (strs(rec.get("kb_held")), strs(rec.get("kb_told")));
        let (mut said, mut seen) = (strs(ws.get("kb_said")), strs(ws.get("kb_touched")));
        let before = (said.len(), seen.len());
        for (tech, rel) in &techs {
            if !seen.contains(tech) {
                seen.push(tech.clone());
            }
            if said.contains(tech) {
                continue;
            }
            let ids: Vec<String> = entries.iter().filter(|e| py_str(&e["tech"]) == *tech).map(|e| py_str(&e["id"])).collect();
            let mine: Vec<&String> = ids.iter().filter(|i| held.contains(i)).collect();
            // Comment (decision): the owner (2026-12-08) wants knowledge to come back when the work makes it relevant, not on every turn: an entry this session holds is named again the first time a file of its technology is touched in a rules window (a summary may have dropped it); a technology never searched gets one hint per session, so a chat meets the library where it is about to use one
            if !mine.is_empty() {
                out.push(format!("  [KB HELD] /{} uses {}: this session read or added {} before; reread one only if this work needs it (@KB <id>)", rel, tech, mine.iter().take(8).map(|s| s.as_str()).collect::<Vec<_>>().join(", ")));
            } else if !told.contains(tech) {
                out.push(format!("  [KB UNREAD] /{} uses {}: the library has {} entr{} on it that this session has not read -> @KB {} <symptom words> before relying on it", rel, tech, ids.len(), if ids.len() == 1 { "y" } else { "ies" }, tech));
                told.push(tech.clone());
            } else {
                continue;
            }
            said.push(tech.clone());
        }
        if (said.len(), seen.len()) != before {
            ws["kb_said"] = json!(said);
            ws["kb_touched"] = json!(seen);
            rec["working_set"] = ws;
            rec["kb_told"] = json!(told);
            save_json(&sessions_path(), &reg);
        }
    }
    for line in out {
        print(&line);
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

// Comment (workaround): Python's pattern (?<![\w-])<word>(?![\w-]) uses lookarounds the regex crate lacks, so each occurrence's neighbours are checked by hand
fn word_in(w: &str, s: &str) -> bool {
    s.match_indices(w).any(|(i, _)| s[..i].chars().next_back().map_or(true, |c| !is_word(c)) && s[i + w.len()..].chars().next().map_or(true, |c| !is_word(c)))
        || (0..s.len()).filter(|i| s.is_char_boundary(*i) && s[*i..].starts_with(w)).any(|i| s[..i].chars().next_back().map_or(true, |c| !is_word(c)) && s[i + w.len()..].chars().next().map_or(true, |c| !is_word(c)))
}

/// {technology: why} for the technologies this project seems to use, in Python's dict order. The words of a file's '# detect:' line mean: '*' always; '*.ext' a file with that extension; a file name, that file is present; any other word, a dependency name found in a manifest or an import line (the reason names that file).
pub fn kb_active(entries: &[Value], facts: Option<&KbFacts>) -> Vec<(String, String)> {
    let owned;
    let (exts, names, manifests, imports) = match facts {
        Some(f) => f,
        None => {
            owned = kb_project_facts(".");
            &owned
        }
    };
    let mut active: Vec<(String, String)> = Vec::new();
    let set = |active: &mut Vec<(String, String)>, t: &str, why: String| match active.iter_mut().find(|a| a.0 == t) {
        Some(a) => a.1 = why,
        None => active.push((t.to_string(), why)),
    };
    let mut words: Vec<(String, BTreeSet<String>)> = Vec::new();
    for e in entries {
        let tech = py_str(&e["tech"]);
        if e.get("project").map_or(false, truthy) && !active.iter().any(|a| a.0 == tech) {
            set(&mut active, &tech, "project knowledge (knowledge/ in the memory folder)".into());
        }
        let ws = match words.iter_mut().position(|w| w.0 == tech) {
            Some(i) => &mut words[i].1,
            None => {
                words.push((tech.clone(), BTreeSet::new()));
                &mut words.last_mut().unwrap().1
            }
        };
        ws.extend(strs(e.get("detect")));
    }
    for (tech, ws) in &words {
        for w in ws {
            let why = if w == "*" {
                Some("every project".to_string())
            } else if let Some(ext) = w.strip_prefix('*') {
                if w.starts_with("*.") && exts.contains(ext) { Some(format!("a {} file", ext)) } else if w.starts_with("*.") { None } else { find_dep(w, manifests, imports, names) }
            } else {
                find_dep(w, manifests, imports, names)
            };
            if let Some(why) = why {
                set(&mut active, tech, why);
                break;
            }
        }
    }
    active
}

fn find_dep(w: &str, manifests: &[(String, String)], imports: &[(String, String)], names: &BTreeSet<String>) -> Option<String> {
    if names.contains(w) {
        return Some(format!("file {}", w));
    }
    if let Some((p, _)) = manifests.iter().find(|(_, b)| word_in(w, b)) {
        return Some(format!("'{}' in {}", w, p));
    }
    imports.iter().find(|(_, l)| word_in(w, l)).map(|(p, _)| format!("'{}' imported in {}", w, p))
}
