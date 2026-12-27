# /llm_harness/tests/approved_prefetch_test.py
"""A worker opened from a member of its leader's approved team proposal gets what the user approved: the proposal's reads run in the worker's first script, reads a @PREFETCH block adds come after them with [PREFETCH ADDED], a split that hands files is not refused for want of a block when the proposal has reads, a line that changes something is never run, and the claimed record keeps the member's job and skills."""
import json, os, subprocess, sys, tempfile, time
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []
SID, W1, W2 = "11111111-2222-3333-4444-555555555555", "22222222-0000-0000-0000-000000000001", "22222222-0000-0000-0000-000000000002"
IDS = ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_SWARM_WORKER")
FAKE = r'''
import json, os, sys, time
with open(os.environ["FAKE_OUT"], "w") as f:
    json.dump({"argv": sys.argv[1:], "cwd": os.getcwd(), "token": os.environ.get("LLM_HARNESS_SWARM_TOKEN")}, f)
time.sleep(120)
'''
APPROVED_W1 = ["@PROBE /a.txt | Lines | all", "@GREP one | in a.txt", "@RUN rm a.txt"]
APPROVED_W2 = ["@PROBE /a.txt | Lines | all"]


def why(out):
    """The lines of a run that say what happened to a split, instead of the footer a long output ends with."""
    return "\n".join(l[:400] for l in out.splitlines() if l.lstrip().startswith(("[", "-> ", "=== EXEC", "=== PREF")) and not l.lstrip().startswith(("[L1", "[R-", "[TAGS", "[LIBRARY")))


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    ..." + str(detail)[-1500:].replace("\n", "\n    "))


def main():
    if os.name == "nt":
        print("SKIP runs on Linux or macOS (it stops fake workers by process group)")
        return 0
    home, base = tempfile.mkdtemp(prefix="aprefetch-home-"), os.path.realpath(tempfile.mkdtemp(prefix="aprefetch-"))
    proj, fake, seen = os.path.join(base, "proj"), os.path.join(base, "fake.py"), os.path.join(base, "seen.json")
    os.makedirs(os.path.join(proj, MEMORY_DIR))
    for p, t in ((fake, FAKE), (os.path.join(proj, "a.txt"), "one\n"), (os.path.join(proj, MEMORY_DIR, "git.json"), '{"version": 1, "work_mode": "solo"}\n')):
        with open(p, "w") as f:
            f.write(t)

    def git(*a, cwd=proj):
        return subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"] + list(a), cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout.decode().strip()
    git("init", "-q", "-b", "main")
    git("add", "-A")
    git("commit", "-q", "-m", "start")
    with open(os.path.join(home, "trust.json"), "w") as f:
        json.dump({os.path.normcase(os.path.realpath(proj)): {"session": "lead", "host_session_id": SID, "host": "claude-code", "since": time.time() + 3600, "until": None}}, f)
    with open(os.path.join(home, "conformance.json"), "w") as f:
        json.dump({"claude-code": {"verdict": "PASS"}}, f)
    step = [0]

    def send(name, aim, ws, sid, lines, extra):
        step[0] += 1
        env = {k: v for k, v in os.environ.items() if k not in IDS}
        env.update(LLM_HARNESS_HOME=home, CLAUDE_CODE_SESSION_ID=sid, LLM_SKIP_DOCKER="1", FAKE_OUT=seen, **extra)
        s = "@SCRIPT [P: step %d]\n@SESSION %s | %s\n@WORKSPACE %s\n%s\n" % (step[0], name, aim, ws, "\n".join(lines))
        return subprocess.run([sys.executable, HARNESS], input=s.encode(), cwd=ws, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180).stdout.decode("utf-8", "replace")
    cmds = {"LLM_HARNESS_SWARM_HOST_CMD": "%s %s {prompt}" % (sys.executable, fake)}

    def lead(*lines):
        return send("lead", "lead the swarm", proj, SID, lines, cmds)

    def started():
        for _ in range(50):
            try:
                got = json.load(open(seen))
                os.remove(seen)
                return got
            except (OSError, ValueError):
                time.sleep(0.1)
        return {}

    def worker(name, aim, sid, got):
        return send(name, aim, os.path.join(base, "proj.swarm", name), sid, ["@LIST_DIR /"], {"LLM_HARNESS_SWARM_WORKER": "lead/" + name, "LLM_HARNESS_SWARM_TOKEN": got.get("token") or ""})

    def record(name):
        """The session record of name in any registry of the project, with the folder it was found in."""
        for root, _, files in os.walk(os.path.join(proj, ".git")):
            if "sessions.json" in files:
                try:
                    rec = json.load(open(os.path.join(root, "sessions.json"))).get(name)
                except (OSError, ValueError, AttributeError):
                    continue
                if isinstance(rec, dict) and not rec.get("unclaimed") and rec.get("job"):
                    return rec
        return {}
    lead("@LIST_DIR /")
    env = {k: v for k, v in os.environ.items() if k not in IDS}
    subprocess.run([sys.executable, HARNESS, "--workspace", proj, "--session-role", "lead", "leader+worker"], cwd=proj, env=dict(env, LLM_HARNESS_HOME=home, LLM_SKIP_DOCKER="1"), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60)
    shared = os.path.join(proj, ".git", "terminal-only")
    os.makedirs(shared, exist_ok=True)
    with open(os.path.join(shared, "team.json"), "w") as f:
        json.dump({"proposals": {"T1": {"leader": "lead", "status": "approved", "updated_at": time.time(), "members": [
            {"name": "w1", "role": "page developer", "skills": ["web-ui"], "prefetch": APPROVED_W1},
            {"name": "w2", "role": "doc writer", "skills": ["docs"], "prefetch": APPROVED_W2}]}}}, f)

    # Comment (order): a split runs before the same script's @SCOPE, so the files it hands over are claimed one script earlier
    lead("@SCOPE docs | a.txt")
    out = lead("@SPLIT w1 | write the docs | a.txt | do the docs | run claude-code")
    got = started()
    check("a split that hands files opens without a @PREFETCH block when the approved proposal has reads", "[WORKER OPENED] w1" in out and "[WORKER REFUSED]" not in out, why(out))
    if not os.path.isdir(os.path.join(base, "proj.swarm", "w1")):
        print("%d/%d checks passed (no worker opened, so the rest did not run)" % (sum(RESULTS), len(RESULTS)))
        return 1
    out = worker("w1", "write the docs", W1, got)
    pre = out.split("=== PREFETCHED", 1)[-1] if "=== PREFETCHED" in out else ""
    check("the approved reads run in the worker's first script", all(r in pre for r in APPROVED_W1[:2]) and "=== GREP: one" in out, out)
    check("an approved line that changes something is never run", "@RUN rm a.txt" not in pre and os.path.isfile(os.path.join(base, "proj.swarm", "w1", "a.txt")), out)
    rec = record("w1")
    check("the claimed record keeps the member's job and skills", rec.get("job") == "page developer" and rec.get("skills") == ["web-ui"], rec)

    out = lead("@PREFETCH w2", "@PROBE /a.txt | Lines | all", "@FIND a.txt", "@END_PREFETCH", "@SPLIT w2 | more docs | | write more | run claude-code")
    got = started()
    check("a block's read beyond the approved ones is named with [PREFETCH ADDED]", "[PREFETCH ADDED] w2: 1 read(s) beyond the approved proposal: @FIND a.txt" in out and "[WORKER OPENED] w2" in out, out)
    out = worker("w2", "more docs", W2, got)
    pre = out.split("=== PREFETCHED", 1)[-1] if "=== PREFETCHED" in out else ""
    check("the approved reads come first, the added one after them", 0 <= pre.find(APPROVED_W2[0]) < pre.find("@FIND a.txt"), out)
    lead("@SESSION_END w1")
    lead("@SESSION_END w2")
    print("%d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
