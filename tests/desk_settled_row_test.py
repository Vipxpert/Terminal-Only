# /llm_harness.swarm-readme-intro-desk-suites/tests/desk_settled_row_test.py
"""Desk settled row test: once the user starts a run, the reverse-yellow WAITS FOR YOU title kept above its live output turns into a plain RUNNING line, and other rows stay as they are."""
import importlib.util
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="dsr-home-")
try:
    spec = importlib.util.spec_from_file_location("hh_dsr", HARNESS)
    h = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(h)
except (ImportError, FileNotFoundError):
    print("SKIP desk settled row (in-process; the Rust test suite_ports_desk::desk_settled_row_suite has these checks)")
    sys.exit(0)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-600:]))


wait = h.paint("-- 09:10  WAITS FOR YOU  the harness command --trust review ", h.DESK_WAIT_CODE)
got = h.desk_settled_row(wait)
check("the waiting title loses its reverse yellow", "\x1b[" + h.DESK_WAIT_CODE + "m" not in got and "\x1b[7" not in got, got)
check("and says RUNNING instead", "RUNNING" in got and "WAITS FOR YOU" not in got and "--trust review" in got, got)
other = h.paint("  some output", "32")
check("other rows stay as they are", h.desk_settled_row(other) == other)
print("desk settled row: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
