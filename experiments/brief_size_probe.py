# /llm_harness/experiments/brief_size_probe.py
"""How big is a fresh chat's first harness output, and which sections make it big? Runs the harness on a throwaway git project with a new home, then lists each '=== ' section's size. Usage: python experiments/brief_size_probe.py [harness.py] [payload lines joined by |]."""
import os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "harness.py")
payload = (sys.argv[2] if len(sys.argv) > 2 else "@SESSION t1|@LIST_DIR /").replace("|", "\n") + "\n"
ws = tempfile.mkdtemp(prefix="brief-size-")
env = dict(os.environ, LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="brief-size-home-"), GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@t", GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@t")
for k in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID"):
    env.pop(k, None)
if len(sys.argv) > 3:
    env["LLM_HARNESS_AGENT"], env["CLAUDE_CODE_SESSION_ID"] = "1", sys.argv[3]
subprocess.run(["git", "init", "-q"], cwd=ws, env=env)
subprocess.run(["git", "commit", "-q", "--allow-empty", "-m", "init"], cwd=ws, env=env)
out = subprocess.run([sys.executable, HARNESS, "--workspace", ws], input=payload, cwd=ws, env=env, capture_output=True, text=True, encoding="utf-8", errors="replace").stdout
print("total: %d characters, %d bytes" % (len(out), len(out.encode("utf-8"))))
secs, name, size = [], "(top)", 0
for line in out.splitlines(True):
    if line.startswith("=== "):
        secs.append((size, name))
        name, size = line.strip()[:90], 0
    size += len(line)
secs.append((size, name))
for s, n in secs:
    print("%7d  %s" % (s, n))
rules = [l for l in out.splitlines() if l.startswith("[")]
print("rule lines: %d, %d characters; the 5 biggest:" % (len(rules), sum(len(r) for r in rules)))
for r in sorted(rules, key=len, reverse=True)[:5]:
    print("%7d  %s" % (len(r), r[:70]))
