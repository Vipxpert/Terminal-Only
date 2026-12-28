// /llm_harness/rust/crates/harness-core/src/engine/r3/passreads.rs
//! @PREFETCH to a running session: read-only lines that travel with a message and run once, in the receiver's script that acknowledges or answers it.

use super::agentrun::host_session_id;
use super::messages::sibling_checkouts;
use super::msgsend::send_messages;
use super::peers::{_norm_ws, peer_bus_lock};
use super::prefetch::{join_reads, read_only};
use super::stubs::*;
use super::trustbits::agent_mode;
use super::*;
use crate::engine::common::*;
use crate::engine::r1::payload::parse_payload;
use crate::engine::r1::refs::shown_since;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{LazyLock, Mutex};

/// What passed reads may print in one run; the rest waits for @MORE.
const PASS_BUDGET: usize = 10_000;

struct Pass {
    to: String,
    why: String,
    lines: Vec<String>,
}

struct Taken {
    id: String,
    from: String,
    why: String,
    lines: Vec<String>,
}

static PASSING: Mutex<Vec<Pass>> = Mutex::new(Vec::new());
static TAKEN: Mutex<Vec<Taken>> = Mutex::new(Vec::new());
/// Set while a passed read runs: what this chat read before this time is gone from its context.
static SINCE: Mutex<Option<f64>> = Mutex::new(None);
static HAD: Mutex<Option<String>> = Mutex::new(None);

fn here() -> String {
    std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

fn store(path: &str) -> Value {
    let d = load_json(Path::new(path), json!({"seq": 0, "msgs": []}));
    if d.is_object() { d } else { json!({"seq": 0, "msgs": []}) }
}

/// Keep a block for a session this script does not set up, until its messages are sent.
pub fn hold(blocks: Vec<(String, String, Vec<String>)>) {
    *PASSING.lock().unwrap() = blocks.into_iter().map(|(to, why, lines)| Pass { to, why, lines }).collect();
}

/// The message from me to `to` that this script sent, or one that carries exactly this text.
fn carrier(me: &str, to: &str, sid: &str, text: &str) -> Option<String> {
    let mine = |m: &Value, key: String| (!sid.is_empty() && vtext(vget(m, "key")).starts_with(&key)) || (!text.is_empty() && vget(m, "text") == text);
    let local = store(&messages_path());
    let found = vget(&local, "msgs").as_array().into_iter().flatten().rev().find(|m| vget(m, "from") == me && has(vget(m, "receipts"), to) && mine(m, format!("{sid}|{me}|"))).map(|m| vtext(&m["id"]));
    if found.is_some() {
        return found;
    }
    let ws = _norm_ws(&here());
    let bus = store(&peer_messages_path());
    let found = vget(&bus, "msgs").as_array().into_iter().flatten().rev().find(|m| vget(m, "from_session") == me && _norm_ws(&vtext(vget(m, "from_ws"))) == ws && vtext(vget(m, "to_session")).eq_ignore_ascii_case(to) && mine(m, format!("{sid}|{ws}|{me}|"))).map(|m| vtext(&m["id"]));
    found
}

/// Put the reads for `to` on message `id`. -> whether they are new there.
fn attach(id: &str, to: &str, lines: &[String]) -> Result<bool, String> {
    let bus = id.starts_with("PM-");
    let _lock = if bus { peer_bus_lock()? } else { state_lock("pass_reads")? };
    let path = if bus { peer_messages_path() } else { messages_path() };
    let mut st = store(&path);
    let Some(m) = st["msgs"].as_array_mut().and_then(|a| a.iter_mut().find(|m| m["id"] == id)) else { return Ok(false) };
    let mut all = strs(vget(vget(m, "reads"), to));
    let before = all.len();
    for l in lines {
        if !all.contains(l) {
            all.push(l.clone());
        }
    }
    if all.len() == before {
        return Ok(false);
    }
    if !m["reads"].is_object() {
        m["reads"] = json!({});
    }
    m["reads"][to] = json!(all);
    let _ = save_json(Path::new(&path), &st);
    Ok(true)
}

/// Reads go along when a waiting message moves to another folder's mailbox.
pub fn carry(m: &Value, me: &str, to_id: &str) {
    let lines = strs(vget(vget(m, "reads"), me));
    if !lines.is_empty() {
        let _ = attach(to_id, me, &lines);
    }
}

/// After the script's messages: attach each held block to the message it sent to that session, or send one that only carries the reads.
pub fn pass(p: &Value) -> Result<(), String> {
    let waiting = std::mem::take(&mut *PASSING.lock().unwrap());
    let me = vtext(vget(p, "session"));
    let sid = if truthy(vget(p, "id")) { vtext(&p["id"]) } else { String::new() };
    for w in waiting {
        if me.is_empty() || w.lines.is_empty() {
            println!("  [PREFETCH IGNORED] {}: {}", w.to, if me.is_empty() { "@PREFETCH needs an @SESSION line" } else { "the block holds no read" });
            continue;
        }
        let mut at = carrier(&me, &w.to, &sid, "");
        if at.is_none() {
            let task = vget(p, "msgs").as_array().into_iter().flatten().filter(|m| m[0] == "delegate").filter_map(|m| m[1].as_str()).map(|a| a.splitn(3, '|').map(str::trim).collect::<Vec<_>>()).find(|a| a.len() == 3 && a[0] == w.to).map(|a| a[2].to_string());
            let why = if !w.why.is_empty() { w.why.clone() } else { task.map(|t| format!("for the files I handed you: {t}")).unwrap_or_else(|| "what this chat already knows you need next".into()) };
            let text = format!("reads for you, {why} ({})", cprefix(&w.lines.join("; ").replace('|', "/"), 300));
            // Comment (constraint): sent as the non-blocking check-in every chat may send, so passing reads never opens a way around the auto-shell limits on messages
            let mut q = json!({"session": me, "id": sid, "msgs": [["message", format!("{} | {text} | wait none", w.to)]], "swarm_messages_only": agent_mode()});
            send_messages(&mut q)?;
            at = carrier(&me, &w.to, &sid, &text);
        }
        match at {
            None => println!("  [PREFETCH IGNORED] {}: no message could carry its reads (name a running session, or one this script splits off or unclaims)", w.to),
            Some(id) if attach(&id, &w.to, &w.lines)? => println!("  [PREFETCH] {}: {} read(s) go with [{id}] and run once, in its script that acknowledges or answers that message; no claim moves with them", w.to, w.lines.len()),
            Some(id) => println!("  [PREFETCH] {}: [{id}] already carries these reads", w.to),
        }
    }
    Ok(())
}

/// The end of a message's line in the receiver's footer, or ''.
pub fn note(m: &Value, me: &str) -> String {
    let n = strs(vget(vget(m, "reads"), me)).len();
    let done = strs(vget(m, "reads_run")).iter().any(|x| x == me);
    if n == 0 || done { String::new() } else { format!(" [{n} read(s) come with it and run in your script that sends '@MSG_ACK {id}' or 're {id}': do it when you turn to this, not in the middle of a step]", id = vtext(&m["id"])) }
}

/// Take the reads of every message this script acknowledges or answers; they run after its own reads.
pub fn take(p: &mut Value) -> Result<(), String> {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^[^|]*\|\s*re\s+(P?M-\d+)\b").unwrap());
    let me = vtext(vget(p, "session"));
    if me.is_empty() {
        return Ok(());
    }
    if truthy(vget(p, "l1_refresh")) {
        let _lock = state_lock("compacted_at")?;
        let mut reg = load_json(Path::new(&sessions_path()), json!({}));
        if reg.get(&me).is_some_and(|r| r.is_object()) {
            reg[&me]["compacted_at"] = json!(now());
            // Comment (order): the host's hook already noted when the compaction was; the refresh the chat sends for it comes some runs later, and what those runs gave the chat is still in its context (r3/ctxview.rs)
            if !truthy(&vpop(&mut reg[&me], "compacted_by_hook")) {
                reg[&me]["context_from"] = json!(now());
            }
            let _ = save_json(Path::new(&sessions_path()), &reg);
        }
    }
    let mut ids: Vec<String> = vec![];
    for a in strs(vget(p, "msg_acks")) {
        let parts: Vec<&str> = a.split('|').map(str::trim).collect();
        if !parts.get(1).is_some_and(|s| s.to_lowercase().starts_with("reject")) {
            ids.push(parts[0].to_uppercase());
        }
    }
    for m in vget(p, "msgs").as_array().into_iter().flatten().filter(|m| m[0] == "message") {
        if let Some(c) = m[1].as_str().and_then(|a| RE.captures(a)) {
            ids.push(c[1].to_uppercase());
        }
    }
    let mut got: Vec<Taken> = vec![];
    for bus in [false, true] {
        if !ids.iter().any(|i| i.starts_with("PM-") == bus) {
            continue;
        }
        let _lock = if bus { peer_bus_lock()? } else { state_lock("take_reads")? };
        let path = if bus { peer_messages_path() } else { messages_path() };
        let mut st = store(&path);
        let (ws, before) = (_norm_ws(&here()), got.len());
        for m in st["msgs"].as_array_mut().into_iter().flatten() {
            let mine = !bus || _norm_ws(&vtext(vget(m, "to_ws"))) == ws;
            let lines = strs(vget(vget(m, "reads"), &me));
            let mut ran = strs(vget(m, "reads_run"));
            if !mine || lines.is_empty() || ran.contains(&me) || !ids.contains(&vtext(vget(m, "id")).to_uppercase()) {
                continue;
            }
            ran.push(me.clone());
            m["reads_run"] = json!(ran);
            // Comment (constraint): the mailbox is a file other chats can write, so the lines are checked again before they run
            got.push(Taken { id: vtext(&m["id"]), from: vtext(vget(m, if bus { "from_session" } else { "from" })), why: vtext(vget(m, "text")), lines: read_only(lines.iter().map(String::as_str)) });
        }
        if got.len() > before {
            let _ = save_json(Path::new(&path), &st);
        }
    }
    for t in &mut got {
        // Comment (decision): git status and @KB have their own places in a run and nothing to compare with a claim or an earlier read, so they join the script as its own lines
        let (own, files): (Vec<String>, Vec<String>) = t.lines.drain(..).partition(|l| l == "@GIT_STATUS" || l.starts_with("@KB "));
        join_reads(&own, p);
        t.lines = files;
    }
    TAKEN.lock().unwrap().extend(got);
    Ok(())
}

/// Called by @PROBE before it prints lines a..b: during a passed read, true when this chat still has them unchanged.
pub fn had(rel: &str, lines: &[String], a: usize, b: usize) -> bool {
    let Some(since) = *SINCE.lock().unwrap() else { return false };
    let Some(at) = shown_since(rel, lines, a, b, since) else { return false };
    *HAD.lock().unwrap() = Some(format!("/{rel} lines {}-{}, read {}m ago and unchanged", a + 1, b.min(lines.len()), ((now() - at) / 60.0).floor() as i64));
    true
}

/// The file one read is about, or None for a search over many.
fn read_path(line: &str) -> Option<String> {
    let rest = line.strip_prefix("@PROBE ").map(|r| r.split('|').next().unwrap_or("")).or_else(|| line.strip_prefix("@GREP ").and_then(|r| r.rsplit_once("| in ")).map(|(_, f)| f))?;
    let rel = rest.trim().replace('\\', "/").trim_start_matches('/').to_string();
    if rel.is_empty() || rel.contains(['*', '?', ',', ':']) { None } else { Some(rel) }
}

struct Checkout {
    folder: String,
    reg: Value,
}

fn git(folder: &str, a: &[&str]) -> String {
    let mut c = std::process::Command::new("git");
    c.args(["-C", folder]).args(a).stdin(std::process::Stdio::null());
    run_timeout(&mut c, 30.0).filter(|(st, _)| st.success()).map(|(_, o)| String::from_utf8_lossy(&o).trim().to_string()).unwrap_or_default()
}

/// Who holds the file, on which branch, and whether their copy has changes this folder lacks; '' when nobody else does.
fn holder_note(rel: &str, me: &str, all: &[Checkout]) -> String {
    let covers = |r: &Value| strs(vget(vget(r, "scope"), "paths")).iter().any(|i| scope_path_covers(rel, i));
    let mut names: Vec<&String> = all.iter().filter_map(|c| c.reg.as_object()).flatten().filter(|(n, r)| n.as_str() != me && covers(r)).map(|(n, _)| n).collect();
    names.sort();
    names.dedup();
    let mut out = String::new();
    for n in names {
        // Comment (decision): a worker's files are on record in its leader's folder while it works in its own, so the holder's copy is in the folder where it last ran
        let Some((i, c)) = all.iter().enumerate().filter(|(_, c)| has(&c.reg, n)).max_by(|a, b| py_float(vget(&a.1.reg[n.as_str()], "last_active")).total_cmp(&py_float(vget(&b.1.reg[n.as_str()], "last_active")))) else { continue };
        let branch = if g(&MODE) == "git" { git(&c.folder, &["rev-parse", "--abbrev-ref", "HEAD"]) } else { String::new() };
        let on = if branch.is_empty() { String::new() } else { format!(" on branch {branch}") };
        if i == 0 {
            out += &format!("  [HELD] /{rel}: session {n} holds it in this folder{on}, so this is its current copy; reading it claims nothing\n");
            continue;
        }
        let dirty = !git(&c.folder, &["status", "--porcelain", "--", rel]).is_empty();
        let head = git(&c.folder, &["rev-parse", "HEAD"]);
        let ahead = if head.is_empty() { 0 } else { git(&all[0].folder, &["rev-list", "--count", &format!("HEAD..{head}"), "--", rel]).parse::<i64>().unwrap_or(0) };
        let mut lacks: Vec<String> = vec![];
        if dirty {
            lacks.push("uncommitted changes".into());
        }
        if ahead > 0 {
            lacks.push(format!("{ahead} unmerged commit(s)"));
        }
        out += &if lacks.is_empty() {
            format!("  [HELD] /{rel}: session {n} holds it{on} in {}, with no change this folder lacks\n", c.folder)
        } else {
            format!("  [HELD, OLDER COPY] /{rel}: session {n} holds it{on} in {}, with {} this folder does not have: what follows is this folder's own, older copy\n", c.folder, lacks.join(" and "))
        };
    }
    out
}

fn run_one(line: &str) {
    use crate::engine::r1::{readonly::{run_list, run_xref}, probe::run_probe, search::{run_find, run_grep}};
    use crate::engine::r4b::attached::attached_read;
    let runs: [(&str, &dyn Fn(&str)); 6] = [("list_dir", &|a| run_list(a, false)), ("list_rec", &|a| run_list(a, true)), ("finds", &|a| run_find(a)), ("greps", &|a| run_grep(a)), ("xrefs", &|a| run_xref(a)), ("probes", &|a| run_probe(a))];
    let p = parse_payload(&format!("@SCRIPT [P: passed]\n{line}\n"));
    for (key, f) in runs {
        for arg in p.get(key).map(strs).unwrap_or_default() {
            attached_read(f, &arg);
        }
    }
}

/// Run the reads this script took up, after its own.
pub fn run_taken(can_read: bool) {
    let taken = std::mem::take(&mut *TAKEN.lock().unwrap());
    let me = CURRENT_SESSION.lock().unwrap().clone().unwrap_or_default();
    if taken.iter().all(|t| t.lines.is_empty()) {
        return;
    }
    let reg = load_json(Path::new(&sessions_path()), json!({}));
    let rec = vget(&reg, &me).clone();
    let since = py_float(vget(&rec, "compacted_at")).max(py_float(vget(&rec, "claimed_at")));
    let mut all = vec![Checkout { folder: here(), reg }];
    all.extend(sibling_checkouts().into_iter().map(|(folder, state)| Checkout { folder, reg: load_json(Path::new(&join(&[&state, "sessions.json"])), json!({})) }));
    let mut text = String::new();
    for t in taken.iter().filter(|t| !t.lines.is_empty()) {
        text += &format!("\n=== PASSED READS: {} chosen by session {} with [{}]: {} ===\n", t.lines.len(), t.from, t.id, cprefix(&t.why, 300));
        if !can_read {
            text += "  [REFUSED] a pure leader cannot read project files, so these did not run\n";
            continue;
        }
        for line in &t.lines {
            *SINCE.lock().unwrap() = Some(since);
            push_capture();
            run_one(line);
            let out = pop_capture();
            *SINCE.lock().unwrap() = None;
            if let Some(why) = HAD.lock().unwrap().take() {
                text += &format!("  [ALREADY READ] {why}: not printed again\n");
                continue;
            }
            text += &read_path(line).map(|rel| holder_note(&rel, &me, &all)).unwrap_or_default();
            text += &out;
        }
    }
    if clen(&text) <= PASS_BUDGET {
        print!("{text}");
        return;
    }
    let mut keep = cprefix(&text, PASS_BUDGET).to_string();
    keep.truncate(keep.rfind('\n').map_or(keep.len(), |i| i + 1));
    let rest = &text[keep.len()..];
    print!("{keep}");
    let path = spool_path();
    let mut data = load_json(Path::new(&path), json!({}));
    if !data.is_object() {
        data = json!({});
    }
    let dropped = crate::engine::r1::tee::more_join(&mut data, rest);
    let more = vtext(vget(&data, "more"));
    // Comment (order): the end of the run would announce this as an earlier run's unread results; the line below already says it
    data["told"] = json!(clen(&more));
    data["more"] = json!(more);
    makedirs(&dirname(&path));
    let _ = save_json(Path::new(&path), &data);
    println!("  [PASSED READS CUT] {} more characters of these reads wait: send @MORE for them", clen(rest));
    if let Some(n) = dropped {
        print!("{n}");
    }
}

/// For a direct @PROBE read (outside passed reads), warn if another worktree's holder has uncommitted changes or unmerged commits on `rel`.
pub fn direct_read_holder_note(rel: &str) -> String {
    if SINCE.lock().unwrap().is_some() || g(&MODE) != "git" {
        return String::new();
    }
    let siblings = sibling_checkouts();
    if siblings.is_empty() {
        return String::new();
    }
    let me = CURRENT_SESSION.lock().unwrap().clone().unwrap_or_default();
    let reg = load_json(Path::new(&sessions_path()), json!({}));
    let mut all = vec![Checkout { folder: here(), reg }];
    all.extend(siblings.into_iter().map(|(folder, state)| Checkout { folder, reg: load_json(Path::new(&join(&[&state, "sessions.json"])), json!({})) }));
    let note = holder_note(rel, &me, &all);
    note.lines().filter(|l| l.contains("[HELD, OLDER COPY]")).collect::<Vec<_>>().join("\n")
}

/// Whether what this run prints reaches the chat whole, so its reads may count as had: a run in the user's desk tab hands on only parts of a long output.
pub fn shown_whole() -> bool {
    env_or("LLM_HARNESS_COLOR") != "1"
}

/// The chat a read was shown to; '' in a manual chat.
pub fn reader() -> String {
    host_session_id()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_names_one_file_or_none() {
        assert_eq!(read_path("@PROBE /a/b.rs | Lines | 1-5").as_deref(), Some("a/b.rs"));
        assert_eq!(read_path("@GREP x | y | in src/a.rs").as_deref(), Some("src/a.rs"));
        assert_eq!(read_path("@GREP x | in src/**"), None);
        assert_eq!(read_path("@FIND a"), None);
    }

    #[test]
    fn the_note_goes_once_the_reads_ran() {
        let mut m = json!({"id": "M-7", "reads": {"w1": ["@PROBE /a | TOC"]}});
        assert!(note(&m, "w1").contains("1 read(s) come with it") && note(&m, "w1").contains("@MSG_ACK M-7"));
        assert_eq!(note(&m, "w2"), "");
        m["reads_run"] = json!(["w1"]);
        assert_eq!(note(&m, "w1"), "");
    }
}
