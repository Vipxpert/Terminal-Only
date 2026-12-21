# /llm_harness/tests/sandbox_git_identity_test.py
"""Sandbox git identity test for llm_harness: a trusted @RUN's docker exec carries the user's git name and email, so commits made inside the container work; checked by calling the real sandbox_args with Docker stubbed out."""
import importlib.util, os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")


def main():
    # Comment (invariant): a sandboxed @RUN gets core.autocrlf through GIT_CONFIG_* (the fix this test checks), so the test's own git calls must not inherit it
    for k in [k for k in os.environ if k.startswith("GIT_CONFIG_")]:
        del os.environ[k]
    repo = tempfile.mkdtemp(prefix="harness-sbident-")
    subprocess.run(["git", "init", "-q", repo], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    subprocess.run(["git", "-C", repo, "config", "user.name", "Tess Ter"])
    subprocess.run(["git", "-C", repo, "config", "user.email", "tess@example.com"])
    # Comment (constraint): Git for Windows sets core.autocrlf=true in its system config, so 'no autocrlf here' holds only once the repo says false itself
    subprocess.run(["git", "-C", repo, "config", "core.autocrlf", "false"])
    try:
        spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
        h = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(h)
    except (ImportError, FileNotFoundError):
        print("SKIP sandbox git identity (in-process; the Rust test suite_ports_sandbox::sandbox_git_identity has these checks)")
        sys.exit(0)
    h.docker_run = lambda args, timeout: (0, "true ")
    here = os.getcwd()
    os.chdir(repo)
    try:
        args, why = h.sandbox_args({"container": "c1"}, "git commit", 5)
    finally:
        os.chdir(here)
    results = []

    def check(name, ok, detail):
        results.append(ok)
        print("%s %s" % ("PASS" if ok else "FAIL", name))
        if not ok:
            print("    %r" % (detail,))

    check("a sandbox @RUN carries the user's git name and email", not why and "GIT_AUTHOR_NAME=Tess Ter" in args and "GIT_COMMITTER_EMAIL=tess@example.com" in args and args.index("c1") > args.index("GIT_AUTHOR_NAME=Tess Ter"), (args, why))
    check("no autocrlf here, so none is passed", "GIT_CONFIG_KEY_0=core.autocrlf" not in args, args)
    subprocess.run(["git", "-C", repo, "config", "core.autocrlf", "true"])
    os.chdir(repo)
    try:
        args, why = h.sandbox_args({"container": "c1"}, "git status", 5)
    finally:
        os.chdir(here)
    env = [args[i + 1] for i, x in enumerate(args[:-1]) if x == "-e"]
    check("this machine's autocrlf reaches the container as input", all(e in env for e in ("GIT_CONFIG_COUNT=1", "GIT_CONFIG_KEY_0=core.autocrlf", "GIT_CONFIG_VALUE_0=input")), env)
    # Comment: a Windows checkout seen from Linux: LF in the commit, CRLF on disk, the index holding the CRLF file's size and a stat the container does not match (git compares content only when the size is unchanged)
    path = os.path.join(repo, "a.txt")
    with open(path, "wb") as f:
        f.write(b"one\r\ntwo\r\n")
    subprocess.run(["git", "-C", repo, "add", "a.txt"])
    subprocess.run(["git", "-C", repo, "commit", "-q", "-m", "lf"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    subprocess.run(["git", "-C", repo, "config", "core.autocrlf", "false"])
    st = os.stat(path)
    os.utime(path, (st.st_atime + 100, st.st_mtime + 100))
    plain = subprocess.run(["git", "-C", repo, "status", "--short"], stdout=subprocess.PIPE).stdout.decode().strip()
    genv = dict(os.environ, **dict(e.split("=", 1) for e in env if e.startswith("GIT_CONFIG_")))
    fixed = subprocess.run(["git", "-C", repo, "status", "--short"], stdout=subprocess.PIPE, env=genv).stdout.decode().strip()
    check("with it a CRLF copy of an LF commit is not changed (and without it, it is)", plain and not fixed, (plain, fixed))
    sys.exit(0 if all(results) else 1)


if __name__ == "__main__":
    main()
