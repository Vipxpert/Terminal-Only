# /llm_harness/tests/dead_claim_test.py
"""An old claim of a swarm worker that is gone (its worktree folder deleted, nothing unmerged) no longer blocks '@TEAM propose', and says so in one line; a living, paused or unmerged worker's claim, or one whose state cannot be read, still blocks, and the refusal names the folder that records it and the line that releases it. '--release <session>' finds a session in the project's other folders, releases it there, and changes nothing when two folders hold the name."""
import json, os, shutil, subprocess, sys, tempfile

ENGINE = os.environ.get("LLM_RUST_BIN", "")
if not os.path.isfile(ENGINE):
    print("SKIP dead claim: set LLM_RUST_BIN to a built llm_harness_engine")
    sys.exit(0)
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    " + str(detail)[-2500:].replace("\n", "\n    "))


def load(p):
    try:
        with open(p, encoding="utf-8") as h:
            return json.load(h)
    except (OSError, ValueError):
        return {}


def save(p, data):
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "w", encoding="utf-8") as h:
        json.dump(data, h)


with tempfile.TemporaryDirectory() as base:
    ws = os.path.join(base, "proj")
    lead, live, twin_wt = (os.path.join(base, n) for n in ("proj.lead", "proj.live", "proj.twin"))
    os.mkdir(ws)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
    env.update(LLM_HARNESS_ROLE="developer", LLM_HARNESS_HOME=os.path.join(base, "home"), LLM_HARNESS_FETCH="0", LLM_HARNESS_DESK_TEST_TAB="1", LLM_HARNESS_NO_REAL_TABS="1", LLM_HARNESS_DESK_WAIT="1",
               GIT_AUTHOR_NAME="a", GIT_AUTHOR_EMAIL="a@example.com", GIT_COMMITTER_NAME="a", GIT_COMMITTER_EMAIL="a@example.com")
    agent = dict(env, LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION="chat-1")
    git = lambda *a, cwd=ws: subprocess.run(["git"] + list(a), cwd=cwd, env=env, check=True, capture_output=True)

    def chat(*lines):
        text = "\n".join(("@SESSION lead | plan", "@WORKSPACE " + lead) + lines) + "\n"
        return subprocess.run([ENGINE], input=text, cwd=lead, env=agent, capture_output=True, text=True, timeout=120).stdout

    def user(folder, *args):
        p = subprocess.run([ENGINE, "--workspace", folder] + list(args), cwd=folder, env=env, capture_output=True, text=True, timeout=120, stdin=subprocess.DEVNULL)
        return p.stdout + p.stderr

    git("init", "-b", "main")
    git("commit", "--allow-empty", "-m", "init")
    git("worktree", "add", "-b", "lead", lead)
    git("worktree", "add", "-b", "swarm/lead/live", live)
    git("worktree", "add", "-b", "twin", twin_wt)
    roster, claims = {}, {}
    # Comment: each worker gets its worktree and branch as a real swarm worker does; the gone ones lose their folder the way port-r1 did, so 'git worktree list' calls them prunable
    for name, state, extra in (("gone", "closed", 0), ("ahead", "closed", 1), ("paused", "paused", 0)):
        path = os.path.join(base, "proj." + name)
        git("worktree", "add", "-b", "swarm/lead/" + name, path)
        for i in range(extra):
            git("commit", "--allow-empty", "-m", "work %d" % i, cwd=path)
        shutil.rmtree(path)
        roster[name] = {"leader": "lead", "state": state, "pid": None, "worktree": path, "branch": "swarm/lead/" + name, "leader_ws": lead}
    roster["live"] = {"leader": "lead", "state": "running", "pid": os.getpid(), "worktree": live, "branch": "swarm/lead/live", "leader_ws": lead}
    roster["unread"] = {"leader": "lead", "state": "closed", "pid": None, "worktree": os.path.join(base, "proj.unread"), "branch": "swarm/lead/no-such-branch", "leader_ws": lead}
    files = {"gone": "a.rs", "live": "b.rs", "ahead": "c.rs", "unread": "d.rs", "paused": "e.rs"}
    for n, f in files.items():
        claims[n] = {"aim": "old work", "scope": {"aim": "old work", "paths": [f]}, "last_active": 1.0}
    shared = os.path.join(ws, ".git", "terminal-only")
    save(os.path.join(shared, "swarm.json"), roster)
    save(os.path.join(shared, "sessions.json"), claims)

    out = chat("@SESSIONS")
    member = lambda n, f: "new m-%s | developer | claude-code | take over %s | %s | why: a new worker | prefetch: none, it starts from nothing" % (n, f, f)
    out = chat("@TEAM propose t1 | five parts", *[member(n, f) for n, f in files.items()], "@END_TEAM")
    refusal = out.split("[TEAM REFUSED]", 1)[-1]
    check("the claims of a living, an unmerged, an unreadable and a paused worker still refuse the team", "[TEAM REFUSED] another session already holds" in out
          and all("%s of m-%s is held by %s" % (files[n], n, n) in refusal for n in ("live", "ahead", "unread", "paused")), out)
    check("the gone worker's claim is not among the refused ones", "a.rs of m-gone is held by gone" not in refusal.split("Nothing was saved.", 1)[-1], out)
    check("each refused claim names the folder that records it and the line that releases it", "b.rs of m-live is held by live, recorded in %s" % ws in out and "'@DESK --release live' in auto-shell, '@RELEASE live' in a manual chat" in out, out)
    check("the passed-over claim is named in one line with why", "[OLD CLAIM PASSED OVER] a.rs of m-gone is held by gone" in out and "is gone and its branch swarm/lead/gone holds nothing unmerged" in out, out)

    out = chat("@TEAM propose t2 | the gone part", member("gone", "a.rs"), "@END_TEAM")
    check("a team on a gone worker's files is saved, with the claim passed over named", "[TEAM SAVED]" in out and "[OLD CLAIM PASSED OVER] a.rs of m-gone is held by gone" in out, out)
    check("passing over never releases: the gone worker's record stays", "gone" in load(os.path.join(shared, "sessions.json")), out)

    out = user(lead, "--release", "gone")
    check("--release from another folder finds the session, names its folder and releases it there", "recorded in the folder %s" % ws in out and "SESSION RELEASED BY THE USER: gone" in out and "gone" not in load(os.path.join(shared, "sessions.json")), out)

    twin = {"aim": "dup", "scope": {"aim": "dup", "paths": ["z.rs"]}}
    reg = load(os.path.join(shared, "sessions.json"))
    reg["twin"] = twin
    save(os.path.join(shared, "sessions.json"), reg)
    save(os.path.join(ws, ".git", "worktrees", "proj.twin", "terminal-only", "sessions.json"), {"twin": twin})
    out = user(lead, "--release", "twin")
    check("one name recorded in two folders: both listed, nothing changed", "in 2 others" in out and ws in out and twin_wt in out and "twin" in load(os.path.join(shared, "sessions.json"))
          and "twin" in load(os.path.join(ws, ".git", "worktrees", "proj.twin", "terminal-only", "sessions.json")), out)

    out = user(lead, "--release", "nobody")
    check("an unknown name is still refused, naming where it looked", "no session named nobody in this folder or the project's other folders" in out, out)
    out = user(ws, "--release", "live")
    check("a session recorded at home is released at home as before", "SESSION RELEASED BY THE USER: live" in out and "recorded in the folder" not in out, out)

    # Comment: @RELEASE in a manual chat asks at the terminal, so the answer is typed through a pseudo-terminal, as a user would
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import tty_answer as T
    reg = load(os.path.join(shared, "sessions.json"))
    reg["ghost"] = {"aim": "old", "scope": {"aim": "old", "paths": ["g.rs"]}, "last_active": 1.0}
    save(os.path.join(shared, "sessions.json"), reg)
    with open(os.path.join(lead, "only_here.txt"), "w") as h:
        h.write("x\n")
    script = "@SCRIPT [P: release]\n@SESSION rel | release test\n@WORKSPACE %s\n@RELEASE ghost\n@LIST_DIR /\n" % lead
    _, out, typed = T.run_answering([ENGINE], script.encode("utf-8"), [("Press Enter to release ghost", "y")], env)
    out = out.replace("\r", "")
    check("@RELEASE from another folder names it, asks the same question and releases it there", typed == 1 and "recorded in the folder %s" % ws in out and "[RELEASED] session ghost" in out and "ghost" not in load(os.path.join(shared, "sessions.json")), out[-2500:])
    check("the rest of that script runs in its own folder again", "only_here.txt" in out, out[-1500:])
    script = "@SCRIPT [P: release twin]\n@SESSION rel | release test\n@WORKSPACE %s\n@RELEASE twin\n" % lead
    _, out, typed = T.run_answering([ENGINE], script.encode("utf-8"), [], env)
    check("@RELEASE of a name in two other folders lists both and changes nothing", "in 2 others" in out and ws in out and twin_wt in out and "twin" in load(os.path.join(shared, "sessions.json")), out[-2000:])
    reg = load(os.path.join(shared, "sessions.json"))
    reg["ghost2"] = {"aim": "old", "scope": {"aim": "old", "paths": ["h.rs"]}}
    save(os.path.join(shared, "sessions.json"), reg)
    out = chat("@RELEASE ghost2")
    check("auto-shell @RELEASE names the desk line and the folder, and releases nothing", "'@DESK --release ghost2'" in out and "recorded in the folder %s" % ws in out and "ghost2" in load(os.path.join(shared, "sessions.json")), out)

print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if RESULTS and all(RESULTS) else 1)
