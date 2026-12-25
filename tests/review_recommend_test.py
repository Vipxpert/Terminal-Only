# /llm_harness/tests/review_recommend_test.py
"""The chat's recommended review answer: '@DESK --recommend <k|c|p|d> | <why>' is parsed, kept for one checkpoint branch only, and shown by --trust review. Runs the given program: a Claude Code chat trusted with the user's --trust sends @DESK --recommend; the user's --trust review (prompts off) shows it, a k typed into the review at a pseudo-terminal starts the next checkpoint, and the desk tab's bar is read at a pseudo-terminal."""
import os
import subprocess
import sys
import tempfile
import time

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tty_answer as T  # noqa: E402

BASE = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE", "CODEX_", "OPENCODE")) or k in ("LLM_HARNESS_SELF", "LLM_HARNESS_BIN")}
BASE.update(LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="harness-recommend-home-"), LLM_SKIP_DOCKER="1", LLM_HARNESS_FETCH="0")
GIT = ["git", "-c", "user.name=t", "-c", "user.email=t@t"]
RESULTS = []
BAR = ["with no recommendation the chat's review is refused with the review's keys, and nothing waits in the tab", "the bar names the recommended key"]


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:])


def chat(ws, *lines):
    text = "@WORKSPACE %s\n@SESSION s | recommend test\n%s\n" % (ws, "\n".join(lines))
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=dict(BASE, CLAUDE_CODE_SESSION_ID="rec-host", LLM_HARNESS_NO_PROMPT="1"), cwd=ws, timeout=180)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== THIS SESSION")[0]


def user(ws, *args):
    p = subprocess.run([sys.executable, HARNESS, "--workspace", ws] + list(args), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=dict(BASE, LLM_HARNESS_NO_PROMPT="1"), cwd=ws, timeout=180)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def commit(ws, msg):
    subprocess.run(GIT + ["commit", "-q", "--allow-empty", "-m", msg], cwd=ws, check=True)


def head(ws):
    return subprocess.run(["git", "rev-parse", "--abbrev-ref", "HEAD"], cwd=ws, capture_output=True, text=True).stdout.strip()


def trusted_project():
    """A git project whose chat s the user trusts, with one commit on its checkpoint."""
    ws = os.path.realpath(tempfile.mkdtemp(prefix="harness-recommend-ws-"))
    subprocess.run(["git", "init", "-q", "-b", "main"], cwd=ws, check=True)
    commit(ws, "init")
    user(ws, "--work-mode", "solo")
    # Comment: BASE drops every LLM_HARNESS_ variable, the stand-in LLM_HARNESS_ROLE too, so the chat picks its role itself; the role gate refuses a chat with none before @DESK --trust review is reached (PM-479)
    chat(ws, "@ROLE developer\n@LIST_DIR /")
    out = user(ws, "--trust", "s")
    if not head(ws).startswith("trust/s-"):
        print("FAIL the user's --trust starts a checkpoint branch for the chat\n    ..." + out[-900:])
        sys.exit(1)
    commit(ws, "work 1")
    return ws


def bar(ws, waits=True):
    """The desk tab's text after the chat sends '@DESK --trust review', and the chat's own output; waits=False when the chat's request is to be refused, so nothing comes to wait for."""
    env = dict(BASE, LLM_HARNESS_DESK_TEST_TAB="1", LLM_HARNESS_DESK_WAIT="0.3")
    s = T.Screen([sys.executable, HARNESS, "--workspace", ws, "--desk", "s"], env)
    try:
        if s.wait_for(("Install it now with pip", "nothing waits"), 15) == "Install it now with pip":
            s.press("n")
        # Comment (constraint): off Windows a chat's @DESK reaches the tab only when the chat's own run also has LLM_HARNESS_DESK_TEST_TAB; without it the harness refuses with 'no desk tab here'
        sent = subprocess.Popen([sys.executable, HARNESS], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=dict(env, CLAUDE_CODE_SESSION_ID="rec-host", LLM_HARNESS_NO_PROMPT="1"), cwd=ws).communicate(("@WORKSPACE %s\n@SESSION s | recommend test\n@DESK --trust review\n" % ws).encode("utf-8"), timeout=60)[0]
        if waits:
            s.wait_for("answers it here", 30)
            s.pump(1)
        else:
            s.pump(3)
        return T.plain(s.since()), sent.decode("utf-8", "replace").replace("\r", "")
    except subprocess.TimeoutExpired:
        return T.plain(s.since()), ""
    finally:
        s.close()


ws = trusted_project()
out = chat(ws, "@DESK --recommend c | feature work; do not push yet")
review = user(ws, "--trust", "review")
check("a key and its reason are parsed", "RECOMMENDED by chat s: c | feature work; do not push yet" in review, out + "\n----\n" + review)
out = chat(ws, "@DESK --recommend K")
review = user(ws, "--trust", "review")
check("a reason is optional", "RECOMMENDED by chat s: k |" in review and "feature work" not in review, out + "\n----\n" + review)
bad = chat(ws, "@DESK --recommend r 2 | x") + chat(ws, "@DESK --recommend")
review = user(ws, "--trust", "review")
check("a key the review does not take is refused", bad.count("[REFUSED] @DESK --recommend") == 2 and "RECOMMENDED by chat s: k |" in review, bad + "\n----\n" + review)
check("the recommendation shows for its own checkpoint", "RECOMMENDED by chat s: k" in review, review)
other = trusted_project()
check("another project does not see it", "RECOMMENDED by chat" not in user(other, "--trust", "review"), user(other, "--trust", "review"))
first = head(ws)
# Comment (constraint): checkpoint branches are named to the second, so the keep waits a second for the next checkpoint to get a name of its own
time.sleep(1.2)
# Comment: the review reads its answer from standard input; c keeps the work and starts the next checkpoint
p = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--trust", "review"], input=b"c\n", stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=BASE, cwd=ws, timeout=180)
text = p.stdout.decode("utf-8", "replace")
later = head(ws)
commit(ws, "work on the next checkpoint")
review = user(ws, "--trust", "review")
check("a later checkpoint does not inherit it", "KEPT:" in text and later.startswith("trust/s-") and later != first and "RECOMMENDED by chat" not in review, (first, later, text[-600:], review[-600:]))
if T.AVAILABLE:
    # Comment (decision): the owner's rule (2026-12-24): whatever a chat puts in the desk tab names its recommended key, and for '@DESK --trust review' one saved earlier for the same checkpoint counts; with none the request is refused in the chat, so the bar with only the keys no longer comes from a chat
    shown, sent = bar(other, waits=False)
    refusal = [l for l in sent.splitlines() if l.startswith("  [DESK REFUSED] ")]
    check(BAR[0], refusal and "@DESK --recommend <k|c|p|d> | <why>" in sent and "answers it here" not in shown and "THE CHAT RECOMMENDS" not in shown, sent[-600:] + "\n----\n" + shown[-600:])
    chat(other, "@DESK --recommend c | keep it on the branch")
    shown = bar(other)[0]
    check(BAR[1], "| THE CHAT RECOMMENDS c" in shown, shown[-900:])
else:
    for n in BAR:
        T.no_screen(n)
print("review recommend: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
