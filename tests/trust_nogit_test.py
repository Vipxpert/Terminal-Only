# /llm_harness/tests/trust_nogit_test.py
"""Trust without git test: switching trust on in a folder with no repository makes a local one on main with one snapshot commit (heavy folders left out, a name and email from this machine when git has none, no sign-in) and starts the checkpoint from it; a repository with no commit yet gets the same snapshot."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
# Comment (constraint): trust.json lives in the harness home and each project locks only its own state, so this suite's --trust and a parallel suite's would overwrite each other's entry in the runner's shared home; it gets a home of its own
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-nogit-home-")
DROP = ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_NO_PROMPT", "GIT_AUTHOR_NAME", "GIT_AUTHOR_EMAIL", "GIT_COMMITTER_NAME", "GIT_COMMITTER_EMAIL")
USER = {k: v for k, v in os.environ.items() if k not in DROP}
# Comment (decision): a home with no git config, so the test sees a machine where git has no name or email
USER["HOME"] = tempfile.mkdtemp(prefix="harness-nogit-userhome-")
USER["GIT_CONFIG_NOSYSTEM"] = "1"
AGENT = dict(USER, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def setup(tw, init):
    with open(os.path.join(tw, "a.txt"), "w") as f:
        f.write("one\n")
    os.makedirs(os.path.join(tw, "node_modules", "pkg"))
    with open(os.path.join(tw, "node_modules", "pkg", "index.js"), "w") as f:
        f.write("x\n")
    if init:
        subprocess.run(["git", "init", "-q"], cwd=tw, env=USER)
    subprocess.run([sys.executable, HARNESS], input=("@SCRIPT [P: claim]\n@WORKSPACE %s\n@SESSION alpha | alpha\n@GREP one\n" % tw).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=AGENT)
    p = subprocess.run([sys.executable, HARNESS, "--workspace", tw, "--trust", "alpha"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=USER)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def main():
    tw = tempfile.mkdtemp(prefix="harness-nogit-")
    git = lambda *a: subprocess.run(["git"] + list(a), cwd=tw, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=USER).stdout.decode("utf-8", "replace")
    out = setup(tw, False)
    check("trust in a folder without git makes a repository with a snapshot commit", os.path.isdir(os.path.join(tw, ".git")) and "chore: snapshot of the project before trust" in git("log", "--format=%s") and "[GIT] made this folder a git repository" in out, out)
    check("the checkpoint starts from the snapshot on main", "CHECKPOINT: trusted work goes to branch trust/alpha-" in out and "started from main" in out and git("rev-parse", "--abbrev-ref", "HEAD").strip().startswith("trust/alpha-"), out)
    tracked = git("ls-files")
    check("the snapshot holds the project's files but not node_modules", "a.txt" in tracked and "node_modules" not in tracked, tracked)
    check("with no git identity the commit uses this machine's user, set in that repository only", git("config", "--local", "user.email").strip().endswith(".local") and git("config", "--local", "commit.gpgsign").strip() == "false", git("config", "--local", "--list"))
    check("trust is on", "applies its own edits and commits" in out, out)
    tw2 = tempfile.mkdtemp(prefix="harness-nogit-empty-")
    tw = tw2
    out = setup(tw2, True)
    check("a repository with no commit yet gets the snapshot and a checkpoint instead of a refusal", "gave this repository its first commit" in out and "CHECKPOINT: trusted work goes to branch trust/alpha-" in out, out)
    print("trust without git: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
