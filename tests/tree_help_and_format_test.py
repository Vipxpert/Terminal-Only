# /llm_harness/tests/tree_help_and_format_test.py
"""@HELP TREE prints the @TREE syntax, and @TREE sync and @TREE check work end to end, run as the program. The format checks, the tree reminders, tree_sync_branch and tree_fix_file are checked in Rust (engine::suite_ports_left::tree_help_and_format)."""
import os
import subprocess
import sys
import tempfile

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO_ROOT, "harness.py")
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
ENV.update(LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="tree-fmt-home-"), LLM_SKIP_DOCKER="1")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def run(ws, *lines):
    text = "\n".join(["@WORKSPACE " + ws, "@SESSION tree-test | verify @HELP TREE and format checks"] + list(lines)) + "\n"
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, cwd=ws, env=ENV, timeout=120).stdout.decode("utf-8", "replace")


def main():
    ws = tempfile.mkdtemp(prefix="harness-tree-fmt-")
    proj = os.path.basename(ws)
    MID = "\u251c\u2500\u2500 "
    END = "\u2514\u2500\u2500 "
    # Comment (decision): the project as the in-process part left it: engine.py with its new helper, synced into a canonical master tree
    files = {
        "workers/engine.py": "def run_engine():\n    return 1\n\ndef helper_fn():\n    return 2\n",
        "workers/sub/solver.py": "\n".join(["class CurveSolver:", "    def fit(self):", "        # Stage 1: Validate inputs", "        return 42", "", "def top_helper():", "    return 1"]) + "\n",
        "docs/trees/tree_master.txt": "\n".join([
            "# /%s/docs/trees/tree_master.txt" % proj,
            "/%s" % proj,
            END + "/workers (Workers)",
            "    " + END + "engine.py (Engine)",
            "        " + MID + "run_engine() (Entrypoint)",
            "        " + END + "helper_fn() (Helper)",
        ]) + "\n",
    }
    for rel, text in files.items():
        os.makedirs(os.path.dirname(os.path.join(ws, rel)), exist_ok=True)
        with open(os.path.join(ws, rel), "w", encoding="utf-8") as f:
            f.write(text)
    master_tree = os.path.join(ws, "docs", "trees", "tree_master.txt")

    out_help = run(ws, "@HELP TREE")
    check("@HELP TREE lists @TREE sync and @TREE check without 'no directive named'",
          "no directive named" not in out_help and "@TREE sync" in out_help and "@TREE check" in out_help, out_help)

    out_sync = run(ws,
                   "@SCOPE sync new solver | docs/trees/tree_master.txt",
                   "@TREE sync /workers/sub/solver.py | /docs/trees/tree_master.txt",
                   "file: Curve solver module",
                   "CurveSolver: Main Weibull solver class",
                   "fit: Fits curve to cohort series",
                   "# Stage 1: Validate inputs | Checks positive days and bounds",
                   "top_helper: Convenience wrapper",
                   "@END_TREE")
    master_after = open(master_tree, encoding="utf-8").read()
    sync_checks = {
        "ok": "[OK (" in out_sync or "[OK]" in out_sync,
        "sub": "/sub" in master_after,
        "file": "solver.py (Curve solver module)" in master_after,
        "cls": "-> CurveSolver (Main Weibull solver class)" in master_after,
        "meth": "fit() (Fits curve to cohort series)" in master_after,
        "stage": "# Stage 1: Validate inputs (Checks positive days and bounds)" in master_after,
        "fn": "top_helper() (Convenience wrapper)" in master_after,
    }
    check("native @TREE sync auto-inserts new subfolder, file, class (->), method (()), and layered # Stage with inline descriptions",
          all(sync_checks.values()), (sync_checks, out_sync[:500]))

    out_chk = run(ws, "@TREE check /docs/trees/tree_master.txt")
    check("auto-inserted @TREE sync branch passes @TREE check with 0 stale",
          "2 file(s)" in out_chk and "0 stale" in out_chk, out_chk)

    print("tree help and format: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
