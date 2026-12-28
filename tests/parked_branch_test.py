# /llm_harness/tests/parked_branch_test.py
"""Parked-branch footer test: a branch another clone pushed, with commits no local branch has, makes the footer print a PARKED line once fetched; a local branch that holds those commits, or no such branch, prints none. Temp repos with a local bare remote; nothing is fetched by the harness."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV.update(GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@t", GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@t", LLM_HARNESS_FETCH="off")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def git(ws, *args):
    subprocess.run(["git"] + list(args), cwd=ws, env=ENV, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def footer(ws):
    text = "@SCRIPT [P: parked test]\n@WORKSPACE %s\n@SESSION a | a work\n@LIST_DIR /\n" % ws
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180, env=ENV).stdout.decode("utf-8", "replace")


def write(ws, name, text):
    with open(os.path.join(ws, name), "w", newline="\n") as f:
        f.write(text)


def script(ws, body):
    text = "@SESSION a | a work\n@WORKSPACE %s\n%s\n" % (ws, body)
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180, env=ENV).stdout.decode("utf-8", "replace")


def replace(name, old, new):
    return "@SCOPE settle the merge | f.txt, g.txt\n@TEXT_REPLACE /%s\n=== OLD ===\n%s\n=== NEW ===\n%s\n=== END ===" % (name, old, new)


def allow_and_conflict():
    """A third branch that changed the same files: it holds back an ordinary edit, never the one that settles a conflict, and --allow-parked lifts it in a worktree too."""
    ws = tempfile.mkdtemp(prefix="harness-parked-merge-")
    git(ws, "init", "-q", "-b", "main")
    write(ws, "f.txt", "one\n")
    write(ws, "g.txt", "one\n")
    git(ws, "add", ".")
    git(ws, "commit", "-q", "-m", "first")
    for branch, files in (("x", ["f.txt"]), ("third", ["f.txt", "g.txt"])):
        git(ws, "switch", "-q", "-c", branch, "main")
        for name in files:
            write(ws, name, branch + "\n")
        git(ws, "commit", "-q", "-am", branch)
    tree = tempfile.mkdtemp(prefix="harness-parked-tree-") + "/wt"
    git(ws, "worktree", "add", "-q", "-b", "side", tree, "main")
    git(ws, "switch", "-q", "main")
    write(ws, "f.txt", "ours\n")
    git(ws, "commit", "-q", "-am", "ours")
    subprocess.run(["git", "merge", "x"], cwd=ws, env=ENV, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    out = script(ws, replace("g.txt", "one", "two"))
    check("while a merge is open, a file it did not touch is still held back for the third branch", "parked branch third" in out and open(os.path.join(ws, "g.txt")).read() == "one\n", out)
    out = script(ws, replace("f.txt", "<<<<<<< HEAD\nours\n=======\nx\n>>>>>>> x", "both"))
    left = open(os.path.join(ws, "f.txt")).read()
    check("the edit that settles the conflict is applied although the third branch changed that file", left.endswith("\nboth\n") and "<<<<" not in left, out)
    out = script(tree, replace("g.txt", "one", "two"))
    check("in a worktree the third branch holds the edit back as well", "parked branch third" in out, out)
    p = subprocess.run([sys.executable, HARNESS, "--allow-parked", "third"], cwd=tree, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180, env=ENV)
    said = p.stdout.decode("utf-8", "replace")
    check("--allow-parked runs in a worktree, where .git is a file", p.returncode == 0 and "[PARKED ALLOWED]" in said, said)
    out = script(tree, replace("g.txt", "one", "two"))
    check("and the next edit there goes through", open(os.path.join(tree, "g.txt")).read().endswith("\ntwo\n"), out)


def main():
    bare, here, other = (tempfile.mkdtemp(prefix="harness-parked-%s-" % n) for n in ("bare", "here", "other"))
    git(bare, "init", "-q", "--bare")
    git(here, "init", "-q", "-b", "main")
    open(os.path.join(here, "a.txt"), "w").write("a")
    git(here, "add", "a.txt")
    git(here, "commit", "-q", "-m", "first")
    git(here, "remote", "add", "origin", bare)
    git(here, "push", "-q", "-u", "origin", "main")
    out = footer(here)
    check("no branch elsewhere: no PARKED line", "=== PARKED" not in out, out)
    git(other, "clone", "-q", bare, ".")
    git(other, "switch", "-q", "-c", "wip/feature")
    open(os.path.join(other, "b.txt"), "w").write("half done")
    git(other, "add", "b.txt")
    git(other, "commit", "-q", "-m", "wip: half done")
    git(other, "push", "-q", "-u", "origin", "wip/feature")
    git(here, "fetch", "-q", "origin")
    out = footer(here)
    check("a fetched branch with commits no local branch has prints a PARKED line naming it", "=== PARKED: origin/wip/feature (1 commit(s)" in out and "nothing was fetched or switched" in out, out)
    git(here, "branch", "-q", "wip/feature", "origin/wip/feature")
    out = footer(here)
    check("once a local branch holds those commits the PARKED line is gone", "=== PARKED" not in out, out)
    git(here, "switch", "-q", "-c", "side")
    git(other, "switch", "-q", "main")
    open(os.path.join(other, "c.txt"), "w").write("on main")
    git(other, "add", "c.txt")
    git(other, "commit", "-q", "-m", "main moves on")
    git(other, "push", "-q", "origin", "main")
    git(here, "fetch", "-q", "origin")
    out = footer(here)
    check("on a branch with no upstream, new commits on another local branch's upstream are not PARKED", "=== PARKED" not in out, out)
    allow_and_conflict()
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
