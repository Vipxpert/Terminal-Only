# /llm_harness/tests/history_lookup_test.py
"""A chat whose earlier messages cannot be read (every host but Claude Code) never makes a run read the project's history for them: on a network drive that cost 15 s."""
import os, shutil, stat, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RUN = [sys.executable, HARNESS] if HARNESS.endswith(".py") else [HARNESS, "--engine"]


def main():
    if os.name == "nt":
        print("SKIP the git stand-in is a shell script")
        return
    base = os.path.realpath(tempfile.mkdtemp(prefix="harness-history-"))
    ws, bin_, log = (os.path.join(base, n) for n in ("proj", "bin", "log"))
    os.makedirs(bin_)
    wrap = os.path.join(bin_, "git")
    with open(wrap, "w") as f:
        f.write('#!/bin/sh\necho "$*" >> %s\nexec %s "$@"\n' % (log, shutil.which("git")))
    os.chmod(wrap, os.stat(wrap).st_mode | stat.S_IXUSR)
    git = lambda *a: subprocess.run(["git", "-C", ws, "-c", "user.name=t", "-c", "user.email=t@example.com"] + list(a), check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    subprocess.run(["git", "init", "-q", "-b", "main", ws], check=True)
    git("commit", "-q", "--allow-empty", "-m", "start")
    git("checkout", "-q", "-b", "side")
    env = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "CODEX", "OPENCODE", "LLM_HARNESS_"))}
    env.update(HOME=base, LLM_HARNESS_HOME=os.path.join(base, "home"), PATH=bin_ + os.pathsep + env["PATH"])
    # Comment (constraint): without the rules file the footer ends before the step this test is about
    if not HARNESS.endswith(".py"):
        env["LLM_HARNESS_SELF"] = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "harness.py")
    p = subprocess.run(RUN, input="@SESSION dev | t\n@WORKSPACE %s\n@LIST_DIR /\n" % ws, env=env, cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=60)
    with open(log) as f:
        calls = f.read()
    bad = [c for c in calls.splitlines() if "--first-parent" in c or "--merges" in c]
    ok = "THIS SESSION: dev" in p.stdout and "=== L1 CONTRACT (standing" in p.stdout and not bad
    print("%s a run in a chat without a transcript leaves the history alone" % ("PASS" if ok else "FAIL"))
    shutil.rmtree(base, ignore_errors=True)
    if not ok:
        print("    %s\n%s" % (bad, p.stdout[-1500:]))
        sys.exit(1)


if __name__ == "__main__":
    main()
