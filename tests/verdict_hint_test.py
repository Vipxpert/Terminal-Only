# /llm_harness/tests/verdict_hint_test.py
"""Verdict-hint test for llm_harness: reading unchanged code a second time with no verdict on it adds one hint to stamp it with @VERDICT (and to offer @CAMPAIGN for a broad sweep); once a verdict covers it, the verdict shows instead and the hint stops."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-vhint-home-"))
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
RESULTS = []
N = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + out[-900:].replace("\n", "\n    "))


def run(ws, *lines):
    N[0] += 1
    text = "\n".join(["@SCRIPT [P: hint %d]" % N[0], "@WORKSPACE " + ws, "@SESSION solo | reads"] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV)
    return p.stdout.decode("utf-8", "replace")


def main():
    ws = tempfile.mkdtemp(prefix="harness-vhint-")
    with open(os.path.join(ws, "a.py"), "w") as f:
        f.write("# /a.py\ndef work(x):\n    return x + 1\n")
    first = run(ws, "@PROBE /a.py | Scope | work")
    check("a first read gives no hint", "stamp it once with @VERDICT" not in first, first)
    second = run(ws, "@PROBE /a.py | Scope | work")
    check("a second read of unchanged code with no verdict hints @VERDICT and @CAMPAIGN once", "[REVISIT]" in second and second.count("stamp it once with @VERDICT /a.py#work") == 1 and "offer the user @CAMPAIGN" in second, second)
    run(ws, "@VERDICT /a.py#work | clean | nothing to optimize")
    third = run(ws, "@PROBE /a.py | Scope | work")
    check("with a verdict on it the verdict shows and the hint stops", "[VERDICT] /a.py#work: clean" in third and "stamp it once with @VERDICT" not in third, third)
    print("verdict hint: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
