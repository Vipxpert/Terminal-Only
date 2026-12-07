# /llm_harness/tests/session_end_unread_test.py
"""Unread-at-end test for llm_harness: a session that ends (@SESSION_END) while a message to it is still unread sees that message in its last run instead of losing it, and the sender's receipt no longer stays queued."""
import json, os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-endunread-home-"))
RESULTS = []
USER = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID")}
USER["LLM_HARNESS_NO_PROMPT"] = "1"


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def main():
    tw = tempfile.mkdtemp(prefix="harness-endunread-")
    with open(os.path.join(tw, "a.txt"), "w") as f:
        f.write("line 0\n")
    n = [0]

    def run(body, session):
        n[0] += 1
        script = "@SCRIPT [P: run %d]\n@WORKSPACE %s\n@SESSION %s | %s work\n%s\n" % (n[0], tw, session, session, body)
        p = subprocess.run([sys.executable, HARNESS], input=script.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=USER)
        return p.stdout.decode("utf-8", "replace").replace("\r", "")

    run("@GREP line", "beta")
    sent = run("@MESSAGE beta | zz please check the parser first | wait none", "alpha")
    out = run("@SESSION_END", "beta")
    check("the ending session sees the message it never read", "zz please check the parser first" in out, sent + "\n----\n" + out)
    store = {}
    for root, _, files in os.walk(tw):
        if "messages.json" in files:
            store = json.load(open(os.path.join(root, "messages.json")))
    states = [((m.get("receipts") or {}).get("beta") or {}).get("state") for m in store.get("msgs", [])]
    check("the sender's receipt is no longer queued", states and "queued" not in states, json.dumps(store)[-600:])
    print("\n%d passed, %d failed" % (RESULTS.count(True), RESULTS.count(False)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
