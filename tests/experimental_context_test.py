# /llm_harness/tests/experimental_context_test.py
"""The experimental context mode is OFF by default: an auto-shell run's big output comes whole (no OUTPUT CUT, no held brief), the user's notes stay behind the compact anchor; --experimental-context on switches the new behaviour on for the machine, off back."""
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
        print("    " + str(out)[-500:])


home = tempfile.mkdtemp(prefix="xctx-home-")
env = {k: v for k, v in os.environ.items() if k != "LLM_HARNESS_EXPERIMENTAL_CONTEXT"}
env.update(LLM_HARNESS_HOME=home, LLM_HARNESS_AGENT="claude-code", CLAUDE_CODE_SESSION_ID="44444444-2222-3333-4444-555555555555", LLM_HARNESS_NO_REAL_TABS="1")


def cli(*args):
    return subprocess.run([sys.executable, HARNESS] + list(args), env=env, capture_output=True, text=True, timeout=120).stdout


def project():
    ws = tempfile.mkdtemp(prefix="xctx-ws-")
    with open(os.path.join(ws, "big.txt"), "w") as f:
        f.write("\n".join("line %05d %s" % (i, "y" * 70) for i in range(900)) + "\n")
    cli("--workspace", ws, "--new-turn", "ev-" + os.path.basename(ws))
    return ws


def run(ws, body):
    p = subprocess.run([sys.executable, HARNESS], input="@WORKSPACE %s\n@SESSION x1 | x test\n%s\n" % (ws, body), env=env, capture_output=True, text=True, timeout=120)
    return p.stdout + p.stderr


check("the mode is off by default", "EXPERIMENTAL CONTEXT MODE IS OFF" in cli("--experimental-context"))
ws = project()
run(ws, "@LIST_DIR /")
out = run(ws, "@PROBE /big.txt | Lines | all")
check("off: a big read comes whole, nothing cut", "=== OUTPUT CUT" not in out and "line 00899" in out, len(out))
check("off: @MORE has nothing to give", "nothing waits" in run(ws, "@MORE"))
check("on: the switch says so and is kept", "EXPERIMENTAL CONTEXT MODE IS ON" in cli("--experimental-context", "on") and "IS ON" in cli("--experimental-context"))
ws2 = project()
run(ws2, "@LIST_DIR /")
out = run(ws2, "@PROBE /big.txt | Lines | all")
check("on: the same read arrives cut under the budget, its footer whole", "=== OUTPUT CUT" in out and len(out) <= 25000 and "=== THIS SESSION: x1" in out, len(out))
check("off again: back to the classic behaviour", "IS OFF" in cli("--experimental-context", "off") and "IS OFF" in cli("--experimental-context"))
check("a wrong word is refused with its usage", "usage: harness.py --experimental-context" in cli("--experimental-context", "maybe"))
print("experimental context: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
