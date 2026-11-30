# /llm_harness/tests/inspect_directive_test.py
"""Inspect-directive test: @INSPECT on <folder> without a terminal records nothing, and auto-shell refuses it. HOME and USERPROFILE point at a temp dir, so the real registry is untouched."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def main():
    ws = tempfile.mkdtemp(prefix="harness-insdir-ws-")
    target = tempfile.mkdtemp(prefix="harness-insdir-target-")
    home = tempfile.mkdtemp(prefix="harness-insdir-home-")
    base = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
    base.update(HOME=home, USERPROFILE=home, LLM_HARNESS_FETCH="off")

    def run(line, extra=None):
        COUNT[0] += 1
        text = "@SCRIPT [P: inspect directive test %d]\n@WORKSPACE %s\n@SESSION a | a work\n%s\n" % (COUNT[0], ws, line)
        return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=dict(base, **(extra or {}))).stdout.decode("utf-8", "replace")

    out = run("@INSPECT on %s" % target)
    reg = os.path.join(home, ".llm_harness", "inspect.json")
    recorded = os.path.isfile(reg) and os.path.basename(target) in open(reg, encoding="utf-8").read()
    check("@INSPECT on without a terminal records nothing", "[INSPECT NOT CHANGED]" in out and not recorded, out)
    out = run("@INSPECT on %s" % target, {"LLM_HARNESS_AGENT": "1"})
    check("auto-shell refuses @INSPECT", "[INSPECT REFUSED]" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
