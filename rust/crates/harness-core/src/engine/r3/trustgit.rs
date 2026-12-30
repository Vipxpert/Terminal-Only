// /llm_harness/rust/crates/harness-core/src/engine/r3/trustgit.rs
// harness.py 18000-18176: the user's trust for this run, a trusted chat's @GIT_PULL, the uncommitted-file snapshots, the checkpoint's leftovers, installing git, and the snapshot repository before trust starts.

use super::stubs::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;
use std::sync::LazyLock;

/// The user's trust for this run, or Null: an auto-shell run from the one host chat the user trusted at their terminal for this project, before it ends.
pub fn trust_for(session: &str) -> Value {
    if session.is_empty() || !agent_mode() {
        return Value::Null;
    }
    let mut t = vget(&load_json(Path::new(&trust_path()), json!({})), &trust_key()).clone();
    let hid = host_session_id();
    if truthy(&t) && truthy(vget(&t, "worker_of")) {
        t = worker_trust(&t, &hid, session).unwrap_or(Value::Null);
    }
    // Comment (invariant): trust follows the host's own session id from the environment, which a script cannot set, never the @SESSION name a script can claim; a session ended and started again under the same name is a new chat and is not trusted
    if !truthy(&t) || hid.is_empty() || t["host_session_id"] != hid.as_str() || t["session"] != session || (!vget(&t, "until").is_null() && py_float(&t["until"]) <= now()) {
        return Value::Null;
    }
    let rec = vget(&load_json(Path::new(&sessions_path()), json!({})), session).clone();
    if !truthy(&rec) || py_float(vget(&rec, "created")) > py_float(vget(&t, "since")) {
        return Value::Null;
    }
    // Comment (invariant): a trusted chat commits only on its checkpoint branch, so once the project is on another branch (the user switched, kept or discarded) the trust no longer applies
    let cp = vget(&t, "checkpoint");
    if truthy(cp) && run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1 != vtext(vget(cp, "branch")) {
        return Value::Null;
    }
    t
}

fn last_line(err: &str, out: &str, rc: i32) -> String {
    let s = if !err.is_empty() { err } else { out };
    if s.is_empty() { format!("exit code {rc}") } else { s.lines().last().unwrap_or("").to_string() }
}

/// Resolved upstream target for a trust checkpoint's base branch.
#[derive(Debug, Clone, PartialEq, Eq)]
struct BaseUpstream {
    up: String,
    inferred: bool,
    note: Option<String>,
}

/// Remote to check for `<remote>/<base>` when `base` has no upstream set: `branch.<base>.remote`, else `origin` if present, else the sole configured remote.
fn fallback_remote(base: &str) -> Option<String> {
    let (rc, r, _) = run_git(&["config", &format!("branch.{base}.remote")]);
    if rc == 0 {
        let r = r.trim();
        if !r.is_empty() && r != "." {
            return Some(r.to_string());
        }
    }
    let (rc, out, _) = run_git(&["remote"]);
    if rc != 0 {
        return None;
    }
    let remotes: Vec<String> = out.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
    if remotes.iter().any(|r| r == "origin") {
        Some("origin".to_string())
    } else if remotes.len() == 1 {
        Some(remotes[0].clone())
    } else {
        None
    }
}

/// Remote name for a configured upstream ref `cfg_up` of `base`: `branch.<base>.remote`, else the prefix before `/`, else `fallback_remote`.
fn remote_of(base: &str, cfg_up: &str) -> Option<String> {
    let (rc, r, _) = run_git(&["config", &format!("branch.{base}.remote")]);
    if rc == 0 {
        let r = r.trim();
        if !r.is_empty() && r != "." {
            return Some(r.to_string());
        }
        if r == "." {
            return fallback_remote(base);
        }
    }
    cfg_up.split_once('/').map(|(r, _)| r.to_string()).filter(|r| !r.is_empty()).or_else(|| fallback_remote(base))
}

/// Pick the remote-tracking branch for checkpoint base branch `base` after fetching `remote`.
// Comment (decision): 2026-12-30: a local branch created from origin/main (e.g. cli-redesign) keeps branch.<base>.merge=refs/heads/main even after origin/<base> is pushed from another computer, so {base}@{u} reported "already up to date with origin/main" while origin/<base> had 110 new commits; prefer <remote>/<base> whenever it exists on the remote, fall back to {base}@{u} when it does not, and never move refs/heads/<base> when pulling from an inferred remote branch
fn resolve_base_upstream(base: &str, remote: &str, cfg_up: Option<&str>) -> Result<BaseUpstream, String> {
    let same = format!("{remote}/{base}");
    let same_exists = run_git(&["rev-parse", "--verify", "--quiet", &format!("refs/remotes/{same}")]).0 == 0;
    match cfg_up {
        Some(u) if u == same => Ok(BaseUpstream { up: u.to_string(), inferred: false, note: None }),
        Some(u) if same_exists => Ok(BaseUpstream {
            up: same.clone(),
            inferred: true,
            note: Some(format!("{base} tracks {u}, comparing with remote branch {same} instead")),
        }),
        Some(u) => Ok(BaseUpstream {
            up: u.to_string(),
            inferred: false,
            note: Some(format!("no remote branch {same} exists; comparing with {u} (the upstream of {base})")),
        }),
        None if same_exists => Ok(BaseUpstream {
            up: same.clone(),
            inferred: true,
            note: Some(format!("{base} has no upstream set; comparing with remote branch {same}")),
        }),
        None => Err(format!("the user's branch {base} has no upstream to pull from and no remote branch {same} exists")),
    }
}

/// Read-only upstream lookup for a checkpoint's base branch (no fetch): prefers `<remote>/<base>` when fetched, else `{base}@{u}`.
pub fn checkpoint_base_upstream(base: &str) -> Option<String> {
    let (rc_u, raw_up, _) = run_git(&["rev-parse", "--abbrev-ref", "--symbolic-full-name", &format!("{base}@{{u}}")]);
    let cfg_up = if rc_u == 0 && !raw_up.trim().is_empty() { Some(raw_up.trim().to_string()) } else { None };
    let remote = match &cfg_up {
        Some(u) => remote_of(base, u),
        None => fallback_remote(base),
    };
    match remote {
        Some(r) => resolve_base_upstream(base, &r, cfg_up.as_deref()).ok().map(|b| b.up),
        None => cfg_up,
    }
}

/// A trusted chat's @GIT_PULL: fast-forward the checkpoint to its base branch's upstream (or `<remote>/<base>` when present) while it holds no commits of its own; 'merge' merges a clean divergence. -> True when pulled or already up to date.
pub fn trusted_pull(t: &mut Value, mode: &str) -> bool {
    crate::engine::r1::footer_git::upstream_forget();
    let mut cp = vget(t, "checkpoint").clone();
    let base = vtext(vget(&cp, "base_branch"));
    if base.is_empty() || g(&MODE) != "git" {
        println!("  [PULL REFUSED] this trusted chat has no checkpoint branch to pull into. Nothing changed.");
        return false;
    }
    let (rc_u, raw_up, _) = run_git(&["rev-parse", "--abbrev-ref", "--symbolic-full-name", &format!("{base}@{{u}}")]);
    let cfg_up = if rc_u == 0 && !raw_up.trim().is_empty() { Some(raw_up.trim().to_string()) } else { None };
    let remote = match &cfg_up {
        Some(u) => remote_of(&base, u),
        None => fallback_remote(&base),
    };
    let why = match &remote {
        None => format!("the user's branch {base} has no upstream to pull from and no remote is configured to check for {base}"),
        Some(_) => repo_guard("pulling", None, None),
    };
    if !why.is_empty() {
        println!("  [PULL REFUSED] {why}. Nothing changed.");
        return false;
    }
    let remote = remote.unwrap();
    let fetch_label = cfg_up.clone().unwrap_or_else(|| format!("{remote}/{base}"));
    let (rc, out, err) = run_git_network(&["fetch", "--quiet", &remote], Some(60.0), None);
    if rc != 0 {
        println!("  [PULL FAILED] could not fetch {fetch_label}: {}. Nothing changed.", last_line(&err, &out, rc));
        return false;
    }
    let resolved = match resolve_base_upstream(&base, &remote, cfg_up.as_deref()) {
        Ok(r) => r,
        Err(why) => {
            println!("  [PULL REFUSED] {why}. Nothing changed.");
            return false;
        }
    };
    if let Some(note) = &resolved.note {
        println!("  ({note})");
    }
    let up = resolved.up;
    let (ahead, behind) = count_pair(&format!("HEAD...{up}"));
    if behind == 0 {
        println!("  [PULL] already up to date with {up}");
        return true;
    }
    let base_sha = vtext(vget(&cp, "base_sha"));
    let own = run_git(&["log", "--format=%h", &format!("{base_sha}..HEAD")]).1.split_whitespace().count();
    // Comment (invariant): the review lists base_sha..checkpoint as the chat's work, so a trusted pull runs only while that range is empty and then moves base_sha to the new head; pulling onto the chat's own commits would mix the user's commits into what they review, so it waits for the user
    if own > 0 {
        return memory_pull(t, cp, &base, &base_sha, &up, own, behind, resolved.inferred);
    }
    if ahead > 0 {
        let (rc, out, _) = run_git(&["merge-tree", "--write-tree", "--name-only", "HEAD", &up]);
        let mut clash: Vec<String> = vec![];
        // Comment (constraint): with --name-only, merge-tree prints the tree id, the conflicted paths, a blank line, then its informational messages; only the paths belong in the refusal
        if rc == 1 {
            for line in out.lines().skip(1) {
                if line.trim().is_empty() {
                    break;
                }
                clash.push(line.trim().to_string());
            }
        }
        // Comment (decision): the user's branch holding unpushed commits while GitHub has the user's own web edits is the usual case (seen 2026-12-05), so a clean merge is allowed; a rebase would rewrite the user's commits and a conflicting merge needs the user's judgment, so both wait
        if mode != "merge" || rc != 0 {
            let preview = if rc == 0 { "merging them would be clean".to_string() } else if rc == 1 { format!("merging them would conflict in: {}", clash.iter().take(8).cloned().collect::<Vec<_>>().join(", ")) } else { "this git cannot preview the merge".into() };
            println!("  [PULL REFUSED] {base} has {ahead} commit(s) {up} lacks and {up} has {behind} new one(s), so a fast-forward is impossible ({preview}). Nothing changed: {}", if rc == 0 { "send '@GIT_PULL merge' to merge them on the checkpoint" } else { "tell the user, who merges at their terminal" });
            return false;
        }
    }
    let files: Vec<String> = run_git(&["diff", "--name-only", &format!("HEAD...{up}")]).1.lines().map(String::from).collect();
    let parked = park_tokens(&files);
    let (rc, out, err) = if ahead > 0 { run_git(&["merge", "--no-edit", &up]) } else { run_git(&["merge", "--ff-only", &up]) };
    let tokens_note = if truthy(&parked) { unpark_tokens(&parked, rc == 0) } else { String::new() };
    if rc != 0 {
        println!("  [PULL FAILED] could not pull {up}: {}. Nothing changed.", last_line(&err, &out, rc));
        return false;
    }
    let head = run_git(&["rev-parse", "HEAD"]).1.trim().to_string();
    // Comment (decision): when pulling from base's explicitly configured upstream, the user's branch moves too (only from the commit the checkpoint started at) so a discard in --trust review does not drop pulled commits; when pulling from an inferred same-name remote branch, never move the user's base branch itself
    let moved = !resolved.inferred && run_git(&["update-ref", &format!("refs/heads/{base}"), &head, &base_sha]).0 == 0;
    cp["base_sha"] = json!(head);
    t["checkpoint"] = cp.clone();
    save_trust(&trust_key(), Some(t.clone()));
    println!("  [PULLED] {} {behind} commit(s) from {up} into the checkpoint {}{}; the review still lists only this chat's own commits", if ahead > 0 { "merged" } else { "fast-forwarded" }, vtext(vget(&cp, "branch")), if moved { format!(" and the user's {base}") } else { String::new() });
    if !tokens_note.is_empty() {
        println!("  -> tokens.json: the local token counts were set aside for the pull and {tokens_note} (still uncommitted)");
    }
    true
}

/// Whether head changes, against base, only the harness's own memory files (storage::in_memory_dir): nothing else, so no changelog, trees or backlog.
pub fn memory_only(base: &str, head: &str) -> bool {
    // Comment (constraint): the net change, never 'git log --name-only': that lists no files for a merge commit, so a merge could bring in any file unseen, and the merge an earlier memory_pull made would refuse every later pull
    let (rc, out, _) = run_git(&["diff", "--name-only", base, head]);
    let names: Vec<&str> = out.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    rc == 0 && !names.is_empty() && names.iter().all(|n| crate::storage::in_memory_dir(n))
}

/// A trusted pull while the checkpoint holds `own` commits of its own: when they change only memory files, upstream is merged into the checkpoint and the user's branch moves only to the upstream commit itself, by fast-forward. -> True when pulled.
// Comment (decision): PM-469 (cli-redesign, 2026-12-24): the harness's notes and tokens commits made every trusted pull wait for a review; nothing may move the user's branch onto a commit they have not reviewed, notes included, so the memory commits stay on the checkpoint and base_sha becomes the upstream commit: the review and unreviewed_for still count them, and the pulled commits (ancestors of base_sha) are not shown as the chat's work
fn memory_pull(t: &mut Value, mut cp: Value, base: &str, base_sha: &str, up: &str, own: usize, behind: i64, inferred: bool) -> bool {
    if !memory_only(base_sha, "HEAD") {
        println!("  [PULL REFUSED] this checkpoint already holds {own} commit(s) of its own, so pulling {up} now would mix the user's commits into what they review. Nothing changed: tell the user, who keeps the work in --trust review (p keeps and pushes it), then the chat pulls.");
        return false;
    }
    let up_sha = run_git(&["rev-parse", up]).1.trim().to_string();
    let base_now = run_git(&["rev-parse", &format!("refs/heads/{base}")]).1.trim().to_string();
    let base_ok = inferred || base_now == base_sha;
    if !base_ok || run_git(&["merge-base", "--is-ancestor", base_sha, &up_sha]).0 != 0 {
        println!("  [PULL REFUSED] this checkpoint's {own} commit(s) of its own change only the harness's memory files, but {base} cannot fast-forward to {up}. Nothing changed: tell the user, who keeps the work in --trust review or merges at their terminal.");
        return false;
    }
    let (rc, out, _) = run_git(&["merge-tree", "--write-tree", "--name-only", "HEAD", &up_sha]);
    if rc != 0 {
        let clash: Vec<&str> = if rc == 1 { out.lines().skip(1).take_while(|l| !l.trim().is_empty()).map(str::trim).collect() } else { vec![] };
        println!("  [PULL REFUSED] this checkpoint's {own} commit(s) of its own change only the harness's memory files, but merging {up} into it would not be clean{}. Nothing changed: tell the user, who keeps the work in --trust review, then the chat pulls.", if clash.is_empty() { String::new() } else { format!(" (conflict in: {})", clash.join(", ")) });
        return false;
    }
    let files: Vec<String> = run_git(&["diff", "--name-only", &format!("HEAD...{up_sha}")]).1.lines().map(String::from).collect();
    let parked = park_tokens(&files);
    let msg = format!("Merge {up} into the checkpoint past the harness's own memory commits");
    let (rc, out, err) = run_git(&["merge", "--no-edit", "-m", &msg, &up_sha]);
    let tokens_note = if truthy(&parked) { unpark_tokens(&parked, rc == 0) } else { String::new() };
    if rc != 0 {
        println!("  [PULL FAILED] could not pull {up}: {}. Nothing changed.", last_line(&err, &out, rc));
        return false;
    }
    let moved = !inferred && run_git(&["update-ref", &format!("refs/heads/{base}"), &up_sha, base_sha]).0 == 0;
    cp["base_sha"] = json!(up_sha);
    t["checkpoint"] = cp.clone();
    save_trust(&trust_key(), Some(t.clone()));
    println!("  [PULLED] merged {behind} commit(s) from {up} into the checkpoint {}{}; its {own} commit(s) of the harness's memory files stay on it and in the review", vtext(vget(&cp, "branch")), if moved { format!(", and fast-forwarded the user's {base} to {up}") } else { String::new() });
    if !tokens_note.is_empty() {
        println!("  -> tokens.json: the local token counts were set aside for the pull and {tokens_note} (still uncommitted)");
    }
    true
}

fn porcelain_path(l: &str) -> String {
    l.chars().skip(3).collect::<String>().trim().trim_matches('"').to_string()
}

/// Changed and new files, leaving out the harness's own memory files, which change on every run.
pub fn git_dirty() -> Vec<String> {
    // Comment (decision): 2026-12-23 (cli-redesign, PM-171): around the memory folder's move a file under the other name counted as the chat's own work
    run_git(&["status", "--porcelain"]).1.lines().filter(|l| !l.trim().is_empty() && !crate::storage::in_memory_dir(&porcelain_path(l))).map(String::from).collect()
}

/// Every changed or new file now, by its path from the repository root -> a hash of its content ('' when deleted), leaving out the harness's own memory files.
pub fn dirty_snapshot() -> Value {
    let out = run_git(&["status", "--porcelain", "-uall"]).1;
    let top = run_git(&["rev-parse", "--show-toplevel"]).1.trim().to_string();
    let mut snap = Map::new();
    for l in out.lines() {
        let p = porcelain_path(l).split(" -> ").last().unwrap_or("").replace('\\', "/");
        if p.is_empty() || crate::storage::in_memory_dir(&p) {
            continue;
        }
        let h = std::fs::read(join(&[&top, &p])).map(|b| sha256_hex(&b)).unwrap_or_default();
        snap.insert(p, json!(h));
    }
    Value::Object(snap)
}

/// Uncommitted files on the checkpoint branch that are the user's, not the chat's -> sorted paths from the repository root.
pub fn checkpoint_leftovers(cp: &Value) -> Vec<String> {
    let snap = dirty_snapshot();
    let cur = snap.as_object().cloned().unwrap_or_default();
    let touched: BTreeSet<String> = run_git(&["diff", "--name-only", &vtext(vget(cp, "base_sha")), "HEAD"]).1.lines().map(String::from).collect();
    let start = vget(cp, "dirty");
    let mut out: Vec<String> = if start.is_null() {
        // Comment (decision): a checkpoint from before 3.20 kept no record of what was uncommitted when trust began, so its untracked files that no commit touched are taken as the user's: leaving the chat's stray file in place is visible in git status, while sweeping the user's files into the discarded branch hid them (docs/assets, 2026-12-07)
        let untracked: BTreeSet<String> = run_git(&["status", "--porcelain", "-uall"]).1.lines().filter(|l| l.starts_with("??")).map(|l| porcelain_path(l).replace('\\', "/").trim_end_matches('/').to_string()).collect();
        cur.keys().filter(|p| untracked.contains(*p) && !touched.contains(*p)).cloned().collect()
    } else {
        cur.iter().filter(|(p, h)| start.get(p.as_str()) == Some(h) && !touched.contains(*p)).map(|(p, _)| p.clone()).collect()
    };
    out.sort();
    out
}

/// Git on PATH, installed when missing (winget on Windows, Homebrew on macOS) -> None, or why it is still missing.
// Comment (workaround): Python's subprocess.run let the installer write to the terminal; the child here inherits the console the same way, outside the run's captured output
pub fn ensure_git() -> Option<String> {
    if which("git").is_some() {
        return None;
    }
    // Comment (decision): trust keeps its checkpoints in git, so a machine without git gets it installed when the user switches trust on or runs the installer, instead of a refusal they must act on; Linux package managers need root, so there it only says how
    if cfg!(windows) && which("winget").is_some() {
        println!("  git is not installed: installing it with winget (Git.Git)...");
        let _ = Command::new("winget").args(["install", "--id", "Git.Git", "-e", "--source", "winget", "--silent", "--accept-package-agreements", "--accept-source-agreements"]).status();
        let pf = env("ProgramFiles").filter(|v| !v.is_empty()).unwrap_or_else(|| r"C:\Program Files".into());
        for d in [join(&[&pf, "Git", "cmd"]), join(&[&env("LOCALAPPDATA").unwrap_or_default(), "Programs", "Git", "cmd"])] {
            if isfile(&join(&[&d, "git.exe"])) {
                std::env::set_var("PATH", format!("{d};{}", env("PATH").unwrap_or_default()));
                break;
            }
        }
    } else if cfg!(target_os = "macos") && which("brew").is_some() {
        println!("  git is not installed: installing it with Homebrew...");
        let _ = Command::new("brew").args(["install", "git"]).status();
    }
    if let Some(p) = which("git") {
        println!("  git installed: {p}");
        return None;
    }
    Some(format!("git is not installed and could not be installed automatically: {}", if cfg!(windows) { "install it from https://git-scm.com/download/win" } else { "install it with the system's package manager (sudo apt install git, sudo dnf install git) or from https://git-scm.com" }))
}

pub const TRUST_SNAPSHOT_IGNORES: &[&str] = &["node_modules/", ".venv/", "venv/", "__pycache__/"];

/// Python's getpass.getuser(): the first of LOGNAME, USER, LNAME, USERNAME.
fn getuser() -> String {
    ["LOGNAME", "USER", "LNAME", "USERNAME"].iter().filter_map(|k| env(k)).find(|v| !v.is_empty()).unwrap_or_default()
}

/// Python's socket.gethostname().
// Comment (workaround): std has no gethostname; COMPUTERNAME / HOSTNAME or the hostname file stand in
fn gethostname() -> String {
    ["COMPUTERNAME", "HOSTNAME"].iter().filter_map(|k| env(k)).find(|v| !v.is_empty()).unwrap_or_else(|| std::fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()).unwrap_or_default())
}

/// Before trust starts in a folder without git, or in a repository with no commit yet: a local repository on main and one snapshot commit. -> None, or why it could not be made.
pub fn trust_git_setup() -> Option<String> {
    static NONWORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\w.-]+").unwrap());
    if let Some(e) = ensure_git() {
        return Some(e);
    }
    let created = g(&MODE) != "git";
    // Comment (decision): commits here are local, so the only thing git needs is a name and email; the user's own identity is used when git has one, else this machine's user name, set in this repository alone, so nothing ever asks for credentials
    let mut ident: Option<String> = None;
    if run_git(&["config", "user.name"]).1.trim().is_empty() || run_git(&["config", "user.email"]).1.trim().is_empty() {
        let u = getuser();
        let who = NONWORD.replace_all(if u.is_empty() { "llm-harness" } else { &u }, "-").into_owned();
        let h = gethostname();
        ident = Some(format!("{who} <{who}@{}.local>", NONWORD.replace_all(if h.is_empty() { "localhost" } else { &h }, "-")));
    }
    if !created {
        if let Some(id) = &ident {
            if let Some((name, mail)) = id.strip_suffix('>').and_then(|s| s.split_once(" <")) {
                run_git(&["config", "user.name", name]);
                run_git(&["config", "user.email", mail]);
            }
        }
    }
    if created {
        git_init(ident.as_deref());
        if g(&MODE) != "git" {
            return Some("git init failed in this folder".into());
        }
        // Comment (decision): the repository was made by the harness for its checkpoints, so commit signing is off in it alone: a signing key prompt would stop the trusted chat's commits
        run_git(&["config", "commit.gpgsign", "false"]);
        let have: BTreeSet<String> = if isfile(".gitignore") { read_text(".gitignore").unwrap_or_default().split('\n').map(|l| l.trim().to_string()).collect() } else { BTreeSet::new() };
        let add: Vec<&str> = TRUST_SNAPSHOT_IGNORES.iter().filter(|p| !have.contains(**p)).copied().collect();
        if !add.is_empty() {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(".gitignore") {
                let _ = f.write_all(format!("\n# Installed or generated folders the trust snapshot leaves out\n{}\n", add.join("\n")).as_bytes());
            }
        }
    }
    if run_git(&["rev-parse", "--verify", "--quiet", "HEAD"]).0 == 0 {
        return None;
    }
    let loose: Vec<String> = run_git(&["ls-files", "--others", "--exclude-standard"]).1.lines().filter(|p| !p.trim().is_empty()).map(String::from).collect();
    let size: u64 = loose.iter().filter(|p| isfile(p)).map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)).sum();
    if loose.len() > 20000 || size > (1 << 30) {
        let mut tops: Vec<(String, usize)> = vec![];
        for p in &loose {
            let t = p.split('/').next().unwrap_or("").to_string();
            match tops.iter_mut().find(|(k, _)| *k == t) {
                Some(e) => e.1 += 1,
                None => tops.push((t, 1)),
            }
        }
        tops.sort_by(|a, b| b.1.cmp(&a.1));
        return Some(format!("the snapshot would hold {} files ({} MB), mostly in {}: add the generated or downloaded folders among them to .gitignore, then switch trust on again", loose.len(), size >> 20, tops.iter().take(5).map(|(k, n)| format!("{k} ({n})")).collect::<Vec<_>>().join(", ")));
    }
    run_git(&["add", "-A"]);
    let (code, out, err) = run_git(&["commit", "-q", "-m", "chore: snapshot of the project before trust"]);
    if code != 0 {
        let e = if !err.is_empty() { err } else { out };
        let c: Vec<char> = e.chars().collect();
        return Some(format!("the snapshot commit failed: {}", c[c.len().saturating_sub(300)..].iter().collect::<String>()));
    }
    println!("  [GIT] {} with one snapshot commit of {} file(s), so the trusted work has a checkpoint to start from and to return to; it is local only, with no remote and no sign-in", if created { "made this folder a git repository on main" } else { "gave this repository its first commit" }, loose.len());
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trustgit_bits() {
        assert_eq!(porcelain_path(" M \"a b.txt\""), "a b.txt");
        assert_eq!(last_line("", "", 3), "exit code 3");
        assert_eq!(last_line("e1\ne2", "o", 1), "e2");
        assert!(trust_for("").is_null());
    }

    /// trusted_pull on real repositories: a remote, the user's clone on a checkpoint branch with commits of its own, and an upstream commit pushed from another clone.
    #[test]
    fn a_pull_past_memory_only_commits() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("lh-mempull-{}", std::process::id()));
        let prev_cwd = std::env::current_dir().unwrap();
        let prev_home = std::env::var("LLM_HARNESS_HOME").ok();
        let git = |d: &Path, a: &[&str]| -> String {
            let o = Command::new("git").current_dir(d).args(a).output().unwrap();
            assert!(o.status.success(), "git {a:?}: {}", String::from_utf8_lossy(&o.stderr));
            String::from_utf8_lossy(&o.stdout).trim().to_string()
        };
        let write = |d: &Path, f: &str, s: &str| {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, s).unwrap();
        };
        const NOTE: &str = ".terminal-only/test-notes.md";
        assert!(crate::storage::in_memory_dir(NOTE));
        // -> (pulled, the review's subjects base_sha..checkpoint, whether base_sha is now the upstream commit, where the user's main is: "up", "base" or a sha)
        let run = |case: &str, own: &[(&str, &str)], local_main: bool, upstream: (&str, &str), again: bool| -> (bool, String, bool, String) {
            let r = root.join(case);
            let _ = std::fs::remove_dir_all(&r);
            std::fs::create_dir_all(&r).unwrap();
            let (bare, ws, other, home) = (r.join("remote.git"), r.join("ws"), r.join("other"), r.join("home"));
            std::fs::create_dir_all(&home).unwrap();
            git(&r, &["init", "-q", "--bare", "-b", "main", &bare.to_string_lossy()]);
            git(&r, &["clone", "-q", &bare.to_string_lossy(), &ws.to_string_lossy()]);
            git(&r, &["clone", "-q", &bare.to_string_lossy(), &other.to_string_lossy()]);
            for d in [&ws, &other] {
                git(d, &["config", "user.email", "t@example.com"]);
                git(d, &["config", "user.name", "T"]);
            }
            let _ = Command::new("git").current_dir(&ws).args(["checkout", "-q", "-b", "main"]).output();
            write(&ws, "a.txt", "one\n");
            write(&ws, NOTE, "n0\n");
            git(&ws, &["add", "-A"]);
            git(&ws, &["commit", "-q", "-m", "base"]);
            git(&ws, &["push", "-q", "-u", "origin", "main"]);
            if local_main {
                write(&ws, "local.txt", "l\n");
                git(&ws, &["add", "-A"]);
                git(&ws, &["commit", "-q", "-m", "the user's own unpushed commit"]);
            }
            let base_sha = git(&ws, &["rev-parse", "HEAD"]);
            git(&ws, &["checkout", "-q", "-b", "trust/s1"]);
            for (f, s) in own {
                write(&ws, f, s);
                git(&ws, &["add", "-A"]);
                git(&ws, &["commit", "-q", "-m", &format!("own: {f}")]);
            }
            git(&other, &["pull", "-q", "origin", "main"]);
            write(&other, upstream.0, upstream.1);
            git(&other, &["add", "-A"]);
            git(&other, &["commit", "-q", "-m", "upstream: the user's web edit"]);
            git(&other, &["push", "-q", "origin", "main"]);
            let up_sha = git(&other, &["rev-parse", "HEAD"]);
            std::env::set_var("LLM_HARNESS_HOME", &home);
            crate::engine::r4::workspace::enter_workspace(Some(&ws.to_string_lossy()));
            std::env::set_current_dir(&ws).unwrap();
            let mut t = json!({"checkpoint": {"branch": "trust/s1", "base_branch": "main", "base_sha": base_sha}});
            let mut ok = trusted_pull(&mut t, "");
            let mut up_sha = up_sha;
            if again {
                write(&ws, NOTE, "n2\n");
                git(&ws, &["commit", "-q", "-am", "own: the second note"]);
                git(&other, &["pull", "-q", "origin", "main"]);
                write(&other, "d.txt", "second web edit\n");
                git(&other, &["add", "-A"]);
                git(&other, &["commit", "-q", "-m", "upstream: the second web edit"]);
                git(&other, &["push", "-q", "origin", "main"]);
                up_sha = git(&other, &["rev-parse", "HEAD"]);
                ok = ok && trusted_pull(&mut t, "");
            }
            let start = vtext(vget(vget(&t, "checkpoint"), "base_sha"));
            let review = git(&ws, &["log", "--format=%s", &format!("{start}..trust/s1")]);
            let main = git(&ws, &["rev-parse", "main"]);
            let _ = std::env::set_current_dir(&prev_cwd);
            let at = if main == up_sha { "up".to_string() } else if main == base_sha { "base".to_string() } else { main };
            (ok, review, start == up_sha, at)
        };

        let memory = run("memory", &[(NOTE, "n1\n")], false, ("b.txt", "web\n"), false);
        let twice = run("twice", &[(NOTE, "n1\n")], false, ("b.txt", "web\n"), true);
        let code = run("code", &[(NOTE, "n1\n"), ("c.txt", "code\n")], false, ("b.txt", "web\n"), false);
        let diverged = run("diverged", &[(NOTE, "n1\n")], true, ("b.txt", "web\n"), false);
        let clash = run("clash", &[(NOTE, "n1\n")], false, (NOTE, "web note\n"), false);
        match prev_home {
            Some(h) => std::env::set_var("LLM_HARNESS_HOME", h),
            None => std::env::remove_var("LLM_HARNESS_HOME"),
        }
        let _ = std::fs::remove_dir_all(&root);
        assert!(memory.0 && memory.2 && memory.3 == "up", "memory-only: pulled, main fast-forwarded to the upstream commit only, the review starts there: {memory:?}");
        assert!(memory.1.contains("own: .terminal-only/test-notes.md") && !memory.1.contains("upstream:"), "the memory commit stays in the review and the pulled commit is not shown as the chat's: {memory:?}");
        assert!(twice.0 && twice.2 && twice.3 == "up" && twice.1.contains("own: .terminal-only") && twice.1.contains("own: the second note") && !twice.1.contains("upstream:"), "a later pull passes the harness's own earlier merge, and the review keeps both notes: {twice:?}");
        assert!(!code.0 && code.3 == "base" && code.1.contains("own: c.txt") && code.1.contains("own: .terminal-only"), "any other file: today's refusal, nothing moved: {code:?}");
        assert!(!diverged.0 && diverged.3 == "base", "a base that cannot fast-forward: refused: {diverged:?}");
        assert!(!clash.0 && clash.3 == "base" && clash.1.contains("own: .terminal-only"), "a merge that is not clean: refused: {clash:?}");
    }

    /// trusted_pull on a checkpoint started from a non-main branch: prefers origin/<base> when base tracks origin/main or has no upstream, supports clean merge, refuses conflicts, never moves base or pushes, and falls back when no such remote branch exists.
    #[test]
    fn a_checkpoint_pull_uses_base_branch_remote() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("lh-cppull-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let prev_cwd = std::env::current_dir().unwrap();
        let prev_home = std::env::var("LLM_HARNESS_HOME").ok();
        let git = |d: &Path, a: &[&str]| -> String {
            let o = Command::new("git").current_dir(d).args(a).output().unwrap();
            assert!(o.status.success(), "git {a:?}: {}", String::from_utf8_lossy(&o.stderr));
            String::from_utf8_lossy(&o.stdout).trim().to_string()
        };
        let write = |d: &Path, f: &str, s: &str| {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, s).unwrap();
        };
        let setup = |case: &str| -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
            let r = root.join(case);
            std::fs::create_dir_all(&r).unwrap();
            let (bare, ws, other, home) = (r.join("remote.git"), r.join("ws"), r.join("other"), r.join("home"));
            std::fs::create_dir_all(&home).unwrap();
            git(&r, &["init", "-q", "--bare", "-b", "main", &bare.to_string_lossy()]);
            git(&r, &["clone", "-q", &bare.to_string_lossy(), &ws.to_string_lossy()]);
            git(&ws, &["config", "user.email", "t@example.com"]);
            git(&ws, &["config", "user.name", "T"]);
            let _ = Command::new("git").current_dir(&ws).args(["checkout", "-q", "-B", "main"]).output();
            write(&ws, "a.txt", "one\n");
            git(&ws, &["add", "-A"]);
            git(&ws, &["commit", "-q", "-m", "init"]);
            git(&ws, &["push", "-q", "-u", "origin", "main"]);
            git(&r, &["clone", "-q", &bare.to_string_lossy(), &other.to_string_lossy()]);
            git(&other, &["config", "user.email", "o@example.com"]);
            git(&other, &["config", "user.name", "O"]);
            (bare, ws, other, home)
        };

        // 1. Base cli-redesign tracks origin/main while origin/cli-redesign has commits from another computer.
        {
            let (bare, ws, other, home) = setup("tracks_main");
            git(&ws, &["checkout", "-q", "-b", "cli-redesign", "--track", "origin/main"]);
            let base_sha = git(&ws, &["rev-parse", "HEAD"]);
            git(&ws, &["checkout", "-q", "-b", "trust/s1"]);
            git(&other, &["checkout", "-q", "-b", "cli-redesign"]);
            write(&other, "from_home.txt", "home\n");
            git(&other, &["add", "-A"]);
            git(&other, &["commit", "-q", "-m", "feat: from home"]);
            git(&other, &["push", "-q", "origin", "cli-redesign"]);
            let remote_sha = git(&bare, &["rev-parse", "refs/heads/cli-redesign"]);
            std::env::set_var("LLM_HARNESS_HOME", &home);
            crate::engine::r4::workspace::enter_workspace(Some(&ws.to_string_lossy()));
            std::env::set_current_dir(&ws).unwrap();
            let mut t = json!({"checkpoint": {"branch": "trust/s1", "base_branch": "cli-redesign", "base_sha": base_sha}});
            assert!(trusted_pull(&mut t, ""), "pulls origin/cli-redesign even when cli-redesign tracks origin/main");
            assert!(ws.join("from_home.txt").exists(), "pulled commit reached checkpoint");
            assert_eq!(git(&ws, &["rev-parse", "refs/heads/cli-redesign"]), base_sha, "base branch itself did not move");
            assert_eq!(git(&bare, &["rev-parse", "refs/heads/cli-redesign"]), remote_sha, "pull never pushed");
            assert_eq!(checkpoint_base_upstream("cli-redesign").as_deref(), Some("origin/cli-redesign"));
            let _ = std::env::set_current_dir(&prev_cwd);
        }

        // 2. Base cli-redesign has no upstream set, origin/cli-redesign exists (fast-forward).
        {
            let (bare, ws, other, home) = setup("no_upstream");
            git(&ws, &["checkout", "-q", "-b", "cli-redesign", "--no-track"]);
            let base_sha = git(&ws, &["rev-parse", "HEAD"]);
            git(&ws, &["checkout", "-q", "-b", "trust/s1"]);
            git(&other, &["checkout", "-q", "-b", "cli-redesign"]);
            write(&other, "remote.txt", "r\n");
            git(&other, &["add", "-A"]);
            git(&other, &["commit", "-q", "-m", "feat: remote"]);
            git(&other, &["push", "-q", "origin", "cli-redesign"]);
            let remote_sha = git(&bare, &["rev-parse", "refs/heads/cli-redesign"]);
            std::env::set_var("LLM_HARNESS_HOME", &home);
            crate::engine::r4::workspace::enter_workspace(Some(&ws.to_string_lossy()));
            std::env::set_current_dir(&ws).unwrap();
            let mut t = json!({"checkpoint": {"branch": "trust/s1", "base_branch": "cli-redesign", "base_sha": base_sha}});
            assert!(trusted_pull(&mut t, ""), "pulls origin/cli-redesign when base has no upstream");
            assert!(ws.join("remote.txt").exists());
            assert_eq!(git(&ws, &["rev-parse", "refs/heads/cli-redesign"]), base_sha, "base branch itself did not move");
            assert_eq!(git(&bare, &["rev-parse", "refs/heads/cli-redesign"]), remote_sha);
            let _ = std::env::set_current_dir(&prev_cwd);
        }

        // 3. Diverged clean merge requires '@GIT_PULL merge', never moves base; conflicting merge is refused.
        {
            let (_bare, ws, other, home) = setup("merge_clean");
            git(&ws, &["checkout", "-q", "-b", "cli-redesign", "--no-track"]);
            write(&ws, "local.txt", "l\n");
            git(&ws, &["add", "-A"]);
            git(&ws, &["commit", "-q", "-m", "local"]);
            let base_sha = git(&ws, &["rev-parse", "HEAD"]);
            git(&ws, &["checkout", "-q", "-b", "trust/s1"]);
            git(&other, &["checkout", "-q", "-b", "cli-redesign"]);
            write(&other, "other.txt", "o\n");
            git(&other, &["add", "-A"]);
            git(&other, &["commit", "-q", "-m", "other"]);
            git(&other, &["push", "-q", "origin", "cli-redesign"]);
            std::env::set_var("LLM_HARNESS_HOME", &home);
            crate::engine::r4::workspace::enter_workspace(Some(&ws.to_string_lossy()));
            std::env::set_current_dir(&ws).unwrap();
            let mut t = json!({"checkpoint": {"branch": "trust/s1", "base_branch": "cli-redesign", "base_sha": base_sha}});
            assert!(!trusted_pull(&mut t, ""), "plain pull refuses diverged branch");
            assert!(!ws.join("other.txt").exists());
            assert!(trusted_pull(&mut t, "merge"), "merge mode cleanly merges origin/cli-redesign");
            assert!(ws.join("other.txt").exists() && ws.join("local.txt").exists());
            assert_eq!(git(&ws, &["rev-parse", "refs/heads/cli-redesign"]), base_sha, "base branch itself did not move");
            let _ = std::env::set_current_dir(&prev_cwd);
        }

        {
            let (_bare, ws, other, home) = setup("merge_conflict");
            git(&ws, &["checkout", "-q", "-b", "cli-redesign", "--no-track"]);
            write(&ws, "a.txt", "local side\n");
            git(&ws, &["commit", "-q", "-am", "local side"]);
            let base_sha = git(&ws, &["rev-parse", "HEAD"]);
            git(&ws, &["checkout", "-q", "-b", "trust/s1"]);
            git(&other, &["checkout", "-q", "-b", "cli-redesign"]);
            write(&other, "a.txt", "remote side\n");
            git(&other, &["commit", "-q", "-am", "remote side"]);
            git(&other, &["push", "-q", "origin", "cli-redesign"]);
            std::env::set_var("LLM_HARNESS_HOME", &home);
            crate::engine::r4::workspace::enter_workspace(Some(&ws.to_string_lossy()));
            std::env::set_current_dir(&ws).unwrap();
            let mut t = json!({"checkpoint": {"branch": "trust/s1", "base_branch": "cli-redesign", "base_sha": base_sha}});
            assert!(!trusted_pull(&mut t, "merge"), "conflicting merge is refused");
            assert_eq!(std::fs::read_to_string(ws.join("a.txt")).unwrap().replace('\r', ""), "local side\n");
            assert_eq!(git(&ws, &["rev-parse", "refs/heads/cli-redesign"]), base_sha);
            let _ = std::env::set_current_dir(&prev_cwd);
        }

        // 4. No remote branch of the same name: refuses when no upstream, falls back to configured upstream when set.
        {
            let (_bare, ws, other, home) = setup("missing_remote");
            git(&ws, &["checkout", "-q", "-b", "local-only", "--no-track"]);
            let base_sha = git(&ws, &["rev-parse", "HEAD"]);
            git(&ws, &["checkout", "-q", "-b", "trust/s1"]);
            std::env::set_var("LLM_HARNESS_HOME", &home);
            crate::engine::r4::workspace::enter_workspace(Some(&ws.to_string_lossy()));
            std::env::set_current_dir(&ws).unwrap();
            let mut t = json!({"checkpoint": {"branch": "trust/s1", "base_branch": "local-only", "base_sha": base_sha}});
            assert!(!trusted_pull(&mut t, ""), "missing remote branch without upstream is refused");
            let err = resolve_base_upstream("local-only", "origin", None).unwrap_err();
            assert!(err.contains("origin/local-only"), "error names missing remote branch: {err}");

            git(&ws, &["checkout", "-q", "-b", "local-tracked", "--track", "origin/main"]);
            let base2 = git(&ws, &["rev-parse", "HEAD"]);
            git(&ws, &["checkout", "-q", "-b", "trust/s2"]);
            write(&other, "main_edit.txt", "m\n");
            git(&other, &["add", "-A"]);
            git(&other, &["commit", "-q", "-m", "main edit"]);
            git(&other, &["push", "-q", "origin", "main"]);
            let mut t2 = json!({"checkpoint": {"branch": "trust/s2", "base_branch": "local-tracked", "base_sha": base2}});
            assert!(trusted_pull(&mut t2, ""), "missing remote branch falls back to configured upstream");
            assert!(ws.join("main_edit.txt").exists());
            let res = resolve_base_upstream("local-tracked", "origin", Some("origin/main")).unwrap();
            assert_eq!(res.up, "origin/main");
            assert!(res.note.as_deref().unwrap_or("").contains("origin/local-tracked"));
            let _ = std::env::set_current_dir(&prev_cwd);
        }

        match prev_home {
            Some(h) => std::env::set_var("LLM_HARNESS_HOME", h),
            None => std::env::remove_var("LLM_HARNESS_HOME"),
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
