# /llm_harness/tests/swarm_pace_test.py
"""Antigravity trial 2026-12-13 (swarm_smoke_w12): a leader called a slow worker stuck after 3 minutes, and the worker's report arrived twice. A leader's @PING now names each of its workers with how long its scripts take and how long to wait before calling it stuck, and a message nearly the same as one its receiver has not read yet is queued once."""
import os
import subprocess
import sys
import tempfile
import time

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="swarm-pace-home-")
sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402

RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-600:])


ws = tempfile.mkdtemp(prefix="swarm-pace-ws-")
subprocess.run(["git", "init", "-q"], cwd=ws, check=True)
hh.enter_workspace(ws)
gd = tempfile.mkdtemp(prefix="swarm-pace-gitdir-")
rd = os.path.join(gd, "llm_harness", "runs")
os.makedirs(rd)
now = time.time()
started = now - 300
for i, at in enumerate((now - 240, now - 180, now - 120)):
    p = os.path.join(rd, "S-%d.json" % i)
    hh.save_json(p, {"id": "S-%d" % i})
    os.utime(p, (at, at))
hh.save_json(os.path.join(rd, "side_x.json"), {})
w = {"leader": "lead", "state": "running", "started": started, "git_dir": gd, "pid": 0}
line = hh.swarm_pace_line(w, now)
check("a worker's pace: scripts finished, about how long each, and how long to wait before calling it stuck", "3 script(s) finished, about 60s each" in line and "the last 120s ago" in line and "wait at least 180s" in line, line)
fresh = hh.swarm_pace_line(dict(w, git_dir=tempfile.mkdtemp()), now)
check("a worker with no script yet: says the first one can take a minute or more", "no script finished yet, 300s after it started" in fresh, fresh)
hh.save_json(hh.swarm_path(), {"w1": w, "w2": dict(w, leader="other")})
import io
from contextlib import redirect_stdout
buf = io.StringIO()
with redirect_stdout(buf):
    hh.print_ping({"ping": True, "session": "lead"})
out = buf.getvalue()
check("a leader's @PING lists its own running workers with their pace, not another leader's", "Your workers:" in out and "w1: " in out and "w2: " not in out and "60s each" in out, out)
dead_w = dict(w, pid=999999)
old_pa = hh.pid_alive
hh.pid_alive = lambda p: False
try:
    dead_line = hh.swarm_pace_line(dead_w, now)
finally:
    hh.pid_alive = old_pa
check("a worker whose loop pid has exited is reported as ended instead of telling the leader to wait", "ended (loop process 999999 stopped)" in dead_line and "wait at least" not in dead_line, dead_line)
a = "Probed /README.md lines 1-20: title is \"Vipxpert Zero OS\" (lightweight headless audio OS). Task done, nothing left."
b = "Probed /README.md lines 1-20; title is \"Vipxpert Zero OS\" (lightweight headless audio OS). Task complete, nothing left."
other = tempfile.mkdtemp(prefix="swarm-pace-leader-")
m1, d1 = hh.record_peer_message(ws, "w1", other, "swarm", "lead", a, "S-10")
m2, d2 = hh.record_peer_message(ws, "w1", other, "swarm", "lead", b, "S-11")
check("the same report sent again under a new script, still unread, is queued once", m1 == m2 and not d1 and d2, (m1, d1, m2, d2))
m3, d3 = hh.record_peer_message(ws, "w1", other, "swarm", "lead", "Blocked: the build fails in scripts/x.py, need a decision", "S-12")
check("a different message from the same worker is a new one", m3 != m1 and not d3, (m3, d3))
hh.mark_peer_message_delivered([m1])
m4, d4 = hh.record_peer_message(ws, "w1", other, "swarm", "lead", a, "S-13")
check("once the receiver has read it, the same text sent again is new", m4 != m1 and not d4, (m4, d4))
print("swarm pace: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
