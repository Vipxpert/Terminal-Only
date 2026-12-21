# /llm_harness.swarm-readme-intro-integrate/tests/code_exits_hidden_test.py
"""Owner 2026-12-19: a condition the harness decides by itself (a footer state it computed, a failure text it saw) is never offered to the AI as words to report. Checks the built-in cases and expandable rules of the real workflow_commands.txt through the real parsers. Imports the given harness."""
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="code-exits-home-")
sys.path.insert(0, os.path.dirname(HARNESS))
try:
    import harness as hh  # noqa: E402
except ImportError:
    print("SKIP code exits hidden (in-process; the Rust test suite_ports::code_exits_hidden has these checks)")
    sys.exit(0)

g = hh.run_git.__globals__
with open(os.path.join(os.path.dirname(HARNESS), "workflow_commands.txt"), encoding="utf-8") as f:
    TEXT = f.read()
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-900:])


FOOTER = ["UNSETTLED CLASH", "DEADLOCK", "INHERITED", "DELEGATED", "LENT", "BORROWING", "[BRAKED]", "ADVISOR"]
cases = g["l1_cases"](TEXT)
sigs = g["case_signals"](TEXT)
words = [t for n, p, t, b in cases]
sk = g["layer_core_case_skill"](TEXT)
for r in sk["rules"]:
    for ly in r["layers"] + [r]:
        words += [e["when"]["words"] for e in (ly.get("exits") or []) if "words" in e["when"]]
bad = [w for w in words if any(x in w for x in FOOTER)]
check("no case offers a footer state the harness computes as words to report", not bad, bad)
adv = next((c for c in cases if c[0] == "coordination-advisor"), None)
check("a case that only signals open is parsed, with no words", adv is not None and adv[2] == "" and "is-advisor" in sigs.get("coordination-advisor", []), adv)
check("the coordination case opens on a brake too", "braked" in sigs.get("coordination", []), sigs.get("coordination"))
check("a signal-only case is offered nowhere", "coordination-advisor" not in g["case_index"](cases), g["case_index"](cases))
cat = g["rule_catalog"](TEXT)
gone = [k for k in ("R-paste-mode", "R-docker-restart") if k in cat]
check("rules about what the harness sees itself are no longer the chat's to expand", not gone, gone)
named = set()
for v in sigs.values():
    named.update(v)
src = open(HARNESS, encoding="utf-8").read()
missing = [s for s in sorted(named) if '@signal("%s"' % s not in src]
check("every 'opens on' signal exists in the signal table", not missing, missing)
print("code exits hidden: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
