# /llm_harness/tests/sandbox_worktree_git_test.py
"""Worktree git in the sandbox test: a swarm worker's checkout is a git worktree whose .git file names the main repository's folder by its path on this machine, which a Linux container cannot open; sandbox_git_mounts gives the container the main git folder read-only at a fixed path and a .git file pointing there, and sandbox_start uses it in place of the plain .git mount. The container's view is emulated with a link at the mount path and a copy of the worktree; Docker itself is faked. Imports the given harness."""
import importlib.util, os, shutil, subprocess, sys, tempfile

_REPO_HARNESS = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "harness.py")
HARNESS = sys.argv[1] if len(sys.argv) > 1 else (_REPO_HARNESS if os.path.isfile(_REPO_HARNESS) else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[:1500])


def git(cwd, *args):
    p = subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "init.defaultBranch=main"] + list(args), cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    return p.returncode, p.stdout.decode("utf-8", "replace").strip()


def main():
    try:
        spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
        h = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(h)
    except (ImportError, FileNotFoundError):
        print("SKIP sandbox worktree git (in-process; the Rust test suite_ports_sandbox::sandbox_worktree_git has these checks)")
        sys.exit(0)
    base = os.path.realpath(tempfile.mkdtemp(prefix="harness-wtgit-"))
    proj = os.path.join(base, "proj")
    os.makedirs(proj)
    git(proj, "init", "-q")
    with open(os.path.join(proj, "a.txt"), "w") as f:
        f.write("a\n")
    git(proj, "add", "a.txt")
    git(proj, "commit", "-q", "-m", "first")
    wt = os.path.join(base, "proj.swarm", "w1")
    code, out = git(proj, "worktree", "add", "-q", "-b", "swarm/lead/w1", wt)
    check("setup: a worktree is made", code == 0 and os.path.isfile(os.path.join(wt, ".git")), out)
    check("an ordinary checkout needs no extra mount", h.sandbox_git_mounts(proj) == [], h.sandbox_git_mounts(proj))
    mount = os.path.join(base, "gitcommon")
    common = os.path.realpath(os.path.join(proj, ".git"))
    shim = os.path.join(common, "worktrees", "w1", "terminal-only", "sandbox.git")
    args = h.sandbox_git_mounts(wt, mount)
    check("a worktree gets the main git folder read-only at the mount path and a .git file over its own", args == ["-v", "%s:%s:ro" % (common, mount), "-v", "%s:/work/.git:ro" % shim], args)
    text = open(shim).read() if os.path.isfile(shim) else ""
    check("that .git file points into the mount", text == "gitdir: %s/worktrees/w1\n" % mount, text)
    if os.name == "nt":
        print("SKIP the container view (a directory link needs rights on Windows; the sandbox is Linux)")
    else:
        os.symlink(common, mount)
        view = os.path.join(base, "view")
        shutil.copytree(wt, view, ignore=shutil.ignore_patterns(".git"))
        shutil.copy(shim, os.path.join(view, ".git"))
        code, out = git(view, "rev-parse", "--abbrev-ref", "HEAD")
        check("in the container's view git finds the worker's branch", code == 0 and out == "swarm/lead/w1", out)
        code, out = git(view, "status", "--porcelain")
        check("and sees a clean tree", code == 0 and out == "", out)
        code, out = git(view, "log", "-1", "--format=%s")
        check("and its history", code == 0 and out == "first", out)
    calls, here = [], os.getcwd()
    real = (h.docker_run, h.docker_installed, h.docker_up)
    try:
        h.docker_installed = lambda: True
        h.docker_up = lambda wait: (True, "")
        # the mount check lists /work after the start (main's 3b61e16); a working mount shows the worktree's own entries
        h.docker_run = lambda a, timeout=60: calls.append(a) or (0, " ".join(os.listdir(os.getcwd())) if a[:1] == ["exec"] and a[-2:] == ["-A", "/work"] else "")
        os.chdir(wt)
        err = h.sandbox_start("python:3.12")
    finally:
        h.docker_run, h.docker_installed, h.docker_up = real
        os.chdir(here)
    run = next((a for a in calls if a[:1] == ["run"]), [])
    mounts = [run[i + 1] for i, x in enumerate(run[:-1]) if x == "-v"]
    git_mounts = [m for m in mounts if ":/work/.git:" in m]
    check("sandbox_start in a worktree mounts one .git, the one that points into the mount", err is None and git_mounts == ["%s:/work/.git:ro" % shim], (err, mounts))
    check("and the main git folder read-only at /gitcommon", "%s:/gitcommon:ro" % common in mounts, mounts)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
