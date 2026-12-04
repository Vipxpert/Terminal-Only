# /llm_harness/tests/already_applied_test.py
"""Already-applied test for llm_harness: a new script whose edits an earlier script already made is told to go on with the next step, not that it is a repeated paste."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-applied-home-"))
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}


def run(ws, title):
    text = "\n".join(["@SCRIPT [S: %s]" % title, "@WORKSPACE " + ws, "@SESSION solo | edits", "@SCOPE edits | a.txt", "@FILE /a.txt", "@HUNK TOP | e", "=== OLD ===", "one", "=== NEW ===", "two", "=== END ==="]) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV)
    return p.stdout.decode("utf-8", "replace")


def main():
    ws = tempfile.mkdtemp(prefix="harness-applied-")
    with open(os.path.join(ws, "a.txt"), "w") as f:
        f.write("one\n")
    first = run(ws, "first edit")
    second = run(ws, "another script with the same edit")
    ok1 = "two" in open(os.path.join(ws, "a.txt")).read()
    ok2 = "ALREADY APPLIED" in second and "an earlier script made these edits" in second and "this is a repeated paste" not in second
    print("%s the first script applies the edit" % ("PASS" if ok1 else "FAIL"))
    if not ok1:
        print("    ..." + first[-600:])
    print("%s a later script with the same edit is told to go on, not that it was pasted twice" % ("PASS" if ok2 else "FAIL"))
    if not ok2:
        print("    ..." + second[-900:])
    sys.exit(0 if ok1 and ok2 else 1)


if __name__ == "__main__":
    main()
