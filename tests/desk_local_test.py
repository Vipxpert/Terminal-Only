# /llm_harness.swarm-readme-intro-desk-suites/tests/desk_local_test.py
"""Desk local test: the desk records of a project on a network drive live in a folder of their own under the harness home, one per project, and a local project keeps them in its shared folder."""
import importlib.util
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
home = tempfile.mkdtemp(prefix="local-home-")
os.environ["LLM_HARNESS_HOME"] = home
try:
    spec = importlib.util.spec_from_file_location("hh_dl", HARNESS)
    h = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(h)
except (ImportError, FileNotFoundError):
    print("SKIP desk local (in-process; the Rust test suite_ports_desk::desk_local has these checks)")
    sys.exit(0)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-800:]))


a, b = tempfile.mkdtemp(prefix="proj-a-"), tempfile.mkdtemp(prefix="proj-b-")
os.environ["LLM_HARNESS_DESK_NETWORK"] = "0"
h.SHARED_DIR = os.path.join(a, ".git", "llm_harness")
check("a local project keeps its desk in its shared folder", h.desk_dir() == os.path.join(a, ".git", "llm_harness", "desk"), h.desk_dir())
os.environ["LLM_HARNESS_DESK_NETWORK"] = "1"
da = h.desk_dir()
check("a project on a network drive keeps its desk under the harness home", da.startswith(os.path.join(home, "desk") + os.sep), da)
check("the same project finds the same folder each time", h.desk_dir() == da)
h.SHARED_DIR = os.path.join(b, ".git", "llm_harness")
check("another project gets a folder of its own", h.desk_dir() != da, h.desk_dir())
h.save_json(h.desk_tab_path("x"), {"pid": 1})
check("tab records are written there", os.path.isfile(os.path.join(h.desk_dir(), "_tab_x.json")))
del os.environ["LLM_HARNESS_DESK_NETWORK"]
check("a temporary folder is not taken for a network drive", h.path_on_network(tempfile.gettempdir()) is False)
print("desk local: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
