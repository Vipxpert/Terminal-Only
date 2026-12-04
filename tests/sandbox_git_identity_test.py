# /llm_harness/tests/sandbox_git_identity_test.py
"""Sandbox git identity test for llm_harness: a trusted @RUN's docker exec carries the user's git name and email, so commits made inside the container work; checked by calling the real sandbox_args with Docker stubbed out."""
import importlib.util, os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")


def main():
    repo = tempfile.mkdtemp(prefix="harness-sbident-")
    subprocess.run(["git", "init", "-q", repo], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    subprocess.run(["git", "-C", repo, "config", "user.name", "Tess Ter"])
    subprocess.run(["git", "-C", repo, "config", "user.email", "tess@example.com"])
    spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
    h = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(h)
    h.docker_run = lambda args, timeout: (0, "true ")
    here = os.getcwd()
    os.chdir(repo)
    try:
        args, why = h.sandbox_args({"container": "c1"}, "git commit", 5)
    finally:
        os.chdir(here)
    ok = not why and "GIT_AUTHOR_NAME=Tess Ter" in args and "GIT_COMMITTER_EMAIL=tess@example.com" in args and args.index("c1") > args.index("GIT_AUTHOR_NAME=Tess Ter")
    print("%s a sandbox @RUN carries the user's git name and email" % ("PASS" if ok else "FAIL"))
    if not ok:
        print("    args: %r why: %r" % (args, why))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
