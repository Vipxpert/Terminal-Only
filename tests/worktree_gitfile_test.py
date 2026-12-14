# /llm_harness/tests/worktree_gitfile_test.py
"""In a git worktree .git is a file: when git rev-parse fails there, set_mode reads its gitdir pointer itself instead of falling back to .git/llm_harness (which cannot be made); a worktree path with a space keeps its git folder whole."""
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="wt-gitfile-")
sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402

RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-400:])


def git(*args, cwd):
    return subprocess.run(["git", "-c", "user.email=t@example.invalid", "-c", "user.name=t"] + list(args), cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=True).stdout.decode()


def real(p):
    return os.path.normcase(os.path.realpath(p))


base = tempfile.mkdtemp(prefix="wt gitfile ")
repo = os.path.join(base, "main repo")
os.makedirs(repo)
git("init", "-q", cwd=repo)
git("commit", "-q", "--allow-empty", "-m", "start", cwd=repo)
wt = os.path.join(base, "the worker")
git("worktree", "add", "-q", "-b", "w1", wt, cwd=repo)
want_gd = real(os.path.join(wt, git("rev-parse", "--git-dir", cwd=wt).strip()))
want_common = real(os.path.join(repo, ".git"))

found = hh.gitfile_dirs(wt)
check("gitfile_dirs reads the worktree's git folder and the common one", found and (real(found[0]), real(found[1])) == (want_gd, want_common), found)
check("gitfile_dirs is None for a main checkout, whose .git is a folder", hh.gitfile_dirs(repo) is None)

start = os.getcwd()
os.chdir(wt)
try:
    hh.set_mode("git")
    check("with git working, a path with spaces stays whole", real(hh.HARNESS_DIR) == os.path.join(want_gd, "llm_harness") and real(hh.SHARED_DIR) == os.path.join(want_common, "llm_harness"), (hh.HARNESS_DIR, hh.SHARED_DIR))
    orig = hh.subprocess.run

    def failing(cmd, *a, **k):
        if list(cmd[:2]) == ["git", "rev-parse"]:
            raise OSError("git refused this folder")
        return orig(cmd, *a, **k)

    hh.subprocess.run = failing
    try:
        hh.set_mode("git")
    finally:
        hh.subprocess.run = orig
    check("with git rev-parse failing, HARNESS_DIR follows the .git file", real(hh.HARNESS_DIR) == os.path.join(want_gd, "llm_harness"), hh.HARNESS_DIR)
    check("with git rev-parse failing, SHARED_DIR is the common git folder", real(hh.SHARED_DIR) == os.path.join(want_common, "llm_harness"), hh.SHARED_DIR)
    os.makedirs(hh.HARNESS_DIR, exist_ok=True)
    check("that HARNESS_DIR can be made", os.path.isdir(hh.HARNESS_DIR))
finally:
    os.chdir(start)

print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
