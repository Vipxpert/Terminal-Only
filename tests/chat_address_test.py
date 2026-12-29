# /llm_harness/tests/chat_address_test.py
"""A message to a chat in another project folder says which app and folder that chat is in and what wakes it, and work that is not on main yet names the chat that merges it, in @GIT_STATUS and after a review is kept."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
BASE = os.path.realpath(tempfile.mkdtemp(prefix="harness-address-"))
RESULTS = []
USER = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_NO_PROMPT")}
USER.update(LLM_HARNESS_HOME=os.path.join(BASE, "home"), LLM_HARNESS_PEER_DIR=os.path.join(BASE, "peers"))


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def call(cwd, args, text="", env=None):
    p = subprocess.run([sys.executable, HARNESS] + args, input=text.encode("utf-8"), cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=env or USER)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def chat(ws, session, *lines, app=None):
    env = dict(USER, LLM_HARNESS_AGENT=app, LLM_HARNESS_HOST_SESSION="host-" + session) if app else USER
    return call(ws, [], "\n".join(["@SESSION %s | address test" % session, "@WORKSPACE " + ws] + list(lines)) + "\n", env)


def main():
    app, side = os.path.join(BASE, "app"), os.path.join(BASE, "app.side")
    os.makedirs(USER["LLM_HARNESS_HOME"])
    git = lambda ws, *a: subprocess.run(["git", "-C", ws, "-c", "user.name=t", "-c", "user.email=t@example.com"] + list(a), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=True)
    subprocess.run(["git", "init", "-q", "-b", "main", app], check=True)
    git(app, "commit", "-q", "--allow-empty", "-m", "start")
    git(app, "config", "user.name", "t")
    git(app, "config", "user.email", "t@example.com")
    git(app, "worktree", "add", "-q", "-b", "side", side)
    call(app, ["--peer", "app", app])

    chat(app, "lead", "@LIST_DIR /", app="antigravity")
    out = chat(side, "dev", "@MESSAGE app:lead | please look | wait none")
    check("a sent message names the app, the folder and what wakes that chat", "[SENT] peer message" in out and "the Antigravity chat of the project folder %s (its session: lead)" % app in out and "Read your harness messages and do what dev asks." in out, out)
    out = chat(side, "dev", "@MESSAGE app:nobody | please look | wait none")
    check("a session no chat works as is said to have no reader", "no chat works as nobody there" in out and "Sessions in that project: lead" in out, out)

    out = chat(side, "dev", "@GIT_STATUS")
    check("nothing is said while main has it all", "NOT ON main" not in out and "GIT STATUS" in out, out)
    git(side, "commit", "-q", "--allow-empty", "-m", "side work")
    out = chat(side, "dev", "@GIT_STATUS", "@LIST_DIR /")
    want = "side has 1 commit(s) that main lacks; lead merges them, the Antigravity chat of the project folder %s" % app
    check("the status names the chat that merges what main lacks", "[NOT ON main YET]" in out and want in out and "@MESSAGE app:lead | merge side into main" in out, out)

    chat(side, "dev", "@LIST_DIR /", app="claude-code")
    call(side, ["--workspace", side, "--trust", "dev"])
    with open(os.path.join(side, "a.txt"), "w") as f:
        f.write("one\n")
    made = chat(side, "dev", "@GIT_COMMIT feat: one", "/a.txt", "@END_GIT_COMMIT", "@DESK --recommend k | test", app="claude-code")
    out = call(side, ["--workspace", side, "--trust", "review"], "k\nq\n")
    check("a kept review names that chat too", "KEPT:" in out and "side has " in out and "lead merges them, the Antigravity chat" in out, made + out)
    print("chat address: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
