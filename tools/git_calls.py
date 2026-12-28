# /llm_harness/tools/git_calls.py
"""Counts the git commands one harness run starts, in a throwaway project shaped like a real one (worktrees whose folder is gone, several sessions, an edit and a command). Git on a network drive costs about half a second a call, so the count is the wait.

python3 tools/git_calls.py <harness program> [seconds each git call is held]
"""
import collections, json, os, shutil, stat, subprocess, sys, tempfile, time

PROG, DELAY = os.path.abspath(sys.argv[1]), float(sys.argv[2]) if len(sys.argv) > 2 else 0.0
REAL = shutil.which("git")


def main():
    base = tempfile.mkdtemp(prefix="git-calls-")
    ws, home, bin_, log = (os.path.join(base, n) for n in ("proj", "home", "bin", "log"))
    os.makedirs(home)
    os.makedirs(bin_)
    wrap = os.path.join(bin_, "git")
    with open(wrap, "w") as f:
        f.write('#!/bin/sh\necho "$*" >> %s\nsleep %s\nexec %s "$@"\n' % (log, DELAY, REAL))
    os.chmod(wrap, os.stat(wrap).st_mode | stat.S_IXUSR)
    git = lambda *a: subprocess.run([REAL, "-C", ws, "-c", "user.name=t", "-c", "user.email=t@example.com"] + list(a), check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    subprocess.run([REAL, "init", "-q", "-b", "main", ws], check=True)
    for n in ("a.py", "b.py"):
        with open(os.path.join(ws, n), "w") as f:
            f.write("x = 1\n")
    git("config", "user.name", "t")
    git("config", "user.email", "t@example.com")
    git("add", "-A")
    git("commit", "-qm", "start")
    for i in range(4):
        gone = os.path.join(base, "gone%d" % i)
        git("worktree", "add", "-q", "-b", "swarm/%d" % i, gone)
        with open(os.path.join(gone, "a.py"), "a") as f:
            f.write("y = %d\n" % i)
        subprocess.run([REAL, "-C", gone, "commit", "-qam", "unmerged %d" % i], check=True)
        shutil.rmtree(gone)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_", "CLAUDE", "CODEX", "GIT_"))}
    env.update(HOME=home, LLM_HARNESS_HOME=home, LLM_SKIP_DOCKER="1", LLM_HARNESS_FETCH="0", LLM_HARNESS_NO_COPY="1", PATH=bin_ + os.pathsep + env["PATH"])

    def run(what, *lines, show=False):
        open(log, "w").close()
        t = time.time()
        p = subprocess.run([PROG, "--engine"], input="\n".join(["@SESSION dev | t", "@WORKSPACE " + ws] + list(lines)) + "\n", env=env, cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=110)
        took = time.time() - t
        with open(log) as f:
            calls = f.read().splitlines()
        print("%-34s %3d git calls, %3d different, %5.1f s" % (what, len(calls), len(set(calls)), took), flush=True)
        if show:
            for c, n in collections.Counter(calls).most_common():
                print("    %2d x git %s" % (n, c[:150]))
        return p.stdout

    for i in range(6):
        run_name = "other%d" % i
        subprocess.run([PROG, "--engine"], input="@SESSION %s | t\n@WORKSPACE %s\n@LIST_DIR /\n" % (run_name, ws), env=env, cwd=ws, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, text=True, timeout=110)
    run("first run", "@WORK_MODE solo", "@LIST_DIR /")
    run("read one folder", "@GREP x")
    out = run("claim, edit and run a command", "@SCOPE t | a.py", "@TEXT_REPLACE /a.py", "=== OLD ===", "x = 1", "=== NEW ===", "x = 2", "=== END ===", "@RUN echo hello", show=True)
    if "hello" not in out:
        print(out[-3000:])
    run("run a command", "@RUN echo again", show=True)
    shutil.rmtree(base, ignore_errors=True)


if __name__ == "__main__":
    main()
