# /llm_harness/tests/update_guard_test.py
"""The update guard (docs/plan-isolation.md milestone 2): before an update's pull, a user's clone of the harness with commits or changes of its own lists them and, at the user's yes, sets them aside on a backup branch (knowledge files copied to the knowledge inbox) and takes the update; a no skips the update and changes nothing; a contributor's clone and a clean one pull as before; run.sh holds the guard (it runs here, run.cmd is Windows-only)."""
import glob, os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def env(home, **extra):
    # Comment (constraint): the trust sandbox sets GIT_AUTHOR_* and GIT_COMMITTER_*, which would give every clone here the same identity
    e = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE_SESSION", "CODEX_", "OPENCODE_", "GIT_AUTHOR_", "GIT_COMMITTER_"))}
    e.update(LLM_HARNESS_HOME=home, **extra)
    return e


def git(ws, *args):
    return subprocess.run(["git", "-C", ws] + list(args), env=env(""), stdout=subprocess.PIPE, stderr=subprocess.DEVNULL).stdout.decode().strip()


def guard(ws, home, answer=None):
    extra = {} if answer is None else {"LLM_HARNESS_UPDATE_ANSWER": answer}
    p = subprocess.run([sys.executable, HARNESS, "--update-guard", ws], env=env(home, **extra), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60)
    return p.returncode, p.stdout.decode("utf-8", "replace")


def clone(base, bare, name):
    ws = os.path.join(base, name)
    subprocess.run(["git", "clone", "-q", bare, ws], env=env(""))
    git(ws, "config", "user.email", name + "@y")
    git(ws, "config", "user.name", name)
    return ws


def main():
    base = tempfile.mkdtemp(prefix="harness-guard-")
    home = os.path.join(base, "home")
    os.makedirs(home)
    seed, bare = os.path.join(base, "seed"), os.path.join(base, "bare.git")
    subprocess.run(["git", "init", "-q", "--bare", "-b", "main", bare])
    subprocess.run(["git", "init", "-q", "-b", "main", seed])
    git(seed, "config", "user.email", "owner@x")
    git(seed, "config", "user.name", "owner")
    for rel, text in (("harness.py", "# stand-in\n"), ("workflow_commands.txt", "rules\n"), ("run.cmd", "rem\n"), ("run.sh", "#!/bin/sh\n"), ("knowledge/a.txt", "# tech: a\n\n## shipped-one\ntags: a\n"), ("README.md", "v1\n")):
        os.makedirs(os.path.dirname(os.path.join(seed, rel)) or seed, exist_ok=True)
        open(os.path.join(seed, rel), "w").write(text)
    git(seed, "add", "-A")
    git(seed, "commit", "-qm", "v1")
    git(seed, "push", "-q", bare, "main")

    ws = clone(base, bare, "user")
    open(os.path.join(ws, "knowledge", "a.txt"), "a").write("\n## my-own-entry\ntags: a\n")
    git(ws, "commit", "-qam", "my knowledge")
    open(os.path.join(ws, "harness.py"), "a").write("# my tweak\n")
    open(os.path.join(seed, "README.md"), "w").write("v2\n")
    git(seed, "commit", "-qam", "v2")
    git(seed, "push", "-q", bare, "main")
    head = git(ws, "rev-parse", "HEAD")

    code, out = guard(ws, home, "n")
    check("a no skips the update (exit 3) and leaves the user's commits and changes as they are", code == 3 and "[NOT UPDATED]" in out and "commit" in out and "changed harness.py" in out and git(ws, "rev-parse", "HEAD") == head and "# my tweak" in open(os.path.join(ws, "harness.py")).read(), out)
    code, out = guard(ws, home)
    check("with no one at a terminal and no answer, the update is skipped", code == 3 and git(ws, "rev-parse", "HEAD") == head, out)

    code, out = guard(ws, home, "y")
    branch = (glob.glob(os.path.join(ws, ".git", "refs", "heads", "harness-local-*")) or [""])[0]
    name = os.path.basename(branch)
    kept = glob.glob(os.path.join(home, "kb_inbox", "a-kept-*.txt"))
    check("a yes sets the changes aside on a backup branch and takes the update", code == 0 and "[SET ASIDE]" in out and git(ws, "rev-parse", "HEAD") == git(ws, "rev-parse", "origin/main") and not git(ws, "status", "--porcelain", "-uno") and name and "# my tweak" in git(ws, "show", name + ":harness.py") and "my-own-entry" in git(ws, "show", name + ":knowledge/a.txt"), out)
    check("the user's knowledge entries are copied to the knowledge inbox, so they stay searchable", kept and "my-own-entry" in open(kept[0]).read(), (kept, out))

    ws2 = clone(base, bare, "dev")
    open(os.path.join(ws2, "README.md"), "a").write("dev work\n")
    git(ws2, "commit", "-qam", "dev work")
    subprocess.run([sys.executable, HARNESS, "--role", "contributor", ws2], env=env(home), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    head2 = git(ws2, "rev-parse", "HEAD")
    code, out = guard(ws2, home, "y")
    check("a contributor's clone is never asked and never reset", code == 0 and not out.strip() and git(ws2, "rev-parse", "HEAD") == head2, out)

    ws3 = clone(base, bare, "clean")
    code, out = guard(ws3, home)
    check("a clean clone pulls with no question", code == 0 and not out.strip(), out)

    ws4 = clone(base, bare, "empty-old-branch")
    subprocess.run([sys.executable, HARNESS, "--role", "contributor", ws4], env=env(home), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    git(ws4, "checkout", "-q", "-b", "trust/old-empty-session")
    code, out = guard(ws4, home)
    check("an empty leftover branch (even in a contributor clone) switches back to main before pulling", code == 0 and "[BRANCH]" in out and git(ws4, "rev-parse", "--abbrev-ref", "HEAD") == "main", out)

    ws5 = clone(base, bare, "ahead-old-branch")
    subprocess.run([sys.executable, HARNESS, "--role", "contributor", ws5], env=env(home), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    git(ws5, "checkout", "-q", "-b", "feat/other-work")
    open(os.path.join(ws5, "README.md"), "a").write("other branch work\n")
    git(ws5, "commit", "-qam", "other branch commit")
    code, out = guard(ws5, home, "n")
    check("a non-default branch with unmerged commits skips update on n instead of pulling the wrong branch", code == 3 and "[NOT UPDATED]" in out and git(ws5, "rev-parse", "--abbrev-ref", "HEAD") == "feat/other-work", out)
    code, out = guard(ws5, home, "y")
    check("a non-default branch with unmerged commits switches to main on y while keeping the old branch", code == 0 and "[BRANCH]" in out and git(ws5, "rev-parse", "--abbrev-ref", "HEAD") == "main" and bool(git(ws5, "rev-parse", "--verify", "feat/other-work")), out)

    git(ws5, "checkout", "-q", "feat/other-work")
    open(os.path.join(ws5, "README.md"), "a").write("dirty\n")
    code, out = guard(ws5, home, "y")
    check("a non-default branch with dirty changes refuses update instead of switching or pulling", code == 3 and "[NOT UPDATED]" in out and git(ws5, "rev-parse", "--abbrev-ref", "HEAD") == "feat/other-work", out)

    src = open(os.path.join(os.path.dirname(os.path.abspath(HARNESS)), "run.sh")).read() if os.path.isfile(os.path.join(os.path.dirname(os.path.abspath(HARNESS)), "run.sh")) else ""
    cmd = open(os.path.join(os.path.dirname(os.path.abspath(HARNESS)), "run.cmd")).read() if os.path.isfile(os.path.join(os.path.dirname(os.path.abspath(HARNESS)), "run.cmd")) else ""
    check("both launchers run the guard before the pull and no longer suggest reset --hard", (not src or ("--update-guard" in src and "reset --hard" not in src)) and (not cmd or ("--update-guard" in cmd and "reset --hard" not in cmd)))
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
