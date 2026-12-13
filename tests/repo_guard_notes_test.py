# /llm_harness/tests/repo_guard_notes_test.py
"""repo_guard and the harness's memory: a changed .llm_harness file never blocks a branch switch, also in a user's clone of the harness, where the memory folder lives in the harness home; any other change still does."""
import os, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-guard-home-")
sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402

RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-800:])


status = {"out": ""}
hh.git_blockers = lambda: []
hh.run_git = lambda args, *a, **k: (0, status["out"], "")
status["out"] = " M .llm_harness/tokens.json"
hh.WORKSPACE_NOTES_DIR = ".llm_harness"
check("a contributor's changed tokens.json does not block", hh.repo_guard("switching branches", alone=False) == "")
hh.WORKSPACE_NOTES_DIR = os.path.join(tempfile.gettempdir(), "home", "clones", "llm_harness-abc")
check("a user's clone: the tracked tokens.json does not block either", hh.repo_guard("switching branches", alone=False) == "", hh.repo_guard("switching branches", alone=False))
status["out"] = " M .llm_harness/tokens.json\n M harness.py"
check("another changed file still blocks", "harness.py" in hh.repo_guard("switching branches", alone=False))
print("repo guard notes: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
