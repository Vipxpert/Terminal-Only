# /llm_harness/tests/wait_reply_match_test.py
"""Reply-match test: one open wait on a recipient is answered by a plain message from it, two open waits are not (the id is required), and BREAK tells the awaited session. Temp folders, against the given harness."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
BASE = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_WAIT_BREAK_CMD")}
BASE["LLM_HARNESS_FETCH"] = "off"
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def run(ws, session, body, extra=None):
    COUNT[0] += 1
    text = "@SCRIPT [P: reply match %d]\n@WORKSPACE %s\n@SESSION %s | %s work\n%s\n" % (COUNT[0], ws, session, session, body)
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=dict(BASE, **(extra or {}))).stdout.decode("utf-8", "replace")


def main():
    ws = tempfile.mkdtemp(prefix="harness-rm1-")
    run(ws, "beta", "@LIST_DIR /")
    run(ws, "alpha", "@MESSAGE beta | is the schema ready | wait reply 1s")
    run(ws, "beta", "@MESSAGE alpha | all fine | wait none")
    out = run(ws, "alpha", "@LIST_DIR /")
    check("a plain message from the recipient answers the only open question", "satisfied while away" in out, out)
    ws = tempfile.mkdtemp(prefix="harness-rm2-")
    run(ws, "beta", "@LIST_DIR /")
    run(ws, "alpha", "@MESSAGE beta | first question | wait reply 1s\n@MESSAGE beta | second question | wait reply 1s")
    run(ws, "beta", "@MESSAGE alpha | unrelated news | wait none")
    out = run(ws, "alpha", "@LIST_DIR /")
    check("with two open questions a plain message does not answer either", "[WAIT_LOCKED]" in out and "satisfied while away" not in out, out)
    ws = tempfile.mkdtemp(prefix="harness-rm3-")
    run(ws, "beta", "@LIST_DIR /")
    run(ws, "alpha", "@MESSAGE beta | please review | wait reply 1s")
    out = run(ws, "alpha", "@LIST_DIR /", {"LLM_HARNESS_WAIT_BREAK_CMD": "BREAK"})
    seen = run(ws, "beta", "@LIST_DIR /")
    check("BREAK tells the awaited session that the user stopped the wait", "[WAIT_BROKEN]" in out and "stopped my wait" in seen, out + seen)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
