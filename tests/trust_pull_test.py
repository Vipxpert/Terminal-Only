# /llm_harness/tests/trust_pull_test.py
"""Trusted-pull test for llm_harness: a trusted auto-shell chat brings in the user's own pushed commits with a plain @GIT_PULL, fast-forwarding its empty checkpoint branch and the user's branch it started from, so the review still lists only the chat's own work; a merge or rebase pull is refused, and so is a plain one once the checkpoint holds commits of its own, with nothing changed."""
import os, subprocess, sys, tempfile
from harness_source import is_rust

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
# Comment (constraint): trust is kept in the per-user home, so a standalone run gets a private one before any environment below is copied from os.environ
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-tpull-home-"))
RESULTS = []
COUNT = [0]
AGENT = dict(os.environ, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1")
USER = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def git(cwd, *a):
    return subprocess.run(["git"] + list(a), cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout.decode("utf-8", "replace")


def put(path, text):
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)


def run(ws, *lines):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [C: tpull %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION alpha | alpha work"] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=AGENT)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def run_user(ws, *lines):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [G: tpull %d]" % COUNT[0], "@WORKSPACE " + ws] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=USER)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def trust(ws, answers, *a):
    p = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--trust"] + list(a), input=answers.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=USER)
    return p.stdout.decode("utf-8", "replace")


def main():
    root = tempfile.mkdtemp(prefix="harness-tpull-")
    remote, tw, other = (os.path.join(root, n) for n in ("remote.git", "work", "other"))
    git(root, "init", "-q", "--bare", remote)
    git(root, "clone", "-q", remote, tw)
    for d in (tw,):
        git(d, "config", "user.email", "t@example.com")
        git(d, "config", "user.name", "t")
    put(os.path.join(tw, "a.txt"), "first line here\n")
    git(tw, "add", "-A")
    git(tw, "commit", "-qm", "init")
    git(tw, "push", "-q", "-u", "origin", "HEAD")
    base = git(tw, "rev-parse", "--abbrev-ref", "HEAD").strip()
    git(root, "clone", "-q", remote, other)
    git(other, "config", "user.email", "o@example.com")
    git(other, "config", "user.name", "o")
    run(tw, "@GREP first line")
    out = trust(tw, "", "alpha")
    check("trust starts a checkpoint branch", git(tw, "rev-parse", "--abbrev-ref", "HEAD").strip().startswith("trust/alpha-"), out)
    put(os.path.join(other, "b.txt"), "from github\n")
    git(other, "add", "-A")
    git(other, "commit", "-qm", "docs: edited on github")
    git(other, "push", "-q")
    out = run(tw, "@GIT_PULL")
    check("a trusted chat's plain @GIT_PULL fast-forwards its empty checkpoint", "[PULLED]" in out and os.path.exists(os.path.join(tw, "b.txt")), out)
    check("it stays on the checkpoint branch", git(tw, "rev-parse", "--abbrev-ref", "HEAD").strip().startswith("trust/alpha-"), out)
    check("the user's branch moves with it", "docs: edited on github" in git(tw, "log", base, "--format=%s"), git(tw, "log", "--all", "--oneline"))
    out = trust(tw, "q\n", "review")
    check("the review does not list the pulled commit as the chat's work", "docs: edited on github" not in out, out)
    out = run(tw, "@GIT_PULL")
    check("a second pull is already up to date", "already up to date" in out, out)
    out = run(tw, "@GIT_PULL rebase")
    check("a rebase pull still waits for the user", "only commits, folds and @GIT_PULL (a fast-forward, or a clean merge) run from this chat" in out, out)
    put(os.path.join(other, "d.txt"), "user pull\n")
    git(other, "add", "-A")
    git(other, "commit", "-qm", "docs: pulled by the user")
    git(other, "push", "-q")
    out = run_user(tw, "@GIT_PULL")
    check("the user's own @GIT_PULL on the empty checkpoint branch pulls the user's branch's upstream", "[PULLED]" in out and os.path.exists(os.path.join(tw, "d.txt")) and "docs: pulled by the user" in git(tw, "log", base, "--format=%s"), out)
    run(tw, "@SCOPE w | a.txt", "@FILE /a.txt", "@HUNK TOP | e", "=== OLD ===", "first line here", "=== NEW ===", "changed line", "=== END ===")
    out = run(tw, "@GIT_COMMIT fix: trusted change", "/a.txt", "@END_GIT_COMMIT", "@DESK --recommend k | test")
    check("the trusted chat commits on its checkpoint", git(tw, "log", "-1", "--format=%s").strip() == "fix: trusted change", out)
    put(os.path.join(other, "c.txt"), "again\n")
    git(other, "add", "-A")
    git(other, "commit", "-qm", "docs: second github edit")
    git(other, "push", "-q")
    out = run(tw, "@GIT_PULL merge")
    check("with commits of its own the checkpoint is not merged or rebased", "[PULL REFUSED]" in out and "holds 1 commit(s) of its own" in out and not os.path.exists(os.path.join(tw, "c.txt")), out)
    trust(tw, "c\nq\n", "review")
    check("after a keep the user's branch is ahead of its upstream and the checkpoint is empty", git(tw, "rev-parse", "--abbrev-ref", "HEAD").strip().startswith("trust/alpha-") and "fix: trusted change" in git(tw, "log", base, "--format=%s"), git(tw, "log", "--all", "--oneline"))
    out = run(tw, "@GIT_PULL")
    check("a diverged branch is not fast-forwarded, and the refusal says a clean merge is possible", "[PULL REFUSED]" in out and "@GIT_PULL merge" in out and not os.path.exists(os.path.join(tw, "c.txt")), out)
    out = run(tw, "@GIT_PULL merge")
    check("'@GIT_PULL merge' merges cleanly on the checkpoint and moves the user's branch", "[PULLED] merged" in out and os.path.exists(os.path.join(tw, "c.txt")) and "docs: second github edit" in git(tw, "log", base, "--format=%s"), out)
    out = trust(tw, "q\n", "review")
    check("the review after a merge pull lists none of the merged commits", "docs: second github edit" not in out and "fix: trusted change" not in out, out)
    put(os.path.join(other, "a.txt"), "github side\n")
    git(other, "commit", "-qam", "docs: conflicting edit")
    git(other, "push", "-q")
    steps = [run(tw, "@SCOPE w | a.txt", "@FILE /a.txt", "@HUNK TOP | e", "=== OLD ===", "changed line", "=== NEW ===", "local side", "=== END ===")]
    steps.append(run(tw, "@GIT_COMMIT fix: local side", "/a.txt", "@END_GIT_COMMIT", "@DESK --recommend k | test"))
    steps.append(trust(tw, "c\nq\n", "review"))
    out = run(tw, "@GIT_PULL merge")
    said = lambda text: "\n".join(l for l in text.splitlines() if any(k in l for k in ("PULL", "REFUSED", "COMMIT", "KEPT", "[OK", "FAIL", "HELD")))
    check("a merge that would conflict is refused and names the file", "[PULL REFUSED]" in out and "conflict in: a.txt" in out and open(os.path.join(tw, "a.txt")).read().endswith("local side\n"), "\n--\n".join([said(s) for s in steps] + [said(out), repr(open(os.path.join(tw, "a.txt")).read()), git(tw, "log", "--all", "--oneline", "--graph")]))
    out = run_user(tw, "@GIT_PULL")
    check("the user's refused pull on a checkpoint branch says why and that the review returns to the user's branch", "[PULL REFUSED]" in out and "is the trust checkpoint branch" in out and "--trust review" in out and "no upstream to pull from (the first" not in out, out)
    if is_rust(HARNESS):
        for name, fname, text in (("side", "e.txt", "side branch\n"), ("side2", "a.txt", "side two\n")):
            wt = os.path.join(root, name)
            git(tw, "worktree", "add", "-q", "-b", name, wt)
            put(os.path.join(wt, fname), text)
            git(wt, "add", "-A")
            git(wt, "commit", "-qm", "feat: " + name)
        before = open(os.path.join(tw, "a.txt")).read()
        merge_lines = lambda text: "\n".join(l for l in text.splitlines() if "PULL" not in l and any(k in l for k in ("MERG", "REFUSED", "CONFLICT", "[OK", "FAIL", "DESK"))) or "\n".join(text.splitlines()[:14])
        out = run(tw, "@DESK --recommend k | tested\n@GIT_MERGE side")
        check("a trusted chat merges a local branch that merges cleanly", "[MERGED]" in out and os.path.exists(os.path.join(tw, "e.txt")), merge_lines(out))
        put(os.path.join(tw, "a.txt"), "chat side\n")
        out = run(tw, "@GIT_COMMIT fix: chat side", "/a.txt", "@END_GIT_COMMIT", "@DESK --recommend k | test")
        check("the chat commits its own change to a.txt", git(tw, "log", "-1", "--format=%s").strip() == "fix: chat side", merge_lines(out))
        before = open(os.path.join(tw, "a.txt")).read()
        out = run(tw, "@DESK --recommend k | tested\n@GIT_MERGE side2")
        check("a merge that would conflict still waits for the user", "[REFUSED]" in out and "a conflicting merge" in out and open(os.path.join(tw, "a.txt")).read() == before, merge_lines(out))
    trust(tw, "", "off")
    print("trusted pull: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
