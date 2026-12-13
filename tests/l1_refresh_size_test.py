# /llm_harness/tests/l1_refresh_size_test.py
"""In the experimental context mode an @L1_REFRESH run, which prints every standing rule in its footer, stays under the host's limit like any other run, its results cut for @MORE when needed, so the rules print reaches the chat instead of a 2 KB preview of it."""
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-1200:])


home = tempfile.mkdtemp(prefix="l1size-home-")
ws = tempfile.mkdtemp(prefix="l1size-ws-")
subprocess.run(["git", "init", "-q", ws], capture_output=True)
with open(os.path.join(ws, "big.txt"), "w") as f:
    f.write("\n".join("line %05d %s" % (i, "y" * 70) for i in range(400)) + "\n")
env = {k: v for k, v in os.environ.items() if not k.startswith("LLM_HARNESS_") and k != "CLAUDE_CODE_SESSION_ID"}
env.update(LLM_HARNESS_HOME=home, LLM_HARNESS_AGENT="claude-code", CLAUDE_CODE_SESSION_ID="66666666-2222-3333-4444-555555555555", LLM_HARNESS_NO_REAL_TABS="1", LLM_HARNESS_EXPERIMENTAL_CONTEXT="1")
subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--new-turn", "ev-1"], env=env, capture_output=True, text=True, timeout=120)


def run(body):
    p = subprocess.run([sys.executable, HARNESS], input="@WORKSPACE %s\n@SESSION s1 | size test | tags: python\n%s\n" % (ws, body), env=env, capture_output=True, text=True, timeout=180)
    return p.stdout + p.stderr


for _ in range(4):
    run("@LIST_DIR /")
    run("@MORE")
sizes = {}
for body in ("@L1_REFRESH a summary replaced the turns | High\n@PROBE /big.txt | Lines | 1-200", "@L1_REFRESH a summary replaced the turns | High"):
    out = run(body)
    sizes[body.split("\n")[-1][:20]] = len(out)
    check("an @L1_REFRESH run (%s) stays under 25000 characters" % body.replace("\n", " + ")[:70], len(out) <= 25000, "%d characters; last lines: %s" % (len(out), out[-600:]))
# a run longer than the hold time writes what it has mid-way; its footer, every standing rule, must still keep the whole output under the limit
env["LLM_HARNESS_HOLD_MAX_S"] = "0.2"
out = run("@L1_REFRESH a summary replaced the turns | High\n@PROBE /big.txt | Lines | 1-250")
check("an @L1_REFRESH run that outlives the hold time stays under 25000 characters", len(out) <= 25000, "%d characters" % len(out))
check("and still ends with its session footer", "=== THIS SESSION: s1" in out, out[-800:])
following = run("@LIST_DIR /")
check("the standing rules that did not fit lead the next run, or all fit", "RULES CONTINUED" not in out or "STANDING RULES, CONTINUED" in following, following[:1500])
sizes["spilled"] = len(out)
print("sizes: %s" % sizes)
print("l1 refresh size: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
