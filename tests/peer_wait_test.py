# /llm_harness/tests/peer_wait_test.py
"""Peer-wait test: a message to a session in another project folder makes its sender wait for a reply, and a reply sent from that folder releases the wait. Two temp folders linked through a temp peer list."""
import json, os, re, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
COUNT = [0]


def main():
    wa, wb, peers = (tempfile.mkdtemp(prefix="harness-pw-%s-" % n) for n in ("a", "b", "p"))
    with open(os.path.join(peers, "peers.json"), "w", encoding="utf-8") as f:
        json.dump({"peers": {"a": {"path": wa}, "b": {"path": wb}}}, f)
    env = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
    env.update(LLM_HARNESS_PEER_DIR=peers, LLM_HARNESS_FETCH="off", LLM_HARNESS_AUTO_WAIT_SECS="1")

    def run(ws, session, body):
        COUNT[0] += 1
        text = "@SCRIPT [P: peer wait %d]\n@WORKSPACE %s\n@SESSION %s | %s work\n%s\n" % (COUNT[0], ws, session, session, body)
        return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env).stdout.decode("utf-8", "replace")

    run(wb, "beta", "@LIST_DIR /")
    sent = run(wa, "alpha", "@MESSAGE b:beta | is the schema ready")
    m = re.search(r"PM-\d+", sent)
    ok1 = bool(m) and "timed out" in sent
    print("%s a message to another folder makes its sender wait" % ("PASS" if ok1 else "FAIL"))
    if not ok1:
        print("    ..." + sent[-1000:].replace("\n", "\n    "))
        sys.exit(1)
    run(wb, "beta", "@MESSAGE a:alpha | re %s yes it is" % m.group(0))
    after = run(wa, "alpha", "@LIST_DIR /")
    ok2 = "answered while away" in after
    print("%s a reply from the other folder releases the wait" % ("PASS" if ok2 else "FAIL"))
    if not ok2:
        print("    ..." + after[-1000:].replace("\n", "\n    "))
    sys.exit(0 if ok2 else 1)


if __name__ == "__main__":
    main()
