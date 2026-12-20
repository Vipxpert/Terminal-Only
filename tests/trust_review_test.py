# /llm_harness/tests/trust_review_test.py
"""Trust-review test for llm_harness: --trust review is the user's one screen for trusted work; it lists the checkpoint and earlier discarded trust branches, then reads a choice (keep, discard, roll back to a listed commit, merge or delete earlier work) and asks again."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-review-home-"))
RESULTS = []
USER = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_NO_PROMPT")}
AGENT = dict(USER, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1")


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def main():
    tw = tempfile.mkdtemp(prefix="harness-review-")
    git = lambda *a: subprocess.run(["git"] + list(a), cwd=tw, stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout.decode("utf-8", "replace")
    git("init", "-q")
    git("config", "user.email", "t@example.com")
    git("config", "user.name", "t")
    with open(os.path.join(tw, "a.txt"), "w") as f:
        f.write("line 0\n")
    git("add", "-A")
    git("commit", "-qm", "init")
    base = git("rev-parse", "--abbrev-ref", "HEAD").strip()

    def trust(answers, *a, env=None):
        p = subprocess.run([sys.executable, HARNESS, "--workspace", tw, "--trust"] + list(a), input=answers.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=env or USER)
        return p.stdout.decode("utf-8", "replace").replace("\r", "")

    def work(n, tag="work"):
        for i in range(1, n + 1):
            with open(os.path.join(tw, "a.txt"), "a") as f:
                f.write("%s %d\n" % (tag, i))
            p = subprocess.run([sys.executable, HARNESS], input=("@SCRIPT [C: review %s %d]\n@WORKSPACE %s\n@SESSION alpha | alpha\n@GIT_COMMIT fix: %s %d\n/a.txt\n@END_GIT_COMMIT\n@DESK --recommend k | test\n" % (tag, i, tw, tag, i)).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=AGENT)
            if ("fix: %s %d" % (tag, i)) not in git("log", "-1", "--format=%s"):
                print("    commit did not land: " + p.stdout.decode("utf-8", "replace").split("=== THIS SESSION")[0][-900:])

    subprocess.run([sys.executable, HARNESS], input=("@SCRIPT [C: review claim]\n@WORKSPACE %s\n@SESSION alpha | alpha\n@GREP line\n" % tw).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=AGENT)
    trust("", "alpha")
    work(3)
    out = trust("q\n", "review")
    check("review numbers the commits, newest first, down to 0 for the start", "  3) " in out and "fix: work 3" in out and "  0) the start" in out, out)
    check("review offers keep, discard and rollback as choices, not as flags", "keep it (merge" in out and "discard it" in out and "roll back to commit n" in out and "--trust keep" not in out, out)
    out = trust("", "review", env=dict(USER, LLM_HARNESS_NO_PROMPT="1"))
    check("with prompts off the review only lists, naming its choices on one line for the desk tab", "to choose: k keep it" in out and "choose:" not in out.replace("to choose:", ""), out)
    out = trust("r 1\nq\n", "review")
    check("r 1 rolls back to the first commit and drops the later ones onto a backup branch", "ROLLED BACK" in out and "fix: work 2" not in git("log", "--format=%s") and "before-rollback" in git("branch"), out)
    check("the review asks again after a choice and lists the backup as earlier work", out.count("choose:") == 2 and "EARLIER TRUSTED WORK" in out and "before-rollback" in out, out)
    out = trust("", "review", env=dict(USER, LLM_HARNESS_REVIEW_CHOICE="d"))
    check("d given by the desk tab discards once and ends: back on the user's branch, the work kept on its branch", git("rev-parse", "--abbrev-ref", "HEAD").strip() == base and "DISCARDED" in out and out.count("choose:") == 1 and "fix: work 1" not in git("log", "--format=%s"), out)
    out = trust("q\n", "review")
    check("with no checkpoint the review still lists discarded work", "no checkpoint in this project now" in out and "b1) trust/alpha-" in out and "merge that work" in out, out)
    old = [l for l in out.splitlines() if l.strip().startswith("b") and "before-rollback" not in l and "trust/alpha-" in l]
    idx = old[0].strip().split(")")[0] if old else "b1"
    out = trust("m %s\nq\n" % idx, "review")
    check("m merges an earlier discarded checkpoint into the user's branch", "KEPT:" in out and "fix: work 1" in git("log", "--format=%s"), out)
    out = trust("x b1\nn\nq\n", "review")
    check("x asks first and n changes nothing", "for good? y/n" in out and "Nothing changed." in out and "before-rollback" in git("branch"), out)
    out = trust("x b1\ny\nq\n", "review")
    check("x then y deletes the branch for good", "DELETED: branch" in out and "before-rollback" not in git("branch"), out)
    out = trust("", "review", env=dict(USER, LLM_HARNESS_NO_PROMPT="1"))
    check("with prompts off the review only lists", "choose:" not in out, out)
    trust("", "alpha")
    work(1, "kept")
    out = trust("k\nq\n", "review")
    check("k keeps: the trusted work is merged into the user's branch", "KEPT:" in out and git("rev-parse", "--abbrev-ref", "HEAD").strip() == base and "fix: kept 1" in git("log", "--format=%s"), out)
    trust("", "alpha")
    work(1, "again")
    out = trust("q\n", "review")
    check("while the chat is trusted the review offers c", "\n    k      keep it (merge into master)\n    c      keep it and go on trusting alpha" in out, out)
    out = trust("c\nq\n", "review")
    check("c ends the review instead of asking about the new, empty checkpoint", out.count("choose:") == 1, out)
    check("c keeps the work and trusts the chat again on a new checkpoint", "KEPT:" in out and "TRUST for" in out and "fix: again 1" in git("log", base, "--format=%s") and git("rev-parse", "--abbrev-ref", "HEAD").strip().startswith("trust/alpha-"), out)
    work(1, "touched")
    with open(os.path.join(tw, "a.txt"), "a") as f:
        f.write("not committed\n")
    with open(os.path.join(tw, "stray.txt"), "w") as f:
        f.write("a run's leftover output\n")
    out = trust("k\nq\n", "review")
    check("a keep refused for uncommitted tracked changes leaves trust on", "[REFUSED] there are uncommitted changes to tracked files" in out and "[TRUST OFF]" not in out and git("rev-parse", "--abbrev-ref", "HEAD").strip().startswith("trust/alpha-"), out)
    git("checkout", "--", "a.txt")
    remote = tempfile.mkdtemp(prefix="harness-review-remote-")
    subprocess.run(["git", "init", "-q", "--bare", remote], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    git("remote", "add", "origin", remote)
    work(1, "pushed")
    out = trust("p\nq\n", "review")
    pushed = subprocess.run(["git", "--git-dir", remote, "log", "--format=%s", base], stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout.decode("utf-8", "replace")
    check("p keeps the work, pushes it and trusts the chat again", "KEPT:" in out and "[PUSHED]" in out and "fix: pushed 1" in pushed and "TRUST for" in out and out.count("choose:") == 1, out)
    other = tempfile.mkdtemp(prefix="harness-review-other-")
    subprocess.run(["git", "clone", "-q", "--branch", base, remote, other], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    with open(os.path.join(other, "b.txt"), "w") as f:
        f.write("pushed from elsewhere\n")
    for a in (["add", "b.txt"], ["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-qm", "remote work"], ["push", "-q", "origin", base]):
        subprocess.run(["git"] + a, cwd=other, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    work(1, "rejected")
    out = trust("p\nq\n", "review")
    check("p whose push is rejected keeps the work but leaves trust off on the user's branch", "KEPT:" in out and "[PUSH REJECTED]" in out and "[TRUST LEFT OFF]" in out and "TRUST for" not in out and git("rev-parse", "--abbrev-ref", "HEAD").strip() == base, out)
    trust("", "alpha")
    git("remote", "remove", "origin")
    trust("", "off")
    out = trust("", "show")
    check("--trust show no longer advertises keep, discard or rollback flags", "--trust keep" not in out and "rollback <commit>" not in out, out)
    with open(os.path.join(tw, "harness.py"), "w") as f:
        f.write("# a stand-in harness that differs from the installed one\n")
    with open(os.path.join(tw, "run.sh"), "w") as f:
        f.write('echo installed > "$(dirname "$0")/installed.txt"\n')
    with open(os.path.join(tw, "run.cmd"), "w") as f:
        f.write('@echo installed>"%~dp0installed.txt"\r\n')
    git("add", "harness.py", "run.sh", "run.cmd")
    git("commit", "-qm", "stand-in harness folder")
    out = trust("k\nq\n", "review", env=dict(USER, LLM_HARNESS_SOURCE=tw))
    # Comment (decision): since 2026-12-19 a keep judges the install by the installed files themselves, and this stand-in launcher only writes installed.txt, so the keep rightly reports NOT INSTALLED; what this check owns is that the keep ran the folder's own launcher
    check("a keep in the folder the install comes from runs that folder's install", "installing the kept harness" in out and os.path.isfile(os.path.join(tw, "installed.txt")), out)
    print("trust review: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    check("an untracked leftover file did not block the keep and stays in place", os.path.isfile(os.path.join(tw, "stray.txt")), out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
