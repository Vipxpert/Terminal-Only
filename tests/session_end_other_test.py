# /llm_harness/tests/session_end_other_test.py
"""@SESSION_END naming another session (2026-12-14: a leader's '@SESSION_END speed_probe' ended the leader's own session): a name that is another registered session is refused and ends nothing, several @SESSION_END lines are each applied, and '@SESSION_END done' still ends the sender's own session."""
import json
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
WS = tempfile.mkdtemp(prefix="session-end-other-")
subprocess.run(["git", "init", "-q"], cwd=WS, check=True)
ENV = dict(os.environ, LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="session-end-home-"))
for k in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "LLM_HARNESS_SWARM_WORKER"):
    ENV.pop(k, None)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-900:])


def run(session, *lines):
    p = subprocess.run([sys.executable, HARNESS], input="\n".join(["@WORKSPACE " + WS, "@SESSION %s | end test" % session] + list(lines) + [""]), env=ENV, capture_output=True, text=True, timeout=120)
    return (p.stdout + p.stderr).split("=== L1 CONTRACT")[0]


def sessions():
    import glob
    found = glob.glob(os.path.join(WS, "**", "sessions.json"), recursive=True) + glob.glob(os.path.join(WS, ".git", "**", "sessions.json"), recursive=True)
    with open(found[0]) as f:
        return json.load(f)


run("lead", "@LIST_DIR /")
run("other", "@LIST_DIR /")
run("third", "@LIST_DIR /")
out = run("lead", "@SESSION_END other")
check("@SESSION_END <another session> is refused and ends nothing", "[SESSION END REFUSED] 'other' is another session" in out and {"lead", "other"} <= set(sessions()), out)
out = run("lead", "@SESSION_END other", "@SESSION_END third")
check("two such lines: each is refused, and the sender's session stays", out.count("[SESSION END REFUSED]") == 2 and {"lead", "other", "third"} <= set(sessions()), out)
out = run("lead", "@SESSION_END done")
check("'@SESSION_END done' still ends the sender's own session", "lead" not in sessions() and "other" in sessions(), out)
print("session end other: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
