# /llm_harness/tests/git_merge_check_test.py
"""Merge-check test for llm_harness: @GIT_MERGE runs the user's check command on a trial merge first, so a branch that passes alone but breaks once merged is refused with the current branch untouched, and a merge whose result passes goes through as before."""
import json, os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-mergecheck-home-"))
RESULTS = []
USER = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
USER["LLM_HARNESS_CHECKS"] = os.path.join(tempfile.mkdtemp(prefix="harness-mergecheck-checks-"), "checks.json")
CHECK_PY = "import glob, importlib, sys\nsys.path.insert(0, '.')\nfor f in sorted(glob.glob('*.py')):\n    if f != 'check.py':\n        importlib.import_module(f[:-3])\nprint('all modules import')\n"


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def main():
    tw = tempfile.mkdtemp(prefix="harness-mergecheck-")
    git = lambda *a: subprocess.run(["git"] + list(a), cwd=tw, stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout.decode("utf-8", "replace")

    def write(name, text):
        with open(os.path.join(tw, name), "w") as f:
            f.write(text)

    git("init", "-q")
    git("config", "user.email", "t@example.com")
    git("config", "user.name", "t")
    write("mod.py", "def old():\n    return 1\n")
    write("check.py", CHECK_PY)
    git("add", "-A")
    git("commit", "-qm", "init")
    main_br = git("rev-parse", "--abbrev-ref", "HEAD").strip()
    # Comment (workaround): mod.py and use.py change to text of the same size within the same second, so a cached .pyc from the earlier run still looked current and the passing merge failed; -B writes no cache
    with open(USER["LLM_HARNESS_CHECKS"], "w") as f:
        json.dump({os.path.normcase(os.path.realpath(tw)): {".py": "%s -B check.py" % sys.executable}}, f)
    git("switch", "-qc", "feature")
    write("use.py", "import mod\nmod.old()\n")
    git("add", "-A")
    git("commit", "-qm", "use old")
    git("switch", "-q", main_br)
    write("mod.py", "def new():\n    return 1\n")
    git("commit", "-qam", "rename old to new")
    before = git("rev-parse", "HEAD").strip()

    titles = iter(["merge that breaks", "merge that passes", "merge that conflicts", "resolution that breaks", "resolution with real marker", "resolution with string marker passes"])

    # Comment (constraint): the harness replays a script it has already run under the same title instead of running it again, so each merge gets its own
    def merge(what="feature"):
        script = "@SCRIPT [G: %s]\n@WORKSPACE %s\n@SESSION u | merge\n@GIT_MERGE %s\n" % (next(titles), tw, what)
        p = subprocess.run([sys.executable, HARNESS], input=script.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=USER)
        return p.stdout.decode("utf-8", "replace").replace("\r", "")

    out = merge()
    check("a merge whose result fails the check is refused", "MERGED RESULT FAILS THE CHECK" in out, out)
    check("the refusal says nothing changed", "[MERGE REFUSED] the merged result fails" in out and "[MERGED]" not in out, out)
    check("the branch did not move and the trial merge is undone", git("rev-parse", "HEAD").strip() == before and git("rev-parse", "-q", "--verify", "MERGE_HEAD").strip() == "" and not os.path.isfile(os.path.join(tw, "use.py")) and git("status", "--porcelain", "--", "mod.py", "use.py") == "", out + git("status"))

    git("switch", "-q", "feature")
    write("use.py", "import mod\nmod.new()\n")
    git("commit", "-qam", "use new")
    git("switch", "-q", main_br)
    out = merge()
    check("a merge whose result passes goes through", "[CHECK PASSED]" in out and "[MERGED]" in out and os.path.isfile(os.path.join(tw, "use.py")), out.split("=== THIS SESSION")[0])

    # both sides change mod.py, and the hand resolution first drops the new() that use.py calls
    git("switch", "-qc", "clash")
    write("mod.py", "def newer():\n    return 1\n")
    git("commit", "-qam", "newer")
    git("switch", "-q", main_br)
    write("mod.py", "def new():\n    return 2\n")
    git("commit", "-qam", "new returns 2")
    out = merge("clash")
    check("a conflicting merge stops on the conflict as before", git("rev-parse", "-q", "--verify", "MERGE_HEAD").strip() != "", out.split("=== THIS SESSION")[0])
    write("mod.py", "def newer():\n    return 2\n")
    out = merge("--continue")
    check("a resolution that fails the check is not committed and the merge stays in progress", "MERGED RESULT FAILS THE CHECK" in out and "[MERGE REFUSED] the resolved merge fails" in out and git("rev-parse", "-q", "--verify", "MERGE_HEAD").strip() != "", out.split("=== THIS SESSION")[0])
    write("mod.py", "DOC = '''\n<<<<<<< HEAD\n'''\n\n\ndef new():\n    return 2\n\n\ndef newer():\n    return 2\n")
    out = merge("--continue")
    check("a resolution with a conflict marker at column 0 is refused", "[MERGE REFUSED]" in out and "conflict markers" in out and git("rev-parse", "-q", "--verify", "MERGE_HEAD").strip() != "", out.split("=== THIS SESSION")[0])
    write("mod.py", "MARKER = '<<<<<<< HEAD'\n\n\ndef new():\n    return 2\n\n\ndef newer():\n    return 2\n")
    out = merge("--continue")
    check("a resolution with a marker only inside a string literal passes and is committed", "[CHECK PASSED]" in out and "[MERGED] merge commit completed" in out and git("rev-parse", "-q", "--verify", "MERGE_HEAD").strip() == "", out.split("=== THIS SESSION")[0])
    print("\n%d passed, %d failed" % (RESULTS.count(True), RESULTS.count(False)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
