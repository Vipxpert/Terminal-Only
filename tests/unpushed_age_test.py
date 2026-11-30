# /llm_harness/tests/unpushed_age_test.py
"""Unpushed-footer test: a commit dated days ago that is not pushed makes the footer print an UNPUSHED line, and a fresh unpushed commit prints none. Runs in temp repos with a local bare remote, against the given harness."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV.update(GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@t", GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@t", LLM_HARNESS_FETCH="off")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def git(ws, *args, date=None):
    env = dict(ENV)
    if date:
        env["GIT_COMMITTER_DATE"] = env["GIT_AUTHOR_DATE"] = date
    subprocess.run(["git"] + list(args), cwd=ws, env=env, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def repo(base_date):
    ws = tempfile.mkdtemp(prefix="harness-unpushed-")
    bare = tempfile.mkdtemp(prefix="harness-unpushed-bare-")
    git(bare, "init", "-q", "--bare")
    git(ws, "init", "-q", "-b", "main")
    open(os.path.join(ws, "a.txt"), "w").write("a")
    git(ws, "add", "a.txt")
    git(ws, "commit", "-q", "-m", "first", date=base_date)
    git(ws, "remote", "add", "origin", bare)
    git(ws, "push", "-q", "-u", "origin", "main")
    return ws


def footer(ws):
    text = "@SCRIPT [P: unpushed test]\n@WORKSPACE %s\n@SESSION a | a work\n@LIST_DIR /\n" % ws
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180, env=ENV).stdout.decode("utf-8", "replace")


def main():
    ws = repo("2026-11-20T10:00:00")
    open(os.path.join(ws, "b.txt"), "w").write("b")
    git(ws, "add", "b.txt")
    git(ws, "commit", "-q", "-m", "old unpushed", date="2026-11-20T11:00:00")
    out = footer(ws)
    check("a commit dated days ago and not pushed makes the footer print an UNPUSHED line", "=== UNPUSHED" in out, out)
    ws2 = repo("2026-11-20T10:00:00")
    open(os.path.join(ws2, "c.txt"), "w").write("c")
    git(ws2, "add", "c.txt")
    git(ws2, "commit", "-q", "-m", "fresh unpushed")
    out = footer(ws2)
    check("a fresh unpushed commit prints no UNPUSHED line", "=== UNPUSHED" not in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
