# /llm_harness.swarm-readme-intro-desk-suites/tests/desk_beat_test.py
"""Desk beat test: a tab's beat writes its record, survives a failed write, and save_json still writes when the file system refuses the replace."""
import importlib.util
import json
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="beat-home-")
ws = os.path.realpath(tempfile.mkdtemp(prefix="beat-ws-"))
try:
    spec = importlib.util.spec_from_file_location("hh_bt", HARNESS)
    h = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(h)
except (ImportError, FileNotFoundError):
    print("SKIP desk beat (in-process; the Rust test suite_ports_desk::desk_beat has these checks)")
    sys.exit(0)
os.chdir(ws)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-800:]))


h.save_json(h.desk_tab_path("bb"), {"pid": os.getpid(), "beat": 1})
check("a beat writes the tab's record", h.desk_beat_once("bb") and float(h.load_json(h.desk_tab_path("bb"), {})["beat"]) > 1)
real = h.save_json
h.save_json = lambda p, o: (_ for _ in ()).throw(OSError("sshfs said no"))
try:
    ok = h.desk_beat_once("bb") is False
except Exception as e:
    ok = e
h.save_json = real
check("a failed write is skipped, not raised, so the beat goes on", ok is True, ok)
real_replace = h.os.replace
h.os.replace = lambda a, b: (_ for _ in ()).throw(OSError(22, "invalid argument"))
h.time.sleep, real_sleep = (lambda s: None), h.time.sleep
try:
    h.save_json(os.path.join(ws, "x.json"), {"a": 1})
    wrote = json.load(open(os.path.join(ws, "x.json")))
except Exception as e:
    wrote = e
h.os.replace, h.time.sleep = real_replace, real_sleep
check("save_json writes in place when the replace keeps failing with any error", wrote == {"a": 1}, wrote)
print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
