// /port-r1/rust/crates/harness-core/src/engine/r1/run.rs
//! harness.py L4549-4830 (Stage: Running commands): the git-write guard, stopping a command's process tree, the run banner, the source-write guard and run_command.

use super::pyos::py_splitlines;
use regex::{Captures, Regex};
use std::collections::BTreeSet;
use std::process::{Child, Command, Stdio};
use std::sync::LazyLock;

// Comment (decision): 'git tag' alone, 'git tag --list' and the other listing forms, and 'git stash list' or 'show' only read; the same words with a name, -d, -a or -f still write, so they stay refused; git's global options (-C <path>, -c <key=value>, --git-dir, --work-tree, --no-pager and the like) and a path to git itself are skipped before the subcommand, since 'git -C . reset --hard' or '/usr/bin/git push' slipped past the guard when it expected the subcommand right after 'git'
// Comment (workaround): regex crate has no lookaround/backreferences; the subcommand is matched plainly and git_write_follow checks what Python's (?!...) / (?=...) after stash, tag, worktree and symbolic-ref checked
static GIT_WRITE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(concat!(
    r#"(?i)(^|[;&|(]\s*)(?:"[^"]*[/\\]|[^\s"';&|()]*[/\\])?git(\.exe)?"?(?:\s+(?:-c\s+(?:"[^"]*"|'[^']*'|\S+)|--(?:git-dir|work-tree|namespace|exec-path|config-env)(?:=|\s+)(?:"[^"]*"|'[^']*'|\S+)|--?[a-z][\w-]*))*\s+"#,
    r"(commit|push|pull|reset|rebase|merge|cherry-pick|revert|checkout|switch|stash|clean|restore|am|apply|tag|branch\s+-[dDmM]|worktree|update-ref|symbolic-ref|filter-branch)\b"
)).unwrap());
static STASH_READ: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s+(?:list|show)\b").unwrap());
static TAG_READ: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*(?:$|[;&|)]|-l\b|--list\b|-n\d*\b|--contains\b|--points-at\b|--merged\b|--no-merged\b|--sort\b)").unwrap());
static WORKTREE_READ: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s+list\b").unwrap());
static SYMREF_WRITE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s+\S+\s+\S").unwrap());

fn git_write_follow(c: &Captures, cmd: &str) -> bool {
    let sub = c.get(3).unwrap();
    let rest = &cmd[sub.end()..];
    match sub.as_str().to_lowercase().as_str() {
        "stash" => !STASH_READ.is_match(rest),
        "tag" => !TAG_READ.is_match(rest),
        "worktree" => !WORKTREE_READ.is_match(rest),
        "symbolic-ref" => SYMREF_WRITE.is_match(rest),
        _ => true,
    }
}

/// GIT_WRITE_RE.search(cmd): a git command that changes history or the working tree.
pub fn git_write_search(cmd: &str) -> bool {
    GIT_WRITE_RE.captures_iter(cmd).any(|c| git_write_follow(&c, cmd))
}

/// Stop a command and every process it started.
pub fn kill_tree(proc: &mut Child) {
    if cfg!(windows) {
        let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &proc.id().to_string()]).stdout(Stdio::piped()).stderr(Stdio::piped()).output();
    } else {
        #[cfg(unix)]
        {
            // Comment (workaround): os.killpg from the C runtime, as no allowed crate offers it; the command runs in its own process group (start_new_session)
            extern "C" {
                fn killpg(pgrp: i32, sig: i32) -> i32;
            }
            unsafe {
                killpg(proc.id() as i32, 9);
            }
        }
    }
    let _ = proc.kill();
}

// Comment (decision): a manual chat has no default run limit, since its user can stop a command at the terminal; auto-shell keeps RUN_TIMEOUT because a hung command there would block the host's tool call, and only an explicit --timeout overrides it
/// One-line summary for the === RUN: ... === header: keep short single-line commands intact, and collapse multi-line @RUN_BLOCK commands to their first non-empty line (max 80 chars) + (+N lines) so output never echoes the whole script.
pub fn _run_banner(cmd: &str) -> String {
    let joined = cmd.replace('\r', "");
    let lines: Vec<String> = py_splitlines(&joined).iter().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    let Some(first) = lines.first() else { return String::new() };
    let mut head = first.clone();
    let n = head.chars().count();
    if lines.len() == 1 {
        return if n <= 120 { head } else { format!("{}...", head.chars().take(117).collect::<String>()) };
    }
    if n > 80 {
        head = format!("{}...", head.chars().take(77).collect::<String>());
    }
    format!("{} (+{} lines)", head, lines.len() - 1)
}

pub const RUN_WRITE_EXT: &str = r"\.(?:cs|py|pyi|ts|tsx|js|jsx|mjs|cjs|vue|svelte|go|rs|java|kt|kts|cpp|cc|cxx|c|h|hpp|swift|dart|php|rb|lua|sh|ps1|gd|html|htm|css|scss|sql)";

// Comment (workaround): regex crate has no lookaround/backreferences; was r"[\"']?([^\s\"'<>|;&()]+" + RUN_WRITE_EXT + r")[\"']?(?![\w.])": the character after is matched as (?:$|[^\w.]) and the search goes on from before it
fn path_pat() -> String {
    format!(r#"["']?([^\s"'<>|;&()]+{})(?P<q>["']?)(?:$|[^\w.])"#, RUN_WRITE_EXT)
}

fn lit_pat() -> String {
    format!(r#"[rRbBfF]{{0,2}}["']([^"'\n]+{})["']"#, RUN_WRITE_EXT)
}

static REDIRECT: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r">{{1,2}}\s*{}", path_pat())).unwrap());
static NOT_BEFORE_REDIRECT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[<>=&\d-]$").unwrap());
static OPEN_W: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r#"\bopen\(\s*{}\s*,\s*(?:mode\s*=\s*)?[rRbBfF]{{0,2}}["'][^"']*[wax]"#, lit_pat())).unwrap());
static PATH_W: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"\bPath\(\s*{}\s*\)\s*\.write_(?:text|bytes)\(", lit_pat())).unwrap());
static PS_W: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"(?i)\b(?:Set-Content|Add-Content|Out-File)\b[^|;\n]*?\s(?:-(?:Literal)?Path\s+|-FilePath\s+)?{}", path_pat())).unwrap());
static SED_W: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r#"\bsed\s+(?:-\w*\s+)*-i\S*\s+(?:'[^']*'|"[^"]*"|\S+)\s+{}"#, path_pat())).unwrap());
static TEE_W: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"\btee\s+(?:-a\s+)?{}", path_pat())).unwrap());
static TEMP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:/tmp/|/var/tmp/|\$env:te?mp|%te?mp%|\$\{?tmpdir)").unwrap());

/// re.findall for a pattern built on path_pat(): each match's path, the search going on right after the path and its closing quote, as Python's lookahead consumes nothing; with guard_before, a match whose preceding character is one of [<>=&\d-] is skipped (Python's (?<![<>=&\d-])).
fn find_paths(rx: &Regex, cmd: &str, guard_before: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = 0;
    while at <= cmd.len() {
        let Some(c) = rx.captures_at(cmd, at) else { break };
        let m0 = c.get(0).unwrap();
        if guard_before {
            if let Some(prev) = cmd[..m0.start()].chars().next_back() {
                if NOT_BEFORE_REDIRECT.is_match(&prev.to_string()) {
                    at = m0.start() + cmd[m0.start()..].chars().next().map_or(1, char::len_utf8);
                    continue;
                }
            }
        }
        let p = c.get(1).unwrap();
        out.push(p.as_str().to_string());
        at = c.name("q").map_or(p.end(), |q| q.end()).max(m0.start() + 1);
    }
    out
}

/// Source files a @RUN command writes by itself (a shell redirect, an inline open(..., 'w') or Path(...).write_text, Set-Content, Add-Content or Out-File, sed -i, tee), leaving out temp folders.
pub fn run_source_writes(cmd: &str) -> Vec<String> {
    // Comment (decision): a chat patched and created a Unity project's C# files through python -c inside @RUN_BLOCK (2026-12-18), so nothing was journaled, scoped or undoable and a long block hit Windows' command-line limit; [L1-Script] forbade it only in words
    let mut hits = find_paths(&REDIRECT, cmd, true);
    hits.extend(OPEN_W.captures_iter(cmd).map(|c| c[1].to_string()));
    hits.extend(PATH_W.captures_iter(cmd).map(|c| c[1].to_string()));
    hits.extend(find_paths(&PS_W, cmd, false));
    hits.extend(find_paths(&SED_W, cmd, false));
    hits.extend(find_paths(&TEE_W, cmd, false));
    hits.into_iter().filter(|h| !TEMP.is_match(h)).collect::<BTreeSet<_>>().into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::io::Write as _;

    const PY: &str = r#"
d = json.load(sys.stdin)
print(json.dumps({"git": [bool(h.GIT_WRITE_RE.search(c)) for c in d["git"]], "writes": [h.run_source_writes(c) for c in d["writes"]], "banner": [h._run_banner(c) for c in d["banner"]]}))
"#;

    #[test]
    fn guards_match_python() {
        let d = json!({
            "git": ["git status", "git commit -m x", "git stash list", "git stash", "git stash show -p", "git tag", "git tag --list", "git tag v1", "git tag -n5", "git tag -d v1",
                    "git worktree list", "git worktree add x", "git symbolic-ref HEAD", "git symbolic-ref HEAD refs/heads/x", "git -C . reset --hard", "/usr/bin/git push",
                    "echo hi; git push origin", "git log && git stash list; git stash drop", "git branch -D x", "git branch x", "GIT PUSH", "git --no-pager log", "\"C:/Program Files/Git/bin/git.exe\" checkout x", "git tag; ls", "git -c a=b commit"],
            "writes": ["echo x > a.py", "echo x >> 'b.rs' && cat c.py", "cmd 2> err.py", "a => b.py", "echo > a.pyi", "echo > a.pyc", "echo > a.py.bak", "echo > /tmp/x.py",
                       "python -c \"open('x.py', 'w').write(1)\"", "python -c \"open(r'y.cs', mode='a')\"", "python -c \"open('z.py').read()\"", "Path('k.ts').write_text('')",
                       "Set-Content -Path c.cs -Value x", "x | Out-File out.html", "sed -i 's/a/b/' f.go", "sed -n 's/a/b/' f.go", "echo | tee -a log.sh", "echo>a.py>b.py", "echo > $env:TEMP/a.py", "echo > \"q.vue\"x"],
            "banner": ["", "  ls  ", "a\n\n  b  \nc", "x".repeat(130), format!("{}\nmore", "y".repeat(90)), "one\r\ntwo"]
        });
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let code = format!("import sys, json, re; sys.path.insert(0, {:?}); import harness as h\n{}", root, PY);
        let Ok(mut child) = Command::new("python3").arg("-c").arg(&code).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else { return };
        child.stdin.take().unwrap().write_all(d.to_string().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let s = |k: &str| d[k].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect::<Vec<_>>();
        let got = json!({
            "git": s("git").iter().map(|c| git_write_search(c)).collect::<Vec<_>>(),
            "writes": s("writes").iter().map(|c| run_source_writes(c)).collect::<Vec<_>>(),
            "banner": s("banner").iter().map(|c| _run_banner(c)).collect::<Vec<_>>()
        });
        assert_eq!(got, want);
    }
}
