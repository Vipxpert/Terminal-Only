# /llm_harness/tests/agent_advisor_test.py
"""Agent advisor test: with LLM_HARNESS_AGENT set, an auto-shell chat picks its own role once (@ROLE advisor), and @SIDE is refused with a hint that it is not needed."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV.update(LLM_HARNESS_AGENT="1", LLM_HARNESS_FETCH="off")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def run(ws, line):
    text = "@SCRIPT [P: agent advisor test]\n@WORKSPACE %s\n@SESSION a | a work\n%s\n" % (ws, line)
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV).stdout.decode("utf-8", "replace")


def main():
    ws = tempfile.mkdtemp(prefix="harness-agadv-")
    out = run(ws, "@ROLE advisor")
    check("auto-shell lets a chat pick its role, once, with @ROLE advisor", "[ROLE]" in out and "is now the advisor" in out and "not allowed in auto-shell" not in out, out)
    out = run(ws, "@SIDE")
    check("auto-shell refuses @SIDE and says it is not needed", "@SIDE" in out and "need no @SIDE" in out, out)
    out = run(tempfile.mkdtemp(prefix="harness-agadv-lead-"), "@ROLE leader")
    check("a chat cannot make itself the leader: that goes to the user", "[ROLE REFUSED] becoming the leader is the user's" in out and "--session-role a leader" in out and "is now the leader" not in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
