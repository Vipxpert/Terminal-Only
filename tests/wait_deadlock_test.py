# /llm_harness/tests/wait_deadlock_test.py
"""Wait-deadlock test: two sessions that each wait for the other's reply can still send their replies (a message-only script skips the wait lock). Temp folder, against the given harness."""
import os, subprocess, sys, tempfile, time

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
BASE = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
BASE["LLM_HARNESS_FETCH"] = "off"
COUNT = [0]


def run(ws, session, body, extra=None):
    COUNT[0] += 1
    text = "@SCRIPT [P: deadlock %d]\n@WORKSPACE %s\n@SESSION %s | %s work\n%s\n" % (COUNT[0], ws, session, session, body)
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=dict(BASE, **(extra or {}))).stdout.decode("utf-8", "replace")


def main():
    ws = tempfile.mkdtemp(prefix="harness-deadlock-")
    short = {"LLM_HARNESS_AUTO_WAIT_SECS": "1"}
    run(ws, "beta", "@LIST_DIR /")
    run(ws, "alpha", "@MESSAGE beta | alpha needs your answer", short)
    run(ws, "beta", "@MESSAGE alpha | beta needs your answer", short)
    poll = {"LLM_HARNESS_WAIT_POLL": "30"}
    t0 = time.time()
    a = run(ws, "alpha", "@MESSAGE beta | re M-002 here is my answer", poll)
    b = run(ws, "beta", "@MESSAGE alpha | re M-001 here is my answer", poll)
    ok = "[SENT]" in a and "[SENT]" in b and "is waiting on" not in a and "is waiting on" not in b and time.time() - t0 < 20
    print("%s two sessions waiting on each other can both send their replies" % ("PASS" if ok else "FAIL"))
    if not ok:
        print("    ..." + (a + b)[-1400:].replace("\n", "\n    "))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
