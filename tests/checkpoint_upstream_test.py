# /llm_harness/tests/checkpoint_upstream_test.py
"""2026-12-19: the owner came back to a machine whose folder sat on another chat's empty trust checkpoint, 62 commits behind origin/main; the checkpoint has no upstream, so neither the footer nor @GIT_STATUS said so. Now both compare it with its base branch's upstream and name @GIT_PULL, which fast-forwards an empty checkpoint and its base together. Runs the given harness: the user's own --trust makes the checkpoint, and a run's footer and @GIT_STATUS are read."""
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="cp-up-home-")
os.environ["LLM_HARNESS_FETCH"] = "0"
for k in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "LLM_HARNESS_HOST_SESSION"):
    os.environ.pop(k, None)
AGENT = dict(os.environ, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1")
GIT = ["git", "-c", "user.name=t", "-c", "user.email=t@t"]
root = tempfile.mkdtemp(prefix="cp-up-")
remote, ws, other = (os.path.join(root, n) for n in ("remote.git", "ws", "other"))
subprocess.run(["git", "init", "-q", "--bare", "-b", "main", remote], check=True)
subprocess.run(["git", "clone", "-q", remote, ws], check=True, stderr=subprocess.DEVNULL)
subprocess.run(GIT + ["commit", "-q", "--allow-empty", "-m", "init"], cwd=ws, check=True)
subprocess.run(["git", "push", "-q", "-u", "origin", "main"], cwd=ws, check=True)
RESULTS = []
STEP = [0]


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-900:])


def run(session, *lines, env=None):
    STEP[0] += 1
    script = "\n".join(["@SCRIPT [R: step %d]" % STEP[0], "@WORKSPACE " + ws, "@SESSION %s" % session] + list(lines) + [""])
    p = subprocess.run([sys.executable, HARNESS], input=script.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env or os.environ, cwd=ws, timeout=180)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def branch():
    return subprocess.run(["git", "branch", "--show-current"], cwd=ws, capture_output=True, text=True).stdout.strip()


# Comment: the worker is a host chat's session; the user trusts it at the terminal, which starts its empty checkpoint branch from main
run("worker | trusted work", "@GIT_STATUS", env=AGENT)
trust = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--trust", "worker"], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180, env=dict(os.environ, LLM_SKIP_DOCKER="1")).stdout.decode("utf-8", "replace")
cp = branch()
if not cp.startswith("trust/worker"):
    check("--trust starts the checkpoint branch the checks need", False, trust)
    sys.exit(1)
subprocess.run(["git", "clone", "-q", remote, other], check=True, stderr=subprocess.DEVNULL)
for i in range(3):
    subprocess.run(GIT + ["commit", "-q", "--allow-empty", "-m", "elsewhere %d" % i], cwd=other, check=True)
subprocess.run(["git", "push", "-q", "origin", "main"], cwd=other, check=True)
out = run("look | a look at the project", "@GIT_STATUS")
foot = [line for line in out.splitlines() if "origin/main has" in line]
check("on an empty trust checkpoint, the footer says how far behind its base's upstream is and that @GIT_PULL updates the checkpoint and main", any("origin/main has 3 commit(s)" in line and "trust checkpoint " + cp in line and "@GIT_PULL fast-forwards this empty checkpoint and main" in line for line in foot), foot or out[-1500:])
# Comment (order): the footer is what fetches the base's upstream, and it comes after the script's @GIT_STATUS, which compares with the copy last fetched (LLM_HARNESS_FETCH=0 keeps the run's own fetch off); so @GIT_STATUS is read on the run after the footer that fetched
out = run("look | a look at the project", "@GIT_STATUS")
check("@GIT_STATUS names the base's upstream and shows behind 3", "origin/main (the upstream of main" in out and "behind 3" in out, out.split("=== THIS SESSION")[0][-1500:])
subprocess.run(["git", "checkout", "-q", "main"], cwd=ws, check=True)
out = run("look | a look at the project", "@GIT_STATUS")
check("on an ordinary branch nothing changes: no checkpoint is named", "trust checkpoint" not in out and "origin/main has 3 commit(s)" in out, [line for line in out.splitlines() if "origin/main" in line] or out[-1200:])
print("checkpoint upstream: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
