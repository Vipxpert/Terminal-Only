// /llm_harness/rust/crates/harness-core/src/engine/r4/notes.rs
//! harness.py L22272-22385: note lines, who a note is for, and a note as a layered rule (N021).

use super::layered::{layer_signal_known, layer_step, py_str};
use super::rule_ops::{layer_pos_for, layer_positions, layer_signal_reason, _LAYER_MOVED};
use super::stubs::{home_dir, load_workspace_notes, sessions_path, CURRENT_SESSION};
use crate::engine::common::fnmatchcase;
use crate::engine::r1::pyos::os_path_join;
use crate::engine::r1::{load_json, truthy};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::sync::LazyLock;

// Comment (workaround): Python's re.match '$' also matches before a final newline, so the patterns end in \n?$
pub static NOTE_HEADER_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^<!-- llm_harness_notes_next_id: (\d+) -->\n?$").unwrap());
pub static NOTE_ENTRY_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^- \[([NG]\d+)\] (.+)\n?$").unwrap());

/// 'pin <session>, <pattern> | <text>' -> ([sessions or patterns], text, False); 'own | <text>' -> (None, text, True), the running chat's own to-do, pinned to it when the note is written; plain text -> (None, text, False), a note for every chat.
pub fn note_audience(arg: &str) -> (Option<Vec<String>>, String, bool) {
    let a = arg.trim();
    if let Some(c) = Regex::new(r"(?i)^own\s*\|\s*(.+)$").unwrap().captures(a) {
        return (None, c[1].trim().to_string(), true);
    }
    let Some(m) = Regex::new(r"(?i)^(?:pin|for)\s+([^|]+)\|\s*(.+)$").unwrap().captures(a) else {
        return (None, a.to_string(), false);
    };
    (Some(m[1].split(',').map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect()), m[2].trim().to_string(), false)
}

pub const NOTE_MORE: &str = "you need the rest of this note";
pub const NOTE_DONE: &str = "the rest of this note is no longer needed";

/// A note as a layered rule, the one mechanism rules, cases and knowledge use (N021): a note with ' || ' is two layers, its brief (the part before), whose word exit a chat reports with @RULE_GO note/<id> 1 to open the whole note, and the whole note, whose exit folds it back; a note without ' || ' is one layer with no exit.
pub fn note_rule(note: &Value) -> Value {
    let mut text = py_str(&note["text"]);
    let (mut sigs, mut unknown): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    // Comment (decision): the owner wanted notes to carry conditions the harness decides, as rules do (2026-12-12): '(when: <signal>, tag:<tag>) <text>' puts an empty waiting layer first, which a signal exit opens while one holds, and the whole rule goes back to it once none does; the AI never judges the condition
    if let Some(m) = Regex::new(r"(?s)^\(when:\s*([^)]*)\)\s*(.*)$").unwrap().captures(&text.clone()) {
        let named: Vec<String> = m[1].split(',').map(str::trim).filter(|w| !w.is_empty()).map(String::from).collect();
        for w in named {
            if layer_signal_known(&json!(w)) { sigs.push(w) } else { unknown.push(w) }
        }
        text = m[2].trim().to_string();
    }
    let layers = match text.split_once(" || ") {
        None => vec![json!({"id": "full", "text": text})],
        Some((head, rest)) => vec![
            json!({"id": "brief", "text": head.trim(), "exits": [{"when": {"words": NOTE_MORE}, "go": "full"}]}),
            json!({"id": "full", "text": format!("{} {}", head.trim(), rest.trim()), "exits": [{"when": {"words": NOTE_DONE}, "go": "brief"}]}),
        ],
    };
    let mut r = json!({"id": note["id"], "kind": "note", "layers": layers, "signals": sigs, "unknown": unknown});
    if !sigs.is_empty() {
        let mut l = vec![json!({"id": "waiting", "text": "", "exits": [{"when": {"any": sigs}, "go": "next"}]})];
        l.extend(layers);
        r["layers"] = json!(l);
        r["exits"] = json!([{"when": {"none": sigs}, "go": "first"}]);
    }
    r
}

/// A note's footer text from where this session left its layered rule, stepped on the signals of its condition: the brief with how to open the rest, or the whole note, once opened, with how to fold it back; a note without ' || ' prints in full. -> (text, or None while its condition does not hold; why its condition has just come to hold, or '').
pub fn note_view(note: &Value) -> (Option<String>, String) {
    // Comment (decision): the owner wanted notes and brief notes on the layered rules (2026-12-12): an opened note stays open, reprinted with the rules after a compaction, until the chat reports that it is no longer needed, as a rule's layer does
    let r = note_rule(note);
    let key = format!("note/{}", py_str(&note["id"]));
    let layer = |id: &str| r["layers"].as_array().unwrap().iter().rev().find(|l| l["id"] == json!(id)).cloned();
    let stored = layer_positions(None).get(&key).cloned();
    let mut pos = layer_pos_for(&r, stored.as_ref());
    let mut why = String::new();
    let sigs: Vec<String> = r["signals"].as_array().unwrap().iter().map(py_str).collect();
    if !sigs.is_empty() {
        let now: Vec<String> = sigs.iter().filter(|s| !layer_signal_reason(s).is_empty()).cloned().collect();
        let new = if _LAYER_MOVED.lock().unwrap().contains(&key) {
            let mut n = pos.clone();
            n["sig"] = Value::Object(sigs.iter().map(|s| (s.clone(), json!(now.contains(s)))).collect());
            n
        } else {
            let (n, fired) = layer_step(&r, Some(&pos), &now, None);
            if fired.map_or(false, |f| f["when"].get("any").is_some()) {
                why = now.iter().map(|s| layer_signal_reason(s)).collect::<Vec<_>>().join("; ");
            }
            n
        };
        if Some(&new) != stored.as_ref() {
            let mut up = Map::new();
            up.insert(key.clone(), new.clone());
            layer_positions(Some(&up));
        }
        pos = new;
    }
    if pos.get("at") == Some(&json!("waiting")) || pos.get("off").map_or(false, truthy) {
        return (None, String::new());
    }
    let unk: Vec<String> = r["unknown"].as_array().unwrap().iter().map(py_str).collect();
    let odd = if unk.is_empty() { String::new() } else { format!(" [condition {} is no signal the harness knows, so it is left out; @RULES lists the signals]", unk.join(", ")) };
    let full = py_str(&layer("full").unwrap()["text"]);
    let Some(brief) = layer("brief") else { return (Some(full + &odd), why) };
    if pos.get("at") == Some(&json!("full")) {
        return (Some(format!("{} (opened; once it is no longer needed: @RULE_GO {} 1 | <why>){}", full, key, odd)), why);
    }
    (Some(format!("{} (more: @RULE_GO {} 1 | <why>, or @NOTE_LIST {}){}", py_str(&brief["text"]), key, py_str(&note["id"]), odd)), why)
}

/// The note a @RULE_GO names (note/<id> or the bare id, lower case) as a layered rule, when this session is shown that note; None otherwise.
pub fn note_rule_find(want: &str) -> Option<Value> {
    let nid = want.strip_prefix("note/").unwrap_or(want);
    if !Regex::new(r"^[ng]\d+$").unwrap().is_match(nid) {
        return None;
    }
    let me = CURRENT_SESSION.lock().unwrap().clone();
    let mut notes: Vec<Value> = load_workspace_notes(None).ok()?.0.into_iter().filter(|n| note_for(n, me.as_deref())).collect();
    notes.extend(load_workspace_notes(Some(&machine_notes_path())).ok()?.0.into_iter().filter(|n| machine_note_for(n, me.as_deref())));
    notes.iter().find(|n| py_str(&n["id"]).to_lowercase() == nid).map(note_rule)
}

/// The tag written before a note's text: [own: <session>] for a chat's own to-do, [pin: <names>] for a note pinned to chats, nothing for a note for every chat.
pub fn note_mark(note: &Value) -> String {
    if !note.get("for").map_or(false, truthy) {
        return String::new();
    }
    let who: Vec<String> = note["for"].as_array().cloned().unwrap_or_default().iter().map(py_str).collect();
    format!("[{}: {}] ", if note.get("own").map_or(false, truthy) { "own" } else { "pin" }, who.join(", "))
}

/// True when a note is for every chat, or names this chat (patterns like migration-* allowed).
pub fn note_for(note: &Value, session: Option<&str>) -> bool {
    let who = note.get("for").filter(|w| truthy(w));
    let Some(who) = who else { return true };
    let s = session.unwrap_or("");
    !s.is_empty() && who.as_array().cloned().unwrap_or_default().iter().any(|w| fnmatchcase(&s.to_lowercase(), &py_str(w).to_lowercase()))
}

/// The per-user file of machine notes (G### ids), shown to chats in every project on this machine.
pub fn machine_notes_path() -> String {
    // Comment (constraint): never named notes.md: a project opened at the home folder keeps its own notes at ~/.llm_harness/notes.md, the same folder
    os_path_join(&[&home_dir(), "machine_notes.md"])
}

fn py_float(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) => s.trim().parse().unwrap_or_else(|_| panic!("ValueError: could not convert string to float: '{}'", s)),
        Value::Bool(b) => *b as i64 as f64,
        _ => panic!("TypeError: float() argument must be a string or a real number"),
    }
}

/// A machine note reaches every chat with a session in any project ('*'), or only the chats that existed when it was pinned ('since <time>').
pub fn machine_note_for(note: &Value, session: Option<&str>) -> bool {
    let Some(s) = session.filter(|s| !s.is_empty()) else { return false };
    let who: Vec<String> = note.get("for").filter(|w| truthy(w)).and_then(Value::as_array).map_or(vec!["*".to_string()], |a| a.iter().map(py_str).collect());
    if who == ["*"] {
        return true;
    }
    let Some(m) = Regex::new(r"^since ([\d.]+)\n?$").unwrap().captures(&who[0]).map(|c| c[1].to_string()) else { return false };
    let reg = load_json(&sessions_path(), json!({}));
    let Some(rec) = reg.get(s).filter(|r| truthy(r)) else { return false };
    // Comment (decision): a record without a creation time predates the stamp, so it counts as a chat that already existed
    py_float(rec.get("created").unwrap_or(&json!(0))) < py_float(&json!(m))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn note_parts_match_python() {
        let args = json!(["own | fix the tree ", "pin a, mig-* | do x", "For  b|y", "plain || more", "pin | z", "OWN|  q\nr"]);
        let notes = json!([{"id": "N1", "text": "short || the rest"}, {"id": "N2", "text": "one layer"}, {"id": "N3", "text": "(when: failed, dirty) brief part || full part"}, {"id": "N4", "text": "(when: ) x", "for": ["mig-*"], "own": true}, {"id": "G1", "text": "m", "for": ["*"]}, {"id": "G2", "text": "m", "for": ["since 12.5"]}]);
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let py = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\na = json.loads({:?}); ns = json.loads({:?})\nprint(json.dumps([[list(h.note_audience(x)) for x in a], [h.note_rule(n) for n in ns], [h.note_mark(n) for n in ns], [[h.note_for(n, s) for s in (None, 'Mig-1', 'other')] for n in ns], [h.machine_note_for(n, None) for n in ns], [h.machine_note_for(n, 's') for n in ns[4:5]], bool(h.NOTE_HEADER_RE.match('<!-- llm_harness_notes_next_id: 12 -->\\n')), h.NOTE_ENTRY_RE.match('- [N12] text here\\n').groups()]))", root, args.to_string(), notes.to_string());
        let Ok(out) = Command::new("python3").arg("-c").arg(&py).output() else { return };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let ns = notes.as_array().unwrap();
        assert_eq!(json!(args.as_array().unwrap().iter().map(|a| json!(note_audience(a.as_str().unwrap()))).collect::<Vec<_>>()), want[0], "note_audience");
        assert_eq!(json!(ns.iter().map(note_rule).collect::<Vec<_>>()), want[1], "note_rule");
        assert_eq!(json!(ns.iter().map(note_mark).collect::<Vec<_>>()), want[2], "note_mark");
        assert_eq!(json!(ns.iter().map(|n| [None, Some("Mig-1"), Some("other")].iter().map(|s| note_for(n, *s)).collect::<Vec<_>>()).collect::<Vec<_>>()), want[3], "note_for");
        assert_eq!(json!(ns.iter().map(|n| machine_note_for(n, None)).collect::<Vec<_>>()), want[4]);
        assert_eq!(json!([machine_note_for(&ns[4], Some("s"))]), want[5]);
        assert_eq!(json!(NOTE_HEADER_RE.is_match("<!-- llm_harness_notes_next_id: 12 -->\n")), want[6]);
        let c = NOTE_ENTRY_RE.captures("- [N12] text here\n").unwrap();
        assert_eq!(json!([&c[1], &c[2]]), want[7]);
    }
}
