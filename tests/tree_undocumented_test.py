# /llm_harness/tests/tree_undocumented_test.py
"""Tree-undocumented test: the tree check lists a file in a documented folder that has no tree node under UNDOCUMENTED, and stops listing it once its node exists. Temp workspace, against the given harness."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
WS = tempfile.mkdtemp(prefix="harness-undoc-")
RESULTS = []
STEP = [0]


def run(*lines):
    STEP[0] += 1
    head = ["@SCRIPT [P: undoc %d]" % STEP[0], "@WORKSPACE " + WS]
    p = subprocess.run([sys.executable, HARNESS], input="\n".join(head + list(lines) + [""]).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60)
    return p.stdout.decode("utf-8", "replace").split("=== L1 CONTRACT")[0].replace("\r", "")


def put(rel, text):
    path = os.path.join(WS, rel)
    os.makedirs(os.path.dirname(path) or WS, exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + out[-900:].replace("\n", "\n    "))


def tree(extra):
    proj = os.path.basename(WS)
    return "\n".join(["# /%s/docs/trees/tree_master.txt" % proj, "/%s (Root)" % proj, "|-- app.py (App)"] + extra + [""])


def main():
    put("app.py", "x = 1\n")
    put("extra.py", "y = 2\n")
    put("docs/trees/tree_master.txt", tree([]))
    out = run("@PROBE /docs/trees/tree_master.txt | Check")
    check("a file with no tree node is listed as UNDOCUMENTED", "UNDOCUMENTED" in out and "/extra.py" in out, out)
    put("docs/trees/tree_master.txt", tree(["|-- extra.py (Extra)"]))
    out = run("@PROBE /docs/trees/tree_master.txt | Check")
    check("it stops being listed once its node exists", "UNDOCUMENTED" not in out and "0 stale" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
