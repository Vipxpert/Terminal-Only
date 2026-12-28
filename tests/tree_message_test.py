# /llm_harness/tests/tree_message_test.py
"""In auto-shell @MESSAGE travels the session tree: a split session to its parent, a parent to its split, an advisor and the sessions whose files it advises; a message to any other session is not sent. '@WAIT_MSG inbox' ends as soon as a message to the session is waiting, and that run's footer delivers it."""
import os, re, subprocess, sys, tempfile, threading, time
from harness_source import is_rust

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "harness.py")
BASE = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
AGENT = dict(BASE, LLM_HARNESS_AGENT="1", LLM_HARNESS_DESK="0", LLM_HARNESS_FETCH="off")
WS = tempfile.mkdtemp(prefix="harness-tree-msg-")
BRIEF = "brief; Decisions: none yet; Left: all"
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def run(session, env, *lines):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [P: tree message %d]" % COUNT[0], "@WORKSPACE " + WS, "@SESSION %s | tree message test" % session] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def main():
    for p in ("src/ui/a.py", "src/api/b.py"):
        os.makedirs(os.path.dirname(os.path.join(WS, p)), exist_ok=True)
        open(os.path.join(WS, p), "w").write("x = 1\n")
    run("lead", BASE, "@SCOPE work | src/ui/a.py, src/api/b.py")
    run("lead", BASE, "@SPLIT ui-ba as ba on src/ui/** | settle the ui | | ba " + BRIEF)
    run("lead", BASE, "@SPLIT ui-dev | build the ui | src/ui/a.py | dev " + BRIEF)
    run("lead", BASE, "@SPLIT api-dev | build the api | src/api/b.py | api " + BRIEF)
    out = run("ui-dev", AGENT, "@MESSAGE ui-ba | should the button be blue")
    check("a session messages the advisor of its files", "[NOT SENT]" not in out and "should the button be blue" in run("ui-ba", AGENT, "@LIST_DIR /"), out[:2000])
    out = run("ui-dev", AGENT, "@MESSAGE lead | the ui needs the api first")
    check("a split session messages the session that split it off", "[NOT SENT]" not in out and "the ui needs the api first" in run("lead", AGENT, "@LIST_DIR /src"), out[:2000])
    out = run("lead", AGENT, "@MESSAGE api-dev | start with the routes")
    check("a session messages one it split off", "[NOT SENT]" not in out, out[:2000])
    out = run("ui-dev", AGENT, "@MESSAGE api-dev | hello")
    check("a message off the tree is not sent", "[NOT SENT] message to 'api-dev': in auto-shell @MESSAGE goes along the session tree" in out, out[:2000])
    # Comment (constraint): a manual chat's @MESSAGE waits for the reply inside the run by default; '| wait none' lets the run end, and the reply below still answers the message by its number
    sent = run("ui-dev", BASE, "@MESSAGE api-dev | which route first? | wait none")
    mid = re.search(r"\[(M-\d+)\]", sent)
    out = run("api-dev", AGENT, "@MESSAGE ui-dev | re %s the login route" % (mid.group(1) if mid else "M-0"))
    if is_rust(HARNESS):
        check("a reply goes back to a session off the tree that asked", mid is not None and "[NOT SENT]" not in out and "the login route" in run("ui-dev", AGENT, "@LIST_DIR /"), (sent[:800], out[:1500]))
    out = run("api-dev", AGENT, "@MESSAGE ui-ba | hello")
    check("an advisor is no channel for sessions outside its territory", "[NOT SENT] message to 'ui-ba'" in out, out[:2000])
    got = {}

    def waiter():
        t0 = time.time()
        got["out"] = run("ui-ba", AGENT, "@WAIT_MSG inbox | 30")
        got["secs"] = time.time() - t0
    th = threading.Thread(target=waiter)
    th.start()
    time.sleep(4)
    run("ui-dev", AGENT, "@MESSAGE ui-ba | the menu too?")
    th.join(60)
    out = got.get("out", "")
    check("the inbox wait ends when a message arrives, and its footer delivers it", "=== INBOX: 1 message(s) for ui-ba from ui-dev" in out and "the menu too?" in out and got.get("secs", 99) < 25, (got.get("secs"), out[-2500:]))
    out = run("api-dev", AGENT, "@WAIT_MSG inbox | 1")
    check("with nothing waiting it ends at its limit and says how to keep listening", "no message for api-dev within 1s" in out, out[-2000:])
    print("tree messages: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
