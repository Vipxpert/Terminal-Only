# /llm_harness/tests/user_run_record_test.py
"""User-run record test for llm_harness: what the user runs at their own terminal (--trust, their own script) shows once in the chat's next footer, so they need not paste it; a second run of the chat does not repeat it, another chat sees it once too, and the chat's own runs are never recorded."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-userrun-home-"))
RESULTS = []
USER = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID")}
AGENT = dict(USER, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1")
OTHER = dict(USER, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h2")
MARK = "=== THE USER RAN AT THEIR TERMINAL"


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def main():
    tw = tempfile.mkdtemp(prefix="harness-userrun-")
    git = lambda *a: subprocess.run(["git"] + list(a), cwd=tw, stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout.decode("utf-8", "replace")
    git("init", "-q")
    git("config", "user.email", "t@example.com")
    git("config", "user.name", "t")
    with open(os.path.join(tw, "a.txt"), "w") as f:
        f.write("line 0\n")
    git("add", "-A")
    git("commit", "-qm", "init")
    n = [0]

    def run(env, body, session="alpha"):
        n[0] += 1
        script = "@SCRIPT [P: run %d]\n@WORKSPACE %s\n@SESSION %s | %s\n%s\n" % (n[0], tw, session, session, body)
        p = subprocess.run([sys.executable, HARNESS], input=script.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env)
        return p.stdout.decode("utf-8", "replace").replace("\r", "")

    out = run(AGENT, "@GREP line")
    check("the chat's own run is not shown back to it", MARK not in out, out)
    p = subprocess.run([sys.executable, HARNESS, "--workspace", tw, "--trust", "alpha", "--no-sandbox"], input=b"", stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=USER)
    trust_out = p.stdout.decode("utf-8", "replace")
    out = run(AGENT, "@GREP line")
    check("the chat's next footer shows the user's --trust run and its output", MARK in out and "--trust alpha" in out and "TRUST for" in out, trust_out + "\n----\n" + out)
    out = run(AGENT, "@GREP line")
    check("it is shown only once to that chat", MARK not in out, out)
    out = run(OTHER, "@GREP line", session="beta")
    check("another chat in the project sees it once too", MARK in out and "TRUST for" in out, out)
    run(USER, "@GREP zzz_user_marker", session="alpha")
    out = run(AGENT, "@GREP line")
    check("the user's own script shows too, without its footer", MARK in out and "zzz_user_marker" in out and out.count("=== THIS SESSION") == 1, out)
    p = subprocess.run([sys.executable, HARNESS, "--workspace", tw, "--tell", "alpha", "zzz please use tabs"], input=b"", stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=USER)
    told = p.stdout.decode("utf-8", "replace")
    out = run(OTHER, "@GREP line", session="beta")
    check("a message to one session does not reach another session's chat", "zzz please use tabs" not in out, told + "\n----\n" + out)
    out = run(AGENT, "@GREP line")
    check("a message the user tells from the terminal shows in that session's next footer, not as a run", "=== THE USER SAYS" in out and "zzz please use tabs" in out and MARK not in out, told + "\n----\n" + out)
    out = run(AGENT, "@GREP line")
    check("the message is shown only once to that chat", "zzz please use tabs" not in out, out)
    print("\n%d passed, %d failed" % (RESULTS.count(True), RESULTS.count(False)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
