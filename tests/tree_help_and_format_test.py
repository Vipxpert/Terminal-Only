# /llm_harness/tests/tree_help_and_format_test.py
"""Verify @HELP TREE prints @TREE syntax and check_tree flags non-canonical tree formats."""
import os
import subprocess
import sys
import tempfile

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO_ROOT, "harness.py")
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def run(ws, *lines):
    text = "\n".join(["@WORKSPACE " + ws, "@SESSION tree-test | verify @HELP TREE and format checks"] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def main():
    ws = tempfile.mkdtemp(prefix="harness-tree-fmt-")
    os.makedirs(os.path.join(ws, "docs", "trees"), exist_ok=True)
    os.makedirs(os.path.join(ws, "workers"), exist_ok=True)
    with open(os.path.join(ws, "workers", "engine.py"), "w", encoding="utf-8") as f:
        f.write("def run_engine():\n    return 1\n")

    # 1. @HELP TREE prints @TREE sync / check / skeleton syntax (never 'no directive named @TREE').
    out = run(ws, "@HELP TREE")
    check("@HELP TREE lists @TREE sync and @TREE check without 'no directive named'",
          "no directive named" not in out and "@TREE sync" in out and "@TREE check" in out, out)

    # 2. Non-canonical tree triggers format diagnostics in @TREE check.
    proj = os.path.basename(ws)
    MID = "\u251c\u2500\u2500 "
    END = "\u2514\u2500\u2500 "
    bad_tree = os.path.join(ws, "docs", "trees", "tree_bad.txt")
    with open(bad_tree, "w", encoding="utf-8") as f:
        f.write("\n".join([
            "# /%s/docs/trees/tree_bad.txt" % proj,
            "/%s/docs/trees/tree_bad.txt (Wrong root)" % proj,
            MID + "/workers/engine.py (Leading-slash file node)",
            END + "/workers/a.py & b.py (Ampersand-combined file node)",
        ]) + "\n")
    out2 = run(ws, "@TREE check /docs/trees/tree_bad.txt")
    check("check_tree flags wrong root node",
          "root node should be /%s" % proj in out2, out2)
    check("check_tree flags leading-slash file node",
          "bare filename under its /folder node" in out2, out2)
    check("check_tree flags '&'-combined file node",
          "split '&'-combined files" in out2, out2)

    # 3. Canonical tree passes with 0 stale.
    good_tree = os.path.join(ws, "docs", "trees", "tree_good.txt")
    with open(good_tree, "w", encoding="utf-8") as f:
        f.write("\n".join([
            "# /%s/docs/trees/tree_good.txt" % proj,
            "/%s" % proj,
            END + "/workers (Workers)",
            "    " + END + "engine.py (Engine)",
            "        " + END + "run_engine() (Entrypoint)",
        ]) + "\n")
    out3 = run(ws, "@TREE check /docs/trees/tree_good.txt")
    check("canonical tree passes @TREE check with 0 stale",
          "1 file(s), 1 name(s), 0 anchor(s) checked | 0 stale" in out3, out3)

    print("tree help and format: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
