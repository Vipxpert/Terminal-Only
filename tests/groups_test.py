# /llm_harness/tests/groups_test.py
"""@GROUP: chats of two worktrees make and join a group themselves; a question gets one answerer, by the files it names, and the others a copy that wakes no inbox wait; only the user pins a representative or removes another chat."""
import json, os, subprocess, sys, tempfile, time

ENGINE = os.environ.get("LLM_RUST_BIN", "")
if not os.path.isfile(ENGINE):
    print("SKIP groups: set LLM_RUST_BIN to a built llm_harness_engine")
    sys.exit(0)
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    " + str(detail)[-1500:].replace("\n", "\n    "))


with tempfile.TemporaryDirectory() as base:
    ws, wt = os.path.join(base, "proj"), os.path.join(base, "proj.lead")
    os.mkdir(ws)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
    # Comment: LLM_HARNESS_ROLE stands in for a recorded role, which the role gate asks of every session that changes something (PM-292); role_gate_test checks the gate itself
    env.update(LLM_HARNESS_ROLE="developer", LLM_HARNESS_HOME=os.path.join(base, "home"), LLM_HARNESS_FETCH="0", LLM_HARNESS_DESK_TEST_TAB="1", LLM_HARNESS_NO_REAL_TABS="1", LLM_HARNESS_DESK_WAIT="1",
               GIT_AUTHOR_NAME="a", GIT_AUTHOR_EMAIL="a@example.com", GIT_COMMITTER_NAME="a", GIT_COMMITTER_EMAIL="a@example.com")
    HOME = {"api": wt, "ui": wt, "docs": ws}

    def run(who, e, *lines):
        text = "\n".join(("@SESSION %s | work on %s" % (who, who), "@WORKSPACE " + HOME[who]) + lines) + "\n"
        return subprocess.run([ENGINE], input=text, cwd=HOME[who], env=e, capture_output=True, text=True, timeout=60).stdout

    chat = lambda who, *lines: run(who, dict(env, LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION="chat-" + who), *lines)
    user = lambda who, *lines: run(who, dict(env, LLM_HARNESS_DESK_SESSION=who), *lines)

    git = lambda *a: subprocess.run(["git"] + list(a), cwd=ws, env=env, check=True, capture_output=True)
    git("init", "-b", "main")
    git("commit", "--allow-empty", "-m", "init")
    git("worktree", "add", "-b", "lead", wt)
    record = os.path.join(ws, ".git", "terminal-only", "groups.json")
    grp = lambda: json.load(open(record)).get("web", {}) if os.path.exists(record) else {}
    names = lambda: [m["session"] for m in grp().get("members", [])]

    out = chat("api", "@HELP GROUP")
    check("@HELP shows the forms of @GROUP", "no directive named" not in out and "new <name> | <topic>" in out, out)
    out = chat("api", "@SCOPE api work | api/**")
    out = chat("api", "@GROUP new web")
    check("a group without a topic is refused", "[GROUP REFUSED]" in out and not grp(), out)
    out = chat("api", "@GROUP new web | the web page")
    check("a chat makes a group, is in it, and is told to say so", "tell the user" in out and names() == ["api"], out)
    out = chat("docs", "@GROUP ask web | anyone here?")
    check("a chat outside the group cannot ask it", "is not in 'web'" in out, out)
    chat("ui", "@GROUP join web")
    out = chat("docs", "@GROUP join web")
    check("a chat of another worktree joins the same group", names() == ["api", "ui", "docs"], out)

    for verb in ("pin web | ui", "remove web | ui", "add web | ui", "delete web"):
        before = json.dumps(grp())
        out = chat("api", "@GROUP " + verb)
        check("'%s' goes to the user and changes nothing before the y" % verb, "[DESK]" in out and json.dumps(grp()) == before, out)
    out = user("api", "@GROUP pin web | docs")
    check("the user pins the representative", grp().get("rep", {}).get("session") == "docs", out)

    waits = {}
    for who in ("api", "docs"):
        e = dict(env, LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION="chat-" + who)
        waits[who] = subprocess.Popen([ENGINE], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, cwd=HOME[who], env=e, text=True)
        waits[who].stdin.write("@SESSION %s | work on %s\n@WORKSPACE %s\n@WAIT_MSG inbox | 12\n" % (who, who, HOME[who]))
        waits[who].stdin.close()
    time.sleep(3)
    t0 = time.time()
    out = chat("ui", "@GROUP ask web | may the route change? | files: api/routes.rs")
    check("the holder of the named file answers, before the representative", "api answers for 'web'" in out and "holds or advises the files named" in out, out)
    got = waits["api"].stdout.read()
    waits["api"].wait()
    check("the question wakes the answerer and reaches it", "message(s) for api from ui" in got and "you answer for the group" in got and time.time() - t0 < 9, got)
    got = waits["docs"].stdout.read()
    waits["docs"].wait()
    check("the copy wakes nobody", "no message for docs" in got, got)
    check("and is there at the next run", "[group copy]" in got or "[group copy]" in chat("docs", "@SESSIONS"), got)
    out = chat("ui", "@GROUP ask web | what comes first?")
    check("with no files named the pinned representative answers, across worktrees", "docs (in proj) answers" in out and "the user pinned" in out, out)
    check("it reaches the other worktree", "what comes first?" in chat("docs", "@SESSIONS"))

    out = chat("api", "@GROUP poll web | rename the page?")
    check("a poll goes to every other member", out.count("[SENT] poll P1") == 2, out)
    out = chat("ui", "@GROUP vote web | P1 | disagree")
    check("a disagreement needs its reason", "[GROUP REFUSED]" in out, out)
    chat("ui", "@GROUP vote web | P1 | disagree | the links break")
    out = chat("docs", "@GROUP vote web | P1 | agree")
    check("the last answer sums it up for the representative", "agree (1): docs" in out and "disagree (1): ui (in proj.lead): the links break" in out, out)
    check("and for the one who asked", "the links break" in chat("api", "@SESSIONS"))

    out = chat("docs", "@GROUP leave web")
    check("a chat leaves by itself, and its label goes with it", names() == ["api", "ui"] and grp()["rep"] is None, out)
    out = user("api", "@GROUP remove web | ui")
    check("the user removes a member", names() == ["api"], out)
    page = lambda entry, e=env: subprocess.run([ENGINE, "--workspace", ws, "--group", entry], cwd=ws, env=e, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=60).stdout
    out = page("add web | ui | proj.lead")
    check("the page's command adds a chat of another worktree", names() == ["api", "ui"], out)
    out = page("pin web | ui | proj")
    check("a folder the member is not in is refused", "[GROUP REFUSED] no member 'ui'" in out and grp()["rep"] is None, out)
    out = page("delete web", dict(env, LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION="chat-api"))
    check("a chat cannot use the user's command", names() == ["api", "ui"], out)
    user("api", "@GROUP delete web")
    check("the user deletes the group", not grp())

print("%d passed, %d failed" % (sum(RESULTS), len(RESULTS) - sum(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
