# /llm_harness/tests/run_timeout_test.py
"""Run timeout test: when @RUN hits its limit the output says the command was stopped, and the default limit is none in a manual chat and 300s in auto-shell. Runs the given harness against a temp workspace."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV["LLM_HARNESS_FETCH"] = "off"
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[:1500].replace("\n", "\n    "))


def main():
    ws = tempfile.mkdtemp(prefix="harness-timeout-")
    lines = ["@SCRIPT [P: timeout]", "@WORKSPACE " + ws, "@SESSION a | timeout test", '@RUN --timeout 1 python -c "import time; time.sleep(30)"']
    out = subprocess.run([sys.executable, HARNESS], input=("\n".join(lines) + "\n").encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV).stdout.decode("utf-8", "replace").replace("\r", "")
    check("a run past its limit is reported as stopped", "hit the 1s limit set with --timeout and was stopped" in out, out)
    helped = subprocess.run([sys.executable, HARNESS], input=("\n".join(lines[:3] + ["@HELP RUN"]) + "\n").encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV).stdout.decode("utf-8", "replace").replace("\r", "")
    check("the help says a manual chat run has no time limit and auto-shell keeps 300s", "no time limit in a manual chat, 300s in auto-shell" in helped, helped)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
