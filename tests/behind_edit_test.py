# /llm_harness/tests/behind_edit_test.py
"""Behind-edit test: when the upstream has a newer change to a file, an edit to that file is refused and leaves it unchanged, while creating an unrelated file still works. Temp repo with a local bare remote and a second clone, against the given harness."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_FETCH")}
ENV.update(GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@t", GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@t")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def git(cwd, *args):
    subprocess.run(["git"] + list(args), cwd=cwd, env=ENV, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def run(ws, n, body):
    text = "@SCRIPT [P: behind test %d]\n@WORKSPACE %s\n@SESSION a | a work\n@SCOPE s | a.txt, d.txt\n%s\n" % (n, ws, body)
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180, env=ENV).stdout.decode("utf-8", "replace")


def main():
    ws = tempfile.mkdtemp(prefix="harness-behind-")
    bare = tempfile.mkdtemp(prefix="harness-behind-bare-")
    other = tempfile.mkdtemp(prefix="harness-behind-other-")
    git(bare, "init", "-q", "--bare")
    git(ws, "init", "-q", "-b", "main")
    open(os.path.join(ws, "a.txt"), "w").write("a")
    git(ws, "add", "a.txt")
    git(ws, "commit", "-q", "-m", "first")
    git(ws, "remote", "add", "origin", bare)
    git(ws, "push", "-q", "-u", "origin", "main")
    git(other, "clone", "-q", "-b", "main", bare, ".")
    open(os.path.join(other, "a.txt"), "w").write("a changed upstream")
    git(other, "commit", "-q", "-am", "upstream change")
    git(other, "push", "-q", "origin", "main")
    out = run(ws, 1, "@FILE /a.txt\n@HUNK TOP | edit\n--- [OLD CODE] ---\na\n+++ [NEW CODE] +++\naa\n=== [END HUNK] ===")
    check("editing a file GitHub has changed is refused and leaves it unchanged", "GitHub has newer changes to /a.txt" in out and open(os.path.join(ws, "a.txt")).read() == "a", out)
    out = run(ws, 2, "@NEW_FILE /d.txt\nx\n@END_NEW_FILE")
    check("creating an unrelated file still works", os.path.exists(os.path.join(ws, "d.txt")), out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
