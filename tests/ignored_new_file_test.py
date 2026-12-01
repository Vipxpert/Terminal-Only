# /llm_harness/tests/ignored_new_file_test.py
"""Ignored-new-file test: a file created by @NEW_FILE that .gitignore hides prints a [WARN] at once, and a file that is not ignored prints none. Temp git repo, against the given harness."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV["LLM_HARNESS_FETCH"] = "off"


def main():
    ws = tempfile.mkdtemp(prefix="harness-ign-")
    subprocess.run(["git", "init", "-q"], cwd=ws, check=True)
    with open(os.path.join(ws, ".gitignore"), "w", encoding="utf-8") as f:
        f.write("*.log\n")
    text = "@SCRIPT [P: ignored new file]\n@WORKSPACE %s\n@NEW_FILE /x.log\nhello\n@END_NEW_FILE\n@NEW_FILE /y.txt\nhello\n@END_NEW_FILE\n" % ws
    out = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace")
    ok = "[WARN] /x.log is ignored by .gitignore" in out and "/y.txt is ignored" not in out
    print("%s an ignored new file is warned about and an ordinary one is not" % ("PASS" if ok else "FAIL"))
    if not ok:
        print("    ..." + out[-1200:].replace("\n", "\n    "))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
