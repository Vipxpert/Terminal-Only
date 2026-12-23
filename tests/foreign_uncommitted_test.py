# /llm_harness/tests/foreign_uncommitted_test.py
"""A file with another session's uncommitted changes: no edit or commit of it goes through, its holder is told once, and the refused session hears when it is free."""
import os, subprocess, sys, tempfile

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(REPO_ROOT, "harness.py")
WS = tempfile.mkdtemp(prefix="harness-foreigndirty-")
RESULTS = []
STEP = [0]
TOLD = "session beta is blocked by your uncommitted changes in b.py"


def git(*args):
    p = subprocess.run(["git"] + list(args), cwd=WS, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    return p.stdout.decode("utf-8", "replace").strip()


def run(session, *lines):
    STEP[0] += 1
    head = ["@SCRIPT [C: step %d]" % STEP[0], "@SESSION " + session, "@WORKSPACE " + WS]
    p = subprocess.run([sys.executable, HARNESS], input="\n".join(head + list(lines) + [""]).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    return p.stdout.decode("utf-8", "replace").split("=== L1 CONTRACT")[0]


def edit(path, old, new):
    return ["@TEXT_REPLACE " + path, "=== OLD ===", old, "=== NEW ===", new, "=== END ==="]


def commit(subject, *paths):
    return ["@GIT_COMMIT " + subject] + list(paths) + ["@END_GIT_COMMIT"]


def write(rel, text):
    with open(os.path.join(WS, rel), "w", encoding="utf-8", newline="\n") as fh:
        fh.write(text)


def read(rel):
    with open(os.path.join(WS, rel), encoding="utf-8") as fh:
        return fh.read()


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + out[-900:].replace("\n", "\n    "))


def main():
    write("a.py", "a = 1\n")
    write("b.py", "def foo():\n    return 1\n\n\ndef bar():\n    return 2\n")
    git("init", "-q", "-b", "main")
    git("config", "user.email", "t@t")
    git("config", "user.name", "t")
    git("add", "-A")
    git("commit", "-qm", "init")
    run("alpha | setup work mode", "@WORK_MODE solo")

    out = run("alpha | update foo", "@SCOPE foo | b.py#foo", *edit("/b.py", "    return 1", "    return 10"))
    check("alpha edits its own function", "return 10" in read("b.py"), out)

    out = run("beta | update bar", "@SCOPE bar | a.py, b.py#bar", *edit("/b.py", "    return 2", "    return 20"))
    check("beta's edit of the same file is refused and points to @GIT_WORKTREE", "[SHARED FILE] /b.py" in out and "@GIT_WORKTREE" in out and "return 20" not in read("b.py"), out)

    out = run("beta | edit clean a.py", *edit("/a.py", "a = 1", "a = 2"))
    check("beta edits the clean a.py", "a = 2" in read("a.py"), out)
    check("beta is not told b.py is free while alpha's changes stay", "[UNBLOCKED]" not in out, out)

    before = git("rev-parse", "HEAD")
    out = run("beta | commit both", *(commit("feat(a): bump a", "/a.py") + commit("feat(b): update bar", "/b.py")))
    check("two commits are refused before the first one runs", "[COMMIT REFUSED]" in out and "alpha" in out and "[COMMITTED]" not in out and "[RESTORED]" not in out and before == git("rev-parse", "HEAD"), out)

    out = run("alpha | commit foo", *commit("feat(b): update foo", "/b.py"))
    check("alpha commits its edit", "[COMMITTED]" in out, out)
    check("alpha was told once that it blocks beta", out.count(TOLD) == 1, out)
    out = run("alpha | look again", "@LIST_DIR /")
    check("and not a second time", TOLD not in out, out)

    out = run("beta | update bar after alpha's commit", *edit("/b.py", "    return 2", "    return 20"))
    check("beta is told the file is free", "[UNBLOCKED] /b.py" in out, out)
    check("beta edits it", "return 20" in read("b.py"), out)
    out = run("beta | commit both after alpha", *(commit("feat(a): bump a", "/a.py") + commit("feat(b): update bar", "/b.py")))
    check("beta commits both", out.count("[COMMITTED]") == 2, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
