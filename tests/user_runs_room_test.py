# /llm_harness/tests/user_runs_room_test.py
"""A user run too long for the prompt hook's room gets its heading and a note there and stays unseen, so the next harness run's footer shows it whole; a short one is shown and marked seen; outside the hook there is no limit."""
import io
import os
import sys
import tempfile
import time
from contextlib import redirect_stdout

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="user-runs-room-")
sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402

RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-400:])


def show(runs):
    buf = io.StringIO()
    with redirect_stdout(buf):
        hh.show_user_runs(runs, "host-1")
    return buf.getvalue()


big = {"at": time.time(), "what": "the chat's script 1-big", "lines": ["log line %04d %s" % (i, "x" * 60) for i in range(200)], "seen": []}
small = {"at": time.time(), "what": "the chat's script 2-small", "lines": ["done"], "seen": []}
hh.USER_RUNS_ROOM = 6000
out = show([big, small])
check("in the hook, a long run gets its heading and a note, not its lines", "1-big" in out and "too long for the prompt hook" in out and "log line 0000" not in out, out[:600])
check("and stays unseen for the next harness run", big["seen"] == [])
check("a short run after it still fits and is marked seen", "2-small" in out and "  | done" in out and small["seen"] == ["host-1"], out[-400:])
hh.USER_RUNS_ROOM = None
out = show([big])
check("outside the hook the long run is shown whole and marked seen", "log line 0199" in out and big["seen"] == ["host-1"], out[-300:])
print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
