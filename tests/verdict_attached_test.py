# /llm_harness/tests/verdict_attached_test.py
"""Verdict-attached test: @VERDICT name::/file records a verdict on a file in a folder attached with @ATTACH (the folder is only read), and a later change to that file marks it STALE in @VERDICTS stale. Two temp folders and a temp attach list, against the given harness."""
import json, os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
COUNT = [0]


def main():
    ws, other, peers = (tempfile.mkdtemp(prefix="harness-va-%s-" % n) for n in ("w", "o", "p"))
    os.makedirs(os.path.join(other, "docs"))
    contract = os.path.join(other, "docs", "api.md")
    with open(contract, "w", encoding="utf-8") as f:
        f.write("fields: id, name\n")
    with open(os.path.join(peers, "folders.json"), "w", encoding="utf-8") as f:
        json.dump({"folders": {"prod": {"path": other, "mode": "inspect"}}}, f)
    env = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
    env.update(LLM_HARNESS_PEER_DIR=peers, LLM_HARNESS_FETCH="off")

    def run(body):
        COUNT[0] += 1
        text = "@SCRIPT [P: verdict attached %d]\n@WORKSPACE %s\n@SESSION consumer | consumer work\n%s\n" % (COUNT[0], ws, body)
        return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=env).stdout.decode("utf-8", "replace")

    first = run("@VERDICT prod::/docs/api.md | accepted | v1")
    a = "accepted" in first and "REFUSED" not in first
    print("%s a verdict on a file in an attached folder is recorded" % ("PASS" if a else "FAIL"))
    if not a:
        print("    ..." + first[-1000:].replace("\n", "\n    "))
    with open(contract, "w", encoding="utf-8") as f:
        f.write("fields: id, name, email\n")
    second = run("@VERDICTS stale")
    b = "STALE VERDICT" in second
    print("%s changing that file marks the verdict stale" % ("PASS" if b else "FAIL"))
    if not b:
        print("    ..." + second[-1000:].replace("\n", "\n    "))
    sys.exit(0 if (a and b) else 1)


if __name__ == "__main__":
    main()
