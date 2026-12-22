# /llm_harness/tests/attach_read_test.py
"""Attached-read test: @GREP and @PROBE with 'name::' read an attached folder and leave it byte for byte unchanged (no .git or .llm_harness created, same sizes and times), and an unknown name is refused. The folder list is written directly into a temp dir (the terminal answer cannot be given in a test)."""
import json, os, subprocess, sys, tempfile
from harness_source import NEW_DIR, OLD_DIR

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def snapshot(root):
    snap = {}
    for r, dirs, files in os.walk(root):
        for n in dirs + files:
            p = os.path.join(r, n)
            st = os.stat(p)
            snap[os.path.relpath(p, root)] = (st.st_size, st.st_mtime_ns)
    return snap


def main():
    ws = tempfile.mkdtemp(prefix="harness-attread-ws-")
    src = tempfile.mkdtemp(prefix="harness-attread-src-")
    peers = tempfile.mkdtemp(prefix="harness-attread-peers-")
    with open(os.path.join(src, "a.py"), "w", encoding="utf-8") as f:
        f.write("line one\nthe needle is here\nline three\n")
    with open(os.path.join(peers, "folders.json"), "w", encoding="utf-8") as f:
        json.dump({"folders": {"src": {"path": src, "mode": "inspect"}}}, f)
    env = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
    env.update(LLM_HARNESS_PEER_DIR=peers, LLM_HARNESS_FETCH="off")

    def run(line):
        COUNT[0] += 1
        text = "@SCRIPT [P: attached read test %d]\n@WORKSPACE %s\n@SESSION a | a work\n%s\n" % (COUNT[0], ws, line)
        return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env).stdout.decode("utf-8", "replace")

    before = snapshot(src)
    out = run("@GREP src:: needle")
    check("@GREP in an attached folder finds the match and leaves the folder unchanged", "a.py:2" in out and snapshot(src) == before, (out, snapshot(src)))
    out = run("@PROBE src:: /a.py | Lines | 1-3")
    check("@PROBE in an attached folder prints the lines and leaves the folder unchanged", "the needle is here" in out and snapshot(src) == before and not os.path.exists(os.path.join(src, ".git")) and not any(os.path.exists(os.path.join(src, n)) for n in (OLD_DIR, NEW_DIR)), (out, snapshot(src)))
    out = run("@GREP nowhere:: needle")
    check("an unknown folder name is refused", "[ATTACH REFUSED] no attached folder named 'nowhere'" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
