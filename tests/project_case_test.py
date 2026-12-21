# /llm_harness.swarm-readme-intro-integrate/tests/project_case_test.py
"""Project list test: spellings of one folder that differ only in letter case merge into one entry, the most recent spelling with a capital drive letter, keeping the latest use."""
import importlib.util
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="projcase-")
spec = importlib.util.spec_from_file_location("hh_pc", HARNESS)
h = importlib.util.module_from_spec(spec)
try:
    spec.loader.exec_module(h)
except ImportError:
    print("SKIP project_case (in-process; the Rust test suite_ports::project_case has these checks)")
    sys.exit(0)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-600:]))


got = h.merge_project_entries({
    "x:\\vipxpert_minimal_os": {"last_used": 300},
    "X:\\vipxpert_minimal_os": {"last_used": 100},
    "d:\\Work\\Web\\project\\llm_harness": {"last_used": 50},
    "D:\\Work\\Web\\project\\llm_harness": {"last_used": 400},
    "D:\\Work\\Web\\project\\halagames-tools": {"last_used": 200},
}, norm=lambda s: s.lower())
check("one entry per folder, whatever the case", sorted(got) == ["D:\\Work\\Web\\project\\halagames-tools", "D:\\Work\\Web\\project\\llm_harness", "X:\\vipxpert_minimal_os"], sorted(got))
check("each keeps its latest use", got.get("X:\\vipxpert_minimal_os", {}).get("last_used") == 300 and got.get("D:\\Work\\Web\\project\\llm_harness", {}).get("last_used") == 400, got)
check("paths that differ beyond case stay apart", len(h.merge_project_entries({"/a/b": {}, "/a/c": {}})) == 2)
print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
