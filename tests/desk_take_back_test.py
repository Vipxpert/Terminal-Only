# /llm_harness.swarm-readme-intro-desk-suites/tests/desk_take_back_test.py
"""Desk take-back test: @DESK --take-back takes back the newest waiting item, one by id, or all; a running one stays; the tab never runs an item that was taken back."""
import contextlib
import importlib.util
import io
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="tb-home-")
os.environ["LLM_HARNESS_DESK_NETWORK"] = "0"
ws = os.path.realpath(tempfile.mkdtemp(prefix="tb-ws-"))
try:
    spec = importlib.util.spec_from_file_location("hh_tb", HARNESS)
    h = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(h)
except (ImportError, FileNotFoundError):
    print("SKIP desk take back (in-process; the Rust test suite_ports_desk::desk_take_back_suite has these checks)")
    sys.exit(0)
os.chdir(ws)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-800:]))


def take(arg):
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        got = h.desk_take_back({"session": "tb"}, arg)
    return got, buf.getvalue()


P = h.parse_payload("@SESSION tb | x\n@DESK --take-back\n@DESK --take-back all\n")
check("@DESK --take-back parses, with or without an argument", P.get("desk_takebacks") == ["", "all"], P.get("desk_takebacks"))
a = h.desk_cmd_item("tb", ws, ["--trust", "show"], "--trust show")
h.time.sleep(0.01)
b = h.desk_cmd_item("tb", ws, ["--trust", "review"], "--trust review")
got, out = take("")
check("with no id the newest waiting item is taken back", got == [b["id"]] and [i["id"] for i in h.desk_pending("tb")] == [a["id"]], out)
with contextlib.redirect_stdout(io.StringIO()):
    state = h.desk_act(b, "n")
check("the tab does not act on an item that was taken back", state == "taken" and not os.path.exists(h.desk_result_path(b)), state)
claim = h.desk_result_path(a) + ".claim"
open(claim, "w").write(str(os.getpid()))
got, out = take(a["id"])
check("an item already running is not taken back", got == [] and "already running" in out and len(h.desk_pending("tb")) == 1, out)
os.remove(claim)
c = h.desk_cmd_item("tb", ws, ["--trust", "off"], "--trust off")
got, out = take("all")
check("all takes back every waiting item", sorted(got) == sorted([a["id"], c["id"]]) and h.desk_pending("tb") == [], out)
got, out = take("")
check("with nothing waiting it says so", got == [] and "nothing to take back" in out, out)
print("desk take back: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
