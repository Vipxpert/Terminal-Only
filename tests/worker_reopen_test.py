# /llm_harness/tests/worker_reopen_test.py
"""A closed worker is reopened with '| reopen': in the chat and folder it had, on the leader's commit, and never when work or its chat would be lost."""
import json, os, subprocess, sys, tempfile, time
from harness_source import approve_team, project_dir
MEMORY_DIR = project_dir()

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []
SID, WSID = "11111111-2222-3333-4444-555555555555", "22222222-0000-0000-0000-000000000000"
IDS = ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_SWARM_WORKER")
FAKE = r'''
import json, os, sys, time
with open(os.environ["FAKE_OUT"], "w") as f:
    json.dump({"argv": sys.argv[1:], "cwd": os.getcwd(), "token": os.environ.get("LLM_HARNESS_SWARM_TOKEN")}, f)
time.sleep(120)
'''


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    ..." + str(detail)[-1500:].replace("\n", "\n    "))


def main():
    if os.name == "nt":
        print("SKIP runs on Linux or macOS (it stops fake workers by process group)")
        return 0
    home, base = tempfile.mkdtemp(prefix="reopen-home-"), os.path.realpath(tempfile.mkdtemp(prefix="reopen-"))
    proj, fake, seen = os.path.join(base, "proj"), os.path.join(base, "fake.py"), os.path.join(base, "seen.json")
    wt = os.path.join(base, "proj.swarm", "w1")
    os.makedirs(os.path.join(proj, MEMORY_DIR))
    for p, t in ((fake, FAKE), (os.path.join(proj, "a.txt"), "one\n"), (os.path.join(proj, MEMORY_DIR, "git.json"), '{"version": 1, "work_mode": "solo"}\n')):
        with open(p, "w") as f:
            f.write(t)

    def git(*a, cwd=proj):
        return subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"] + list(a), cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout.decode().strip()
    git("init", "-q", "-b", "main")
    git("config", "user.name", "t")
    git("config", "user.email", "t@t")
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
    cmds = {"LLM_HARNESS_SWARM_HOST_CMD": "%s %s {prompt}" % (sys.executable, fake), "LLM_HARNESS_SWARM_RESUME_CMD": "%s %s --resume {session} {prompt}" % (sys.executable, fake)}

    def lead(*lines, **extra):
        return send("lead", "lead the swarm", proj, SID, lines, dict(cmds, **extra))

    def started():
        for _ in range(50):
            try:
                got = json.load(open(seen))
                os.remove(seen)
                return got
            except (OSError, ValueError):
                time.sleep(0.1)
        return {}

    def close():
        return lead("@SESSION_END w1")
    lead("@LIST_DIR /")
    env = {k: v for k, v in os.environ.items() if k not in IDS}
    subprocess.run([sys.executable, HARNESS, "--workspace", proj, "--session-role", "lead", "leader"], cwd=proj, env=dict(env, LLM_HARNESS_HOME=home, LLM_SKIP_DOCKER="1"), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60)
    approve_team(proj, ["w1"])
    out = lead("@SPLIT w1 | write the docs | | do the docs | reopen")
    check("a name no worker had cannot be reopened", "[WORKER REFUSED] w1" in out and "no closed worker" in out, out)
    out = lead("@SPLIT w1 | write the docs | | do the docs | run claude-code")
    got = started()
    out += send("w1", "write the docs", wt, WSID, ["@LIST_DIR /"], {"LLM_HARNESS_SWARM_WORKER": "lead/w1", "LLM_HARNESS_SWARM_TOKEN": got.get("token") or ""})
    check("a worker opens and binds its chat", "[WORKER OPENED] w1" in out and "TRUSTED BY THE USER" in out, out)
    out = lead("@SPLIT w1 | more docs | | go on | reopen")
    check("a running worker is not reopened", "WORKER REOPENED" not in out, out)
    out = close()
    check("closing a worker with nothing new removes its folder", "[WORKER CLOSED]" in out and not os.path.isdir(wt), out)
    out = lead("@SPLIT w1 | more docs | | go on | reopen")
    got = started()
    check("it reopens in the same chat and folder", "[WORKER REOPENED] w1" in out and WSID in got.get("argv", []) and os.path.realpath(got.get("cwd", "")) == wt, (out, got))
    check("its new task is in the prompt", "@SESSION w1 | more docs" in (got.get("argv") or [""])[-1], got)
    out = send("w1", "more docs", wt, WSID, ["@LIST_DIR /"], {"LLM_HARNESS_SWARM_WORKER": "lead/w1", "LLM_HARNESS_SWARM_TOKEN": got.get("token") or ""})
    check("the resumed chat is trusted again", "TRUSTED BY THE USER" in out, out)
    with open(os.path.join(wt, "b.txt"), "w") as f:
        f.write("two\n")
    git("add", "b.txt", cwd=wt)
    git("commit", "-q", "-m", "feat: b", cwd=wt)
    close()
    out = lead("@SPLIT w1 | x | | go on | reopen")
    check("unmerged commits stop it", "[WORKER REFUSED] w1" in out and "not merged" in out, out)
    git("merge", "-q", "--no-edit", "swarm/lead/w1")
    git("commit", "-q", "--allow-empty", "-m", "later")
    with open(os.path.join(wt, "c.txt"), "w") as f:
        f.write("draft\n")
    out = lead("@SPLIT w1 | x | | go on | reopen")
    check("uncommitted work stops it", "[WORKER REFUSED] w1" in out and "/c.txt" in out, out)
    os.remove(os.path.join(wt, "c.txt"))
    out = lead("@SPLIT w1 | x | | go on | reopen", LLM_HARNESS_SWARM_RESUME_CMD="", CLAUDE_CONFIG_DIR=os.path.join(home, "none"))
    check("a chat whose history is gone is not replaced by a new one", "[WORKER REFUSED] w1" in out and "history" in out and "user decides" in out, out)
    out = lead("@SPLIT w1 | x | | go on | reopen")
    started()
    check("merged and clean, it reopens on the leader's commit", "[WORKER REOPENED] w1" in out and git("rev-parse", "HEAD", cwd=wt) == git("rev-parse", "HEAD"), out)
    close()
    print("%d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
