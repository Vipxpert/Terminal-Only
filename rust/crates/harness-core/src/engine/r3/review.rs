// /llm_harness/rust/crates/harness-core/src/engine/r3/review.rs
// harness.py 18177-18414: starting a trust checkpoint, the UNREVIEWED TRUSTED WORK notice, earlier trust branches, --trust review, and keeping with c / p (review_busy.json and review_wait).

use super::stubs::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;
use std::sync::LazyLock;

fn tail300(err: &str, out: &str) -> String {
    let s = if !err.is_empty() { err } else { out };
    let c: Vec<char> = s.chars().collect();
    c[c.len().saturating_sub(300)..].iter().collect()
}

fn sha7(s: &str) -> String {
    cprefix(s, 7).to_string()
}

/// Move the project onto a branch of its own for a trusted chat, carrying uncommitted changes along. -> (checkpoint or None, error or None).
pub fn checkpoint_start(session: &str, old: Option<&Value>) -> (Option<Value>, Option<String>) {
    if g(&MODE) != "git" {
        return (None, None);
    }
    let (code, br, _) = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]);
    if code != 0 || br == "HEAD" {
        return (None, Some("the project is not on a branch (detached HEAD or no commit yet), so no checkpoint branch can start: switch to a branch first".into()));
    }
    if let Some(o) = old.filter(|o| truthy(o)) {
        if o["branch"] == br.as_str() {
            return (Some(o.clone()), None);
        }
        // Comment (invariant): a checkpoint is the user's only record of what a trusted chat did, so a new one never replaces an earlier one that still holds unreviewed commits
        let ob = vtext(vget(o, "branch"));
        if run_git(&["rev-parse", "--verify", "--quiet", &format!("refs/heads/{ob}")]).0 == 0 {
            let n = run_git(&["log", "--format=%h", &format!("{}..{ob}", vtext(vget(o, "base_sha")))]).1.split_whitespace().count();
            if n > 0 {
                return (None, Some(format!("an earlier checkpoint, branch {ob}, still has {n} unreviewed commit(s): the user keeps or discards it in --trust review first, or switch to that branch to continue it")));
            }
        }
    }
    let sha = run_git(&["rev-parse", "HEAD"]).1;
    static NONWORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\w.-]+").unwrap());
    let base = format!("trust/{}-{}", NONWORD.replace_all(session, "-"), strftime("%Y%m%d-%H%M%S", &localtime(now())));
    let (mut name, mut n) = (base.clone(), 2);
    while run_git(&["rev-parse", "--verify", "--quiet", &format!("refs/heads/{name}")]).0 == 0 {
        name = format!("{base}-{n}");
        n += 1;
    }
    // Comment (invariant): what was already uncommitted when trust began is the user's, and a discard leaves it in place instead of parking it on the discarded branch
    let dirty = dirty_snapshot();
    let (code, out, err) = run_git(&["switch", "-c", &name]);
    if code != 0 {
        return (None, Some(format!("the checkpoint branch could not start: {}", tail300(&err, &out))));
    }
    (Some(json!({"branch": name, "base_branch": br, "base_sha": sha, "since": now(), "dirty": dirty})), None)
}

/// At the start of each prompt: this project's trusted commits nobody has kept or discarded yet, those made since the last prompt marked NEW.
pub fn checkpoint_highlight() {
    let mut t = vget(&load_json(Path::new(&trust_path()), json!({})), &trust_key()).clone();
    let cp = vget(&t, "checkpoint").clone();
    if !truthy(&cp) {
        return;
    }
    let br = vtext(&cp["branch"]);
    let (code, head, _) = run_git(&["rev-parse", "--verify", "--quiet", &format!("refs/heads/{br}")]);
    if code != 0 {
        return;
    }
    let base_sha = vtext(vget(&cp, "base_sha"));
    let log: Vec<String> = run_git(&["log", "--format=%h %s", &format!("{base_sha}..{br}")]).1.lines().filter(|l| !l.trim().is_empty()).map(String::from).collect();
    let seen = vtext(vget(&cp, "seen_head"));
    let first = |l: &String| l.split_whitespace().next().unwrap_or("").to_string();
    let new: HashSet<String> = if !seen.is_empty() { run_git(&["log", "--format=%h", &format!("{seen}..{br}")]).1.split_whitespace().map(String::from).collect() } else { log.iter().map(first).collect() };
    let state = trust_state(&t);
    println!("=== UNREVIEWED TRUSTED WORK: {} commit(s) on branch {br} since {} at {} ({state}); tell the user in your reply and point out the NEW ones; only they review it, at their terminal: {}, which shows it and asks keep, discard or roll back (menu 8, then r, opens the same) ===", log.len(), vtext(vget(&cp, "base_branch")), sha7(&base_sha), ready_command("--trust review"));
    for l in log.iter().take(10) {
        println!("  {} {l}", if new.contains(&first(l)) { "NEW" } else { "   " });
    }
    if log.len() > 10 {
        println!("  ... {} more: --trust review lists them all", log.len() - 10);
    }
    if head != seen {
        t["checkpoint"]["seen_head"] = json!(head);
        save_trust(&trust_key(), Some(t));
    }
}

/// Earlier trusted work the project's current branch does not have. -> [(branch, commits, last commit line)].
pub fn trust_old_branches(skip: Option<&str>) -> Vec<(String, i64, String)> {
    let mut found = vec![];
    for b in run_git(&["for-each-ref", "--format=%(refname:short)", "refs/heads/trust/"]).1.lines() {
        let b = b.trim();
        if b.is_empty() || Some(b) == skip {
            continue;
        }
        let n = run_git(&["rev-list", "--count", &format!("HEAD..{b}")]).1.trim().to_string();
        if let Ok(k) = n.parse::<i64>() {
            if k > 0 {
                found.push((b.to_string(), k, run_git(&["log", "-1", "--format=%ad %s", "--date=format:%m-%d %H:%M", b]).1.trim().to_string()));
            }
        }
    }
    found
}

/// Merge an earlier discarded trust branch into the current branch (m), or delete it for good after a y (x).
pub fn trust_old_act(word: &str, branch: &str, count: i64, cp: &Value) {
    if word == "x" {
        let ans = ask_line(&format!("  delete {branch} and its {count} commit(s) for good? y/n: ")).unwrap_or_default().to_lowercase();
        if ans != "y" && ans != "yes" {
            println!("  Nothing changed.");
            return;
        }
        let (code, out, err) = run_git(&["branch", "-D", branch]);
        println!("{}", if code == 0 { format!("DELETED: branch {branch}") } else { format!("  [FAILED] {}", tail300(&err, &out)) });
        return;
    }
    if truthy(cp) {
        println!("  [REFUSED] keep or discard the current checkpoint first (k or d), so the earlier work merges into {} itself. Nothing changed.", vtext(vget(cp, "base_branch")));
        return;
    }
    let cur = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1.trim().to_string();
    if cur.starts_with("trust/") || cur == "HEAD" {
        println!("  [REFUSED] the project is on {cur}: switch to your own branch first. Nothing changed.");
        return;
    }
    if !git_dirty().is_empty() {
        println!("  [REFUSED] there are uncommitted changes on {cur}: commit or remove them first. Nothing changed.");
        return;
    }
    let (code, out, err) = run_git(&["merge", "--no-edit", branch]);
    if code != 0 {
        println!("  [MERGE CONFLICT] {branch} did not merge cleanly into {cur}: resolve it, or run git merge --abort; the branch {branch} is untouched. {}", tail300(&err, &out));
        return;
    }
    run_git(&["branch", "-d", branch]);
    println!("KEPT: {branch} merged into {cur}, and its branch deleted");
}

fn trust_live(t: &Value) -> bool {
    truthy(vget(t, "session")) && (vget(t, "until").is_null() || py_float(&t["until"]) > now())
}

/// --trust review, the user's one screen for trusted work: it lists the checkpoint and earlier discarded trust branches, then asks keep, discard, roll back, merge or delete earlier work, or quit.
pub fn checkpoint_review(data: Value, key: &str) {
    // Comment (decision): the desk tab answers a review with one key, passed in LLM_HARNESS_REVIEW_CHOICE: it is the first answer, and the review ends after acting on it instead of asking again
    let mut pre = env("LLM_HARNESS_REVIEW_CHOICE");
    std::env::remove_var("LLM_HARNESS_REVIEW_CHOICE");
    let once = pre.is_some();
    let mut data = data;
    loop {
        let mut cp = vget(vget(&data, key), "checkpoint").clone();
        let cur = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1.trim().to_string();
        let (mut commits, mut choices, mut live): (Vec<(String, String)>, Vec<(String, String)>, bool) = (vec![], vec![], false);
        // Comment (decision): owner 2026-12-15: the record named trust/msg-visibility-20261215-170617, a branch git no longer had, so every keep tried to switch to it and was refused, and the install was blocked with it; a gone branch holds nothing to review, so its record is cleared
        if truthy(&cp) && run_git(&["rev-parse", "--verify", "--quiet", &format!("refs/heads/{}", vtext(vget(&cp, "branch")))]).0 != 0 {
            println!("CHECKPOINT {}: git no longer has this branch (kept or deleted earlier), so there is nothing of it to review; its record is cleared", py_str(vget(&cp, "branch")));
            let mut whole = load_json(Path::new(&trust_path()), json!({}));
            if let Some(o) = whole.get_mut(key).and_then(|v| v.as_object_mut()) {
                o.remove("checkpoint");
            }
            let _ = save_json(Path::new(&trust_path()), &whole);
            if let Some(o) = data.get_mut(key).and_then(|v| v.as_object_mut()) {
                o.remove("checkpoint");
            }
            cp = Value::Null;
        }
        if truthy(&cp) {
            let (br, base, base_sha) = (vtext(&cp["branch"]), vtext(&cp["base_branch"]), vtext(&cp["base_sha"]));
            println!("CHECKPOINT {br}, started from {base} at {} on {} (the project is on {cur}):", sha7(&base_sha), strftime("%Y-%m-%d %H:%M", &localtime(py_float(vget(&cp, "since")))));
            for row in run_git(&["log", "--format=%H %h %ad %s", "--date=format:%m-%d %H:%M", &format!("{base_sha}..{br}")]).1.lines() {
                if !row.trim().is_empty() {
                    let (a, b) = row.split_once(' ').unwrap_or((row, ""));
                    commits.push((a.to_string(), b.to_string()));
                }
            }
            for (i, (_, rest)) in commits.iter().enumerate() {
                println!("  {}) {rest}", commits.len() - i);
            }
            println!("{}", if !commits.is_empty() { format!("  0) the start, {} on {base}", sha7(&base_sha)) } else { "  (no commits yet)".to_string() });
            let stat = run_git(&["diff", "--stat", &base_sha, &br]).1;
            if !stat.is_empty() {
                println!("{stat}");
            }
            let dirty = if cur == br { git_dirty() } else { vec![] };
            if !dirty.is_empty() {
                println!("  uncommitted, in no commit yet:\n{}", dirty.iter().map(|l| format!("    {l}")).collect::<Vec<_>>().join("\n"));
            }
            choices.push(("k".into(), format!("keep it (merge into {base})")));
            choices.push(("d".into(), format!("discard it (back to {base}; the work stays on {br})")));
            let t = vget(&data, key).clone();
            live = trust_live(&t);
            if live {
                choices.insert(1, ("c".into(), format!("keep it and go on trusting {} (a new checkpoint from {base})", py_str(&t["session"]))));
            }
            choices.insert(if live { 2 } else { 1 }, ("p".into(), format!("keep it and push {base}{}", if live { format!(", then go on trusting {}", py_str(&t["session"])) } else { String::new() })));
            if !commits.is_empty() {
                choices.push(("r <n>".into(), "roll back to commit n (later ones go to a backup branch)".into()));
            }
        } else {
            println!("  no checkpoint in this project now: one starts when you switch trust on in a git project");
        }
        let skip = if truthy(&cp) { Some(vtext(&cp["branch"])) } else { None };
        let old = trust_old_branches(skip.as_deref());
        if !old.is_empty() {
            println!("EARLIER TRUSTED WORK that {cur} does not have (discarded checkpoints, rollback backups):");
            for (i, (b, n, last)) in old.iter().enumerate() {
                println!("  b{}) {b}: {n} commit(s), last {last}", i + 1);
            }
            choices.push(("m b<n>".into(), format!("merge that work into {}", if truthy(&cp) { format!("{} (after k or d)", vtext(&cp["base_branch"])) } else { cur.clone() })));
            choices.push(("x b<n>".into(), "delete that branch".into()));
        }
        if choices.is_empty() {
            return;
        }
        if let Some(rec) = if truthy(&cp) { review_recommendation(key, &vtext(&cp["branch"])) } else { None } {
            println!("  RECOMMENDED by chat {}: {} | {}", if truthy(vget(&rec, "session")) { py_str(&rec["session"]) } else { "-".into() }, py_str(vget(&rec, "key")), vtext(vget(&rec, "why")));
        }
        // Comment (decision): the review asks instead of handing the user more flags; a run with prompts off (LLM_HARNESS_NO_PROMPT) only lists
        if env("LLM_HARNESS_NO_PROMPT").map(|v| !v.is_empty()).unwrap_or(false) {
            println!("  -> run --trust review at your terminal to choose: {}", choices.iter().map(|(k, w)| format!("{k} {w}")).collect::<Vec<_>>().join("; "));
            return;
        }
        println!("  choose one:");
        for (k, w) in choices.iter().chain(std::iter::once(&("q".to_string(), "quit".to_string()))) {
            println!("    {k:<6} {w}");
        }
        let ans = match pre.take() {
            Some(a) => {
                println!("choose: {a}");
                Some(a)
            }
            None => ask_line("choose: "),
        };
        let Some(ans) = ans.filter(|a| !["", "q", "quit"].contains(&a.to_lowercase().as_str())) else { return };
        let low = ans.to_lowercase();
        let parts: Vec<&str> = low.split_whitespace().collect();
        let (verb, arg) = (parts.first().copied().unwrap_or(""), parts.get(1).copied().unwrap_or(""));
        let has_cp = truthy(&cp);
        if has_cp && live && verb == "c" {
            // Comment (decision): c leaves a fresh, empty checkpoint with trust on, so there is nothing left to judge; asking again made one c look like a loop
            keep_and_trust(&data, key, false, true);
            return;
        }
        if has_cp && verb == "p" {
            // Comment (decision): the push is the user's own act at the terminal; p saves them a keep, a separate push script and a fresh --trust in a row
            keep_and_trust(&data, key, true, live);
            return;
        } else if has_cp && ["k", "keep", "d", "discard"].contains(&verb) {
            checkpoint_act(&mut data, key, if verb.starts_with('k') { "keep" } else { "discard" }, &[]);
        } else if has_cp && !commits.is_empty() && (verb == "r" || verb == "rollback") && arg.parse::<usize>().map(|n| n <= commits.len()).unwrap_or(false) {
            let n: usize = arg.parse().unwrap();
            let target = if n > 0 { commits[commits.len() - n].0.clone() } else { vtext(&cp["base_sha"]) };
            checkpoint_act(&mut data, key, "rollback", &[target]);
        } else if !old.is_empty() && (verb == "m" || verb == "x") && arg.trim_start_matches('b').parse::<usize>().map(|i| i >= 1 && i <= old.len()).unwrap_or(false) {
            let (b, n, _) = &old[arg.trim_start_matches('b').parse::<usize>().unwrap() - 1];
            trust_old_act(verb, b, *n, &cp);
        } else {
            println!("  [NOT UNDERSTOOD] {ans}: type one of the choices above");
        }
        data = load_json(Path::new(&trust_path()), json!({}));
        println!();
        if once {
            return;
        }
    }
}

pub fn review_busy_path() -> String {
    join(&[&home_dir(), "review_busy.json"])
}

#[cfg(test)]
pub type KeepAndTrustHook = Box<dyn FnMut(&Value, &str, bool, bool) + Send>;
#[cfg(test)]
pub static TEST_KEEP_AND_TRUST_NOW: std::sync::Mutex<Option<KeepAndTrustHook>> = std::sync::Mutex::new(None);

/// Review choices c and p: keep_and_trust_now, marked in review_busy.json while it runs, so a chat's script that arrives in that moment waits for it.
pub fn keep_and_trust(data: &Value, key: &str, push: bool, trust_again: bool) {
    // Comment (decision): a chat's run landed while the owner's p was merging, pushing and installing with trust switched off, saw NOT TRUSTED and an unpushed commit, and told the owner they had pressed k and switched trust off (2026-12-12); the mark lets that run wait for the keep to end
    struct ClearMark(String);
    impl Drop for ClearMark {
        fn drop(&mut self) {
            let mut marks = load_json(Path::new(&review_busy_path()), json!({}));
            if let Some(o) = marks.as_object_mut() {
                o.remove(&self.0);
            }
            let _ = save_json(Path::new(&review_busy_path()), &marks);
        }
    }
    install_later();
    KEEP_TIMES.lock().unwrap_or_else(|e| e.into_inner()).clear();
    {
        let mut marks = load_json(Path::new(&review_busy_path()), json!({}));
        if !marks.is_object() {
            marks = json!({});
        }
        marks[key] = json!({"since": now(), "pid": std::process::id(), "branch": vget(vget(vget(data, key), "checkpoint"), "base_branch")});
        let _ = save_json(Path::new(&review_busy_path()), &marks);
        let _clear = ClearMark(key.to_string());
        keep_and_trust_now(data, key, push, trust_again);
    }
    // Comment (order): trust is back and the mark is gone, so the chat and its workers go on while this installs
    let t = now();
    install_kept();
    keep_time("install", t);
    let line = keep_times_line(&std::mem::take(&mut *KEEP_TIMES.lock().unwrap_or_else(|e| e.into_inner())));
    if !line.is_empty() {
        println!("{line}");
    }
}

/// The seconds each step of the keep running now took, in order.
static KEEP_TIMES: std::sync::Mutex<Vec<(&'static str, f64)>> = std::sync::Mutex::new(Vec::new());

fn keep_time(step: &'static str, since: f64) {
    KEEP_TIMES.lock().unwrap_or_else(|e| e.into_inner()).push((step, now() - since));
}

/// The line that says how long each step of a keep took ('' for none).
// Comment (decision): owner 2026-12-23: every kept review felt far too slow with no way to tell which step took the time
fn keep_times_line(steps: &[(&str, f64)]) -> String {
    if steps.is_empty() {
        return String::new();
    }
    format!("  [KEEP TIMES] {}", steps.iter().map(|(s, t)| format!("{s} {t:.1}s")).collect::<Vec<_>>().join(", "))
}

/// After a c or p: a sandbox the keep left running that trust did not take back is stopped, so no container runs that --trust off cannot see.
fn stop_unused_kept_sandbox(key: &str) {
    let Some((sess, img)) = crate::engine::r3::sandbox::KEEP_SANDBOX.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    let t = vget(&load_json(Path::new(&trust_path()), json!({})), key).clone();
    let taken = trust_live(&t) && py_str(vget(&t, "session")) == sess && vtext(vget(vget(&t, "sandbox"), "image")) == img;
    if !taken {
        println!("  [SANDBOX STOPPED] trust did not come back on for {sess}, so the sandbox kept for it is stopped");
        crate::engine::r3::sandbox::sandbox_stop();
    }
}

/// How long a review's mark counts at most, so a process id that Windows gave to another program never holds a chat for good.
const REVIEW_MAX_S: f64 = 3600.0;

fn mark_runs(rec: &Value) -> bool {
    truthy(rec) && now() - py_float(vget(rec, "since")) <= REVIEW_MAX_S && pid_alive(py_int(vget(rec, "pid")))
}

fn names_branch(reference: &str, branch: &str) -> bool {
    !branch.is_empty() && (reference == branch || reference.strip_prefix("origin/") == Some(branch))
}

/// Before a merge of `reference`: while the user's keep with c or p of work for that branch runs, wait until it ends.
// Comment (decision): owner 2026-12-23: the desk ran 'merge the branch into main' seconds before the p on that branch had pushed, so it merged nothing and the owner had to approve it twice
pub fn merge_wait(reference: &str) {
    let start = now();
    let busy = || load_json(Path::new(&review_busy_path()), json!({})).as_object().is_some_and(|o| o.values().any(|r| names_branch(reference, &vtext(vget(r, "branch"))) && mark_runs(r)));
    while busy() && now() - start <= REVIEW_MAX_S {
        if now() - start < 0.1 {
            crate::engine::common::print(&format!("  [WAITING] the user's keep of work for {reference} still runs; the merge starts when it has ended"));
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
}

/// Trusted work for the branch `reference` names that still waits for its review: (folder, commits).
pub fn unreviewed_for(reference: &str) -> Option<(String, i64)> {
    let all = load_json(Path::new(&trust_path()), json!({}));
    all.as_object()?.iter().find_map(|(folder, t)| {
        let cp = vget(t, "checkpoint");
        let (base, work) = (vtext(vget(cp, "base_branch")), vtext(vget(cp, "branch")));
        if work.is_empty() || !names_branch(reference, &base) {
            return None;
        }
        let (rc, n, _) = run_git(&["rev-list", "--count", &format!("refs/heads/{base}..refs/heads/{work}")]);
        n.trim().parse().ok().filter(|n| rc == 0 && *n > 0).map(|n| (folder.clone(), n))
    })
}

/// Agent mode, before a chat's script runs: while the user's keep with c or p runs for this project, wait until it ends; a script that only reads does not wait. -> whether the script may run.
// Comment (decision): owner 2026-12-23: after two minutes the script went on without trust, so it asked the user for a y in the very tab whose keys the running review held; and a review of over ten minutes counted as ended
pub fn review_wait(needs_trust: bool) -> bool {
    if !agent_mode() {
        return true;
    }
    let key = norm_real_path(".");
    // Comment (decision): a worker's trust follows its leader's, so its script waits for the leader's review as well; workers took the pause for the end of trust, reported BLOCKED and stopped (2026-12-22)
    let lead = vtext(vget(vget(vget(&load_json(Path::new(&trust_path()), json!({})), &key), "worker_of"), "key"));
    let start = now();
    let mut whose = "this chat's";
    loop {
        let marks = load_json(Path::new(&review_busy_path()), json!({}));
        let runs = |k: &str| {
            !k.is_empty() && mark_runs(vget(&marks, k))
        };
        if !runs(&key) {
            if !runs(&lead) {
                break;
            }
            whose = "your leader's";
        }
        if !needs_trust {
            crate::engine::common::print(&format!("  [REVIEW RUNNING] the user is keeping {whose} work in --trust review, which switches trust off only until it ends (so NOT TRUSTED below is temporary); this script only reads, so it did not wait"));
            return true;
        }
        if now() - start > env("LLM_HARNESS_REVIEW_WAIT").and_then(|v| v.parse().ok()).unwrap_or(REVIEW_MAX_S) {
            crate::engine::common::print(&format!("  [REVIEW STILL RUNNING] the user is keeping {whose} work in --trust review and it has not ended, so nothing of this script ran and the user was not asked: send it again later; they have nothing to do"));
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    if now() - start >= 0.5 {
        crate::engine::common::print(&format!("  [WAITED {}s] the user was keeping {whose} work in --trust review (c or p switch trust off for the merge and the push, then on again); it has ended, so this script runs with trust as it stands now", (now() - start) as i64));
    }
    true
}

/// Review choices c and p: keep the checkpoint, push the branch it merged into (p), then switch trust straight back on for the same chat with a new checkpoint.
pub fn keep_and_trust_now(data: &Value, key: &str, push: bool, trust_again: bool) {
    #[cfg(test)]
    if let Some(f) = TEST_KEEP_AND_TRUST_NOW.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        f(data, key, push, trust_again);
        return;
    }
    let t = vget(data, key).clone();
    *PUSH_PENDING.lock().unwrap() = if push { vec![true] } else { vec![] };
    let sess = py_str(vget(&t, "session"));
    let img = vtext(vget(vget(&t, "sandbox"), "image"));
    if trust_again && trust_live(&t) && !img.is_empty() {
        *crate::engine::r3::sandbox::KEEP_SANDBOX.lock().unwrap_or_else(|e| e.into_inner()) = Some((sess.clone(), img.clone()));
    }
    // Comment (invariant): however this ends (a failed merge or push, a refusal of trust), a sandbox kept for the trust that did not come back is stopped; a failed merge gives the trust back, sandbox and all
    struct StopUnused(String);
    impl Drop for StopUnused {
        fn drop(&mut self) {
            stop_unused_kept_sandbox(&self.0);
        }
    }
    let _unused = StopUnused(key.to_string());
    let mut d = data.clone();
    let t0 = now();
    checkpoint_act(&mut d, key, "keep", &[]);
    keep_time("merge", t0);
    if truthy(vget(vget(&load_json(Path::new(&trust_path()), json!({})), key), "checkpoint")) {
        return;
    }
    // Comment (decision): p trusted the chat again on a new checkpoint after GitHub rejected the push, so the user's pull then ran on the checkpoint branch, which has no upstream, and failed (2026-12-07); a push that did not go through leaves trust off on the user's branch, where the pull belongs
    if push {
        let t1 = now();
        let pushed = push_after_keep();
        keep_time("push", t1);
        if !pushed {
            if trust_again {
                println!("  [TRUST LEFT OFF] the push did not go through, so {sess} stays untrusted and the project stays on {} with the kept work: bring in what the remote has with a script holding @GIT_PULL (@GIT_PULL rebase or @GIT_PULL merge when it says the branch diverged) and @GIT_PUSH, then switch trust on again with --trust {sess}", run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1.trim());
            }
            return;
        }
    }
    if !trust_again {
        return;
    }
    let mut args = vec![sess];
    if !vget(&t, "until").is_null() {
        args.push(format!("{:.4}", ((py_float(&t["until"]) - now()) / 3600.0).max(0.001)));
    }
    if !img.is_empty() {
        args.push("--sandbox".into());
        args.push(img);
    }
    let t2 = now();
    run_cli_as(trust_cli, "--trust", &args);
    keep_time("trust again", t2);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_bits() {
        assert_eq!(sha7("abcdef0123"), "abcdef0");
        assert_eq!(tail300("", "out"), "out");
        assert!(trust_live(&json!({"session": "s"})) && !trust_live(&json!({"session": "s", "until": 1.0})) && !trust_live(&json!({})));
        assert_eq!(keep_times_line(&[]), "");
        assert_eq!(keep_times_line(&[("merge", 1.24), ("push", 0.0), ("trust again", 12.06)]), "  [KEEP TIMES] merge 1.2s, push 0.0s, trust again 12.1s");
    }

    #[test]
    fn a_sandbox_kept_for_trust_that_did_not_come_back_is_stopped() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        use crate::engine::r3::sandbox::{KEEP_SANDBOX, TEST_DOCKER_RUN};
        let home = std::env::temp_dir().join(format!("review-sb-home-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        crate::storage::make_dirs(&home).unwrap();
        let old_home = std::env::var("LLM_HARNESS_HOME").ok();
        #[allow(unused_unsafe)]
        unsafe {
            std::env::set_var("LLM_HARNESS_HOME", &home);
        }
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let c = calls.clone();
        *TEST_DOCKER_RUN.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(move |args, _t| {
            c.lock().unwrap().push(args.join(" "));
            (Some(0), String::new())
        }));
        let mut got = vec![];
        for rec in [json!({}), json!({"k": {"checkpoint": {"branch": "main"}}}), json!({"k": {"session": "w", "until": null, "sandbox": {"image": "py:3"}}}), json!({"k": {"session": "w", "until": null, "sandbox": null}})] {
            std::fs::write(trust_path(), rec.to_string()).unwrap();
            *KEEP_SANDBOX.lock().unwrap() = Some(("w".into(), "py:3".into()));
            calls.lock().unwrap().clear();
            push_capture();
            stop_unused_kept_sandbox("k");
            let _ = pop_capture();
            got.push((calls.lock().unwrap().iter().any(|l| l.starts_with("rm -f")), KEEP_SANDBOX.lock().unwrap().is_none()));
        }
        calls.lock().unwrap().clear();
        stop_unused_kept_sandbox("k");
        let unmarked = calls.lock().unwrap().is_empty();
        *TEST_DOCKER_RUN.lock().unwrap_or_else(|e| e.into_inner()) = None;
        #[allow(unused_unsafe)]
        unsafe {
            match &old_home {
                Some(h) => std::env::set_var("LLM_HARNESS_HOME", h),
                None => std::env::remove_var("LLM_HARNESS_HOME"),
            }
        }
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!(got, vec![(true, true), (true, true), (false, true), (true, true)], "no trust, trust left off (failed push), trust back with the sandbox, trust back without it");
        assert!(unmarked, "with no keep mark nothing is stopped");
    }
}
