# /llm_harness/tests/peer_break_notice_test.py
"""Peer-break test: BREAK on a wait for a session in another project folder tells that session the user stopped the wait. Two temp folders linked through a temp peer list, against the given harness."""
import json, os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
COUNT = [0]


def main():
    wa, wb, peers = (tempfile.mkdtemp(prefix="harness-pb-%s-" % n) for n in ("a", "b", "p"))
    with open(os.path.join(peers, "peers.json"), "w", encoding="utf-8") as f:
        json.dump({"peers": {"a": {"path": wa}, "b": {"path": wb}}}, f)
    env = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_WAIT_BREAK_CMD")}
    env.update(LLM_HARNESS_PEER_DIR=peers, LLM_HARNESS_FETCH="off", LLM_HARNESS_AUTO_WAIT_SECS="1")

    def run(ws, session, body, extra=None):
        COUNT[0] += 1
        text = "@SCRIPT [P: peer break %d]\n@WORKSPACE %s\n@SESSION %s | %s work\n%s\n" % (COUNT[0], ws, session, session, body)
        return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=dict(env, **(extra or {}))).stdout.decode("utf-8", "replace")

    run(wb, "beta", "@LIST_DIR /")
    run(wa, "alpha", "@MESSAGE b:beta | please review")
    broke = run(wa, "alpha", "@LIST_DIR /", {"LLM_HARNESS_WAIT_BREAK_CMD": "BREAK"})
    seen = run(wb, "beta", "@LIST_DIR /")
    ok = "[WAIT_BROKEN]" in broke and "stopped my wait" in seen
    print("%s BREAK on a cross-folder wait tells the awaited session" % ("PASS" if ok else "FAIL"))
    if not ok:
        print("    ..." + (broke + seen)[-1400:].replace("\n", "\n    "))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
