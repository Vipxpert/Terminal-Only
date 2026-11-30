# /llm_harness/tests/wait_poll_test.py
"""Wait-poll test: a session locked in a reply wait keeps waiting by itself and continues when the other session replies, without any key being pressed. Temp folder, against the given harness."""
import os, re, subprocess, sys, tempfile, time

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
BASE = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
BASE["LLM_HARNESS_FETCH"] = "off"
COUNT = [0]


def script(ws, session, body):
    COUNT[0] += 1
    return "@SCRIPT [P: wait poll %d]\n@WORKSPACE %s\n@SESSION %s | %s work\n%s\n" % (COUNT[0], ws, session, session, body)


def run(ws, session, body, extra=None):
    env = dict(BASE, **(extra or {}))
    return subprocess.run([sys.executable, HARNESS], input=script(ws, session, body).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env).stdout.decode("utf-8", "replace")


def main():
    ws = tempfile.mkdtemp(prefix="harness-poll-")
    run(ws, "beta", "@LIST_DIR /")
    sent = run(ws, "alpha", "@MESSAGE beta | is it ready? | wait reply", {"LLM_HARNESS_AUTO_WAIT_SECS": "1"})
    m = re.search(r"M-\d+", sent)
    if not m:
        print("FAIL could not find the message id\n    ..." + sent[-800:])
        sys.exit(1)
    mid = m.group(0)
    t0 = time.time()
    p = subprocess.Popen([sys.executable, HARNESS], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=dict(BASE, LLM_HARNESS_WAIT_POLL="40"))
    p.stdin.write(script(ws, "alpha", "@LIST_DIR /").encode("utf-8"))
    p.stdin.close()
    time.sleep(3)
    run(ws, "beta", "@MESSAGE alpha | re %s yes it is ready" % mid)
    try:
        out = p.stdout.read().decode("utf-8", "replace")
        p.wait(timeout=40)
    except Exception:
        p.kill()
        out = ""
    ok = "satisfied while away" in out and time.time() - t0 < 35
    print("%s a locked session keeps waiting by itself and continues when the reply arrives" % ("PASS" if ok else "FAIL"))
    if not ok:
        print("    ..." + out[-1200:].replace("\n", "\n    "))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
