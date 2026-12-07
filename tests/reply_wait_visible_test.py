# /llm_harness/tests/reply_wait_visible_test.py
"""Reply-wait visibility test: a chat that another waits on for a reply keeps WAITING ON YOU after an ack until it replies, its ack warns that the sender is still blocked (not for an ack wait, nor with a reply in the same script), and a file wait plus a reply wait in a circle show as DEADLOCK. Temp folders, against the given harness."""
import os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
BASE = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_WAIT_BREAK_CMD")}
BASE["LLM_HARNESS_FETCH"] = "off"
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def run(ws, session, body):
    COUNT[0] += 1
    text = "@SCRIPT [P: reply wait visible %d]\n@WORKSPACE %s\n@SESSION %s | %s work\n%s\n" % (COUNT[0], ws, session, session, body)
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=BASE).stdout.decode("utf-8", "replace")


def main():
    ws = tempfile.mkdtemp(prefix="harness-rwv1-")
    run(ws, "beta", "@LIST_DIR /")
    run(ws, "alpha", "@MESSAGE beta | may I edit the tree file | wait reply 1s")
    out = run(ws, "beta", "@MSG_ACK M-001")
    check("an ack on a message its sender waits a reply for says the sender is still blocked", "alpha is still blocked" in out, out)
    out = run(ws, "beta", "@LIST_DIR /")
    check("after the ack the recipient still sees WAITING ON YOU", "=== WAITING ON YOU: alpha" in out and "re M-001" in out, out)
    run(ws, "beta", "@MESSAGE alpha | re M-001 go ahead | wait none")
    out = run(ws, "beta", "@LIST_DIR /")
    check("the reply ends WAITING ON YOU before the waiter runs again", "WAITING ON YOU" not in out, out)

    ws = tempfile.mkdtemp(prefix="harness-rwv2-")
    run(ws, "beta", "@LIST_DIR /")
    run(ws, "alpha", "@MESSAGE beta | fyi the build is done | wait ack 1s")
    out = run(ws, "beta", "@MSG_ACK M-001")
    check("an ack on a message that waits only for an ack warns nothing", "still blocked" not in out and "WAITING ON YOU" not in out, out)
    run(ws, "alpha", "@MESSAGE beta | is the schema final | wait reply 1s")
    out = run(ws, "beta", "@MESSAGE alpha | re M-002 yes it is | wait none\n@MSG_ACK M-002")
    check("an ack with a reply in the same script warns nothing", "still blocked" not in out and "WAITING ON YOU" not in out, out)

    ws = tempfile.mkdtemp(prefix="harness-rwv3-")
    with open(os.path.join(ws, "a.txt"), "w") as f:
        f.write("one\n")
    run(ws, "beta", "@SCOPE b | a.txt")
    run(ws, "alpha", "@SCOPE x | x.txt")
    run(ws, "alpha", "@FILE /a.txt\n@HUNK TOP | try\n--- [OLD CODE] ---\none\n+++ [NEW CODE] +++\ntwo\n=== [END HUNK] ===")
    run(ws, "beta", "@MESSAGE alpha | wait until I am done with a.txt? | wait reply 1s")
    out = run(ws, "alpha", "@LIST_DIR /")
    check("a file wait and a reply wait in a circle show as DEADLOCK", "=== DEADLOCK (" in out and "beta waits on alpha for a reply to M-001" in out and "alpha waits on beta for /a.txt" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
