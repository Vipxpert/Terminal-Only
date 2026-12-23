# /llm_harness/tests/more_test.py
"""An auto-shell chat never gets an output past the host's limit: a run whose results are too big arrives cut with its footer whole, @MORE pages the rest (never answered as a replay, though sent word for word again), and every line arrives once."""
import os
import re
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-600:])


WS = tempfile.mkdtemp(prefix="more-ws-")
with open(os.path.join(WS, "big.txt"), "w") as f:
    f.write("\n".join("line %05d %s" % (i, "y" * 70) for i in range(900)) + "\n")
env = dict(os.environ, LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="more-home-"), LLM_HARNESS_AGENT="claude-code", CLAUDE_CODE_SESSION_ID="33333333-2222-3333-4444-555555555555", LLM_HARNESS_NO_REAL_TABS="1", LLM_HARNESS_EXPERIMENTAL_CONTEXT="1")
subprocess.run([sys.executable, HARNESS, "--workspace", WS, "--new-turn", "ev1"], env=env, capture_output=True, timeout=120)


def run(body):
    p = subprocess.run([sys.executable, HARNESS], input="@WORKSPACE %s\n@SESSION m1 | more test\n%s\n" % (WS, body), env=env, capture_output=True, text=True, timeout=120)
    return p.stdout + p.stderr


run("@LIST_DIR /")
outs = [run("@PROBE /big.txt | Lines | all")]
check("a read too big for one output arrives cut, with its footer", "=== OUTPUT CUT" in outs[0] and "=== THIS SESSION: m1" in outs[0], outs[0][-400:])
for _ in range(6):
    o = run("@MORE")
    outs.append(o)
    if "this is the last part" in o or "nothing waits" in o:
        break
check("@MORE sent again word for word gives the next part, never a replay", len(outs) > 3 and "[REPLAY" not in "".join(outs) and "this is the last part" in outs[-1], [o[:200] for o in outs])
check("every output stays under the budget", all(len(o) <= 25000 for o in outs), [len(o) for o in outs])
got = set(re.findall(r"line (\d{5}) y", "".join(outs)))
check("every line of the file arrives", len(got) == 900, len(got))
check("with nothing left, @MORE says so", "nothing waits" in run("@MORE"))
run("@PROBE /big.txt | Lines | all")
o = run("@LIST_DIR /")
check("a run that does not send @MORE is told that cut results still wait", "=== UNREAD:" in o, o[:400])
check("the same amount waiting is not announced again", "=== UNREAD:" not in run("@LIST_DIR /"))
run("@PROBE /big.txt | Lines | 1-450")
pages = []
for _ in range(12):
    o = run("@MORE")
    pages.append(o)
    if "this is the last part" in o or "nothing waits" in o:
        break
seen = "".join(pages)
check("a later cut joins the unread results instead of replacing them", "line 00899 y" in seen and "an earlier run of this prompt, not read yet" in seen and "=== UNREAD" not in pages[-1], [p[:150] for p in pages])
print("more: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
