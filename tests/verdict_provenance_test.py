# /llm_harness/tests/verdict_provenance_test.py
"""Verdict provenance test for llm_harness: a verdict is marked as the AI's reading, with UNVERIFIED when its session ran no check, or with the check the harness saw (command and exit code) when one ran, both on reads under it and in @VERDICTS; only the user's --confirm-verdict at the terminal marks it confirmed, and a new @VERDICT clears that."""
import os, shutil, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
CMD = [sys.executable, HARNESS] if HARNESS.endswith(".py") else [HARNESS]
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
    p = subprocess.run(CMD, input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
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
    py_cmd = "python" if shutil.which("python") else "python3"
    run(ws, "beta", "@RUN %s --version" % py_cmd)
    run(ws, "beta", "@VERDICT /b.py | clean | checked")
    out = run(ws, "beta", "@VERDICTS")
    check("a verdict after a passing check names the check and its exit code", ("[AI's reading] [checked: %s --version -> exit 0" % py_cmd) in out, out)
    out = run(ws, "gamma", "@PROBE /a.py | Scope | work")
    check("a read under a verdict shows its provenance", "[VERDICT] /a.py: clean - nothing to change (session alpha) [AI's reading] [UNVERIFIED:" in out, out)
    user = lambda env, *a: subprocess.run(CMD + ["--workspace", ws] + list(a), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env).stdout.decode("utf-8", "replace")
    plain = {k: v for k, v in os.environ.items() if not k.startswith("LLM_HARNESS_AGENT")}
    out = user(dict(plain, LLM_HARNESS_AGENT="claude-code"), "--confirm-verdict", "a.py")
    check("a host chat cannot confirm a verdict", "[REFUSED]" in out and "CONFIRMED" not in out, out)
    out = user(plain, "--confirm-verdict", "a.py")
    check("the user's --confirm-verdict marks it", "CONFIRMED: /a.py [clean] by session alpha" in out, out)
    out = run(ws, "gamma", "@VERDICTS all")
    check("the listing then says confirmed by the user instead of the AI's reading", "[confirmed by the user " in out and "/a.py" in out, out)
    run(ws, "alpha", "@VERDICT /a.py | clean | read again")
    out = run(ws, "alpha", "@VERDICTS")
    check("a new @VERDICT on the path is a fresh reading without the mark", "[confirmed by the user" not in out and "[AI's reading]" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
