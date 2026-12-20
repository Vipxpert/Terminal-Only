# /llm_harness/tests/rules_mode_test.py
"""The handshake's workflow brief carries only this mode's [L1-Harness] rule, and a worker's watcher waits for its roster entry."""
import importlib.util
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="rules-mode-")
spec = importlib.util.spec_from_file_location("hh_rules", HARNESS)
h = importlib.util.module_from_spec(spec)
try:
    spec.loader.exec_module(h)
except (ImportError, FileNotFoundError):
    h = None
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[:300])


text = open(os.path.join(os.path.dirname(HARNESS), "workflow_commands.txt"), encoding="utf-8").read()
check("the rules file has both harness rules", "`[L1-Harness]` (chat)" in text and "`[L1-Harness]` (agent)" in text)
import re
heads = re.findall(r"(?m)^- \*\*L1 \w+ (\S+) `\[", text)
check("every rule heading uses the em dash", heads and all(d == "\u2014" for d in heads), sorted(set(heads)))
if h is None:
    print("SKIP the in-process checks (the Rust test suite_ports::rules_mode has them)")
    sys.exit(0 if all(RESULTS) else 1)
a, c = h.rules_for_mode(text, True), h.rules_for_mode(text, False)
check("agent mode drops the chat rule and keeps the agent one", "`[L1-Harness]` (chat)" not in a and "`[L1-Harness]` (agent)" in a)
check("chat mode drops the agent rule and keeps the chat one", "`[L1-Harness]` (agent)" not in c and "`[L1-Harness]` (chat)" in c)
check("nothing else is dropped", len(text.split("\n")) - len(a.split("\n")) == 1 and "[L1-Sessions]" in a and "[R-handshake]" in a)
check("the roles and expandable rules are still read from it", len(h.l1_roles(text)) == 3 and len(h.rule_catalog(text)) == 6, (len(h.l1_roles(text)), len(h.rule_catalog(text))))
gone = os.path.join(tempfile.mkdtemp(), "none.history.txt")
check("a watcher keeps looking for a worker not on the roster yet", h.swarm_watch_waits(gone, False, 100.0, now=105.0))
check("it gives up after the grace", not h.swarm_watch_waits(gone, False, 100.0, now=100.0 + h.SWARM_WATCH_GRACE_S + 1))
check("--once never waits", not h.swarm_watch_waits(gone, True, 100.0, now=101.0))
kept = os.path.join(tempfile.mkdtemp(), "w.history.txt")
open(kept, "w").write("x")
check("a closed worker's kept history shows at once", not h.swarm_watch_waits(kept, False, 100.0, now=101.0))
print("rules mode: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
