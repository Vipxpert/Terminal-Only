# /llm_harness/tests/verdict_provenance_test.py
"""Verdict provenance test for llm_harness: a verdict is marked as the AI's reading, with UNVERIFIED when its session ran no check, or with the check the harness saw (command and exit code) when one ran, both on reads under it and in @VERDICTS."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def run(ws, session, *lines):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [C: provenance %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION %s | %s work" % (session, session)] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def main():
    ws = tempfile.mkdtemp(prefix="harness-provenance-")
    with open(os.path.join(ws, "a.py"), "w", newline="\n") as f:
        f.write("def work():\n    return 1\n")
    with open(os.path.join(ws, "b.py"), "w", newline="\n") as f:
        f.write("def other():\n    return 2\n")
    run(ws, "alpha", "@VERDICT /a.py | clean | nothing to change")
    out = run(ws, "alpha", "@VERDICTS")
    check("a verdict with no check is marked as the AI's reading and UNVERIFIED", "[AI's reading] [UNVERIFIED:" in out, out)
    run(ws, "beta", "@RUN python --version")
    run(ws, "beta", "@VERDICT /b.py | clean | checked")
    out = run(ws, "beta", "@VERDICTS")
    check("a verdict after a passing check names the check and its exit code", "[AI's reading] [checked: python --version -> exit 0" in out, out)
    out = run(ws, "gamma", "@PROBE /a.py | Scope | work")
    check("a read under a verdict shows its provenance", "[VERDICT] /a.py: clean - nothing to change (session alpha) [AI's reading] [UNVERIFIED:" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
