# /llm_harness/tests/peer_idle_note_test.py
"""Peer-idle test: a message to a session in another project folder that has no session record there holds no wait, and names the sessions that folder has. Two temp folders and a temp peer list, against the given harness."""
import json, os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
COUNT = [0]


def main():
    wa, wb, peers = (tempfile.mkdtemp(prefix="harness-pi-%s-" % n) for n in ("a", "b", "p"))
    with open(os.path.join(peers, "peers.json"), "w", encoding="utf-8") as f:
        json.dump({"peers": {"a": {"path": wa}, "b": {"path": wb}}}, f)
    env = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_WAIT_BREAK_CMD")}
    env.update(LLM_HARNESS_PEER_DIR=peers, LLM_HARNESS_FETCH="off", LLM_HARNESS_AUTO_WAIT_SECS="1")

    def run(ws, session, body):
        COUNT[0] += 1
        text = "@SCRIPT [P: peer idle %d]\n@WORKSPACE %s\n@SESSION %s | %s work\n%s\n" % (COUNT[0], ws, session, session, body)
        return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env).stdout.decode("utf-8", "replace")

    run(wb, "gamma", "@LIST_DIR /")
    sent = run(wa, "alpha", "@MESSAGE b:beta | are you there")
    out = run(wa, "alpha", "@LIST_DIR /")
    ok = "[SENT]" in sent and "no chat works as beta there" in sent and "Sessions in that project: gamma" in sent and "[WAIT_LOCKED]" not in out
    print("%s a message to a session with no record there holds no wait and names the sessions that folder has" % ("PASS" if ok else "FAIL"))
    if not ok:
        print("    ..." + (sent + out)[-1600:].replace("\n", "\n    "))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
