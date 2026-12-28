// /llm_harness/rust/crates/harness-core/src/engine/r3/fallback.rs
//! Fallback prefetch: a session taken up by a chat nobody prepared it for gets the reads its last chat still needed, chosen from the session's own trail.
//! The trail is one short entry per run on the session's record; the cut-off is the last run that left nothing open (docs/specs/team-and-roles.md 4c).

use super::prefetch::{join_reads, read_only};
use crate::engine::common::*;
use crate::engine::r1::consts::{END_MS, OLD_MS, TXT_END_MS, TXT_OLD_MS};
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use crate::engine::MODE;
use serde_json::{json, Value};
use std::path::Path;

/// Runs a trail keeps, reads one run may leave in it, and reads and characters (estimated) a fallback runs.
const TRAIL_KEEP: usize = 40;
const RUN_READS: usize = 10;
const MAX_READS: usize = 8;
const MAX_CHARS: u64 = 14000;
/// Runs named by what they were for.
const LABELS: usize = 6;

/// A script's own directive lines: what stands inside a block (@NEW_FILE, @RUN_BLOCK, a hunk's text ...) is content, not a directive.
pub fn own_lines(raw: &str) -> Vec<&str> {
    let lines: Vec<&str> = raw.lines().map(str::trim_end).collect();
    let mut out = vec![];
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        let close: Option<usize> = if OLD_MS.contains(&l) || TXT_OLD_MS.contains(&l) {
            lines[i..].iter().position(|x| END_MS.contains(x) || TXT_END_MS.contains(x))
        } else if let Some(word) = l.strip_prefix('@').and_then(|r| r.split_whitespace().next()) {
            out.push(l);
            let end = format!("@END_{word}");
            lines[i..].iter().position(|x| *x == end)
        } else {
            None
        };
        i += close.unwrap_or(0) + 1;
    }
    out
}

/// What a run was for, in its own words: the script's title, else its commit subjects and the notes on its hunks, else the session's aim on that line.
fn label(lines: &[&str]) -> String {
    let after = |l: &str, d: &str| l.strip_prefix(d).filter(|r| r.starts_with(char::is_whitespace)).map(|r| r.trim().to_string());
    let title = lines.iter().find_map(|l| after(l, "@SCRIPT")).and_then(|t| Some(t.split_once(':')?.1.trim().trim_end_matches(']').trim().to_string())).filter(|t| !t.is_empty());
    let mut said: Vec<String> = vec![];
    for l in lines {
        let one = after(l, "@GIT_COMMIT").or_else(|| after(l, "@HUNK").and_then(|h| Some(h.rsplit_once('|')?.1.trim().to_string())));
        if let Some(s) = one.filter(|s| !s.is_empty() && !said.contains(s)) {
            said.push(s);
        }
    }
    said.truncate(3);
    let aim = lines.iter().find_map(|l| after(l, "@SESSION")).and_then(|s| s.split('|').nth(1).map(|a| a.trim().to_string())).unwrap_or_default();
    let text = title.unwrap_or_else(|| if said.is_empty() { aim } else { said.join("; ") });
    cprefix(&text, 160).to_string()
}

/// The project file a line names, without its leading slash; None for a folder listing, a search or an attached folder.
fn file_of(line: &str) -> Option<String> {
    let rest = ["@PROBE", "@FILE", "@NEW_FILE", "@TEXT_REPLACE"].iter().find_map(|d| line.strip_prefix(d).filter(|r| r.starts_with(char::is_whitespace)))?;
    let f = rest.split('|').next()?.trim().trim_start_matches('/');
    (!f.is_empty() && !f.contains("::") && !f.contains('*')).then(|| f.to_string())
}

/// One run's trail entry; None when it read, changed and landed nothing worth keeping.
fn entry(id: &str, raw: &str, given: &[String], landed: bool) -> Option<Value> {
    let lines = own_lines(raw);
    let mut reads = given.to_vec();
    for r in read_only(lines.iter().copied().filter(|l| ["@PROBE", "@GREP", "@FIND", "@XREF", "@LIST_DIR", "@KB"].iter().any(|d| l.starts_with(d)))) {
        if !reads.contains(&r) && r.chars().count() <= 240 {
            reads.push(r);
        }
    }
    let from = reads.len().saturating_sub(RUN_READS);
    let reads = reads.split_off(from);
    let mut files: Vec<String> = lines.iter().filter(|l| !l.starts_with("@PROBE")).filter_map(|l| file_of(l)).collect();
    files.dedup();
    let did = label(&lines);
    (landed || !did.is_empty() || !reads.is_empty() || !files.is_empty()).then(|| json!({"id": id, "did": did, "reads": reads, "files": files, "landed": landed}))
}

/// Add this finished run to its session's trail.
pub fn note_run(p: &Value, raw: &str) {
    let me = vtext(vget(p, "session"));
    if me.is_empty() || truthy(vget(p, "side")) || truthy(vget(p, "repeatable")) {
        return;
    }
    let git = g(&MODE) == "git";
    let closed = truthy(vget(p, "scope_end")) || vget(p, "git").as_array().is_some_and(|a| a.iter().any(|o| vget(o, "kind") == "commit"));
    // Comment (order): git is asked before the lock is taken, and only by a run that may have landed something
    let clean = closed && (!git || own_uncommitted(&me).is_empty());
    let Ok(_lock) = state_lock("trail") else { return };
    let mut reg = load_json(Path::new(&sessions_path()), json!({}));
    let Some(rec) = reg.get_mut(&me).filter(|r| r.is_object()) else { return };
    let landed = clean && strs(vget(vget(rec, "scope"), "paths")).is_empty();
    let Some(e) = entry(&vtext(vget(p, "id")), raw, &strs(vget(p, "fallback_reads")), landed) else { return };
    let mut trail = vget(rec, "trail").as_array().cloned().unwrap_or_default();
    trail.push(e);
    let from = trail.len().saturating_sub(TRAIL_KEEP);
    rec["trail"] = json!(trail.split_off(from));
    let _ = save_json(Path::new(&sessions_path()), &reg);
}

/// Whether a scope path covers file f, near enough to order reads by: the path itself, a folder above it, or a pattern's fixed start.
fn covers(scope: &str, f: &str) -> bool {
    let s = scope.split('#').next().unwrap_or("").trim_start_matches('/');
    match s.find('*') {
        Some(i) => f.starts_with(&s[..i]),
        None => f == s || f.strip_prefix(s).is_some_and(|r| r.starts_with('/')),
    }
}

/// About how many characters a read prints.
fn cost(line: &str, root: &Path) -> u64 {
    let Some(f) = file_of(line) else { return 1500 };
    let size = std::fs::metadata(root.join(&f)).map_or(0, |m| m.len());
    let mut parts = line.split('|').skip(1).map(str::trim);
    match parts.next() {
        None => size,
        Some(k) if k.eq_ignore_ascii_case("lines") => {
            let n = parts.next().and_then(|r| { let (a, b) = r.split_once('-')?; Some(b.trim().parse::<u64>().ok()?.saturating_sub(a.trim().parse().ok()?) + 1) });
            n.map_or(size, |n| (n * 90).min(size))
        }
        Some(_) => size.min(4000),
    }
}

/// What a fallback runs and says.
#[derive(Debug, Default, PartialEq)]
pub struct Pick {
    pub reads: Vec<String>,
    /// Reads of the open work that did not fit.
    pub left: Vec<String>,
    /// '<run>: <what it was for>', oldest first.
    pub did: Vec<String>,
    /// The run the work last landed in, "" when the trail holds none.
    pub since: String,
    pub open: bool,
}

/// Choose from a session's trail: only runs after the one that last landed, reads of changed files first, then of files it holds, then the rest, newest first in each, until the count or the size is reached.
pub fn choose(rec: &Value, uncommitted: &[String], root: &Path) -> Pick {
    let trail = vget(rec, "trail").as_array().cloned().unwrap_or_default();
    let cut = trail.iter().rposition(|e| truthy(vget(e, "landed")));
    let open = &trail[cut.map_or(0, |i| i + 1)..];
    let scope = strs(vget(vget(rec, "scope"), "paths"));
    let mut pick = Pick { since: cut.map(|i| vtext(vget(&trail[i], "id"))).unwrap_or_default(), open: !open.is_empty() || !scope.is_empty() || !uncommitted.is_empty(), ..Default::default() };
    // Comment (decision): with nothing open the next task is unknown, so no read is guessed; the last runs' words alone say where the session stood
    let told = if open.is_empty() { &trail[..] } else { open };
    for e in told.iter().rev() {
        let did = vtext(vget(e, "did"));
        if !did.is_empty() && !pick.did.iter().any(|d| d.ends_with(&format!(": {did}"))) {
            pick.did.insert(0, format!("{}: {did}", vtext(vget(e, "id"))));
        }
        if pick.did.len() == if open.is_empty() { 3 } else { LABELS } {
            break;
        }
    }
    if !pick.open {
        return pick;
    }
    let mut changed: Vec<String> = uncommitted.to_vec();
    changed.extend(open.iter().flat_map(|e| strs(vget(e, "files"))));
    let mut all: Vec<(u8, String)> = vec![];
    for r in open.iter().rev().flat_map(|e| read_only(strs(vget(e, "reads")).iter().map(String::as_str))) {
        let f = file_of(&r);
        // a file deleted since then has nothing to show
        if all.iter().any(|(_, x)| *x == r) || f.as_ref().is_some_and(|f| !root.join(f).exists()) {
            continue;
        }
        let rank = match &f {
            Some(f) if changed.contains(f) => 0,
            Some(f) if scope.iter().any(|s| covers(s, f)) => 1,
            _ => 2,
        };
        all.push((rank, r));
    }
    // a changed or held file nobody read through a directive (a new one, or one read with a command) is shown by its outline
    let mut bare: Vec<String> = changed.iter().rev().cloned().chain(scope.iter().filter(|s| !s.contains(['*', '#'])).map(|s| s.trim_start_matches('/').to_string())).collect();
    let mut seen = std::collections::HashSet::new();
    bare.retain(|f| seen.insert(f.clone()) && root.join(f).is_file() && !all.iter().any(|(_, r)| file_of(r).as_ref() == Some(f)));
    all.extend(bare.iter().take(3).map(|f| (1, format!("@PROBE /{f} | TOC"))));
    all.sort_by_key(|(k, _)| *k);
    let mut room = MAX_CHARS;
    for (_, r) in all {
        let c = cost(&r, root);
        if pick.reads.len() < MAX_READS && c <= room {
            room -= c;
            pick.reads.push(r);
        } else {
            pick.left.push(r);
        }
    }
    pick
}

/// The lines a fallback prints before its reads run.
pub fn told(who: &str, pick: &Pick) -> String {
    let mut out = format!("=== FALLBACK PREFETCH: nobody prepared reads for session {who}, so the harness chose from its own record: ");
    let since = if pick.since.is_empty() { "in the runs on record".to_string() } else { format!("since its work last landed in {}", pick.since) };
    if !pick.open {
        out += &format!("nothing was left open {since}, so no read runs");
    } else if pick.reads.is_empty() {
        out += &format!("its open work {since} has no read that can run again");
    } else {
        out += &format!("{} read(s) of its open work {since} run with this script: {}", pick.reads.len(), pick.reads.join("; "));
    }
    out += " | a guess, not a brief: check what is still true before you build on it ===";
    if !pick.did.is_empty() {
        out += &format!("\n  what its last runs were for, in their own words, oldest first:\n    {}", pick.did.join("\n    "));
    }
    if !pick.left.is_empty() {
        let more = pick.left.len().saturating_sub(6);
        out += &format!("\n  not run, for room (send what you need): {}{}", pick.left[..pick.left.len() - more].join("; "), if more > 0 { format!("; and {more} more") } else { String::new() });
    }
    out
}

/// Session `who` was just taken up with no prepared reads: choose, say it, and add the reads to the script that took it up.
pub fn fallback_run(who: &str, rec: &Value, p: &mut Value) {
    if vget(rec, "trail").as_array().is_none_or(|t| t.is_empty()) && strs(vget(vget(rec, "scope"), "paths")).is_empty() {
        return;
    }
    let dirty = if g(&MODE) == "git" { own_uncommitted(who) } else { vec![] };
    let mut pick = choose(rec, &dirty, &std::env::current_dir().unwrap_or_default());
    // the script's own reads are not run twice
    let own = |key: &str, d: &str| -> Vec<String> { strs(vget(p, key)).iter().map(|x| format!("{d} {x}")).collect() };
    let have: Vec<String> = own("probes", "@PROBE").into_iter().chain(own("greps", "@GREP")).collect();
    pick.reads.retain(|r| !have.contains(r));
    if pick.did.is_empty() && pick.reads.is_empty() {
        return;
    }
    println!("{}", told(who, &pick));
    join_reads(&pick.reads, p);
    p["fallback_reads"] = json!(pick.reads);
}

/// Whether the chat running this script is another one than the chat that last ran the session: a different host session, or in a manual chat, which has no such id, its first script's @HANDSHAKE.
pub fn new_chat(rec: &Value, p: &Value) -> bool {
    if vget(rec, "trail").as_array().is_none_or(|t| t.is_empty()) || truthy(vget(p, "side")) || truthy(vget(p, "repeatable")) {
        return false;
    }
    let (old, now) = (vtext(vget(rec, "host_session_id")), crate::engine::r3::host_session_id());
    if now.is_empty() { truthy(vget(p, "handshake")) } else { old != now }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("fallback-{name}-{}", std::process::id()));
        std::fs::create_dir_all(d.join("src")).unwrap();
        for f in ["src/a.rs", "src/b.rs", "src/c.rs", "src/new.rs"] {
            std::fs::write(d.join(f), "line\n".repeat(200)).unwrap();
        }
        d
    }

    #[test]
    fn an_entry_takes_directives_and_never_the_text_inside_a_block() {
        let raw = "@SESSION w | fix the page\n@PROBE /src/a.rs | TOC\n@NEW_FILE /src/new.rs\n@PROBE /not/me\n@END_NEW_FILE\n@FILE /src/b.rs\n@HUNK TOP | shorter wait\n=== OLD ===\n@GREP old\n=== NEW ===\n@GREP new\n=== END ===\n@RUN_BLOCK\n@FIND x\n@END_RUN_BLOCK\n@GREP wait";
        let e = entry("S-1", &raw.replace("=== OLD ===", OLD_MS[0]).replace("=== END ===", END_MS[0]), &[], false).unwrap();
        assert_eq!(e, json!({"id": "S-1", "did": "shorter wait", "reads": ["@PROBE /src/a.rs | TOC", "@GREP wait"], "files": ["src/new.rs", "src/b.rs"], "landed": false}));
        assert_eq!(label(&["@SCRIPT [C: read the timer]", "@SESSION w | aim"]), "read the timer");
        assert_eq!(label(&["@SESSION w | fix the page | tags: rust"]), "fix the page");
    }

    #[test]
    fn the_cut_is_the_last_run_that_left_nothing_open() {
        let d = root("cut");
        let rec = json!({"scope": {"paths": ["src/b.rs"]}, "trail": [
            {"id": "S-1", "did": "old task", "reads": ["@PROBE /src/c.rs | TOC"], "files": ["src/c.rs"], "landed": false},
            {"id": "S-2", "did": "land it", "reads": [], "files": [], "landed": true},
            {"id": "S-3", "did": "look around", "reads": ["@GREP timer", "@PROBE /src/b.rs | TOC", "@PROBE /src/gone.rs"], "files": [], "landed": false},
            {"id": "S-4", "did": "change a", "reads": ["@PROBE /src/a.rs | Lines | 1-20", "@RUN rm x"], "files": ["src/a.rs", "src/new.rs"], "landed": false}]});
        let p = choose(&rec, &["src/a.rs".into()], &d);
        assert_eq!(p.reads, ["@PROBE /src/a.rs | Lines | 1-20", "@PROBE /src/b.rs | TOC", "@PROBE /src/new.rs | TOC", "@GREP timer"], "changed, then held, then the rest; nothing from before S-2, no deleted file, nothing that writes");
        assert_eq!((p.since.as_str(), p.did.as_slice()), ("S-2", &["S-3: look around".to_string(), "S-4: change a".to_string()][..]));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn landed_work_gives_words_and_no_reads() {
        let rec = json!({"trail": [{"id": "S-1", "did": "a", "reads": ["@GREP x"], "landed": false}, {"id": "S-2", "did": "b", "reads": ["@GREP y"], "landed": true}]});
        let p = choose(&rec, &[], Path::new("."));
        assert!(p.reads.is_empty() && !p.open && p.did == ["S-1: a", "S-2: b"], "{p:?}");
        assert!(told("w", &p).contains("nothing was left open since its work last landed in S-2, so no read runs"));
    }

    #[test]
    fn room_is_kept_and_what_did_not_fit_is_named() {
        let d = root("room");
        std::fs::write(d.join("src/big.rs"), "x".repeat(60000)).unwrap();
        let mut reads = vec!["@PROBE /src/big.rs".to_string()];
        reads.extend((0..12).map(|i| format!("@GREP word{i}")));
        let p = choose(&json!({"trail": [{"id": "S-1", "did": "a", "reads": reads, "landed": false}]}), &[], &d);
        assert_eq!((p.reads.len(), p.left.len()), (8, 5));
        assert!(p.left.contains(&"@PROBE /src/big.rs".to_string()) && told("w", &p).contains("not run, for room"), "{p:?}");
        std::fs::remove_dir_all(d).unwrap();
    }
}
