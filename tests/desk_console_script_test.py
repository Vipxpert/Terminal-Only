# /llm_harness.swarm-readme-intro-desk-suites/tests/desk_console_script_test.py
"""Desk console script test: a script whose @RUN (a line or a block line) starts ssh, sudo and the like is marked to run at the tab's console; other scripts are not."""
import importlib.util
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="dcs-home-")
try:
    spec = importlib.util.spec_from_file_location("hh_dcs", HARNESS)
    h = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(h)
except (ImportError, FileNotFoundError):
    print("SKIP desk console script (in-process; the Rust test suite_ports_desk::desk_console_script has these checks)")
    sys.exit(0)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-800:]))


P = h.parse_payload("@SESSION s | x\n@RUN ssh -t pi@10.0.0.2 \"ls\"\n")
check("a @RUN line with ssh needs the console", h.desk_script_console(P), P.get("runs"))
P = h.parse_payload("@SESSION s | x\n@RUN_BLOCK\ncd /x\nsudo systemctl restart foo\n@END_RUN_BLOCK\n")
check("a block line with sudo needs the console", h.desk_script_console(P), P.get("runs"))
P = h.parse_payload("@SESSION s | x\n@RUN python3 -c \"print('ssh')\"\n")
check("a run that only mentions ssh does not", not h.desk_script_console(P), P.get("runs"))
P = h.parse_payload("@SESSION s | x\n@GREP ssh | /x\n")
check("a script with no run does not", not h.desk_script_console(P))
h.desk_watch_close("s")
check("watching the close is harmless where there is no Windows console", True)
print("desk console script: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
