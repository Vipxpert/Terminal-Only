# /llm_harness/tests/trust_keep_check_test.py
"""Keep-check test for llm_harness: k in --trust review runs the user's check command on what the base branch would hold after the merge, so work that passes alone but breaks once merged with a base that moved on is refused while trust stays on; the user can still keep it anyway, and a passing check keeps as before."""
import json, os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-keepcheck-home-"))
RESULTS = []
USER = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_NO_PROMPT")}
USER["LLM_HARNESS_CHECKS"] = os.path.join(tempfile.mkdtemp(prefix="harness-keepcheck-checks-"), "checks.json")
AGENT = dict(USER, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1")
CHECK_PY = "import glob, importlib, sys\nsys.path.insert(0, '.')\nfor f in sorted(glob.glob('*.py')):\n    if f != 'check.py':\n        importlib.import_module(f[:-3])\nprint('all modules import')\n"


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def main():
    tw = tempfile.mkdtemp(prefix="harness-keepcheck-")
    git = lambda *a, cwd=tw: subprocess.run(["git"] + list(a), cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout.decode("utf-8", "replace")

    def write(path, text):
        with open(path, "w") as f:
            f.write(text)

    git("init", "-q")
    git("config", "user.email", "t@example.com")
    git("config", "user.name", "t")
    write(os.path.join(tw, "mod.py"), "def old():\n    return 1\n")
    write(os.path.join(tw, "check.py"), CHECK_PY)
    git("add", "-A")
    git("commit", "-qm", "init")
    base = git("rev-parse", "--abbrev-ref", "HEAD").strip()
    # Comment (workaround): mod.py and use.py change to text of the same size within the same second, so a cached .pyc from an earlier run can look current; -B writes no cache
    with open(USER["LLM_HARNESS_CHECKS"], "w") as f:
        json.dump({os.path.normcase(os.path.realpath(tw)): {".py": "%s -B check.py" % sys.executable}}, f)

    def run(script):
        p = subprocess.run([sys.executable, HARNESS], input=script.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=AGENT)
        return p.stdout.decode("utf-8", "replace").replace("\r", "")

    def trust(answers, *a):
        p = subprocess.run([sys.executable, HARNESS, "--workspace", tw, "--trust"] + list(a), input=answers.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=USER)
        return p.stdout.decode("utf-8", "replace").replace("\r", "")

    def commit(path, text, msg):
        write(os.path.join(tw, path), text)
        return run("@SCRIPT [C: work]\n@WORKSPACE %s\n@SESSION alpha | alpha\n@SCOPE alpha | use.py\n@GIT_COMMIT %s\n/%s\n@END_GIT_COMMIT\n@DESK --recommend k | test\n" % (tw, msg, path))

    run("@SCRIPT [P: claim]\n@WORKSPACE %s\n@SESSION alpha | alpha\n@GREP old\n" % tw)
    trust("", "alpha")
    br = git("rev-parse", "--abbrev-ref", "HEAD").strip()
    out = commit("use.py", "import mod\nmod.old()\n", "feat: use old")
    check("the chat's commit lands on the checkpoint branch", br.startswith("trust/alpha-") and "feat: use old" in git("log", "-1", "--format=%s"), out)

    # the user moves the base on in another worktree: old() becomes new(), which passes alone but breaks use.py once merged
    side = tempfile.mkdtemp(prefix="harness-keepcheck-side-")
    os.rmdir(side)
    git("worktree", "add", "-q", side, base)
    write(os.path.join(side, "mod.py"), "def new():\n    return 1\n")
    git("commit", "-qam", "rename old to new", cwd=side)
    git("worktree", "remove", side)
    moved = git("rev-parse", base).strip()

    out = trust("k\n\nq\n", "review")
    check("the keep is refused because the merged result fails the check", "MERGED RESULT FAILS THE CHECK" in out and "[REFUSED] the merged result fails" in out and "KEPT" not in out, out)
    check("the base branch did not move and the project is still on the checkpoint branch", git("rev-parse", base).strip() == moved and git("rev-parse", "--abbrev-ref", "HEAD").strip() == br, out)
    check("the trial merge is undone and the tree is clean", git("rev-parse", "-q", "--verify", "MERGE_HEAD").strip() == "" and git("status", "--porcelain", "--", "mod.py", "use.py") == "" and "def old" in open(os.path.join(tw, "mod.py")).read(), git("status"))
    out = trust("q\n", "review")
    check("trust is still on after the refused keep", "go on trusting alpha" in out, out)

    out = trust("k\ny\nq\n", "review")
    check("the user can keep it anyway", "KEPT" in out and git("rev-parse", "--abbrev-ref", "HEAD").strip() == base and os.path.isfile(os.path.join(tw, "use.py")), out)

    trust("", "alpha")
    br2 = git("rev-parse", "--abbrev-ref", "HEAD").strip()
    out = commit("use.py", "import mod\nmod.new()\n", "fix: use new")
    check("the fix lands on a new checkpoint branch", br2.startswith("trust/alpha-") and "fix: use new" in git("log", "-1", "--format=%s"), out)
    out = trust("k\nq\n", "review")
    check("a passing check keeps as before", "[CHECK PASSED]" in out and "KEPT" in out and git("rev-parse", "--abbrev-ref", "HEAD").strip() == base, out)
    print("\n%d passed, %d failed" % (RESULTS.count(True), RESULTS.count(False)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
