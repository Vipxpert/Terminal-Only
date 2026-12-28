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

/// A trusted chat's @GIT_PULL: fast-forward the checkpoint (and the user's branch it started from) to that branch's upstream while it holds no commits of its own; 'merge' merges a clean divergence. -> True when pulled or already up to date.
pub fn trusted_pull(t: &mut Value, mode: &str) -> bool {
    crate::engine::r1::footer_git::upstream_forget();
    let mut cp = vget(t, "checkpoint").clone();
    let base = vtext(vget(&cp, "base_branch"));
    if base.is_empty() || g(&MODE) != "git" {
        println!("  [PULL REFUSED] this trusted chat has no checkpoint branch to pull into. Nothing changed.");
        return false;
    }
    let (rc, up, _) = run_git(&["rev-parse", "--abbrev-ref", "--symbolic-full-name", &format!("{base}@{{u}}")]);
    let why = if rc != 0 { format!("the user's branch {base} has no upstream to pull from") } else { repo_guard("pulling", None, None) };
    if !why.is_empty() {
        println!("  [PULL REFUSED] {why}. Nothing changed.");
        return false;
    }
    let remote = up.split('/').next().unwrap_or("").to_string();
    let (rc, out, err) = run_git_network(&["fetch", "--quiet", &remote], Some(60.0), None);
    if rc != 0 {
        println!("  [PULL FAILED] could not fetch {up}: {}. Nothing changed.", last_line(&err, &out, rc));
        return false;
    }
    let (ahead, behind) = count_pair(&format!("HEAD...{up}"));
    if behind == 0 {
        println!("  [PULL] already up to date with {up}");
        return true;
    }
    let base_sha = vtext(vget(&cp, "base_sha"));
    let own = run_git(&["log", "--format=%h", &format!("{base_sha}..HEAD")]).1.split_whitespace().count();
    // Comment (invariant): the review lists base_sha..checkpoint as the chat's work, so a trusted pull runs only while that range is empty and then moves base_sha to the new head; pulling onto the chat's own commits would mix the user's commits into what they review, so it waits for the user
    if own > 0 {
        return memory_pull(t, cp, &base, &base_sha, &up, own, behind);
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
        println!("  [PULL FAILED] {}. Nothing changed.", last_line(&err, &out, rc));
        return false;
    }
    let head = run_git(&["rev-parse", "HEAD"]).1.trim().to_string();
    // Comment (decision): the user's branch moves too (only from the commit the checkpoint started at), so a discard in --trust review does not drop the user's own pulled commits
    let moved = run_git(&["update-ref", &format!("refs/heads/{base}"), &head, &base_sha]).0 == 0;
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
fn memory_pull(t: &mut Value, mut cp: Value, base: &str, base_sha: &str, up: &str, own: usize, behind: i64) -> bool {
    if !memory_only(base_sha, "HEAD") {
        println!("  [PULL REFUSED] this checkpoint already holds {own} commit(s) of its own, so pulling now would mix the user's commits into what they review. Nothing changed: tell the user, who keeps the work in --trust review (p keeps and pushes it), then the chat pulls.");
        return false;
    }
    let up_sha = run_git(&["rev-parse", up]).1.trim().to_string();
    let base_now = run_git(&["rev-parse", &format!("refs/heads/{base}")]).1.trim().to_string();
    if base_now != base_sha || run_git(&["merge-base", "--is-ancestor", base_sha, &up_sha]).0 != 0 {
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
        println!("  [PULL FAILED] {}. Nothing changed.", last_line(&err, &out, rc));
        return false;
    }
    let moved = run_git(&["update-ref", &format!("refs/heads/{base}"), &up_sha, base_sha]).0 == 0;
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
}
