// /llm_harness/rust/crates/harness-core/src/engine/r2/scopes.rs
// harness.py 8546-8760: the footer entry points, scope patterns and entries, the project-memory auto-commit, and who owns a change.

use super::pyutil::*;
use super::sessions::*;
use super::stubs::*;
use super::deskproxy::*;
use super::events::*;
use super::guard::*;
use super::treepage::*;
use super::unfinished::*;
use super::{CURRENT_PART, CURRENT_SESSION, SESSIONS_SHOWN};
use crate::engine::common::*;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::Ordering;

/// A run that ends early still shows its chat what a normal run ends with.
pub fn show_state_if_missing() -> Result<(), String> {
    let cur = CURRENT_SESSION.lock().unwrap().clone();
    let Some(cur) = cur.filter(|c| !c.is_empty()) else { return Ok(()) };
    if SESSIONS_SHOWN.load(Ordering::SeqCst) {
        return Ok(());
    }
    check_waiting(&cur, false)?;
    announce_scope_changes(&cur, false)?;
    print_sessions(Some(&cur), false);
    Ok(())
}

/// Name the script's session (and part) for the footer before anything can end the run.
pub fn name_session(p: &Value) {
    *CURRENT_SESSION.lock().unwrap() = vget(p, "session").as_str().map(String::from);
    *CURRENT_PART.lock().unwrap() = crate::engine::r1::refs::part_text(vget(p, "part"));
}

pub fn print_footer(state: &Value) -> Result<Value, String> {
    // Comment (decision): every early exit ends with print_footer, while a normal run prints the session state before it; the flag set by print_sessions keeps a normal run from printing it twice
    show_state_if_missing()?;
    *_FOOTER_GIT.lock().unwrap() = Some(Default::default());
    hold_reads(true);
    print_footer_body(Some(state));
    cases_auto_open(state);
    print_unfinished_report();
    print_wait_tail();
    print_auto_line(state);
    print_context_ledger();
    glossary_commit();
    hold_reads(false);
    *_FOOTER_GIT.lock().unwrap() = None;
    finish_session_tree();
    Ok(Value::Null)
}

pub fn events_path() -> String {
    join(&[&g(&HARNESS_DIR), "scope_events.json"])
}

pub fn grants_path() -> String {
    join(&[&g(&HARNESS_DIR), "grants.json"])
}

fn norm_pat(pattern: &str) -> String {
    pattern.trim().replace('\\', "/").trim_start_matches('/').to_string()
}

/// True when a workspace path falls under a scope pattern: a plain folder or file, or a glob with * ? and **.
pub fn path_in(path: &str, pattern: &str) -> bool {
    let p = norm_pat(pattern);
    if p.is_empty() {
        return false;
    }
    if !p.contains(['*', '?', '[']) {
        let p = p.trim_end_matches('/');
        return path == p || path.starts_with(&format!("{p}/"));
    }
    let rx = regex::escape(&p).replace(r"\*\*", ".*").replace(r"\*", "[^/]*").replace(r"\?", "[^/]");
    regex::Regex::new(&format!("^(?:{rx})$")).map(|r| r.is_match(path)).unwrap_or(false)
}

/// The fixed folder or file part of a scope pattern, before any wildcard ('' means the whole workspace).
pub fn literal_base(pattern: &str) -> String {
    let p = norm_pat(pattern);
    let cut = [p.find('*'), p.find('?'), p.find('[')].into_iter().flatten().min().unwrap_or(p.len());
    if cut == p.len() {
        return p.trim_end_matches('/').to_string();
    }
    let head = &p[..cut];
    match head.rfind('/') {
        Some(i) => head[..i].to_string(),
        None => String::new(),
    }
}

/// A scope entry -> (path pattern, definition or '', depth or None): 'src/**', 'src depth 2' or 'src/a.py#Class.method'.
pub fn scope_item(item: &str) -> (String, String, Option<i64>) {
    let mut s = item.trim().to_string();
    let re = regex::Regex::new(r"\s+depth\s+(\d+)$").unwrap();
    let mut depth = None;
    if let Some(c) = re.captures(&s) {
        depth = c[1].parse().ok();
        let start = c.get(0).unwrap().start();
        s.truncate(start);
    }
    let (pat, sym) = match s.find('#') {
        Some(i) => (s[..i].to_string(), s[i + 1..].to_string()),
        None => (s.clone(), String::new()),
    };
    (norm_pat(&pat), sym.trim().to_string(), depth)
}

/// True when a scope entry covers this file (a definition entry covers the file that holds it).
pub fn scope_path_covers(path: &str, item: &str) -> bool {
    let (pat, _, depth) = scope_item(item);
    path_in(path, &pat) && within_depth(path, &literal_base(&pat), depth.map(|d| d as usize))
}

fn file_lines(path: &str) -> Vec<String> {
    decode_bytes(&read_bytes(path).unwrap_or_default()).0.split('\n').map(String::from).collect()
}

/// Whether a file change lands inside one definition of that file; unplaceable changes count as touching it.
pub fn touches_symbol(path: &str, sym: &str, op: Option<&Value>) -> bool {
    let Some(op) = op.filter(|o| truthy(o)) else { return true };
    let typ = vtext(vget(op, "type"));
    if !(typ == "hunk" || typ == "text_file") || !isfile(path) {
        return true;
    }
    let lines = file_lines(path);
    let (lo, hi, note) = resolve_scope(path, &lines, Some(sym));
    if note.is_some() {
        return false;
    }
    let find = vtext(vget(op, "find"));
    if typ == "text_file" {
        let a = py_int(vget(op, "lo")).max(0) as usize;
        let b = (py_int(vget(op, "hi")).max(0) as usize).min(lines.len());
        return crate::engine::r1::execute::text_hits(&lines, a, b, &find).iter().any(|(i, _)| *i < hi && i + find.split('\n').count() > lo);
    }
    let old: Vec<String> = find.split('\n').map(|x| x.trim_end().to_string()).collect();
    if !old.iter().any(|x| !x.is_empty()) {
        return hi as i64 >= lines.len() as i64 - 1;
    }
    let mut starts = vec![];
    if lines.len() >= old.len() {
        for i in 0..=lines.len() - old.len() {
            if lines[i..i + old.len()].iter().map(|x| x.trim_end()).eq(old.iter().map(|x| x.as_str())) {
                starts.push(i);
            }
        }
    }
    if starts.len() != 1 {
        return true;
    }
    starts[0] < hi && starts[0] + old.len() > lo
}

/// (start, end) lines of a definition or # Stage anchor in a file, or None when it cannot be found.
pub fn sym_range(path: &str, sym: &str) -> Option<(usize, usize)> {
    if !isfile(path) {
        return None;
    }
    let lines = file_lines(path);
    let (lo, hi, note) = resolve_scope(path, &lines, Some(sym));
    if note.is_some() { None } else { Some((lo, hi)) }
}

/// In a git project, commit the harness's project memory (goal, notes, verdicts, git policy) after a script changed it.
/// Default shared project-wide files that should not sit uncommitted in one session's whole-file scope.
/// Projects can override this list via `shared_files` in `.llm_harness/git.json`.
pub const DEFAULT_SHARED_FILES: &[&str] = &["CHANGELOG.md", "docs/backlog.md", "docs/trees/tree_*.txt", "rust/Cargo.lock"];

/// Resolve shared-file patterns from a git policy JSON object, falling back to `DEFAULT_SHARED_FILES`.
pub fn shared_file_patterns_from(policy: &Value) -> Vec<String> {
    if let Some(arr) = policy.get("shared_files").and_then(Value::as_array) {
        let pats: Vec<String> = arr.iter().filter_map(|v| v.as_str()).map(|s| norm_pat(s)).filter(|s| !s.is_empty()).collect();
        if !pats.is_empty() {
            return pats;
        }
    }
    DEFAULT_SHARED_FILES.iter().map(|s| (*s).to_string()).collect()
}

/// True when `rel` matches any pattern in `patterns`.
pub fn is_shared_file_with(rel: &str, patterns: &[String]) -> bool {
    let norm = norm_pat(rel);
    !norm.is_empty() && patterns.iter().any(|pat| path_in(&norm, pat))
}

/// True when `rel` matches this project's shared-file list (`.llm_harness/git.json` `shared_files` or defaults).
pub fn is_shared_file(rel: &str) -> bool {
    is_shared_file_with(rel, &shared_file_patterns_from(&git_policy()))
}

/// The changed shared files whose uncommitted edits would conflict with what the upstream did to them.
fn shared_clashes(changed: &[String]) -> Vec<String> {
    let Some(st) = crate::engine::r1::footer_git::upstream_status() else { return vec![] };
    let incoming: Vec<String> = vget(&st, "files").as_array().map(|a| a.iter().map(vstr).collect()).unwrap_or_default();
    if !changed.iter().any(|c| incoming.contains(c)) {
        return vec![];
    }
    // Comment (constraint): stash create only writes a commit of the working tree, so the trial merge sees the edits (and uses the merge drivers) while no branch, index or stash entry changes
    let trial = run_git(&["stash", "create"]).1.trim().to_string();
    if trial.is_empty() {
        return vec![];
    }
    let (rc, out, _) = run_git(&["merge-tree", "--write-tree", "--name-only", &trial, &vstr(vget(&st, "up"))]);
    if rc != 1 {
        return vec![];
    }
    let hit: Vec<&str> = out.lines().skip(1).map(str::trim).take_while(|l| !l.is_empty()).collect();
    changed.iter().filter(|c| hit.contains(&c.as_str())).cloned().collect()
}

/// Auto-commit shared project-wide files edited cleanly by this script and drop bare claims on them so other sessions are unblocked.
pub fn auto_commit_shared(p: &Value, ops_ok: bool) {
    if g(&MODE) != "git" || !ops_ok {
        return;
    }
    let pats = shared_file_patterns_from(&git_policy());
    let mut touched: Vec<String> = Vec::new();
    for op in vget(p, "ops").as_array().cloned().unwrap_or_default() {
        for key in ["path", "file", "to"] {
            let rel = norm_pat(&vtext(vget(&op, key)));
            if !rel.is_empty() && is_shared_file_with(&rel, &pats) && !touched.contains(&rel) {
                touched.push(rel);
            }
        }
    }
    if touched.is_empty() {
        return;
    }
    let mut st_args: Vec<&str> = vec!["status", "--porcelain", "--"];
    st_args.extend(touched.iter().map(|s| s.as_str()));
    let (_, out, _) = run_git(&st_args);
    let changed: Vec<String> = splitlines(&out).into_iter().filter(|l| !l.trim().is_empty()).map(|l| norm_pat(l.get(3..).unwrap_or("").trim().trim_matches('"'))).filter(|c| !c.is_empty()).collect();
    if changed.is_empty() {
        return;
    }
    let blockers = git_blockers();
    let branch = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1;
    let protected: Vec<String> = vget(&git_policy(), "protected").as_array().map(|a| a.iter().map(vstr).collect()).unwrap_or_default();
    if !blockers.is_empty() || branch == "HEAD" || protected.contains(&branch) {
        return;
    }
    let clash = shared_clashes(&changed);
    if !clash.is_empty() {
        println!("\n  [SHARED CLASH] {} not committed: GitHub changed the same lines, so merging would conflict -> take this script's edit there back with @UNDO, and make it again after the user's review and a @GIT_PULL", clash.iter().map(|c| format!("/{c}")).collect::<Vec<_>>().join(", "));
        return;
    }
    let msg = format!("chore(shared): update {}", changed.iter().map(|c| basename(c).to_string()).collect::<Vec<_>>().join(", "));
    let cur = CURRENT_SESSION.lock().unwrap().clone();
    let (rc, sha) = if desk_proxy_ready(cur.as_deref()) {
        let res = desk_proxy_call(cur.as_deref(), &json!({"kind": "git_commit", "msg": msg, "paths": changed, "add_all": false}), 60.0).unwrap_or(Value::Null);
        let ok = truthy(&res) && truthy(vget(&res, "ok")) && py_int(vget(&res, "rc")) == 0;
        let s = vtext(vget(&res, "sha"));
        (if ok { 0 } else { 1 }, if s.is_empty() { run_git(&["rev-parse", "--short", "HEAD"]).1 } else { s })
    } else {
        let mut add: Vec<&str> = vec!["add", "--"];
        add.extend(changed.iter().map(|s| s.as_str()));
        run_git(&add);
        let mut c: Vec<&str> = vec!["commit", "-m", &msg, "--"];
        c.extend(changed.iter().map(|s| s.as_str()));
        let (r, _, _) = run_git(&c);
        (r, run_git(&["rev-parse", "--short", "HEAD"]).1)
    };
    if rc == 0 {
        println!("\n  [SHARED COMMITTED] {sha} {msg}");
        if let Some(me) = cur.filter(|s| !s.is_empty()) {
            if let Ok(_lock) = crate::engine::state_lock("auto_commit_shared") {
                let sp = sessions_path();
                let mut reg = load_json(Path::new(&sp), json!({}));
                if let Some(paths) = reg.get_mut(&me).and_then(|r| r.get_mut("scope")).and_then(|s| s.get_mut("paths")).and_then(Value::as_array_mut) {
                    let before = paths.len();
                    paths.retain(|item| {
                        let s = vstr(item);
                        let (base, sym, _) = scope_item(&s);
                        !(sym.is_empty() && changed.iter().any(|c| norm_pat(&base) == *c))
                    });
                    if paths.len() != before {
                        let _ = save_json(Path::new(&sp), &reg);
                    }
                }
            }
        }
    }
}

pub fn auto_commit_memory(p: &Value) {
    if !g(&INSPECT_DIR).is_empty() || g(&CLONE_ROLE) == "user" {
        return;
    }
    if g(&MODE) != "git" {
        return;
    }
    let wnd = g(&WORKSPACE_NOTES_DIR);
    let mut present: Vec<String> = ["goal.md", "notes.md", "verdicts.json", "tokens.json", "git.json", "tree_hashes.json", "contracts.json"]
        .iter()
        .map(|f| join(&[&wnd, f]).replace('\\', "/"))
        .filter(|n| isfile(n))
        .collect();
    let sdir = portable_sessions_dir().replace('\\', "/");
    if isdir(&sdir) || !run_git(&["ls-files", "--", &sdir]).1.trim().is_empty() {
        present.push(sdir);
    }
    if present.is_empty() {
        return;
    }
    let mut args: Vec<&str> = vec!["status", "--porcelain", "--"];
    args.extend(present.iter().map(|s| s.as_str()));
    let (_, out, _) = run_git(&args);
    let changed: Vec<String> = splitlines(&out).into_iter().filter(|l| !l.trim().is_empty()).map(|l| l.get(3..).unwrap_or("").trim().trim_matches('"').to_string()).collect();
    let t = |k: &str| truthy(vget(p, k));
    let touched = t("notes") || t("goal") || t("verdicts") || t("campaigns") || t("contracts") || t("unclaimed_now") || t("session_end") || t("portable_session_changed") || t("splits") || t("work_mode");
    // Comment (decision): the token counts change on every paste, so they are committed only along with other memory changes or when a session ends; a commit after every script buried the history in chore commits
    if !changed.is_empty() && changed.iter().all(|c| basename(c) == "tokens.json") && !t("session_end") {
        return;
    }
    if changed.is_empty() {
        let hidden: Vec<&String> = present.iter().filter(|n| touched && run_git(&["check-ignore", "-q", "--", n]).0 == 0).collect();
        if !hidden.is_empty() {
            println!("\n  [MEMORY] {} is ignored by .gitignore, so it cannot travel with the project; add a '!{}' line after '.llm_harness/*'", hidden.iter().map(|n| format!("/{n}")).collect::<Vec<_>>().join(", "), hidden[0]);
        }
        return;
    }
    let blockers = git_blockers();
    let branch = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1;
    let protected: Vec<String> = vget(&git_policy(), "protected").as_array().map(|a| a.iter().map(vstr).collect()).unwrap_or_default();
    let why = if !blockers.is_empty() {
        format!("an unfinished git operation ({})", blockers.join(", "))
    } else if branch == "HEAD" {
        "HEAD is detached".to_string()
    } else if protected.contains(&branch) {
        format!("{branch} is a protected branch; they go with your next commit on a feature branch")
    } else {
        String::new()
    };
    let slashed = changed.iter().map(|c| format!("/{c}")).collect::<Vec<_>>().join(", ");
    if !why.is_empty() {
        println!("\n  [MEMORY] {slashed} changed but was not committed: {why}");
        return;
    }
    // Comment (constraint): git status names a new folder with a slash at its end, whose basename is empty
    let msg = format!("chore(harness): update project memory ({})", changed.iter().map(|c| basename(c.trim_end_matches('/')).to_string()).collect::<Vec<_>>().join(", "));
    let cur = CURRENT_SESSION.lock().unwrap().clone();
    let (rc, out, err, sha);
    if desk_proxy_ready(cur.as_deref()) {
        let res = desk_proxy_call(cur.as_deref(), &json!({"kind": "git_commit", "msg": msg, "paths": changed, "add_all": false}), 60.0).unwrap_or(Value::Null);
        rc = if truthy(&res) && truthy(vget(&res, "ok")) { py_int(vget(&res, "rc")) } else { 1 };
        out = vtext(vget(&res, "out"));
        err = { let e = vtext(vget(&res, "err")); if e.is_empty() { "desk proxy unavailable".to_string() } else { e } };
        sha = { let s = vtext(vget(&res, "sha")); if s.is_empty() { run_git(&["rev-parse", "--short", "HEAD"]).1 } else { s } };
    } else {
        let mut add: Vec<&str> = vec!["add", "--"];
        add.extend(changed.iter().map(|s| s.as_str()));
        run_git(&add);
        let mut c: Vec<&str> = vec!["commit", "-m", &msg, "--"];
        c.extend(changed.iter().map(|s| s.as_str()));
        let r = run_git(&c);
        rc = r.0 as i64;
        out = r.1;
        err = r.2;
        sha = run_git(&["rev-parse", "--short", "HEAD"]).1;
    }
    if rc != 0 {
        println!("\n  [MEMORY] commit failed: {}. The files stay uncommitted.", if err.is_empty() { &out } else { &err });
    } else {
        println!("\n  [MEMORY COMMITTED] {sha} {msg}");
    }
}

/// True for a scope entry that holds a space, names nothing known, and reads as several paths run together (a.py b.py).
pub fn spaced_entry_problem(entry: &str) -> bool {
    if !entry.contains(char::is_whitespace) || !py_glob(entry).is_empty() {
        return false;
    }
    let ext = regex::Regex::new(r"\.\w+$").unwrap();
    if !entry.split_whitespace().all(|t| t.contains('/') || ext.is_match(t)) {
        return false;
    }
    !(g(&MODE) == "git" && !run_git(&["ls-files", "--cached", "--", entry]).1.trim().is_empty())
}

/// Entry pairs that can claim the same code: nesting fixed parts, except two definitions of one file, which overlap only when one contains the other.
pub fn scope_overlap(paths_a: &[String], paths_b: &[String]) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut files: Option<Vec<String>> = None;
    for x in paths_a {
        for y in paths_b {
            let ((px, sx, dx), (py, sy, dy)) = (scope_item(x), scope_item(y));
            if !sx.is_empty() && !sy.is_empty() && px == py {
                match (sym_range(&px, &sx), sym_range(&py, &sy)) {
                    (Some(rx), Some(ry)) => {
                        if rx.0 < ry.1 && ry.0 < rx.1 {
                            out.push((x.clone(), y.clone()));
                        }
                    }
                    _ => {
                        if sx == sy || sx.starts_with(&format!("{sy}.")) || sy.starts_with(&format!("{sx}.")) {
                            out.push((x.clone(), y.clone()));
                        }
                    }
                }
                continue;
            }
            let (wx, wy) = (px.contains(['*', '?', '[']), py.contains(['*', '?', '[']));
            if wx || wy {
                // Comment (decision): a glob can only collide with files it really matches; comparing fixed prefixes alone made '/why*.txt' "overlap" every file in the workspace, and 'docs/*.md' a .txt below docs/
                let fs = files.get_or_insert_with(|| repo_files("."));
                let (gp, cp) = if wx { (&px, &py) } else { (&py, &px) };
                let hit = if wx && wy {
                    fs.iter().any(|f| path_in(f, &px) && path_in(f, &py))
                } else {
                    path_in(cp, gp) || fs.iter().any(|f| path_in(f, gp) && path_in(f, cp))
                };
                if hit {
                    out.push((x.clone(), y.clone()));
                }
                continue;
            }
            let (a, b) = (literal_base(&px), literal_base(&py));
            if a.is_empty() || b.is_empty() || a == b || a.starts_with(&format!("{b}/")) || b.starts_with(&format!("{a}/")) {
                if (dy.is_some() && a.starts_with(&format!("{b}/")) && !within_depth(&a, &b, dy.map(|d| d as usize))) || (dx.is_some() && b.starts_with(&format!("{a}/")) && !within_depth(&b, &a, dx.map(|d| d as usize))) {
                    continue;
                }
                out.push((x.clone(), y.clone()));
            }
        }
    }
    out
}

pub fn granted(session: Option<&str>, path: &str) -> bool {
    let gr = load_json(Path::new(&grants_path()), json!({}));
    vget(&gr, session.unwrap_or("")).as_array().map(|a| a.iter().any(|g| path_in(path, &vstr(g)))).unwrap_or(false)
}

pub const SCOPE_LAPSE_S: f64 = 2.0 * 3600.0;

/// Why session name's write scope no longer protects anything, so another session's @SCOPE may take it, or None.
pub fn scope_lapsed(name: &str, rec: &Value) -> Option<String> {
    // Comment (decision): owner 2026-12-15: a chat that released msg-visibility (@UNCLAIM) was refused by its own claim when it went on under another session name; a claim the same chat released, with nothing left uncommitted, lapses at once
    // Comment (constraint): a script the desk runs as the user has no host session id of its own, so the chat is also known from the record of the session it runs under
    let cur = CURRENT_SESSION.lock().unwrap().clone().filter(|c| !c.is_empty());
    let mut mine: Vec<String> = vec![host_session_id()];
    if let Some(c) = &cur {
        mine.push(vtext(vget(vget(&load_json(Path::new(&sessions_path()), json!({})), c), "host_session_id")));
    }
    mine.retain(|m| !m.is_empty());
    let hsid = vget(rec, "host_session_id").as_str().map(String::from);
    if truthy(vget(rec, "unclaimed")) && hsid.map(|h| mine.contains(&h)).unwrap_or(false) && own_uncommitted(name).is_empty() {
        return Some("released by this same chat, with nothing uncommitted".into());
    }
    let last = py_float(vget(rec, "last_active"));
    if g(&MODE) != "git" || last == 0.0 || now() - last < SCOPE_LAPSE_S {
        return None;
    }
    if ["inherited", "waiting", "waiting_msg", "delegated", "borrowed", "lent"].iter().any(|k| truthy(vget(rec, k))) {
        return None;
    }
    if !own_uncommitted(name).is_empty() {
        return None;
    }
    Some(format!("last active {} with nothing uncommitted", ago_text(last)))
}

/// (name, scope) of another session whose scope covers this change, unless the user granted this session that path.
pub fn scope_owner(path: &str, me: Option<&str>, op: Option<&Value>) -> (Option<String>, Option<Value>) {
    let reg = load_json(Path::new(&sessions_path()), json!({}));
    if let Some(o) = reg.as_object() {
        for (name, rec) in o {
            let sc = vget(rec, "scope");
            if Some(name.as_str()) == me || !truthy(sc) || granted(me, path) {
                continue;
            }
            for item in vget(sc, "paths").as_array().cloned().unwrap_or_default() {
                let item = vstr(&item);
                if scope_path_covers(path, &item) {
                    let sym = scope_item(&item).1;
                    if sym.is_empty() || touches_symbol(path, &sym, op) {
                        let mut s = sc.clone();
                        s["owned"] = json!(item);
                        return (Some(name.clone()), Some(s));
                    }
                }
            }
        }
    }
    (None, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        assert!(path_in("src/a.rs", "/src"));
        assert!(path_in("src/a.rs", "src/"));
        assert!(!path_in("srcx/a.rs", "src"));
        assert!(path_in("src/x/a.rs", "src/**"));
        assert!(path_in("src/a.rs", "src/*.rs"));
        assert!(!path_in("src/x/a.rs", "src/*.rs"));
        assert!(path_in("a.b", "a?b"));
        assert!(!path_in("anything", ""));
        assert_eq!(literal_base("src/x/*.rs"), "src/x");
        assert_eq!(literal_base("*.rs"), "");
        assert_eq!(literal_base("/docs/"), "docs");
        assert_eq!(scope_item(" /src/a.py#C.m "), ("src/a.py".into(), "C.m".into(), None));
        assert_eq!(scope_item("src depth 2"), ("src".into(), "".into(), Some(2)));
    }

    #[test]
    fn shared_file_matching_and_override() {
        let def = shared_file_patterns_from(&json!({}));
        assert!(is_shared_file_with("/CHANGELOG.md", &def));
        assert!(is_shared_file_with("docs/trees/tree_master.txt", &def));
        assert!(is_shared_file_with("docs/backlog.md", &def));
        assert!(is_shared_file_with("rust/Cargo.lock", &def));
        assert!(!is_shared_file_with("rust/crates/harness-core/src/lib.rs", &def));

        let custom = shared_file_patterns_from(&json!({"shared_files": ["NOTES.md", "docs/shared/*.md"]}));
        assert!(is_shared_file_with("NOTES.md", &custom));
        assert!(is_shared_file_with("docs/shared/a.md", &custom));
        assert!(!is_shared_file_with("CHANGELOG.md", &custom));
    }
}
