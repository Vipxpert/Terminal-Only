# /llm_harness.swarm-readme-intro-integrate/tests/review_recommend_stale_test.py
"""2026-12-14: the owner answered a --trust review before the chat's '@DESK --recommend' arrived; the recommendation was saved on the new, empty checkpoint and the next review showed it under different work. A recommendation now belongs to the commit it was given for, and one sent while the checkpoint has nothing to review is refused."""
import json
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="rec-stale-home-")
WS = tempfile.mkdtemp(prefix="rec-stale-ws-")
GIT = ["git", "-c", "user.name=t", "-c", "user.email=t@t"]
subprocess.run(["git", "init", "-q", "-b", "main"], cwd=WS, check=True)
subprocess.run(GIT + ["commit", "-q", "--allow-empty", "-m", "init"], cwd=WS, check=True)
base = subprocess.run(["git", "rev-parse", "HEAD"], cwd=WS, capture_output=True, text=True).stdout.strip()
subprocess.run(["git", "checkout", "-q", "-b", "trust/x-1"], cwd=WS, check=True)
sys.path.insert(0, os.path.dirname(HARNESS))
try:
    import harness as hh  # noqa: E402
except ImportError:
    print("SKIP review recommend stale (in-process; the Rust test suite_ports::review_recommend_stale has these checks)")
    sys.exit(0)

g = hh.run_git.__globals__
g["enter_workspace"](WS)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-600:])


key = g["trust_key"]()
os.makedirs(os.path.dirname(g["trust_path"]()), exist_ok=True)
with open(g["trust_path"](), "w") as f:
    json.dump({key: {"checkpoint": {"branch": "trust/x-1", "base_branch": "main", "base_sha": base, "since": 0}}}, f)
check("a recommendation on a checkpoint with no commit yet is refused", g["desk_recommend"]({"session": "s"}, "--recommend p | old words") is False and g["review_recommendation"](key, "trust/x-1") is None)
subprocess.run(GIT + ["commit", "-q", "--allow-empty", "-m", "work 1"], cwd=WS, check=True)
check("one given after a commit is saved and shown", g["desk_recommend"]({"session": "s"}, "--recommend k | for work 1") and (g["review_recommendation"](key, "trust/x-1") or {}).get("why") == "for work 1")
subprocess.run(GIT + ["commit", "-q", "--allow-empty", "-m", "work 2"], cwd=WS, check=True)
check("a later commit hides it, since it never saw that work", g["review_recommendation"](key, "trust/x-1") is None)
print("review recommend stale: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
