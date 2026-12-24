# /llm_harness/tests/auto_shell_msg_test.py
"""Auto-shell messages: a message's automatic wait holds nothing up (no wait in the run, no lock on the next script), the recipient still sees the reply is owed, a reply settles it at the sender's next run, a wait the chat chose with @WAIT_MSG still waits and then holds changes back with no console prompt, and a background @WAIT_MSG inbox is ended (its chat woken) by a message, the sender told whether the recipient listens."""
import os, subprocess, sys, tempfile, time

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
BASE = {k: v for k, v in os.environ.items() if not k.startswith("LLM_HARNESS_") and k not in ("CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
# Comment: LLM_HARNESS_ROLE stands in for a recorded role, which the role gate asks of every session that changes something (PM-292); role_gate_test checks the gate itself
BASE.update(LLM_HARNESS_ROLE="developer", LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="harness-automsg-home-"), LLM_HARNESS_NO_REAL_TABS="1", LLM_HARNESS_FETCH="off", LLM_HARNESS_DESK="0")
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def script(ws, session, body):
    COUNT[0] += 1
    return ("@SCRIPT [P: auto msg %d]\n@WORKSPACE %s\n@SESSION %s | %s work\n%s\n" % (COUNT[0], ws, session, session, body)).encode("utf-8")


def env_for(session):
    return dict(BASE, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h-" + session)


def run(ws, session, body, chat=False):
    t = time.time()
    p = subprocess.run([sys.executable, HARNESS], input=script(ws, session, body), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=240, env=BASE if chat else env_for(session))
    return p.stdout.decode("utf-8", "replace"), time.time() - t


def main():
    ws = tempfile.mkdtemp(prefix="harness-automsg-")
    os.makedirs(os.path.join(ws, "src"), exist_ok=True)
    for name in ("a.py", "b.py"):
        with open(os.path.join(ws, "src", name), "w") as f:
            f.write("x = 1\n")
    run(ws, "alpha", "@SCOPE work | src/a.py, src/b.py", chat=True)
    run(ws, "alpha", "@SPLIT beta | answer alpha's questions | src/b.py | beta brief; Decisions: none yet; Left: all", chat=True)
    run(ws, "beta", "@LIST_DIR /")
    run(ws, "alpha", "@LIST_DIR /")
    out, took = run(ws, "alpha", "@MESSAGE beta | which port does the API use?")
    check("a message in auto-shell is sent and not waited for in the run", "[REPLY EXPECTED] M-001" in out and "=== WAIT_MSG" not in out and took < 60, out)
    check("the sender is told the recipient runs no inbox wait", "beta runs no inbox wait" in out, out)
    check("a chat that runs no inbox wait is told to start one in the background", "LISTEN:" in out, out)
    out, took = run(ws, "alpha", "@LIST_DIR /")
    check("the next script is not locked and does not wait", "[WAIT_LOCKED]" not in out and "WAITING NOW" not in out and took < 60, out)
    check("its footer says the reply is expected and holds nothing up", "holds nothing up" in out, out)
    out, _ = run(ws, "beta", "@LIST_DIR /")
    check("the recipient still sees that a reply is owed", "WAITING ON YOU: alpha" in out and "waits for your reply to M-001" in out, out)
    run(ws, "beta", "@MESSAGE alpha | re M-001 port 8080")
    out, _ = run(ws, "alpha", "@LIST_DIR /")
    check("the reply settles the expected reply at the sender's next run, with its text", "M-001 answered" in out and "port 8080" in out, out)
    out, _ = run(ws, "alpha", "@LIST_DIR /")
    check("once answered the reply is no longer expected", "holds nothing up" not in out, out)
    out, _ = run(ws, "alpha", "@MESSAGE beta | second question\n@WAIT_MSG last | 1s")
    check("a wait the chat chose with @WAIT_MSG still waits", "=== WAIT_MSG: M-003" in out and "timed out" in out, out)
    out, took = run(ws, "alpha", "@LIST_DIR /")
    check("after it the session is held at once, with no console prompt and no long wait", "[WAIT_LOCKED]" in out and "@UNSEND M-003" in out and took < 60, out)
    run(ws, "beta", "@LIST_DIR /")
    p = subprocess.Popen([sys.executable, HARNESS], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env_for("beta"))
    p.stdin.write(script(ws, "beta", "@WAIT_MSG inbox | 90"))
    p.stdin.close()
    time.sleep(8)
    out, _ = run(ws, "alpha", "@MESSAGE beta | wake up")
    check("a sender to a chat that listens is not told it cannot be woken", "[REPLY EXPECTED]" in out and "beta runs no inbox wait" not in out, out)
    woke = p.stdout.read().decode("utf-8", "replace")
    p.wait(timeout=60)
    check("a message ends the recipient's background inbox wait, which wakes its chat", "=== INBOX: 1 message(s) for beta from alpha" in woke, woke)
    print("auto-shell messages: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
