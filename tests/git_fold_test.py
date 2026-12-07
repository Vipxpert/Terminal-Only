# /llm_harness/tests/git_fold_test.py
"""Fold test for llm_harness: @GIT_FOLD reopens the last unpushed commits for the @GIT_COMMIT blocks after it; written after an @RUN, the fold waits with those commits until the script's edits applied and its runs passed, so a fix is folded into its commit in one script. Temp git folder."""
import os, shutil, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV["LLM_HARNESS_FETCH"] = "0"
PY = "python" if shutil.which("python") else "python3"
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def main():
    ws = tempfile.mkdtemp(prefix="harness-fold-")
    git = lambda *a: subprocess.run(["git", "-c", "user.email=t@t", "-c", "user.name=t"] + list(a), cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout.decode("utf-8", "replace")
    git("init", "-q")
    for name, text, msg in (("a.txt", "base\n", "init"), ("a.txt", "base\nfirst try\n", "fix: one")):
        with open(os.path.join(ws, name), "w") as f:
            f.write(text)
        git("add", "-A")
        git("commit", "-qm", msg)
    lines = ["@SCRIPT [CRG: fold after a run]", "@WORKSPACE " + ws, "@SESSION a | a work", "@SCOPE a | a.txt", "@FILE /a.txt", "@HUNK TOP | fix", "=== OLD ===", "first try", "=== NEW ===", "fixed", "=== END ===", "@RUN " + PY + " -c \"print('checked')\"", "@GIT_FOLD 1", "@GIT_COMMIT fix: one", "/a.txt", "@END_GIT_COMMIT"]
    p = subprocess.run([sys.executable, HARNESS], input=("\n".join(lines) + "\n").encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180, env=ENV)
    out = p.stdout.decode("utf-8", "replace").split("=== L1 CONTRACT")[0]
    log = git("log", "--format=%s").split("\n")
    check("a fold written after an @RUN waits with its commit and re-slices it after the edit", "[FOLDED]" in out and "[FAILED]" not in out and [l for l in log if l] == ["fix: one", "init"], out + "\n" + "\n".join(log))
    check("the folded commit holds the script's fix", "fixed" in git("show", "HEAD:a.txt") and git("status", "--porcelain", "a.txt").strip() == "", out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
