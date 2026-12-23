# /llm_harness/tests/review_recommend_stale_test.py
"""2026-12-14: the owner answered a --trust review before the chat's '@DESK --recommend' arrived; the recommendation was saved on the new, empty checkpoint and the next review showed it under different work. A recommendation now belongs to the commit it was given for, and one sent while the checkpoint has nothing to review is refused. Runs the given program: a Claude Code chat trusted with the user's --trust sends @DESK --recommend, and the user's --trust review (prompts off) shows what it holds."""
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
BASE = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE", "CODEX_", "OPENCODE")) or k in ("LLM_HARNESS_SELF", "LLM_HARNESS_BIN")}
BASE.update(LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="rec-stale-home-"), LLM_SKIP_DOCKER="1", LLM_HARNESS_FETCH="0", LLM_HARNESS_NO_PROMPT="1")
WS = os.path.realpath(tempfile.mkdtemp(prefix="rec-stale-ws-"))
GIT = ["git", "-c", "user.name=t", "-c", "user.email=t@t"]
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-900:])


def chat(*lines):
    text = "@WORKSPACE %s\n@SESSION s | recommend test\n%s\n" % (WS, "\n".join(lines))
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=dict(BASE, CLAUDE_CODE_SESSION_ID="rec-host"), cwd=WS, timeout=180)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== THIS SESSION")[0]


def user(*args):
    p = subprocess.run([sys.executable, HARNESS, "--workspace", WS] + list(args), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=BASE, cwd=WS, timeout=180)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def commit(msg):
    subprocess.run(GIT + ["commit", "-q", "--allow-empty", "-m", msg], cwd=WS, check=True)


subprocess.run(["git", "init", "-q", "-b", "main"], cwd=WS, check=True)
commit("init")
user("--work-mode", "solo")
chat("@LIST_DIR /")
trusted = user("--trust", "s")
branch = subprocess.run(["git", "rev-parse", "--abbrev-ref", "HEAD"], cwd=WS, capture_output=True, text=True).stdout.strip()
if not branch.startswith("trust/s-"):
    check("the user's --trust starts a checkpoint branch for the chat", False, trusted)
    sys.exit(1)
out = chat("@DESK --recommend p | old words")
check("a recommendation on a checkpoint with no commit yet is refused", "[NOT RECOMMENDED]" in out and "old words" not in user("--trust", "review"), out)
commit("work 1")
out = chat("@DESK --recommend k | for work 1")
review = user("--trust", "review")
check("one given after a commit is saved and shown", "[RECOMMENDED]" in out and "RECOMMENDED by chat s: k | for work 1" in review, out + "\n----\n" + review)
commit("work 2")
review = user("--trust", "review")
check("a later commit hides it, since it never saw that work", "for work 1" not in review and "work" in review, review)
print("review recommend stale: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
