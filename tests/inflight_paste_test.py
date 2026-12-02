# /llm_harness/tests/inflight_paste_test.py
"""In-flight paste test: an identical script pasted while the first copy is still running is halted instead of run a second time, and once the first has finished the same paste replays its output. Runs the given harness against a temp workspace."""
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


def script(ws):
    return ("\n".join(["@SCRIPT [P: inflight]", "@WORKSPACE " + ws, "@SESSION a | inflight test", '@RUN python -c "import time; time.sleep(6)"']) + "\n").encode("utf-8")


def run(ws):
    return subprocess.run([sys.executable, HARNESS], input=script(ws), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace").replace("\r", "")


def main():
    ws = tempfile.mkdtemp(prefix="harness-inflight-")
    first = subprocess.Popen([sys.executable, HARNESS], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=ENV)
    first.stdin.write(script(ws))
    first.stdin.close()
    time.sleep(2.5)
    began = time.time()
    second = run(ws)
    check("an identical paste while the first run is still going is halted", "DUPLICATE PASTE: STILL RUNNING" in second and "[exit" not in second, second)
    check("the halted paste returned at once", time.time() - began < 5)
    out = first.stdout.read().decode("utf-8", "replace").replace("\r", "")
    first.wait(timeout=60)
    check("the first run finished normally", "[exit 0" in out, out)
    third = run(ws)
    check("after it finished, the same paste replays its output", "[REPLAY]" in third, third)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
