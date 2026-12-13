# /llm_harness/tests/swarm_dead_worker_test.py
"""Antigravity trial 2026-12-13: a worker that died before claiming its session is reported with its log's last lines, a message to it is refused before it is queued (so no wait latches the leader), @HELP SWARM gives the leader's path, and the trust refusal names the @DESK --trust command."""
import io
import json
import os
import sys
import tempfile
from contextlib import redirect_stdout

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="dead-worker-home-")
sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402

RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-600:])


def capture(fn, *a, **k):
    buf = io.StringIO()
    with redirect_stdout(buf):
        r = fn(*a, **k)
    return r, buf.getvalue()


ws = tempfile.mkdtemp(prefix="dead-worker-ws-")
os.chdir(ws)
os.makedirs(os.path.join(ws, ".git", "llm_harness", "swarm"))
hh.MODE = "git"
wt = tempfile.mkdtemp(prefix="dead-worker-wt-")
log = os.path.join(ws, ".git", "llm_harness", "swarm", "w1.log")
with open(log, "w", encoding="utf-8") as f:
    f.write("starting agy\nError: sandbox refused C:/Users/x/.llm_harness/harness.py (Errno 13)\n")
hh.swarm_path = lambda: os.path.join(ws, ".git", "llm_harness", "swarm.json")
roster = {"w1": {"leader": "lead", "state": "running", "pid": 0, "worktree": wt, "log": log, "host": "antigravity"},
          "w2": {"leader": "lead", "state": "running", "pid": 0, "worktree": tempfile.mkdtemp(), "log": os.path.join(ws, "none.log"), "host": "antigravity"}}
with open(hh.swarm_path(), "w") as f:
    json.dump(roster, f)
hh.pid_alive = lambda pid: False

why = hh.swarm_unclaimed_dead("w1")
check("a worker that died before claiming its session is unreachable, and says why with its log", why and "never claimed its session" in why and "Errno 13" in why, why)
check("with no log it says the host wrote nothing", "empty or missing" in (hh.swarm_unclaimed_dead("w2") or ""), hh.swarm_unclaimed_dead("w2"))
r, out = capture(hh.swarm_wake, "lead", "w1")
check("waking it fails with the log's last lines", r is False and "[WORKER NOT RESUMED] w1" in out and "Errno 13" in out, out)
hh.save_trust(os.path.normcase(os.path.realpath(wt)), {"session": "w1", "host_session_id": "abc"})
check("a worker that claimed its session is not called unreachable", hh.swarm_unclaimed_dead("w1") is None)
roster["w1"]["state"] = "closed"
with open(hh.swarm_path(), "w") as f:
    json.dump(roster, f)
check("a closed worker is not reported as dead here", hh.swarm_unclaimed_dead("w1") is None)
_, out = capture(hh.print_help, "SWARM", "bash")
check("@HELP SWARM gives the leader's path and the hosts", "@ROLE leader" in out and "@DESK --trust" in out and "run <host>" in out and "antigravity" in out and "claude-code" in out, out)
hh.trust_for = lambda me: None
msg = hh.swarm_gate({}, "lead", "antigravity", [])
check("the trust refusal names the @DESK --trust command", msg and "@DESK --trust lead" in msg, msg)
wt3 = tempfile.mkdtemp(prefix="dead-worker-wt3-")
agy_log = os.path.join(ws, ".git", "llm_harness", "swarm", "w3.agy.log")
with open(agy_log, "w", encoding="utf-8") as f:
    f.write("I1213 16:58:14.540129 1 session.go:221] Print mode: conversation=b8c5acf3-0cdf-4d04-a3d1-de10655c1e91, sending message\n")
roster["w3"] = {"leader": "lead", "state": "running", "pid": 0, "worktree": wt3, "log": os.path.join(ws, "w3.log"), "host": "antigravity", "host_log": agy_log}
with open(hh.swarm_path(), "w") as f:
    json.dump(roster, f)
check("an unclaimed antigravity worker whose own log names its conversation is not called unreachable", hh.swarm_unclaimed_dead("w3") is None, hh.swarm_unclaimed_dead("w3"))
spawned = []
hh.swarm_spawn = lambda cmd, cwd, env, log: (spawned.append(cmd) or (4242, None))
hh.swarm_watch_open = lambda name, w: None
os.environ.pop("LLM_HARNESS_SWARM_RESUME_CMD", None)
r, out = capture(hh.swarm_wake, "lead", "w3")
cmd = (hh.load_json(hh.swarm_run_path("w3"), {}) or {}).get("cmd") or []
check("waking it resumes that conversation, keeping agy's log", r is True and "b8c5acf3-0cdf-4d04-a3d1-de10655c1e91" in cmd and cmd[1:3] == ["--log-file", agy_log], (out, cmd))
check("and asks it to send its first script again in the foreground", any("first harness script" in a and "in the foreground" in a for a in cmd) and "to send its first harness script again" in out, (out, cmd))
check("the worker prompt asks for foreground harness runs", "never as a background command" in hh.SWARM_PROMPT)
out_log = os.path.join(ws, "w4.log")
with open(out_log, "w", encoding="utf-8") as f:
    f.write("I1213 17:17:09.245654 1 session.go:221] Print mode: conversation=20ae6577-71c8-45a9-bb6c-701caf13106d, sending message\nroot agent idle; waiting for 1 background task(s) to finish\n")
roster["w4"] = {"leader": "lead", "state": "running", "pid": 0, "worktree": tempfile.mkdtemp(prefix="dead-worker-wt4-"), "log": out_log, "host": "antigravity", "host_log": os.path.join("nowhere", "w4.agy.log")}
with open(hh.swarm_path(), "w") as f:
    json.dump(roster, f)
r, out = capture(hh.swarm_wake, "lead", "w4")
cmd = (hh.load_json(hh.swarm_run_path("w4"), {}) or {}).get("cmd") or []
check("with agy's own log missing, the id in the worker's output log resumes it", r is True and "20ae6577-71c8-45a9-bb6c-701caf13106d" in cmd and spawned[-1][-2:] == ["--swarm-run", "w4"], (out, cmd, spawned[-1]))
import subprocess  # noqa: E402
repo = tempfile.mkdtemp(prefix="dead-worker-repo-")
g = ["git", "-c", "user.email=t@example.invalid", "-c", "user.name=t"]
subprocess.run(g + ["init", "-q"], cwd=repo, check=True)
subprocess.run(g + ["commit", "-q", "--allow-empty", "-m", "start"], cwd=repo, check=True)
wtp = os.path.join(tempfile.mkdtemp(prefix="dead-worker-wts-"), "w5")
subprocess.run(g + ["worktree", "add", "-q", "-b", "w5", wtp], cwd=repo, check=True)
gd = os.path.join(repo, ".git", "worktrees", "w5")
dirs = [os.path.realpath(d) for d in hh.swarm_agy_dirs({"path": wtp, "git_dir": gd})]
check("an antigravity worker's sandbox is allowed its own git folder and the shared one", dirs == [os.path.realpath(gd), os.path.realpath(os.path.join(repo, ".git"))], dirs)
print("swarm dead worker: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
