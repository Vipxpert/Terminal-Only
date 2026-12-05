# /llm_harness/tests/commit_order_test.py
"""Commit-order test: a script that commits a path it also creates moves that commit after the edit ([COMMIT MOVED]; commit_moved_test covers a path that already holds a change, which keeps [COMMIT ORDER]), and a script that commits one file while editing another prints no warning. Runs in a temp git folder against the given harness."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def run(ws, n, commit_path, new_path):
    text = "@SCRIPT [P: order test %d]\n@WORKSPACE %s\n@SESSION a | a work\n@SCOPE s | b.txt, c.txt\n@GIT_COMMIT docs: t\n/%s\n@END_GIT_COMMIT\n@NEW_FILE /%s\nx\n@END_NEW_FILE\n" % (n, ws, commit_path, new_path)
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180, env=ENV).stdout.decode("utf-8", "replace")


def main():
    ws = tempfile.mkdtemp(prefix="harness-order-")
    subprocess.run(["git", "init", "-q"], cwd=ws, check=True)
    out = run(ws, 1, "b.txt", "b.txt")
    check("committing a path the same script creates moves the commit after the edit, since it holds nothing yet", "[COMMIT MOVED]" in out and "[COMMIT ORDER]" not in out, out)
    out = run(ws, 2, "b.txt", "c.txt")
    check("committing one file while creating another prints no warning", "[COMMIT ORDER]" not in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
