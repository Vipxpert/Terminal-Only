# /llm_harness/tests/swarm_worker_test.py
"""Swarm worker test (milestone 2, slice A): in auto-shell a trusted leader opens a worker with '@SPLIT <name> | <aim> | <paths> | <brief> | run <host>' and closes it with '@SESSION_END <name>'. Opening is refused for an untrusted chat, a host without a conformance PASS, a worker (depth 1), past the cap of 2, and for files with uncommitted changes; a plain @SPLIT stays refused in auto-shell. An open worker gets its own worktree and branch swarm/<leader>/<name>, an UNCLAIMED session in the worktree's registry, and a detached host run whose prompt carries the first script; the brief never carries the run part. Closing stops the run, frees the scope and keeps the branch, and leaves the leader's own session alone. A leader's '@BRAKE <worker> | <reason>' pauses a worker (run stopped, messages wait, nothing resumes it) and '@BRAKE <worker> | resume' resumes it; a brake on any other session stays refused in auto-shell; a paused worker can be closed; closing removes a worker's worktree and branch when they hold nothing new and keeps them when they hold a commit, and @SESSION_END on a worker closed before only tidies it; '| discard' drops a worker's work. A worker starts and resumes with no MCP server and lean settings, and --swarm-watch shows its scripts and the harness's answers. The host is a fake. Runs the given harness."""
import json, os, subprocess, sys, tempfile, time
from harness_source import approve_team, project_dir
MEMORY_DIR = project_dir()

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []
SID = "11111111-2222-3333-4444-555555555555"
IDS = ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_SWARM_WORKER")

FAKE = r'''
import json, os, sys, time
name = (os.environ.get("LLM_HARNESS_SWARM_WORKER") or "none").replace("/", "_") + ("_resume" if "--resume" in sys.argv else "")
with open(os.path.join(os.environ["FAKE_OUT"], name + ".json"), "w") as f:
    json.dump({"prompt": sys.argv[-1], "argv": sys.argv[1:], "cwd": os.getcwd(), "worker": os.environ.get("LLM_HARNESS_SWARM_WORKER"), "token": os.environ.get("LLM_HARNESS_SWARM_TOKEN")}, f)
time.sleep(300)
'''


def check(name, ok, detail=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    ..." + str(detail)[-1500:].replace("\n", "\n    "))


def alive(pid):
    try:
        os.kill(pid, 0)
    except OSError:
        return False
    try:
        with open("/proc/%d/stat" % pid) as f:
            return f.read().rsplit(")", 1)[-1].split()[0] != "Z"
    except (OSError, IndexError):
        return True


def main():
    if os.name == "nt":
        print("SKIP the swarm worker test runs on Linux or macOS (it stops fake workers by process group)")
        return 0
    home = tempfile.mkdtemp(prefix="harness-swarm-home-")
    base = os.path.realpath(tempfile.mkdtemp(prefix="harness-swarm-"))
    proj = os.path.join(base, "proj")
    outdir = os.path.join(base, "out")
    os.makedirs(os.path.join(proj, MEMORY_DIR))
    os.makedirs(outdir)
    fake = os.path.join(base, "fakehost.py")
    with open(fake, "w") as f:
        f.write(FAKE)
    with open(os.path.join(proj, "a.txt"), "w") as f:
        f.write("one\n")
    for c in (["init", "-q", "-b", "main"], ["config", "user.name", "t"], ["config", "user.email", "t@t"], ["config", "commit.gpgsign", "false"], ["add", "-A"], ["commit", "-q", "-m", "start"]):
        subprocess.run(["git"] + c, cwd=proj, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    step = [0]

    def run(lines, extra=None):
        env = {k: v for k, v in os.environ.items() if k not in IDS}
        env.update(LLM_HARNESS_HOME=home, CLAUDE_CODE_SESSION_ID=SID, LLM_HARNESS_SWARM_HOST_CMD="%s %s {prompt}" % (sys.executable, fake), LLM_HARNESS_SWARM_RESUME_CMD="%s %s --resume {session} {prompt}" % (sys.executable, fake), FAKE_OUT=outdir, LLM_SKIP_DOCKER="1", LLM_HARNESS_SWARM_WATCH="0")
        env.update(extra or {})
        # Comment (constraint): the harness replays an identical script instead of running it again, so each run carries its own title
        step[0] += 1
        script = "@SCRIPT [P: step %d]\n@SESSION lead | lead the swarm\n@WORKSPACE %s\n%s\n" % (step[0], proj, "\n".join(lines))
        p = subprocess.run([sys.executable, HARNESS], input=script.encode(), cwd=proj, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180)
        return p.stdout.decode("utf-8", "replace")

    state = os.path.join(proj, ".git", "terminal-only")
    roster = lambda: json.load(open(os.path.join(state, "swarm.json")))
    reg = lambda: json.load(open(os.path.join(state, "sessions.json")))
    run(["@LIST_DIR /"])
    out = run(["@SPLIT w1 | write the docs | | do the docs"])
    check("a plain @SPLIT stays refused in auto-shell", "[REFUSED] session operation @SPLIT" in out, out)
    out = run(["@SPLIT w1 | write the docs | | do the docs | run claude-code"])
    check("an untrusted chat cannot open a worker", "[WORKER REFUSED] w1" in out and "trusted" in out, out)
    with open(os.path.join(home, "trust.json"), "w") as f:
        json.dump({os.path.normcase(os.path.realpath(proj)): {"session": "lead", "host_session_id": SID, "host": "claude-code", "since": time.time() + 3600, "until": None}}, f)
    out = run(["@SPLIT w1 | write the docs | | do the docs | run claude-code"])
    check("a host with no conformance PASS cannot run a worker", "[WORKER REFUSED] w1" in out and "conformance" in out, out)
    with open(os.path.join(home, "conformance.json"), "w") as f:
        json.dump({"claude-code": {"verdict": "PASS"}}, f)
    out = run(["@SPLIT w1 | write the docs | | do the docs | run claude-code"], {"LLM_HARNESS_SWARM_WORKER": "x/y"})
    check("a worker cannot open a worker (depth 1)", "[WORKER REFUSED] w1" in out and "one level deep" in out, out)
    out = run(["@TEAM propose t9 | more hands", "new w9 | developer | claude-code | do it | a.txt | prefetch: none, small", "@END_TEAM"], {"LLM_HARNESS_SWARM_WORKER": "x/y"})
    check("a worker proposes no team either: it tells its leader (owner, 2026-12-29)", "[TEAM REFUSED] a background worker" in out and "@MESSAGE" in out and "[TEAM SAVED]" not in out, out)
    out = run(["@SPLIT w1 | write the docs | | do the docs | run claude-code"])
    check("a trusted chat without the leader role cannot open a worker", "[WORKER REFUSED] w1" in out and "leader role" in out, out)
    subprocess.run([sys.executable, HARNESS, "--workspace", proj, "--session-role", "lead", "leader+worker"], cwd=proj, env=dict({k: v for k, v in os.environ.items() if k not in IDS}, LLM_HARNESS_HOME=home, LLM_SKIP_DOCKER="1"), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60)
    out = run(["@SPLIT w1 | write the docs | | do the docs | run claude-code"])
    check("a worker the user never approved is refused, with the way to propose it", "[WORKER REFUSED] w1" in out and "has not approved a worker named w1" in out and "@TEAM propose" in out, out)
    approve_team(proj, ["w1", "w2", "w4"])
    out = run(["@SPLIT w1 | write the docs | | do the docs | run claude-code"])
    check("a trusted leader opens a worker", "[WORKER OPENED] w1" in out, out)
    wt = os.path.join(base, "proj.swarm", "w1")
    br = subprocess.run(["git", "branch", "--list", "swarm/lead/w1"], cwd=proj, stdout=subprocess.PIPE).stdout.decode()
    check("it gets its own worktree and branch swarm/lead/w1", os.path.isfile(os.path.join(wt, ".git")) and "swarm/lead/w1" in br, (wt, br))
    got = None
    for _ in range(50):
        if os.path.exists(os.path.join(outdir, "lead_w1.json")):
            try:
                got = json.load(open(os.path.join(outdir, "lead_w1.json")))
                break
            except ValueError:
                pass
        time.sleep(0.2)
    check("the host runs in the worktree, marked as lead's worker, with the first script in its prompt", got and os.path.realpath(got["cwd"]) == os.path.realpath(wt) and got["worker"] == "lead/w1" and "@SESSION w1 | write the docs" in got["prompt"] and "@HANDSHAKE" in got["prompt"], got)
    argv = (got or {}).get("argv") or []
    lean = argv[argv.index("--mcp-config") + 1] if "--mcp-config" in argv else ""
    check("the worker starts with no MCP server (strict, empty config) and its lean settings, before the prompt", "--strict-mcp-config" in argv and lean and json.load(open(lean)) == {"mcpServers": {}} and "--settings" in argv and argv.index("--settings") < len(argv) - 1, argv)
    check("the worker's worktree gets the host trim too", os.path.isfile(os.path.join(base, "proj.swarm", "w1", ".claude", "settings.local.json")))
    wreg = json.load(open(os.path.join(proj, ".git", "worktrees", "w1", "terminal-only", "sessions.json")))
    check("the worktree's own registry holds w1 UNCLAIMED for the worker to claim", (wreg.get("w1") or {}).get("unclaimed") is True, wreg)
    check("the brief does not carry the run part", "run claude-code" not in (reg().get("w1") or {}).get("brief", "x"), reg().get("w1"))
    trust = lambda: json.load(open(os.path.join(home, "trust.json")))
    wkey = os.path.normcase(os.path.realpath(wt))
    ent = trust().get(wkey) or {}
    check("the worker gets a trust entry under its worktree, unbound, holding only the token's hash", ent.get("session") == "w1" and ent.get("host_session_id") is None and ent.get("token_hash") and got.get("token") and got["token"] not in json.dumps(trust()), ent)

    def run_w(sid, token, title, lines=("@LIST_DIR /",)):
        env = {k: v for k, v in os.environ.items() if k not in IDS}
        env.update(LLM_HARNESS_HOME=home, CLAUDE_CODE_SESSION_ID=sid, LLM_SKIP_DOCKER="1", LLM_HARNESS_SWARM_WORKER="lead/w1")
        if token:
            env["LLM_HARNESS_SWARM_TOKEN"] = token
        script = "@SCRIPT [P: %s]\n@SESSION w1 | write the docs\n@WORKSPACE %s\n%s\n" % (title, wt, "\n".join(lines))
        p = subprocess.run([sys.executable, HARNESS], input=script.encode(), cwd=wt, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180)
        return p.stdout.decode("utf-8", "replace")
    out = run_w("99999999-0000-0000-0000-000000000000", "wrong", "w1 wrong token")
    check("a wrong token gets no trust and binds nothing", "TRUSTED BY THE USER" not in out and trust()[wkey].get("host_session_id") is None, out)
    wsid = "22222222-0000-0000-0000-000000000000"
    out = run_w(wsid, got["token"], "w1 first")
    check("the worker's first run with its token is trusted and binds its host session id", "TRUSTED BY THE USER" in out and trust()[wkey].get("host_session_id") == wsid, out)
    out = run_w(wsid, None, "w1 second")
    check("later runs of the same worker chat stay trusted", "TRUSTED BY THE USER" in out, out)
    wenv = {k: v for k, v in os.environ.items() if k not in IDS}
    wenv.update(LLM_HARNESS_HOME=home, LLM_SKIP_DOCKER="1")
    out = subprocess.run([sys.executable, HARNESS, "--workspace", proj, "--swarm-watch", "w1", "--once"], cwd=proj, env=wenv, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60).stdout.decode("utf-8", "replace")
    check("--swarm-watch shows the worker's state and each script it sent with the harness's answer", "w1: running" in out and "w1 second" in out and "harness answered:" in out and "DIR LISTING" in out and ("idle:" in out or "working:" in out), out)
    out = run(["@MESSAGE w1 | LEADER-ASKS-XYZ | wait none"])
    check("the leader's message to its worker goes on the swarm route", "[SENT] message [PM-" in out and "(swarm, in" in out, out)
    out = run_w(wsid, None, "w1 reads")
    check("the worker's next run shows the leader's message", "LEADER-ASKS-XYZ" in out, out)
    out = run_w(wsid, None, "w1 reports", ["@MESSAGE lead | WORKER-DONE-XYZ | wait none"])
    check("the worker's report to its leader is sent", "[SENT] message [PM-" in out, out)
    out = run(["@LIST_DIR /"])
    check("the leader's next run shows the worker's report", "WORKER-DONE-XYZ" in out, out)
    p0 = roster()["w1"]["pid"]
    os.killpg(p0, 9)
    for _ in range(50):
        if not alive(p0):
            break
        time.sleep(0.1)
    out = run(["@MESSAGE w1 | SECOND-ASK | wait none"])
    res = None
    for _ in range(50):
        try:
            res = json.load(open(os.path.join(outdir, "lead_w1_resume.json")))
            break
        except (OSError, ValueError):
            time.sleep(0.2)
    check("a message to a worker whose run ended resumes it on its own host session, lean as well", "[WORKER RESUMED] w1" in out and res and wsid in res["argv"] and "--strict-mcp-config" in res["argv"] and "lead" in res["prompt"] and roster()["w1"]["pid"] != p0, (out, res))
    out = run(["@MESSAGE nobody | hi | wait none", "@LIST_DIR /"])
    check("in auto-shell a message outside the swarm is not sent, and the rest of the script runs", "[NOT SENT] message to 'nobody'" in out and "LIST" in out.upper(), out)
    out = run_w(wsid, None, "w1 to other", ["@MESSAGE w2 | sideways | wait none"])
    check("a worker cannot message another worker", "[NOT SENT]" in out, out)
    saved = trust()
    data = dict(saved)
    data[os.path.normcase(os.path.realpath(proj))] = {}
    json.dump(data, open(os.path.join(home, "trust.json"), "w"))
    out = run_w(wsid, None, "w1 leader off")
    check("once the leader's trust is off, the worker is not trusted", "TRUSTED BY THE USER" not in out, out)
    json.dump(saved, open(os.path.join(home, "trust.json"), "w"))
    out = run(["@LIST_DIR /"])
    check("the leader's footer does not list its worker as UNCLAIMED", "waiting for a new chat: w1" not in out, out)
    p = roster()["w1"]["pid"]
    out = run(["@BRAKE w1 | hold on"])
    time.sleep(0.5)
    check("@BRAKE <worker> | <reason> from its leader pauses it: run stopped, roster paused", "[WORKER PAUSED] w1" in out and "its run was stopped" in out and not alive(p) and roster()["w1"]["state"] == "paused", out)
    resumed = os.path.join(outdir, "lead_w1_resume.json")
    os.remove(resumed)
    out = run(["@MESSAGE w1 | WHILE-PAUSED | wait none"])
    time.sleep(1)
    check("a message to a paused worker is sent and waits: nothing resumes it", "[SENT] message [PM-" in out and "[WORKER RESUMED]" not in out and not os.path.exists(resumed), out)
    out = run(["@BRAKE w1 | resume"])
    res = None
    for _ in range(50):
        try:
            res = json.load(open(resumed))
            break
        except (OSError, ValueError):
            time.sleep(0.2)
    check("@BRAKE <worker> | resume resumes its host session with a resume prompt, and the roster says running", "[WORKER RESUMED] w1" in out and res and wsid in res["argv"] and "resumes you" in res["prompt"] and roster()["w1"]["state"] == "running", (out, res))
    out = run_w(wsid, None, "w1 reads paused message")
    check("the resumed worker reads the message sent while it was paused", "WHILE-PAUSED" in out, out)
    out = run(["@BRAKE nobody | stop"])
    check("in auto-shell a brake on a session that is not this leader's worker is not sent", "[NOT SENT] brake on 'nobody'" in out and "[REFUSED]" not in out, out)
    pid1 = roster()["w1"]["pid"]
    check("the roster records it running", roster()["w1"]["state"] == "running" and alive(pid1), roster())
    out = run(["@SPLIT w2 | second | | do more | run claude-code"])
    out3 = run(["@SPLIT w3 | third | | do more | run claude-code"])
    check("a second approved worker opens and an unapproved third is refused", "[WORKER OPENED] w2" in out and "[WORKER REFUSED] w3" in out3 and "has not approved a worker named w3" in out3, out + out3)
    with open(os.path.join(wt, "w1.txt"), "w") as f:
        f.write("w1\n")
    for c in (["add", "w1.txt"], ["commit", "-q", "-m", "w1 work"]):
        subprocess.run(["git"] + c, cwd=wt, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    out = run(["@SESSION_END w1"])
    time.sleep(0.5)
    check("@SESSION_END <worker> closes it: run stopped, roster closed, no crash after", "[WORKER CLOSED] w1" in out and "Traceback" not in out and not alive(pid1) and roster()["w1"]["state"] == "closed", out)
    check("closing frees the worker's session and keeps the leader's own", "w1" not in reg() and "lead" in reg(), list(reg()))
    check("closing drops the worker's trust entry", wkey not in trust(), list(trust()))
    br = subprocess.run(["git", "branch", "--list", "swarm/lead/w1"], cwd=proj, stdout=subprocess.PIPE).stdout.decode()
    check("its branch, which holds a commit, stays for the merge with its worktree", "swarm/lead/w1" in br and os.path.isdir(wt) and "stay for the merge" in out, (br, out))
    out = run(["@SESSION_END w1"])
    check("@SESSION_END on a worker closed before only tidies it, and the leader keeps its own session", "[WORKER ALREADY CLOSED] w1" in out and "stay for the merge" in out and "lead" in reg(), out)
    out = run(["@SESSION_END w1 | discard"])
    br = subprocess.run(["git", "branch", "--list", "swarm/lead/w1"], cwd=proj, stdout=subprocess.PIPE).stdout.decode()
    check("'@SESSION_END <worker> | discard' drops its work, naming the last commit, and the leader keeps its own session", "discarded what it held (1 commit(s)" in out and not br.strip() and not os.path.isdir(wt) and "lead" in reg(), (out, br))
    run(["@SCOPE edit a | a.txt"])
    with open(os.path.join(proj, "a.txt"), "a") as f:
        f.write("two\n")
    out = run(["@SPLIT w4 | take a | a.txt | edit a | run claude-code", "@PREFETCH w4", "@END_PREFETCH"])
    check("files with uncommitted changes cannot go to a worker", "[WORKER REFUSED] w4" in out and "commit them first" in out, out)
    out = run(["@BRAKE w2 | stop for now"])
    out2 = run(["@SESSION_END w2"])
    check("a paused worker can be closed", "[WORKER PAUSED] w2" in out and "[WORKER CLOSED] w2" in out2 and roster()["w2"]["state"] == "closed", out + out2)
    br = subprocess.run(["git", "branch", "--list", "swarm/lead/w2"], cwd=proj, stdout=subprocess.PIPE).stdout.decode()
    check("a worker that left nothing new loses its worktree and branch on close", "were removed" in out2 and not br.strip() and not os.path.exists(os.path.join(base, "proj.swarm", "w2")), (out2, br))
    for w in roster().values():
        if w.get("pid") and alive(w["pid"]):
            try:
                os.killpg(w["pid"], 15)
            except OSError:
                pass
    hist = os.path.join(proj, ".git", "terminal-only", "swarm", "w1.history.txt")
    check("a removed worker's scripts and answers are kept in its history file", os.path.isfile(hist) and "w1 second" in open(hist, encoding="utf-8").read() and "harness answered:" in open(hist, encoding="utf-8").read())
    wenv = {k: v for k, v in os.environ.items() if k not in IDS}
    wenv.update(LLM_HARNESS_HOME=home, LLM_SKIP_DOCKER="1")
    out = subprocess.run([sys.executable, HARNESS, "--workspace", proj, "--swarm-watch", "w1", "--once"], cwd=proj, env=wenv, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60).stdout.decode("utf-8", "replace")
    check("--swarm-watch on a removed worker shows its kept history", "w1 second" in out, out)
    out = subprocess.run([sys.executable, HARNESS, "--workspace", proj, "--swarm-watch", "--once"], cwd=proj, env=wenv, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60).stdout.decode("utf-8", "replace")
    check("--swarm-watch with no worker named follows every worker in one window", "ALL WORKERS" in out and "Swarm worker w1" in out and "Swarm worker w2" in out and "w1: closed" in out and "w2: closed" in out, out)
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
