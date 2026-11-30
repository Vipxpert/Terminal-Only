# /llm_harness/tests/agent_allow_directive_test.py
"""Agent-allow directive test: @AGENT_ALLOW python -V without a terminal changes nothing (a following list shows an empty allowlist), and auto-shell refuses it. Runs in a temp folder against the given harness."""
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
    ws = tempfile.mkdtemp(prefix="harness-agal-ws-")
    base = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
    base["LLM_HARNESS_FETCH"] = "off"

    def run(line, extra=None):
        COUNT[0] += 1
        text = "@SCRIPT [P: agent allow test %d]\n@WORKSPACE %s\n@SESSION a | a work\n%s\n" % (COUNT[0], ws, line)
        return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=dict(base, **(extra or {}))).stdout.decode("utf-8", "replace")

    out = run("@AGENT_ALLOW python -V")
    after = run("@AGENT_ALLOW list")
    check("@AGENT_ALLOW without a terminal changes nothing", "[AGENT_ALLOW NOT CHANGED]" in out and "(empty: agent mode refuses every @RUN)" in after, (out, after))
    out = run("@AGENT_ALLOW python -V", {"LLM_HARNESS_AGENT": "1"})
    check("auto-shell refuses @AGENT_ALLOW", "[AGENT_ALLOW REFUSED]" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
