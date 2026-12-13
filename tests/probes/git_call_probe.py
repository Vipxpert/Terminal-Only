# /llm_harness/tests/probes/git_call_probe.py
"""Counts the git commands one harness run makes, by command, in a fresh repository with one commit (or the workspace given as argv[2]). Inside agy's sandbox each git call took about 0.65 s (swarm_smoke_w14, 2026-12-14), so the count is what a worker's run pays. Usage: python3 tests/probes/git_call_probe.py harness.py [workspace]"""
import collections
import io
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
ws = sys.argv[2] if len(sys.argv) > 2 else tempfile.mkdtemp(prefix="git-call-ws-")
if len(sys.argv) <= 2:
    os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="git-call-home-")
    subprocess.run(["git", "init", "-q"], cwd=ws, check=True)
    subprocess.run(["git", "-c", "user.name=p", "-c", "user.email=p@p", "commit", "-q", "--allow-empty", "-m", "init"], cwd=ws, check=True)
script = "@WORKSPACE %s\n@SESSION %s | count git calls\n@LIST_DIR /\n" % (ws, sys.argv[3] if len(sys.argv) > 3 else "probe")
subprocess.run([sys.executable, HARNESS], input=script, capture_output=True, text=True)
os.chdir(ws)
sys.argv = [HARNESS]
sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402

g = hh.run_git.__globals__
orig, phase = g["run_tool"], ["run"]
seen = collections.Counter()


def counted(args, cwd=None):
    if args and args[0] == "git":
        seen[(phase[0], " ".join(args[1:])[:80])] += 1
    return orig(args, cwd)


g["run_tool"] = counted
foot = g["print_footer"]


def footer(state):
    phase[0] = "footer"
    return foot(state)


g["print_footer"] = footer
sys.stdin = io.TextIOWrapper(io.BytesIO(script.encode("utf-8")))
real = sys.stdout
sys.stdout = open(os.devnull, "w")
try:
    g["main"]()
except SystemExit:
    pass
sys.stdout = real
for ph in ("run", "footer"):
    rows = [(n, k) for (p, k), n in seen.items() if p == ph]
    print("%s: %d git call(s)" % (ph, sum(n for n, _ in rows)))
    for n, k in sorted(rows, reverse=True):
        print("  %3d  git %s" % (n, k))
