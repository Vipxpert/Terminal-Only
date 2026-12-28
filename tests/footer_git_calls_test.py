# /llm_harness/tests/footer_git_calls_test.py
"""swarm_smoke_w14 (2026-12-14): a worker's footer asked git 29 times, about 0.65 s each on an SSHFS drive inside agy's sandbox: one lookup per worker the leader ever opened, and the same question up to 4 times. The footer now asks each read once, lists branches once, and still sees a worker branch with commits not merged. Runs the given harness and reads git's own trace (GIT_TRACE) of every git command the run started; the footer's read memo and its single walk of the project are checked in-process on harness.py only."""
import collections
import json
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
BASE = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE", "CODEX_")) or k in ("LLM_HARNESS_SELF", "LLM_HARNESS_BIN")}
BASE["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="footer-git-home-")
WS = tempfile.mkdtemp(prefix="footer-git-ws-")
GIT = ["git", "-c", "user.name=t", "-c", "user.email=t@t"]
subprocess.run(["git", "init", "-q", "-b", "main"], cwd=WS, check=True)
subprocess.run(GIT + ["commit", "-q", "--allow-empty", "-m", "init"], cwd=WS, check=True)
subprocess.run(["git", "branch", "swarm/lead/w2"], cwd=WS, check=True)
subprocess.run(GIT + ["commit", "-q", "--allow-empty", "-m", "w2 work"], cwd=WS, check=True)
subprocess.run(["git", "branch", "-f", "swarm/lead/w2", "HEAD"], cwd=WS, check=True)
subprocess.run(["git", "reset", "-q", "--hard", "HEAD~1"], cwd=WS, check=True)
SCRIPT = "@WORKSPACE %s\n@SESSION lead | footer git\n@LIST_DIR /\n" % WS
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-900:])


def traced(**extra):
    """One run of SCRIPT; its output and every git command it started, as git's trace lists them."""
    trace = os.path.join(tempfile.mkdtemp(prefix="footer-git-trace-"), "trace")
    out = subprocess.run([sys.executable, HARNESS], input=SCRIPT, capture_output=True, text=True, timeout=120, cwd=WS, env=dict(BASE, GIT_TRACE=trace, **extra)).stdout
    cmds = [line.split("trace: built-in: git ", 1)[1].strip() for line in open(trace, encoding="utf-8", errors="replace") if "trace: built-in: git " in line] if os.path.exists(trace) else []
    return out, collections.Counter(cmds)


subprocess.run([sys.executable, HARNESS], input=SCRIPT, capture_output=True, text=True, timeout=120, cwd=WS, env=BASE)
# Comment (constraint): the swarm roster sits in the repository's shared git folder (.git/llm_harness in both programs, a name the memory folder's move leaves as it is), so the leader's checkout and every worker read the same one
shared = os.path.join(WS, ".git", "terminal-only")
roster = {"w%d" % i: {"leader": "lead", "state": "closed", "branch": "swarm/lead/w%d" % i, "aim": "smoke"} for i in range(1, 13)}
with open(os.path.join(shared, "swarm.json"), "w") as f:
    json.dump(roster, f)
text, seen = traced()
check("no git lookup per worker branch", not [k for k in seen if k.startswith("rev-parse --verify --quiet refs/heads/swarm/")], dict(seen))
check("no git question is asked twice in the run", max(seen.values() or [0]) == 1, {k: n for k, n in seen.items() if n > 1})
fresh = tempfile.mkdtemp(prefix="footer-git-new-")
subprocess.run(["git", "init", "-q", "-b", "main"], cwd=fresh, check=True)
out = subprocess.run([sys.executable, HARNESS], input=SCRIPT.replace(WS, fresh), capture_output=True, text=True, timeout=120, cwd=fresh, env=BASE).stdout
check("a run in a repository with no commit yet is not told that its checkout moved", "THIS SESSION: lead" in out and "[CHECKPOINT UPDATED]" not in out, out)
check("a worker branch with commits not merged is still reported", "1 commit(s) on swarm/lead/w2 not merged" in text, text[-1500:])
check("and a closed worker whose branch is gone is not", "swarm/lead/w5" not in text, text[-1500:])
text, seen = traced(LLM_HARNESS_SWARM_WORKER="lead/w2")
check("a worker's footer leaves out parked branches and other workers' branches", not [k for k in seen if "refs/remotes" in k or "upstream:short" in k or k.startswith("rev-list --count HEAD..") or "refs/heads" in k], dict(seen))
check("and asks git status once", sum(n for k, n in seen.items() if k.startswith("status")) == 1, dict(seen))

try:
    sys.path.insert(0, os.path.dirname(HARNESS))
    os.environ["LLM_HARNESS_HOME"] = BASE["LLM_HARNESS_HOME"]
    import harness as hh  # noqa: E402
except ImportError:
    hh = None
    print("SKIP the footer's read memo and its single walk of the project (run_git with _FOOTER_GIT, kb_project_facts): they call harness.py's functions")
if hh is not None:
    g = hh.run_git.__globals__
    g["enter_workspace"](WS)
    orig, calls = g["run_tool"], collections.Counter()

    def counted(args, cwd=None):
        if args and args[0] == "git":
            calls[" ".join(args[1:])] += 1
        return orig(args, cwd)
    g["run_tool"] = counted
    g["_FOOTER_GIT"][0] = {}
    try:
        g["run_git"](["rev-parse", "--abbrev-ref", "HEAD"])
        g["run_git"](["branch", "-q", "other"])
        n = calls["rev-parse --abbrev-ref HEAD"]
        g["run_git"](["rev-parse", "--abbrev-ref", "HEAD"])
    finally:
        g["_FOOTER_GIT"][0] = None
        g["run_tool"] = orig
    check("a git command that is not a read drops what the footer kept", calls["rev-parse --abbrev-ref HEAD"] == n + 1, dict(calls))
    walks = [0]
    real_walk = g["os"].walk

    def counted_walk(*a, **k):
        walks[0] += 1
        return real_walk(*a, **k)
    g["_FOOTER_GIT"][0] = {}
    g["os"].walk = counted_walk
    try:
        first = g["kb_project_facts"]()
        second = g["kb_project_facts"]()
    finally:
        g["os"].walk = real_walk
        g["_FOOTER_GIT"][0] = None
    check("while the footer prints, the project is walked once for the knowledge lines", walks[0] == 1 and first == second, walks[0])
print("footer git calls: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
