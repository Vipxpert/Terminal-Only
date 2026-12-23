# /llm_harness/tests/storage_move_test.py
"""Storage move test: moving the project folder from .llm_harness to .terminal-only (harness_core::storage) is all or nothing and never takes a folder that is not the project's memory. A small program built against the real crate checks it: a git file that cannot be written or read as text stops the move and puts back what it changed; BOM, '**/' and wildcard lines follow; .git/info/exclude follows; an empty folder under the new name blocks the move; the installed harness never moves; a clone's notes and an older git.json count as ours; quoted or other-case paths count as memory."""
import json, os, shutil, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# Comment (decision): LLM_STORAGE_CRATE points the probe at another checkout's harness-core (a commit unpacked with git archive), so a fix can be checked before it is merged here
CRATE = os.path.abspath(os.environ.get("LLM_STORAGE_CRATE") or os.path.join(ROOT, "rust", "crates", "harness-core"))
WORKSPACE = os.path.dirname(os.path.dirname(CRATE))

PROBE = r'''
use harness_core::storage::{in_memory_dir, is_ours, move_project_dir, Moved, NEW_DIR, OLD_DIR};
use std::fs;
use std::path::{Path, PathBuf};

const GIT_JSON: &str = r#"{"version": 1, "work_mode": "solo"}"#;

fn project(base: &Path, tag: &str) -> PathBuf {
    let p = base.join(tag);
    fs::create_dir_all(p.join(OLD_DIR)).unwrap();
    fs::write(p.join(OLD_DIR).join("git.json"), GIT_JSON).unwrap();
    p
}

fn text(p: &Path) -> String {
    String::from_utf8_lossy(&fs::read(p).unwrap_or_default()).into_owned()
}

fn check(name: &str, ok: bool, detail: String) {
    if ok {
        println!("PASS {name}");
    } else {
        println!("FAIL {name}\n    {detail}");
    }
}

fn untouched(r: &Path) -> bool {
    r.join(OLD_DIR).join("git.json").is_file() && !r.join(NEW_DIR).join("git.json").exists()
}

fn main() {
    let base = PathBuf::from(std::env::args().nth(1).expect("a scratch folder"));

    let r = project(&base, "readonly");
    fs::write(r.join(".gitignore"), ".llm_harness/*\n").unwrap();
    let ga = r.join(".gitattributes");
    fs::write(&ga, ".llm_harness/notes.md merge=x\n").unwrap();
    let mut perm = fs::metadata(&ga).unwrap().permissions();
    perm.set_readonly(true);
    fs::set_permissions(&ga, perm).unwrap();
    if fs::OpenOptions::new().append(true).open(&ga).is_ok() {
        println!("SKIP a read-only .gitattributes: this account writes read-only files anyway");
    } else {
        let res = move_project_dir(&r);
        check("a .gitattributes that cannot be written stops the move and puts .gitignore back",
            res.is_err() && text(&r.join(".gitignore")) == ".llm_harness/*\n" && untouched(&r),
            format!("{res:?}, .gitignore now {:?}", text(&r.join(".gitignore"))));
    }

    let r = project(&base, "utf16");
    let mut bytes = vec![0xFFu8, 0xFE];
    for u in ".llm_harness/*\n".encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    fs::write(r.join(".gitignore"), &bytes).unwrap();
    let res = move_project_dir(&r);
    check("a .gitignore that is not UTF-8 (PowerShell 5.1 writes UTF-16) stops the move and stays as it was",
        res.is_err() && fs::read(r.join(".gitignore")).unwrap_or_default() == bytes && untouched(&r),
        format!("{res:?}"));

    let r = project(&base, "lines");
    fs::write(r.join(".gitignore"), "\u{feff}.llm_harness/*\r\n**/.llm_harness/\n.llm_harness*\n!.llm_harness/notes.md\nsrc/.llm_harness\n").unwrap();
    let res = move_project_dir(&r);
    // Comment (decision): the old line stays beside its copy for the new name (storage.rs renamed_lines), since a machine with an older install makes the old folder again and its files must stay ignored; the copy keeps the line's '!', '**/' and CRLF, the BOM stays only at the top, and no line is doubled
    let want = "\u{feff}.llm_harness/*\r\n.terminal-only/*\r\n**/.llm_harness/\n**/.terminal-only/\n.llm_harness*\n.terminal-only*\n!.llm_harness/notes.md\n!.terminal-only/notes.md\nsrc/.llm_harness\n";
    check("each line about the old folder stays and is followed by its copy for the new one (BOM, CRLF, '**/', wildcard and '!' lines), and a nested folder's line stays",
        res == Ok(Moved::Moved) && text(&r.join(".gitignore")) == want && r.join(NEW_DIR).join("git.json").is_file(),
        format!("{res:?}, .gitignore now {:?}", text(&r.join(".gitignore"))));

    let r = project(&base, "exclude");
    let excl = r.join(".git").join("info").join("exclude");
    fs::create_dir_all(excl.parent().unwrap()).unwrap();
    fs::write(&excl, "/.llm_harness/\n").unwrap();
    let res = move_project_dir(&r);
    check("the checkout's .git/info/exclude gains the new folder and keeps the old",
        res == Ok(Moved::Moved) && text(&excl) == "/.llm_harness/\n/.terminal-only/\n",
        format!("{res:?}, exclude now {:?}", text(&excl)));

    let r = project(&base, "emptynew");
    fs::create_dir_all(r.join(NEW_DIR)).unwrap();
    fs::write(r.join(".gitignore"), ".llm_harness/*\n").unwrap();
    let res = move_project_dir(&r);
    check("an empty folder already under the new name blocks the move (a rename on Linux would replace it)",
        res.is_err() && untouched(&r) && fs::read_dir(r.join(NEW_DIR)).map(|d| d.count() == 0).unwrap_or(false) && text(&r.join(".gitignore")) == ".llm_harness/*\n",
        format!("{res:?}"));

    #[cfg(unix)]
    {
        let r = project(&base, "danglinglink");
        std::os::unix::fs::symlink(base.join("nowhere"), r.join(NEW_DIR)).unwrap();
        fs::write(r.join(".gitignore"), ".llm_harness/*\n").unwrap();
        let res = move_project_dir(&r);
        check("a dangling link under the new name stops the move and changes nothing",
            res.is_err() && untouched(&r) && fs::symlink_metadata(r.join(NEW_DIR)).is_ok() && text(&r.join(".gitignore")) == ".llm_harness/*\n",
            format!("{res:?}, .gitignore now {:?}", text(&r.join(".gitignore"))));
    }

    let r = base.join("home");
    let inst = r.join(OLD_DIR);
    fs::create_dir_all(inst.join("bin")).unwrap();
    fs::create_dir_all(inst.join("sessions")).unwrap();
    fs::write(inst.join("bin").join("llm_harness"), "").unwrap();
    fs::write(inst.join("sessions").join("a.json"), r#"{"name": "a", "machine": "m", "status": "unclaimed", "aim": "x"}"#).unwrap();
    fs::write(inst.join("git.json"), GIT_JSON).unwrap();
    let res = move_project_dir(&r);
    check("the installed harness (~/.llm_harness) is never ours and never moves",
        !is_ours(&inst) && res == Ok(Moved::Nothing) && inst.join("bin").join("llm_harness").is_file() && !r.join(NEW_DIR).exists(),
        format!("{res:?}"));

    for (tag, file, body, what) in [
        ("clone", "notes.md", "- [N001] a note from the other device\n", "a clone's notes without the id header"),
        ("policy", "git.json", r#"{"version": 1, "branches": "^(feature|fix)/.+$", "tags_from": "main"}"#, "a git.json with only a branch policy"),
        ("bom", "git.json", "\u{feff}{\"version\": 1, \"work_mode\": \"solo\"}", "a git.json saved with a BOM"),
    ] {
        let d = base.join(tag);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join(file), body).unwrap();
        check(&format!("{what} counts as ours"), is_ours(&d), format!("{file}: {body:?}"));
    }

    let wrong: Vec<String> = [
        ("\".llm_harness/a b.txt\"", true),
        (".LLM_HARNESS/x", true),
        (".Terminal-Only/notes.md", true),
        ("src/.llm_harness/x", false),
        (".llm_harness-backup/x", false),
    ]
    .iter()
    .filter(|(p, want)| in_memory_dir(p) != *want)
    .map(|(p, want)| format!("{p} should be {want}"))
    .collect();
    check("quoted and other-case paths count as memory, look-alikes do not", wrong.is_empty(), wrong.join("; "));
}
'''


def main():
    cargo = shutil.which("cargo")
    if not cargo or not os.path.isfile(os.path.join(CRATE, "Cargo.toml")):
        print("SKIP storage move: needs cargo and rust/crates/harness-core")
        return 0
    tmp = tempfile.mkdtemp(prefix="storage-move-")
    crate, work = os.path.join(tmp, "probe"), os.path.join(tmp, "work")
    os.makedirs(os.path.join(crate, "src"))
    os.makedirs(work)
    with open(os.path.join(crate, "Cargo.toml"), "w") as f:
        f.write('[package]\nname = "storage_move_probe"\nversion = "0.0.0"\nedition = "2021"\n\n[dependencies]\nharness-core = { path = %s }\n\n[workspace]\n' % json.dumps(CRATE.replace("\\", "/")))
    # Comment (constraint): the workspace's lock keeps the probe on the versions already fetched, so --offline builds it inside the sandbox
    if os.path.isfile(os.path.join(WORKSPACE, "Cargo.lock")):
        shutil.copy(os.path.join(WORKSPACE, "Cargo.lock"), os.path.join(crate, "Cargo.lock"))
    with open(os.path.join(crate, "src", "main.rs"), "w") as f:
        f.write(PROBE)
    target = os.environ.get("LLM_PROBE_TARGET") or os.path.join(WORKSPACE, "target")
    b = subprocess.run([cargo, "build", "--offline", "--quiet", "--manifest-path", os.path.join(crate, "Cargo.toml")], capture_output=True, text=True, env=dict(os.environ, CARGO_TARGET_DIR=target), timeout=900)
    exe = os.path.join(target, "debug", "storage_move_probe" + (".exe" if os.name == "nt" else ""))
    if b.returncode != 0 or not os.path.isfile(exe):
        print("FAIL the probe builds against %s\n    %s" % (CRATE, b.stderr[-1500:]))
        shutil.rmtree(tmp, ignore_errors=True)
        return 1
    run = [shutil.copy(exe, os.path.join(tmp, os.path.basename(exe))), work]
    # Comment (workaround): root writes a read-only file anyway, so in a root sandbox the probe runs as nobody, or the case of a git file that cannot be written would only ever be skipped
    if getattr(os, "geteuid", lambda: 1)() == 0 and shutil.which("setpriv"):
        for d in (tmp, work):
            os.chmod(d, 0o777)
        run = ["setpriv", "--reuid=65534", "--regid=65534", "--clear-groups"] + run
    p = subprocess.run(run, capture_output=True, text=True, timeout=300)
    shutil.rmtree(tmp, ignore_errors=True)
    print(p.stdout, end="")
    lines = [l for l in p.stdout.splitlines() if l.startswith(("PASS ", "FAIL "))]
    if p.returncode != 0 or not lines:
        print("FAIL the probe runs against %s\n    %s" % (CRATE, p.stderr[-1500:]))
        return 1
    return 1 if any(l.startswith("FAIL ") for l in lines) else 0


if __name__ == "__main__":
    sys.exit(main())
