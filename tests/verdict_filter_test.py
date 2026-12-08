# /llm_harness/tests/verdict_filter_test.py
"""Verdict filter test for llm_harness: '| skip <words>' and '| only <words>' on @GREP, @FIND and Tree probes go by the most specific covering verdict (campaign verdicts and this session's own), count what they hid and never hide under a STALE verdict; '| Lines | N | +0' reads line N."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
WS = tempfile.mkdtemp(prefix="harness-vfilter-")
RESULTS = []
STEP = [0]


def run(*lines, session="alpha"):
    STEP[0] += 1
    head = ["@SCRIPT [P: step %d]" % STEP[0], "@SESSION " + session, "@WORKSPACE " + WS]
    p = subprocess.run([sys.executable, HARNESS], input="\n".join(head + list(lines) + [""]).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    return p.stdout.decode("utf-8", "replace").split("=== L1 CONTRACT")[0]


def write(rel, text):
    os.makedirs(os.path.dirname(os.path.join(WS, rel)) or WS, exist_ok=True)
    with open(os.path.join(WS, rel), "w", encoding="utf-8") as f:
        f.write(text)


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + out[-900:].replace("\n", "\n    "))


def main():
    write("pkg/a.py", "def one():\n    x = 'needle'\n\n\ndef two():\n    y = 'needle'\n")
    write("lib/b.py", "z = 'needle'\n")
    write("top.py", "w = 'needle'\n")
    proj = os.path.basename(WS)
    write("docs/trees/tree_master.txt", "# /%s/docs/trees/tree_master.txt\n/%s (Root)\n\u251c\u2500\u2500 /pkg (Workers)\n    \u2514\u2500\u2500 a.py (One)\n\u2514\u2500\u2500 /lib (Library)\n    \u2514\u2500\u2500 b.py (Two)\n" % (proj, proj))
    run("@CAMPAIGN io | done = fixed; broken = still writes to disk")
    out = run("@VERDICT /lib | done | fixed", "@VERDICT /pkg/a.py#two | broken | writes")
    check("verdicts recorded", "[VERDICT] /lib: done" in out and "[VERDICT] /pkg/a.py#two: broken" in out, out)
    out = run("@GREP needle | skip done")
    check("skip hides hits under a folder verdict and counts them", "/lib/b.py:1" not in out and "/pkg/a.py:2: x = 'needle'" in out and "/top.py:1" in out and "(+1 match(es) hidden by '| skip done': /lib (done): 1;" in out, out)
    check("a kept hit under a verdict carries its mark", "/pkg/a.py:6: y = 'needle'  <<verdict: broken>>" in out, out)
    out = run("@GREP needle | only broken")
    check("only keeps the hits inside a file#scope verdict", "/pkg/a.py:6" in out and "/pkg/a.py:2" not in out and "/top.py:1" not in out and "(+3 match(es) hidden by '| only broken'" in out, out)
    out = run("@GREP needle | only none")
    check("only none keeps the hits no verdict covers", "/pkg/a.py:2" in out and "/top.py:1" in out and "/pkg/a.py:6" not in out and "/lib/b.py:1" not in out, out)
    out = run("@GREP needle | in pkg | depth 2 | skip all")
    check("the filter goes with '| in' and '| depth'", "=== GREP: needle | in pkg | depth 2 | skip all ===" in out and "/pkg/a.py:2" in out and "/pkg/a.py:6" not in out and "/top.py" not in out, out)
    out = run("@GREP needle | skip all | depth 1")
    check("'| depth' may come after the filter", "/top.py:1" in out and "/pkg/a.py" not in out and "/lib/b.py" not in out, out)
    out = run("@FIND .py | skip done")
    check("@FIND takes the filter", "/lib/b.py" not in out and "/top.py" in out and "/pkg/a.py" in out and "(+1 file(s) hidden by '| skip done'" in out, out)
    out = run("@PROBE /docs/trees/tree_master.txt | Tree | TOP | 3 | skip done")
    check("a Tree probe leaves out filtered nodes", "/lib (Library)" not in out and "b.py (Two)" not in out and "/pkg (Workers)" in out and "(+2 node(s) hidden by '| skip done'" in out, out)
    out = run("@PROBE /docs/trees/tree_master.txt | Tree | TOP | 3 | only done")
    check("a Tree probe keeps the parents of kept nodes", "/lib (Library)" in out and "(Root)" in out and "/pkg (Workers)" not in out, out)
    run("@VERDICT /top.py | ok | fine", session="beta")
    out = run("@GREP needle | skip ok")
    check("another chat's verdict outside a campaign does not count", "/top.py:1" in out, out)
    run("@VERDICT /top.py | ok | fine")
    out = run("@GREP needle | skip ok")
    check("this session's own verdict counts", "/top.py:1" not in out and "/top.py (ok): 1" in out, out)
    write("lib/c.py", "q = 1\n")
    out = run("@GREP needle | skip done")
    check("a STALE verdict never hides anything", "/lib/b.py:1: z = 'needle'  <<verdict: done, STALE>>" in out, out)
    out = run("@PROBE /pkg/a.py | Lines | 2 | +0")
    check("'| Lines | N | +0' reads line N", "Lines 2-2 of" in out and "x = 'needle'" in out, out)
    print("test workspace: " + WS)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
