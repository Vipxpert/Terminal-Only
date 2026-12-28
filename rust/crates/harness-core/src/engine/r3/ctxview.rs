// /llm_harness/rust/crates/harness-core/src/engine/r3/ctxview.rs
//! What a chat's context is expected to hold: every piece its own runs gave it since its last compaction, by kind (docs/specs/web-ui.md, 'Context of a chat').
//! Read from the saved runs, so it works the same for every host and for a manual chat; what never passed through the harness is not in it, and the view says so.

use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::state::{runs_dir, RUNS_KEEP};
use crate::engine::r2::*;
use crate::engine::{arg_value, enter_workspace};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;

/// Every kind the view groups by, in the order it shows them: its word, its heading.
pub const KINDS: &[(&str, &str)] = &[
    ("code", "Code read"),
    ("edits", "Code written"),
    ("tests", "Test and build output"),
    ("commands", "Command output"),
    ("reads", "Files read through commands"),
    ("searches", "Searches and listings"),
    ("git", "Git results"),
    ("scripts", "The rest of its scripts"),
    ("other", "Other harness results"),
    ("rules", "Rules, notes and session state"),
];

/// One piece of a chat's context.
#[derive(Debug, Clone, Default)]
pub struct Piece {
    pub kind: &'static str,
    /// '<run>.<n>', stable for as long as the run is kept.
    pub id: String,
    pub run: String,
    pub title: String,
    pub part: String,
    pub text: String,
    pub chars: usize,
    /// "changed since" or "read again in <run>": why the copy may no longer be the one to trust.
    pub flags: Vec<String>,
}

/// One saved run as the view needs it.
#[derive(Debug, Clone, Default)]
pub struct Run {
    pub id: String,
    pub at: f64,
    pub key: String,
    pub payload: String,
    pub output: String,
    /// Characters of the output that reached the chat, and of the footer and rules after it; None for a run saved before they were counted.
    pub shown: Option<usize>,
    pub brief: usize,
    /// Its text came from an earlier script (@REDO), so the chat did not write it a second time.
    pub redo: bool,
}

/// A stretch of runs between two points where the chat's context started over.
#[derive(Debug, Clone, Default)]
pub struct Window {
    pub runs: Vec<Run>,
    /// How it began: "compacted", "new chat", or "" for the oldest run kept.
    pub began: &'static str,
}

fn directives(payload: &str) -> Vec<&str> {
    super::fallback::own_lines(payload)
}

/// What save_run adds to a run's file so it can be placed: whose it is, when, and which context of which chat it went into.
pub fn run_facts(me: &str) -> Value {
    let reg = load_json(Path::new(&sessions_path()), json!({}));
    let rec = vget(&reg, me);
    json!({"session": me, "at": now(), "context": format!("{}|{}", crate::engine::r3::host_session_id(), py_float(vget(rec, "context_from")))})
}

/// The run's whole output has been written: note in its file how much of its results the chat was given, and how much came after them.
pub fn note_sent(run: &str, seen: &str) {
    let Some(num) = run.rsplit('-').next().and_then(|n| n.parse::<i64>().ok()) else { return };
    let Some(path) = py_glob(&join(&[&runs_dir(), &format!("{num:06}_*.json")])).into_iter().next() else { return };
    let mut file = load_json(Path::new(&path), Value::Null);
    // Comment (invariant): only the run that was just saved: a run refused before its number was used must not rewrite an older run's count
    if vtext(vget(&file, "id")) != run || !vget(&file, "shown").is_null() || vget(&file, "context").is_null() {
        return;
    }
    let shown = shown_of(&vtext(vget(&file, "output")), seen);
    file["shown"] = json!(shown);
    file["brief"] = json!(clen(seen).saturating_sub(shown));
    if seen.contains("\n  [REDO] runs the saved text") {
        file["redo"] = json!(true);
    }
    let _ = save_json_raw(Path::new(&path), &file);
}

/// How many characters of `body` stand in what was sent: up to the line that says the results were cut.
fn shown_of(body: &str, seen: &str) -> usize {
    let text = body.trim_start_matches('\n');
    let first = text.lines().next().unwrap_or("");
    let Some(from) = seen.find(first).filter(|_| !first.is_empty()) else { return 0 };
    let end = seen[from..].find("\n=== OUTPUT CUT: this run's results go on").map_or(seen.len(), |i| from + i);
    (clen(body) - clen(text) + clen(&seen[from..end])).min(clen(body))
}

/// A session's saved runs in one checkout's state folder, oldest first.
fn load_runs(state: &str, me: &str) -> (Vec<Run>, bool) {
    let mut files = py_glob(&join(&[state, "runs", "[0-9]*_*.json"]));
    files.sort();
    let full = files.len() >= RUNS_KEEP;
    let mut first_is_mine = false;
    let mut out = vec![];
    for (i, f) in files.iter().enumerate() {
        let v = load_json(Path::new(f), Value::Null);
        let payload = vtext(vget(&v, "payload"));
        let who = vget(&v, "session").as_str().map(str::to_string).unwrap_or_else(|| {
            directives(&payload).iter().find_map(|l| l.strip_prefix("@SESSION ")).and_then(|r| r.split('|').next()).map(|n| n.trim().to_string()).unwrap_or_default()
        });
        if who != me {
            continue;
        }
        first_is_mine |= i == 0;
        let at = vget(&v, "at").as_f64().unwrap_or_else(|| mtime(f));
        out.push(Run { id: vtext(vget(&v, "id")), at, key: vtext(vget(&v, "context")), payload, output: vtext(vget(&v, "output")), shown: vget(&v, "shown").as_u64().map(|n| n as usize), brief: vget(&v, "brief").as_u64().unwrap_or(0) as usize, redo: truthy(vget(&v, "redo")) });
    }
    (out, full && first_is_mine)
}

fn mtime(f: &str) -> f64 {
    std::fs::metadata(f).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64())
}

/// Cut a session's runs where its context started over: another host chat, a compaction, or a manual chat's @HANDSHAKE.
pub fn windows(runs: Vec<Run>) -> Vec<Window> {
    let mut out: Vec<Window> = vec![];
    let mut last = String::new();
    // Comment (constraint): a script the user answers in the desk tab runs in their terminal, where the host's chat id is not set, so an empty id never counts as another chat
    let mut chat = String::new();
    for r in runs {
        let lines = directives(&r.payload);
        let has = |d: &str| lines.iter().any(|l| *l == d || l.starts_with(&format!("{d} ")));
        let (host, mark) = r.key.split_once('|').unwrap_or(("", ""));
        let old_mark = last.split_once('|').map_or("", |x| x.1);
        let began = if out.is_empty() {
            Some("")
        } else if has("@HANDSHAKE") || (!chat.is_empty() && !host.is_empty() && host != chat) {
            Some("new chat")
        // a run saved before its context was noted tells a compaction only by the refresh it asked for
        } else if if last.is_empty() || r.key.is_empty() { has("@L1_REFRESH") } else { mark != old_mark } {
            Some("compacted")
        } else {
            None
        };
        if !host.is_empty() {
            chat = host.to_string();
        }
        last = r.key.clone();
        if let Some(began) = began {
            out.push(Window { began, runs: vec![] });
        }
        out.last_mut().unwrap().runs.push(r);
    }
    out
}

/// A script as its directives, each with the block that belongs to it: (the directive's line, the whole text).
fn blocks(payload: &str) -> Vec<(String, String)> {
    let own = directives(payload);
    let mut next = own.iter().peekable();
    let mut out: Vec<(String, String)> = vec![];
    for l in payload.lines() {
        let t = l.trim_end();
        if next.peek().is_some_and(|d| **d == t) {
            next.next();
            out.push((t.to_string(), l.to_string()));
        } else if let Some(last) = out.last_mut() {
            last.1.push('\n');
            last.1.push_str(l);
        }
    }
    out
}

static HEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^=== (RUN|FILE|GREP|FIND|XREF|DIR LISTING|DIR TREE|EXECUTION SCORECARD|TREE SYNC REMINDER|GIT [A-Z ]+|HELP|MORE|OUTPUT OF|PASSED READS|KNOWLEDGE|KB)\b(.*)$").unwrap());
static PART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^--- \[(On-Disk Lines [^\]]*|Tree: .*|TOC[^\]]*|Refs[^\]]*|Scope[^\]]*|[A-Z][^\]]*)\] ---$").unwrap());
static CHECKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(tests?|pytest|unittest|vitest|jest|mocha|playwright|ctest|phpunit|rspec|clippy|tsc|build|msbuild|rust_suite\S*|run_all\S*|\w+_test\.\w+)\b|\b(cargo|dotnet|gradle|mvn|make|go) +(check|vet|compile|package|run)\b").unwrap());

/// Cut a run's results at its section heads. A head counts only after an empty line, since a file or an output may hold such a line itself.
fn sections(output: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    let mut blank = true;
    for l in output.lines() {
        if blank && HEAD.is_match(l) {
            out.push((l.to_string(), String::new()));
        } else {
            if out.is_empty() {
                out.push((String::new(), String::new()));
            }
            let last = &mut out.last_mut().unwrap().1;
            last.push_str(l);
            last.push('\n');
        }
        blank = l.trim().is_empty();
    }
    out
}

fn piece(kind: &'static str, title: &str, part: &str, text: &str) -> Piece {
    Piece { kind, title: cprefix(title, 200).to_string(), part: cprefix(part, 160).to_string(), text: text.trim_matches('\n').to_string(), chars: clen(text), ..Default::default() }
}

/// Programs that only show what a file or folder holds, and the shell's own words around them.
const READERS: &[&str] = &["grep", "rg", "sed", "cat", "head", "tail", "cut", "awk", "ls", "find", "wc", "sort", "uniq", "tr", "fold", "nl", "diff", "stat", "file", "tree", "echo", "printf", "cd", "export", "set", "for", "do", "done", "if", "then", "else", "fi", "true", "sleep", "git"];

/// Tests and builds, only reading, or any other command: judged by the programs it starts, since a search through tests/ is no test.
fn command_kind(block: &str) -> &'static str {
    let body: String = block.lines().filter(|l| !l.starts_with("@END_")).map(|l| l.trim_start_matches("@RUN_BLOCK").trim_start_matches("@RUN_ALWAYS").trim_start_matches("@RUN")).collect::<Vec<_>>().join("\n");
    // a quoted text may hold separators of its own
    static QUOTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"'[^'\n]*'|"[^"\n]*""#).unwrap());
    let body = QUOTED.replace_all(&body, "q");
    let own: Vec<&str> = body.split([';', '|', '&', '\n', '(', ')', '{', '}']).map(str::trim).filter(|s| {
        let program = s.split_whitespace().find(|w| !w.contains('=') && !w.starts_with(['-', '>', '<', '#']) && !["then", "do", "else", "timeout"].contains(w) && !w.chars().all(|c| c.is_ascii_digit()));
        program.is_some_and(|w| !READERS.contains(&w.rsplit('/').next().unwrap_or(w)))
    }).collect();
    if own.iter().any(|s| CHECKS.is_match(s)) {
        "tests"
    } else if own.is_empty() {
        "reads"
    } else {
        "commands"
    }
}

/// The first line of a command that does something, for its row.
fn command_name(block: &str) -> String {
    let mut lines = block.lines();
    let head = lines.next().unwrap_or("");
    let rest = head.trim_start_matches("@RUN_BLOCK").trim_start_matches("@RUN").trim();
    if !head.starts_with("@RUN_BLOCK") {
        return rest.to_string();
    }
    let body: Vec<&str> = lines.map(str::trim).filter(|l| !l.is_empty() && *l != "@END_RUN_BLOCK").collect();
    // of a block that also reads and prepares, the test or build is what it was for
    let first = body.iter().find(|l| CHECKS.is_match(l) && command_kind(l) == "tests").or_else(|| body.iter().find(|l| !["export ", "cd ", "set ", "#", "rm -f "].iter().any(|w| l.starts_with(w)))).or(body.first()).copied().unwrap_or("");
    if body.len() > 1 { format!("{first} (+{} more line(s))", body.len() - 1) } else { first.to_string() }
}

/// Every piece one run put into the chat's context.
pub fn pieces(r: &Run) -> Vec<Piece> {
    let mut out: Vec<Piece> = vec![];
    let sent = blocks(&r.payload);
    let runs: Vec<&(String, String)> = sent.iter().filter(|(h, _)| h.starts_with("@RUN")).collect();
    let (mut rest, mut file) = (String::new(), String::new());
    for (head, text) in sent.iter().filter(|_| !r.redo) {
        let (word, arg) = head.split_once(char::is_whitespace).map_or((head.as_str(), ""), |(w, a)| (w, a.trim()));
        match word {
            "@FILE" => file = arg.to_string(),
            "@HUNK" => out.push(piece("edits", &file, arg, text)),
            "@NEW_FILE" | "@TEXT_REPLACE" | "@DELETE_FILE" | "@RENAME" => out.push(piece("edits", arg, word.trim_start_matches('@').to_lowercase().replace('_', " ").as_str(), text)),
            _ => {
                rest.push_str(text);
                rest.push('\n');
            }
        }
    }
    if !rest.trim().is_empty() {
        out.push(piece("scripts", &format!("script {}", r.id), "", &rest));
    }
    let output: String = r.shown.map_or_else(|| r.output.clone(), |n| r.output.chars().take(n).collect());
    let mut nth = 0;
    let secs = sections(&output);
    let paired = secs.iter().filter(|(h, _)| h.starts_with("=== RUN:")).count() <= runs.len();
    for (head, text) in secs {
        let Some(c) = HEAD.captures(&head) else {
            if text.trim().len() > 60 {
                out.push(piece("other", "messages of the run", "", &text));
            }
            continue;
        };
        let tail = c[2].trim_start_matches(':').trim().trim_end_matches("===").trim().to_string();
        match &c[1] {
            "RUN" => {
                let block = if paired { runs.get(nth).map(|b| b.1.as_str()) } else { None };
                nth += 1;
                let name = block.map_or(tail.clone(), command_name);
                let kind = command_kind(block.unwrap_or(&tail));
                let end = text.lines().rev().find_map(|l| l.trim().strip_prefix("[exit ")?.split([' ', ']']).next().map(|n| n.to_string()));
                let end = match end.as_deref() { Some("0") => "ended well".to_string(), Some(n) => format!("exit {n}"), None => String::new() };
                out.push(piece(kind, &name, &end, &text));
            }
            "FILE" => {
                let path = tail.split(" (").next().unwrap_or("").to_string();
                let mut cur: Option<(String, String)> = None;
                let mut found = false;
                for l in text.lines() {
                    if let Some(p) = PART.captures(l) {
                        if let Some((part, t)) = cur.take() {
                            out.push(piece("code", &path, &part, &t));
                        }
                        cur = Some((p[1].replace("On-Disk Lines ", "lines "), String::new()));
                        found = true;
                    } else if let Some((_, t)) = cur.as_mut() {
                        t.push_str(l);
                        t.push('\n');
                    }
                }
                if let Some((part, t)) = cur.take() {
                    out.push(piece("code", &path, &part, &t));
                }
                if !found {
                    out.push(piece("code", &path, &tail[path.len()..], &text));
                }
            }
            "GREP" | "FIND" | "XREF" | "DIR LISTING" | "DIR TREE" => out.push(piece("searches", &tail, &c[1].to_lowercase(), &text)),
            w if w.starts_with("GIT ") => out.push(piece("git", &w.to_lowercase(), "", &text)),
            w => out.push(piece("other", &w.to_lowercase(), &tail, &text)),
        }
    }
    if r.brief > 0 {
        out.push(Piece { kind: "rules", title: format!("footer of {}", r.id), text: "(only its size is kept: the goal, notes, rules and session state the run printed after its results)".into(), chars: r.brief, ..Default::default() });
    }
    for (i, p) in out.iter_mut().enumerate() {
        p.run = r.id.clone();
        p.id = format!("{}.{}", r.id, i + 1);
    }
    out
}

/// All pieces of a window, each marked when a later run gave the chat a newer copy or the file changed after the read.
pub fn held(w: &Window, root: &Path) -> Vec<Piece> {
    let mut all: Vec<Piece> = vec![];
    let mut newest: HashMap<(String, String), String> = HashMap::new();
    for r in w.runs.iter().rev() {
        for mut p in pieces(r).into_iter().rev() {
            if p.kind == "code" {
                let key = (p.title.clone(), p.part.clone());
                if let Some(later) = newest.get(&key) {
                    p.flags.push(format!("read again in {later}"));
                }
                newest.entry(key).or_insert_with(|| p.run.clone());
                let f = root.join(p.title.trim_start_matches('/'));
                if !p.title.contains("::") && (!f.exists() || mtime(&f.to_string_lossy()) > r.at) {
                    p.flags.push(if f.exists() { "file changed since".into() } else { "file gone since".into() });
                }
            }
            all.push(p);
        }
    }
    all.reverse();
    all
}

/// A session's windows, with the folder it works in and whether older runs were dropped from the record.
fn of_session(me: &str) -> (Vec<Window>, std::path::PathBuf, bool) {
    let mut places = vec![(std::env::current_dir().unwrap_or_default(), dirname(&sessions_path()))];
    places.extend(crate::engine::r3::messages::sibling_checkouts().into_iter().map(|(folder, state)| (std::path::PathBuf::from(folder), state)));
    for (root, state) in places {
        let (runs, dropped) = load_runs(&state, me);
        if !runs.is_empty() {
            return (windows(runs), root, dropped);
        }
    }
    (vec![], Default::default(), false)
}

/// Characters as a rough token count; code and output run near four characters a token.
fn tokens(chars: usize) -> usize {
    chars.div_ceil(4)
}

/// The view as data: the windows, the one chosen (1 is the newest), and its pieces by kind, without their text.
pub fn view(me: &str, nth: usize) -> Result<Value, String> {
    let (all, root, dropped) = of_session(me);
    if all.is_empty() {
        return Err(format!("no finished run of session '{me}' is saved in this project, so nothing is known of its context"));
    }
    let n = all.len();
    if nth < 1 || nth > n {
        return Err(format!("session '{me}' has {n} context(s) on record; 1 is the newest"));
    }
    let list: Vec<Value> = all.iter().rev().enumerate().map(|(i, w)| json!({"n": i + 1, "began": w.began, "from": w.runs[0].id, "to": w.runs[w.runs.len() - 1].id, "at": w.runs[0].at, "runs": w.runs.len()})).collect();
    let w = &all[n - nth];
    let mut found = held(w, &root);
    // files together, in the order of the file; everything else as it came
    found.sort_by_key(|p| if p.kind == "code" { (p.title.clone(), first_number(&p.part)) } else { (String::new(), 0) });
    let total: usize = found.iter().map(|p| p.chars).sum();
    let kinds: Vec<Value> = KINDS.iter().filter_map(|(k, name)| {
        let mine: Vec<&Piece> = found.iter().filter(|p| p.kind == *k).collect();
        let chars: usize = mine.iter().map(|p| p.chars).sum();
        (!mine.is_empty()).then(|| json!({"kind": k, "name": name, "chars": chars, "tokens": tokens(chars), "pieces": mine.iter().map(|p| json!({"id": p.id, "run": p.run, "title": p.title, "part": p.part, "chars": p.chars, "flags": p.flags})).collect::<Vec<_>>()}))
    }).collect();
    Ok(json!({"session": me, "window": nth, "windows": list, "chars": total, "tokens": tokens(total), "kinds": kinds,
        "older_dropped": dropped && nth == n, "uncounted": w.runs.iter().filter(|r| r.shown.is_none()).count()}))
}

fn first_number(s: &str) -> u64 {
    s.split(|c: char| !c.is_ascii_digit()).find(|x| !x.is_empty()).and_then(|x| x.parse().ok()).unwrap_or(0)
}

/// One piece's text by its id.
pub fn text_of(me: &str, id: &str) -> Result<Piece, String> {
    let (all, _, _) = of_session(me);
    let run = id.rsplit_once('.').map_or(id, |x| x.0);
    all.iter().flat_map(|w| &w.runs).filter(|r| r.id.eq_ignore_ascii_case(run)).flat_map(pieces).find(|p| p.id.eq_ignore_ascii_case(id)).ok_or_else(|| format!("session '{me}' has no piece {id} on record"))
}

fn count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub const NOT_COUNTED: &str = "not in it: the user's messages, the chat's own answers and thinking, its host's system text, and anything the host's other tools gave it";

/// The view for a terminal or a chat: every kind with its size, and its pieces, `per_kind` of each at most.
pub fn as_text(v: &Value, only: &str, per_kind: usize) -> String {
    let num = |v: &Value, k: &str| vget(v, k).as_u64().unwrap_or(0);
    let list = vget(v, "windows").as_array().cloned().unwrap_or_default();
    let nth = num(v, "window") as usize;
    let w = &list[nth - 1];
    let mins = ((now() - vget(w, "at").as_f64().unwrap_or(0.0)).max(0.0) / 60.0) as u64;
    let ago = if mins < 120 { format!("{mins}m") } else if mins < 2880 { format!("{}h", mins / 60) } else { format!("{}d", mins / 1440) };
    let began = match vtext(vget(w, "began")).as_str() { "compacted" => "since the compaction", "new chat" => "since the chat began", _ => "since the oldest run on record," };
    let mut out = format!("=== CONTEXT OF {}: what its chat is expected to hold {began} {ago} ago ({} run(s), {} to {}) ===\n", vtext(vget(v, "session")), num(w, "runs"), vtext(vget(w, "from")), vtext(vget(w, "to")));
    out += &format!("  about {} tokens ({} characters) came through the harness | {NOT_COUNTED}\n", count(num(v, "tokens")), count(num(v, "chars")));
    if truthy(vget(v, "older_dropped")) {
        out += &format!("  older runs of this context may be gone: only the newest {RUNS_KEEP} runs of a project folder are kept\n");
    }
    if num(v, "uncounted") > 0 {
        out += &format!("  {} run(s) were saved before their cut and footer were counted, so their results are shown whole and their footers are missing\n", num(v, "uncounted"));
    }
    for k in vget(v, "kinds").as_array().into_iter().flatten().filter(|k| only.is_empty() || vtext(vget(k, "kind")) == only) {
        let ps = vget(k, "pieces").as_array().cloned().unwrap_or_default();
        out += &format!("\n  {} [{}]: {} piece(s), about {} tokens\n", vtext(vget(k, "name")), vtext(vget(k, "kind")), ps.len(), count(num(k, "tokens")));
        let room = if only.is_empty() { per_kind } else { usize::MAX };
        // the largest are the ones worth knowing about when not all fit
        let mut keep: Vec<usize> = (0..ps.len()).collect();
        keep.sort_by_key(|i| std::cmp::Reverse(num(&ps[*i], "chars")));
        keep.truncate(room);
        keep.sort_unstable();
        for p in keep.iter().map(|i| &ps[*i]) {
            let part = vtext(vget(p, "part"));
            let flags = strs(vget(p, "flags"));
            out += &format!("    {:<10} {:>7}  {}{}{}\n", vtext(vget(p, "id")), count(num(p, "chars")), cprefix(&vtext(vget(p, "title")), 110), if part.is_empty() { String::new() } else { format!(" | {part}") }, if flags.is_empty() { String::new() } else { format!("  [{}]", flags.join(", ")) });
        }
        if keep.len() < ps.len() {
            out += &format!("    and {} smaller one(s): name the kind '{}' to see all\n", ps.len() - keep.len(), vtext(vget(k, "kind")));
        }
    }
    if list.len() > 1 && only.is_empty() {
        out += "\n  Contexts on record, newest first:\n";
        for w in &list {
            let n = num(w, "n") as usize;
            out += &format!("    {n}{} {} to {}, {} run(s){}\n", if n == nth { " (shown)" } else { "" }, vtext(vget(w, "from")), vtext(vget(w, "to")), num(w, "runs"), match vtext(vget(w, "began")).as_str() { "" => String::new(), b => format!(", began: {b}") });
        }
    }
    out
}

/// Answer a request in words: '', a kind, a piece's id, 'before' or the number of an older context, in any order.
fn answer(me: &str, words: &[String], as_json: bool) -> Result<String, String> {
    let (mut kind, mut nth) = (String::new(), 1usize);
    for w in words {
        let low = w.to_lowercase();
        if KINDS.iter().any(|(k, _)| *k == low) {
            kind = low;
        } else if low == "before" {
            nth = 2;
        } else if let Ok(n) = low.parse() {
            nth = n;
        } else if low.contains('.') {
            let p = text_of(me, w)?;
            return Ok(if as_json { dumps(&json!({"id": p.id, "text": p.text}), None, false) } else { format!("=== {} | {}{} ===\n{}\n", p.id, p.title, if p.part.is_empty() { String::new() } else { format!(" | {}", p.part) }, p.text) });
        } else {
            return Err(format!("'{w}' is no kind ({}), no piece such as S-12.3, and neither 'before' nor a context's number", KINDS.iter().map(|k| k.0).collect::<Vec<_>>().join(", ")));
        }
    }
    let v = view(me, nth)?;
    Ok(if as_json { dumps(&v, None, false) } else { as_text(&v, &kind, 8) })
}

/// '@CONTEXT held [<kind or piece or number>]' in a script: the chat's own context.
pub fn print_held(arg: &str, me: &str) {
    let words: Vec<String> = arg.split_whitespace().map(str::to_string).collect();
    match answer(me, &words, false) {
        Ok(t) => println!("\n{}", t.trim_end()),
        Err(e) => println!("\n=== CONTEXT: {e} ==="),
    }
}

/// The session a person most likely means: the one whose run was saved last.
fn latest_session() -> Option<String> {
    let mut files = py_glob(&join(&[&runs_dir(), "[0-9]*_*.json"]));
    files.sort();
    files.iter().rev().find_map(|f| {
        let v = load_json(Path::new(f), Value::Null);
        let who = vtext(vget(&v, "session"));
        if !who.is_empty() { return Some(who); }
        let payload = vtext(vget(&v, "payload"));
        let name = directives(&payload).iter().find_map(|l| l.strip_prefix("@SESSION ")).and_then(|r| r.split('|').next()).map(|n| n.trim().to_string());
        name.filter(|n| !n.is_empty())
    })
}

/// llm_harness [--workspace <folder>] --context-view [<session>] [<kind> | <piece> | before | <n>] [--json]
pub fn context_view_cli() -> i32 {
    let err = enter_workspace(arg_value("--workspace").as_deref());
    let args = sys_argv();
    let at = args.iter().position(|a| a == "--context-view").unwrap_or(0);
    let mut words: Vec<String> = args[at + 1..].iter().take_while(|a| !a.starts_with("--")).cloned().collect();
    if !err.is_empty() {
        println!("usage: llm_harness --workspace <project folder> --context-view [<session>] [<kind> | <piece> | before | <n>] | {err}");
        return 2;
    }
    let reg = load_json(Path::new(&sessions_path()), json!({}));
    let option = |n: &str| KINDS.iter().any(|(k, _)| k.eq_ignore_ascii_case(n)) || n.eq_ignore_ascii_case("before") || n.ends_with(|c: char| c.is_ascii_digit()) && n.contains('.') || n.parse::<usize>().is_ok();
    let known = |n: &str| reg.get(n).is_some() || !option(n);
    let me = if words.first().is_some_and(|w| known(w)) { Some(words.remove(0)) } else { latest_session() };
    let Some(me) = me else {
        println!("no finished run is saved in this project yet, so nothing is known of any chat's context");
        return 1;
    };
    let as_json = args.iter().any(|a| a == "--json");
    match answer(&me, &words, as_json) {
        // Comment (workaround): the page's reader takes a line with this word for a refusal, and a held rule text may well contain it
        Ok(t) => println!("{}", if as_json { t.replace("[REFUSED]", "\\u005bREFUSED]") } else { t.trim_end().to_string() }),
        Err(e) if as_json => println!("{}", dumps(&json!({"error": e}), None, false)),
        Err(e) => {
            println!("{e}");
            return 1;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(id: &str, key: &str, payload: &str, output: &str) -> Run {
        Run { id: id.into(), key: key.into(), payload: payload.into(), output: output.into(), ..Default::default() }
    }

    #[test]
    fn a_context_starts_over_at_a_compaction_another_chat_or_a_handshake() {
        let w = windows(vec![run("S-1", "h|0", "", ""), run("S-2", "h|0", "@L1_REFRESH forgot | High", ""), run("S-3", "h|5", "", ""), run("S-3b", "|5", "", ""), run("S-3c", "h|5", "", ""), run("S-4", "k|5", "", ""), run("S-5", "k|5", "@HANDSHAKE", "")]);
        let got: Vec<(&str, usize)> = w.iter().map(|w| (w.began, w.runs.len())).collect();
        assert_eq!(got, [("", 2), ("compacted", 3), ("new chat", 1), ("new chat", 1)]);
        let old = windows(vec![run("S-1", "", "", ""), run("S-2", "", "@L1_REFRESH forgot | High", ""), run("S-3", "", "@NEW_FILE /a\n@L1_REFRESH x\n@END_NEW_FILE", "")]);
        assert_eq!(old.len(), 2, "a run saved before contexts were noted tells one by its refresh, never by text inside a block");
    }

    #[test]
    fn a_runs_pieces_go_by_kind() {
        let payload = "@SESSION w | x\n@PROBE /a.rs | Lines | 1-2\n@TEXT_REPLACE /a.rs\n=== OLD ===\nx\n=== NEW ===\ny\n=== END ===\n@RUN_BLOCK\nexport A=1\ncargo test -q\n@END_RUN_BLOCK\n@RUN ls".replace("=== OLD ===", crate::engine::r1::consts::TXT_OLD_MS[0]).replace("=== END ===", crate::engine::r1::consts::TXT_END_MS[0]);
        let out = "\n=== RUN: export A=1 (+1 lines) ===\n  3 passed\n  [exit 0 | 1.0s]\n\n=== RUN: ls ===\n  a.rs\n  [exit 2 | 0.1s]\n\n=== FILE: /a.rs (Total: 2L | Line-1 Header: Valid) ===\n--- [On-Disk Lines 1-2 of 2] ---\nfn a() {}\n=== RUN: not a head ===\n\n=== GREP: a | in / ===\n  (0 match(es) in 0 file(s))\n";
        let mut r = run("S-9", "", &payload, out);
        r.brief = 40;
        let got: Vec<(&str, String, String)> = pieces(&r).into_iter().map(|p| (p.kind, p.title, p.part)).collect();
        let want = [("edits", "/a.rs", "text replace"), ("scripts", "script S-9", ""), ("tests", "cargo test -q (+1 more line(s))", "ended well"), ("reads", "ls", "exit 2"), ("code", "/a.rs", "lines 1-2 of 2"), ("searches", "a | in /", "grep"), ("rules", "footer of S-9", "")];
        assert_eq!(got, want.map(|(k, t, p)| (k, t.to_string(), p.to_string())));
        assert!(pieces(&r)[4].text.contains("=== RUN: not a head ==="), "a line of a file that looks like a head stays in the file");
        r.shown = Some(40);
        assert!(!pieces(&r).iter().any(|p| p.kind == "code"), "what a cut kept back is not in the context");
    }

    #[test]
    fn a_command_is_judged_by_the_programs_it_starts() {
        for (c, want) in [("@RUN grep -rn 'cargo test; x' tests/a_test.py | head -3", "reads"), ("@RUN_BLOCK\ncd rust\nsed -n 1,9p build.rs\n@END_RUN_BLOCK", "reads"), ("@RUN python3 tests/a_test.py", "tests"), ("@RUN_BLOCK\n(cd rust; A=1 cargo build -q 2>&1 | head)\n@END_RUN_BLOCK", "tests"), ("@RUN timeout 60 npm test", "tests"), ("@RUN python3 tools/report.py", "commands"), ("@RUN cargo tree", "commands")] {
            assert_eq!(command_kind(c), want, "{c}");
        }
    }

    #[test]
    fn a_script_run_again_with_redo_is_not_written_twice() {
        let mut r = run("S-2", "", "@DELETE_FILE /a", "");
        assert_eq!(pieces(&r).len(), 1);
        r.redo = true;
        assert!(pieces(&r).is_empty());
    }

    #[test]
    fn what_a_cut_kept_back_is_not_counted_as_shown() {
        let body = format!("\n=== RUN: x ===\n{}", "line\n".repeat(100));
        assert_eq!(shown_of(&body, &format!("head\n{body}=== THIS SESSION: w ===")), clen(&body));
        let cut = format!("head\n{}\n=== OUTPUT CUT: this run's results go on for 9 more", &body[..60]);
        assert_eq!(shown_of(&body, &cut), 60);
        assert_eq!(shown_of(&body, "head\n=== OUTPUT CUT: this run's results go on"), 0);
    }
}
