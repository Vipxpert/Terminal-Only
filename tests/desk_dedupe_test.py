# /llm_harness.swarm-readme-intro-desk-suites/tests/desk_dedupe_test.py
"""Desk dedupe test: a chat that sends the same desk command or script again while the first copy still waits gets no second copy; its run waits on the first one, and a different one still queues."""
import contextlib
import importlib.util
import io
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="dedupe-home-")
os.environ["LLM_HARNESS_NO_PROMPT"] = "1"
for k in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID"):
    os.environ.pop(k, None)
ws = os.path.realpath(tempfile.mkdtemp(prefix="dedupe-ws-"))
try:
    spec = importlib.util.spec_from_file_location("hh_dd", HARNESS)
    h = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(h)
except (ImportError, FileNotFoundError):
    print("SKIP desk dedupe (in-process; the Rust test suite_ports_desk::desk_dedupe has these checks)")
    sys.exit(0)
os.chdir(ws)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-800:]))


waited = []
h.desk_available = lambda: True
h.desk_open = lambda s, w: True
h.desk_wait = lambda item, secs, ws=None: waited.append(item["id"])
P = h.parse_payload("@SESSION dd | dedupe\n@DESK --rules\n")
buf = io.StringIO()
with contextlib.redirect_stdout(buf):
    h.desk_send_cmd(P, "--rules")
    h.desk_send_cmd(P, "--rules")
    h.desk_send_cmd(P, "--trust review")
cmds = [i for i in h.desk_pending("dd") if i.get("argv")]
check("the same desk command sent twice waits once, and a different one still queues", sorted(" ".join(i["argv"]) for i in cmds) == ["--rules", "--trust review"], cmds)
check("the resend waits on the first copy and says so", len(waited) == 3 and waited[0] == waited[1] and "already waits in the desk tab" in buf.getvalue(), (waited, buf.getvalue()))
script = "@SESSION dd | s\n@PROBE /a.txt | Lines | 1-1\n"
with contextlib.redirect_stdout(io.StringIO()):
    h.desk_send(P, script)
    h.desk_send(P, script)
scripts = [i for i in h.desk_pending("dd") if not i.get("argv")]
check("the same script sent twice waits once", len(scripts) == 1 and waited[-1] == waited[-2] == scripts[0]["id"], (scripts, waited))
h.CURRENT_SESSION = "rv"
with contextlib.redirect_stdout(io.StringIO()):
    h.desk_queue_review()
    h.desk_queue_review()
rv = h.desk_pending("rv")
check("a trusted commit queues one --trust review, however many commits follow", len(rv) == 1 and rv[0].get("argv") == ["--trust", "review"], rv)
h.desk_open = lambda s, w: None
with contextlib.redirect_stdout(io.StringIO()):
    h.desk_send(P, script)
check("a resend whose tab cannot open leaves the waiting copy in place", len([i for i in h.desk_pending("dd") if not i.get("argv")]) == 1)
print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
