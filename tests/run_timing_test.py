# /llm_harness/tests/run_timing_test.py
"""Antigravity trial 2026-12-13: a worker's harness runs printed RUN TIME 12-16 s while agy reported 45-60 s per command. A swarm worker's run (or any run with LLM_HARNESS_TIMING=1) logs where its time went: Python's start, before the run, the run, the footer, after it."""
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="run-timing-home-")
sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402

RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-600:])


ws = tempfile.mkdtemp(prefix="run-timing-ws-")
subprocess.run(["git", "init", "-q"], cwd=ws, check=True)
hh.enter_workspace(ws)
os.environ.pop("LLM_HARNESS_TIMING", None)
os.environ.pop("LLM_HARNESS_SWARM_WORKER", None)
marks = {"process": 100.0, "import": 100.5, "run": 101.0, "id": "P-7", "footer": 113.5, "footer_done": 143.5}
check("an ordinary run logs nothing", hh.run_timing_log(marks, now=144.0) is None)
os.environ["LLM_HARNESS_SWARM_WORKER"] = "lead/w9"
line = hh.run_timing_log(marks, now=144.0)
check("a worker's run gives each phase its time", line and "P-7: python start 0.5s, before the run 0.5s, run 12.5s, footer 30.0s, after it 0.5s, total 44.0s" in line, line)
path = os.path.join(hh.SHARED_DIR, "swarm", "w9.timing.log")
check("and appends it to <shared>/swarm/<worker>.timing.log", os.path.isfile(path) and open(path).read() == line, path)
import cProfile
import time as _t
prof = cProfile.Profile()
prof.enable()
_t.sleep(0.2)
prof.disable()
text = hh.footer_profile_text(prof)
check("a footer profile names the outside calls it waited on", "sleep" in text and "s " in text, text)
hh.run_timing_log(dict(marks, footer_profile=text), now=144.0)
check("and a slow footer's profile follows its line in the log", open(path).read().endswith(text), open(path).read())
before = open(path).read()
hh.run_timing_log(dict(marks, footer_profile=text, git_times=[(0.1, "rev-parse HEAD", 0), (6.2, "status --porcelain -uall", 0), (1.5, "rev-list --count x", 128)]), now=144.0)
added = open(path).read()[len(before):]
check("a slow footer's line names its slowest git calls, slowest first, leaving out quick ones", added.endswith("    git   6.2s (exit 0)  git status --porcelain -uall\n    git   1.5s (exit 128)  git rev-list --count x\n"), added)
os.environ.pop("LLM_HARNESS_SWARM_WORKER")
env = dict(os.environ, LLM_HARNESS_TIMING="1")
subprocess.run([sys.executable, HARNESS], input="@WORKSPACE %s\n@SESSION t1 | timing\n@LIST_DIR /\n" % ws, env=env, capture_output=True, text=True, timeout=120)
home_log = os.path.join(os.environ["LLM_HARNESS_HOME"], "timing.log")
text = open(home_log).read() if os.path.isfile(home_log) else ""
check("a real run with LLM_HARNESS_TIMING=1 logs its phases in the harness's home", "S-" in text and "footer" in text and "total" in text, text)
print("run timing: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
