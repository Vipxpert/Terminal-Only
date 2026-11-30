# /llm_harness/tests/msg_wait_test.py
"""Message-wait test: every @MESSAGE makes its sender wait; the open wait locks the sender's later changes; an ack releases an ack wait; an unrelated message does not release a reply wait; a reply creates no wait for its sender; a reply naming the message releases it and its text is shown; BREAK at the terminal clears a wait."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def run(ws, session, body, extra=None):
    COUNT[0] += 1
    text = "@SCRIPT [P: wait test %d]\n@WORKSPACE %s\n@SESSION %s | %s work\n%s\n" % (COUNT[0], ws, session, session, body)
    env = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_WAIT_BREAK_CMD")}
    env.update(extra or {})
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180, env=env)
    return p.stdout.decode("utf-8", "replace")


def new_file(name):
    return "@NEW_FILE /%s\nx\n@END_NEW_FILE" % name


def main():
    ws = tempfile.mkdtemp(prefix="harness-wait-")
    run(ws, "beta", "@LIST_DIR /")
    run(ws, "alpha", "@SCOPE alpha files | a1.txt, a2.txt, a3.txt, a4.txt, a5.txt\n@LIST_DIR /")
    out = run(ws, "alpha", "@MESSAGE beta | first question | wait ack 1s")
    check("a message makes its sender wait", "M-001" in out and "=== WAIT_MSG: M-001" in out and "timed out" in out, out)
    out = run(ws, "alpha", new_file("a1.txt"))
    check("the open wait locks the sender's next changes", "[WAIT_LOCKED]" in out and not os.path.exists(os.path.join(ws, "a1.txt")), out)
    run(ws, "beta", "@MSG_ACK M-001")
    out = run(ws, "alpha", new_file("a2.txt"))
    check("an ack releases an ack wait", "satisfied while away" in out and os.path.exists(os.path.join(ws, "a2.txt")), out)
    run(ws, "alpha", "@MESSAGE beta | second question | wait reply 1s")
    run(ws, "alpha", "@MESSAGE beta | side question | wait reply 1s")
    run(ws, "beta", "@MESSAGE alpha | unrelated news | wait ack 1s")
    out = run(ws, "alpha", new_file("a3.txt"))
    check("an unrelated message does not release a reply wait", "[WAIT_LOCKED]" in out and not os.path.exists(os.path.join(ws, "a3.txt")), out)
    out = run(ws, "beta", "@MESSAGE alpha | re M-002 the answer is 42\n@MESSAGE alpha | re M-003 noted")
    check("a reply creates no wait for its sender", "[SENT]" in out and "=== WAIT_MSG" not in out, out)
    out = run(ws, "alpha", new_file("a4.txt"))
    check("a reply naming the message releases the wait and its text is shown", "satisfied while away" in out and "the answer is 42" in out and os.path.exists(os.path.join(ws, "a4.txt")), out)
    run(ws, "alpha", "@MESSAGE beta | third question | wait ack 1s")
    out = run(ws, "alpha", new_file("a5.txt"), {"LLM_HARNESS_WAIT_BREAK_CMD": "BREAK"})
    check("BREAK at the terminal clears a wait", "[WAIT_BROKEN]" in out and os.path.exists(os.path.join(ws, "a5.txt")), out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
