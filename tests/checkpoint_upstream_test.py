# /llm_harness/tests/checkpoint_upstream_test.py
"""2026-12-19: the owner came back to a machine whose folder sat on another chat's empty trust checkpoint, 62 commits behind origin/main; the checkpoint has no upstream, so neither the footer nor @GIT_STATUS said so. Now both compare it with its base branch's upstream and name @GIT_PULL, which fast-forwards an empty checkpoint and its base together."""
import contextlib
import io
import json
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="cp-up-home-")
os.environ["LLM_HARNESS_FETCH"] = "0"
GIT = ["git", "-c", "user.name=t", "-c", "user.email=t@t"]
root = tempfile.mkdtemp(prefix="cp-up-")
remote, ws, other = (os.path.join(root, n) for n in ("remote.git", "ws", "other"))
subprocess.run(["git", "init", "-q", "--bare", "-b", "main", remote], check=True)
subprocess.run(["git", "clone", "-q", remote, ws], check=True)
subprocess.run(GIT + ["commit", "-q", "--allow-empty", "-m", "init"], cwd=ws, check=True)
subprocess.run(["git", "push", "-q", "-u", "origin", "main"], cwd=ws, check=True)
base = subprocess.run(["git", "rev-parse", "HEAD"], cwd=ws, capture_output=True, text=True).stdout.strip()
subprocess.run(["git", "checkout", "-q", "-b", "trust/worker-1"], cwd=ws, check=True)
subprocess.run(["git", "clone", "-q", remote, other], check=True)
for i in range(3):
    subprocess.run(GIT + ["commit", "-q", "--allow-empty", "-m", "elsewhere %d" % i], cwd=other, check=True)
subprocess.run(["git", "push", "-q", "origin", "main"], cwd=other, check=True)
sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402

g = hh.run_git.__globals__
g["enter_workspace"](ws)
os.makedirs(os.path.dirname(g["trust_path"]()), exist_ok=True)
with open(g["trust_path"](), "w") as f:
    json.dump({g["trust_key"](): {"session": "worker", "checkpoint": {"branch": "trust/worker-1", "base_branch": "main", "base_sha": base, "since": 0}}}, f)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-900:])


st = g["upstream_status"]()
check("on an empty trust checkpoint, the base branch's upstream is fetched and compared", st and st["up"] == "origin/main" and st["behind"] == 3 and (st.get("checkpoint") or {}).get("branch") == "trust/worker-1", st)
g["FOOT_MEMO"].clear() if "FOOT_MEMO" in g and hasattr(g["FOOT_MEMO"], "clear") else None
line = g["_foot_upstream"]("")
check("the footer says how far behind it is and that @GIT_PULL updates the checkpoint and main", "origin/main has 3 commit(s)" in line and "trust checkpoint trust/worker-1" in line and "@GIT_PULL fast-forwards this empty checkpoint and main" in line, line)
buf = io.StringIO()
with contextlib.redirect_stdout(buf):
    g["git_status_report"]()
check("@GIT_STATUS names the base's upstream and shows behind 3", "origin/main (the upstream of main" in buf.getvalue() and "behind 3" in buf.getvalue(), buf.getvalue())
subprocess.run(["git", "checkout", "-q", "main"], cwd=ws, check=True)
check("on an ordinary branch nothing changes: no checkpoint is named", (g["upstream_status"]() or {}).get("checkpoint") is None)
print("checkpoint upstream: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
