# /llm_harness/tests/swarm_dead_worker_test.py
"""Antigravity trial 2026-12-13: a worker that died before claiming its session is reported with its log's last lines, a message to it is refused before it is queued (so no wait latches the leader), @HELP SWARM gives the leader's path, and the trust refusal names the @DESK --trust command. Runs the given program: the roster, logs and trust are written where the program keeps them, and the leader's real @MESSAGE, @BRAKE <worker> | resume, @HELP and @SPLIT answer; an antigravity worker's resume is read off the run file the program writes for its loop."""
import json
import os
import re
import subprocess
import sys
import tempfile
import time

HARNESS = os.path.abspath(sys.argv[1])
HOME = tempfile.mkdtemp(prefix="dead-worker-home-")
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE", "CODEX_", "OPENCODE")) or k in ("LLM_HARNESS_SELF", "LLM_HARNESS_BIN")}
ENV.update(LLM_HARNESS_HOME=HOME, LLM_SKIP_DOCKER="1", LLM_HARNESS_SWARM_WATCH="0")
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-900:])


def run(*lines, **extra):
    """A script of the leader's, up to its footer."""
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [P: dead %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION lead | lead work"] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), cwd=ws, env=dict(ENV, **extra), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== THIS SESSION")[0]


ws = os.path.realpath(tempfile.mkdtemp(prefix="dead-worker-ws-"))
subprocess.run(["git", "init", "-q"], cwd=ws, check=True)
run("@LIST_DIR /")
shared = os.path.join(ws, ".git", "llm_harness")
os.makedirs(os.path.join(shared, "swarm"), exist_ok=True)
roster_p = os.path.join(shared, "swarm.json")
wt = os.path.realpath(tempfile.mkdtemp(prefix="dead-worker-wt-"))
log = os.path.join(shared, "swarm", "w1.log")
with open(log, "w", encoding="utf-8") as f:
    f.write("starting agy\nError: sandbox refused C:/Users/x/.llm_harness/harness.py (Errno 13)\n")
# Comment: pid 0 is a loop with no live process, as after a worker's host died
roster = {"w1": {"leader": "lead", "state": "running", "pid": 0, "worktree": wt, "log": log, "host": "antigravity", "leader_ws": ws},
          "w2": {"leader": "lead", "state": "running", "pid": 0, "worktree": tempfile.mkdtemp(), "log": os.path.join(ws, "none.log"), "host": "antigravity", "leader_ws": ws}}


def save_roster():
    with open(roster_p, "w") as f:
        json.dump(roster, f)


save_roster()
out = run("@MESSAGE w1 | are you there? | wait none")
check("a worker that died before claiming its session is unreachable, and says why with its log", "[NOT SENT] message to w1 (nothing waits for it)" in out and "never claimed its session" in out and "Errno 13" in out, out)
out = run("@MESSAGE w2 | and you? | wait none")
check("with no log it says the host wrote nothing", "[NOT SENT] message to w2" in out and "empty or missing" in out, out)
roster["w1"]["state"] = "paused"
save_roster()
out = run("@BRAKE w1 | resume")
check("waking it fails with the log's last lines", "[WORKER NOT RESUMED] w1" in out and "Errno 13" in out, out)
roster["w1"]["state"] = "running"
save_roster()
with open(os.path.join(HOME, "trust.json"), "w") as f:
    json.dump({os.path.normcase(wt): {"session": "w1", "host_session_id": "abc"}}, f)
out = run("@MESSAGE w1 | now? | wait none", LLM_HARNESS_SWARM_RESUME_CMD="true {session} {prompt}")
check("a worker that claimed its session is not called unreachable", "nothing waits for it" not in out and re.search(r"\[SENT\] message \[PM-\d+\] to w1 \(swarm", out), out)
roster["w1"]["state"] = "closed"
save_roster()
out = run("@MESSAGE w1 | closed? | wait none")
check("a closed worker is not reported as dead here", "nothing waits for it" not in out and "never claimed its session" not in out, out)
out = run("@HELP SWARM")
check("@HELP SWARM gives the leader's path and the hosts", "@ROLE leader" in out and "@DESK --trust" in out and "run <host>" in out and "antigravity" in out and "claude-code" in out, out)
subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--session-role", "lead", "leader"], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=ENV, timeout=60)
agent = dict(CLAUDE_CODE_SESSION_ID="22222222-3333-4444-5555-666666666666", LLM_HARNESS_NO_PROMPT="1")
out = run("@SPLIT w9 | w9 work | | brief; Decisions: none; Left: all | run antigravity", **agent)
check("the trust refusal names the @DESK --trust command", "@DESK --trust lead" in out, out)
wt3 = os.path.realpath(tempfile.mkdtemp(prefix="dead-worker-wt3-"))
agy_log = os.path.join(shared, "swarm", "w3.agy.log")
with open(agy_log, "w", encoding="utf-8") as f:
    f.write("I1213 16:58:14.540129 1 session.go:221] Print mode: conversation=b8c5acf3-0cdf-4d04-a3d1-de10655c1e91, sending message\n")
roster["w3"] = {"leader": "lead", "state": "running", "pid": 0, "worktree": wt3, "log": os.path.join(ws, "w3.log"), "host": "antigravity", "host_log": agy_log, "leader_ws": ws}
save_roster()
out = run("@MESSAGE w3 | go on | wait none")
check("an unclaimed antigravity worker whose own log names its conversation is not called unreachable", "nothing waits for it" not in out and "[SENT]" in out, out)


def run_cmd(name):
    """The host command the program saved for the worker's --swarm-run loop."""
    p = os.path.join(shared, "swarm", name + ".run.json")
    return (json.load(open(p)) if os.path.isfile(p) else {}).get("cmd") or []


cmd = run_cmd("w3")
check("waking it resumes that conversation, keeping agy's log", "[WORKER RESUMED] w3" in out and "b8c5acf3-0cdf-4d04-a3d1-de10655c1e91" in cmd and cmd[1:3] == ["--log-file", agy_log], (out, cmd))
check("and asks it to send its first script again in the foreground", any("first harness script" in a and "in the foreground" in a for a in cmd) and "to send its first harness script again" in out, (out, cmd))
out_log = os.path.join(ws, "w4.log")
with open(out_log, "w", encoding="utf-8") as f:
    f.write("I1213 17:17:09.245654 1 session.go:221] Print mode: conversation=20ae6577-71c8-45a9-bb6c-701caf13106d, sending message\nroot agent idle; waiting for 1 background task(s) to finish\n")
roster = json.load(open(roster_p))
roster["w4"] = {"leader": "lead", "state": "running", "pid": 0, "worktree": os.path.realpath(tempfile.mkdtemp(prefix="dead-worker-wt4-")), "log": out_log, "host": "antigravity", "host_log": os.path.join("nowhere", "w4.agy.log"), "leader_ws": ws}
save_roster()
out = run("@MESSAGE w4 | go on too | wait none")
cmd = run_cmd("w4")
pid4 = (json.load(open(roster_p)).get("w4") or {}).get("pid")
check("with agy's own log missing, the id in the worker's output log resumes it, through the harness's own loop", "[WORKER RESUMED] w4" in out and "20ae6577-71c8-45a9-bb6c-701caf13106d" in cmd and pid4, (out, cmd, pid4))
# Comment (constraint): the worker prompt and an antigravity worker's sandbox folders show only in a real host's command line, which a run here never starts; these read harness.py's values
if os.path.basename(HARNESS) == "harness.py":
    sys.path.insert(0, os.path.dirname(HARNESS))
    os.environ["LLM_HARNESS_HOME"] = HOME
    import harness as hh  # noqa: E402
    check("the worker prompt asks for foreground harness runs", "never as a background command" in hh.SWARM_PROMPT)
    repo = tempfile.mkdtemp(prefix="dead-worker-repo-")
    g = ["git", "-c", "user.email=t@example.invalid", "-c", "user.name=t"]
    subprocess.run(g + ["init", "-q"], cwd=repo, check=True)
    subprocess.run(g + ["commit", "-q", "--allow-empty", "-m", "start"], cwd=repo, check=True)
    wtp = os.path.join(tempfile.mkdtemp(prefix="dead-worker-wts-"), "w5")
    subprocess.run(g + ["worktree", "add", "-q", "-b", "w5", wtp], cwd=repo, check=True)
    gd = os.path.join(repo, ".git", "worktrees", "w5")
    dirs = [os.path.realpath(d) for d in hh.swarm_agy_dirs({"path": wtp, "git_dir": gd})]
    check("an antigravity worker's sandbox is allowed its own git folder and the shared one", dirs == [os.path.realpath(gd), os.path.realpath(os.path.join(repo, ".git"))], dirs)
else:
    print("SKIP the worker prompt asks for foreground harness runs (in-process: SWARM_PROMPT; needs harness.py)")
    print("SKIP an antigravity worker's sandbox is allowed its own git folder and the shared one (in-process: swarm_agy_dirs; needs harness.py)")
print("swarm dead worker: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
