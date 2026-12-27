// /llm_harness/rust/crates/harness-core/src/engine/r4/library.rs
//! harness.py L23272-23540: the [TAGS CHECK] line, the footer's library lines, @KB tags, the knowledge footer rules and @KB search.

use super::kb_facts::kb_library;
use super::kb_ops::kb_active;
use super::knowledge::kb_entries;
use super::layered::py_str;
use super::stubs::{help_lines, print, sessions_path, skill_state, skill_tags, skills_all, working_set_add, CURRENT_SESSION};
use super::tag_match::{file_stacks, item_tags, kb_item_hash, library_match, session_changed_files, tag_files, tag_proposal, tags_text, LIBRARY_BATCH, TAGS_STALE_AFTER};
use super::tags::{tag_registry, TAG_KINDS, TAG_LINES};
use crate::engine::r1::footer_git::{foot_memo, footer_rules_print, FootText};
use crate::engine::r1::pyos::os_path_join;
use crate::engine::r1::{gv, load_json, save_json, truthy, SHARED_DIR};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};

fn strs(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map_or(Vec::new(), |a| a.iter().map(py_str).collect())
}

/// The footer's '[TAGS CHECK]' line for a session with tags, '' while they fit (docs/plan-library.md decision 4): its aim changed since the tags were set (said on every script until '| tags:' is sent again, even unchanged), or since then it changed files of a stack it has not tagged, or none of its last TAGS_STALE_AFTER or more files of a known stack belongs to a stack it has tagged (each of these said once per rules window and tag set, kept in the ledger entry `mine`).
pub fn tags_check(rec: &Value, stags: &Value, mine: &mut Value) -> String {
    let have = strs(stags.get("stack"));
    let tags_num = rec.get("tags_num").filter(|v| !v.is_null());
    let files = tags_num.map_or(Vec::new(), |n| session_changed_files(n.as_i64().or_else(|| py_str(n).parse().ok()).unwrap_or(0)));
    let (mut by, mut mapped): (BTreeMap<String, Vec<String>>, usize) = (BTreeMap::new(), 0);
    for r in &files {
        let st = file_stacks(r);
        mapped += if st.is_empty() { 0 } else { 1 };
        for t in st {
            by.entry(t).or_default().push(r.clone());
        }
    }
    let add: Vec<String> = by.keys().filter(|t| !have.contains(t)).cloned().collect();
    let tf = tag_files();
    let drop: Vec<String> = if mapped >= TAGS_STALE_AFTER { have.iter().filter(|t| tf.get(*t).map_or(false, truthy) && !by.contains_key(*t)).cloned().collect() } else { Vec::new() };
    let tn = rec.get("tags_num").cloned().unwrap_or(Value::Null);
    if mine.get("noted_for").cloned().unwrap_or(Value::Null) != tn {
        mine["noted"] = json!([]);
        mine["noted_for"] = tn;
    }
    let mut noted: BTreeSet<String> = strs(mine.get("noted")).into_iter().collect();
    let mut why: Vec<String> = Vec::new();
    let aim = rec.get("aim").filter(|a| truthy(a)).map_or(String::new(), py_str);
    // Comment (decision): the owner (2026-12-09) wants a session's tags to follow its work and drop what no longer applies; an aim change repeats like [TODO BEHIND], while a guess from files is said once, since files can mislead (a config edit, a one-off script)
    if let Some(was) = rec.get("tags_aim").filter(|w| !w.is_null()).map(py_str) {
        if !aim.is_empty() && was != aim {
            why.push(format!("the aim changed since the tags were set (they were set under '{}')", was.chars().take(100).collect::<String>()));
        }
    }
    for t in &add {
        if noted.insert(format!("add:{}", t)) {
            let fs = &by[t];
            why.push(format!("it changed {} files since then ({}) and {} is not tagged", t, fs.iter().take(3).cloned().collect::<Vec<_>>().join(", ") + if fs.len() > 3 { ", ..." } else { "" }, t));
        }
    }
    for t in &drop {
        if noted.insert(format!("drop:{}", t)) {
            why.push(format!("none of the {} files of a known stack it changed since then is a {} file", mapped, t));
        }
    }
    mine["noted"] = json!(noted);
    if why.is_empty() {
        return String::new();
    }
    let mut want: Vec<String> = have.iter().filter(|t| !drop.contains(t)).cloned().collect();
    want.extend(add);
    want.extend(strs(stags.get("area")));
    want.extend(strs(stags.get("workflow")));
    format!("[TAGS CHECK] {} -> end your @SESSION line with '| tags: {}' changed to fit the work now: add what it needs, drop what it no longer touches (send them unchanged if they still fit); a different task altogether belongs in its own session: say so to the user", why.join("; "), if want.is_empty() { "<official names>".to_string() } else { want.join(", ") })
}

/// The footer's library lines (docs/plan-library.md decisions 4 and 7): this script's tag notes; for a session with tags, [TAGS CHECK] when the work moved away from them and the knowledge its tags make relevant, printed the first time and afterwards only for what is new, changed or newly relevant, from a ledger per session and chat; a session without tags gets tags proposed once per chat and aim. -> True when the session has tags, so the older knowledge hint is not printed.
pub fn library_hint() -> bool {
    for line in TAG_LINES.lock().unwrap().drain(..) {
        print(&line);
    }
    let Some(me) = CURRENT_SESSION.lock().unwrap().clone().filter(|s| !s.is_empty()) else { return false };
    let rec = load_json(&sessions_path(), json!({})).get(&me).filter(|r| truthy(r)).cloned().unwrap_or(json!({}));
    let path = os_path_join(&[&gv(&SHARED_DIR), "library_seen.json"]);
    let mut led = load_json(&path, json!({}));
    if !led.is_object() {
        led = json!({});
    }
    // Comment (decision): the ledger is per session and chat: a new chat does not share the old one's context, so it hears everything relevant again
    let key = format!("{}/{}", me, rec.get("host_session_id").filter(|h| truthy(h)).map_or("-".to_string(), py_str));
    let mut mine = led.get(&key).filter(|m| truthy(m)).cloned().unwrap_or(json!({}));
    // Comment (decision): a fresh rules window (a compaction, @L1_REFRESH, the periodic refresh) means the chat may have lost what the library named, so its list starts over (review 2026-12-09)
    let win = rec.get("l1_anchor").filter(|w| truthy(w)).map_or(String::new(), py_str);
    if !win.is_empty() && mine.get("window") != Some(&json!(win)) {
        mine = json!({"window": win});
    }
    let stags = rec.get("tags").filter(|t| truthy(t)).cloned().unwrap_or(json!({}));
    if !stags.as_object().map_or(false, |o| o.values().any(truthy)) {
        // Comment (decision): the proposal comes back when the aim changes, so a session whose work moved on is asked again (owner, 2026-12-09: sessions follow the work)
        let aim = rec.get("aim").filter(|a| truthy(a)).cloned().unwrap_or(json!(""));
        if mine.get("proposed") != Some(&aim) && !tag_registry().0.is_empty() {
            print(&format!("[TAGS] this session has no tags yet; proposed from the project, its aim and the files it changed: {} -> narrow them to this task and end your @SESSION line with '| tags: <official names, comma-separated>' (@KB tags lists them); the footer then names only the knowledge that fits, and only what is new", tags_text(&tag_proposal(&rec))));
            mine["proposed"] = aim;
            led[&key] = mine;
            save_json(&path, &led);
        }
        return false;
    }
    let line = tags_check(&rec, &stags, &mut mine);
    if !line.is_empty() {
        print(&line);
    }
    let mut rel: Vec<(i64, Value)> = kb_library().into_iter().filter(|e| !e.get("obsolete").map_or(false, truthy)).filter_map(|e| library_match(&stags, &item_tags(&e)).map(|r| (r, e))).collect();
    rel.sort_by_key(|t| -t.0);
    let mut seen: Map<String, Value> = mine.get("seen").and_then(Value::as_object).cloned().unwrap_or_default();
    let mut fresh: Vec<(String, String, String)> = Vec::new();
    for (_, e) in &rel {
        let (iid, h) = (format!("kb:{}", py_str(&e["id"])), kb_item_hash(e));
        if seen.get(&iid) != Some(&json!(h)) {
            let upd = if seen.contains_key(&iid) { ", updated" } else { "" };
            fresh.push((iid, h, format!("{} ({}{})", py_str(&e["id"]), py_str(&e["tech"]), upd)));
        }
    }
    // Comment (decision): only the ids a line names count as seen, so a long list comes in batches over the next scripts; marking the whole list seen hid all but the first eight for good (seen live, review 2026-12-09)
    let named: Vec<_> = fresh.iter().take(LIBRARY_BATCH).cloned().collect();
    for (iid, h, _) in &named {
        seen.insert(iid.clone(), json!(h));
    }
    // Comment (decision): skills share the matcher and the ledger with knowledge (docs/plan-library.md vision), keyed by name and folder hash, so a changed skill is named again
    let skills = skills_all().0;
    let mut srel: Vec<(i64, Value)> = skills.iter().filter_map(|s| library_match(&stags, &skill_tags(s)).map(|r| (r, s.clone()))).collect();
    srel.sort_by_key(|t| -t.0);
    let mut sfresh: Vec<(String, Value, String)> = Vec::new();
    for (_, s) in &srel {
        let iid = format!("skill:{}", py_str(&s["name"]).to_lowercase());
        if seen.get(&iid) != Some(&s["hash"]) {
            let upd = if seen.contains_key(&iid) { ", updated" } else { "" };
            sfresh.push((iid, s["hash"].clone(), format!("{} ({}{})", py_str(&s["name"]), py_str(&s["layer"]), upd)));
        }
    }
    let snamed: Vec<_> = sfresh.iter().take(LIBRARY_BATCH).cloned().collect();
    for (iid, h, _) in &snamed {
        seen.insert(iid.clone(), h.clone());
    }
    let shown = tags_text(&stags);
    let shown_changed = mine.get("tags_shown") != Some(&json!(shown));
    if !skills.is_empty() && (!sfresh.is_empty() || shown_changed) {
        let mut swhat = if srel.is_empty() {
            format!("none of the {} fits these tags", skills.len())
        } else if !sfresh.is_empty() {
            let srest = sfresh.len() - snamed.len();
            format!("{} relevant, {} new to this chat: {}; open one with @PLAYBOOK <name>; {}", srel.len(), sfresh.len(), snamed.iter().map(|t| t.2.as_str()).collect::<Vec<_>>().join(", "), if srest > 0 { format!("the other {} follow on the next scripts", srest) } else { "the rest stay quiet until they change".into() })
        } else {
            format!("{} relevant, all already shown in this chat", srel.len())
        };
        let waiting = srel.iter().filter(|(_, s)| skill_state(s).0 != json!("approved")).count();
        if waiting > 0 {
            swhat.push_str(&format!("; {} of them wait for the owner's approval at their terminal", waiting));
        }
        print(&format!("[LIBRARY] {} -> skills: {}", shown, swhat));
    }
    if !fresh.is_empty() || shown_changed {
        let what = if rel.is_empty() {
            "nothing on file for these tags, so there is nothing to search".to_string()
        } else if !fresh.is_empty() {
            let rest = fresh.len() - named.len();
            format!("{} relevant, {} new to this chat: {}; read one with @KB <id>; {}", rel.len(), fresh.len(), named.iter().map(|t| t.2.as_str()).collect::<Vec<_>>().join(", "), if rest > 0 { format!("the other {} follow on the next scripts", rest) } else { "the rest stay quiet until they change".into() })
        } else {
            format!("{} relevant, all already shown in this chat", rel.len())
        };
        print(&format!("[LIBRARY] {} -> knowledge: {}", shown, what));
    }
    mine["seen"] = Value::Object(seen);
    mine["tags_shown"] = json!(shown);
    led[&key] = mine;
    save_json(&path, &led);
    true
}

/// @KB tags: the official tag list by kind, each official name with the other names it understands.
pub fn print_tags() {
    let (kinds, other) = tag_registry();
    print("\n=== OFFICIAL TAGS (knowledge/tags.list) ===");
    if kinds.is_empty() {
        print("  no tag list is installed here (knowledge/tags.list next to harness.py is missing); run setup again from an up-to-date copy of the harness");
        return;
    }
    let mut alias: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (a, n) in &other {
        alias.entry(py_str(n)).or_default().push(a.clone());
    }
    for k in TAG_KINDS {
        let mut names: Vec<&String> = kinds.iter().filter(|(_, v)| v.as_str() == Some(k)).map(|(n, _)| n).collect();
        names.sort();
        let parts: Vec<String> = names.iter().map(|n| match alias.get(*n) {
            Some(a) => {
                let mut a = a.clone();
                a.sort();
                format!("{} ({})", n, a.join(", "))
            }
            None => n.to_string(),
        }).collect();
        print(&format!("  {}: {}", k, parts.join(", ")));
    }
    print("  write the official name; the names in brackets are only understood. A session tags its task by ending its @SESSION line with '| tags: <official names, comma-separated>'; a new tag needs the user's OK.");
}

/// What the knowledge lines compare: the library's technologies this project seems to use, their entry ids, the entries new since this chat last looked, and what it saw then (per chat, in a small machine-local file). -> an object, or null when nothing on file fits this project.
pub fn kb_hint_state() -> Value {
    let entries = kb_entries(None);
    let mut active: Vec<String> = if entries.is_empty() { Vec::new() } else { kb_active(&entries, None).into_iter().map(|a| a.0).collect() };
    active.sort();
    if active.is_empty() {
        return Value::Null;
    }
    let path = os_path_join(&[&gv(&SHARED_DIR), "kb_hint.json"]);
    let mut seen = load_json(&path, json!({}));
    if !truthy(&seen) {
        seen = json!({});
    }
    let key = CURRENT_SESSION.lock().unwrap().clone().filter(|s| !s.is_empty()).unwrap_or_else(|| "-".into());
    let mut prev = seen.get(&key).cloned().unwrap_or(Value::Null);
    if prev.is_array() {
        prev = json!({"active": prev});
    }
    // Comment (decision): the owner asked (2026-12-06) that entries added to the library are announced with their tags, so the AI judges for itself whether they touch its work; entries are compared per chat, and a chat that has not seen the library before gets the usual hint instead
    let prev_ids: Option<Vec<String>> = if truthy(&prev) { prev.get("ids").filter(|i| !i.is_null()).map(|i| strs(Some(i))) } else { None };
    let in_active = |e: &Value| active.contains(&py_str(&e["tech"]));
    let new: Vec<Value> = entries.iter().filter(|e| in_active(e) && prev_ids.as_ref().map_or(false, |ids| !ids.contains(&py_str(&e["id"])))).cloned().collect();
    let mut ids: Vec<String> = entries.iter().filter(|e| in_active(e)).map(|e| py_str(&e["id"])).collect();
    ids.sort();
    json!({"active": active, "ids": ids, "new": new, "prev": prev, "path": path, "seen": seen, "key": key})
}

pub fn _foot_knowledge_new(_why: &str) -> FootText {
    let new = strs_entries(&foot_memo("kb", kb_hint_state)["new"]);
    let mut tags: Vec<String> = Vec::new();
    for e in &new {
        for t in e.get("tags").filter(|t| truthy(t)).map_or(String::new(), py_str).split(',') {
            let t = t.trim().to_string();
            if !t.is_empty() && !t.contains("confidence") && !tags.contains(&t) {
                tags.push(t);
            }
        }
    }
    let techs: BTreeSet<String> = new.iter().map(|e| py_str(&e["tech"])).collect();
    FootText::One(format!("  [KNOWLEDGE NEW] {} entr{} added since this chat last looked ({}; tags: {}): if your work touches these, read them with @KB <tag>, otherwise ignore them", new.len(), if new.len() == 1 { "y" } else { "ies" }, techs.into_iter().collect::<Vec<_>>().join(", "), tags.iter().take(14).cloned().collect::<Vec<_>>().join(", ") + if tags.len() > 14 { ", ..." } else { "" }))
}

fn strs_entries(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

pub fn _foot_knowledge(_why: &str) -> FootText {
    let active = strs(foot_memo("kb", kb_hint_state).get("active"));
    FootText::One(format!("  [KNOWLEDGE] pitfalls on file for what this project uses: {} | new chat (initialize project): search relevant @KB <technology or symptom words> and pin key findings to this session{}", active.join(", "), if active.iter().any(|a| a == "starter") { " | starting a project or preparing it to scale: @KB starter <topic words>" } else { "" }))
}

/// The footer's knowledge lines, footer rules on the knowledge signals: the library's technologies this project uses, the first time in a chat and again when that list changes, and entries added since this chat last looked; then what this chat has now seen is remembered.
pub fn kb_hint() {
    footer_rules_print(&["KNOWLEDGE NEW", "KNOWLEDGE"]);
    let mut st = kb_hint_state();
    if st.is_null() {
        return;
    }
    let now = json!({"active": st["active"], "ids": st["ids"]});
    let key = py_str(&st["key"]);
    if st["seen"].get(&key) != Some(&now) {
        st["seen"][&key] = now;
        save_json(&py_str(&st["path"]), &st["seen"]);
    }
}

/// The word and what it may be the plural of (freezes -> freeze, freez), so a plural finds its singular.
pub fn kb_stems(word: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::from([word.to_string()]);
    let n = word.chars().count();
    if n > 3 && word.ends_with('s') {
        out.insert(word[..word.len() - 1].to_string());
    }
    if n > 4 && word.ends_with("es") {
        out.insert(word[..word.len() - 2].to_string());
    }
    out
}

pub const KB_STOP: &[&str] = &["a", "an", "the", "of", "in", "on", "at", "to", "from", "for", "with", "and", "or", "is", "are", "it", "my", "when", "how", "why", "what", "after", "before", "every", "each", "by", "as", "be", "not", "do", "does", "i", "out", "into", "this", "that"];

/// ([entries], hidden): the entries that match the words, best first. A word is a strong match when it names the entry's technology, is one of its tags or is part of its id, and a weak one when it appears in a tag phrase or in its symptom, trap or fix. An entry qualifies with one strong match or two matched words, and only when it covers at least 70% as much of the question as the best entry does, so one common word never pulls in unrelated entries. A technology the project does not seem to use is shown only when the words name it or include 'all'; hidden counts the matches left out for that reason. Retired entries need the word 'obsolete'.
pub fn kb_rank(words: &str, entries: &[Value], active: &[(String, String)]) -> (Vec<Value>, usize) {
    let toks: Vec<String> = Regex::new(r"[^\w.+#-]+").unwrap().split(&words.to_lowercase()).filter(|w| !w.is_empty() && !KB_STOP.contains(w)).map(String::from).collect();
    let (old, every) = (toks.iter().any(|t| t == "obsolete"), toks.iter().any(|t| t == "all"));
    let toks: Vec<String> = toks.into_iter().filter(|t| t != "obsolete" && t != "all").collect();
    let (seps, wre) = (Regex::new(r"[-_ ]+").unwrap(), Regex::new(r"[\w.+#-]+").unwrap());
    let mut found: Vec<(Value, BTreeSet<String>, BTreeSet<String>, bool)> = Vec::new();
    for e in entries {
        if e.get("obsolete").map_or(false, truthy) && !old {
            continue;
        }
        let tech = py_str(&e["tech"]).to_lowercase();
        let mut tech_words: HashSet<String> = seps.split(&tech).filter(|w| w.chars().count() >= 3 && !["python", "core", "api", "lang", "client", "sdk"].contains(w)).map(String::from).collect();
        tech_words.insert(tech.clone());
        let (mut full, mut sub): (BTreeSet<String>, BTreeSet<String>) = (BTreeSet::new(), BTreeSet::new());
        for tag in e.get("tags").filter(|t| truthy(t)).map_or(String::new(), py_str).to_lowercase().split(',') {
            let tag = tag.trim();
            if !tag.is_empty() {
                full.extend(kb_stems(tag));
                for w in seps.split(tag).filter(|w| w.chars().count() >= 3) {
                    sub.extend(kb_stems(w));
                }
            }
        }
        let body = ["symptom", "trap", "fix"].iter().map(|k| e.get(*k).filter(|v| truthy(v)).map_or(String::new(), py_str)).collect::<Vec<_>>().join(" ").to_lowercase();
        let text: BTreeSet<String> = wre.find_iter(&body).flat_map(|w| kb_stems(w.as_str())).collect();
        let ident = py_str(&e["id"]).to_lowercase();
        let (mut strong, mut weak): (BTreeSet<String>, BTreeSet<String>) = (BTreeSet::new(), BTreeSet::new());
        for t in &toks {
            let ts = kb_stems(t);
            let n = t.chars().count();
            if tech_words.contains(t) || !ts.is_disjoint(&full) || (n >= 4 && ident.contains(t.as_str())) {
                strong.insert(t.clone());
            } else if n >= 4 && (!ts.is_disjoint(&sub) || !ts.is_disjoint(&text)) {
                weak.insert(t.clone());
            }
        }
        if !strong.is_empty() || weak.len() >= 2 {
            let named = strong.iter().any(|t| tech_words.contains(t));
            found.push((e.clone(), strong, weak, named));
        }
    }
    if found.is_empty() {
        return (Vec::new(), 0);
    }
    let top = found.iter().map(|x| x.1.len() + x.2.len()).max().unwrap();
    let (mut scored, mut hidden): (Vec<(i64, String, String, Value)>, usize) = (Vec::new(), 0);
    for (e, strong, weak, named) in found {
        if (strong.len() + weak.len()) * 10 < top * 7 {
            continue;
        }
        let tech = py_str(&e["tech"]);
        let is_active = active.iter().any(|a| a.0 == tech);
        if !every && !is_active && !named {
            hidden += 1;
            continue;
        }
        scored.push((-((3 * strong.len() + weak.len()) as i64 + if is_active { 1 } else { 0 }), tech, py_str(&e["id"]), e));
    }
    scored.sort_by(|a, b| (a.0, &a.1, &a.2).cmp(&(b.0, &b.1, &b.2)));
    (scored.into_iter().map(|s| s.3).collect(), hidden)
}

/// @HELP KB [<technology or symptom words>]: without words, the technologies in the library and which of them this project seems to use; with words, the best matching entries of those technologies (at most 6, about 5000 characters), the rest as ids.
pub fn print_kb(words: &str) {
    if words.trim().to_lowercase() == "tags" {
        print_tags();
        return;
    }
    let entries = kb_entries(None);
    print("\n=== KNOWLEDGE ===");
    if entries.is_empty() {
        print("  no knowledge library is installed here (the knowledge folder next to harness.py is missing or empty); run setup again from an up-to-date copy of the harness");
        return;
    }
    let mut techs: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
    for e in &entries {
        techs.entry(py_str(&e["tech"])).or_default().push(e);
    }
    let active = kb_active(&entries, None);
    if words.trim().is_empty() {
        // Comment (decision): @HELP KB and @HELP @KB both land here, and a chat looking for how to add an entry found only the catalog (2026-12-08), so the command's own card line comes first
        print(&help_lines(&["@KB".to_string()], "").join("\n"));
        print("  pitfalls that AIs keep falling into, by technology; search with @HELP KB <technology or symptom words> (add the word all to include technologies this project does not use, obsolete for retired entries):");
        for (t, es) in &techs {
            let used = active.iter().find(|a| &a.0 == t).map_or(String::new(), |a| format!("   [used here: {}]", a.1));
            print(&format!("    {:<22} {} entr{}{}", t, es.len(), if es.len() == 1 { "y" } else { "ies" }, used));
        }
        return;
    }
    // Comment (decision): the restore after a full print names entries by id, so an exact id prints that entry
    let exact: Vec<Value> = entries.iter().filter(|e| py_str(&e["id"]).to_lowercase() == words.trim().to_lowercase()).cloned().collect();
    let (hits, hidden) = if exact.is_empty() { kb_rank(words, &entries, &active) } else { (exact, 0) };
    let other = if hidden > 0 { format!("  ({} more match{} in technologies this project does not seem to use; add the word all to include {})", hidden, if hidden == 1 { "" } else { "es" }, if hidden == 1 { "it" } else { "them" }) } else { String::new() };
    if hits.is_empty() {
        print(&format!("  nothing matches '{}'. technologies: {}", words.trim(), techs.keys().cloned().collect::<Vec<_>>().join(", ")));
        if !other.is_empty() {
            print(&other);
        }
        return;
    }
    let (mut used, mut shown, mut read) = (0usize, 0usize, Vec::new());
    for e in &hits {
        let ob = e.get("obsolete").filter(|o| truthy(o)).map_or(String::new(), |o| format!("   (OBSOLETE: {})", py_str(o)));
        let mut lines = vec![format!("  [{}] {}{}", py_str(&e["tech"]), py_str(&e["id"]), ob)];
        for k in ["tags", "symptom", "trap", "fix", "observed", "variables", "versions", "verified"] {
            if let Some(v) = e.get(k).filter(|v| truthy(v)) {
                lines.push(format!("    {}: {}", k, py_str(v)));
            }
        }
        let block = lines.join("\n");
        let blen = block.chars().count();
        if shown >= 6 || (shown > 0 && used + blen > 5000) {
            break;
        }
        print(&block);
        used += blen;
        shown += 1;
        read.push(py_str(&e["id"]));
    }
    let _ = working_set_add("kb", &read);
    if hits.len() > shown {
        print(&format!("  ({} more match: {}; narrow the words to see them)", hits.len() - shown, hits[shown..].iter().take(12).map(|e| py_str(&e["id"])).collect::<Vec<_>>().join(", ")));
    }
    if !other.is_empty() {
        print(&other);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn kb_rank_and_tags_check_match_python() {
        // Comment (constraint): the knowledge folder env and the cached tag list are process-wide (see suite_ports::library_tags)
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        crate::engine::r4::tags::_TAG_REGISTRY.lock().unwrap().clear();
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let kdir = format!("{}/knowledge", root);
        #[allow(unused_unsafe)]
        unsafe {
            std::env::set_var("LLM_HARNESS_KNOWLEDGE", &kdir)
        };
        let qs = json!(["python asyncio hang", "docker", "freezes when the thread hands off", "all oauth redirect", "obsolete compactor", "the of and", "rust serde", "windows rename overwrite", "starter docker"]);
        let active = json!([["python-core", "x"], ["compactor", "y"], ["starter", "z"]]);
        let recs = json!([[{"aim": "new aim", "tags_aim": "old aim"}, {"stack": ["python"]}, {}], [{"aim": "same", "tags_aim": "same"}, {"stack": ["rust"], "area": ["testing"]}, {"noted": ["x"], "noted_for": 5}], [{"aim": "", "tags_aim": "old"}, {}, {}]]);
        let py = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\nQ = json.loads({:?}); A = dict(json.loads({:?})); R = json.loads({:?})\nes = h.kb_entries({:?})\nout = []\nfor q in Q:\n    hs, hid = h.kb_rank(q, es, A)\n    out.append([[e['id'] for e in hs], hid])\nck = []\nfor rec, st, mine in R:\n    ck.append([h.tags_check(rec, st, mine), mine])\nprint(json.dumps([out, ck, [sorted(h.kb_stems(w)) for w in ('freezes', 'bus', 'tests', 'class')]]))", root, qs.to_string(), active.to_string(), recs.to_string(), kdir);
        let Ok(out) = Command::new("python3").arg("-c").arg(&py).env("LLM_HARNESS_KNOWLEDGE", &kdir).output() else { return };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let es = kb_entries(Some(&kdir));
        let act: Vec<(String, String)> = active.as_array().unwrap().iter().map(|a| (py_str(&a[0]), py_str(&a[1]))).collect();
        let got: Vec<Value> = qs.as_array().unwrap().iter().map(|q| {
            let (hs, hid) = kb_rank(q.as_str().unwrap(), &es, &act);
            json!([hs.iter().map(|e| py_str(&e["id"])).collect::<Vec<_>>(), hid])
        }).collect();
        assert_eq!(json!(got), want[0], "kb_rank");
        let ck: Vec<Value> = recs.as_array().unwrap().iter().map(|r| {
            let mut mine = r[2].clone();
            let line = tags_check(&r[0], &r[1], &mut mine);
            json!([line, mine])
        }).collect();
        assert_eq!(json!(ck), want[1], "tags_check");
        assert_eq!(json!(["freezes", "bus", "tests", "class"].map(kb_stems)), want[2], "kb_stems");
    }
}
