# /llm_harness/tests/attach_test.py
"""Attach test: @ATTACH list shows none attached; a registration without a terminal records nothing; auto-shell refuses it. The folder list is kept in a temp dir through LLM_HARNESS_PEER_DIR, so the real one is untouched."""
import json, os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def main():
    ws = tempfile.mkdtemp(prefix="harness-attach-ws-")
    src = tempfile.mkdtemp(prefix="harness-attach-src-")
    peers = tempfile.mkdtemp(prefix="harness-attach-peers-")
    base = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
    base.update(LLM_HARNESS_PEER_DIR=peers, LLM_HARNESS_FETCH="off")

    def run(line, extra=None):
        COUNT[0] += 1
        text = "@SCRIPT [P: attach test %d]\n@WORKSPACE %s\n@SESSION a | a work\n%s\n" % (COUNT[0], ws, line)
        env = dict(base, **(extra or {}))
        return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env).stdout.decode("utf-8", "replace")

    out = run("@ATTACH list")
    check("@ATTACH list shows none attached", "[ATTACH] none attached" in out, out)
    out = run("@ATTACH source inspect %s" % src)
    fp = os.path.join(peers, "folders.json")
    recorded = os.path.isfile(fp) and "source" in open(fp, encoding="utf-8").read()
    check("a registration without a terminal records nothing", "[ATTACH NOT CHANGED]" in out and not recorded, out)
    out = run("@ATTACH source inspect %s" % src, {"LLM_HARNESS_AGENT": "1"})
    check("auto-shell refuses @ATTACH", "[ATTACH REFUSED]" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
