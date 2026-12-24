# /llm_harness/tests/attach_edit_normal_test.py
"""Normal attached-folder edit test: a claimed @HUNK in a normal attached folder is applied, nothing but the edited file is created in the folder (the undo journal is kept outside it), and an unclaimed file and a path that leaves the folder are refused. The folder list is written into a temp dir."""
import glob, json, os, subprocess, sys, tempfile

_REPO_HARNESS = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "harness.py")
HARNESS = sys.argv[1] if len(sys.argv) > 1 else (_REPO_HARNESS if os.path.isfile(_REPO_HARNESS) else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def main():
    ws = tempfile.mkdtemp(prefix="harness-attnor-ws-")
    # Comment (constraint): the folder sits in a parent of its own, since this suite checks that ../x.txt was not written and run_write_guard_test.py leaves an x.txt in the shared temp folder
    nor = os.path.join(tempfile.mkdtemp(prefix="harness-attnor-nor-"), "nor")
    os.mkdir(nor)
    peers = tempfile.mkdtemp(prefix="harness-attnor-peers-")
    with open(os.path.join(nor, "a.txt"), "w", encoding="utf-8") as f:
        f.write("one\ntwo\n")
    with open(os.path.join(peers, "folders.json"), "w", encoding="utf-8") as f:
        json.dump({"folders": {"nor": {"path": nor, "mode": "normal"}}}, f)
    env = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
    env.update(LLM_HARNESS_PEER_DIR=peers, LLM_HARNESS_FETCH="off")

    def run(body):
        COUNT[0] += 1
        text = "@SCRIPT [P: attached normal test %d]\n@WORKSPACE %s\n@SESSION a | a work\n%s\n" % (COUNT[0], ws, body)
        return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env).stdout.decode("utf-8", "replace")

    run("@SCOPE s | nor::/a.txt")
    out = run("@FILE nor:: /a.txt\n@HUNK TOP | edit\n=== OLD ===\none\n=== NEW ===\nchanged\n=== END ===")
    content = open(os.path.join(nor, "a.txt"), encoding="utf-8").read()
    check("a claimed edit in a normal attached folder is applied", "changed" in content and "one" not in content, out)
    journal = glob.glob(os.path.join(peers, "inspect", "**", "history", "*.json"), recursive=True)
    check("nothing but the edited file is in the folder and the undo journal is kept outside it", sorted(os.listdir(nor)) == ["a.txt"] and bool(journal), (os.listdir(nor), journal))
    out = run("@NEW_FILE nor:: /c.txt\nx\n@END_NEW_FILE\n@NEW_FILE nor:: /../x.txt\nx\n@END_NEW_FILE")
    check("an unclaimed file and a path that leaves the folder are refused", not os.path.exists(os.path.join(nor, "c.txt")) and not os.path.exists(os.path.join(os.path.dirname(nor), "x.txt")) and "with @SCOPE <aim>" in out and "leaves the attached folder" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
