# /llm_harness/tests/footer_git_calls_test.py
"""swarm_smoke_w14 (2026-12-14): a worker's footer asked git 29 times, about 0.65 s each on an SSHFS drive inside agy's sandbox: one lookup per worker the leader ever opened, and the same question up to 4 times. The footer now asks each read once, lists branches once, and still sees a worker branch with commits not merged."""
import collections
import io
import json
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="footer-git-home-")
for k in ("LLM_HARNESS_DESK_SESSION", "LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "LLM_HARNESS_SWARM_WORKER"):
    os.environ.pop(k, None)
WS = tempfile.mkdtemp(prefix="footer-git-ws-")
GIT = ["git", "-c", "user.name=t", "-c", "user.email=t@t"]
subprocess.run(["git", "init", "-q", "-b", "main"], cwd=WS, check=True)
subprocess.run(GIT + ["commit", "-q", "--allow-empty", "-m", "init"], cwd=WS, check=True)
subprocess.run(["git", "branch", "swarm/lead/w2"], cwd=WS, check=True)
subprocess.run(GIT + ["commit", "-q", "--allow-empty", "-m", "w2 work"], cwd=WS, check=True)
subprocess.run(["git", "branch", "-f", "swarm/lead/w2", "HEAD"], cwd=WS, check=True)
subprocess.run(["git", "reset", "-q", "--hard", "HEAD~1"], cwd=WS, check=True)
script = "@WORKSPACE %s\n@SESSION lead | footer git\n@LIST_DIR /\n" % WS
subprocess.run([sys.executable, HARNESS], input=script, capture_output=True, text=True, timeout=120)
os.chdir(WS)
sys.argv = [HARNESS]
sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402

g = hh.run_git.__globals__
g["enter_workspace"](WS)
roster = {"w%d" % i: {"leader": "lead", "state": "closed", "branch": "swarm/lead/w%d" % i, "aim": "smoke"} for i in range(1, 13)}
with open(g["swarm_path"](), "w") as f:
    json.dump(roster, f)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-900:])


orig, phase, seen = g["run_tool"], ["run"], collections.Counter()


def counted(args, cwd=None):
    if args and args[0] == "git" and phase[0] == "footer":
        seen[" ".join(args[1:])] += 1
    return orig(args, cwd)


g["run_tool"] = counted
foot = g["print_footer"]


def footer(state):
    phase[0] = "footer"
    return foot(state)


g["print_footer"] = footer
sys.stdin = io.TextIOWrapper(io.BytesIO(script.encode("utf-8")))
real, buf = sys.stdout, io.StringIO()
sys.stdout = buf
try:
    g["main"]()
except SystemExit:
    pass
sys.stdout = real
text = buf.getvalue()
check("no git lookup per worker branch", not [k for k in seen if k.startswith("rev-parse --verify --quiet refs/heads/swarm/")], dict(seen))
check("no git question is asked twice while the footer prints", max(seen.values() or [0]) == 1, dict(seen))
check("a worker branch with commits not merged is still reported", "1 commit(s) on swarm/lead/w2 not merged" in text, text[-1500:])
check("and a closed worker whose branch is gone is not", "swarm/lead/w5" not in text, text[-1500:])
g["_FOOTER_GIT"][0] = {}
try:
    a = g["run_git"](["rev-parse", "--abbrev-ref", "HEAD"])
    g["run_git"](["branch", "-q", "other"])
    n = seen.copy()
    phase[0] = "footer"
    g["run_git"](["rev-parse", "--abbrev-ref", "HEAD"])
finally:
    g["_FOOTER_GIT"][0] = None
check("a git command that is not a read drops what the footer kept", seen["rev-parse --abbrev-ref HEAD"] == n["rev-parse --abbrev-ref HEAD"] + 1, dict(seen))
seen.clear()
phase[0] = "run"
os.environ["LLM_HARNESS_SWARM_WORKER"] = "lead/w2"
sys.stdin = io.TextIOWrapper(io.BytesIO(script.encode("utf-8")))
buf = io.StringIO()
sys.stdout = buf
try:
    g["main"]()
except SystemExit:
    pass
sys.stdout = real
os.environ.pop("LLM_HARNESS_SWARM_WORKER")
check("a worker's footer leaves out parked branches and other workers' branches", not [k for k in seen if "refs/remotes" in k or "upstream:short" in k or k.startswith("rev-list --count HEAD..") or "refs/heads" in k], dict(seen))
check("and asks git status once", sum(n for k, n in seen.items() if k.startswith("status")) == 1, dict(seen))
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
