// /llm_harness/rust/crates/harness-core/src/engine/r1/payload.rs
//! harness.py L903- (Stage: Payload parser): the directive list, the debug ledger skeleton and parse_payload, the one state
//! machine that turns a script into P (a dict, here a JSON object; tuples are arrays and the 'seen' set an array).

use super::consts::*;
use super::edits::apply_line_edits;
use super::pyos::os_path_basename;
use super::stubs::{_tree_norm_key, agent_mode, note_audience};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::sync::LazyLock;

pub const DIRECTIVES: &str = concat!(
    "@SCRIPT @WORKSPACE @GOAL @FILE @HUNK @NEW_FILE @DELETE_FILE @RENAME @RUN @RUN_ALWAYS @RUN_BLOCK ",
    "@PROBE @XREF @FIND @GREP @LIST_DIR @LIST_RECURSIVE @INIT_DEBUG @TREE @UNDO @GIT_INIT @GIT_STATUS @GIT_COMPARE @GIT_CONFLICTS @GIT_RELEASE_LINES @GIT_HOLDER @GIT_COMMIT @GIT_FOLD @GIT_BRANCH @GIT_WORKTREE @GIT_TAG @GIT_PUSH @GIT_PULL @GIT_MERGE @GIT_PICK @GIT_ACCOUNT @GIT_REMOTE @STEWARD @TAKEOVER @RELEASE @CHAT_LINK @WORK_MODE @KB @PLAYBOOK @SESSIONS @HISTORY @L1_REFRESH @HANDSHAKE @CONTEXT @MORE @UNSEND @MSG_REDIRECT @SIDE ",
    "@NOTE_ADD @NOTE_EDIT @NOTE_REMOVE @NOTE_PIN @NOTE_BRIEF @NOTE_LIST @RULE_EXPAND @RULE_DISCARD @RULE_GO @DESK @RULES @HELP @SESSION @SESSION_NAME @SAID @SCOPE @SCOPE_END @SESSION_END ",
    "@PEER @ATTACH @INSPECT @AGENT_ALLOW @MESSAGE @MSG_ACK @WAIT_MSG @PING @SCOPE_REQUEST @DELEGATE @SPLIT @TEAM @GROUP @BORROW @RECLAIM @UNCLAIM @ROLE @DUTY @CONTRACT @CONTRACT_CLOSE @CONTRACTS @ASK_USER @MILESTONE @RETURN @BRAKE @BRAKE_ACK @REPEATABLE @TEXT_REPLACE @VERDICT @VERDICTS @CAMPAIGN @CAMPAIGN_END @PART @REDO @PREFETCH @CONFIRM"
);
pub const DEBUG_SKELETON: &str = "# Stage: Symptom & Target Invariant
(replace: exact discrepancy between observed behavior and required state)

# Stage: Functionality & Prerequisite Checklist
(replace: one line per atomic prerequisite, each marked [PASS], [FAIL] or [UNVERIFIED - TEST NEXT])

# Stage: Eliminated Approaches & Touched Scopes
(replace: one line per attempt: [<ACT>-XX] | /path/file (Scope) | Hypothesis | Observed Result. Never retry anything listed here.)

# Stage: Isolation & Telemetry Plan
(replace: next diagnostic action: @XREF on a suspect symbol, @PROBE on an uninspected scope, a minimal reproduction, or a debug-log injection)";

fn rx(s: &str) -> Regex {
    Regex::new(s).unwrap()
}

pub static DIRECTIVE_RE: LazyLock<Regex> = LazyLock::new(|| rx(r"^@([A-Z0-9_]+)(?:[ \t]+(.*))?$"));
static SCRIPT_RE: LazyLock<Regex> = LazyLock::new(|| rx(r"^\[([^\]:]+)(?::\s*([^\]]*))?\]"));
static DIGITS: LazyLock<Regex> = LazyLock::new(|| rx(r"\d+"));
static SESSION_NAME_BAD: LazyLock<Regex> = LazyLock::new(|| rx(r"[^A-Za-z0-9_.-]+"));
static TAGS_RE: LazyLock<Regex> = LazyLock::new(|| rx(r"(?i)(?:^|\|)\s*tags\s*:(.*)$"));
static PART_RE: LazyLock<Regex> = LazyLock::new(|| rx(r"^(\d+)\s*/\s*(\d+)$"));
static RUN_TIMEOUT_RE: LazyLock<Regex> = LazyLock::new(|| rx(r"^--timeout\s+(\d+)\s+(.*)$"));
static TIMEOUT_ANY: LazyLock<Regex> = LazyLock::new(|| rx(r"--timeout\s+(\d+)"));
static SLUG_BAD: LazyLock<Regex> = LazyLock::new(|| rx(r"[^A-Za-z0-9_-]+"));
static TREE_SUB: LazyLock<Regex> = LazyLock::new(|| rx(r"(?i)^(sync|check|fix)\s+(.*)$"));
static NEW_FROM: LazyLock<Regex> = LazyLock::new(|| rx(r"^(\S+)\s+from\s+(\S+)\s*(?:\|(.*))?$"));
pub(super) static EXPECT_RE: LazyLock<Regex> = LazyLock::new(|| rx(r"\bexpect\s+(\d+)"));
pub(super) static DEPTH_RE: LazyLock<Regex> = LazyLock::new(|| rx(r"\bdepth\s+(\d+)"));
pub(super) static EXPECT_DEPTH_RE: LazyLock<Regex> = LazyLock::new(|| rx(r"\b(expect|depth)\s+\d+"));
pub(super) static RULE_GO_RE: LazyLock<Regex> = LazyLock::new(|| rx(r"^\s*(\S+)\s+(\d+(?:\s*,\s*\d+)*)\s*$"));
pub(super) static NOTE_EDIT_ID: LazyLock<Regex> = LazyLock::new(|| rx(r"^([NG]\d+)\s*"));
pub(super) static NOTE_BRIEF_RE: LazyLock<Regex> = LazyLock::new(|| rx(r"(?i)^([NG]\d+)\s*\|?\s*(.+)$"));
pub(super) static NOTE_PIN_RE: LazyLock<Regex> = LazyLock::new(|| rx(r"(?i)^([NG]\d+)\s+(.+)$"));
pub(super) static NOTE_ID_FULL: LazyLock<Regex> = LazyLock::new(|| rx(r"(?i)^[NG]\d+$"));
pub(super) static KB_ADD: LazyLock<Regex> = LazyLock::new(|| rx(r"(?i)^add\s+\S"));

/// Python truthiness of a JSON value standing in for a Python object.
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map_or(true, |f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn push(p: &mut Map<String, Value>, key: &str, v: Value) {
    match p.entry(key.to_string()).or_insert_with(|| json!([])) {
        Value::Array(a) => a.push(v),
        other => *other = json!([v]),
    }
}

fn warn(p: &mut Map<String, Value>, s: String) {
    push(p, "warnings", json!(s));
}

fn bad(p: &mut Map<String, Value>, kind: &str, file: Option<&str>, label: &str, why: &str, at: usize) {
    let f = file.filter(|f| !f.is_empty()).unwrap_or("?").trim_start_matches('/');
    push(p, "ops", json!({"type": kind, "file": f, "scope": "-", "label": label, "malformed": format!("{} (payload line {})", why, at + 1)}));
}

fn in_set(s: &str, set: &[&str]) -> bool {
    set.contains(&s)
}

/// int() of a run of digits, saturating where Python's int has no limit.
fn py_int(s: &str) -> i64 {
    s.parse::<i64>().unwrap_or(i64::MAX)
}

/// One state machine: directives are recognized only outside hunk and file bodies.
pub fn parse_payload(txt: &str) -> Map<String, Value> {
    let mut p: Map<String, Value> = json!({"id": null, "num": null, "title": "", "workspace": null, "goal": null, "ops": [], "notes": [], "probes": [], "xrefs": [], "helps": [],
        "runs": [], "finds": [], "greps": [],
        "list_dir": [], "list_rec": [], "undo": [], "git": [], "git_status": false, "git_compare": [], "git_conflicts": false, "git_init": false, "side": false, "session": null,
        "scope": null, "scope_end": false, "session_end": false, "session_aim": null, "msgs": [], "msg_acks": [], "wait_msgs": [], "ping": false, "brake_ack": false, "repeatable": false,
        "verdicts": [], "verdict_lists": [], "campaigns": [], "part": null, "warnings": []})
    .as_object()
    .unwrap()
    .clone();
    let lines: Vec<String> = txt.split('\n').map(String::from).collect();
    let n = lines.len();
    let (mut i, mut cur_file, mut stray): (usize, Option<String>, Vec<usize>) = (0, None, Vec::new());
    const NEW_FROM_M: &str = "=== NEW FROM ===";
    let mut new_or_line: Vec<&str> = NEW_MS.iter().chain(LINE_MS.iter()).cloned().collect();
    new_or_line.push(NEW_FROM_M);
    let mut all_markers: Vec<&str> = OLD_MS.iter().chain(NEW_MS.iter()).chain(LINE_MS.iter()).cloned().collect();
    all_markers.push(NEW_FROM_M);
    while i < n {
        let ln = &lines[i];
        let Some(m) = DIRECTIVE_RE.captures(ln) else {
            if !ln.trim().is_empty() && !ln.starts_with('#') {
                stray.push(i + 1);
            }
            i += 1;
            continue;
        };
        let d = m[1].to_string();
        let arg = m.get(2).map_or("", |x| x.as_str()).trim().to_string();
        let (arg, step_if) = crate::engine::r4b::steps::split_condition(&d, &arg);
        {
            let seen = p.entry("seen").or_insert_with(|| json!([]));
            let tag = json!(format!("@{}", d));
            if let Value::Array(a) = seen {
                if !a.contains(&tag) {
                    a.push(tag);
                }
            }
        }
        match d.as_str() {
            "SCRIPT" => {
                if let Some(mm) = SCRIPT_RE.captures(&arg) {
                    let id = mm[1].trim().to_string();
                    p.insert("title".into(), json!(mm.get(2).map_or("", |x| x.as_str()).trim()));
                    p.insert("num".into(), DIGITS.find(&id).map_or(Value::Null, |x| json!(py_int(x.as_str()))));
                    p.insert("id".into(), json!(id));
                }
            }
            "WORKSPACE" => {
                p.insert("workspace".into(), json!(arg.trim().trim_matches('"').trim_matches('\'')));
            }
            "SESSION" => {
                let (name, aim) = arg.split_once('|').unwrap_or((&arg, ""));
                let nm = crate::engine::r2::names::clean_session_name(name);
                p.insert("session".into(), if nm.is_empty() { Value::Null } else { json!(nm) });
                // Comment (decision): a session tags its task at the end of its @SESSION line (docs/plan-library.md decision 4); None keeps the tags it has, an empty '| tags:' clears them
                let mut aim = aim.to_string();
                match TAGS_RE.captures(&aim) {
                    Some(mt) => {
                        p.insert("session_tags".into(), json!(mt[1].to_string()));
                        aim = aim[..mt.get(0).unwrap().start()].to_string();
                    }
                    None => {
                        p.insert("session_tags".into(), Value::Null);
                    }
                }
                let a = aim.trim();
                p.insert("session_aim".into(), if a.is_empty() { Value::Null } else { json!(a) });
            }
            "SCOPE" => {
                p.insert("scope".into(), json!(arg));
            }
            "SCOPE_END" => {
                p.insert("scope_end".into(), if arg.is_empty() { json!(true) } else { json!(arg) });
                if let Some(s) = step_if {
                    push(&mut p, "scope_end_if", json!(s));
                }
            }
            "SESSION_END" => {
                // Comment (workaround): a leader's script with '@SESSION_END swarm_smoke_w12 | discard' and '@SESSION_END speed_probe' kept only the last line, which named no worker of it, so it ended the leader's own session (2026-12-14); the earlier lines are kept and each is applied
                if p.get("session_end").map_or(false, truthy) {
                    let prev = p["session_end"].clone();
                    push(&mut p, "session_end_more", prev);
                }
                p.insert("session_end".into(), if arg.is_empty() { json!(true) } else { json!(arg) });
                if let Some(s) = step_if {
                    push(&mut p, "session_end_if", json!(s));
                }
            }
            "CHAT_LINK" => {
                p.insert("chat_link".into(), json!(arg));
            }
            "WORK_MODE" => {
                p.insert("work_mode".into(), json!(arg.to_lowercase()));
            }
            "MESSAGE" | "SCOPE_REQUEST" | "BRAKE" | "DELEGATE" | "RETURN" | "SPLIT" => {
                let kind = match d.as_str() {
                    "MESSAGE" => "message",
                    "SCOPE_REQUEST" => "scope request",
                    "BRAKE" => "brake",
                    "DELEGATE" => "delegate",
                    "RETURN" => "return",
                    _ => "split",
                };
                let mut arg = arg;
                // Comment (decision): leader PM-431: a longer message is a block, '@MESSAGE <to> [| options]', its lines, '@END_MESSAGE', like @RUN_BLOCK; only a line with no text opens one, and only when @END_MESSAGE comes before the next @MESSAGE, so a one-line message never swallows the lines after it
                if kind == "message" {
                    if let Some((to, opts)) = crate::engine::r3::msgtext::block_opener(&arg) {
                        if let Some(j) = crate::engine::r3::msgtext::block_end(&lines, i) {
                            arg = crate::engine::r3::msgtext::block_arg(&to, &lines[i + 1..j], &opts);
                            i = j;
                        }
                    } else if let Some((whole, last)) = crate::engine::r3::msgtext::with_text_below(&arg, &lines, i) {
                        arg = whole;
                        i = last;
                    }
                }
                push(&mut p, "msgs", step_if.map_or_else(|| json!([kind, arg]), |s| json!([kind, arg, s])));
            }
            "VERDICT" => push(&mut p, "verdicts", json!(arg)),
            "VERDICTS" => push(&mut p, "verdict_lists", json!(arg)),
            "CAMPAIGN" | "CAMPAIGN_END" => push(&mut p, "campaigns", json!([d, arg])),
            "PART" => match PART_RE.captures(&arg) {
                Some(pm) if 1 <= py_int(&pm[1]) && py_int(&pm[1]) <= py_int(&pm[2]) => {
                    p.insert("part".into(), json!([py_int(&pm[1]), py_int(&pm[2])]));
                }
                _ => warn(&mut p, "expected '@PART <i>/<n>', e.g. @PART 1/2".into()),
            },
            "REPEATABLE" => {
                p.insert("repeatable".into(), json!(true));
            }
            "ASK_USER" => {
                p.insert("ask_user".into(), json!(if arg.is_empty() { "(no message)" } else { &arg }));
            }
            "MILESTONE" => {
                p.insert("milestone".into(), json!(arg));
            }
            "BRAKE_ACK" => {
                p.insert("brake_ack".into(), json!(true));
            }
            "GOAL" => {
                if !arg.is_empty() {
                    p.insert("goal".into(), json!(arg));
                } else {
                    warn(&mut p, "@GOAL needs the goal text, e.g. '@GOAL Port every Python service to Go'".into());
                }
            }
            "RUN" | "RUN_ALWAYS" => {
                let mt = RUN_TIMEOUT_RE.captures(&arg);
                let (cmd, limit): (String, Option<i64>) = match &mt {
                    Some(c) => (c[2].to_string(), Some(py_int(&c[1]).min(3600))),
                    None => (arg.clone(), if agent_mode() { Some(RUN_TIMEOUT as i64) } else { None }),
                };
                let nxt = if i + 1 < n { lines[i + 1].as_str() } else { "" };
                // Comment (invariant): an @RUN is one line, so a line after it that is not blank, not a # comment and not a directive means the command was probably broken across lines (a multi-line python -c, say); running the first line alone could do something else than was meant, so the command is not run
                if !cmd.trim().is_empty() && !nxt.trim().is_empty() && !nxt.starts_with('#') && !DIRECTIVE_RE.is_match(nxt) {
                    warn(&mut p, format!("@RUN at payload line {} is directly followed by a line that is not a directive, so the command was probably cut off at the line break and was not run (an @RUN is one line: use @RUN_BLOCK ... @END_RUN_BLOCK for multi-line commands, or @NEW_FILE + @RUN python <file>)", i + 1));
                } else if !cmd.trim().is_empty() {
                    let t = limit.filter(|l| *l != 0).map(|l| json!(l.max(1))).unwrap_or(Value::Null);
                    push(&mut p, "runs", json!({"cmd": cmd.trim(), "timeout": t, "explicit": mt.is_some(), "always": d == "RUN_ALWAYS"}));
                } else {
                    warn(&mut p, format!("@{} needs a command", d));
                }
            }
            "RUN_BLOCK" => {
                let at = i;
                let always = arg.split_whitespace().any(|t| t.to_lowercase() == "always");
                let mut limit: Option<i64> = if agent_mode() { Some(RUN_TIMEOUT as i64) } else { None };
                let mt = TIMEOUT_ANY.captures(&arg);
                if let Some(c) = &mt {
                    limit = Some(py_int(&c[1]).min(3600));
                }
                i += 1;
                let mut body: Vec<&str> = Vec::new();
                while i < n && lines[i].trim() != "@END_RUN_BLOCK" {
                    body.push(&lines[i]);
                    i += 1;
                }
                if i >= n {
                    warn(&mut p, format!("@RUN_BLOCK at payload line {} is missing @END_RUN_BLOCK", at + 1));
                    continue;
                }
                let cmd = body.join("\n").trim().to_string();
                if !cmd.is_empty() {
                    let t = limit.filter(|l| *l != 0).map(|l| json!(l.max(1))).unwrap_or(Value::Null);
                    push(&mut p, "runs", json!({"cmd": cmd, "timeout": t, "explicit": mt.is_some(), "always": always}));
                } else {
                    warn(&mut p, format!("@RUN_BLOCK at payload line {} is empty", at + 1));
                }
            }
            "PREFETCH" => {
                let at = i;
                i += 1;
                let mut body: Vec<String> = Vec::new();
                while i < n && lines[i].trim() != "@END_PREFETCH" {
                    body.push(lines[i].trim().to_string());
                    i += 1;
                }
                body.retain(|l| !l.is_empty());
                // Comment (decision): the leader's request (2026-12-22): the block's lines run later, for the chat that claims the split, never in the sending script, so they are only stored here, and only when every one is read-only
                if i >= n {
                    warn(&mut p, format!("[MALFORMED] @PREFETCH at payload line {} is missing @END_PREFETCH, so its prefetch was dropped and the lines after it did not run", at + 1));
                } else {
                    // Comment (decision): PM-223 (2026-12-23): one line that is not read-only used to drop the whole block, so one slip cost every read the chat had chosen; now only that line is left out, and named
                    let (keep, bad): (Vec<String>, Vec<String>) = body.into_iter().partition(|l| crate::engine::r3::prefetch::is_readonly_prefetch_line(l));
                    for b in &bad {
                        warn(&mut p, format!("[PREFETCH LINE DROPPED] @PREFETCH at payload line {}: '{b}' is not read-only, so only that line was left out and the block's other lines wait as sent (a prefetch holds {})", at + 1, crate::engine::r3::prefetch::PREFETCH_READS));
                    }
                    // Comment (decision): an empty block is a choice to send no reads (prefetch_given), so a block that only lost lines to the drop above is not stored, and the [NO PREFETCH] note still says what is missing
                    if !keep.is_empty() || bad.is_empty() {
                        push(&mut p, "prefetch", json!({"session": arg.trim(), "lines": keep}));
                    }
                }
            }
            "FIND" => push(&mut p, "finds", json!(arg)),
            "GREP" => push(&mut p, "greps", json!(arg)),
            "INIT_DEBUG" => {
                let slug = SLUG_BAD.replace_all(&arg, "_").trim_matches('_').to_string();
                if slug.is_empty() {
                    warn(&mut p, "@INIT_DEBUG needs a slug, e.g. '@INIT_DEBUG login_loop'".into());
                } else {
                    let path = format!("docs/debug/bug_{}.txt", slug);
                    push(&mut p, "ops", json!({"type": "new_file", "file": path, "scope": "TOP", "label": "Init debug ledger", "replace": DEBUG_SKELETON, "init": true}));
                    push(&mut p, "probes", json!(format!("/{} | Lines | 1-200", path)));
                }
            }
            "TREE" => {
                let raw_arg = arg.trim();
                let m_sub = TREE_SUB.captures(raw_arg);
                let sub = m_sub.as_ref().map_or(String::new(), |c| c[1].to_lowercase());
                let body = m_sub.as_ref().map_or(raw_arg.to_string(), |c| c[2].trim().to_string());
                let parts: Vec<String> = body.split('|').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                if parts.is_empty() {
                    warn(&mut p, "@TREE needs a path or subcommand: '@TREE /file.py', '@TREE sync /file.py [| prune]', '@TREE check /docs/trees/tree_master.txt', or '@TREE fix /docs/trees/tree_master.txt'".into());
                } else if sub == "fix" {
                    let tf = parts[0].trim_start_matches('/').to_string();
                    push(&mut p, "ops", json!({"type": "tree_fix", "file": tf, "scope": "TOP", "label": format!("Fix canonical tree format for /{}", tf)}));
                } else if sub == "sync" {
                    let src = parts[0].trim_start_matches('/').to_string();
                    let rest = &parts[1..];
                    let prune = rest.iter().any(|x| x.to_lowercase() == "prune");
                    let tf_parts: Vec<String> = rest.iter().filter(|x| x.to_lowercase() != "prune").map(|x| x.trim_start_matches('/').to_string()).collect();
                    let tf = tf_parts.first().cloned().unwrap_or_default();
                    let mut descs = Map::new();
                    let mut j = i + 1;
                    while j < n {
                        let s = lines[j].trim();
                        if s.is_empty() {
                            j += 1;
                            continue;
                        }
                        if s == "@END_TREE" {
                            j += 1;
                            break;
                        }
                        if s.starts_with('@') {
                            break;
                        }
                        let (k, v) = if let Some((k, v)) = s.split_once(" | ") {
                            (k, v)
                        } else if s.starts_with('#') && s.contains(": ") {
                            s.rsplit_once(": ").unwrap()
                        } else if let Some((k, v)) = s.split_once(": ") {
                            (k, v)
                        } else {
                            break;
                        };
                        let (k, v) = (k.trim(), v.trim());
                        if !k.is_empty() && !v.is_empty() {
                            if k.to_lowercase() == "file" || k == os_path_basename(&src) {
                                descs.insert("__file__".into(), json!(v));
                            } else {
                                let nk = _tree_norm_key(k);
                                if !nk.is_empty() {
                                    descs.insert(nk, json!(v));
                                }
                            }
                        }
                        j += 1;
                    }
                    i = j - 1;
                    let label = format!("{} tree branch for /{}", if prune { "Prune & sync" } else { "Sync" }, src);
                    push(&mut p, "ops", json!({"type": "tree_sync", "file": tf, "src": src, "auto_tree": tf.is_empty(), "prune": prune, "descs": descs, "scope": "TOP", "label": label}));
                } else if sub == "check" {
                    let mut v = vec![parts[0].clone(), "Check".to_string()];
                    v.extend(parts[1..].iter().cloned());
                    push(&mut p, "probes", json!(v.join(" | ")));
                } else {
                    let mut v = vec![parts[0].clone(), "Tree".to_string()];
                    v.extend(parts[1..].iter().cloned());
                    push(&mut p, "probes", json!(v.join(" | ")));
                }
            }
            "FILE" => cur_file = Some(arg.clone()),
            "NEW_FILE" if NEW_FROM.is_match(&arg) => {
                // Comment (decision): owner 2026-12-25: extend existing @NEW_FILE ... from (zero new directive) to accept cross-workspace <project>:/<src>, folders, '| replace' snap-and-replace, and optional '| <first> | <stop>' slicing
                let c = NEW_FROM.captures(&arg).unwrap();
                let (dst, src) = (c[1].to_string(), c[2].to_string());
                let rng = c.get(3).map_or("", |x| x.as_str());
                let mut replace = false;
                let mut slice_parts: Vec<&str> = Vec::new();
                for tail in rng.split('|').map(str::trim) {
                    if tail.eq_ignore_ascii_case("replace") || tail.eq_ignore_ascii_case("--replace") {
                        replace = true;
                    } else if !tail.is_empty() {
                        slice_parts.push(tail);
                    }
                }
                let first = slice_parts.first().copied().unwrap_or("");
                let stop = slice_parts.get(1).copied().unwrap_or("");
                let opt = |s: &str| if s.is_empty() { Value::Null } else { json!(s) };
                let has_proj = src.contains("::") || src.split_once(':').map_or(false, |(a, _)| a.len() > 1 && !a.contains('/') && !a.contains('\\'));
                if has_proj || replace {
                    let label = format!("Copy {} -> {}{}", src, dst, if replace { " (replace)" } else { "" });
                    push(&mut p, "ops", json!({
                        "type": "copy_from",
                        "src": src,
                        "file": dst,
                        "replace": replace,
                        "copy_first": opt(first),
                        "copy_stop": opt(stop),
                        "scope": "TOP",
                        "label": label
                    }));
                } else {
                    let label = format!("Copy of {}{}", src, if first.is_empty() { String::new() } else { format!(" from '{}'", first) });
                    push(&mut p, "ops", json!({"type": "new_file", "file": dst, "scope": "TOP", "label": label, "copy_from": src, "copy_first": opt(first), "copy_stop": opt(stop)}));
                }
            }
            "NEW_FILE" => {
                let mut j = i + 1;
                while j < n && lines[j].trim_end() != "@END_NEW_FILE" {
                    j += 1;
                }
                if j >= n {
                    bad(&mut p, "new_file", Some(&arg), "Create file", "missing @END_NEW_FILE", i);
                } else {
                    push(&mut p, "ops", json!({"type": "new_file", "file": arg, "scope": "TOP", "label": "Create file", "replace": lines[i + 1..j].join("\n")}));
                    i = j;
                }
            }
            "HUNK" => {
                let (scope, label) = arg.split_once('|').unwrap_or((&arg, ""));
                let scope_t = scope.trim();
                let label = if label.trim().is_empty() { scope_t.to_string() } else { label.trim().to_string() };
                let scope = if scope_t.is_empty() { "TOP".to_string() } else { scope_t.to_string() };
                let cf = cur_file.clone();
                let mut j = i + 1;
                while j < n && lines[j].trim().is_empty() {
                    j += 1;
                }
                if j >= n || !in_set(lines[j].trim_end(), OLD_MS) {
                    bad(&mut p, "hunk", cf.as_deref(), &label, &format!("expected '{}' right after @HUNK ({} replaces {} after {}, and its line numbers count inside the OLD block)", OLD_M, LINE_M, NEW_M, OLD_M), i);
                } else {
                    let mut k = j + 1;
                    while k < n && !in_set(lines[k].trim_end(), &new_or_line) {
                        k += 1;
                    }
                    let mut e = k + 1;
                    while e < n && !in_set(lines[e].trim_end(), END_MS) {
                        e += 1;
                    }
                    let old: Vec<String> = lines[(j + 1).min(n)..k.min(n)].to_vec();
                    let mut new: Vec<String> = lines[(k + 1).min(n)..e.min(n)].to_vec();
                    let mut edit_err: Option<String> = None;
                    if k < n && e < n && in_set(lines[k].trim_end(), LINE_MS) {
                        if old.iter().any(|x| x.trim() == ELIDE_M) {
                            new = Vec::new();
                            edit_err = Some(format!("{} cannot number the lines of an OLD that elides some with '{}'; use {}", LINE_M, ELIDE_M, NEW_M));
                        } else {
                            let o: Vec<String> = old.join("\n").trim_matches('\n').split('\n').map(String::from).collect();
                            let (nl, err) = apply_line_edits(&o, &new);
                            new = nl.unwrap_or_default();
                            edit_err = err;
                        }
                    }
                    if k >= n {
                        bad(&mut p, "hunk", cf.as_deref(), &label, &format!("missing '{}' (or '{}')", NEW_M, LINE_M), i);
                    } else if e >= n {
                        bad(&mut p, "hunk", cf.as_deref(), &label, &format!("missing '{}'", END_M), i);
                    } else if let Some(err) = edit_err {
                        bad(&mut p, "hunk", cf.as_deref(), &label, &err, i);
                        i = e;
                    } else if old.iter().chain(new.iter()).any(|x| in_set(x.trim_end(), &all_markers)) || old.iter().any(|x| in_set(x.trim_end(), END_MS)) {
                        bad(&mut p, "hunk", cf.as_deref(), &label, "a hunk terminator is missing before the next hunk; resend this hunk and the ones after it", i);
                        i = e;
                    } else if cf.as_deref().map_or(true, str::is_empty) {
                        bad(&mut p, "hunk", None, &label, "@HUNK before any @FILE", i);
                        i = e;
                    } else if lines[k].trim_end() == NEW_FROM_M {
                        let find_s = old.join("\n").trim_matches('\n').to_string();
                        let src_ref = new.join("\n").trim().to_string();
                        if src_ref.is_empty() || src_ref.contains('\n') {
                            bad(&mut p, "hunk", cf.as_deref(), &label, "=== NEW FROM === expects one reference line: '<project>:/<path>[#<scope>] [| <first> | <stop>]'", i);
                        } else {
                            push(&mut p, "ops", json!({"type": "hunk", "file": cf, "scope": scope, "label": label, "find": find_s, "replace": "", "new_from": src_ref, "line_edits": false}));
                        }
                        i = e;
                    } else {
                        let find_s = old.join("\n").trim_matches('\n').to_string();
                        let repl_s = if find_s.is_empty() { new.join("\n").trim_end_matches('\n').to_string() } else { new.join("\n").trim_matches('\n').to_string() };
                        push(&mut p, "ops", json!({"type": "hunk", "file": cf, "scope": scope, "label": label, "find": find_s, "replace": repl_s, "line_edits": in_set(lines[k].trim_end(), LINE_MS)}));
                        i = e;
                    }
                }
            }
            "TEXT_REPLACE" => {
                let (target, rest) = arg.split_once('|').unwrap_or((&arg, ""));
                let target = target.trim().to_string();
                let expect = EXPECT_RE.captures(rest).map_or(1, |c| py_int(&c[1]));
                let md = DEPTH_RE.captures(rest).map(|c| py_int(&c[1]));
                let lb = EXPECT_DEPTH_RE.replace_all(rest, "");
                let lb = lb.trim_matches(|c| c == ' ' || c == '|');
                let label = if lb.is_empty() { "Text replace".to_string() } else { lb.to_string() };
                let mut j = i + 1;
                while j < n && lines[j].trim().is_empty() {
                    j += 1;
                }
                if j >= n || !in_set(lines[j].trim_end(), TXT_OLD_MS) {
                    bad(&mut p, "text", Some(&target), &label, &format!("expected '{}' right after @TEXT_REPLACE", TXT_OLD), i);
                } else {
                    let mut k = j + 1;
                    while k < n && !in_set(lines[k].trim_end(), TXT_NEW_MS) {
                        k += 1;
                    }
                    let mut e = k + 1;
                    while e < n && !in_set(lines[e].trim_end(), TXT_END_MS) {
                        e += 1;
                    }
                    let old: Vec<String> = lines[(j + 1).min(n)..k.min(n)].to_vec();
                    let new: Vec<String> = lines[(k + 1).min(n)..e.min(n)].to_vec();
                    if k >= n || e >= n {
                        bad(&mut p, "text", Some(&target), &label, &format!("missing '{}' or '{}'", TXT_NEW, TXT_END), i);
                    } else if old.iter().all(|l| l.trim().is_empty()) {
                        bad(&mut p, "text", Some(&target), &label, "OLD TEXT is empty: copy the exact text to replace from a read", i);
                    } else {
                        push(&mut p, "ops", json!({"type": "text", "file": target, "scope": "TEXT", "label": label, "find": old.join("\n"), "replace": new.join("\n"), "expect": expect, "depth": md}));
                    }
                    i = e;
                }
            }
            "DELETE_FILE" => push(&mut p, "ops", json!({"type": "delete", "file": arg, "scope": "TOP", "label": "Delete file"})),
            "RENAME" => match arg.split_once("->") {
                Some((a, b)) if !a.trim().is_empty() && !b.trim().is_empty() => {
                    push(&mut p, "ops", json!({"type": "rename", "file": a.trim(), "to": b.trim(), "scope": "TOP", "label": format!("Rename to {}", b.trim())}));
                }
                _ => bad(&mut p, "rename", Some(&arg), "Rename file", "expected '@RENAME /old -> /new'", i),
            },
            "NOTE_ADD" => {
                if arg.is_empty() {
                    warn(&mut p, "@NOTE_ADD needs non-empty text".into());
                } else {
                    let (who, text, own) = note_audience(&arg);
                    push(&mut p, "notes", json!({"action": "add", "text": text, "for": who, "own": own}));
                }
            }
            "RULE_EXPAND" | "RULE_DISCARD" => {
                let (rid, why) = arg.split_once('|').unwrap_or((&arg, ""));
                let rid = rid.trim().trim_matches(|c| c == '[' || c == ']' || c == '`').trim();
                let why = why.trim();
                if rid.is_empty() || why.is_empty() {
                    warn(&mut p, format!("expected '@{} <rule id> | <why>': the reason is required, since the rule print shows it", d));
                } else {
                    let action = format!("rule_{}", d.split('_').nth(1).unwrap().to_lowercase());
                    push(&mut p, "notes", json!({"action": action, "id": rid, "why": why}));
                }
            }
            "DESK" => {
                let a = arg.trim();
                // Comment (order): the @DESK lines as they stand, so each request finds the recommendation written for it (recommendation_for)
                let line = if a.starts_with("--run ") { format!("--run {}", a[6..].trim()) } else { a.to_string() };
                push(&mut p, "desk_order", json!(line));
                if a.starts_with("--run ") && !a[6..].trim().is_empty() {
                    push(&mut p, "desk_runs", json!(a[6..].trim()));
                } else if a.split(' ').next() == Some("--take-back") {
                    push(&mut p, "desk_takebacks", json!(a["--take-back".len()..].trim()));
                } else if !a.is_empty() {
                    push(&mut p, "desk_cmds", json!(a));
                } else {
                    p.insert("desk".into(), json!(true));
                }
            }
            "RULE_GO" => {
                let (head, why) = arg.split_once('|').unwrap_or((&arg, ""));
                match RULE_GO_RE.captures(head) {
                    Some(m) if !why.trim().is_empty() => {
                        let nums: Vec<i64> = m[2].split(',').map(str::trim).filter(|x| !x.is_empty()).map(py_int).collect();
                        let id = m[1].trim_matches(|c| c == '[' || c == ']' || c == '`').to_string();
                        push(&mut p, "notes", json!({"action": "rule_go", "id": id, "n": nums[0], "nums": nums, "why": why.trim()}));
                    }
                    _ => warn(&mut p, "expected '@RULE_GO <rule or aspect> <exit number[, ...]> | <why>': the rule or aspect as the rules print names it, one or more exit numbers, and the reason".into()),
                }
            }
            "RULES" => push(&mut p, "notes", json!({"action": "rules"})),
            "NOTE_EDIT" => {
                // Comment (workaround): other directives separate their arguments with '|', so '@NOTE_EDIT N030 | Todo: ...' was written from habit and kept the pipe in the note's text (seen 2026-12-14 in a Gemini chat); a pipe right after the id is dropped
                // Comment (workaround): regex crate has no lookaround; was r"^([NG]\d+)\s*(?:\|(?!\|)\s*)?(\S.*)$", walked by hand: one pipe not followed by another is skipped with the spaces after it, else the text starts right after the id's spaces
                let parsed = NOTE_EDIT_ID.captures(&arg).and_then(|c| {
                    let id = c[1].to_string();
                    let rest = &arg[c.get(0).unwrap().end()..];
                    let after_pipe = rest.strip_prefix('|').filter(|r| !r.starts_with('|')).map(|r| r.trim_start());
                    let text = match after_pipe {
                        Some(t) if t.chars().next().map_or(false, |ch| !ch.is_whitespace()) => t,
                        _ => rest,
                    };
                    if text.chars().next().map_or(false, |ch| !ch.is_whitespace()) { Some((id, text.to_string())) } else { None }
                });
                match parsed {
                    None => warn(&mut p, "expected '@NOTE_EDIT <note-id> <text>'".into()),
                    Some((id, text)) => {
                        let (who, text, own) = note_audience(&text);
                        push(&mut p, "notes", json!({"action": "edit", "id": id.to_uppercase(), "text": text, "for": who, "own": own}));
                    }
                }
            }
            "NOTE_BRIEF" => match NOTE_BRIEF_RE.captures(&arg) {
                None => warn(&mut p, "expected '@NOTE_BRIEF <note-id> | <short text>'".into()),
                Some(b) => push(&mut p, "notes", json!({"action": "brief", "id": b[1].to_uppercase(), "short": b[2].trim()})),
            },
            "NOTE_PIN" => match NOTE_PIN_RE.captures(&arg) {
                None => warn(&mut p, "expected '@NOTE_PIN <note-id> <*, names, all, own, machine or machine current>'".into()),
                Some(b) => push(&mut p, "notes", json!({"action": "pin", "id": b[1].to_uppercase(), "aud": b[2].trim()})),
            },
            "NOTE_REMOVE" => {
                if !NOTE_ID_FULL.is_match(&arg) {
                    warn(&mut p, "expected '@NOTE_REMOVE <note-id>'".into());
                } else {
                    push(&mut p, "notes", json!({"action": "remove", "id": arg.to_uppercase()}));
                }
            }
            "NOTE_LIST" => push(&mut p, "notes", json!({"action": "list", "query": arg})),
            "PROBE" => push(&mut p, "probes", json!(arg)),
            "HELP" => push(&mut p, "helps", json!(arg)),
            "KB" if KB_ADD.is_match(&arg) && lines[i + 1..].iter().any(|l| l.trim_end() == "@END_KB") => {
                // Comment (decision): the owner wants no separate command for adding knowledge (2026-12-08): '@KB add <technology>', the entry and @END_KB is a form of @KB, the command a chat already uses on the library; without @END_KB the line stays a search
                let mut j = i + 1;
                while lines[j].trim_end() != "@END_KB" {
                    j += 1;
                }
                push(&mut p, "kb_adds", json!({"tech": arg.trim()[3..].trim(), "text": lines[i + 1..j].join("\n")}));
                i = j;
            }
            "KB" => push(&mut p, "helps", json!(format!("KB {}", arg))),
            "PLAYBOOK" => push(&mut p, "helps", json!(format!("PLAYBOOK {}", arg))),
            "SESSIONS" => push(&mut p, "helps", json!(format!("SESSIONS {}", arg).trim())),
            "HISTORY" => push(&mut p, "helps", json!(format!("HISTORY {}", arg))),
            "L1_REFRESH" => {
                p.insert("l1_refresh".into(), if arg.is_empty() { json!(true) } else { json!(arg) });
            }
            "MORE" => {
                p.insert("more".into(), if arg.trim().is_empty() { json!(true) } else { json!(arg.trim()) });
            }
            "HANDSHAKE" if !arg.trim().is_empty() => {
                push(&mut p, "handshake_of", json!(arg.trim()));
            }
            "CONTEXT" if arg.trim().split_whitespace().next().is_some_and(|w| w.eq_ignore_ascii_case("held")) => {
                p.insert("context_held".into(), json!(arg.trim()[4..].trim()));
            }
            "HANDSHAKE" | "CONTEXT" | "PING" | "GIT_STATUS" | "SIDE" => {
                p.insert(d.to_lowercase(), json!(true));
            }
            "UNSEND" => push(&mut p, "unsends", json!(if arg.is_empty() { "last" } else { &arg })),
            "MSG_REDIRECT" => {
                p.insert("msg_redirect".into(), json!(arg));
            }
            "MSG_ACK" => push(&mut p, "msg_acks", json!(arg)),
            "WAIT_MSG" => push(&mut p, "wait_msgs", json!(arg)),
            "XREF" => push(&mut p, "xrefs", json!(arg)),
            "LIST_DIR" => push(&mut p, "list_dir", json!(arg)),
            "LIST_RECURSIVE" => push(&mut p, "list_rec", json!(arg)),
            "UNDO" => push(&mut p, "undo", json!(arg)),
            "GIT_INIT" => {
                p.insert("git_init".into(), if arg.is_empty() { json!(true) } else { json!(arg) });
            }
            "PEER" | "ATTACH" | "INSPECT" | "AGENT_ALLOW" => {
                p.insert(d.to_lowercase(), json!(if arg.is_empty() { "list" } else { &arg }));
            }
            "STEWARD" => {
                p.insert("steward".into(), json!(if arg.is_empty() { "status".to_string() } else { arg.to_lowercase() }));
            }
            "TAKEOVER" => {
                p.insert("takeover".into(), json!(arg));
            }
            "RELEASE" => {
                p.insert("release".into(), json!(arg));
            }
            "BORROW" => {
                p.insert("borrow".into(), json!(arg));
            }
            "RECLAIM" => {
                p.insert("reclaim".into(), json!(true));
            }
            "UNCLAIM" => {
                p.insert("unclaim".into(), json!(arg));
            }
            "TEAM" => {
                let mut entry = if arg.is_empty() { "list".to_string() } else { arg.to_string() };
                let verb = arg.split_whitespace().next().unwrap_or("").to_lowercase();
                if verb == "propose" || verb == "approve" {
                    let mut j = i + 1;
                    while j < n && !lines[j].trim().starts_with('@') {
                        j += 1;
                    }
                    let body: Vec<String> = (i + 1..j).map(|k| lines[k].trim().to_string()).filter(|l| !l.is_empty()).collect();
                    if j < n && lines[j].trim() == "@END_TEAM" {
                        for l in body {
                            entry.push('\n');
                            entry.push_str(&l);
                        }
                        i = j;
                    } else if body.iter().any(|l| l.starts_with("new ") || l.starts_with("reuse ")) {
                        warn(&mut p, "[MALFORMED] the member lines of @TEAM need @END_TEAM after them, so they were dropped".to_string());
                    }
                }
                push(&mut p, "team", json!(entry));
            }
            "GROUP" => {
                push(&mut p, "group", json!(if arg.is_empty() { "list" } else { arg.as_ref() }));
            }
            "SAID" => {
                push(&mut p, "saids", json!(arg.clone()));
            }
            "SESSION_NAME" => {
                p.insert("session_name".into(), json!(arg.clone()));
            }
            "ROLE" => {
                let m_on = ROLE_ON.captures(&arg);
                let role = m_on.as_ref().map_or(arg.clone(), |c| c[1].to_string());
                // Comment (decision): only the role's name is lowercased; what a role in its own words delivers and when it ends stays as the chat wrote it
                let role = match role.split_once('|') {
                    Some((name, rest)) => format!("{}|{rest}", name.to_lowercase()),
                    None => role.to_lowercase(),
                };
                p.insert("role".into(), json!(if role.is_empty() { "list".to_string() } else { role }));
                let terr: Vec<String> = m_on.as_ref().map_or(Vec::new(), |c| c[2].split(',').filter(|x| !x.trim().is_empty()).map(|x| x.trim().replace('\\', "/").trim_start_matches('/').to_string()).collect());
                p.insert("territory".into(), json!(terr));
            }
            "DUTY" => {
                p.insert("duty".into(), json!(if arg.trim().is_empty() { "?".to_string() } else { arg.clone() }));
            }
            "CONTRACT" => {
                let v = match CONTRACT_RE.captures(&arg) {
                    Some(c) => {
                        let paths: Vec<String> = c[2].split(',').filter(|x| !x.trim().is_empty()).map(|x| x.trim().replace('\\', "/").trim_start_matches('/').to_string()).collect();
                        json!({"action": "add", "standing": c.get(1).is_some(), "paths": paths, "text": c[3].trim()})
                    }
                    None => json!({"action": "bad"}),
                };
                push(&mut p, "contracts", v);
            }
            "CONTRACT_CLOSE" => push(&mut p, "contracts", json!({"action": "close", "id": arg.to_uppercase()})),
            "CONTRACTS" => push(&mut p, "contracts", json!({"action": "list"})),
            "GIT_FOLD" => {
                let nf = if !arg.is_empty() && arg.chars().all(|c| c.is_ascii_digit()) { py_int(&arg) } else { 0 };
                push(&mut p, "git", json!({"kind": "fold", "n": nf}));
            }
            "GIT_COMPARE" => push(&mut p, "git_compare", json!(arg)),
            "GIT_HOLDER" => push(&mut p, "git_holder", json!(arg.trim())),
            "GIT_RELEASE_LINES" => {
                p.insert("git_release_lines".into(), json!(true));
            }
            "GIT_CONFLICTS" => {
                p.insert("git_conflicts".into(), json!(true));
            }
            "GIT_BRANCH" => {
                let m = GIT_BRANCH_RE.captures(&arg);
                let name = m.as_ref().map_or(String::new(), |c| c[1].to_string());
                let base = m.as_ref().and_then(|c| c.get(2)).map(|x| x.as_str().to_string());
                push(&mut p, "git", json!({"kind": "branch", "name": name, "base": base}));
            }
            "GIT_WORKTREE" => push(&mut p, "git", json!({"kind": "worktree", "args": arg.split_whitespace().collect::<Vec<_>>()})),
            "GIT_TAG" => {
                let (name, msg) = arg.split_once('|').unwrap_or((&arg, ""));
                push(&mut p, "git", json!({"kind": "tag", "name": name.trim(), "msg": msg.trim()}));
            }
            "GIT_PUSH" => push(&mut p, "git", json!({"kind": "push", "what": arg})),
            "GIT_PULL" => {
                let after_run = truthy(&p["runs"]);
                let after_edit = truthy(&p["ops"]);
                let after_commit = p.get("git").and_then(Value::as_array).map_or(false, |a| a.iter().any(|g| g.get("kind").and_then(Value::as_str) == Some("commit")));
                push(&mut p, "git", json!({"kind": "pull", "arg": arg, "after_run": after_run, "after_edit": after_edit, "after_commit": after_commit}));
            }
            "GIT_MERGE" => {
                let after_run = truthy(&p["runs"]);
                let after_edit = truthy(&p["ops"]);
                let after_commit = p.get("git").and_then(Value::as_array).map_or(false, |a| a.iter().any(|g| g.get("kind").and_then(Value::as_str) == Some("commit")));
                push(&mut p, "git", json!({"kind": "merge", "arg": arg, "after_run": after_run, "after_edit": after_edit, "after_commit": after_commit}));
            }
            "GIT_PICK" => {
                let m = GIT_PICK_RE.captures(&arg);
                let commits: Vec<String> = m.as_ref().map_or(Vec::new(), |c| c[1].split_whitespace().map(String::from).collect());
                let branch = m.as_ref().map_or(String::new(), |c| c[2].to_string());
                push(&mut p, "picks", json!({"commits": commits, "branch": branch}));
            }
            "GIT_ACCOUNT" => push(&mut p, "git", json!({"kind": "account", "arg": arg})),
            "GIT_REMOTE" => push(&mut p, "git", json!({"kind": "remote", "args": arg.split_whitespace().collect::<Vec<_>>()})),
            "GIT_COMMIT" => {
                let mut j = i + 1;
                while j < n && lines[j].trim_end() != "@END_GIT_COMMIT" && !lines[j].trim_start().starts_with('@') {
                    j += 1;
                }
                let closed = j < n && lines[j].trim_end() == "@END_GIT_COMMIT";
                let paths: Vec<String> = lines[i + 1..j].iter().filter(|x| !x.trim().is_empty() && !x.starts_with('#')).map(|x| x.trim().to_string()).collect();
                // Comment (invariant): "trailers" is set even when empty: it tells the commit that this parser reads them, which turns the release line rule on (githolder::commit_op_message)
                let (paths, trailers) = crate::engine::r2::githolder::split_commit_lines(&paths);
                if !closed {
                    warn(&mut p, format!("@GIT_COMMIT at payload line {} had no @END_GIT_COMMIT; its path list was closed at the {} -> end every path list with @END_GIT_COMMIT", i + 1, if j < n { "next directive" } else { "end of the script" }));
                }
                if !paths.is_empty() {
                    let (after_run, after_edit) = (truthy(&p["runs"]), truthy(&p["ops"]));
                    push(&mut p, "git", json!({"kind": "commit", "msg": arg, "paths": paths, "trailers": trailers, "after_run": after_run, "after_edit": after_edit}));
                } else {
                    warn(&mut p, format!("@GIT_COMMIT at payload line {} lists no paths; ignored", i + 1));
                }
                i = if closed { j } else { j - 1 };
            }
            "CONFIRM" => {
                // Comment (decision): owner 2026-12-22: manual-chat scripts can append @CONFIRM <reason> ... @END_CONFIRM so the user reads the script output and confirms follow-up actions (e.g. @GIT_PUSH) with y/N in the same run without burning an extra AI turn
                let mut j = i + 1;
                while j < n && lines[j].trim_end() != "@END_CONFIRM" {
                    j += 1;
                }
                let closed = j < n && lines[j].trim_end() == "@END_CONFIRM";
                if !closed {
                    warn(&mut p, format!("@CONFIRM at payload line {} had no @END_CONFIRM -> end every confirmation block with @END_CONFIRM", i + 1));
                }
                let body = lines[i + 1..j].join("\n").trim().to_string();
                if arg.is_empty() {
                    warn(&mut p, format!("@CONFIRM at payload line {} has no reason -> write '@CONFIRM <reason>' so the user can read why before confirming y/N", i + 1));
                } else if body.is_empty() {
                    warn(&mut p, format!("@CONFIRM at payload line {} has no commands before @END_CONFIRM; ignored", i + 1));
                } else {
                    push(&mut p, "confirms", json!({"reason": arg, "body": body}));
                }
                i = if closed { j } else { j - 1 };
            }
            _ => warn(&mut p, format!("unknown directive @{} at payload line {} was ignored -> valid directives: {}", d, i + 1, DIRECTIVES)),
        }
        i += 1;
    }
    if !stray.is_empty() {
        warn(&mut p, format!("{} stray line(s) outside any block (first at payload line {}): a block marker is probably missing -> resend the affected hunks", stray.len(), stray[0]));
    }
    if has_autolinked_url(txt) {
        warn(&mut p, concat!("the payload contains a markdown-autolinked URL ([url](url)), so the chat UI altered the code -> resend with the scheme written as https", "@@", "://").to_string());
    }
    p
}

static ROLE_ON: LazyLock<Regex> = LazyLock::new(|| rx(r"(?is)^(\S+)\s+on\s+(.+)$"));
static CONTRACT_RE: LazyLock<Regex> = LazyLock::new(|| rx(r"(?is)^(standing\s+)?(.+?)\s*\|\s*(.+)$"));
static GIT_BRANCH_RE: LazyLock<Regex> = LazyLock::new(|| rx(r"^(\S+)(?:\s+from\s+(\S+))?\s*$"));
static GIT_PICK_RE: LazyLock<Regex> = LazyLock::new(|| rx(r"^(.+?)\s+onto\s+(\S+)\s*$"));
static AUTOLINK_HEAD: LazyLock<Regex> = LazyLock::new(|| rx(r"^\[(\w+://[^\]\s]+)\]\("));

// Comment (workaround): regex crate has no backreferences; was re.search(r"\[(\w+://[^\]\s]+)\]\(\1\)", txt), tried at every '[' as re.search does
fn has_autolinked_url(txt: &str) -> bool {
    txt.match_indices('[').any(|(pos, _)| {
        let rest = &txt[pos..];
        AUTOLINK_HEAD.captures(rest).map_or(false, |c| rest[c.get(0).unwrap().end()..].starts_with(&format!("{})", &c[1])))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> String {
        [
            "@SCRIPT [CRG-12: do things]",
            "@SESSION my sess! | aim here | tags: rust, python",
            "@SCOPE a | /x.rs",
            "@FILE /src/a.py",
            "@HUNK f | change",
            "=== OLD ===",
            "    a = 1",
            "=== NEW ===",
            "    a = 2",
            "=== END ===",
            "@HUNK g",
            "=== OLD ===",
            "x",
            "y",
            "=== LINE EDITS ===",
            "1: X",
            "2-",
            "=== END ===",
            "@TEXT_REPLACE /b.txt | expect 2 | depth 1 | lbl",
            "=== OLD ===",
            "foo",
            "=== NEW ===",
            "bar",
            "=== END ===",
            "@NEW_FILE /n.txt",
            "hello",
            "@END_NEW_FILE",
            "@NEW_FILE /c.txt from /d.txt | start | stop",
            "@RENAME /a -> /b",
            "@RENAME bad",
            "@RUN --timeout 9000 cargo test",
            "@TREE /docs/trees/t.txt | TOP | 2",
            "@TREE check /docs/trees/t.txt",
            "@TREE sync /src/a.py | prune",
            "@INIT_DEBUG Login loop!",
            "@PART 3/2",
            "@NOTE_PIN n1 own",
            "@NOTE_REMOVE nope",
            "@RULE_GO task-stage 1, 3 | why",
            "@RULE_EXPAND [R-x] | because",
            "@DESK --run cmd.exe /c x",
            "@DESK --recommend c | ok",
            "@KB add rust",
            "## id",
            "@END_KB",
            "@KB tags",
            "@ROLE BA on docs/, \\specs\\",
            "@CONTRACT standing a/*, b | text",
            "@GIT_BRANCH feat from main",
            "@GIT_PICK abc def onto main",
            "@GIT_FOLD 2",
            "@GIT_COMMIT feat(x): y",
            "/a.rs",
            "# skipped",
            "@END_GIT_COMMIT",
            "@GIT_COMMIT fix: open",
            "/b.rs",
            "@MESSAGE lead | hi | wait none",
            "@SESSION_END w1 | discard",
            "@SESSION_END",
            "@BOGUS",
            "stray text",
            "see [https://x.y](https://x.y)",
            "@HUNK lost",
        ]
        .join("\n")
    }

    #[test]
    fn prefetch_block() {
        let empty = |p: &Map<String, Value>, k: &str| p.get(k).and_then(|v| v.as_array()).map(|a| a.is_empty()).unwrap_or(true);
        let malformed = |p: &Map<String, Value>| p.get("warnings").and_then(|v| v.as_array()).map(|a| a.iter().any(|w| w.as_str().unwrap_or("").contains("[MALFORMED] @PREFETCH"))).unwrap_or(false);
        let p = parse_payload("@SCRIPT [P: x]\n@PREFETCH w1\n@PROBE /a.rs | TOC\n\n  @GREP foo | in src\n@GIT_STATUS\n@END_PREFETCH\n@GREP bar");
        assert_eq!(p["prefetch"], json!([{"session": "w1", "lines": ["@PROBE /a.rs | TOC", "@GREP foo | in src", "@GIT_STATUS"]}]));
        assert_eq!(p["greps"], json!(["bar"]));
        assert!(empty(&p, "probes") && !malformed(&p));
        let bare = parse_payload("@PREFETCH\n@XREF f\n@END_PREFETCH");
        assert_eq!(bare["prefetch"], json!([{"session": "", "lines": ["@XREF f"]}]));
        let bad = parse_payload("@PREFETCH\n@PROBE /a.rs | TOC\n@RUN rm -rf x\n@END_PREFETCH\n@GREP after");
        assert_eq!(bad["prefetch"], json!([{"session": "", "lines": ["@PROBE /a.rs | TOC"]}]), "only the line that is not read-only is left out");
        assert!(empty(&bad, "runs") && empty(&bad, "probes") && !malformed(&bad));
        assert!(bad["warnings"].as_array().is_some_and(|a| a.iter().any(|w| w.as_str().is_some_and(|s| s.contains("[PREFETCH LINE DROPPED]") && s.contains("'@RUN rm -rf x'")))), "{:?}", bad.get("warnings"));
        assert_eq!(bad["greps"], json!(["after"]));
        let all_bad = parse_payload("@PREFETCH w1\n@RUN rm -rf x\n@END_PREFETCH");
        assert!(all_bad.get("prefetch").is_none(), "a block whose every line was dropped is not a choice of no reads");
        assert_eq!(parse_payload("@PREFETCH w1\n@END_PREFETCH")["prefetch"], json!([{"session": "w1", "lines": []}]), "an empty block still is");
        let open = parse_payload("@PREFETCH\n@PROBE /a.rs | TOC");
        assert!(open.get("prefetch").is_none() && empty(&open, "probes") && malformed(&open));
    }

    #[test]
    fn a_commit_blocks_trailers_are_not_paths() {
        let p = parse_payload("@SESSION s | t\n@GIT_COMMIT fix(x): y\n/a.rs\nRelease-Note: x works again\nserves: N058\n/b.rs\n@END_GIT_COMMIT\n@GIT_COMMIT test: z\n/c.rs\n@END_GIT_COMMIT\n");
        let g = p["git"].as_array().unwrap();
        assert_eq!(g[0]["paths"], json!(["/a.rs", "/b.rs"]));
        assert_eq!(g[0]["trailers"], json!([["Release-Note", "x works again"], ["Serves", "N058"]]));
        assert_eq!(g[1]["trailers"], json!([]), "no trailers is an empty list, so the release check still runs");
        let only = parse_payload("@GIT_COMMIT fix: q\nRelease-Note: q\n@END_GIT_COMMIT\n");
        assert!(only["git"].as_array().map_or(true, |a| a.is_empty()) && only["warnings"].to_string().contains("lists no paths"), "a block of trailers alone names no file: {only:?}");
    }

    #[test]
    fn parse_confirm_block_preserves_nested_directives_and_warns_when_invalid() {
        let txt = [
            "@SCRIPT [CRG: test confirm]",
            "@CONFIRM Push verified fix to origin/main",
            "@GIT_COMMIT fix(x): test",
            "/a.rs",
            "@END_GIT_COMMIT",
            "@GIT_PUSH",
            "@END_CONFIRM",
        ]
        .join("\n");
        let p = parse_payload(&txt);
        assert!(p["warnings"].as_array().unwrap().is_empty(), "unexpected warnings: {:?}", p["warnings"]);
        let cs = p["confirms"].as_array().expect("confirms array");
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0]["reason"], "Push verified fix to origin/main");
        assert!(cs[0]["body"].as_str().unwrap().contains("@GIT_COMMIT fix(x): test"));
        assert!(cs[0]["body"].as_str().unwrap().contains("@GIT_PUSH"));

        let bad = parse_payload("@CONFIRM\n@GIT_PUSH\n@END_CONFIRM");
        assert!(bad.get("confirms").is_none());
        assert!(bad["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap_or("").contains("has no reason")));
    }

    #[test]
    fn parse_matches_python() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let script = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\nP = h.parse_payload(sys.stdin.read())\nP['seen'] = sorted(P['seen'])\nprint(json.dumps(P))", root);
        let Ok(mut child) = std::process::Command::new("python3").arg("-c").arg(&script).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn() else { return };
        use std::io::Write as _;
        child.stdin.take().unwrap().write_all(sample().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let mut got = Value::Object(parse_payload(&sample()));
        if let Some(Value::Array(a)) = got.get_mut("seen") {
            a.sort_by(|x, y| x.as_str().cmp(&y.as_str()));
        }
        // Comment (decision): harness.py is frozen (N035); @GIT_COMPARE, @GIT_CONFLICTS, and @TEAM exist in Rust only, so verify those additions explicitly and normalize them before checking parity against Python.
        assert_eq!(got.get("git_compare"), Some(&json!([])));
        assert_eq!(got.get("git_conflicts"), Some(&json!(false)));
        assert_eq!(got.get("team"), None);
        assert!(got["desk_order"].is_array(), "the @DESK lines in their order, in Rust only");
        if let Some(m) = got.as_object_mut() {
            m.remove("desk_order");
            m.remove("git_compare");
            m.remove("git_conflicts");
            // Comment (decision): a commit op's "trailers" exist in Rust only (PM-496); each is a list, then dropped for the comparison
            for op in m.get_mut("git").and_then(Value::as_array_mut).into_iter().flatten() {
                if let Some(o) = op.as_object_mut().filter(|o| o.get("kind") == Some(&json!("commit"))) {
                    assert!(o.remove("trailers").is_some_and(|t| t.is_array()));
                }
            }
            if let Some(Value::Array(ws)) = m.get_mut("warnings") {
                for w in ws.iter_mut() {
                    if let Value::String(s) = w {
                        *s = s.replace(" @GIT_COMPARE @GIT_CONFLICTS", "").replace(" @GIT_RELEASE_LINES", "").replace(" @GIT_HOLDER", "").replace(" @TEAM", "").replace(" @GROUP", "").replace(" @DUTY", "").replace(" @RELEASE", "").replace(" @MSG_REDIRECT", "").replace(" @PREFETCH", "").replace(" @CONFIRM", "").replace(" @SESSION_NAME", "").replace(" @SAID", "");
                    }
                }
            }
        }
        for (k, v) in want.as_object().unwrap() {
            assert_eq!(got.get(k), Some(v), "key {}", k);
        }
        assert_eq!(got.as_object().unwrap().len(), want.as_object().unwrap().len());
    }
}
