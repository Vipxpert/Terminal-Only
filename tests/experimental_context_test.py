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


def run(ws, body, **extra):
    p = subprocess.run([sys.executable, HARNESS], input="@WORKSPACE %s\n@SESSION x1 | x test\n%s\n" % (ws, body), env=dict(env, **extra), capture_output=True, text=True, timeout=120)
    return p.stdout + p.stderr


check("the mode is off by default", "EXPERIMENTAL CONTEXT MODE IS OFF" in cli("--experimental-context"))
ws = project()
run(ws, "@LIST_DIR /")
# Comment (decision): cli-redesign (PM-491): Claude Code's limit holds in every mode, so its output is paged with the mode off too (2b517db); the unpaged side runs with LLM_HARNESS_NO_PAGE=1
out = run(ws, "@PROBE /big.txt | Lines | all", LLM_HARNESS_NO_PAGE="1")
check("off, unpaged: a big read comes whole, nothing cut", "=== OUTPUT CUT" not in out and "line 00899" in out, len(out))
check("off, unpaged: @MORE has nothing to give", "nothing waits" in run(ws, "@MORE", LLM_HARNESS_NO_PAGE="1"))
parts = [run(ws, "@PROBE /big.txt | Lines | all")]
# Comment: the first part says OUTPUT CUT, each later one '=== MORE (<n> characters still wait: send @MORE again)', the last 'this is the last part'
while ("=== OUTPUT CUT" in parts[-1] or "still wait" in parts[-1]) and len(parts) < 12:
    parts.append(run(ws, "@MORE"))
joined = "\n".join(parts)
check("off, in Claude Code: a big read is cut with its OUTPUT CUT line, each output under 30,000 bytes", "=== OUTPUT CUT" in parts[0] and all(len(p.encode("utf-8")) <= 30000 for p in parts), [len(p.encode("utf-8")) for p in parts])
check("off, in Claude Code: @MORE gives the rest whole, so nothing gets lost", all("line %05d" % i in joined for i in range(900)), [i for i in range(900) if "line %05d" % i not in joined][:10])
check("on: the switch says so and is kept", "EXPERIMENTAL CONTEXT MODE IS ON" in cli("--experimental-context", "on") and "IS ON" in cli("--experimental-context"))
ws2 = project()
run(ws2, "@LIST_DIR /")
out = run(ws2, "@PROBE /big.txt | Lines | all")
check("on: the same read arrives cut under the budget, its footer whole", "=== OUTPUT CUT" in out and len(out) <= 25000 and "=== THIS SESSION: x1" in out, len(out))
check("off again: back to the classic behaviour", "IS OFF" in cli("--experimental-context", "off") and "IS OFF" in cli("--experimental-context"))
check("a wrong word is refused with its usage", "usage: harness.py --experimental-context" in cli("--experimental-context", "maybe"))
print("experimental context: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
