# /llm_harness/tests/menu_surgery_test.py
"""Menu 7's item 6 steps session surgery off -> shadow -> on -> off, apart from item 5 (the experimental context mode), which it never touches."""
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="menu-surgery-")
for k in ("LLM_HARNESS_SESSION_SURGERY", "LLM_HARNESS_EXPERIMENTAL_CONTEXT"):
    os.environ.pop(k, None)
sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402

RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-400:])


def menu(*keys):
    answers = list(keys) + ["b"]
    hh.ask_line = lambda prompt="": answers.pop(0)
    hh.menu_settings()


seen = []
menu("6")
seen.append(hh.session_surgery())
menu("6")
seen.append(hh.session_surgery())
menu("6")
seen.append(hh.session_surgery())
check("item 6 steps from the default shadow to on, off, then shadow", seen == ["on", "off", "shadow"], seen)
check("item 6 leaves the experimental context mode alone", hh.experimental_context() is False)
menu("5")
check("item 5 switches the experimental context mode on", hh.experimental_context() is True)
check("and leaves session surgery where it was", hh.session_surgery() == "shadow")
print("menu surgery: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
