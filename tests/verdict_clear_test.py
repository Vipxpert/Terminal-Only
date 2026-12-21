# /llm_harness/tests/verdict_clear_test.py
"""Verdict clear test: a verdict keeps the session's aim; '@VERDICTS clear <words>' drops only this chat's verdicts whose aim, path or note holds every word, bare 'clear' drops all of this chat's, and other chats' verdicts stay."""
import contextlib
import importlib.util
import io
import json
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="vclr-home-")
spec = importlib.util.spec_from_file_location("hh_vclr", HARNESS)
h = importlib.util.module_from_spec(spec)
try:
    spec.loader.exec_module(h)
except ImportError:
    print("SKIP verdict_clear (in-process; the Rust test suite_ports::verdict_clear has these checks)")
    sys.exit(0)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-600:]))


os.chdir(tempfile.mkdtemp(prefix="vclr-ws-"))
os.makedirs(h.WORKSPACE_NOTES_DIR, exist_ok=True)
v = {
    "a.py\ta": {"path": "a.py", "verdict": "ok", "note": "", "session": "a", "aim": "Desk resize fix"},
    "b.py\ta": {"path": "b.py", "verdict": "ok", "note": "desk", "session": "a", "aim": "Other work"},
    "c.py\ta": {"path": "c.py", "verdict": "ok", "note": "", "session": "a", "aim": "Verdict labels"},
    "a.py\tb": {"path": "a.py", "verdict": "ok", "note": "", "session": "b", "aim": "Desk resize fix"},
}
json.dump({"verdicts": v}, open(h.verdicts_path(), "w"))
h.CURRENT_SESSION = "a"


def run(arg):
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        h.list_verdicts(arg)
    return buf.getvalue(), set(json.load(open(h.verdicts_path()))["verdicts"])


out, _ = run("find desk")
check("find <words> lists every chat's verdicts that match", "/a.py" in out and "/b.py" in out and "/c.py" not in out, out)
out, left = run("clear desk")
check("clear <words> drops this chat's verdicts whose aim or note holds them", left == {"c.py\ta", "a.py\tb"} and "2 of this chat" in out, (out, left))
out, left = run("clear nothing-like-this")
check("words that match nothing change nothing", left == {"c.py\ta", "a.py\tb"} and "no verdict" in out, (out, left))
out, left = run("clear")
check("bare clear drops the rest of this chat's, never another chat's", left == {"a.py\tb"}, (out, left))
h.CURRENT_SESSION = None
out, left = run("clear")
check("with no session nothing is cleared", left == {"a.py\tb"} and "REFUSED" in out, (out, left))
print("verdict clear: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
