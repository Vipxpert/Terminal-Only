// /llm_harness/rust/crates/harness-core/src/engine/r2/guard.rs
// harness.py 8956-9169: [UNBLOCKED] notices, commit placement, the edit guard (guard_ops), unsettled clashes and the @RUN scope watch.

use super::pyutil::*;
use super::events::*;
use super::scopechange::*;
use super::scopes::*;
use super::sessions::*;
use super::state::*;
use super::stubs::*;
use super::unfinished::*;
use crate::engine::common::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

/// Tell a session when work it was blocked on is free again; the rest stays on its WAITING ON line.
pub fn check_waiting(me: &str, ack: bool) -> Result<(), String> {
    if me.is_empty() {
        return Ok(());
    }
    let freed: Vec<Value>;
    {
        let _lock = state_lock("check_waiting")?;
        let sp = sessions_path();
        let mut reg = load_json(Path::new(&sp), json!({}));
        let rec = { let r = vget(&reg, me); if truthy(r) { r.clone() } else { json!({}) } };
        let (mut still, mut newly) = (vec![], vec![]);
        for w in vget(&rec, "waiting").as_array().cloned().unwrap_or_default() {
            let sc = vget(vget(&reg, &vstr(vget(&w, "owner"))), "scope").clone();
            let wp = vstr(vget(&w, "path"));
            // Comment (invariant): a file blocked by uncommitted changes may lie outside its holder's scope, so the scope alone would call it free at once
            let held = truthy(vget(&w, "dirty")) && foreign_uncommitted(&wp).contains(&vstr(vget(&w, "owner"))) || !truthy(vget(&w, "dirty")) && truthy(&sc) && !granted(Some(me), &literal_base(&scope_item(&wp).0)) && !scope_overlap(&[wp.clone()], &strs(vget(&sc, "paths"))).is_empty();
            if held { still.push(w) } else { newly.push(w) }
        }
        let before = rec.get("freed").cloned().unwrap_or(json!([]));
        let mut fr: Vec<Value> = vget(&rec, "freed").as_array().cloned().unwrap_or_default().into_iter().filter(|f| !(ack && truthy(vget(f, "shown")))).collect();
        fr.extend(newly.iter().cloned());
        if ack {
            for f in fr.iter_mut() {
                f["shown"] = json!(true);
            }
        }
        // Comment: Python compares json.dumps(sort_keys=True) of the two lists, which is JSON value equality
        if has(&reg, me) && (!newly.is_empty() || before != json!(fr)) {
            reg[me]["waiting"] = json!(still);
            reg[me]["freed"] = json!(fr);
            let _ = save_json(Path::new(&sp), &reg);
        }
        freed = fr;
    }
    for w in &freed {
        let s = vget(w, "script");
        println!("  [UNBLOCKED] /{} is free now (session {} no longer holds it); you were blocked on it in {}: resume that work", py_str(vget(w, "path")), py_str(vget(w, "owner")), if truthy(s) { py_str(s) } else { "?".to_string() });
    }
    Ok(())
}

/// True when this session's own scope, or a user grant, covers the file (a definition entry counts for its whole file here).
pub fn own_scope_covers(me: &str, rel: &str) -> bool {
    let reg = load_json(Path::new(&sessions_path()), json!({}));
    let sc = vget(vget(&reg, me), "scope");
    granted(Some(me), rel) || strs(vget(sc, "paths")).iter().any(|e| scope_path_covers(rel, e))
}

/// True for pure documentation/changelog/tree paths that need no @RUN verification before a post-edit @GIT_COMMIT.
pub fn _is_doc_commit_path(p: &str) -> bool {
    let p = p.trim().replace('\\', "/");
    let p = p.trim_start_matches('/');
    p.starts_with("docs/") || p == "CHANGELOG.md" || p == "README.md" || p.ends_with(".md")
}

fn norm_v(v: &Value) -> String {
    if truthy(v) { py_str(v).trim().replace('\\', "/").trim_start_matches('/').to_string() } else { String::new() }
}

/// Dispatch @GIT_COMMIT by physical position (see harness.py commit_order_warning).
pub fn commit_order_warning(p: &mut Value) {
    let ops = vget(p, "ops").as_array().cloned().unwrap_or_default();
    let edited: HashSet<String> = ops.iter().flat_map(|op| [norm_v(vget(op, "file")), norm_v(vget(op, "to"))]).filter(|s| !s.is_empty()).collect();
    if edited.is_empty() {
        return;
    }
    // Comment (decision): owner 2026-12-16: judge @GIT_COMMIT by physical line order in the script; never defer an opening @GIT_COMMIT (before @FILE/@HUNK) when paths already hold verified changes, or Slice 2's unverified edit would leak into Slice 1's commit
    let mut kept_git = vec![];
    for mut op in vget(p, "git").as_array().cloned().unwrap_or_default() {
        let ps: Vec<String> = vget(&op, "paths").as_array().map(|a| a.iter().map(norm_v).filter(|s| !s.is_empty()).collect()).unwrap_or_default();
        let msg = cprefix(&vget_or(&op, "msg", ""), 80).to_string();
        if vget(&op, "kind").as_str() == Some("commit") && !truthy(vget(&op, "after_run")) && g(&MODE) == "git" && !ps.is_empty() && ps.iter().any(|x| edited.contains(x)) {
            if truthy(vget(&op, "after_edit")) {
                let code_hits: Vec<&String> = ps.iter().filter(|x| edited.contains(*x) && !_is_doc_commit_path(x)).collect();
                // Comment (decision): a commit of code verified in earlier scripts plus this script's CHANGELOG line was refused as 'placed after code edits ()', naming no file (2026-12-19); only code edited in this script needs a check before the commit
                if code_hits.is_empty() {
                    op["after_run"] = json!(true);
                    println!("  [COMMIT MOVED] '{msg}' is placed after doc/changelog edits only (its code was not edited in this script), so it runs after them");
                } else {
                    println!("  [COMMIT REFUSED] '{}' is placed after code edits ({}) with no @RUN check in between -> put a @RUN verification command between the edits and @GIT_COMMIT, or move @GIT_COMMIT before the edits if committing prior verified work.", msg, code_hits.iter().map(|x| format!("/{x}")).collect::<Vec<_>>().join(", "));
                    continue;
                }
            } else {
                let mut args: Vec<&str> = vec!["status", "--porcelain", "--"];
                args.extend(ps.iter().map(|s| s.as_str()));
                if run_git(&args).1.trim().is_empty() {
                    op["after_run"] = json!(true);
                    println!("  [COMMIT MOVED] '{msg}' had nothing to commit before this script's edits, so it runs after them (only when every edit applies and every run passes)");
                }
            }
        }
        kept_git.push(op);
    }
    let hit: BTreeSet<String> = kept_git.iter().filter(|op| !truthy(vget(op, "after_run"))).flat_map(|op| vget(op, "paths").as_array().cloned().unwrap_or_default()).map(|x| norm_v(&x)).filter(|x| edited.contains(x)).collect();
    p["git"] = json!(kept_git);
    if !hit.is_empty() {
        println!("  [COMMIT ORDER] this script commits and also edits: {}. A @GIT_COMMIT before the @RUN lines runs first, so those edits land after the commit and stay uncommitted; to commit them in this script, put the @GIT_COMMIT after the @RUN that checks them (it then runs last, only when every edit applied and every run passed).", hit.iter().map(|h| format!("/{h}")).collect::<Vec<_>>().join(", "));
    }
}

/// Files the upstream's new commits change, when this checkout is behind and no merge or rebase is unfinished; empty otherwise and in inspect mode.
pub fn incoming_files() -> HashSet<String> {
    if g(&MODE) != "git" || !g(&INSPECT_DIR).is_empty() {
        return HashSet::new();
    }
    if run_git(&["rev-parse", "-q", "--verify", "MERGE_HEAD"]).0 == 0 {
        return HashSet::new();
    }
    if ["rebase-merge", "rebase-apply"].iter().any(|d| isdir(&join(&[&g(&GIT_DIR), d]))) {
        return HashSet::new();
    }
    match upstream_status() {
        Some(st) if truthy(&st) => vget(&st, "files").as_array().map(|a| a.iter().map(|f| py_str(f).trim().replace('\\', "/").trim_start_matches('/').to_string()).collect()).unwrap_or_default(),
        _ => HashSet::new(),
    }
}

/// Whether an edit to a shared file may go ahead though the upstream changed that file too: on a trust checkpoint that holds commits, which cannot pull until the user reviews it.
// Comment (decision): one upstream line in the tree file stopped a trusted chat's tree entries until the user came back (2026-12-22); two chats' entries in a shared file mostly merge by themselves, and auto_commit_shared keeps back the ones that would not
fn shared_edit_ok(rel: &str) -> bool {
    if !is_shared_file(rel) {
        return false;
    }
    let base = crate::engine::r1::footer_git::checkpoint_upstream().0.map(|c| vstr(vget(&c, "base_sha"))).unwrap_or_default();
    !base.is_empty() && !run_git(&["log", "-1", "--format=%h", &format!("{base}..HEAD")]).1.trim().is_empty()
}

/// Whether a delete may remove rel without this chat claiming it: an existing plain file that git does not track in a git project.
pub fn stray_file(op: &Value, rel: &str) -> bool {
    // Comment (decision): a chat had to remove its own leftover result file with a raw rm (gone for good) because @DELETE_FILE, which keeps an undo copy, asked for a claim on a file no one owns
    vget(op, "type").as_str() == Some("delete") && g(&MODE) == "git" && isfile(rel) && run_git(&["ls-files", "--error-unmatch", "--", rel]).0 != 0
}

fn setdefault_blocked(op: &mut Value, why: &str) {
    if op.get("blocked").is_none() {
        op["blocked"] = json!(why);
    }
}

/// Refuse file changes that fall inside another session's declared scope, unless the user granted them.
pub fn guard_ops(p: &mut Value) -> Result<(), String> {
    if !truthy(vget(p, "ops")) {
        return Ok(());
    }
    let n = p["ops"].as_array().map(|a| a.len()).unwrap_or(0);
    // Comment (invariant): a refused @SCOPE means the script is not what its author meant, so none of its file changes run; the refusal text already says how to resend it
    if truthy(vget(p, "scope_refused")) {
        for i in 0..n {
            setdefault_blocked(&mut p["ops"][i], "the @SCOPE line of this script was refused, so no file change in it was applied: fix the @SCOPE line, then @REDO <this script's number> with the correction");
        }
        return Ok(());
    }
    let sess: Option<String> = vget(p, "session").as_str().filter(|s| !s.is_empty()).map(String::from);
    let mut warned: HashSet<String> = HashSet::new();
    let mut blocked: Vec<(String, String)> = vec![];
    // Comment (decision): editing a file the upstream has newer changes to guarantees a conflict later, so such edits are refused until the user pulls and resolves; files the upstream did not touch stay editable
    let incoming = incoming_files();
    // Comment (decision): parked remote branches (unmerged work from another machine) carry the same conflict risk; refuse overlapping file edits unless the user explicitly overrides with --allow-parked <branch> (or inline y/N at a manual terminal)
    let mut parked_owners = crate::engine::r1::footer_more::parked_file_owners();
    // Comment (decision): 2026-12-28: with a merge open, the edit that settles a conflict was refused because a third branch changed the same file, and that branch could not be merged first while the merge was open; a file git lists as unmerged is therefore never held back
    if !parked_owners.is_empty() {
        for f in crate::engine::r1::run_git(&["diff", "--name-only", "--diff-filter=U"]).1.lines() {
            parked_owners.remove(f.trim());
        }
    }
    // Comment (decision): on non-main branches, block edits to files that already have newer commits on main/origin/main (skipping shared merge-driver files and active merges) unless overridden with --allow-parked <ref>
    let main_drift = crate::engine::r1::footer_more::main_drift_file_owners();
    let mut inline_allowed_refs: HashSet<String> = HashSet::new();
    let mut inline_declined_refs: HashSet<String> = HashSet::new();
    for i in 0..n {
        let op = p["ops"][i].clone();
        if truthy(vget(&op, "blocked")) {
            continue;
        }
        let paths = [vget(&op, "file").clone(), vget(&op, "to").clone()];
        // Comment (invariant): a trusted chat applies its own edits, but never to git's folder, the harness's own state or the host's settings, so it cannot widen its allowlist, its scope, its trust or its hooks
        if let Some(g0) = paths.iter().find(|x| truthy(x) && agent_mode() && trust_guarded(&vstr(x))) {
            p["ops"][i]["blocked"] = json!(format!("a chat may not change /{} (git, the harness's own state or the host's settings): only the user changes those, at their terminal", norm_v(g0)));
            continue;
        }
        for path in &paths {
            let hit = norm_v(path);
            if !hit.is_empty() && incoming.contains(&hit) && !shared_edit_ok(&hit) {
                p["ops"][i]["blocked"] = json!(format!("GitHub has newer changes to /{hit}: bring them in first with @GIT_PULL (@GIT_PULL merge when diverged), resolve any conflict, then resend"));
                break;
            }
            if !hit.is_empty() && !shared_edit_ok(&hit) {
                if let Some((branch, cnt)) = parked_owners.get(&hit) {
                    if !inline_allowed_refs.contains(branch) {
                        let ok = if !agent_mode() && !inline_declined_refs.contains(branch) {
                            let prompt = format!("  [PARKED OVERLAP] parked branch {branch} ({cnt} commit(s)) also modifies /{hit}. Allow editing alongside {branch} in this checkout? [y/N]: ");
                            match crate::engine::r1::journal::ask_console(&prompt, true).as_deref() {
                                Some("y") => {
                                    let _ = crate::engine::r1::footer_more::save_parked_allow(branch);
                                    println!("  [PARKED ALLOWED] edits overlapping {branch} are now allowed in this checkout");
                                    inline_allowed_refs.insert(branch.clone());
                                    true
                                }
                                _ => {
                                    inline_declined_refs.insert(branch.clone());
                                    false
                                }
                            }
                        } else {
                            false
                        };
                        if !ok {
                            p["ops"][i]["blocked"] = json!(format!("parked branch {branch} ({cnt} commit(s) not on local branches) also modifies /{hit}: pick up or merge {branch} first, or override with '--allow-parked {branch}' (auto-shell: '@DESK --allow-parked {branch}')"));
                            break;
                        }
                    }
                }
            }
            if !hit.is_empty() && !is_shared_file(&hit) {
                if let Some((base_ref, cnt)) = main_drift.get(&hit) {
                    if !inline_allowed_refs.contains(base_ref) {
                        let ok = if !agent_mode() && !inline_declined_refs.contains(base_ref) {
                            let prompt = format!("  [MAIN DRIFT] {base_ref} has {cnt} newer commit(s) touching /{hit} not on this branch. Allow editing /{hit} anyway in this checkout? [y/N]: ");
                            match crate::engine::r1::journal::ask_console(&prompt, true).as_deref() {
                                Some("y") => {
                                    let _ = crate::engine::r1::footer_more::save_parked_allow(base_ref);
                                    println!("  [PARKED ALLOWED] edits overlapping {base_ref} are now allowed in this checkout");
                                    inline_allowed_refs.insert(base_ref.clone());
                                    true
                                }
                                _ => {
                                    inline_declined_refs.insert(base_ref.clone());
                                    false
                                }
                            }
                        } else {
                            false
                        };
                        if !ok {
                            let named = crate::engine::r1::footer_more::main_ahead_commits_for(&hit);
                            let named = if named.is_empty() { String::new() } else { format!(" ({})", named.join("; ")) };
                            p["ops"][i]["blocked"] = json!(format!("{base_ref} has {cnt} commit(s) this branch lacks, and /{hit} was changed by{named}: bring them in first with @GIT_MERGE {base_ref} (or @GIT_PULL), or the owner allows editing alongside with '--allow-parked {base_ref}' (auto-shell: '@DESK --allow-parked {base_ref}')"));
                            break;
                        }
                    }
                }
            }
        }
        if truthy(vget(&p["ops"][i], "blocked")) {
            continue;
        }
        for path in &paths {
            let rel = norm_v(path);
            let (mut owner, sc) = if rel.is_empty() { (None, None) } else { scope_owner(&rel, sess.as_deref(), Some(&op)) };
            let sc = sc.unwrap_or(Value::Null);
            // Comment (decision): a script with no @SESSION run at the user's own terminal is the user's (a script a chat handed them to finish a merge), and a chat's claim refused it, so the user's merge waited on the chat releasing its scope (2026-12-07); scopes keep chats apart, never the user out, so it applies with a note and the chat sees the change as an outside edit
            if let Some(o) = owner.clone() {
                if sess.is_none() && !agent_mode() {
                    println!("  [USER EDIT] /{} is inside session {}'s scope ({}); applied, because this script has no @SESSION line and runs at the user's own terminal{}", rel, o, py_str(vget(&sc, "owned")), chat_link(&o));
                    owner = None;
                }
            }
            if let Some(o) = owner {
                let aim = vget(&sc, "aim");
                p["ops"][i]["blocked"] = json!(format!("inside session {}'s scope ({}): {}{}; tell the user, who can coordinate or --grant it", o, py_str(vget(&sc, "owned")), if truthy(aim) { py_str(aim) } else { "no aim".to_string() }, chat_link(&o)));
                blocked.push((rel, o));
                break;
            }
            if let Some(s) = &sess {
                if !rel.is_empty() && !own_scope_covers(s, &rel) && !stray_file(&op, &rel) {
                    p["ops"][i]["blocked"] = json!("outside this session's write scope: claim it with @SCOPE <aim> | <paths> (a claim in the same script runs before the changes) and resend; when nothing in this script was applied, send @REDO <this script's number> with the @SCOPE line corrected instead of resending it whole");
                    break;
                }
            }
            // Comment (decision): two sessions editing the same file in one checkout (even via disjoint sub-file scopes) mutually deadlock file-level git commits via foreign_uncommitted; refuse before dirty edits mix and steer parallel work to @GIT_WORKTREE
            let others = if !rel.is_empty() && sess.is_some() { foreign_uncommitted(&rel) } else { vec![] };
            if !others.is_empty() {
                let who = others.join(", ");
                if warned.insert(rel.clone()) {
                    note_uncommitted(sess.as_deref().unwrap_or(""), &others.iter().map(|o| (rel.clone(), o.clone())).collect::<Vec<_>>());
                    println!("  [SHARED FILE] /{rel} holds uncommitted changes from session {who}: editing it in the same checkout deadlocks commits (use @GIT_WORKTREE add <branch> for parallel work, or wait until they commit, hand it over, or the user runs --release).");
                }
                p["ops"][i]["blocked"] = json!(format!("holds uncommitted changes from session {who}: editing it in the same checkout deadlocks commits; use @GIT_WORKTREE add <branch> for parallel work, or wait until they commit, hand it over, or the user runs --release"));
                break;
            }
        }
    }
    // Comment (invariant): file changes of one script are applied together or not at all, so a refusal never leaves a half-patched set of files that a later @RUN would run against
    if (0..n).any(|i| truthy(vget(&p["ops"][i], "blocked"))) {
        for i in 0..n {
            setdefault_blocked(&mut p["ops"][i], "not applied: held back because another change in this script was refused (its reason is on its own line); a script's changes apply together");
        }
    }
    if let Some(s) = sess.filter(|_| !blocked.is_empty()) {
        let _lock = state_lock("guard_ops")?;
        let sp = sessions_path();
        let mut reg = load_json(Path::new(&sp), json!({}));
        note_waiting(&mut reg, &s, &blocked, true);
        let _ = save_json(Path::new(&sp), &reg);
    }
    Ok(())
}

// Comment (decision): two scripts relayed past a blocked item mean the user pastes on without reading or deciding; one further script is normal progress on free work
pub const CLASH_RELAYS: i64 = 2;

/// Manual chat flow: blocked work or a deadlock still waiting after this session ran CLASH_RELAYS more scripts: one footer text per holder.
pub fn unsettled_clashes() -> Vec<String> {
    // Comment (decision): the user wants a chat whose blocked work or deadlock outlasts scripts they keep relaying without deciding who finishes, who hands files over or how a deadlock breaks to stop passing the clash to them: with an active holder it settles the split by @MESSAGE, with an idle holder, whose chat would not answer, it opens every reply with one very short sentence for the user; auto-shell chats cannot message, so this is the manual flow only
    let (reg, current) = (foot_reg(), foot_session());
    let Some(current) = current.filter(|c| !agent_mode() && has(&reg, c)) else { return vec![] };
    let mut out = vec![];
    let rec = vget(&reg, &current);
    let runs = rec.get("runs").map(py_int).unwrap_or(0);
    let t = now();
    let r0 = |w: &Value| w.get("runs0").map(py_int).unwrap_or(runs);
    let mut stale: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for w in vget(rec, "waiting").as_array().cloned().unwrap_or_default() {
        if truthy(vget(&w, "owner")) && runs - r0(&w) >= CLASH_RELAYS {
            stale.entry(vstr(vget(&w, "owner"))).or_default().push(w);
        }
    }
    let lp: HashSet<String> = find_deadlocks(&reg).into_iter().filter(|(names, _)| names.contains(&current)).flat_map(|(names, _)| names).collect();
    for (o, ws) in &stale {
        let held = ws.iter().take(4).map(|w| format!("/{}", vstr(vget(w, "path")).trim_start_matches('/'))).collect::<Vec<_>>().join(", ");
        let n = runs - ws.iter().map(|w| r0(w)).min().unwrap_or(runs);
        let idle = t - vget(&reg, o).get("last_active").map(py_float).unwrap_or(0.0);
        let ago = if idle < 7200.0 { format!("{}m", (idle / 60.0).floor() as i64) } else if idle < 172800.0 { format!("{}h", (idle / 3600.0).floor() as i64) } else { format!("{}d", (idle / 86400.0).floor() as i64) };
        let inloop = lp.contains(o);
        let what = if inloop { format!("the deadlock with {o} over {held}") } else { format!("the work on {held} held by {o}") };
        if idle < ACTIVE_S as f64 {
            let extra = if inloop { ", and who goes first to break the deadlock" } else { ", or who waits for whom" };
            out.push(format!("UNSETTLED CLASH: {what} has waited through {n} scripts the user relayed without deciding who does it, so stop passing it to the user: {o} is active (last script {ago} ago), so settle it with {o} yourself: @MESSAGE {o} | <what you must change in which files and why, and a proposed split: who finishes which part first, who hands files over with @DELEGATE{extra}>; go on meanwhile with what is free, and tell the user in one line that you are settling it with {o}"));
        } else {
            out.push(format!("UNSETTLED CLASH: {what} has waited through {n} scripts the user relayed without deciding who does it, and {o} is idle (last script {ago} ago), so a message would wait: open every reply with one very short sentence naming the holder and the one thing the user must do (such as '{o} holds {held}: release it?') and send no further script into the clash until the user acts"));
        }
    }
    out
}

fn unsettled_clashes_v() -> Value {
    json!(unsettled_clashes())
}

pub fn _foot_unsettled_clash(_why: &str) -> Value {
    foot_memo("clashes", unsettled_clashes_v)
}

/// Python's @footer_rule("UNSETTLED CLASH", "clash-unsettled"); main calls it once at startup, after register_footer_rules_r2b.
pub fn register_footer_rules_r2c() {
    footer_rule("UNSETTLED CLASH", &["clash-unsettled"], _foot_unsettled_clash);
}

/// Fingerprints of the files inside other sessions' scopes, taken before @RUN so changes made by commands can be reported.
pub struct ScopeWatch {
    /// (file, (owner, size, mtime_ns)) in repo_files order, as Python's dict keeps it.
    pub marks: Vec<(String, (String, u64, i128))>,
    pub pats: Vec<(String, String)>,
    pub t0: f64,
}

fn stat_of(f: &str) -> Option<(u64, i128)> {
    let m = std::fs::metadata(f).ok()?;
    let mt = m.modified().ok().map(|t| match t.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_nanos() as i128,
        Err(e) => -(e.duration().as_nanos() as i128),
    }).unwrap_or(0);
    Some((m.len(), mt))
}

/// The files these scopes cover now. Entries that each name one file are looked up by themselves; only a folder or a pattern needs the list of all files.
// Comment (constraint): the list of all files took git 0.4 to 1 s on an SSHFS drive, twice around every command (2026-12-29)
fn files_in_scopes(pats: &[(String, String)]) -> Vec<String> {
    let items: Vec<String> = pats.iter().map(|(_, gp)| super::scopes::scope_item(gp).0).collect();
    let one_file = |p: &String| !p.is_empty() && !p.contains(['*', '?', '[']) && !Path::new(p).is_dir();
    if items.len() <= 30 && items.iter().all(one_file) {
        let named: std::collections::BTreeSet<String> = items.into_iter().filter(|p| isfile(p)).collect();
        return named.into_iter().collect();
    }
    crate::engine::r1::readonly::repo_files_where(".", &|f| pats.iter().any(|(_, gp)| scope_path_covers(f, gp)))
}

pub fn watch_other_scopes(me: Option<&str>) -> Option<ScopeWatch> {
    let reg = load_json(Path::new(&sessions_path()), json!({}));
    let mut pats = vec![];
    if let Some(o) = reg.as_object() {
        for (n, rec) in o {
            if Some(n.as_str()) != me && truthy(vget(rec, "scope")) {
                for gp in strs(vget(vget(rec, "scope"), "paths")) {
                    pats.push((n.clone(), gp));
                }
            }
        }
    }
    if pats.is_empty() {
        return None;
    }
    let mut marks = vec![];
    for f in files_in_scopes(&pats) {
        if let Some((n, _)) = pats.iter().find(|(_, gp)| scope_path_covers(&f, gp)) {
            if let Some((size, mt)) = stat_of(&f) {
                marks.push((f.clone(), (n.clone(), size, mt)));
            }
        }
    }
    Some(ScopeWatch { marks, pats, t0: now() })
}

/// Detected, not prevented: report files in other sessions' scopes that @RUN commands created, changed or deleted.
pub fn report_scope_changes(watched: &ScopeWatch) {
    let mut hits: Vec<(String, String, &str)> = vec![];
    for (f, (owner, size, mt)) in &watched.marks {
        match stat_of(f) {
            Some(st) => {
                if st != (*size, *mt) {
                    hits.push((owner.clone(), f.clone(), "changed"));
                }
            }
            None => hits.push((owner.clone(), f.clone(), "deleted")),
        }
    }
    let known: HashSet<&str> = watched.marks.iter().map(|(f, _)| f.as_str()).collect();
    for f in files_in_scopes(&watched.pats).into_iter().filter(|f| !known.contains(f.as_str())) {
        if let Some((n, _)) = watched.pats.iter().find(|(_, gp)| scope_path_covers(&f, gp)) {
            hits.push((n.clone(), f.clone(), "created"));
        }
    }
    // Comment (decision): a long @RUN overlaps other sessions' own edits; a file whose current content (or __deleted__ tombstone) is what the harness wrote/deleted for any session since this run started is that edit, not the command's, so only unattributed changes are alerted
    let own = recent_harness_writes(watched.t0);
    hits.retain(|h| {
        let key = h.1.replace('\\', "/");
        let set = own.get(&key);
        if h.2 == "deleted" {
            return !set.map(|s| s.contains("__deleted__")).unwrap_or(false);
        }
        !sha_of(&h.1).map(|s| set.map(|st| st.contains(&s)).unwrap_or(false)).unwrap_or(false)
    });
    let active_owners = crate::engine::r1::io::recent_harness_sessions(watched.t0);
    let (sibling_notes, alerts): (Vec<_>, Vec<_>) = hits.into_iter().partition(|(owner, _, _)| active_owners.contains(owner));
    if !sibling_notes.is_empty() {
        println!("\n=== [SCOPE NOTE] concurrent activity by active sibling session(s) during @RUN ===");
        for (owner, f, what) in sibling_notes.iter().take(20) {
            println!("  /{f} {what} (session {owner} was active during this @RUN)");
        }
    }
    if !alerts.is_empty() {
        println!("\n=== [SCOPE ALERT] @RUN changed files inside other sessions' scopes ===");
        for (owner, f, what) in alerts.iter().take(20) {
            println!("  /{f} {what} (session {owner})");
        }
        println!("  -> stop and tell the user: these files belong to another session's work.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doc_paths_and_norm() {
        assert!(_is_doc_commit_path(" /docs/x.txt"));
        assert!(_is_doc_commit_path("CHANGELOG.md"));
        assert!(_is_doc_commit_path("a\\b.md"));
        assert!(!_is_doc_commit_path("src/a.rs"));
        assert_eq!(norm_v(&json!(" \\a\\b ")), "a/b");
        assert_eq!(norm_v(&Value::Null), "");
    }

    #[test]
    fn commit_order_without_edits_is_untouched() {
        let mut p = json!({"ops": [], "git": [{"kind": "commit", "paths": ["a"]}]});
        commit_order_warning(&mut p);
        assert_eq!(p["git"][0]["kind"], "commit");
    }

    #[test]
    fn guard_refused_scope_blocks_all() {
        let mut p = json!({"ops": [{"file": "a"}, {"file": "b", "blocked": "x"}], "scope_refused": true, "session": "s"});
        guard_ops(&mut p).unwrap();
        assert!(p["ops"][0]["blocked"].as_str().unwrap().starts_with("the @SCOPE line of this script was refused"));
        assert_eq!(p["ops"][1]["blocked"], "x");
    }
}
