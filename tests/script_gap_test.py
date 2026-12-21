# /llm_harness.swarm-readme-intro-integrate/tests/script_gap_test.py
"""Script numbers are shared by a project's sessions: a footer names the numbers other sessions took since this session's last script, so a chat does not read the jump as lost history."""
import importlib.util
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="script-gap-")
spec = importlib.util.spec_from_file_location("hh_gap", HARNESS)
h = importlib.util.module_from_spec(spec)
try:
    spec.loader.exec_module(h)
except ImportError:
    print("SKIP script_gap_note checks (in-process; the Rust test suite_ports::script_gap has them)")
    h = None
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-600:])


if h is not None:
    check("no line for the next number in a row", h.script_gap_note(5, 6) == "")
    check("no line for a session's first script", h.script_gap_note(None, 9) == "")
    check("one skipped number is named alone", "NUMBERS SKIPPED: 6 went" in h.script_gap_note(5, 7))
if h is not None: check("ids with their action letters count by their number", "NUMBERS SKIPPED: 12-13 went" in h.script_gap_note("P-11", "CR-14") and h.script_gap_note("P-11", "P-12") == "")
if h is not None: check("a run of them as a range, with this session's previous one", "NUMBERS SKIPPED: 6-8 went" in h.script_gap_note(5, 9) and "previous script was 5" in h.script_gap_note(5, 9))
WS = tempfile.mkdtemp(prefix="script-gap-ws-")
env = dict(os.environ, LLM_HARNESS_NO_REAL_TABS="1")
for k in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID"):
    env.pop(k, None)


RUNS = []


def run(session):
    # Comment (constraint): the same payload twice is a replay of the first, with its number, so each run differs by its aim
    RUNS.append(session)
    p = subprocess.run([sys.executable, HARNESS], input="@SCRIPT [P: gap]\n@WORKSPACE %s\n@SESSION %s | gap test %d\n@LIST_DIR /\n" % (WS, session, len(RUNS)), capture_output=True, text=True, env=env, timeout=120)
    return p.stdout + p.stderr


run("a")
second = run("b")
run("b")
third = run("a")
check("a session's first run in the project says nothing", "=== NUMBERS SKIPPED" not in second, second)
check("after two other-session runs the footer names both numbers", "=== NUMBERS SKIPPED: 2-3 went to other sessions" in third and "previous script was 1," in third, third)
print("script gap: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
