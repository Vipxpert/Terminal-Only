# /llm_harness/tests/attach_edit_test.py
"""Attached-edit test: an edit that names an attached folder is refused with its own message (inspect: read-only, unknown: not attached, normal: not built yet), and the folder stays unchanged. The folder list is written into a temp dir."""
import json, os, subprocess, sys, tempfile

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
    ws = tempfile.mkdtemp(prefix="harness-atted-ws-")
    ins = tempfile.mkdtemp(prefix="harness-atted-ins-")
    nor = tempfile.mkdtemp(prefix="harness-atted-nor-")
    peers = tempfile.mkdtemp(prefix="harness-atted-peers-")
    for d in (ins, nor):
        with open(os.path.join(d, "a.txt"), "w", encoding="utf-8") as f:
            f.write("one\ntwo\n")
    with open(os.path.join(peers, "folders.json"), "w", encoding="utf-8") as f:
        json.dump({"folders": {"ins": {"path": ins, "mode": "inspect"}, "nor": {"path": nor, "mode": "normal"}}}, f)
    env = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
    env.update(LLM_HARNESS_PEER_DIR=peers, LLM_HARNESS_FETCH="off")

    def run(body):
        COUNT[0] += 1
        text = "@SCRIPT [P: attached edit test %d]\n@WORKSPACE %s\n@SESSION a | a work\n%s\n" % (COUNT[0], ws, body)
        return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env).stdout.decode("utf-8", "replace")

    hunk = "@FILE %s:: /a.txt\n@HUNK TOP | edit\n=== OLD ===\none\n=== NEW ===\nchanged\n=== END ==="
    before = snapshot(ins)
    out = run(hunk % "ins")
    check("an edit to an inspect folder is refused as read-only and the folder is unchanged", "is attached as inspect: it is read-only" in out and snapshot(ins) == before, out)
    out = run(hunk % "nowhere")
    check("an edit naming an unknown folder is refused as not attached", "no attached folder named 'nowhere'" in out, out)
    before = snapshot(nor)
    out = run("@NEW_FILE nor:: /b.txt\nx\n@END_NEW_FILE")
    check("an edit to a normal folder is refused without a scope claim and the folder is unchanged", "with @SCOPE <aim>" in out and snapshot(nor) == before, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
