# /llm_harness/tests/desk_size_probe_test.py
"""Desk size probe test: Windows Terminal's answer to CSI 18 t is read as (cols, rows), anything else is no answer, and off Windows the probe reports Python's size alone without writing a query."""
import importlib.util
import io
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="dsp-home-")
spec = importlib.util.spec_from_file_location("hh_dsp", HARNESS)
h = importlib.util.module_from_spec(spec)
spec.loader.exec_module(h)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-600:]))


check("the answer is read as columns and rows", h.desk_parse_size_reply("\x1b[8;45;160t") == (160, 45))
check("an answer among other input is found", h.desk_parse_size_reply("x\x1b[8;30;100tq") == (100, 30))
check("anything else is no answer", h.desk_parse_size_reply("\x1b[A") is None and h.desk_parse_size_reply("") is None)
real = sys.stdout
sys.stdout = io.StringIO()
try:
    got = h.desk_size_probe()
    wrote = sys.stdout.getvalue()
finally:
    sys.stdout = real
if os.name != "nt":
    check("off Windows only Python's size is reported, and no query is written", set(got) == {"os"} and wrote == "", (got, wrote))
print("desk size probe: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
