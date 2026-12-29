// /llm_harness/rust/crates/harness-mcp/src/edits.rs
//! Changing files inside one run: `scoped_edit` and `undo` (docs/specs/mcp-worker.md, 3.2).
//!
//! Every call holds the run's lock "edits" (Run::lock, an OS lock the system frees when the process dies) from the
//! request lookup to the journal entry, so two calls on one run never mix; files are read and written through Run's
//! link-safe functions, and nothing is kept in a static.

use crate::journal::{self, FileChangeRecord, IdempotencyLookup, JournalEntry, LineRange};
use crate::run::{Run, RunConfig};
use scoped_edit::matching::{apply_match, find_exact, split_lines};
use scoped_edit::scope::resolve_scope;
use serde_json::{json, Map, Value};
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const CHECK_TIMEOUT: Duration = Duration::from_secs(120);

/// The tools of this module, one `{"name", "description", "inputSchema"}` each.
pub fn tools() -> Vec<Value> {
    vec![
        json!({
            "name": "scoped_edit",
            "description": "Change files of this run: a list of edits (path, scope, old, new) or new files (path, create: true, new). All are kept or none is: after the edits the server's own check for each file type runs, and when one fails every file goes back. request_id is required: the same id with the same edits returns the saved answer and changes nothing; with other edits it is refused. expect is the sha256 the caller last read for that file; if the file differs now, that edit is refused and the answer carries the present text of its scope. The answer is a scorecard: one line per edit, the check messages, the new hashes and the edit_id for undo.",
            "inputSchema": {
                "type": "object",
                "required": ["request_id", "edits"],
                "properties": {
                    "request_id": {"type": "string", "description": "A new id for each call; send the same id only to retry the same call."},
                    "edits": {
                        "type": "array",
                        "minItems": 1,
                        "items": {
                            "type": "object",
                            "required": ["path"],
                            "properties": {
                                "path": {"type": "string", "description": "Path inside the run, relative to its root."},
                                "scope": {"type": "string", "description": "Where to look first: a symbol such as Class.method, a tree node, or EOF to append."},
                                "old": {"type": "string", "description": "The whole old lines to replace (empty with scope EOF)."},
                                "new": {"type": "string", "description": "The new lines, or the whole content of a new file."},
                                "create": {"type": "boolean", "description": "true: make a new file from new; refused if the file exists."},
                                "expect": {"type": "string", "description": "sha256 hex of the file as last read."}
                            }
                        }
                    }
                }
            }
        }),
        json!({
            "name": "undo",
            "description": "Take back one kept scoped_edit call by its edit_id. Refused when a later change touched the same place; asking again for an edit already undone changes nothing.",
            "inputSchema": {
                "type": "object",
                "required": ["edit_id"],
                "properties": {"edit_id": {"type": "string", "description": "The edit_id of a scoped_edit answer, such as E-0003."}}
            }
        }),
    ]
}

/// None: not a tool of this module. Err: a refusal in plain words. Ok: the scorecard.
pub fn call(run: &Run, tool: &str, args: &Value) -> Option<Result<Value, String>> {
    match tool {
        "scoped_edit" => Some(scoped_edit_call(run, args)),
        "undo" => Some(undo_call(run, args)),
        _ => None,
    }
}

struct EditReq {
    path: String,
    scope: Option<String>,
    old: String,
    new: String,
    create: bool,
    expect: Option<String>,
}

/// One file touched by a call: its text before, and after the edits so far (None: the file does not exist).
struct FileWork {
    rel: String,
    abs: PathBuf,
    before: Option<String>,
    after: Option<String>,
}

/// A file of the run, or None when there is none (Run::read_file refuses a missing file).
fn read_opt(run: &Run, rel: &str) -> Result<Option<Vec<u8>>, String> {
    let path = run.resolve(rel)?;
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read {rel}: {e}")),
        Ok(_) => run.read_file(rel).map(Some),
    }
}

// Comment (workaround): Run has no remove function yet; this removes only a plain file at the resolved path, and a parent swapped for a link after run.resolve is not caught here (asked of mcpserver-developer as Run::remove_file)
fn remove_opt(run: &Run, rel: &str) -> Result<(), String> {
    let path = run.resolve(rel)?;
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("cannot remove {rel}: {e}")),
        Ok(m) if m.is_dir() || m.file_type().is_symlink() => Err(format!("{rel} is not a plain file")),
        Ok(_) => fs::remove_file(&path).map_err(|e| format!("cannot remove {rel}: {e}")),
    }
}

/// Write `text` to the file, or remove the file when it is None.
fn put_text(run: &Run, rel: &str, text: Option<&str>) -> Result<(), String> {
    match text {
        Some(t) => run.write_file(rel, t.as_bytes()),
        None => remove_opt(run, rel),
    }
}

fn text_arg(v: &Value, key: &str, i: usize) -> Result<Option<String>, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("edit {i}: {key} must be a string")),
    }
}

fn parse_edits(args: &Value) -> Result<(String, Vec<EditReq>), String> {
    let request_id = match args.get("request_id") {
        Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
        _ => return Err("request_id is required: a new id for each call, the same id only to retry that call".into()),
    };
    let list = match args.get("edits") {
        Some(Value::Array(l)) if !l.is_empty() => l,
        _ => return Err("edits must be a non-empty list".into()),
    };
    let mut out = Vec::with_capacity(list.len());
    for (k, e) in list.iter().enumerate() {
        let i = k + 1;
        if !e.is_object() {
            return Err(format!("edit {i} is not an object"));
        }
        let path = text_arg(e, "path", i)?
            .filter(|p| !p.trim().is_empty())
            .ok_or_else(|| format!("edit {i}: path is required"))?;
        let create = match e.get("create") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => return Err(format!("edit {i}: create must be true or false")),
        };
        let old = text_arg(e, "old", i)?.unwrap_or_default();
        if create && !old.is_empty() {
            return Err(format!("edit {i}: a new file takes new only, not old"));
        }
        let expect = text_arg(e, "expect", i)?
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());
        out.push(EditReq {
            path,
            scope: text_arg(e, "scope", i)?,
            old,
            new: text_arg(e, "new", i)?.unwrap_or_default(),
            create,
            expect,
        });
    }
    Ok((request_id, out))
}

/// The path as the journal keeps it: `./a//b.txt` and `a/b.txt` are one file. Only called on paths `run.resolve` accepted.
fn norm_rel(rel: &str) -> String {
    Path::new(rel)
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// A text as it goes into an answer: whole when short, else its first part and a cursor, never cut in silence.
fn paged(run: &Run, text: &str) -> Result<Value, String> {
    let page = journal::paginate_text(run, text)?;
    Ok(match page.next_cursor {
        None => Value::String(page.text),
        Some(cursor) => json!({
            "text": page.text,
            "total_chars": page.total_chars,
            "part": page.part,
            "total_parts": page.total_parts,
            "cursor": cursor
        }),
    })
}

/// The present text of the edit's scope (the whole file when it names none), for a caller whose expect is out of date.
fn scope_now(run: &Run, rel: &str, content: &str, scope: Option<&str>) -> Result<Value, String> {
    let lines = split_lines(content);
    let named = scope.filter(|s| !s.trim().is_empty() && !s.trim().eq_ignore_ascii_case("EOF"));
    let (lo, hi, note) = match named {
        Some(s) => resolve_scope(rel, &lines, Some(s)),
        None => (0, lines.len(), None),
    };
    let hi = hi.min(lines.len());
    let lo = lo.min(hi);
    let mut v = json!({"lines": format!("{}-{}", lo + 1, hi), "text": paged(run, &lines[lo..hi].join("\n"))?});
    if let Some(n) = note {
        v["note"] = json!(n);
    }
    Ok(v)
}

fn refusal(status: &str, detail: String) -> Value {
    json!({"status": status, "detail": detail})
}

/// Apply one edit in memory. Ok: (status, detail). Err: the scorecard fields of a refused edit.
fn edit_one(run: &Run, e: &EditReq, files: &mut Vec<FileWork>) -> Result<(&'static str, Option<String>), Value> {
    let abs = run.resolve(&e.path).map_err(|why| refusal("refused", why))?;
    let k = match files.iter().position(|f| f.abs == abs) {
        Some(k) => k,
        None => {
            let before = match read_opt(run, &e.path).map_err(|why| refusal("refused", why))? {
                Some(bytes) => Some(String::from_utf8(bytes).map_err(|_| refusal("refused", "the file is not UTF-8 text".into()))?),
                None => None,
            };
            files.push(FileWork { rel: norm_rel(&e.path), abs, after: before.clone(), before });
            files.len() - 1
        }
    };
    let f = &mut files[k];
    // Comment (invariant): expect is checked against the file as it was on disk when the call began, not after earlier edits of the same call
    if let Some(want) = &e.expect {
        let present = f.before.as_deref().map(|s| journal::sha256_hex(s.as_bytes()));
        if present.as_deref() != Some(want.as_str()) {
            let mut v = refusal(
                "refused",
                match &present {
                    Some(h) => format!("the file changed since it was read: expect {want}, present {h}"),
                    None => "the file does not exist any more".into(),
                },
            );
            if let (Some(text), Some(h)) = (f.before.as_deref(), present) {
                v["present_hash"] = json!(h);
                v["scope_now"] = scope_now(run, &f.rel, text, e.scope.as_deref()).unwrap_or_else(|err| json!(err));
            }
            return Err(v);
        }
    }
    if e.create {
        if f.after.is_some() {
            return Err(refusal("refused", "the file already exists; edit it instead".into()));
        }
        f.after = Some(e.new.clone());
        return Ok(("applied", Some("new file".into())));
    }
    let Some(current) = f.after.as_deref() else {
        return Err(refusal("not found", "no such file; to make one send create: true".into()));
    };
    let (out, status, detail) = apply_match(&f.rel, current, e.scope.as_deref(), &e.old, &e.new);
    match status {
        "OK" => {
            f.after = Some(out);
            Ok(("applied", detail))
        }
        "ALREADY APPLIED" => Ok(("already applied", detail)),
        "AMBIGUOUS" => Err(refusal("ambiguous", detail.unwrap_or_default())),
        _ => Err(refusal("not found", detail.unwrap_or_else(|| "old does not match the file".into()))),
    }
}

fn restore(run: &Run, files: &[FileWork], changed: &[usize]) -> Vec<String> {
    changed
        .iter()
        .filter_map(|&k| put_text(run, &files[k].rel, files[k].before.as_deref()).err().map(|e| format!("could not put back {}: {e}", files[k].rel)))
        .collect()
}

fn write_all(run: &Run, files: &[FileWork], changed: &[usize]) -> Result<(), String> {
    for (n, &k) in changed.iter().enumerate() {
        let f = &files[k];
        if let Err(why) = run.write_file(&f.rel, f.after.as_deref().unwrap_or("").as_bytes()) {
            let mut msg = format!("could not write {}: {why}; every file went back", f.rel);
            for e in restore(run, files, &changed[..n]) {
                msg.push_str("; ");
                msg.push_str(&e);
            }
            return Err(msg);
        }
    }
    Ok(())
}

// Comment (decision): the checks come from RunConfig (<run.state>/run.json), written by the server when the run is made and never by a tool call: extension (with or without its dot) to [program, args...]
fn check_for(run: &Run, rel: &str) -> Result<Option<(String, Vec<String>)>, String> {
    let Some(ext) = Path::new(rel).extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase) else {
        return Ok(None);
    };
    let config = RunConfig::load(run).map_err(|e| format!("cannot read the run's checks: {e}"))?;
    let Some(words) = config.checks.get(&ext).or_else(|| config.checks.get(&format!(".{ext}"))) else {
        return Ok(None);
    };
    match words.split_first() {
        Some((program, args)) if !program.is_empty() => Ok(Some((program.clone(), args.to_vec()))),
        _ => Err(format!("the check for .{ext} files is not a program with arguments")),
    }
}

/// Run one check with the run's root as its folder; `{file}` in an argument is the file, else the file comes last.
fn run_check(run: &Run, abs: &Path, rel: &str, program: &str, args: &[String], deadline: Instant) -> Result<(), String> {
    let file = abs.to_string_lossy().into_owned();
    let mut cmd = Command::new(program);
    let mut named = false;
    for a in args {
        if a.contains("{file}") {
            named = true;
            cmd.arg(a.replace("{file}", &file));
        } else {
            cmd.arg(a);
        }
    }
    if !named {
        cmd.arg(&file);
    }
    let root = fs::canonicalize(&run.root).unwrap_or_else(|_| run.root.clone());
    cmd.current_dir(root).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("check of {rel}: '{program}' could not start: {e}"))?;
    let pipes: Vec<Box<dyn Read + Send>> = [
        child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>),
        child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    .collect();
    // Comment (constraint): both pipes are drained on their own threads, or a check that writes much output blocks forever
    let readers: Vec<_> = pipes
        .into_iter()
        .map(|mut p| {
            thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = p.read_to_end(&mut buf);
                buf
            })
        })
        .collect();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(e) => {
                let _ = child.kill();
                return Err(format!("check of {rel}: '{program}' could not be watched: {e}"));
            }
        }
    };
    let mut out = String::new();
    for r in readers {
        out.push_str(&String::from_utf8_lossy(&r.join().unwrap_or_default()));
    }
    match status {
        Some(s) if s.success() => Ok(()),
        Some(s) => Err(format!("check of {rel} failed ({program}, {s}):\n{}", out.trim_end())),
        None => Err(format!("check of {rel} took longer than {}s and was stopped ({program})", CHECK_TIMEOUT.as_secs())),
    }
}

fn run_checks(run: &Run, files: &[FileWork], changed: &[usize]) -> Vec<String> {
    let deadline = Instant::now() + CHECK_TIMEOUT;
    let mut problems = Vec::new();
    for &k in changed {
        let f = &files[k];
        match check_for(run, &f.rel) {
            Ok(None) => {}
            Ok(Some((program, args))) => {
                if let Err(msg) = run_check(run, &f.abs, &f.rel, &program, &args, deadline) {
                    problems.push(msg);
                }
            }
            Err(msg) => problems.push(msg),
        }
    }
    problems
}

/// Lines the two texts share at the start and at the end.
fn common_ends(b: &[String], a: &[String]) -> (usize, usize) {
    let p = b.iter().zip(a).take_while(|(x, y)| x == y).count();
    let room = b.len().min(a.len()) - p;
    let s = b.iter().rev().zip(a.iter().rev()).take(room).take_while(|(x, y)| x == y).count();
    (p, s)
}

/// The lines of `after` this call wrote; an empty span (end = start - 1) marks lines removed before `start`.
fn changed_spans(before: &str, after: &str) -> Vec<LineRange> {
    let (b, a) = (split_lines(before), split_lines(after));
    let (p, s) = common_ends(&b, &a);
    vec![LineRange { start: p + 1, end: a.len() - s }]
}

fn sha(text: Option<&str>) -> Value {
    json!(text.map(|s| journal::sha256_hex(s.as_bytes())))
}

fn scoped_edit_call(run: &Run, args: &Value) -> Result<Value, String> {
    let (request_id, edits) = parse_edits(args)?;
    let request_hash = journal::canonical_hash(&json!({"tool": "scoped_edit", "edits": args.get("edits")}))?;
    let _lock = run.lock("edits")?;
    match journal::lookup_request(run, &request_id, &request_hash)? {
        IdempotencyLookup::Replay(saved) => return Ok(saved),
        IdempotencyLookup::Conflict { .. } => {
            return Err(format!("request_id '{request_id}' was already used in this run for other edits; send a new id"))
        }
        IdempotencyLookup::New => {}
    }

    let mut files: Vec<FileWork> = Vec::new();
    let mut lines: Vec<Value> = Vec::new();
    let mut failed = false;
    for (k, e) in edits.iter().enumerate() {
        let mut line = json!({"edit": k + 1, "path": e.path});
        match edit_one(run, e, &mut files) {
            Ok((status, detail)) => {
                line["status"] = json!(status);
                if let Some(d) = detail {
                    line["detail"] = json!(d);
                }
            }
            Err(Value::Object(fields)) => {
                failed = true;
                for (key, v) in fields {
                    line[key] = v;
                }
            }
            Err(other) => {
                failed = true;
                line["status"] = json!("refused");
                line["detail"] = other;
            }
        }
        lines.push(line);
    }

    let changed: Vec<usize> = (0..files.len()).filter(|&k| files[k].after != files[k].before).collect();
    let mut checks: Vec<Value> = Vec::new();
    let mut kept = false;
    if !failed {
        match write_all(run, &files, &changed) {
            Err(why) => {
                failed = true;
                checks.push(json!(why));
            }
            Ok(()) => {
                let problems = run_checks(run, &files, &changed);
                if problems.is_empty() {
                    kept = true;
                } else {
                    failed = true;
                    let put_back_errors = restore(run, &files, &changed);
                    for p in problems.iter().chain(&put_back_errors) {
                        checks.push(paged(run, p)?);
                    }
                }
            }
        }
    }
    if failed {
        let why = if checks.is_empty() {
            "another edit of this call failed, so none is kept"
        } else {
            "a check failed, so every file went back"
        };
        for line in lines.iter_mut().filter(|l| l["status"] == "applied") {
            line["status"] = json!("rolled back");
            line["detail"] = json!(why);
        }
    }

    let mut hashes = Map::new();
    for f in &files {
        let now = if kept { f.after.as_deref() } else { f.before.as_deref() };
        hashes.insert(f.rel.clone(), sha(now));
    }
    // Comment (order): the texts go into blobs before the journal entry, so no entry ever names a blob that is missing
    let recorded: Result<Vec<FileChangeRecord>, String> = if kept {
        changed
            .iter()
            .map(|&k| {
                let f = &files[k];
                let after = f.after.as_deref().unwrap_or("");
                Ok(FileChangeRecord {
                    path: f.rel.clone(),
                    before_hash: f.before.as_deref().map(|b| journal::put_blob(run, b)).transpose()?,
                    after_hash: journal::put_blob(run, after)?,
                    changed_spans: changed_spans(f.before.as_deref().unwrap_or(""), after),
                })
            })
            .collect()
    } else {
        Ok(Vec::new())
    };
    let changes = match recorded {
        Ok(changes) => changes,
        Err(why) => {
            let mut msg = format!("the edit could not be journaled ({why}), so every file went back");
            for e in restore(run, &files, &changed) {
                msg.push_str("; ");
                msg.push_str(&e);
            }
            return Err(msg);
        }
    };

    let mut response = json!({"request_id": request_id, "kept": kept, "lines": lines, "hashes": hashes});
    if !checks.is_empty() {
        response["check"] = json!(checks);
    }
    // Comment (decision): a refused call is journaled too, so a retry with the same id gets the same refusal instead of a second try
    let saved = journal::append_entry(run, move |j| {
        let edit_id = journal::allocate_edit_id(j);
        response["edit_id"] = json!(edit_id);
        JournalEntry { edit_id, request_id, request_hash, applied: kept, undone: false, changes, response }
    });
    match saved {
        Ok(entry) => Ok(entry.response),
        Err(why) => {
            let mut msg = format!("the edit could not be journaled ({why})");
            if kept {
                msg.push_str(", so every file went back");
                for e in restore(run, &files, &changed) {
                    msg.push_str("; ");
                    msg.push_str(&e);
                }
            }
            Err(msg)
        }
    }
}

// Comment (decision): when a later call changed the file elsewhere, the region this call wrote, with two lines of context on each side, must still be found exactly once; otherwise a later change touched the same place and undo is refused
fn reverse_in_place(current: &str, before: &str, after: &str) -> Option<String> {
    let (b, a, c) = (split_lines(before), split_lines(after), split_lines(current));
    let (p, s) = common_ends(&b, &a);
    let lo = p.saturating_sub(2);
    let tail = s.min(2);
    let needle = &a[lo..a.len() - s + tail];
    if needle.is_empty() {
        return None;
    }
    let hits = find_exact(&c, needle, 0, c.len());
    if hits.len() != 1 {
        return None;
    }
    let (hs, he) = hits[0];
    let mut out: Vec<String> = c[..hs].to_vec();
    out.extend_from_slice(&b[lo..b.len() - s + tail]);
    out.extend_from_slice(&c[he..]);
    Some(out.join("\n"))
}

fn undo_call(run: &Run, args: &Value) -> Result<Value, String> {
    let edit_id = match args.get("edit_id") {
        Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
        _ => return Err("edit_id is required: the edit_id of a scoped_edit answer".into()),
    };
    let _lock = run.lock("edits")?;
    let journal = journal::load_journal(run)?;
    let entry = journal
        .entries
        .iter()
        .find(|e| e.edit_id == edit_id)
        .ok_or_else(|| format!("unknown edit_id in this run: '{edit_id}'"))?;
    if !entry.applied {
        return Err(format!("{edit_id} was not kept, so there is nothing to undo"));
    }
    if entry.undone {
        return Ok(json!({"edit_id": edit_id, "status": "already undone", "lines": [], "hashes": {}}));
    }

    // (path, text now, text to write; None: the file goes)
    let mut plan: Vec<(String, Option<String>, Option<String>)> = Vec::new();
    for c in &entry.changes {
        let current = read_opt(run, &c.path)?.map(|b| String::from_utf8_lossy(&b).into_owned());
        let after = journal::get_blob(run, &c.after_hash)?;
        let before = c.before_hash.as_deref().map(|h| journal::get_blob(run, h)).transpose()?;
        let target = if current.as_deref() == Some(after.as_str()) {
            before
        } else {
            let back = match (&current, &before) {
                (Some(cur), Some(before)) => reverse_in_place(cur, before, &after),
                _ => None,
            };
            if back.is_none() {
                let later = journal::later_entries_touching(&journal, &edit_id, &c.path);
                let by = if later.is_empty() { "not by an edit of this run".to_string() } else { format!("by {}", later.join(", ")) };
                return Err(format!(
                    "undo of {edit_id} refused: {} was changed at the same place after it, {by}; undo that first or edit it by hand",
                    c.path
                ));
            }
            back
        };
        plan.push((c.path.clone(), current, target));
    }

    for (k, (rel, _, target)) in plan.iter().enumerate() {
        if let Err(why) = put_text(run, rel, target.as_deref()) {
            for (rel, current, _) in &plan[..k] {
                let _ = put_text(run, rel, current.as_deref());
            }
            return Err(format!("undo of {edit_id} failed writing {rel}: {why}; every file was put back"));
        }
    }
    // Comment (invariant): files and journal agree: when the undo can not be journaled, every file goes back to what it was before the undo, as scoped_edit does when append_entry fails
    if let Err(why) = journal::mark_undone(run, &edit_id) {
        let mut msg = format!("undo of {edit_id} could not be journaled ({why}), so every file was put back");
        for (rel, current, _) in &plan {
            if let Err(e) = put_text(run, rel, current.as_deref()) {
                msg.push_str(&format!("; could not put back {rel}: {e}"));
            }
        }
        return Err(msg);
    }
    let mut hashes = Map::new();
    let mut lines = Vec::new();
    for (rel, _, target) in &plan {
        hashes.insert(rel.clone(), sha(target.as_deref()));
        lines.push(json!({"path": rel, "status": if target.is_some() { "put back" } else { "removed" }}));
    }
    Ok(json!({"edit_id": edit_id, "status": "undone", "lines": lines, "hashes": hashes}))
}
