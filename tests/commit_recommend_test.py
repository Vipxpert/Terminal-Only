# /llm_harness/tests/commit_recommend_test.py
"""Commit recommendation test: a trusted chat's commit is refused without a recommendation in its script and goes ahead with one, which is saved for the new commit; a later memory-only commit keeps it, a later code commit hides it."""
import contextlib
import importlib.util
import io
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="crec-home-")
try:
    spec = importlib.util.spec_from_file_location("hh_crec", HARNESS)
    h = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(h)
except (ImportError, FileNotFoundError):
    print("SKIP commit recommend (in-process; the Rust test suite_ports_sessions::commit_recommend_suite has these checks)")
    sys.exit(0)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-600:]))


def git(*a):
    return subprocess.run(["git"] + list(a), capture_output=True, text=True).stdout.strip()


repo = tempfile.mkdtemp(prefix="crec-repo-")
os.chdir(repo)
git("init", "-q", "-b", "trust/x")
git("config", "user.email", "t@example.com")
git("config", "user.name", "t")
open("a.txt", "w").write("1\n")
git("add", "a.txt")
git("commit", "-qm", "start")
h.agent_mode = lambda: True
h.TRUSTED = {"session": "s"}
h.CURRENT_SESSION = None
calls = []
h.desk_queue_review = lambda: calls.append("review")
h.desk_recommend = lambda P, args: calls.append(("rec", args))
op = {"kind": "commit", "msg": "fix(x): change a", "paths": ["a.txt"]}
open("a.txt", "w").write("2\n")
buf = io.StringIO()
with contextlib.redirect_stdout(buf):
    ok = h.run_git_ops([op])
check("without a recommendation the trusted commit is refused", ok is False and "COMMIT REFUSED" in buf.getvalue() and git("log", "--oneline").count("\n") == 0, buf.getvalue())
h.COMMIT_RECOMMEND = ({"session": "s"}, "--recommend p | tested")
buf = io.StringIO()
with contextlib.redirect_stdout(buf):
    ok = h.run_git_ops([op])
check("with one it commits, then queues the review and saves the recommendation", ok is not False and "COMMITTED" in buf.getvalue() and calls == ["review", ("rec", "--recommend p | tested")], (buf.getvalue(), calls))
head = git("rev-parse", "HEAD")
h.save_recommendation("k", "trust/x", "p", "tested", "s", head)
check("the recommendation shows for the commit it was given for", (h.review_recommendation("k", "trust/x") or {}).get("key") == "p")
os.makedirs(".llm_harness", exist_ok=True)
open(".llm_harness/notes.md", "w").write("n\n")
git("add", ".llm_harness/notes.md")
git("commit", "-qm", "chore(harness): update project memory")
check("a later memory-only commit keeps it", (h.review_recommendation("k", "trust/x") or {}).get("key") == "p")
open("a.txt", "w").write("3\n")
git("commit", "-qam", "fix(x): more")
check("a later code commit hides it", h.review_recommendation("k", "trust/x") is None)
print("commit recommend: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
