# /llm_harness.swarm-readme-intro-integrate/tests/payload_sentinel_test.py
"""Payload tokens test: the stand-ins a script writes for text its wrapper cannot carry (three backticks, a here-string's closing quote-at, a URL scheme) are decoded before anything is matched."""
import importlib.util
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="sentinel-")
spec = importlib.util.spec_from_file_location("hh_sent", HARNESS)
h = importlib.util.module_from_spec(spec)
try:
    spec.loader.exec_module(h)
except ImportError:
    print("SKIP payload_sentinel (in-process; the Rust test suite_ports::payload_sentinel has these checks)")
    sys.exit(0)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-600:]))


txt = h.decode_payload(("@NEW_FILE /a.ps1\n$s = @'\nhi\n" + "@@" + "HSEND" + "@@" + "\n@END_NEW_FILE\n").encode("utf-8"))
check("a here-string's closing token becomes quote-at at the line's start", "\nhi\n'@\n@END_NEW_FILE" in txt, txt)
txt2 = h.decode_payload(("x " + "@@" + "BT3" + "@@" + " https" + "@@" + "://e.com").encode("utf-8"))
check("the backtick and URL tokens still decode", txt2 == "x " + chr(96) * 3 + " https://e.com", txt2)
print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
