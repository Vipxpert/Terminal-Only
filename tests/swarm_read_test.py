# /llm_harness/tests/swarm_read_test.py
"""Swarm read test (N052): a leader reads its own running worker's worktree with <worker>::/path in @PROBE, @GREP and @LIST_DIR, including a changed file not yet committed, and the output names whose folder it is; another chat is refused; @FILE, @NEW_FILE and @DELETE_FILE through <worker>:: are refused and leave the worktree byte for byte unchanged."""
import json, os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def snapshot(root):
    snap = {}
    for r, dirs, files in os.walk(root):
        if ".git" in dirs:
            dirs.remove(".git")
        for n in files:
            p = os.path.join(r, n)
            with open(p, "rb") as f:
                snap[os.path.relpath(p, root)] = f.read()
    return snap


def main():
    ws = tempfile.mkdtemp(prefix="harness-swread-ws-")
    wt = tempfile.mkdtemp(prefix="harness-swread-wt-")
    peers = tempfile.mkdtemp(prefix="harness-swread-peers-")
    git = lambda *a: subprocess.run(["git", "-C", wt] + list(a), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    git("init", "-q")
    git("config", "user.email", "t@t")
    git("config", "user.name", "t")
    with open(os.path.join(wt, "a.py"), "w", encoding="utf-8") as f:
        f.write("line one\nline two\n")
    git("add", "a.py")
    git("commit", "-q", "-m", "first")
    # the worker's change, not committed: only the worktree has it
    with open(os.path.join(wt, "a.py"), "w", encoding="utf-8") as f:
        f.write("line one\nWORKER-CHANGE-XYZ\n")
    env = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
    env.update(LLM_HARNESS_PEER_DIR=peers, LLM_HARNESS_FETCH="off")

    def run(session, body):
        COUNT[0] += 1
        text = "@SCRIPT [P: swarm read test %d]\n@WORKSPACE %s\n@SESSION %s | %s work\n%s\n" % (COUNT[0], ws, session, session, body)
        return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env).stdout.decode("utf-8", "replace")

    run("lead", "@LIST_DIR /")
    run("other", "@LIST_DIR /")
    homes = [r for r, _, fs in os.walk(ws) if "sessions.json" in fs]
    check("the workspace keeps a session registry", bool(homes), homes)
    if not homes:
        sys.exit(1)
    with open(os.path.join(homes[0], "swarm.json"), "w", encoding="utf-8") as f:
        json.dump({"w1": {"leader": "lead", "state": "running", "worktree": wt, "branch": "swarm/lead/w1"}}, f)
    before = snapshot(wt)

    out = run("lead", "@PROBE w1::/a.py | Lines | 1-2")
    check("the leader reads its worker's changed, uncommitted file", "WORKER-CHANGE-XYZ" in out, out)
    check("the output says whose folder it shows", "ATTACHED FOLDER: w1 (this leader's worker, read-only)" in out, out)
    out = run("lead", "@GREP w1:: WORKER-CHANGE")
    check("@GREP in the worker's worktree finds the change", "a.py:2" in out, out)
    out = run("lead", "@LIST_DIR w1::/")
    check("@LIST_DIR lists the worker's worktree", "a.py" in out and "this leader's worker" in out, out)

    out = run("lead", "@PROBE %s/a.py | Lines | 1-2" % wt)
    check("the worker's folder given as a full path names the w1::/a.py form", "read it as w1::/a.py" in out, out)
    out = run("other", "@PROBE %s/a.py | Lines | 1-2" % wt)
    check("another chat gets no such hint", "read it as w1::" not in out, out)
    out = run("other", "@PROBE w1::/a.py | Lines | 1-2")
    check("a chat that is not the worker's leader is refused", "[ATTACH REFUSED]" in out and "WORKER-CHANGE-XYZ" not in out, out)

    out = run("lead", "@FILE w1::/a.py\n@HUNK TOP | try a write\n=== OLD ===\nWORKER-CHANGE-XYZ\n=== NEW ===\nLEADER-WROTE\n=== END ===")
    check("@FILE through the worker's name is refused", "LEADER-WROTE" not in open(os.path.join(wt, "a.py"), encoding="utf-8").read(), out)
    out = run("lead", "@NEW_FILE w1::/b.py\nx = 1\n@END_NEW_FILE")
    check("@NEW_FILE through the worker's name is refused", not os.path.exists(os.path.join(wt, "b.py")), out)
    out = run("lead", "@DELETE_FILE w1::/a.py")
    check("@DELETE_FILE through the worker's name is refused", os.path.exists(os.path.join(wt, "a.py")), out)
    check("the worker's worktree is byte for byte unchanged", snapshot(wt) == before and not os.path.exists(os.path.join(wt, ".llm_harness")), sorted(snapshot(wt)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
