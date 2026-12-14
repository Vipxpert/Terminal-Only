# /llm_harness/tests/trust_discard_leftovers_test.py
"""Trust-discard test for llm_harness: d in --trust review parks the chat's uncommitted work on the discarded branch, while files the user already had uncommitted when trust began, and that the chat left alone, stay in place on the user's branch."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-discard-home-"))
RESULTS = []
USER = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_NO_PROMPT")}
AGENT = dict(USER, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1")


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def main():
    tw = tempfile.mkdtemp(prefix="harness-discard-")
    git = lambda *a: subprocess.run(["git"] + list(a), cwd=tw, stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout.decode("utf-8", "replace")
    git("init", "-q")
    git("config", "user.email", "t@example.com")
    git("config", "user.name", "t")
    for name, text in (("a.txt", "line 0\n"), ("notes.txt", "mine 0\n")):
        with open(os.path.join(tw, name), "w") as f:
            f.write(text)
    git("add", "-A")
    git("commit", "-qm", "init")
    base = git("rev-parse", "--abbrev-ref", "HEAD").strip()
    os.makedirs(os.path.join(tw, "assets"))
    with open(os.path.join(tw, "assets", "logo.txt"), "w") as f:
        f.write("the user's own untracked file\n")
    with open(os.path.join(tw, "notes.txt"), "a") as f:
        f.write("mine 1, not committed\n")

    def run(script, env):
        p = subprocess.run([sys.executable, HARNESS], input=script.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env)
        return p.stdout.decode("utf-8", "replace").replace("\r", "")

    def trust(answers, *a):
        p = subprocess.run([sys.executable, HARNESS, "--workspace", tw, "--trust"] + list(a), input=answers.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=USER)
        return p.stdout.decode("utf-8", "replace").replace("\r", "")

    run("@SCRIPT [P: claim]\n@WORKSPACE %s\n@SESSION alpha | alpha\n@GREP line\n" % tw, AGENT)
    trust("", "alpha")
    br = git("rev-parse", "--abbrev-ref", "HEAD").strip()
    with open(os.path.join(tw, "a.txt"), "a") as f:
        f.write("work 1\n")
    out = run("@SCRIPT [C: work]\n@WORKSPACE %s\n@SESSION alpha | alpha\n@SCOPE alpha | a.txt, chat.txt\n@GIT_COMMIT fix: work 1\n/a.txt\n@END_GIT_COMMIT\n@DESK --recommend k | test\n" % tw, AGENT)
    check("the chat's commit lands on the checkpoint branch", br.startswith("trust/alpha-") and "fix: work 1" in git("log", "-1", "--format=%s"), out)
    out = run("@SCRIPT [N: stray]\n@WORKSPACE %s\n@SESSION alpha | alpha\n@NEW_FILE /chat.txt\nthe chat's uncommitted file\n@END_NEW_FILE\n" % tw, AGENT)
    check("the chat leaves a file of its own uncommitted", os.path.isfile(os.path.join(tw, "chat.txt")), out)
    out = trust("d\nq\n", "review")
    check("d discards back to the user's branch", git("rev-parse", "--abbrev-ref", "HEAD").strip() == base and "DISCARDED" in out, out)
    check("the user's untracked file stays in place, untracked", os.path.isfile(os.path.join(tw, "assets", "logo.txt")) and "?? assets/logo.txt" in git("status", "--porcelain", "-uall"), out + git("status", "--porcelain", "-uall"))
    with open(os.path.join(tw, "notes.txt")) as f:
        notes = f.read()
    check("the user's uncommitted change to a tracked file stays in place", "mine 1, not committed" in notes and " M notes.txt" in git("status", "--porcelain"), notes + git("status", "--porcelain"))
    check("the discard names what it left in place", "left in place" in out and "assets/logo.txt" in out, out)
    parked = git("show", "--name-only", "--format=%s", br)
    check("the chat's uncommitted file is parked on the discarded branch, the user's files are not", "wip: uncommitted trusted work" in parked and "chat.txt" in parked and "logo.txt" not in parked and "notes.txt" not in parked and not os.path.isfile(os.path.join(tw, "chat.txt")), parked)
    print("\n%d passed, %d failed" % (RESULTS.count(True), RESULTS.count(False)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
