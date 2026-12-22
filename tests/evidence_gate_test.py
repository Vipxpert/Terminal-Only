# /llm_harness/tests/evidence_gate_test.py
"""Evidence gate test for llm_harness: with "require_check" in .llm_harness/git.json a commit is refused until a passing @RUN of a matching command ran on the files exactly as they are; a later code edit, a failed check and a check of another command do not count, an edit to an exempt Markdown file keeps the check valid, and a commit of only exempt files needs none; temp git repo."""
import json, os, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
WS = tempfile.mkdtemp(prefix="harness-gate-")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_HOST_SESSION")}
ENV.update({"LLM_HARNESS_FETCH": "off", "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@example.com", "GIT_COMMITTER_NAME": "t", "GIT_COMMITTER_EMAIL": "t@example.com"})
RESULTS = []
COUNT = [0]


def run(*lines):
    COUNT[0] += 1
    head = ["@SCRIPT [C: gate %d]" % COUNT[0], "@WORKSPACE " + WS, "@SESSION alpha | gate test"]
    p = subprocess.run([sys.executable, HARNESS], input=("\n".join(head + list(lines)) + "\n").encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def commit(path, msg):
    return run("@GIT_COMMIT " + msg, "/" + path, "@END_GIT_COMMIT")


def tr(path, old, new):
    return ["@TEXT_REPLACE /" + path, "=== OLD ===", old, "=== NEW ===", new, "=== END ==="]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + out[-1500:].replace("\n", "\n    "))


def main():
    subprocess.run(["git", "init", "-q", WS], check=True, env=ENV)
    with open(os.path.join(WS, "seed.txt"), "w", newline="\n") as f:
        f.write("seed\n")
    subprocess.run(["git", "-C", WS, "add", "-A"], check=True, env=ENV)
    subprocess.run(["git", "-C", WS, "commit", "-q", "-m", "chore: seed"], check=True, env=ENV)
    os.makedirs(os.path.join(WS, MEMORY_DIR), exist_ok=True)
    with open(os.path.join(WS, MEMORY_DIR, "git.json"), "w") as f:
        json.dump({"version": 1, "require_check": "echo gate-ok"}, f)
    run("@SCOPE gate | a.txt, notes.md", "@NEW_FILE /a.txt", "one", "@END_NEW_FILE")
    out = commit("a.txt", "feat: add a")
    check("with require_check, a commit with no check on these contents is refused", "[COMMIT REFUSED]" in out and "requires a passing check" in out, out)
    run("@RUN echo gate-ok")
    out = commit("a.txt", "feat: add a")
    check("a passing matching check on the same contents lets the commit through", "[COMMITTED]" in out, out)
    run(*tr("a.txt", "one", "two"))
    out = commit("a.txt", "feat: change a")
    check("a code edit after the check makes it stale", "[COMMIT REFUSED]" in out, out)
    run("@RUN echo other")
    out = commit("a.txt", "feat: change a")
    check("a passing check of another command does not count", "[COMMIT REFUSED]" in out, out)
    run("@RUN echo gate-ok && exit 3")
    out = commit("a.txt", "feat: change a")
    check("a failed check does not count", "[COMMIT REFUSED]" in out, out)
    run("@RUN echo gate-ok")
    run("@NEW_FILE /notes.md", "# notes", "@END_NEW_FILE")
    out = commit("a.txt", "feat: change a")
    check("an edit to an exempt Markdown file after the check keeps it valid", "[COMMITTED]" in out, out)
    run(*tr("a.txt", "two", "three"))
    out = commit("notes.md", "docs: notes")
    check("a commit of only exempt files needs no check", "[COMMITTED]" in out, out)
    print("test workspace: " + WS)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
