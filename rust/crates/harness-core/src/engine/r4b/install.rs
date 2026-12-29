// /llm_harness/rust/crates/harness-core/src/engine/r4b/install.rs
// harness.py 24446-24710: what an install ships and would change, the trust checkpoint check that blocks it, the update and the install after a keep, the push of a keep in the freshly installed harness, the launcher's entry, and home_dir.

use super::stubs::*;
#[allow(unused_imports)]
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use crate::engine::r3::*;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

pub const INSTALL_FOLDERS: &[&str] = &["knowledge", "playbooks"];

/// Whether src holds the harness's own files: harness.py, as every checkout had it, or without it the rules and the Rust sources.
pub fn is_harness_folder(src: &str) -> bool {
    let has = |f: &[&str]| isfile(&join(&[&[src], f].concat()));
    !src.is_empty() && (has(&["harness.py"]) || (has(&["workflow_commands.txt"]) && has(&["rust", "Cargo.toml"])))
}

/// The harness installed in inst, to start with these arguments: its Rust program, else harness.py with the Python on PATH.
fn installed_command(inst: &str, engine: bool) -> Command {
    let harness = join(&[inst, "harness.py"]);
    if let Some(exe) = crate::engine::r2::delegate::rust_program(&harness) {
        let mut c = Command::new(exe);
        if engine {
            c.arg("--engine");
        }
        return c;
    }
    let mut c = Command::new(which("python3").or_else(|| which("python")).unwrap_or_else(|| "python".into()));
    c.arg(harness);
    c
}

/// os.path.realpath: the path with links resolved, without Windows' \\?\ prefix.
pub fn real_path(p: &str) -> String {
    let r = std::fs::canonicalize(p).map(|x| x.to_string_lossy().into_owned()).unwrap_or_else(|_| abspath(p));
    if let Some(u) = r.strip_prefix(r"\\?\UNC\") { format!(r"\\{u}") } else { r.strip_prefix(r"\\?\").map(|s| s.to_string()).unwrap_or(r) }
}

/// os.path.relpath(path, start) for a path under start, joined with the platform's separator.
pub fn rel_path(path: &str, start: &str) -> String {
    let a: Vec<&str> = path.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    let b: Vec<&str> = start.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    let n = a.iter().zip(b.iter()).take_while(|(x, y)| x == y).count();
    let mut parts: Vec<&str> = vec![".."; b.len() - n];
    parts.extend(&a[n..]);
    if parts.is_empty() { ".".into() } else { parts.join(std::path::MAIN_SEPARATOR_STR) }
}

/// os.path.normpath for display: separators made the platform's, '.' parts and doubled separators dropped.
pub fn norm_path(p: &str) -> String {
    let sep = std::path::MAIN_SEPARATOR_STR;
    let lead = if p.starts_with(['/', '\\']) { sep } else { "" };
    let parts: Vec<&str> = p.split(['/', '\\']).filter(|s| !s.is_empty() && *s != ".").collect();
    let s = format!("{lead}{}", parts.join(sep));
    if s.is_empty() { ".".into() } else { s }
}

/// os.walk(top) top-down: (folder, file names) per folder.
// Comment (workaround): os.walk lists a folder's subfolders in the order the system gives; Rust's read_dir order is no better defined, so subfolders are walked sorted
fn walk_files(top: &str) -> Vec<(String, Vec<String>)> {
    let mut out = vec![];
    let mut stack = vec![top.to_string()];
    while let Some(root) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        let (mut dirs, mut files) = (vec![], vec![]);
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if e.path().is_dir() { dirs.push(name) } else { files.push(name) }
        }
        dirs.sort();
        for d in dirs.iter().rev() {
            let p = join(&[&root, d]);
            if !std::fs::symlink_metadata(&p).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
                stack.push(p);
            }
        }
        out.push((root, files));
    }
    out
}

fn sorted_files(d: &str, kinds: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(d).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    v.sort();
    v.retain(|f| kinds.iter().any(|k| f.to_lowercase().ends_with(k)));
    v
}

fn launcher_name() -> &'static str {
    if cfg!(windows) { "run.cmd" } else { "run.sh" }
}

/// The files an install copies from the harness folder src, as (source path, path in the install folder).
pub fn install_shipped(src: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = if isfile(&join(&[src, "harness_launcher.py"])) {
        vec![(join(&[src, "harness.py"]), "harness_core.py".into()), (join(&[src, "harness_launcher.py"]), "harness.py".into())]
    } else {
        vec![(join(&[src, "harness.py"]), "harness.py".into())]
    };
    for n in ["workflow_commands.txt", launcher_name()] {
        out.push((join(&[src, n]), n.to_string()));
    }
    for folder in INSTALL_FOLDERS {
        for (d, mut files) in walk_files(&join(&[src, folder])) {
            files.sort();
            out.extend(files.iter().map(|f| (join(&[&d, f]), rel_path(&join(&[&d, f]), src))));
        }
    }
    let ad = join(&[src, "adapters", "claude-code"]);
    let kinds: &[&str] = if cfg!(windows) { &[".py", ".ps1", ".cmd"] } else { &[".py"] };
    if isdir(&ad) {
        out.extend(sorted_files(&ad, kinds).into_iter().map(|f| (join(&[&ad, &f]), f)));
    }
    // Comment (decision): owner 2026-12-16: a change to the Antigravity installer did not install, since setup said 'up to date' from this list, which run.cmd's copy of adapters\codex and adapters\antigravity (*.py) was missing from
    if cfg!(windows) {
        for host in ["codex", "antigravity"] {
            let hd = join(&[src, "adapters", host]);
            if isdir(&hd) {
                out.extend(sorted_files(&hd, &[".py"]).into_iter().map(|f| (join(&[&hd, &f]), f)));
            }
        }
    }
    out
}

/// The files of the OpenCode plugin that differ between src and OpenCode's settings folder oc; none without OpenCode, or while the plugin is switched off there.
// Comment (decision): 2026-12-29: a fixed plugin was not installed, since setup said 'up to date' from install_shipped, whose paths all lie in the install folder while run.cmd copies this one to OpenCode's own
fn opencode_changes(src: &str, oc: &str) -> Vec<String> {
    let (from, to) = (join(&[src, "adapters", "opencode", "terminal-only"]), join(&[oc, "plugins", "terminal-only"]));
    let switched_off = isfile(&join(&[&to, "index.ts.disabled"])) && !isfile(&join(&[&to, "index.ts"]));
    if !isdir(oc) || switched_off {
        return vec![];
    }
    let mut out = vec![];
    for (d, files) in walk_files(&from) {
        for f in files {
            let p = join(&[&d, &f]);
            let there = join(&[&to, &rel_path(&p, &from)]);
            if std::fs::read(&p).ok() != std::fs::read(&there).ok() {
                out.push(rel_path(&p, src));
            }
        }
    }
    out.sort();
    out
}

/// What an install from src would change in target: missing or different files, and knowledge or playbook files src no longer has.
pub fn install_changes(src: &str, target: &str) -> Vec<String> {
    let same = |a: &str, b: &str| match (std::fs::read(a), std::fs::read(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    };
    let shipped = install_shipped(src);
    let mut out: Vec<String> = shipped.iter().filter(|(p, rel)| isfile(p) && !same(p, &join(&[target, rel]))).map(|(_, rel)| rel.clone()).collect();
    if cfg!(windows) {
        let set = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        if let Some(base) = set("XDG_CONFIG_HOME").or_else(|| set("USERPROFILE").map(|h| join(&[&h, ".config"]))) {
            out.extend(opencode_changes(src, &join(&[&base, "opencode"])));
        }
    }
    let have: HashSet<String> = shipped.iter().map(|(_, rel)| normcase(rel)).collect();
    for folder in INSTALL_FOLDERS {
        if isdir(&join(&[src, folder])) {
            for (d, files) in walk_files(&join(&[target, folder])) {
                out.extend(files.iter().map(|f| rel_path(&join(&[&d, f]), target)).filter(|r| !have.contains(&normcase(r))));
            }
        }
    }
    out
}

/// What the trust checkpoint cp in src holds that the user has not reviewed -> short reasons, [] when nothing, None when git cannot tell.
pub fn checkpoint_unreviewed(src: &str, cp: &Value) -> Option<Vec<String>> {
    let git = |args: &[&str]| -> Option<String> {
        let mut c = Command::new("git");
        c.arg("-C").arg(src).args(args).stdin(Stdio::null()).stderr(Stdio::null());
        let (st, out) = run_timeout(&mut c, 30.0)?;
        if st.success() { Some(String::from_utf8_lossy(&out).into_owned()) } else { None }
    };
    let s = |k: &str| vget(cp, k).as_str().unwrap_or("").to_string();
    let status = git(&["status", "--porcelain", "-uall"]);
    // Comment (decision): owner 2026-12-15: every install was refused as 'git could not say what it holds' while the checkpoint record named a branch git no longer has (rev-list on it fails); a gone branch has no commits left to review, so it counts as none and the changed files below are still checked
    let count = if status.is_some() && git(&["rev-parse", "--verify", "--quiet", &format!("refs/heads/{}", s("branch"))]).is_none() {
        Some("0".to_string())
    } else {
        let base = [s("base_sha"), s("base_branch")].into_iter().find(|x| !x.is_empty()).unwrap_or_else(|| "HEAD".into());
        git(&["rev-list", "--count", &format!("{base}..refs/heads/{}", s("branch"))])
    };
    let (count, status) = (count?, status?);
    let mut work: Vec<String> = if !["", "0"].contains(&count.trim()) { vec![format!("{} commit(s) on {}", count.trim(), py_str(vget(cp, "branch")))] } else { vec![] };
    let before = vget(cp, "dirty");
    let mut changed: Vec<String> = vec![];
    let notes_dir = g(&WORKSPACE_NOTES_DIR);
    for l in splitlines(&status) {
        let p = l.get(3..).unwrap_or("").trim().trim_matches('"');
        let p = p.rsplit(" -> ").next().unwrap_or("").replace('\\', "/");
        // Comment (constraint): in a user's own clone of the harness WORKSPACE_NOTES_DIR points to the memory kept outside it, so the folder's own .llm_harness (tokens.json) is named literally
        if p.is_empty() || crate::storage::in_memory_dir(&p) || p.starts_with(&format!("{notes_dir}/")) {
            continue;
        }
        let h = std::fs::read(join(&[src, &p])).map(|b| sha256_hex(&b)).unwrap_or_default();
        if vget(before, &p).as_str() != Some(h.as_str()) {
            changed.push(p);
        }
    }
    if !changed.is_empty() {
        work.push(format!("{} file(s) changed and not committed ({})", changed.len(), changed[..changed.len().min(3)].join(", ") + if changed.len() > 3 { ", ..." } else { "" }));
    }
    Some(work)
}

/// Why the harness folder src must not be installed now, or None.
pub fn install_blocked(src: &str) -> Option<String> {
    let all = load_json(Path::new(&trust_path()), json!({}));
    let t = vget(&all, &normcase(&real_path(src))).clone();
    // Comment (decision): every review that goes on trusting starts a fresh, empty checkpoint, so refusing on the record alone refused every update of the harness folder while a chat was trusted there, with nothing to review; an empty checkpoint installs exactly what its base holds
    if truthy(vget(&t, "checkpoint")) {
        return match checkpoint_unreviewed(src, vget(&t, "checkpoint")) {
            None => Some(format!("trusted work in {} waits for review (git could not say what it holds)", norm_path(src))),
            Some(w) if !w.is_empty() => Some(format!("trusted work in {} is not reviewed yet: {}", norm_path(src), w.join("; "))),
            Some(_) => None,
        };
    }
    if truthy(vget(&t, "session")) && (vget(&t, "until").is_null() || py_float(vget(&t, "until")) > now()) {
        return Some(format!("a chat is trusted in {} right now", norm_path(src)));
    }
    let head = std::fs::read_to_string(join(&[src, ".git", "HEAD"])).map(|s| s.trim().to_string()).unwrap_or_default();
    if head.starts_with("ref: refs/heads/trust/") {
        return Some(format!("{} has the trust branch {} checked out", norm_path(src), &head["ref: refs/heads/".len()..]));
    }
    None
}

/// The launcher's refusal line when install_blocked(src) says no, else None.
pub fn install_refusal(src: &str) -> Option<String> {
    let why = install_blocked(src)?;
    Some(format!("  [NOT UPDATED] {why}.\n  Installing it would run that work with your rights, so the installed harness stays as it is. Review it (keep or discard), then update again:\n    {} --workspace '{}' --trust review", harness_call(if cfg!(windows) { "powershell" } else { "sh" }), norm_path(src)))
}

/// The harness folder this install comes from: LLM_HARNESS_SOURCE, else source_dir.txt next to the installed harness, else ''.
pub fn install_source() -> String {
    let src = env_or("LLM_HARNESS_SOURCE").trim().to_string();
    if !src.is_empty() {
        return src;
    }
    let read = |p: &str| std::fs::read_to_string(p).map(|s| s.trim().to_string()).unwrap_or_default();
    let src = read(&join(&[&dirname(&SELF_PATH), "source_dir.txt"]));
    // Comment (constraint): the launcher notes the folder it ran from, so an install from the copy that was cut off (its tab closed) leaves the copy's name there; the copy knows the real folder
    if !src.is_empty() && normcase(&real_path(&src)) == normcase(&real_path(&copy_dir())) { read(&copy_from()) } else { src }
}

/// The harness's own checkout that a keep installs from, so what a trusted chat edits meanwhile is never installed.
fn copy_dir() -> String {
    join(&[&home_dir(), "install_copy"])
}

/// Where the copy's real harness folder is noted.
fn copy_from() -> String {
    join(&[&home_dir(), "install_copy_from.txt"])
}

/// Where an install notes the commit its programs were built from: beside the programs themselves.
pub fn installed_from_path() -> String {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("installed_from.json").to_string_lossy().into_owned())).unwrap_or_default()
}

fn src_git(src: &str, args: &[&str]) -> (i32, String) {
    match Command::new("git").arg("-C").arg(src).args(args).output() {
        Ok(o) => (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).trim().to_string()),
        Err(_) => (-1, String::new()),
    }
}

/// Note the commit src's programs were built from, and say which commits of the version before it they lack. -> the lines to print.
// Comment (decision): an install from main replaced a newer one made from a work branch without a word, twice in one day, and brought its fixed desk tab bugs back (2026-12-22); going back can be meant, so it is said, not refused
pub fn install_record(src: &str, path: &str) -> Vec<String> {
    let (rc, commit) = src_git(src, &["rev-parse", "HEAD"]);
    if rc != 0 || path.is_empty() {
        return vec![];
    }
    let kept = |k: &str| env(k).filter(|s| !s.is_empty());
    let branch = kept("LLM_HARNESS_KEPT_BRANCH").unwrap_or_else(|| src_git(src, &["rev-parse", "--abbrev-ref", "HEAD"]).1);
    let old: serde_json::Value = std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let was = old["commit"].as_str().unwrap_or("").to_string();
    let mut out = vec![];
    if !was.is_empty() && was != commit && src_git(src, &["merge-base", "--is-ancestor", &was, "HEAD"]).0 != 0 {
        let from = format!("{} ({})", old["branch"].as_str().unwrap_or("?"), &was[..was.len().min(7)]);
        let (known, log) = src_git(src, &["log", "--no-merges", "--format=%h %s", &format!("HEAD..{was}")]);
        let missing: Vec<&str> = log.lines().collect();
        if known != 0 {
            out.push(format!("WARNING: the harness installed before came from {from}, a commit this folder does not have, so it may have been newer than what is installed now ({branch})."));
        } else if !missing.is_empty() {
            out.push(format!("WARNING: this install went back: the harness installed before came from {from} and has {} commit(s) that {branch} lacks:", missing.len()));
            out.extend(missing.iter().take(8).map(|l| format!("  {l}")));
            if missing.len() > 8 {
                out.push(format!("  ... and {} more", missing.len() - 8));
            }
            out.push(format!("  To get them back, install from {} again, or merge that branch into {branch} first.", old["src"].as_str().unwrap_or("its folder")));
        }
    }
    if !matches!(branch.as_str(), "" | "main" | "master" | "HEAD") {
        let base = ["main", "master"].into_iter().find(|b| src_git(src, &["rev-parse", "--verify", b]).0 == 0);
        if let Some(base) = base {
            let (rc_cnt, cnt_s) = src_git(src, &["rev-list", "--count", &format!("{base}..HEAD")]);
            if rc_cnt == 0 {
                if let Ok(cnt) = cnt_s.trim().parse::<usize>() {
                    if cnt > 0 {
                        out.push(format!("NOTE: installing from unmerged branch {branch} ({cnt} commit(s) not on {base})."));
                    }
                }
            }
        }
    }
    let folder = kept("LLM_HARNESS_KEPT_FROM").unwrap_or_else(|| src_git(src, &["rev-parse", "--show-toplevel"]).1);
    let rec = serde_json::json!({"commit": commit, "branch": branch, "rust": src_git(src, &["rev-parse", "HEAD:rust"]).1, "src": folder});
    let _ = std::fs::write(path, rec.to_string());
    out
}

#[cfg(test)]
mod docs_keep_tests {
    use super::*;

    #[test]
    fn install_record_notes_unmerged_branch_only_when_ahead_of_main() {
        let src = std::env::temp_dir().join(format!("install_unmerged_{}", std::process::id()));
        let rec = std::env::temp_dir().join(format!("install_unmerged_rec_{}.json", std::process::id()));
        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_file(&rec);
        crate::storage::make_dirs(&src).unwrap();
        let git = |a: &[&str]| assert!(Command::new("git").arg("-C").arg(&src).args(a).output().unwrap().status.success(), "{a:?}");
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.email", "t@example.com"]);
        git(&["config", "user.name", "t"]);
        std::fs::write(src.join("a.txt"), "one\n").unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-qm", "init"]);
        let s = src.to_string_lossy().to_string();
        let r = rec.to_string_lossy().to_string();

        let main_out = install_record(&s, &r);
        assert!(!main_out.iter().any(|l| l.contains("unmerged branch")), "main should not warn: {main_out:?}");

        git(&["checkout", "-qb", "feat/x"]);
        let merged_out = install_record(&s, &r);
        assert!(!merged_out.iter().any(|l| l.contains("unmerged branch")), "0 commits ahead should not warn: {merged_out:?}");

        std::fs::write(src.join("a.txt"), "two\n").unwrap();
        git(&["commit", "-qam", "feat: x"]);
        let ahead_out = install_record(&s, &r);
        assert!(ahead_out.iter().any(|l| l.contains("unmerged branch feat/x (1 commit(s) not on main)")), "expected unmerged notice: {ahead_out:?}");

        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_file(&rec);
    }

    #[test]
    fn a_keep_of_docs_notes_or_trees_installs_nothing() {
        let src = std::env::temp_dir().join(format!("install_docs_{}", std::process::id()));
        let inst = std::env::temp_dir().join(format!("install_docs_inst_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&inst);
        let put = |rel: &str, t: &str| {
            let p = src.join(rel);
            crate::storage::make_dirs(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        };
        let git = |a: &[&str]| assert!(Command::new("git").arg("-C").arg(&src).args(a).output().unwrap().status.success(), "{a:?}");
        for (p, t) in [("harness.py", "h"), ("workflow_commands.txt", "w"), ("knowledge/x.txt", "k"), ("rust/src/a.rs", "fn a() {}"), ("docs/trees/tree_master.txt", "t"), (".terminal-only/notes.md", "n")] {
            put(p, t);
        }
        git(&["init", "-q"]);
        git(&["config", "user.email", "t@example.com"]);
        git(&["config", "user.name", "t"]);
        git(&["add", "-A"]);
        git(&["commit", "-qm", "one"]);
        let s = src.to_string_lossy().to_string();
        let i = inst.to_string_lossy().to_string();
        for (from, rel) in install_shipped(&s) {
            if isfile(&from) {
                crate::storage::make_dirs(inst.join(&rel).parent().unwrap()).unwrap();
                std::fs::copy(&from, inst.join(&rel)).unwrap();
            }
        }
        let rec = inst.join("installed_from.json");
        std::fs::write(&rec, json!({"rust": src_git(&s, &["rev-parse", "HEAD:rust"]).1}).to_string()).unwrap();
        let r = rec.to_string_lossy().to_string();
        put("docs/trees/tree_master.txt", "t2");
        put("docs/readme.md", "d");
        put(".terminal-only/notes.md", "n2");
        put("rust/src/PROGRESS.md", "p");
        git(&["add", "-A"]);
        git(&["commit", "-qm", "docs"]);
        let docs_only = (install_changes(&s, &i), install_same_source(&s, &r));
        put("rust/src/a.rs", "fn a() { 1; }");
        git(&["add", "-A"]);
        git(&["commit", "-qm", "code"]);
        let code = install_same_source(&s, &r);
        put("harness.py", "h2");
        let shipped = install_changes(&s, &i);
        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&inst);
        assert_eq!(docs_only, (Vec::<String>::new(), true), "docs, notes and tree files neither ship nor rebuild the programs");
        assert!(!code, "a rust change rebuilds them");
        assert_eq!(shipped, vec!["harness_core.py".to_string()].into_iter().filter(|_| false).chain(std::iter::once("harness.py".to_string())).collect::<Vec<_>>(), "a shipped file still installs");
    }
}

/// Whether the installed programs were built from the rust/ folder src has committed now. True when src is no git checkout: file times decide there.
// Comment (constraint): the launchers compare file times, which call a build from another branch up to date when it is newer than this folder's sources
pub fn install_same_source(src: &str, path: &str) -> bool {
    let (rc, tree) = src_git(src, &["rev-parse", "HEAD:rust"]);
    if rc != 0 {
        return true;
    }
    let rec: serde_json::Value = std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let Some(was) = rec["rust"].as_str() else { return false };
    if was == tree {
        return true;
    }
    // Comment (decision): owner 2026-12-23 (PM-138): a keep that changed only the PROGRESS.md notes under rust/ rebuilt every program; Markdown there is never built into one
    let (rc, changed) = src_git(src, &["diff-tree", "-r", "--name-only", was, &tree]);
    rc == 0 && !changed.is_empty() && changed.lines().all(|p| p.to_lowercase().ends_with(".md"))
}

/// Install from src through its own launcher, as run.cmd --install-only does; returns the launcher's exit code.
pub fn install_run(src: &str, as_is: bool) -> i32 {
    install_run_with(src, as_is, &[])
}

fn install_run_with(src: &str, as_is: bool, more: &[(&str, &str)]) -> i32 {
    let script = join(&[src, launcher_name()]);
    let mut c = if cfg!(windows) {
        let mut c = Command::new("cmd.exe");
        c.args(["/d", "/c", &script]);
        c
    } else {
        let mut c = Command::new("sh");
        c.arg(&script);
        c
    };
    c.env("LLM_HARNESS_INSTALLING", "1").env("NO_PAUSE", "1").env_remove("LLM_SETUP_PULLED").envs(more.iter().copied());
    if as_is {
        c.env("LLM_INSTALL_ONLY", "1");
    }
    // Comment (workaround): subprocess.call raises when the program cannot start; here that is exit 1
    c.status().map(|s| s.code().unwrap_or(1)).unwrap_or(1)
}

/// The command that runs this harness again with these arguments.
// Comment (workaround): Python ran [sys.executable, __file__] + args; the Rust harness is its own executable
pub fn self_command(args: &[&str]) -> Command {
    let cmd = crate::engine::r2::pyutil::engine_cmd();
    let mut c = Command::new(&cmd[0]);
    c.args(&cmd[1..]).args(args);
    c
}

/// Pull the harness folder this install came from and install from it, unless install_refusal says no. Returns 0 on success.
pub fn update_install(ask: bool) -> i32 {
    let src = install_source();
    let script = if src.is_empty() { String::new() } else { join(&[&src, launcher_name()]) };
    if !(is_harness_folder(&src) && isfile(&script)) {
        println!("  [NOT UPDATED] no harness folder to update from ({}): run run.cmd (run.sh on Linux and macOS) in your llm_harness folder once", if src.is_empty() { "none recorded" } else { &src });
        return 1;
    }
    let why = if ask { install_blocked(&src) } else { None };
    if let Some(why) = why {
        // Comment (decision): the menu used to print the review command and stop, so the user had to leave the menu, type it, and choose u again; the same review runs here at their own console
        println!("{}", paint(&format!("  Not updated yet: {why}."), "33"));
        let ans = ask_line("  Review it now (keep or discard it), then update? Enter = yes, n = no: ");
        if let Some(a) = ans {
            if ["", "y", "yes"].contains(&a.trim().to_lowercase().as_str()) {
                let _ = self_command(&["--workspace", &src, "--trust", "review"]).status();
            }
        }
    }
    if let Some(r) = install_refusal(&src) {
        println!("{r}");
        return 1;
    }
    install_run(&src, !ask)
}

/// Whether here is another worktree of the harness folder src's repository that already holds everything src has.
fn worktree_ahead(src: &str, here: &str) -> bool {
    use crate::engine::r1::git::run_git;
    let of = |d: &str, a: &[&str]| { let r = run_git(&[&["-C", d], a].concat()); if r.0 == 0 { r.1.trim().to_string() } else { String::new() } };
    let common = |d: &str| normcase(&real_path(&of(d, &["rev-parse", "--path-format=absolute", "--git-common-dir"])));
    let head = of(src, &["rev-parse", "HEAD"]);
    !head.is_empty() && common(src) == common(here) && run_git(&["-C", here, "merge-base", "--is-ancestor", &head, "HEAD"]).0 == 0
}

/// A keep that goes on trusting installs later: whether one runs now, and the harness folder, commit and branch it leaves to install.
static KEPT: Mutex<(bool, Option<(String, String, String)>)> = Mutex::new((false, None));

/// From here on, install_after_keep only notes what to install; install_kept does it.
pub fn install_later() {
    *KEPT.lock().unwrap_or_else(|e| e.into_inner()) = (true, None);
}

/// What still differs between the harness folder src and the installed harness: shipped files, and the programs when they came from other Rust sources.
// Comment (decision): only the shipped files counted, so a keep that changed nothing but Rust code or the web page installed nothing and said nothing (2026-12-23)
fn install_missing(src: &str, inst: &str) -> Vec<String> {
    let mut out = install_changes(src, inst);
    if !install_same_source(src, &installed_from_path()) {
        out.push("the programs in bin".into());
    }
    out
}

/// One install at a time on this machine: waits while another one runs; the turn ends when this is dropped.
struct InstallTurn(String);

impl Drop for InstallTurn {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn install_turn() -> InstallTurn {
    use std::io::Write;
    let path = join(&[&home_dir(), "install_busy.lock"]);
    let _ = crate::storage::make_dirs(home_dir());
    let mut said = false;
    loop {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                let _ = write!(f, "{}", std::process::id());
                return InstallTurn(path);
            }
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists && e.kind() != std::io::ErrorKind::PermissionDenied => return InstallTurn(path),
            Err(_) => {}
        }
        let age = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).map(|d| d.as_secs()).unwrap_or(0);
        let pid = std::fs::read_to_string(&path).ok().and_then(|s| s.trim().parse::<i64>().ok());
        // Comment (constraint): an empty file is one whose writer has not put its process id in yet, so it counts as running for its first seconds
        if age > 3600 || pid.map(|p| !pid_alive(p)).unwrap_or(age > 10) {
            let _ = std::fs::remove_file(&path);
        } else if !said {
            said = true;
            println!("  (another install is running on this machine; this one starts when it ends)");
            flush_out();
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

/// Bring the copy to exactly this commit of the harness folder src. -> the copy's folder, or why not.
// Comment (decision): one folder that stays, not a fresh one per keep, so its build folder is reused and only the first build there starts from nothing
fn kept_copy(src: &str, commit: &str) -> Result<String, String> {
    let dir = copy_dir();
    let run = |a: &[&str]| -> Result<String, String> {
        match Command::new("git").args(a).stdin(Stdio::null()).output() {
            Ok(o) if o.status.success() => Ok(String::from_utf8_lossy(&o.stdout).trim().to_string()),
            Ok(o) => Err(format!("git {}: {}", a.join(" "), String::from_utf8_lossy(&o.stderr).trim())),
            Err(e) => Err(format!("git did not start: {e}")),
        }
    };
    let want = format!("{commit}^{{commit}}");
    let has = || run(&["-C", &dir, "cat-file", "-e", &want]).is_ok();
    if !isdir(&join(&[&dir, ".git"])) {
        if isdir(&dir) {
            std::fs::remove_dir_all(&dir).map_err(|e| format!("{dir}: {e}"))?;
        }
        run(&["clone", "--quiet", "--no-checkout", src, &dir])?;
    }
    if !has() {
        run(&["-C", &dir, "fetch", "--quiet", "--no-tags", src, "+refs/heads/*:refs/kept/*"])?;
    }
    // Comment (constraint): line endings follow the harness folder's own git setting; with other ones every text file would count as changed against the installed copy
    if let Ok(v) = run(&["-C", src, "config", "core.autocrlf"]) {
        run(&["-C", &dir, "config", "core.autocrlf", &v])?;
    }
    run(&["-C", &dir, "checkout", "--quiet", "--force", "--detach", commit])?;
    run(&["-C", &dir, "clean", "--quiet", "-fd"])?;
    let _ = std::fs::write(copy_from(), src);
    Ok(dir)
}

/// Install what the last keep left for later, from the harness's own copy of that commit, while the chat already works on.
// Comment (decision): the owner's c and p held trust back until the install ended, over ten minutes on a busy machine, and stopped the leader and every worker (2026-12-22); trust comes back first, so the install must not read the folder the chat edits
pub fn install_kept() {
    let (_, kept) = std::mem::replace(&mut *KEPT.lock().unwrap_or_else(|e| e.into_inner()), (false, None));
    let Some((src, commit, branch)) = kept else { return };
    let (short, inst) = (cprefix(&commit, 7), dirname(&SELF_PATH));
    println!("  installing the kept harness ({short}) from a copy of its own; the chat need not wait for it, and what it edits meanwhile is not part of it...");
    flush_out();
    let _turn = install_turn();
    let rec = load_json(Path::new(&installed_from_path()), json!({}));
    let was = vtext(vget(&rec, "commit"));
    if !was.is_empty() && was != commit && src_git(&src, &["merge-base", "--is-ancestor", &commit, &was]).0 == 0 {
        println!("  [ALREADY INSTALLED] a newer version that holds {short} was installed meanwhile ({})", cprefix(&was, 7));
        return;
    }
    let retry = format!("install at the console with {} in {src} (a chat sends it as '@DESK --run {}')", install_cmd(), install_cmd());
    let copy = match kept_copy(&src, &commit) {
        Ok(c) => c,
        Err(why) => {
            println!("  [NOT INSTALLED] the copy to install from could not be made ({why}), so the old harness keeps running: {retry}");
            return;
        }
    };
    let clock = || strftime("%H:%M:%S", &localtime(now()));
    let steps = std::env::temp_dir().join(format!("harness-steps-{}.txt", std::process::id())).to_string_lossy().into_owned();
    let _ = std::fs::remove_file(&steps);
    println!("  [{}] the copy is ready, setup starts", clock());
    flush_out();
    let rc = install_run_with(&copy, true, &[("LLM_HARNESS_KEPT_FROM", &src), ("LLM_HARNESS_KEPT_BRANCH", &branch), ("LLM_HARNESS_STEPS", &steps)]);
    let told = std::fs::read(&steps).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let _ = std::fs::remove_file(&steps);
    for l in told.lines().map(str::trim).filter(|l| !l.is_empty()) {
        println!("  {l}");
    }
    println!("  [{}] setup ended", clock());
    // Comment (constraint): the launcher notes the folder it ran from as the one updates come from; that stays the user's harness folder
    let _ = std::fs::write(join(&[&inst, "source_dir.txt"]), format!("{src}\n"));
    let left = if rc == 0 { install_missing(&copy, &inst) } else { vec![] };
    if rc == 0 && left.is_empty() {
        println!("INSTALLED: {short}; the next harness command runs it");
    } else if rc == 0 {
        println!("  [NOT INSTALLED] the install exited 0, but this still differs from {short}: {}{}, so the old harness keeps running: {retry}", left[..left.len().min(3)].join(", "), if left.len() > 3 { ", ..." } else { "" });
    } else {
        println!("  [NOT INSTALLED] the install exited {rc}: {retry}");
    }
}

/// After the user keeps trusted work in the folder the installed harness comes from, install what they just kept.
pub fn install_after_keep() {
    let mut src = install_source();
    let here = normcase(&real_path("."));
    let inst = dirname(&SELF_PATH);
    if src.is_empty() || here == normcase(&real_path(&inst)) {
        return;
    }
    if normcase(&real_path(&src)) != here {
        // Comment (decision): the owner kept work in a second worktree and had to paste the install by hand (2026-12-22); one that lacks a commit of the folder the install came from is left alone, since installing it would take that commit's change away
        if !worktree_ahead(&src, &real_path(".")) {
            return;
        }
        src = real_path(".");
    }
    if !isfile(&join(&[&src, launcher_name()])) || install_missing(&src, &inst).is_empty() || install_blocked(&src).is_some() {
        return;
    }
    {
        let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        if kept.0 {
            let of = |a: &[&str]| src_git(&src, a).1;
            kept.1 = Some((src.clone(), of(&["rev-parse", "HEAD"]), of(&["rev-parse", "--abbrev-ref", "HEAD"])));
            return;
        }
    }
    // Comment (decision): keeping through python harness.py --trust review never passed the launcher, and c turns trust back on, which blocks any later install, so the old harness kept running the kept fixes' old code
    println!("  installing the kept harness (this folder is where the installed harness comes from)...");
    let rc = install_run(&src, true);
    // Comment (decision): 2026-12-19: five keeps in a row printed INSTALLED while the installed harness stayed older than the kept code (one run.cmd --install-only at the user's console then installed it), and run.cmd's own output never reaches the keep's, so success is judged by the installed files themselves
    let left = if rc == 0 { install_missing(&src, &inst) } else { vec![] };
    if rc == 0 && left.is_empty() {
        *JUST_INSTALLED.lock().unwrap() = vec![inst.clone()];
        println!("INSTALLED: the next harness command runs the kept code{}", if PUSH_PENDING.lock().unwrap().is_empty() { "" } else { ", starting with this keep's push" });
    } else if rc == 0 {
        let cmd = install_cmd();
        println!("  [NOT INSTALLED] the install exited 0, but {} installed file(s) still differ from this folder ({}{}), so the old harness keeps running: install at the console with {cmd} here (a chat sends it as '@DESK --run {cmd}')", left.len(), left[..left.len().min(3)].join(", "), if left.len() > 3 { ", ..." } else { "" });
    } else {
        println!("  [NOT INSTALLED] the install exited {rc}; run run.cmd here (run.sh on Linux and macOS) to retry");
    }
}

pub fn install_cmd() -> &'static str {
    if cfg!(windows) { "cmd.exe /c .\\run.cmd --install-only" } else { "sh run.sh --install-only" }
}

/// _JUST_INSTALLED: the install folder a keep just installed into ([] when none).
pub static JUST_INSTALLED: Mutex<Vec<String>> = Mutex::new(Vec::new());
pub static PUSH_PENDING: Mutex<Vec<bool>> = Mutex::new(Vec::new());

/// The push of review choice p, in a fresh process of the just-installed harness when there is one. -> True when the push went through.
pub fn push_after_keep() -> bool {
    // Comment (decision): the keep installs the kept code, but the push that followed ran on the code already loaded, so a CI wait fix showed only one push later (seen 2026-12-09: 'gh is not available' right after installing the fix)
    let inst = JUST_INSTALLED.lock().unwrap().first().cloned();
    if let Some(inst) = inst {
        flush_out();
        let side = std::env::temp_dir().join(format!("harness-push-{}-{}.txt", std::process::id(), (now() * 1e6) as u64)).to_string_lossy().into_owned();
        let _ = std::fs::write(&side, "");
        let cwd = std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let rc = installed_command(&inst, true).args(["--workspace", &cwd, "--push-kept"]).env("LLM_HARNESS_PUSH_KEPT_OUT", &side).status().ok().map(|s| s.code().unwrap_or(1));
        let told = std::fs::read(&side).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let _ = std::fs::remove_file(&side);
        // Comment (order): the child printed to the terminal itself, so its text joins this run's copy (the review's record) without being printed again
        if !told.is_empty() {
            tee_parts_append(&told);
        }
        if let Some(rc) = rc {
            return rc == 0;
        }
    }
    run_repo_ops(&[json!({"kind": "push", "what": ""})])
}

/// --push-kept: the push of a keep, run by the freshly installed harness. Exit 0 when it went through.
pub fn push_kept_cli() -> i32 {
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() {
        println!("{err}");
        return 1;
    }
    let ok = run_repo_ops(&[json!({"kind": "push", "what": ""})]);
    if let (Some(side), Some(text)) = (env("LLM_HARNESS_PUSH_KEPT_OUT").filter(|s| !s.is_empty()), tee_text()) {
        let _ = std::fs::write(side, text);
    }
    if ok { 0 } else { 1 }
}

/// _LAUNCH_WATCH: set while the launch watch runs; the menu clears it once it asks something.
pub static LAUNCH_WATCH: AtomicBool = AtomicBool::new(false);

/// The launcher's entry (run.cmd, run.sh): opens the menu, or with --install-only brings this install up to date. Returns the exit code.
// Comment (workaround): Python ended the process with sys.exit; the code is returned for main to exit with
pub fn launch_cli() -> i32 {
    let argv: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let only = argv.iter().any(|a| a == "--install-only");
    let rest: Vec<String> = argv.iter().filter(|a| !["--launch", "--install-only"].contains(&a.as_str())).cloned().collect();
    let target = dirname(&SELF_PATH);
    if only {
        return update_install(false);
    }
    // Comment (decision): the owner's launch sat on a black window for minutes with nothing to go on (2026-12-09); if the menu has not asked anything within LLM_HARNESS_LAUNCH_WATCH seconds (15), Python prints where every thread is, so a stuck launch says why instead of staying blank
    // Comment (workaround): Rust has no faulthandler to dump every thread's stack; the watch thread says on stderr that the menu has not asked anything yet
    let watch: f64 = env("LLM_HARNESS_LAUNCH_WATCH").filter(|s| !s.is_empty()).and_then(|s| s.trim().parse().ok()).unwrap_or(15.0);
    if watch > 0.0 {
        LAUNCH_WATCH.store(true, Ordering::SeqCst);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs_f64(watch));
            if LAUNCH_WATCH.load(Ordering::SeqCst) {
                eprintln!("Timeout ({watch}s): the menu has not asked anything yet (launch watch, LLM_HARNESS_LAUNCH_WATCH)");
            }
        });
    }
    println!("  llm_harness v{VERSION}: opening the menu...");
    flush_out();
    // Comment (decision): the owner wants updates on request only: a first install from the harness folder installs by itself (run.cmd and run.sh do that before any harness is installed), --install-only (how chats install after a commit) installs, and a run by hand opens the menu, whose u pulls and installs; here it only says when the harness folder holds changes not installed yet (2026-12-06)
    let src = install_source();
    let waiting = !src.is_empty() && !install_changes(&src, &target).is_empty();
    if waiting {
        println!("  The harness folder {src} has changes that are not installed: press u in the menu to install them (u also pulls the latest from its repository).");
    }
    // Comment (decision): the owner saw the menu print its options very late on Windows (2026-12-09), where every Python start costs about a second; this process is the installed harness already (target is its own folder), so it opens the menu itself instead of starting Python again for the same file
    let code = if normcase(&real_path(&join(&[&target, "harness.py"]))) == normcase(&real_path(&SELF_PATH)) {
        menu_cli()
    } else {
        installed_command(&target, false).arg("--menu").args(&rest).status().map(|s| s.code().unwrap_or(1)).unwrap_or(1)
    };
    if env("LLM_HARNESS_PAUSE").is_some_and(|s| !s.is_empty()) && std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        let _ = ask_line("Press Enter to close...");
    }
    code
}

/// The folder the harness keeps per-user data in; LLM_HARNESS_HOME moves it.
pub fn home_dir() -> String {
    env("LLM_HARNESS_HOME").filter(|s| !s.is_empty()).unwrap_or_else(|| join(&[&expand_home(), ".llm_harness"]))
}

fn expand_home() -> String {
    env("USERPROFILE").filter(|s| !s.is_empty()).or_else(|| env("HOME").filter(|s| !s.is_empty())).unwrap_or_else(|| "~".into())
}

/// sys.stdout.flush()
fn flush_out() {
    use std::io::Write;
    let _ = std::io::stdout().flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_copy_holds_the_commit_and_no_later_edit() {
        let d = std::env::temp_dir().join(format!("r4b-copy-{}", std::process::id()));
        let (src, home) = (d.join("src"), d.join("home"));
        crate::storage::make_dirs(&src).unwrap();
        crate::storage::make_dirs(&home).unwrap();
        let s = src.to_string_lossy().into_owned();
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let old = std::env::var("LLM_HARNESS_HOME").ok();
        std::env::set_var("LLM_HARNESS_HOME", &home);
        let commit = |text: &str| {
            std::fs::write(src.join("a.txt"), text).unwrap();
            src_git(&s, &["add", "-A"]);
            src_git(&s, &["-c", "user.email=t@example.com", "-c", "user.name=t", "commit", "-qm", text]);
            src_git(&s, &["rev-parse", "HEAD"]).1
        };
        src_git(&s, &["init", "-q"]);
        let one = commit("one");
        std::fs::write(src.join("a.txt"), "edited meanwhile").unwrap();
        std::fs::write(src.join("new.txt"), "x").unwrap();
        let copy = kept_copy(&s, &one).unwrap();
        let read = |n: &str| std::fs::read_to_string(Path::new(&copy).join(n)).unwrap_or_default();
        assert_eq!((read("a.txt").as_str(), read("new.txt").as_str()), ("one", ""));
        std::fs::remove_file(src.join("new.txt")).unwrap();
        let two = commit("two");
        std::fs::write(Path::new(&copy).join("a.txt"), "touched").unwrap();
        std::fs::write(Path::new(&copy).join("stray.txt"), "x").unwrap();
        assert_eq!(kept_copy(&s, &two).unwrap(), copy);
        assert_eq!((read("a.txt").as_str(), read("stray.txt").as_str()), ("two", ""));
        assert!(kept_copy(&s, "0123456789012345678901234567890123456789").is_err());
        let path = { let t = install_turn(); assert!(isfile(&t.0)); t.0.clone() };
        assert!(!isfile(&path));
        std::fs::write(&path, "99999999").unwrap();
        drop(install_turn());
        match old {
            Some(v) => std::env::set_var("LLM_HARNESS_HOME", v),
            None => std::env::remove_var("LLM_HARNESS_HOME"),
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_changed_opencode_plugin_is_installed() {
        let d = std::env::temp_dir().join(format!("r4b-oc-{}", std::process::id()));
        let (src, oc) = (d.join("src"), d.join("opencode"));
        let (from, to) = (src.join("adapters").join("opencode").join("terminal-only"), oc.join("plugins").join("terminal-only"));
        crate::storage::make_dirs(&from).unwrap();
        std::fs::write(from.join("index.ts"), "new").unwrap();
        let (s, o) = (src.to_string_lossy().into_owned(), oc.to_string_lossy().into_owned());
        assert!(opencode_changes(&s, &o).is_empty(), "without OpenCode there is nothing to install");
        crate::storage::make_dirs(&to).unwrap();
        assert_eq!(opencode_changes(&s, &o).len(), 1, "a missing plugin is installed");
        std::fs::write(to.join("index.ts"), "old").unwrap();
        assert_eq!(opencode_changes(&s, &o).len(), 1, "an old plugin is replaced");
        std::fs::write(to.join("index.ts"), "new").unwrap();
        assert!(opencode_changes(&s, &o).is_empty(), "the same plugin is up to date");
        std::fs::rename(to.join("index.ts"), to.join("index.ts.disabled")).unwrap();
        assert!(opencode_changes(&s, &o).is_empty(), "a plugin switched off is no reason to install");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn install_bits() {
        let d = std::env::temp_dir().join(format!("r4b-inst-{}", std::process::id()));
        let (src, tgt) = (d.join("src"), d.join("tgt"));
        for p in [src.join("knowledge").join("a"), tgt.join("knowledge")] {
            crate::storage::make_dirs(p).unwrap();
        }
        let (s, t) = (src.to_string_lossy().into_owned(), tgt.to_string_lossy().into_owned());
        std::fs::write(src.join("harness.py"), "x").unwrap();
        std::fs::write(src.join("knowledge").join("a").join("k.md"), "k").unwrap();
        std::fs::write(tgt.join("harness.py"), "x").unwrap();
        std::fs::write(tgt.join("knowledge").join("old.md"), "o").unwrap();
        let sep = std::path::MAIN_SEPARATOR_STR;
        let rels: Vec<String> = install_shipped(&s).into_iter().map(|x| x.1).collect();
        assert_eq!(&rels[..3], &["harness.py".to_string(), "workflow_commands.txt".into(), launcher_name().into()]);
        assert_eq!(rels[3], format!("knowledge{sep}a{sep}k.md"));
        assert_eq!(install_changes(&s, &t), vec![format!("knowledge{sep}a{sep}k.md"), format!("knowledge{sep}old.md")]);
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(norm_path("a/./b//c"), format!("a{sep}b{sep}c"));
    }
}
