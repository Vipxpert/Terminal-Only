# /llm_harness/tests/advisor_test.py
"""Advisor test: @ADVISOR is another spelling of @GUIDE: it makes a session the project's guide, and a second session asking for it is refused while one exists. Runs against the given harness in a temp folder."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV["LLM_HARNESS_FETCH"] = "off"
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def run(ws, session, line):
    COUNT[0] += 1
    text = "@SCRIPT [C: advisor %d]\n@WORKSPACE %s\n@SESSION %s | %s work\n%s\n" % (COUNT[0], ws, session, session, line)
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV).stdout.decode("utf-8", "replace")


def main():
    ws = tempfile.mkdtemp(prefix="harness-advisor-")
    run(ws, "coder", "@LIST_DIR /")
    out = run(ws, "lead", "@ADVISOR")
    check("@ADVISOR makes the session the project's guide", "[ROLE] lead is now the advisor" in out, out)
    out = run(ws, "coder", "@ADVISOR")
    check("a second session asking for @ADVISOR is refused while one exists", "[ROLE REFUSED] lead is already the project's advisor" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
