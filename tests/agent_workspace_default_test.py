# /llm_harness/tests/agent_workspace_default_test.py
"""Default workspace test for llm_harness: an auto-shell chat's script with no @WORKSPACE line runs in the project the chat runs in (also from a subfolder of it), while the same script at the user's terminal is still refused."""
import os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-wsdefault-home-"))
RESULTS = []
USER = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID")}
AGENT = dict(USER, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1")


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def main():
    tw = tempfile.mkdtemp(prefix="harness-wsdefault-")
    subprocess.run(["git", "init", "-q"], cwd=tw)
    os.makedirs(os.path.join(tw, "sub"))
    with open(os.path.join(tw, "a.txt"), "w") as f:
        f.write("zz_marker\n")

    def run(env, cwd):
        script = "@SCRIPT [P: look]\n@SESSION alpha | alpha\n@GREP zz_marker\n"
        p = subprocess.run([sys.executable, HARNESS], input=script.encode("utf-8"), cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env)
        return p.stdout.decode("utf-8", "replace").replace("\r", "")

    out = run(AGENT, tw)
    check("a chat's script with no @WORKSPACE runs in the project it runs in", "[REFUSED]" not in out and "/a.txt" in out, out)
    check("an untrusted chat gets the ready --trust command for its session up front", "=== NOT TRUSTED" in out and "--trust alpha" in out, out)
    out = run(AGENT, os.path.join(tw, "sub"))
    check("from a subfolder it finds the project above", "[REFUSED]" not in out and "/a.txt" in out, out)
    out = run(USER, tw)
    check("at the user's terminal the line is still required", "missing '@WORKSPACE" in out, out)
    print("\n%d passed, %d failed" % (RESULTS.count(True), RESULTS.count(False)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
