# /llm_harness/tests/swarm_pace_test.py
"""Antigravity trial 2026-12-13 (swarm_smoke_w12): a leader called a slow worker stuck after 3 minutes, and the worker's report arrived twice. A leader's @PING now names each of its workers with how long its scripts take and how long to wait before calling it stuck, and a message nearly the same as one its receiver has not read yet is queued once. Runs the given program: the swarm roster and a worker's finished runs are written where the program keeps them, the leader's @PING reads them, and a worker in its own worktree sends its report twice."""
import json
import os
import re
import subprocess
import sys
import tempfile
import time

HARNESS = os.path.abspath(sys.argv[1])
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE", "CODEX_", "OPENCODE")) or k in ("LLM_HARNESS_SELF", "LLM_HARNESS_BIN")}
ENV.update(LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="swarm-pace-home-"), LLM_SKIP_DOCKER="1", LLM_HARNESS_SWARM_WATCH="0")
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-900:])


def run(ws, session, *lines):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [P: pace %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION %s | %s work" % (session, session)] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), cwd=ws, env=ENV, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def line_of(out, name):
    m = re.search(r"^\s*%s: (.*)$" % re.escape(name), out.split("Your workers:")[-1], re.M) if "Your workers:" in out else None
    return m.group(1) if m else ""


ws = os.path.realpath(tempfile.mkdtemp(prefix="swarm-pace-ws-"))
subprocess.run(["git", "init", "-q"], cwd=ws, check=True)
other = os.path.realpath(tempfile.mkdtemp(prefix="swarm-pace-leader-"))
run(ws, "lead", "@LIST_DIR /")
run(other, "lead", "@LIST_DIR /")
run(ws, "w1", "@LIST_DIR /")
shared = os.path.join(ws, ".git", "llm_harness")
# Comment (constraint): whole seconds keep (last - started) / 3 at exactly 60; a fractional now gave 59.999..., which the engine truncates to 'wait at least 179s'
now = int(time.time())
gd = tempfile.mkdtemp(prefix="swarm-pace-gitdir-")
rd = os.path.join(gd, "llm_harness", "runs")
os.makedirs(rd)
for i, at in enumerate((now - 240, now - 180, now - 120)):
    p = os.path.join(rd, "S-%d.json" % i)
    with open(p, "w") as f:
        json.dump({"id": "S-%d" % i}, f)
    os.utime(p, (at, at))
with open(os.path.join(rd, "side_x.json"), "w") as f:
    json.dump({}, f)
# Comment: pid 0 is a loop with no pid on record, so it counts as running; 999999 is a pid no process holds
w = {"leader": "lead", "state": "running", "started": now - 300, "git_dir": gd, "pid": 0, "worktree": ws, "leader_ws": other}
roster = {"w1": w, "w2": dict(w, leader="other"), "w3": dict(w, git_dir=tempfile.mkdtemp(), worktree=tempfile.mkdtemp()), "w4": dict(w, pid=999999, worktree=tempfile.mkdtemp())}
with open(os.path.join(shared, "swarm.json"), "w") as f:
    json.dump(roster, f)
out = run(ws, "lead", "@PING")
l1 = line_of(out, "w1")
ago = re.search(r"the last (\d+)s ago", l1)
check("a worker's pace: scripts finished, about how long each, and how long to wait before calling it stuck", "3 script(s) finished, about 60s each" in l1 and ago and 120 <= int(ago.group(1)) <= 150 and "wait at least 180s" in l1, out[-1500:])
fresh = re.search(r"no script finished yet, (\d+)s after it started", line_of(out, "w3"))
check("a worker with no script yet: says the first one can take a minute or more", fresh and 300 <= int(fresh.group(1)) <= 330, line_of(out, "w3") or out[-1500:])
check("a leader's @PING lists its own running workers with their pace, not another leader's", "Your workers:" in out and l1 and not line_of(out, "w2"), out[-1500:])
l4 = line_of(out, "w4")
check("a worker whose loop pid has exited is reported as ended instead of telling the leader to wait", "ended (loop process 999999 stopped)" in l4 and "wait at least" not in l4, l4 or out[-1500:])
a = "Probed /README.md lines 1-20: title is \"Vipxpert Zero OS\" (lightweight headless audio OS). Task done, nothing left."
b = "Probed /README.md lines 1-20; title is \"Vipxpert Zero OS\" (lightweight headless audio OS). Task complete, nothing left."


def send(text):
    """The worker w1, in its own worktree, sends text to its leader; -> (message id, said to be a duplicate)."""
    got = run(ws, "w1", "@MESSAGE lead | %s | wait none" % text)
    m = re.search(r"\[SENT( \(duplicate\))?\] message \[(PM-\d+)\] to lead \(swarm", got)
    return (m.group(2), bool(m.group(1))) if m else (got[-900:], None)


m1, d1 = send(a)
m2, d2 = send(b)
check("the same report sent again under a new script, still unread, is queued once", m1 == m2 and d1 is False and d2 is True, (m1, d1, m2, d2))
m3, d3 = send("Blocked: the build fails in scripts/x.py, need a decision")
check("a different message from the same worker is a new one", m3 != m1 and d3 is False, (m3, d3))
read = run(other, "lead", "@LIST_DIR /")
m4, d4 = send(a)
check("once the receiver has read it, the same text sent again is new", m1 in read and m4 != m1 and d4 is False, (m4, d4, read[-900:]))
print("swarm pace: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
