# /llm_harness/tests/stale_read_test.py
"""Stale-read test for llm_harness: an edit to a file warns [STALE READ] when a definition this session read earlier changed outside the harness since, still applies, and stays quiet when the harness made the last change; @HISTORY shows the session aim for an untitled script."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
WS = tempfile.mkdtemp(prefix="harness-stale-")
RESULTS = []


def run(session, *lines):
    head = ["@SESSION %s | stale reads" % session, "@WORKSPACE " + WS]
    p = subprocess.run([sys.executable, HARNESS], input="\n".join(head + list(lines) + [""]).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + out[-900:].replace("\n", "\n    "))


def hunk(old, new):
    return ["@FILE /a.py", "@HUNK g | edit", "=== OLD ===", old, "=== NEW ===", new, "=== END ==="]


def main():
    path = os.path.join(WS, "a.py")
    with open(path, "w") as f:
        f.write("def f():\n    return 1\n\n\ndef h():\n    return 7\n\n\ndef g():\n    return 2\n")
    run("alpha", "@PROBE /a.py | Scope | f", "@PROBE /a.py | Scope | h")
    with open(path) as f:
        text = f.read()
    with open(path, "w") as f:
        f.write(text.replace("return 1", "return 10").replace("return 7", "return 70"))
    out = run("alpha", "@SCOPE edit | a.py", *hunk("    return 2", "    return 3"))
    check("an edit warns when a definition read earlier changed outside the harness", "[STALE READ] /a.py f()" in out and "edits other code" in out, out)
    stale = [l for l in out.splitlines() if "[STALE READ]" in l]
    check("several stale functions of one file share one line", len(stale) == 1 and "h()" in stale[0], out)
    with open(path) as f:
        check("the edit still applies", "return 3" in f.read(), out)
    out = run("alpha", *hunk("    return 3", "    return 4"))
    check("no warning when the harness made the last change", "[STALE READ]" not in out and "[OK] /a.py" in out, out)
    run("alpha", "@PROBE /a.py | Scope | g")
    with open(path) as f:
        text = f.read()
    with open(path, "w") as f:
        f.write(text.replace("    return 4", "    y = 0\n    return 4"))
    out = run("alpha", *hunk("    return 4", "    return 5"))
    check("the warning says when the edited function itself changed", any("g()" in l and "which this script edits" in l for l in out.splitlines() if "[STALE READ]" in l), out)
    out = run("alpha", "@HISTORY alpha")
    check("@HISTORY shows the session aim for a script without a title", "stale reads" in out.split("=== HISTORY")[-1], out)
    print("test workspace: " + WS)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
