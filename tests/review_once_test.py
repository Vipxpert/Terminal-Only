# /llm_harness/tests/review_once_test.py
"""The desk tab shows no empty or repeated review, and a recommended key reaches the question it was sent with. Rules (owner, 2026-12-29): a checkpoint with no commit opens no review; '@DESK --trust review' with '@DESK --recommend' opens one review; a refused @GIT_COMMIT queues none; a commit made while the owner answers a review gets a review of its own; a y or n recommendation reaches the request beside it, or the chat hears in one line that it fit none, and the rest of the script still runs. Runs the Rust engine named by LLM_RUST_BIN."""
import os, subprocess, sys, tempfile, threading, time, json

ENGINE = os.environ.get("LLM_RUST_BIN", "")
if not os.path.isfile(ENGINE):
    print("SKIP review once: set LLM_RUST_BIN to a built llm_harness_engine")
    sys.exit(0)
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    " + str(detail)[-1500:].replace("\n", "\n    "))


def items(base):
    """The desk items under base: (path, item) for every queued request, answered or not."""
    out = []
    for d, _, names in os.walk(base):
        for f in names:
            if "desk" in d and f.endswith(".json") and not f.endswith(".done.json") and not f.startswith("_"):
                try:
                    with open(os.path.join(d, f), encoding="utf-8") as h:
                        it = json.load(h)
                except (OSError, ValueError):
                    continue
                if isinstance(it, dict) and it.get("id"):
                    out.append((os.path.join(d, f), it))
    return out


def waiting_reviews(base):
    """The --trust reviews that wait in a desk tab: queued, with no answer yet."""
    return [(p, it) for p, it in items(base) if it.get("argv", [])[:2] == ["--trust", "review"] and not os.path.exists(p[:-5] + ".done.json")]


class Project:
    """A git project whose chat 'lead' the user trusts, on a fresh checkpoint."""

    def __init__(self, base):
        self.base, self.ws = base, os.path.join(base, "proj")
        os.mkdir(self.ws)
        env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
        env.update(LLM_HARNESS_ROLE="developer", LLM_HARNESS_HOME=os.path.join(base, "home"), LLM_HARNESS_FETCH="0", LLM_HARNESS_DESK_TEST_TAB="1", LLM_HARNESS_NO_REAL_TABS="1", LLM_HARNESS_DESK_WAIT="2",
                   GIT_AUTHOR_NAME="a", GIT_AUTHOR_EMAIL="a@example.com", GIT_COMMITTER_NAME="a", GIT_COMMITTER_EMAIL="a@example.com")
        self.env, self.agent = env, dict(env, LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION="chat-1")
        self.git("init", "-b", "main")
        self.write("a.txt", "one\n")
        subprocess.run([ENGINE], input="@SESSION lead | plan\n@WORKSPACE %s\n@WORK_MODE solo\n@LIST_DIR /\n" % self.ws, cwd=self.ws, env=env, capture_output=True, text=True, timeout=60)
        self.chat("@LIST_DIR /")
        self.git("add", ".")
        self.git("commit", "-m", "init")
        out = self.user("--trust", "lead", "--no-sandbox")
        self.ok = self.git("rev-parse", "--abbrev-ref", "HEAD").startswith("trust/")
        if not self.ok:
            check("the chat is trusted, on a checkpoint", False, out)

    def git(self, *a):
        return subprocess.run(["git"] + list(a), cwd=self.ws, env=self.env, capture_output=True, text=True).stdout.strip()

    def write(self, name, text):
        with open(os.path.join(self.ws, name), "a") as f:
            f.write(text)

    def chat(self, *lines, wait=True):
        text = "\n".join(("@SESSION lead | plan", "@WORKSPACE " + self.ws) + lines) + "\n"
        if not wait:
            return subprocess.Popen([ENGINE], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, cwd=self.ws, env=self.agent, text=True), text
        return subprocess.run([ENGINE], input=text, cwd=self.ws, env=self.agent, capture_output=True, text=True, timeout=120).stdout.split("=== THIS SESSION")[0]

    def user(self, *args, extra=None):
        return subprocess.run([ENGINE, "--workspace", self.ws] + list(args), cwd=self.ws, env=dict(self.env, **(extra or {})), capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=60).stdout

    def commit(self, name, msg, *more):
        self.write(name, "%s\n" % msg)
        return self.chat("@SCOPE work | %s" % name, *more, "@GIT_COMMIT fix: %s" % msg, "/" + name, "@END_GIT_COMMIT")

    def answer(self, path, it, key):
        """What the desk tab does on one key: the review runs with that choice, then the item gets its result."""
        out = self.user("--trust", "review", extra={"LLM_HARNESS_REVIEW_CHOICE": key})
        with open(path[:-5] + ".done.json", "w") as f:
            json.dump({"state": "ran", "exit": 0, "at": time.time(), "output": out}, f)
        return out


def scenario(title, body):
    with tempfile.TemporaryDirectory() as base:
        p = Project(base)
        if p.ok:
            body(p)


def empty_checkpoint(p):
    out = p.chat("@DESK --recommend p | nothing yet")
    check("a recommendation on a checkpoint with no commit opens no review", waiting_reviews(p.base) == [], out)
    check("and the chat is told nothing was saved", "[NOT RECOMMENDED]" in out or "no review was opened" in out, out)


def one_review_with_both_lines(p):
    p.commit("b.txt", "first")
    for path, it in waiting_reviews(p.base):
        p.answer(path, it, "c")
    p.git("commit", "--allow-empty", "-m", "work after the keep")
    proc, text = p.chat("@DESK --recommend p | tested", "@DESK --trust review", wait=False)
    th = threading.Thread(target=lambda: proc.communicate(text, timeout=120))
    th.start()
    end = time.time() + 30
    while time.time() < end and not waiting_reviews(p.base):
        time.sleep(0.2)
    queued = waiting_reviews(p.base)
    check("'@DESK --trust review' with '@DESK --recommend' queues one review", len(queued) == 1, queued)
    if queued:
        p.answer(*queued[0], "c")
    th.join()
    check("after the owner answered it no second, empty review waits", waiting_reviews(p.base) == [], waiting_reviews(p.base))


def recommend_waits_for_no_review_twice(p):
    p.git("commit", "--allow-empty", "-m", "work 1")
    out = p.chat("@DESK --recommend k | tested", "@DESK --trust review")
    check("the two lines together leave exactly one review waiting", len(waiting_reviews(p.base)) == 1, out)
    listing = p.user("--trust", "review", extra={"LLM_HARNESS_NO_PROMPT": "1"})
    check("and that review shows the recommendation", "RECOMMENDED by chat lead: k | tested" in listing, listing)


def refused_commit(p):
    p.git("commit", "--allow-empty", "-m", "earlier work")
    before = waiting_reviews(p.base)
    out = p.chat("@SCOPE work | b.txt", "@DESK --recommend k | tested", "@GIT_COMMIT fix: nothing", "/missing.txt", "@END_GIT_COMMIT")
    check("a refused @GIT_COMMIT queues no review", "[COMMITTED]" not in out and waiting_reviews(p.base) == before == [], "%s\nbefore: %s\nafter: %s" % (out, before, waiting_reviews(p.base)))
    check("and the chat hears its recommendation was not saved", "[NOT RECOMMENDED]" in out, out)


def commit_while_answering(p):
    out = p.commit("b.txt", "first", "@DESK --recommend k | first")
    first = waiting_reviews(p.base)
    check("a commit queues its review", len(first) == 1, out)
    if not first:
        return
    claim = first[0][0][:-5] + ".done.json.claim"
    holder = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(60)"])
    with open(claim, "w") as f:
        f.write(str(holder.pid))
    try:
        out = p.commit("c.txt", "second", "@DESK --recommend k | second")
        check("a commit that lands while the owner answers a review gets a review of its own", len(waiting_reviews(p.base)) == 2, out)
    finally:
        holder.kill()
        holder.wait()
    # Comment: the tab writes 'answered' into the item at the key and the runner's claim follows about a second later; a commit in that gap gets its own review too
    # the first review's answer ended: it gets its result, and its claim goes
    with open(first[0][0][:-5] + ".done.json", "w") as f:
        json.dump({"state": "ran", "exit": 0, "at": time.time()}, f)
    os.remove(claim)
    left = waiting_reviews(p.base)
    if len(left) != 1:
        check("one review waits after the first answer ended", False, left)
        return
    path, it = left[0]
    it["answered"] = "the key came 1.0s after the script showed"
    with open(path, "w", encoding="utf-8") as f:
        json.dump(it, f)
    out = p.commit("d.txt", "third", "@DESK --recommend k | third")
    check("a commit between the owner's key and the runner's claim gets a review of its own", len(waiting_reviews(p.base)) == 2, "%s\n%s" % (out, waiting_reviews(p.base)))


def y_beside_trust(p):
    p.write("b.txt", "x\n")
    out = p.chat("@SCOPE work | b.txt", "@DESK --recommend y | lets the worker go on", "@DESK --trust helper", "@GIT_COMMIT fix: b", "/b.txt", "@END_GIT_COMMIT", "@DESK --recommend k | tested")
    check("a y beside '@DESK --trust <session>' is not refused with the review's keys", "--recommend <k|c|p|d>" not in out, out)
    asks = [it for _, it in items(p.base) if it.get("argv", [])[:2] == ["--trust", "helper"]]
    check("it shows under that question's keys", bool(asks) and (asks[0].get("recommend") or {}).get("key") == "y", asks or out)


def rename_and_holder(p):
    out = p.chat("@SESSION_NAME lead-dev | fits the role", "@DESK --recommend y | the name fits")
    check("'@SESSION_NAME' beside '@DESK --recommend' runs and says so", "lead-dev" in out and ("RENAME" in out or "renaming" in out), out)
    out = p.chat("@GIT_HOLDER take", "@DESK --recommend y | this chat merges")
    check("'@GIT_HOLDER take' beside '@DESK --recommend' runs and says so", "git" in out.lower() and ("holder" in out.lower() or "--git-holder" in out), out)


def unfitting(p):
    out = p.chat("@DESK --recommend y | nothing asks", "@LIST_DIR /")
    check("a recommendation that fits no request is named in one line", out.count("[NOT RECOMMENDED]") == 1 and "fits no request" in out, out)
    check("and the rest of the script still runs", "a.txt" in out, out)


for title, body in (("empty", empty_checkpoint), ("both lines", recommend_waits_for_no_review_twice), ("answered", one_review_with_both_lines), ("refused", refused_commit),
                    ("while answering", commit_while_answering), ("y beside trust", y_beside_trust), ("rename and holder", rename_and_holder), ("unfitting", unfitting)):
    scenario(title, body)
print("review once: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
