# /llm_harness/tests/run_quoting_test.py
"""Run-quoting test for llm_harness: an @RUN that wraps sh -c "..." with a $ inside the double quotes is flagged [QUOTING], since the outer shell expands it first; single quotes and plain commands are not flagged."""
import os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
WS = tempfile.mkdtemp(prefix="harness-quoting-")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def run(n, cmd):
    env = {k: v for k, v in os.environ.items() if not (k.startswith("CLAUDE_CODE") or k.startswith("CODEX_") or k.startswith("LLM_HARNESS_AGENT") or k == "LLM_HARNESS_HOST_SESSION")}
    env["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-quoting-home-")
    p = subprocess.run([sys.executable, HARNESS], input=("@SCRIPT [R: quoting %d]\n@WORKSPACE %s\n@RUN %s\n" % (n, WS, cmd)).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== RUN TIME")[0]


def main():
    out = run(1, 'sh -c "false; e=$?; exit $e"')
    check("a double-quoted sh -c with $ inside is flagged", "[QUOTING]" in out, out)
    out = run(2, "sh -c 'false; e=$?; exit $e'")
    check("a single-quoted sh -c is not flagged", "[QUOTING]" not in out, out)
    out = run(3, 'echo "home is $HOME"')
    check("a plain command with $ in double quotes is not flagged", "[QUOTING]" not in out, out)
    print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
