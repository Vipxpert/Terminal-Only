# /llm_harness/tests/unfinished_sessions_test.py
"""Unfinished sessions test for llm_harness: --unfinished (menu 10) lists the sessions in the middle of something, holding files or with changes not committed, and where to continue them; a session that only read is not listed, and once the work is committed and the scope released the list is empty."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-unfinished-home-"))
RESULTS = []
USER = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID")}


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def main():
    tw = tempfile.mkdtemp(prefix="harness-unfinished-")
    git = lambda *a: subprocess.run(["git"] + list(a), cwd=tw, stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout.decode("utf-8", "replace")
    git("init", "-q")
    git("config", "user.email", "t@example.com")
    git("config", "user.name", "t")
    with open(os.path.join(tw, "a.txt"), "w") as f:
        f.write("line 0\n")
    git("add", "-A")
    git("commit", "-qm", "init")
    n = [0]

    def run(body, session):
        n[0] += 1
        script = "@SCRIPT [P: run %d]\n@WORKSPACE %s\n@SESSION %s | %s work\n%s\n" % (n[0], tw, session, session, body)
        p = subprocess.run([sys.executable, HARNESS], input=script.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=USER)
        return p.stdout.decode("utf-8", "replace").replace("\r", "")

    def unfinished():
        p = subprocess.run([sys.executable, HARNESS, "--workspace", tw, "--unfinished"], input=b"", stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=USER)
        return p.stdout.decode("utf-8", "replace").replace("\r", "")

    run("@GREP line", "reader")
    edit = run("@SCOPE b work | b.txt\n@NEW_FILE /b.txt\nzzz\n@END_NEW_FILE", "writer")
    out = unfinished()
    check("a session holding files with changes not committed is listed", "writer" in out and "holds files" in out and "/b.txt" in out, edit + "\n----\n" + out)
    check("a session that only read is not listed", "reader" not in out, out)
    done = run("@GIT_COMMIT feat: b\n/b.txt\n@END_GIT_COMMIT\n@SCOPE_END", "writer")
    out = unfinished()
    check("once committed and released, nothing is listed", "no session is in the middle of something" in out, done + "\n----\n" + out)
    print("\n%d passed, %d failed" % (RESULTS.count(True), RESULTS.count(False)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
