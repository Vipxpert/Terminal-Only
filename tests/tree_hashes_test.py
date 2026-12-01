# /llm_harness/tests/tree_hashes_test.py
"""Tree-hashes test: the tree check has no baseline until a node is confirmed, '| Check | Confirm' records a # Stage node's current hash, a changed stage is listed as CHANGED while an untouched one is not, and confirming it again clears the list. Temp workspace, against the given harness."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
WS = tempfile.mkdtemp(prefix="harness-treehash-")
RESULTS = []
STEP = [0]
TREE = "/docs/trees/tree_master.txt"


def run(*lines):
    STEP[0] += 1
    head = ["@SCRIPT [P: treehash %d]" % STEP[0], "@WORKSPACE " + WS]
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


def app(load_value):
    return "# /%s/app.py\ndef main():\n    # Stage: Load (read the input)\n    x = %s\n    # Stage: Save (write it)\n    y = 2\n" % (os.path.basename(WS), load_value)


def main():
    proj = os.path.basename(WS)
    put("app.py", app(1))
    put("docs/trees/tree_master.txt", "\n".join(["# /%s/docs/trees/tree_master.txt" % proj, "/%s (Root)" % proj, "|-- app.py (App)", "    |-- # Stage: Load (Reads)", "    |-- # Stage: Save (Writes)", ""]))
    out = run("@PROBE %s | Check" % TREE)
    check("without a baseline the check says so and lists nothing as changed", "no baseline yet" in out and "CHANGED:" not in out, out)
    out = run("@PROBE %s | Check | Confirm all" % TREE)
    check("Confirm all records every stage node", "[CONFIRMED] 2 node(s)" in out, out)
    out = run("@PROBE %s | Check" % TREE)
    check("right after confirming nothing is changed", "0 changed since confirmed, 0 never confirmed" in out, out)
    put("app.py", app(2))
    out = run("@PROBE %s | Check" % TREE)
    check("a changed stage is listed as CHANGED and the untouched one is not", "CHANGED: " in out and "Stage: Load" in out and "Stage: Save" not in out and "1 changed" in out, out)
    run("@PROBE %s | Check | Confirm Stage: Load" % TREE)
    out = run("@PROBE %s | Check" % TREE)
    check("confirming the stage clears the list", "0 changed since confirmed" in out and "CHANGED:" not in out, out)
    put("app.py", app(3))
    out = run("@PROBE %s | Check" % TREE)
    check("a stage whose code changed again is listed as CHANGED", "CHANGED: " in out and "Stage: Load" in out, out)
    put("docs/trees/tree_master.txt", "\n".join(["# /%s/docs/trees/tree_master.txt" % proj, "/%s (Root)" % proj, "|-- app.py (App)", "    |-- # Stage: Load (Reads the input now)", "    |-- # Stage: Save (Writes)", ""]))
    out = run("@PROBE %s | Check" % TREE)
    check("editing the description makes it count as reviewed: refreshed, not CHANGED", "[REFRESHED] 1 node(s)" in out and "CHANGED:" not in out, out)
    out = run("@PROBE %s | Check" % TREE)
    check("the refresh was saved: nothing changed and no second refresh", "0 changed since confirmed" in out and "[REFRESHED]" not in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
