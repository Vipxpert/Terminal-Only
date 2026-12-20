# /llm_harness.swarm-readme-intro-desk-suites/tests/desk_reopen_test.py
"""Desk tab reopened: while a script waits for the user's answer, a desk tab the user closed is opened again within a few seconds; an open tab, or a wait with no project, opens nothing."""
import os, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-reopen-home-")
sys.path.insert(0, os.path.dirname(HARNESS))
try:
    import harness as hh  # noqa: E402
except ImportError:
    print("SKIP desk reopen (in-process; the Rust test suite_ports_desk::desk_reopen has these checks)")
    sys.exit(0)

RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-800:])


opened = []
hh.desk_open = lambda session, ws: opened.append((session, ws)) or 1
hh.desk_claim_live = lambda item, cache=None: False
item = {"id": "1-abc", "session": "s1"}
hh.desk_tab_alive = lambda rec: False
hh.desk_wait(item, 2.6, "/proj")
check("a closed tab is opened again while the script waits", opened and opened[0] == ("s1", "/proj"), opened)
del opened[:]
hh.desk_tab_alive = lambda rec: True
hh.desk_wait(item, 2.6, "/proj")
check("an open tab is left alone", not opened, opened)
hh.desk_tab_alive = lambda rec: False
hh.desk_wait(item, 2.6)
check("a wait with no project opens nothing", not opened, opened)
print("desk reopen: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
