# /llm_harness/tests/wait_order_test.py
"""Wait-order test: a script with a message and an @RUN runs the @RUN before the message wait, and a message ending in '| wait none' queues no wait. Temp folder, against the given harness."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
BASE = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
BASE.update(LLM_HARNESS_FETCH="off", LLM_HARNESS_AUTO_WAIT_SECS="1")
COUNT = [0]


def run(ws, session, body):
    COUNT[0] += 1
    text = "@SCRIPT [P: wait order %d]\n@WORKSPACE %s\n@SESSION %s | %s work\n%s\n" % (COUNT[0], ws, session, session, body)
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=BASE).stdout.decode("utf-8", "replace")


def main():
    ws = tempfile.mkdtemp(prefix="harness-order-")
    ok = []
    run(ws, "beta", "@LIST_DIR /")
    out = run(ws, "alpha", "@MESSAGE beta | status update one\n@RUN echo ran-before-wait")
    ok1 = "ran-before-wait" in out and "timed out" in out and out.index("ran-before-wait") < out.index("timed out")
    print("%s the @RUN of a script runs before its message wait" % ("PASS" if ok1 else "FAIL"))
    if not ok1:
        print("    ..." + out[-1200:].replace("\n", "\n    "))
    ok.append(ok1)
    run(ws, "alpha", "@WAIT_MSG last | ack | 1")
    out2 = run(ws, "alpha", "@MESSAGE beta | fyi only | wait none")
    ok2 = "[SENT]" in out2 and "timed out" not in out2 and "is waiting on" not in out2
    print("%s a message ending in wait none queues no wait" % ("PASS" if ok2 else "FAIL"))
    if not ok2:
        print("    ..." + out2[-1200:].replace("\n", "\n    "))
    ok.append(ok2)
    sys.exit(0 if all(ok) else 1)


if __name__ == "__main__":
    main()
