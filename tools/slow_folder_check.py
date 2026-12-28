# /llm_harness/tools/slow_folder_check.py
"""Times what a harness run waits for in a project folder that lies on a network drive. It only reads.

python tools/slow_folder_check.py <project folder>
"""
import os, subprocess, sys, threading, time

LIMIT = 45


def timed(name, fn, out):
    t = time.time()
    try:
        r = fn()
    except Exception as e:
        r = type(e).__name__ + ": " + str(e)[:120]
    out[name] = (time.time() - t, r)


def together(jobs):
    """Every job at once, each with its own time, none past LIMIT."""
    out, ts = {}, []
    for name, fn in jobs:
        th = threading.Thread(target=timed, args=(name, fn, out), daemon=True)
        th.start()
        ts.append(th)
    end = time.time() + LIMIT
    for th in ts:
        th.join(max(0, end - time.time()))
    for name, _ in jobs:
        took, r = out.get(name, (LIMIT, "no answer in %d s" % LIMIT))
        print("  %6.2f s  %s -> %s" % (took, name, r), flush=True)


def git(ws, *a):
    env = dict(os.environ, GIT_OPTIONAL_LOCKS="0", GIT_TERMINAL_PROMPT="0")
    p = subprocess.run(["git", "-C", ws] + list(a), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=LIMIT, env=env)
    return "exit %d, %d line(s)" % (p.returncode, len(p.stdout.splitlines()))


def main():
    ws = sys.argv[1]
    common = os.path.join(ws, ".git")
    print("small reads, one after another:", flush=True)
    out = {}
    for name, fn in (("first look at the folder", lambda: os.path.isdir(ws)), ("the same look again", lambda: os.path.isdir(ws)), ("read .git/HEAD", lambda: len(open(os.path.join(common, "HEAD")).read())), ("git rev-parse HEAD", lambda: git(ws, "rev-parse", "HEAD")), ("git rev-parse HEAD again", lambda: git(ws, "rev-parse", "HEAD"))):
        timed(name, fn, out)
        print("  %6.2f s  %s -> %s" % (out[name][0], name, out[name][1]), flush=True)
    trees = os.path.join(common, "worktrees")
    jobs = []
    for n in sorted(os.listdir(trees)) if os.path.isdir(trees) else []:
        with open(os.path.join(trees, n, "gitdir")) as f:
            folder = os.path.dirname(f.read().strip())
        jobs.append(("%s at %s exists" % (n, folder), lambda p=folder: os.path.isdir(p)))
    print("each worker folder git still lists, all at once:", flush=True)
    together(jobs)
    print("git, on its own:", flush=True)
    together([("git worktree list", lambda: git(ws, "worktree", "list", "--porcelain")), ("git status", lambda: git(ws, "status", "--porcelain", "--untracked-files=no"))])
    os._exit(0)


if __name__ == "__main__":
    main()
