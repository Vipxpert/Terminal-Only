// /llm_harness/rust/crates/harness-core/src/engine/r4b/merges.rs
// harness.py 25517-25643: the three-way merges of the project memory (notes.md, verdicts.json, tokens.json, tree_hashes.json), git's merge driver entry, and the drivers registered in this repository's git config.

use super::stubs::*;
#[allow(unused_imports)]
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use crate::engine::r3::*;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::sync::LazyLock;

/// (notes, next_id) from the text of notes.md; unknown lines (git's conflict markers, say) are an error.
pub fn parse_notes_text(text: &str) -> Result<(Vec<Value>, i64), String> {
    static FM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[(pin|for|own): ([^\]]+)\] (.+)$").unwrap());
    let (mut next_id, mut notes) = (1i64, vec![]);
    for line in splitlines(text) {
        if let Some(h) = NOTE_HEADER_RE.captures(line) {
            next_id = next_id.max(h[1].parse().unwrap_or(0));
        } else if !line.trim().is_empty() {
            let Some(e) = NOTE_ENTRY_RE.captures(line) else {
                return Err(format!("unrecognized line in notes.md: {}", cprefix(line, 80)));
            };
            let (nid, body) = (e[1].to_uppercase(), e[2].to_string());
            let note = match FM.captures(&body) {
                Some(f) => json!({"id": nid, "text": &f[3], "for": f[2].split(',').map(|x| x.trim()).filter(|x| !x.is_empty()).collect::<Vec<_>>(), "own": &f[1] == "own"}),
                None => json!({"id": nid, "text": body, "for": null, "own": false}),
            };
            notes.push(note);
            next_id = next_id.max(nid[1..].parse::<i64>().unwrap_or(0) + 1);
        }
    }
    Ok((notes, next_id))
}

fn note_num(id: &str) -> i64 {
    id.get(1..).and_then(|s| s.parse().ok()).unwrap_or(0)
}

/// Three-way merge of notes.md by note id. Returns the merged file text.
pub fn merge_notes_text(base: &str, ours: &str, theirs: &str) -> Result<String, String> {
    let ((b, _), (o, next_o), (t, next_t)) = (parse_notes_text(base)?, parse_notes_text(ours)?, parse_notes_text(theirs)?);
    let by_id = |side: &[Value]| -> Map<String, Value> { side.iter().map(|n| (py_str(vget(n, "id")), n.clone())).collect() };
    let (bm, om, tm) = (by_id(&b), by_id(&o), by_id(&t));
    let fors = |x: &Value| -> Value { if truthy(vget(x, "for")) { vget(x, "for").clone() } else { json!([]) } };
    let same = |x: &Value, y: &Value| vget(x, "text") == vget(y, "text") && fors(x) == fors(y);
    let mut merged = om.clone();
    let mut extra: Vec<Value> = vec![];
    for (nid, note) in &tm {
        if let Some(bn) = bm.get(nid) {
            if !om.contains_key(nid) || same(note, bn) {
                continue;
            }
            if same(&om[nid], bn) {
                merged.insert(nid.clone(), note.clone());
            } else if !same(&om[nid], note) {
                let mut n = note.clone();
                n["text"] = json!(format!("(the other side's edit of {nid}) {}", py_str(vget(note, "text"))));
                extra.push(n);
            }
        } else if !om.contains_key(nid) {
            merged.insert(nid.clone(), note.clone());
        } else if !same(&om[nid], note) {
            extra.push(note.clone());
        }
    }
    for nid in bm.keys() {
        if !tm.contains_key(nid) && om.contains_key(nid) && same(&om[nid], &bm[nid]) {
            merged.remove(nid);
        }
    }
    let mut next_id = merged.keys().map(|k| note_num(k) + 1).chain([next_o, next_t]).max().unwrap_or(1);
    for note in extra {
        let mut n = note;
        let id = format!("N{next_id:03}");
        n["id"] = json!(id);
        merged.insert(id, n);
        next_id += 1;
    }
    let mut notes: Vec<&Value> = merged.values().collect();
    notes.sort_by_key(|n| note_num(vget(n, "id").as_str().unwrap_or("")));
    let mut lines = vec![format!("<!-- llm_harness_notes_next_id: {next_id} -->")];
    for n in notes {
        lines.push(format!("- [{}] {}{}", py_str(vget(n, "id")), note_mark(n), py_str(vget(n, "text"))));
    }
    Ok(lines.join("\n") + "\n")
}

fn load_object(text: &str, what: &str) -> Result<Value, String> {
    let data: Value = if text.trim().is_empty() { json!({}) } else { serde_json::from_str(text).map_err(|e| e.to_string())? };
    if !data.is_object() {
        return Err(format!("{what} is not a JSON object"));
    }
    Ok(data)
}

fn time_of(v: &Value) -> f64 {
    py_float(vget(v, "time"))
}

/// Three-way merge of verdicts.json, entry by entry in 'verdicts', 'campaigns' and 'links'.
pub fn merge_verdicts_text(base: &str, ours: &str, theirs: &str) -> Result<String, String> {
    let (b, o, t) = (load_object(base, "verdicts.json")?, load_object(ours, "verdicts.json")?, load_object(theirs, "verdicts.json")?);
    let mut out = o.clone();
    let newer = |x: &Value, y: &Value| if time_of(y) > time_of(x) { y.clone() } else { x.clone() };
    let sect = |side: &Value, s: &str| -> Map<String, Value> { vget(side, s).as_object().cloned().unwrap_or_default() };
    for section in ["verdicts", "campaigns", "links"] {
        let (bs, os_, ts) = (sect(&b, section), sect(&o, section), sect(&t, section));
        let mut merged = os_.clone();
        for (key, tv) in &ts {
            if let Some(bv) = bs.get(key) {
                if !os_.contains_key(key) || tv == bv {
                    continue;
                }
                if os_[key] == *bv {
                    merged.insert(key.clone(), tv.clone());
                } else if os_[key] != *tv {
                    merged.insert(key.clone(), newer(&os_[key], tv));
                }
            } else if !os_.contains_key(key) {
                merged.insert(key.clone(), tv.clone());
            } else if os_[key] != *tv {
                merged.insert(key.clone(), newer(&os_[key], tv));
            }
        }
        for key in bs.keys() {
            if !ts.contains_key(key) && os_.get(key) == bs.get(key) && os_.contains_key(key) {
                merged.remove(key);
            }
        }
        if !merged.is_empty() || o.get(section).is_some() || t.get(section).is_some() {
            out[section] = Value::Object(merged);
        }
    }
    Ok(dumps(&out, Some(1), false))
}

/// Three-way merge of tokens.json: distinct <account>@<machine> buckets stay separate, while same-bucket and same-session deltas since base add up.
// Comment (decision): this replaces the re-export of crate::state's typed merge, which kept only tokens, pastes, chars and sessions, so every merged tokens.json lost account, machine, last_tok, last_chars and last_session, and its two-space layout differed from harness.py's one space
pub fn merge_tokens_text(base: &str, ours: &str, theirs: &str) -> Result<String, String> {
    let load = |text: &str| -> Result<Map<String, Value>, String> {
        let data: Value = if text.trim().is_empty() { json!({}) } else { serde_json::from_str(text).map_err(|e| e.to_string())? };
        if !data.is_object() {
            return Err("tokens.json is not a JSON object".into());
        }
        Ok(tokens::_normalize_tokens_doc(&data)["buckets"].as_object().cloned().unwrap_or_default())
    };
    let (bb, ob, tb) = (load(base)?, load(ours)?, load(theirs)?);
    let n = |v: &Value, k: &str| v.get(k).and_then(Value::as_i64).unwrap_or(0);
    // Comment (invariant): ours keeps its own count and gains only what theirs added since base, never less than ours
    let bump = |o: &Value, t: &Value, b: &Value, k: &str| json!(n(o, k).max(n(o, k) + (n(t, k) - n(b, k)).max(0)));
    let empty = json!({});
    let keys: std::collections::BTreeSet<&String> = bb.keys().chain(ob.keys()).chain(tb.keys()).collect();
    let mut merged = Map::new();
    for bkey in keys {
        let (o_ent, t_ent) = match (ob.get(bkey), tb.get(bkey)) {
            (None, None) => continue,
            (None, Some(t)) => {
                merged.insert(bkey.clone(), t.clone());
                continue;
            }
            (Some(o), None) => {
                merged.insert(bkey.clone(), o.clone());
                continue;
            }
            (Some(o), Some(t)) => (o, t),
        };
        let b_ent = bb.get(bkey).unwrap_or(&empty);
        let mut ent = o_ent.clone();
        for k in ["tokens", "pastes", "chars"] {
            ent[k] = bump(o_ent, t_ent, b_ent, k);
        }
        let sess = |v: &Value| v.get("sessions").and_then(Value::as_object).cloned().unwrap_or_default();
        let (bs, os, ts) = (sess(b_ent), sess(o_ent), sess(t_ent));
        let skeys: std::collections::BTreeSet<&String> = bs.keys().chain(os.keys()).chain(ts.keys()).collect();
        let mut ms = Map::new();
        for skey in skeys {
            match (os.get(skey), ts.get(skey)) {
                (None, None) => {}
                (None, Some(t)) => {
                    ms.insert(skey.clone(), t.clone());
                }
                (Some(o), None) => {
                    ms.insert(skey.clone(), o.clone());
                }
                (Some(o), Some(t)) => {
                    let mut s = o.clone();
                    for k in ["tokens", "pastes", "chars"] {
                        s[k] = bump(o, t, bs.get(skey).unwrap_or(&empty), k);
                    }
                    ms.insert(skey.clone(), s);
                }
            }
        }
        ent["sessions"] = Value::Object(ms);
        merged.insert(bkey.clone(), ent);
    }
    Ok(dumps(&json!({"buckets": merged}), Some(1), true))
}

/// Merge of tree_hashes.json by node: the newer 'time' wins.
pub fn merge_tree_hashes_text(base: &str, ours: &str, theirs: &str) -> Result<String, String> {
    let (o, t) = (load_object(ours, "tree_hashes.json")?, load_object(theirs, "tree_hashes.json")?);
    load_object(base, "tree_hashes.json")?;
    let mut merged = vget(&o, "nodes").as_object().cloned().unwrap_or_default();
    for (key, tv) in vget(&t, "nodes").as_object().cloned().unwrap_or_default() {
        let replace = match merged.get(&key) {
            None => true,
            Some(ov) => ov.is_null() || time_of(&tv) > time_of(ov),
        };
        if replace {
            merged.insert(key, tv);
        }
    }
    Ok(dumps(&json!({"nodes": merged}), Some(1), true))
}

fn parse_bullet_entries(lines: &[&str]) -> Option<Vec<String>> {
    let mut out: Vec<String> = vec![];
    let mut cur: Vec<&str> = vec![];
    for ln in lines {
        if ln.trim().is_empty() {
            if !cur.is_empty() {
                out.push(cur.join("\n"));
                cur.clear();
            }
        } else if ln.starts_with("- ") || ln.starts_with("* ") {
            if !cur.is_empty() {
                out.push(cur.join("\n"));
                cur.clear();
            }
            cur.push(*ln);
        } else if (ln.starts_with(' ') || ln.starts_with('\t')) && !cur.is_empty() {
            cur.push(*ln);
        } else {
            return None;
        }
    }
    if !cur.is_empty() {
        out.push(cur.join("\n"));
    }
    Some(out)
}

fn merge_bullet_lists(base: &[String], ours: &[String], theirs: &[String]) -> Vec<String> {
    use std::collections::HashSet;
    let b_set: HashSet<&str> = base.iter().map(String::as_str).collect();
    let o_set: HashSet<&str> = ours.iter().map(String::as_str).collect();
    let t_set: HashSet<&str> = theirs.iter().map(String::as_str).collect();
    let mut out: Vec<String> = vec![];
    let mut seen: HashSet<&str> = HashSet::new();
    for e in ours {
        if !b_set.contains(e.as_str()) && seen.insert(e.as_str()) {
            out.push(e.clone());
        }
    }
    for e in theirs {
        if !b_set.contains(e.as_str()) && !o_set.contains(e.as_str()) && seen.insert(e.as_str()) {
            out.push(e.clone());
        }
    }
    for e in ours {
        if b_set.contains(e.as_str()) && t_set.contains(e.as_str()) && seen.insert(e.as_str()) {
            out.push(e.clone());
        }
    }
    out
}

fn split_unreleased(text: &str) -> Result<(String, Vec<String>, String), String> {
    let lines: Vec<&str> = splitlines(text);
    if lines.iter().any(|l| l.starts_with("<<<<<<< ") || l.starts_with(">>>>>>> ")) {
        return Err("conflict markers present in CHANGELOG.md".to_string());
    }
    let Some(u_idx) = lines.iter().position(|l| l.trim() == "## Unreleased") else {
        return Err("CHANGELOG.md has no '## Unreleased' section".to_string());
    };
    let mut end_idx = lines.len();
    for (i, l) in lines.iter().enumerate().skip(u_idx + 1) {
        if l.starts_with("## ") {
            end_idx = i;
            break;
        }
    }
    let head = lines[..=u_idx].join("\n");
    let body = parse_bullet_entries(&lines[u_idx + 1..end_idx])
        .ok_or_else(|| "unrecognized non-bullet line under '## Unreleased'".to_string())?;
    let tail = lines[end_idx..].join("\n");
    Ok((head, body, tail))
}

/// Three-way merge of CHANGELOG.md entries under `## Unreleased`; falls back to Err if both sides edit outside it.
pub fn merge_changelog_text(base: &str, ours: &str, theirs: &str) -> Result<String, String> {
    let (b_head, b_entries, b_tail) = if base.trim().is_empty() {
        (String::new(), vec![], String::new())
    } else {
        split_unreleased(base)?
    };
    let (o_head, o_entries, o_tail) = split_unreleased(ours)?;
    let (t_head, t_entries, t_tail) = split_unreleased(theirs)?;
    let head = if o_head == t_head || t_head == b_head {
        o_head
    } else if o_head == b_head {
        t_head
    } else {
        return Err("both sides modified CHANGELOG.md header above '## Unreleased'".to_string());
    };
    let tail = if o_tail == t_tail || t_tail == b_tail {
        o_tail
    } else if o_tail == b_tail {
        t_tail
    } else {
        return Err("both sides modified CHANGELOG.md sections below '## Unreleased'".to_string());
    };
    let merged = merge_bullet_lists(&b_entries, &o_entries, &t_entries);
    let mut parts = vec![head];
    if !merged.is_empty() {
        parts.push(merged.join("\n\n"));
    }
    if !tail.is_empty() {
        parts.push(tail);
    }
    Ok(parts.join("\n\n") + "\n")
}

fn split_backlog(text: &str) -> Result<(String, Vec<(String, Vec<String>)>), String> {
    let lines: Vec<&str> = splitlines(text);
    if lines.iter().any(|l| l.starts_with("<<<<<<< ") || l.starts_with(">>>>>>> ")) {
        return Err("conflict markers present in docs/backlog.md".to_string());
    }
    let first_sec = lines.iter().position(|l| l.starts_with("## ")).unwrap_or(lines.len());
    let head = lines[..first_sec].join("\n").trim_end_matches('\n').to_string();
    let mut sections: Vec<(String, Vec<String>)> = vec![];
    let mut i = first_sec;
    while i < lines.len() {
        let heading = lines[i].trim_end().to_string();
        if sections.iter().any(|(h, _)| h == &heading) {
            return Err(format!("duplicate section heading in docs/backlog.md: {heading}"));
        }
        let mut j = i + 1;
        while j < lines.len() && !lines[j].starts_with("## ") {
            j += 1;
        }
        let entries = parse_bullet_entries(&lines[i + 1..j])
            .ok_or_else(|| format!("unrecognized non-bullet line under '{heading}'"))?;
        sections.push((heading, entries));
        i = j;
    }
    Ok((head, sections))
}

/// Three-way section-aware merge of docs/backlog.md bullets; falls back to Err on conflict markers, duplicate headings, non-bullet lines, or dual header edits.
pub fn merge_backlog_text(base: &str, ours: &str, theirs: &str) -> Result<String, String> {
    let (b_head, b_secs) = if base.trim().is_empty() {
        (String::new(), vec![])
    } else {
        split_backlog(base)?
    };
    let (o_head, o_secs) = split_backlog(ours)?;
    let (t_head, t_secs) = split_backlog(theirs)?;
    let head = if o_head == t_head || t_head == b_head {
        o_head
    } else if o_head == b_head {
        t_head
    } else {
        return Err("both sides modified docs/backlog.md header above first section".to_string());
    };
    let b_map: std::collections::HashMap<&str, &[String]> = b_secs.iter().map(|(h, e)| (h.as_str(), e.as_slice())).collect();
    let o_map: std::collections::HashMap<&str, &[String]> = o_secs.iter().map(|(h, e)| (h.as_str(), e.as_slice())).collect();
    let t_map: std::collections::HashMap<&str, &[String]> = t_secs.iter().map(|(h, e)| (h.as_str(), e.as_slice())).collect();
    let mut order: Vec<&str> = o_secs.iter().map(|(h, _)| h.as_str()).collect();
    for (h, _) in &t_secs {
        if !o_map.contains_key(h.as_str()) {
            order.push(h.as_str());
        }
    }
    let mut parts: Vec<String> = vec![];
    if !head.is_empty() {
        parts.push(head);
    }
    for h in order {
        let b_e = b_map.get(h).copied().unwrap_or(&[]);
        let o_e = o_map.get(h).copied().unwrap_or(&[]);
        let t_e = t_map.get(h).copied().unwrap_or(&[]);
        if (!o_map.contains_key(h) && b_map.contains_key(h) && t_e == b_e)
            || (!t_map.contains_key(h) && b_map.contains_key(h) && o_e == b_e)
        {
            continue;
        }
        let merged = merge_bullet_lists(b_e, o_e, t_e);
        if merged.is_empty() {
            parts.push(h.to_string());
        } else {
            parts.push(format!("{h}\n\n{}", merged.join("\n")));
        }
    }
    Ok(parts.join("\n\n") + "\n")
}

/// git's own line merge of three files, written into `ours`; what really clashes stays there between conflict markers and is an Err.
fn merge_as_plain_text(base: &str, ours: &str, theirs: &str) -> Result<(), String> {
    let out = std::process::Command::new("git")
        .args(["merge-file", "-L", "ours", "-L", "base", "-L", "theirs", ours, base, theirs])
        .output()
        .map_err(|e| format!("git did not start: {e}"))?;
    match out.status.code() {
        Some(0) => Ok(()),
        Some(n) if (1..128).contains(&n) => Err(format!("{n} conflict(s) marked in the file")),
        _ => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
    }
}

/// git's merge driver: --merge-memory <notes|verdicts|tokens|treehashes|changelog|backlog> <base> <ours> <theirs>. Returns the exit code.
// Comment (workaround): Python ended the process with sys.exit; the code is returned for main to exit with
pub fn merge_memory_cli(args: &[String]) -> i32 {
    let run = || -> Result<(), String> {
        if args.len() < 4 {
            return Err(format!("not enough values to unpack (expected 4, got {})", args.len()));
        }
        let (kind, ours_p) = (&args[0], &args[2]);
        let mut texts = vec![];
        for path in &args[1..4] {
            match std::fs::read(path) {
                Ok(b) => texts.push(String::from_utf8(b).map_err(|e| e.to_string())?.replace("\r\n", "\n")),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => texts.push(String::new()),
                Err(e) => return Err(py_oserror(&e, path)),
            }
        }
        let f: fn(&str, &str, &str) -> Result<String, String> = match kind.as_str() {
            "notes" => merge_notes_text,
            "verdicts" => merge_verdicts_text,
            "tokens" => merge_tokens_text,
            "treehashes" => merge_tree_hashes_text,
            "changelog" => merge_changelog_text,
            "backlog" => merge_backlog_text,
            _ => return Err(format!("'{kind}'")),
        };
        let merged = match f(&texts[0], &texts[1], &texts[2]) {
            Ok(m) => m,
            // Comment (decision): the entry-wise merge knows only bullets under headings; a file that also holds paragraphs is still an ordinary text, so git's own line merge decides instead of a conflict being reported where the two sides never met
            Err(why) if matches!(kind.as_str(), "changelog" | "backlog") && !texts.iter().any(|t| t.lines().any(|l| l.starts_with("<<<<<<< "))) => {
                return merge_as_plain_text(&args[1], ours_p, &args[3]).map_err(|e| format!("{why}; as plain text: {e}"));
            }
            Err(why) => return Err(why),
        };
        std::fs::write(ours_p, merged).map_err(|e| py_oserror(&e, ours_p))
    };
    match run() {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("llm_harness merge driver: {e}");
            1
        }
    }
}

pub const MERGE_DRIVERS: &[(&str, &str)] = &[("llm-harness-notes", "notes"), ("llm-harness-verdicts", "verdicts"), ("llm-harness-tokens", "tokens"), ("llm-harness-treehashes", "treehashes"), ("llm-harness-changelog", "changelog"), ("llm-harness-backlog", "backlog")];

/// True when .gitattributes names the harness's merge drivers.
pub fn has_merge_rules() -> bool {
    read_text(".gitattributes").map(|t| t.contains("llm-harness-notes")).unwrap_or(false)
}

/// Register the merge driver command in this repository's own git config (and keep it pointing at this harness).
pub fn ensure_merge_drivers() {
    if g(&MODE) != "git" {
        return;
    }
    let Ok(attrs) = read_text(".gitattributes") else { return };
    // Comment (workaround): Python registered "<python>" "<harness.py>" --merge-memory; the Rust harness is its own executable, so the driver names it alone
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_else(|_| SELF_PATH.replace('\\', "/"));
    // Comment (decision): one --get-regexp read gives every driver's current value, where one --get per driver started a git process each on every script (slow on Windows); the writes below stay per driver
    let mut have: Vec<(String, String)> = vec![];
    for ln in run_git(&["config", "--local", "--get-regexp", r"^merge\..*\.driver$"]).1.lines() {
        let (k, v) = ln.split_once(' ').unwrap_or((ln, ""));
        have.push((k.to_string(), v.trim().to_string()));
    }
    let get = |k: &str| have.iter().find(|(x, _)| x == k).map(|x| x.1.clone());
    for (name, kind) in MERGE_DRIVERS {
        if !attrs.contains(name) {
            continue;
        }
        let want = format!("\"{exe}\" --merge-memory {kind} %O %A %B");
        let cur = get(&format!("merge.{}.driver", name.to_lowercase())).or_else(|| get(&format!("merge.{name}.driver"))).unwrap_or_default();
        if cur != want {
            run_git(&["config", "--local", &format!("merge.{name}.driver"), &want]);
            run_git(&["config", "--local", &format!("merge.{name}.name"), &format!("llm_harness {kind} merge")]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges() {
        let (n, next) = parse_notes_text("<!-- llm_harness_notes_next_id: 4 -->\n- [N001] a\n- [N002] [pin: x, y] b\n").unwrap();
        assert_eq!(next, 4);
        assert_eq!(n[1], json!({"id": "N002", "text": "b", "for": ["x", "y"], "own": false}));
        assert!(parse_notes_text("<<<<<<< HEAD\n").is_err());
        let base = r#"{"verdicts": {"a": {"v": 1, "time": 1}, "gone": {"v": 1}}}"#;
        let ours = r#"{"verdicts": {"a": {"v": 2, "time": 5}, "gone": {"v": 1}}}"#;
        let theirs = r#"{"verdicts": {"a": {"v": 3, "time": 9}, "new": {"v": 1}}}"#;
        let m: Value = serde_json::from_str(&merge_verdicts_text(base, ours, theirs).unwrap()).unwrap();
        assert_eq!(m["verdicts"], json!({"a": {"v": 3, "time": 9}, "new": {"v": 1}}));
        assert!(merge_verdicts_text("", "[]", "").is_err());
        let th: Value = serde_json::from_str(&merge_tree_hashes_text("", r#"{"nodes": {"x": {"time": 2}, "y": {"time": 1}}}"#, r#"{"nodes": {"x": {"time": 1}, "y": {"time": 3}, "z": {}}}"#).unwrap()).unwrap();
        assert_eq!(th, json!({"nodes": {"x": {"time": 2}, "y": {"time": 3}, "z": {}}}));
        let cl_b = "# Changelog\n\n## Unreleased\n\n- fix(a): old\n\n## 1.0\n\n- init\n";
        let cl_o = "# Changelog\n\n## Unreleased\n\n- feat(o): ours\n\n- fix(a): old\n\n## 1.0\n\n- init\n";
        let cl_t = "# Changelog\n\n## Unreleased\n\n- fix(t): theirs\n\n- fix(a): old\n\n## 1.0\n\n- init\n";
        let cl_m = merge_changelog_text(cl_b, cl_o, cl_t).unwrap();
        assert_eq!(cl_m, "# Changelog\n\n## Unreleased\n\n- feat(o): ours\n\n- fix(t): theirs\n\n- fix(a): old\n\n## 1.0\n\n- init\n");
        assert!(merge_changelog_text(cl_b, &cl_o.replace("## 1.0", "## 1.1"), &cl_t.replace("## 1.0", "## 1.2")).is_err());
        assert!(merge_changelog_text(cl_b, "<<<<<<< HEAD\n## Unreleased\n", cl_t).is_err());
        let bl_b = "# Backlog\n\nIntro line.\n\n## Unverified\n\n- shared\n\n## Gaps\n\n- g1\n\n## Old\n\n- gone\n";
        let bl_o = "# Backlog\n\nIntro line.\n\n## Unverified\n\n- ours\n- shared\n\n## Gaps\n\n- g1\n\n## Old\n\n- gone\n";
        let bl_t = "# Backlog\n\nIntro line.\n\n## Unverified\n\n- theirs\n- shared\n\n## Gaps\n\n- g1\n\n## Ideas\n\n- i1\n";
        let bl_m = merge_backlog_text(bl_b, bl_o, bl_t).unwrap();
        assert!(bl_m.contains("- ours\n- theirs\n- shared"), "got: {bl_m}");
        assert!(bl_m.contains("## Ideas\n\n- i1"), "got: {bl_m}");
        assert!(bl_m.contains("## Gaps\n\n- g1"), "got: {bl_m}");
        assert!(!bl_m.contains("## Old"), "unchanged section deleted by theirs must be dropped: {bl_m}");
        assert!(merge_backlog_text(bl_b, &bl_o.replace("Intro line.", "Intro A."), &bl_t.replace("Intro line.", "Intro B.")).is_err());
        assert!(merge_backlog_text(bl_b, "## Unverified\n- a\n## Unverified\n- b\n", bl_t).is_err());
        assert!(merge_backlog_text(bl_b, "<<<<<<< HEAD\n## Unverified\n", bl_t).is_err());
        // Verify merge_memory_cli handles changelog and backlog end-to-end on temp files.
        let tmp = std::env::temp_dir().join(format!("lh-merge-cli-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        crate::storage::make_dirs(&tmp).unwrap();
        let (fb, fo, ft) = (tmp.join("b.txt"), tmp.join("o.txt"), tmp.join("t.txt"));
        std::fs::write(&fb, cl_b).unwrap();
        std::fs::write(&fo, cl_o).unwrap();
        std::fs::write(&ft, cl_t).unwrap();
        assert_eq!(merge_memory_cli(&["changelog".into(), fb.display().to_string(), fo.display().to_string(), ft.display().to_string()]), 0);
        assert_eq!(std::fs::read_to_string(&fo).unwrap(), cl_m);
        std::fs::write(&fb, bl_b).unwrap();
        std::fs::write(&fo, bl_o).unwrap();
        std::fs::write(&ft, bl_t).unwrap();
        assert_eq!(merge_memory_cli(&["backlog".into(), fb.display().to_string(), fo.display().to_string(), ft.display().to_string()]), 0);
        let bl_cli = std::fs::read_to_string(&fo).unwrap();
        assert!(bl_cli.contains("- ours\n- theirs\n- shared") && bl_cli.contains("## Ideas\n\n- i1") && !bl_cli.contains("## Old"), "got: {bl_cli}");
        // A backlog with paragraphs merges by lines: changes in different places never clash, a real clash is marked
        let text = |a: &str, b: &str| format!("# Backlog\n\n## Old\n\nWas queued with a worker.\n\n{a}\n\n## New\n\nA paragraph.\n\n{b}\n");
        let mut merge = |o: String, t: String| {
            std::fs::write(&fb, text("- one", "- two")).unwrap();
            std::fs::write(&fo, o).unwrap();
            std::fs::write(&ft, t).unwrap();
            let code = merge_memory_cli(&["backlog".into(), fb.display().to_string(), fo.display().to_string(), ft.display().to_string()]);
            (code, std::fs::read_to_string(&fo).unwrap())
        };
        assert_eq!(merge(text("- one", "- ours\n- two"), text("- theirs\n- one", "- two")), (0, text("- theirs\n- one", "- ours\n- two")));
        let (code, marked) = merge(text("- ours", "- two"), text("- theirs", "- two"));
        assert!(code == 1 && marked.contains("<<<<<<< ours") && marked.contains("- theirs"), "{code}: {marked}");
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(MERGE_DRIVERS.iter().any(|(n, k)| *n == "llm-harness-changelog" && *k == "changelog"));
        assert!(MERGE_DRIVERS.iter().any(|(n, k)| *n == "llm-harness-backlog" && *k == "backlog"));
        // Verify payload parsing and ordering metadata for Slice 2a/2b git directives.
        let pp = crate::engine::r1::payload::parse_payload("@FILE /a.rs\n@HUNK TOP | x\n=== OLD ===\na\n=== NEW ===\nb\n=== END ===\n@RUN echo ok\n@GIT_COMMIT feat(a): b\n/a.rs\n@END_GIT_COMMIT\n@GIT_MERGE other\n@GIT_COMPARE origin/main HEAD\n@GIT_CONFLICTS\n");
        let gits = pp.get("git").and_then(Value::as_array).unwrap();
        assert_eq!(gits.len(), 2);
        assert_eq!(gits[0]["kind"], json!("commit"));
        assert_eq!(gits[0]["after_run"], json!(true));
        assert_eq!(gits[1]["kind"], json!("merge"));
        assert_eq!(gits[1]["after_commit"], json!(true));
        assert_eq!(gits[1]["after_edit"], json!(true));
        assert_eq!(gits[1]["after_run"], json!(true));
        assert_eq!(pp.get("git_compare"), Some(&json!(["origin/main HEAD"])));
        assert_eq!(pp.get("git_conflicts"), Some(&json!(true)));
        assert_eq!(merge_memory_cli(&["notes".to_string()]), 1);
    }
}
