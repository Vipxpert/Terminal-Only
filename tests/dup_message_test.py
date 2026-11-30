# /llm_harness/tests/dup_message_test.py
"""Duplicate-message test: the same text from the same sender to the same recipient, sent by two different scripts within the window, is not sent twice (a script cancelled during its wait and pasted again). Temp folder, against the given harness."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
BASE = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
BASE.update(LLM_HARNESS_FETCH="off", LLM_HARNESS_AUTO_WAIT_SECS="1")
COUNT = [0]


def run(ws, session, title, body):
    COUNT[0] += 1
    text = "@SCRIPT [P: %s %d]\n@WORKSPACE %s\n@SESSION %s | %s work\n%s\n" % (title, COUNT[0], ws, session, session, body)
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=BASE).stdout.decode("utf-8", "replace")


def main():
    ws = tempfile.mkdtemp(prefix="harness-dup-")
    run(ws, "beta", "boot", "@LIST_DIR /")
    first = run(ws, "alpha", "first", "@MESSAGE beta | status update")
    second = run(ws, "alpha", "second try", "@MESSAGE beta | status update")
    ok = "[SENT] message [M-001]" in first and "[SENT (duplicate)] message [M-001]" in second and "M-002" not in second and "timed out" not in second
    print("%s an identical message from a second script is not sent twice" % ("PASS" if ok else "FAIL"))
    if not ok:
        print("    ..." + (first + second)[-1400:].replace("\n", "\n    "))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
