# /llm_harness/tests/merge_review_test.py
"""A trusted chat's merge, and its '@DESK --recommend', open the --trust review in the desk tab by themselves, once, as a commit does."""
import os, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ENGINE = os.environ.get("LLM_RUST_BIN", "")
if not os.path.isfile(ENGINE):
    print("SKIP merge review: set LLM_RUST_BIN to a built llm_harness_engine")
    sys.exit(0)
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    " + str(detail)[-1200:])


def reviews(folder):
    """How many --trust reviews wait in any desk queue under folder."""
    n = 0
    for d, _, names in os.walk(folder):
        for f in names:
            if "desk" in d and f.endswith(".json"):
                with open(os.path.join(d, f), encoding="utf-8", errors="replace") as h:
                    t = "".join(h.read().split())
                n += t.count('"argv":["--trust","review"]')
    return n


def run(answer):
    with tempfile.TemporaryDirectory() as base:
        ws = os.path.join(base, "proj")
        os.mkdir(ws)
        env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
        env.update(LLM_HARNESS_HOME=os.path.join(base, "home"), LLM_HARNESS_FETCH="0", LLM_HARNESS_DESK_TEST_TAB="1", LLM_HARNESS_NO_REAL_TABS="1",
                   GIT_AUTHOR_NAME="a", GIT_AUTHOR_EMAIL="a@example.com", GIT_COMMITTER_NAME="a", GIT_COMMITTER_EMAIL="a@example.com")
        agent = dict(env, LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION="chat-1")
        git = lambda *a: subprocess.run(["git"] + list(a), cwd=ws, env=env, check=True, capture_output=True, text=True).stdout.strip()
        chat = lambda *l: subprocess.run([ENGINE], input="\n".join(("@SESSION lead | plan", "@WORKSPACE " + ws) + l) + "\n", cwd=ws, env=agent, capture_output=True, text=True, timeout=60).stdout
        git("init", "-b", "main")
        with open(os.path.join(ws, "a.txt"), "w") as f:
            f.write("one\n")
        subprocess.run([ENGINE], input="@SESSION lead | plan\n@WORKSPACE %s\n@WORK_MODE solo\n@LIST_DIR /\n" % ws, cwd=ws, env=env, capture_output=True, text=True, timeout=60)
        chat("@LIST_DIR /")
        git("add", ".")
        git("commit", "-m", "init")
        git("checkout", "-q", "-b", "side")
        with open(os.path.join(ws, "b.txt"), "w") as f:
            f.write("two\n")
        git("add", "b.txt")
        git("commit", "-m", "side work")
        git("checkout", "-q", "main")
        t = subprocess.run([ENGINE, "--workspace", ws, "--trust", "lead", "--no-sandbox"], cwd=ws, env=env, capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=60).stdout
        trusted = git("rev-parse", "--abbrev-ref", "HEAD").startswith("trust/")
        check("the chat is trusted, on a checkpoint", trusted, t)
        if not trusted:
            return
        if answer:
            git("merge", "-q", "--no-edit", "side")
            check("no review waits before the recommendation", reviews(base) == 0)
            out = chat("@DESK --recommend p | tested")
            check("a recommendation opens the review it speaks of", "[RECOMMENDED]" in out and reviews(base) == 1, out)
            return
        out = chat("@GIT_MERGE side")
        check("a merge opens the review", "[MERGED]" in out and "now waits in the tab" in out and reviews(base) == 1, out)
        out = chat("@DESK --recommend p | tested")
        check("a recommendation after it opens no second one", "[RECOMMENDED]" in out and reviews(base) == 1, out)


for a in (False, True):
    run(a)
print("merge review: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
