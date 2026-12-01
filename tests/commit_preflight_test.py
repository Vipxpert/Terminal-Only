# /llm_harness/tests/commit_preflight_test.py
"""Commit-preflight test: a script with two @GIT_COMMIT blocks whose second names a git-ignored file is refused before the first block commits anything. Temp git repo with an identity from the environment, against the given harness."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV.update(LLM_HARNESS_FETCH="off", GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@example.com", GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@example.com")


def main():
    ws = tempfile.mkdtemp(prefix="harness-pre-")
    subprocess.run(["git", "init", "-q"], cwd=ws, check=True)
    for name, body in ((".gitignore", "*.log\n"), ("a.txt", "a\n"), ("x.log", "x\n")):
        with open(os.path.join(ws, name), "w", encoding="utf-8") as f:
            f.write(body)
    text = "@SCRIPT [P: preflight]\n@WORKSPACE %s\n@GIT_COMMIT test: first\n/a.txt\n@END_GIT_COMMIT\n@GIT_COMMIT test: second\n/x.log\n@END_GIT_COMMIT\n" % ws
    out = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace")
    made = subprocess.run(["git", "rev-parse", "--verify", "-q", "HEAD"], cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT).returncode == 0
    ok = "[COMMIT REFUSED]" in out and "x.log" in out and not made
    print("%s an ignored path in a later commit refuses the script before the first commit" % ("PASS" if ok else "FAIL"))
    if not ok:
        print("    ..." + out[-1200:].replace("\n", "\n    "))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
