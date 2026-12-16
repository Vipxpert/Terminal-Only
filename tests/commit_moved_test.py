# /llm_harness/tests/commit_moved_test.py
"""Commit order test for llm_harness: a @GIT_COMMIT placed before a script's edits, whose paths hold no change yet, runs after the edits and commits them; one whose paths already hold a change keeps its place and commits before the edits, as before."""
import os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def run(ws, *lines):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [C: order %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION alpha | alpha work", "@SCOPE alpha work | a.txt"] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def git(ws, *args):
    return subprocess.run(["git"] + list(args), cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=True).stdout.decode("utf-8", "replace")


def main():
    ws = tempfile.mkdtemp(prefix="harness-commit-moved-")
    with open(os.path.join(ws, "a.txt"), "w", newline="\n") as f:
        f.write("one\n")
    git(ws, "init", "-q")
    git(ws, "config", "user.email", "test@example.com")
    git(ws, "config", "user.name", "test")
    git(ws, "add", "-A")
    git(ws, "commit", "-q", "-m", "start")
    run(ws, "@WORK_MODE solo")
    out = run(ws, "@GIT_COMMIT fix(a): edit a", "/a.txt", "@END_GIT_COMMIT", "@TEXT_REPLACE /a.txt", "=== OLD ===", "one", "=== NEW ===", "two", "=== END ===", "@SCOPE_END")
    check("a commit with nothing to commit yet is moved after the edits", "[COMMIT MOVED]" in out and "[COMMITTED]" in out, out)
    check("and @SCOPE_END in the same script releases after the moved commit", "[SCOPE] alpha scope released" in out and "[RELEASE REFUSED]" not in out, out)
    check("and the edit is in that commit", "two" in git(ws, "show", "HEAD:a.txt") and not git(ws, "status", "--porcelain", "--", "a.txt").strip(), git(ws, "log", "--oneline"))
    with open(os.path.join(ws, "a.txt"), "w", newline="\n") as f:
        f.write("three\n")
    out = run(ws, "@GIT_COMMIT fix(a): earlier slice", "/a.txt", "@END_GIT_COMMIT", "@TEXT_REPLACE /a.txt", "=== OLD ===", "three", "=== NEW ===", "four", "=== END ===")
    check("a commit whose paths already changed keeps its place", "[COMMIT MOVED]" not in out and "[COMMITTED]" in out and "[COMMIT ORDER]" in out, out)
    check("so it holds the earlier change and the new edit stays uncommitted", "three" in git(ws, "show", "HEAD:a.txt") and bool(git(ws, "status", "--porcelain", "--", "a.txt").strip()), git(ws, "log", "--oneline"))
    print("commit moved: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
