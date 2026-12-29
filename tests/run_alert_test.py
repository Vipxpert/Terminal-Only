# /llm_harness/tests/run_alert_test.py
"""Run alert test: a file that another session changed through the harness while this session's @RUN was going is not blamed on the run, but a file the run changed itself still raises the scope alert. Runs the given harness against a temp workspace."""
import os, subprocess, sys, tempfile, time

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV["LLM_HARNESS_FETCH"] = "off"
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[:1500].replace("\n", "\n    "))


def script(ws, *lines):
    return ("\n".join(["@SCRIPT [P: alert]", "@WORKSPACE " + ws] + list(lines)) + "\n").encode("utf-8")


def run(ws, *lines):
    return subprocess.run([sys.executable, HARNESS], input=script(ws, *lines), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV).stdout.decode("utf-8", "replace").replace("\r", "")


def main():
    ws = tempfile.mkdtemp(prefix="harness-alert-")
    run(ws, "@SESSION b | b work", "@SCOPE b aim | b.txt", "@NEW_FILE /b.txt", "original text from b here", "@END_NEW_FILE")
    out = run(ws, "@SESSION a | a work", '@RUN python -c "open(\'b.txt\', \'w\').write(\'rogue content from a run\')"')
    check("a run that changes a file in another session's scope still raises the alert", "SCOPE ALERT" in out and "/b.txt" in out, out)
    run(ws, "@SESSION c | c work", "@SCOPE c aim | later.txt")
    out = run(ws, "@SESSION a | a work", '@RUN python -c "open(\'later.txt\', \'w\').write(\'made by a run\')"')
    check("a run that makes a file another session claimed before it was there raises the alert", "SCOPE ALERT" in out and "/later.txt created (session c)" in out, out)
    slow = subprocess.Popen([sys.executable, HARNESS], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=ENV)
    slow.stdin.write(script(ws, "@SESSION a | a slow work", '@RUN python -c "import time; time.sleep(6)"'))
    slow.stdin.close()
    time.sleep(2.5)
    run(ws, "@SESSION b | b work", "@TEXT_REPLACE /b.txt", "=== OLD ===", "rogue content from a run", "=== NEW ===", "legitimate change made by b", "=== END ===")
    out = slow.stdout.read().decode("utf-8", "replace").replace("\r", "")
    slow.wait(timeout=60)
    check("another session's own edit during a long run is not blamed on the run", "[exit 0" in out and "SCOPE ALERT" not in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
