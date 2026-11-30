# /llm_harness/tests/attached_undo_test.py
"""Attached-undo test: a claimed edit in a normal attached folder is undone with '@UNDO <n> | name::' and the file is back to its original text, the folder holds only that file afterwards, and an unknown folder name is refused. The folder list is written into a temp dir."""
import json, os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def main():
    ws = tempfile.mkdtemp(prefix="harness-attundo-ws-")
    nor = tempfile.mkdtemp(prefix="harness-attundo-nor-")
    peers = tempfile.mkdtemp(prefix="harness-attundo-peers-")
    with open(os.path.join(nor, "a.txt"), "w", encoding="utf-8") as f:
        f.write("one\ntwo\n")
    with open(os.path.join(peers, "folders.json"), "w", encoding="utf-8") as f:
        json.dump({"folders": {"nor": {"path": nor, "mode": "normal"}}}, f)
    env = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
    env.update(LLM_HARNESS_PEER_DIR=peers, LLM_HARNESS_FETCH="off")

    def run(num, body):
        text = "@SCRIPT [P: attached undo test %d]\n@WORKSPACE %s\n@SESSION a | a work\n%s\n" % (num, ws, body)
        return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env).stdout.decode("utf-8", "replace")

    run(1, "@SCOPE s | nor::/a.txt")
    run(2, "@FILE nor:: /a.txt\n@HUNK TOP | edit\n=== OLD ===\none\n=== NEW ===\nchanged\n=== END ===")
    edited = open(os.path.join(nor, "a.txt"), encoding="utf-8").read()
    out = run(3, "@UNDO 2 | nor::")
    content = open(os.path.join(nor, "a.txt"), encoding="utf-8").read()
    check("the edit was applied and '@UNDO 2 | nor::' restores the original text", "changed" in edited and content == "one\ntwo\n", (edited, content, out))
    check("the folder holds only the original file after the undo", sorted(os.listdir(nor)) == ["a.txt"], os.listdir(nor))
    out = run(4, "@UNDO 2 | nowhere::")
    check("an unknown folder name is refused", "no attached folder named 'nowhere'" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
