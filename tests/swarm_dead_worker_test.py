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
print("swarm dead worker: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
