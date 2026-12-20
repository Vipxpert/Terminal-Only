# /llm_harness/tests/checkpoint_guard_test.py
"""Checkpoint guard test: while the folder is on a trusted chat's checkpoint branch, another session's commit is refused, the trusted session's own is not, and on any other branch nothing is refused."""
import importlib.util
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="cpguard-home-")
try:
    spec = importlib.util.spec_from_file_location("hh_cpg", HARNESS)
    h = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(h)
except (ImportError, FileNotFoundError):
    print("SKIP checkpoint guard (in-process; the Rust test suite_ports_skills::checkpoint_guard_suite has these checks)")
    sys.exit(0)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-800:]))


def git(cwd, *a):
    return subprocess.run(["git"] + list(a), cwd=cwd, capture_output=True, text=True).stdout.strip()


ws = os.path.realpath(tempfile.mkdtemp(prefix="cpguard-ws-"))
git(ws, "init", "-q", "-b", "main")
git(ws, "config", "user.email", "t@example.com")
git(ws, "config", "user.name", "T")
open(os.path.join(ws, "a.txt"), "w").write("a\n")
git(ws, "add", "a.txt")
git(ws, "commit", "-q", "-m", "base")
os.chdir(ws)
h.enter_workspace(ws)
os.chdir(ws)
h.save_trust(h.trust_key(), {"session": "i18n", "checkpoint": {"branch": "trust/i18n-1", "base": "main"}})
check("on main nothing is refused", h.checkpoint_commit_refusal("tooltips") is None)
git(ws, "checkout", "-q", "-b", "trust/i18n-1")
why = h.checkpoint_commit_refusal("tooltips")
check("on the checkpoint another session's commit is refused, naming the branch, its chat and the way out", why and "trust/i18n-1" in why and "i18n" in why and "--trust review" in why and "@GIT_WORKTREE" in why, why)
check("the trusted session's own commit is not refused", h.checkpoint_commit_refusal("i18n") is None)
print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
