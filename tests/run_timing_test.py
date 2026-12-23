# /llm_harness/tests/run_timing_test.py
"""Antigravity trial 2026-12-13: a worker's harness runs printed RUN TIME 12-16 s while agy reported 45-60 s per command. A swarm worker's run (or any run with LLM_HARNESS_TIMING=1) logs where its time went: Python's start, before the run, the run, the footer, after it. Runs the given program: an ordinary run, a swarm worker's runs (one behind a git that answers 'status' slowly, so its footer is slow) and a run with LLM_HARNESS_TIMING=1, each log read where the program writes it."""
import os
import re
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
BASE = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE", "CODEX_", "OPENCODE")) or k in ("LLM_HARNESS_SELF", "LLM_HARNESS_BIN")}
BASE.update(LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="run-timing-home-"), LLM_SKIP_DOCKER="1", LLM_HARNESS_FETCH="0")
# Comment: both programs log the script's letters without its number ('R:'), which the check takes as it is; the phases are what it judges
LINE = re.compile(r"\bR(?:-\d+)?: python start [\d.]+s, before the run [\d.]+s, run [\d.]+s, footer [\d.]+s, after it [\d.]+s, total [\d.]+s")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-900:])


def run(ws, line, **extra):
    # Comment: the log names the script by the number its title is given; an untitled script has none
    text = "@SCRIPT [R: timing]\n@WORKSPACE %s\n@SESSION t1 | timing\n%s\n" % (ws, line)
    return subprocess.run([sys.executable, HARNESS], input=text, env=dict(BASE, **extra), capture_output=True, text=True, timeout=180).stdout


def logs(*roots):
    """Every timing log under roots: {path: text}."""
    found = {}
    for root in roots:
        for here, _, files in os.walk(root):
            for f in files:
                if f.endswith("timing.log"):
                    found[os.path.join(here, f)] = open(os.path.join(here, f), encoding="utf-8").read()
    return found


ws = tempfile.mkdtemp(prefix="run-timing-ws-")
subprocess.run(["git", "init", "-q", "-b", "main"], cwd=ws, check=True)
subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "init"], cwd=ws, check=True)
home = BASE["LLM_HARNESS_HOME"]
# Comment (constraint): a project with no commit and no work mode skips the footer's git questions, which leaves the footer nothing to be slow on
subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--work-mode", "solo"], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=BASE, timeout=120)
run(ws, "@LIST_DIR /")
check("an ordinary run logs nothing", not logs(ws, home), logs(ws, home))
run(ws, "@LIST_DIR /", LLM_HARNESS_SWARM_WORKER="lead/w9")
worker = {p: t for p, t in logs(ws, home).items() if os.path.basename(p) == "w9.timing.log"}
path, text = next(iter(worker.items()), ("", ""))
check("a worker's run gives each phase its time", LINE.search(text), logs(ws, home))
check("and appends it to <shared>/swarm/<worker>.timing.log", path.replace(os.sep, "/").endswith("/swarm/w9.timing.log") and not path.startswith(home), path)
names = ["a footer profile names the outside calls it waited on", "and a slow footer's profile follows its line in the log", "a slow footer's line names its slowest git calls, slowest first, leaving out quick ones"]
# Comment (constraint): a slow footer cannot be made from outside: the footer's git questions are answered from what the run already asked (the footer memo), so a slowed git lands in the run phase and the footer stays at 0.0s in both programs; these checks give run_timing_log made-up marks and stay with harness.py
if os.path.basename(HARNESS) != "harness.py":
    for n in names:
        print("SKIP %s (in-process: run_timing_log with made-up marks, footer_profile_text; needs harness.py)" % n)
else:
    sys.path.insert(0, os.path.dirname(HARNESS))
    os.environ["LLM_HARNESS_HOME"] = home
    import harness as hh  # noqa: E402
    import cProfile
    import time as _t
    hh.enter_workspace(ws)
    os.environ["LLM_HARNESS_SWARM_WORKER"] = "lead/w9"
    marks = {"process": 100.0, "import": 100.5, "run": 101.0, "id": "P-7", "footer": 113.5, "footer_done": 143.5}
    log = os.path.join(hh.SHARED_DIR, "swarm", "w9.timing.log")
    prof = cProfile.Profile()
    prof.enable()
    _t.sleep(0.2)
    prof.disable()
    text = hh.footer_profile_text(prof)
    check(names[0], "sleep" in text and "s " in text, text)
    hh.run_timing_log(dict(marks, footer_profile=text), now=144.0)
    check(names[1], open(log).read().endswith(text), open(log).read())
    before = open(log).read()
    hh.run_timing_log(dict(marks, footer_profile=text, git_times=[(0.1, "rev-parse HEAD", 0), (6.2, "status --porcelain -uall", 0), (1.5, "rev-list --count x", 128)]), now=144.0)
    added = open(log).read()[len(before):]
    check(names[2], added.endswith("    git   6.2s (exit 0)  git status --porcelain -uall\n    git   1.5s (exit 128)  git rev-list --count x\n"), added)
    os.environ.pop("LLM_HARNESS_SWARM_WORKER")
run(ws, "@LIST_DIR /", LLM_HARNESS_TIMING="1")
home_log = os.path.join(home, "timing.log")
text = open(home_log, encoding="utf-8").read() if os.path.isfile(home_log) else ""
check("a real run with LLM_HARNESS_TIMING=1 logs its phases in the harness's home", LINE.search(text), text or logs(ws, home))
print("run timing: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
