# /llm_harness/tests/session_end_audience_test.py
"""Session-end audience test for llm_harness: a session a host registered, ended by a script the user runs by hand, still gets the auto-shell standing rules in that run's footer, never the manual-chat manifest format."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
WS = tempfile.mkdtemp(prefix="harness-endaud-")
BASE = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
AGENT = dict(BASE, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1")
RESULTS = []


def run(env, *lines):
    head = ["@SESSION alpha | audience check", "@WORKSPACE " + WS]
    p = subprocess.run([sys.executable, HARNESS], input="\n".join(head + list(lines) + [""]).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + out[-900:].replace("\n", "\n    "))


def main():
    subprocess.run([sys.executable, HARNESS, "--workspace", WS, "--compact", "off"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=BASE)
    run(AGENT, "@GREP nothing")
    out = run(BASE, "@SESSION_END")
    check("the session ends", "session ended" in out, out)
    check("its footer keeps the auto-shell rules, not the manual-chat manifest", "manifest labels" not in out and "You run the harness yourself" in out, out)
    print("test workspace: " + WS)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
