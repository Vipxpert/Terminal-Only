# /llm_harness/tests/wait_early_reply_test.py
"""Early-reply test: a plain @WAIT_MSG on a message that was already answered ends at once instead of waiting out its limit. Temp folder, against the given harness."""
import os, re, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
BASE = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
BASE["LLM_HARNESS_FETCH"] = "off"
COUNT = [0]


def run(ws, session, body, extra=None):
    COUNT[0] += 1
    text = "@SCRIPT [P: early reply %d]\n@WORKSPACE %s\n@SESSION %s | %s work\n%s\n" % (COUNT[0], ws, session, session, body)
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=dict(BASE, **(extra or {}))).stdout.decode("utf-8", "replace")


def main():
    ws = tempfile.mkdtemp(prefix="harness-early-")
    run(ws, "beta", "@LIST_DIR /")
    sent = run(ws, "alpha", "@MESSAGE beta | status update", {"LLM_HARNESS_AUTO_WAIT_SECS": "1"})
    m = re.search(r"M-\d+", sent)
    if not m:
        print("FAIL could not find the message id\n    ..." + sent[-800:])
        sys.exit(1)
    mid = m.group(0)
    run(ws, "beta", "@MESSAGE alpha | re %s noted" % mid)
    out = run(ws, "alpha", "@WAIT_MSG %s | done | 4" % mid)
    ok = ("reached" in out or "satisfied while away" in out) and "timed out" not in out
    print("%s a plain wait on an already answered message ends at once" % ("PASS" if ok else "FAIL"))
    if not ok:
        print("    ..." + out[-1200:].replace("\n", "\n    "))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
