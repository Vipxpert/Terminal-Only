# /llm_harness.swarm-readme-intro-desk-suites/tests/desk_crash_test.py
"""Desk crash test: a desk tab's error is saved, shown out of the full-screen view, and told once to the chat's next run."""
import contextlib
import importlib.util
import io
import os
import sys
import tempfile
import time

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="crash-home-")
ws = os.path.realpath(tempfile.mkdtemp(prefix="crash-ws-"))
try:
    spec = importlib.util.spec_from_file_location("hh_cr", HARNESS)
    h = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(h)
except (ImportError, FileNotFoundError):
    print("SKIP desk crash (in-process; the Rust test suite_ports_desk::desk_crash has these checks)")
    sys.exit(0)
os.chdir(ws)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-800:]))


t0 = time.time() - 1
check("no error yet: nothing to tell", h.desk_crash_note("cc") is None and not h.desk_crash_since("cc", t0))
buf = io.StringIO()
with contextlib.redirect_stdout(buf):
    h.desk_crash_show("cc", "Traceback (most recent call last):\n  File x\nValueError: boom\n", wait=False)
check("the error leaves the full-screen view and stays readable", "\x1b[?1049l" in buf.getvalue() and "ValueError: boom" in buf.getvalue(), buf.getvalue())
check("the error is saved", h.desk_crash_since("cc", t0))
note = h.desk_crash_note("cc")
check("the chat's next run is told its last line once", note and "ValueError: boom" in note and h.desk_crash_note("cc") is None, note)
print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
