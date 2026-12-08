# /llm_harness/tests/msg_wait_replay_test.py
"""Replay and session-end test for message waits: a replayed message script prints its saved output and then the wait's state (still waiting; later, rule met) without sending again, and @SESSION_END is refused while a wait is open."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
COUNT = [0]
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_WAIT_BREAK_CMD")}


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def paste(text):
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180, env=ENV)
    return p.stdout.decode("utf-8", "replace")


def run(ws, session, body):
    COUNT[0] += 1
    return paste("@SCRIPT [P: replay wait test %d]\n@WORKSPACE %s\n@SESSION %s | %s work\n%s\n" % (COUNT[0], ws, session, session, body))


def main():
    ws = tempfile.mkdtemp(prefix="harness-waitreplay-")
    run(ws, "beta", "@LIST_DIR /")
    run(ws, "alpha", "@LIST_DIR /")
    same = "@SCRIPT [P: replay wait probe]\n@WORKSPACE %s\n@SESSION alpha | alpha work\n@MESSAGE beta | probe question | wait ack 1s\n" % ws
    paste(same)
    out = paste(same)
    check("a replay shows the wait still open, without sending again", "[REPLAY]" in out and "=== WAIT STATE (replay" in out and "still waiting" in out and out.count("[SENT]") == 1, out)
    check("a replay while the wait is open says to paste the same script again once the other chat answers", "paste this same script into the terminal again" in out, out)
    run(ws, "beta", "@MSG_ACK M-001")
    out = paste(same)
    check("after the ack a replay shows the rule met", "=== WAIT STATE (replay" in out and "the rule is met" in out, out)
    check("once the rule is met the paste-again hint is gone", "paste this same script into the terminal again" not in out, out)
    run(ws, "alpha", "@LIST_DIR /")
    run(ws, "alpha", "@MESSAGE beta | second probe | wait ack 1s")
    out = run(ws, "alpha", "@SESSION_END")
    check("@SESSION_END is refused while a wait is open", "SESSION END REFUSED" in out or "[WAIT_LOCKED]" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
