# /llm_harness/tests/user_script_scope_test.py
"""User-script scope test for llm_harness: a session's @SCOPE refuses other sessions' edits to its files and a session-less script from a chat, but a script with no @SESSION run at the user's own terminal applies, with a [USER EDIT] note naming the session."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-userscope-home-"))
RESULTS = []
USER = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_NO_PROMPT")}
USER["LLM_HARNESS_FETCH"] = "0"
AGENT = dict(USER, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1")


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def main():
    tw = tempfile.mkdtemp(prefix="harness-userscope-")
    git = lambda *a: subprocess.run(["git"] + list(a), cwd=tw, stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout.decode("utf-8", "replace")
    git("init", "-q")
    git("config", "user.email", "t@example.com")
    git("config", "user.name", "t")
    with open(os.path.join(tw, "a.txt"), "w") as f:
        f.write("line 0\n")
    git("add", "-A")
    git("commit", "-qm", "init")

    def run(head, old, new, env):
        script = "@SCRIPT [C: edit]\n@WORKSPACE %s\n%s@FILE /a.txt\n@HUNK TOP | edit\n=== OLD ===\n%s\n=== NEW ===\n%s\n=== END ===\n" % (tw, head, old, new)
        p = subprocess.run([sys.executable, HARNESS], input=script.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env)
        return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]

    def text():
        with open(os.path.join(tw, "a.txt")) as f:
            return f.read()

    out = run("@SESSION alpha | alpha work\n@SCOPE alpha | a.txt\n", "line 0", "line 1", USER)
    check("session alpha claims a.txt and edits it", "line 1" in text(), out)
    out = run("@SESSION beta | beta work\n", "line 1", "line 2", USER)
    check("another session's edit inside alpha's scope is refused", "inside session alpha's scope" in out and "line 2" not in text(), out)
    out = run("", "line 1", "line 2", AGENT)
    check("a session-less script from a chat is still refused inside alpha's scope", "line 2" not in text(), out)
    out = run("", "line 1", "line 3", USER)
    check("a session-less script at the user's terminal applies inside alpha's scope, with a note", "line 3" in text() and "[USER EDIT] /a.txt is inside session alpha's scope" in out, out)
    print("\n%d passed, %d failed" % (RESULTS.count(True), RESULTS.count(False)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
