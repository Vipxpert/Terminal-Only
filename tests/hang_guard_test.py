# /llm_harness/tests/hang_guard_test.py
"""2026-12-19: a terminal run in another project stood still after its footer's CAMPAIGN line with nothing saying where. run_capped stops a command and the children it started at its limit (git's network calls use it), a terminal run still going after a while names where it waits, and a campaign legend written after a description keeps its own words. Imports the given harness."""
import io
import json
import os
import subprocess
import sys
import tempfile
import time

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="hang-guard-home-")
sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402

g = hh.run_git.__globals__
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-900:])


# a command whose child keeps the output open long after the limit
pidfile = os.path.join(tempfile.mkdtemp(prefix="hang-guard-"), "child.pid")
child = "import os,time; open(%r,'w').write(str(os.getpid())); time.sleep(60)" % pidfile
parent = "import subprocess,sys,time; subprocess.Popen([sys.executable,'-c',%r]); print('started', flush=True); time.sleep(60)" % child
t0 = time.time()
rc, out, err = g["run_capped"]([sys.executable, "-c", parent], 2)
took = time.time() - t0
check("run_capped stops at its limit although a child holds the output", rc is None and took < 15, "rc=%r took=%.1fs" % (rc, took))
check("what the command printed before the limit is kept", "started" in out, out)
time.sleep(0.5)
# a sandbox whose first process does not reap orphans keeps the killed child as a zombie, which is stopped
cpid = open(pidfile).read().strip()
try:
    gone = open("/proc/%s/stat" % cpid).read().split(")")[-1].split()[0] in ("Z", "X")
except OSError:
    gone = True
check("the child it started is stopped too", gone)
rc, out, err = g["run_capped"]([sys.executable, "-c", "import sys; print('ok'); sys.stderr.write('warn'); sys.exit(3)"], 10)
check("a command that ends in time gives its exit code, output and errors", (rc, out.strip(), err.strip()) == (3, "ok", "warn"), (rc, out, err))

# the hang note, as a terminal would see it
check("no hang note when the output is not a terminal", g["start_hang_watch"](1) is None)
real_isatty, real_err = g["os"].isatty, sys.__stderr__
g["os"].isatty = lambda fd: True
sys.__stderr__ = io.StringIO()
try:
    g["start_hang_watch"](1)
    time.sleep(2)
    note = sys.__stderr__.getvalue()
finally:
    g["os"].isatty, sys.__stderr__ = real_isatty, real_err
check("a terminal run still going says once where it waits", "[STILL RUNNING after 1s] the harness is waiting in" in note and "<module>" in note, note)

# campaign legends
old = {"legend": {"Port harness.py to Rust | ported": "fully ported", "partial": "logged gaps"}}
check("an older legend's words are read without its description", sorted(g["legend_words"](old)) == ["partial", "ported"] and g["campaign_about"](old) == "Port harness.py to Rust", (g["legend_words"](old), g["campaign_about"](old)))
ws = tempfile.mkdtemp(prefix="hang-guard-ws-")
subprocess.run(["git", "init", "-q", ws], check=True)
g["enter_workspace"](ws)
g["apply_campaigns"]({"campaigns": [("CAMPAIGN", "demo | Port it | ported = done; partial = some")]})
camp = json.load(open(g["verdicts_path"]()))["campaigns"]["demo"]
check("@CAMPAIGN with a description stores the words apart from it", sorted(camp["legend"]) == ["partial", "ported"] and camp["about"] == "Port it", camp)
print("hang guard: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
