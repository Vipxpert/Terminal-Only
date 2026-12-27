# /llm_harness/tests/commit_note_test.py
"""A @GIT_COMMIT block's Release-Note line becomes a trailer of the commit instead of a path, and a build is refused while the drive is nearly full."""
import os
import subprocess
import sys
import tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "harness.py")
base = os.path.realpath(tempfile.mkdtemp(prefix="commit-note-"))
proj, home = os.path.join(base, "proj"), os.path.join(base, "home")
os.makedirs(proj)
os.makedirs(home)
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "CODEX"))}
ENV.update(HOME=home, LLM_HARNESS_HOME=home, LLM_HARNESS_NO_COPY="1", LLM_SKIP_DOCKER="1", LLM_HARNESS_FETCH="0", LLM_HARNESS_NO_PROMPT="1",
           GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@example.com", GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@example.com")
RESULTS = []


def git(*a):
    return subprocess.run(["git"] + list(a), cwd=proj, env=ENV, check=True, capture_output=True, text=True).stdout


def run(session, *lines, **env):
    text = "\n".join(["@WORKSPACE " + proj, "@SESSION %s | test" % session] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=dict(ENV, **env), cwd=proj)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    " + str(out)[:1800].replace("\n", "\n    "))


def change(name):
    with open(os.path.join(proj, name), "a") as f:
        f.write("more\n")


git("init", "-q", "-b", "main")
for n in ("a.txt", "b.txt"):
    change(n)
git("add", "a.txt", "b.txt")
git("commit", "-q", "-m", "chore: start")

run("lead", "@LIST_DIR /")
change("a.txt")
out = run("lead", "@GIT_COMMIT fix(a): one more line", "Release-Note: a.txt has one more line", "/a.txt", "@END_GIT_COMMIT")
body = git("log", "-1", "--format=%B")
check("a Release-Note line in the commit block is a trailer, not a path", "[COMMITTED]" in out and "\n\nRelease-Note: a.txt has one more line\n" in body, out + body)
check("the commit line names the subject alone", "fix(a): one more line (1 path(s))" in out, out)

change("b.txt")
out = run("helper", "@SCOPE b | b.txt", "@GIT_COMMIT fix(b): no changelog here", "/b.txt", "@END_GIT_COMMIT")
check("a project without CHANGELOG.md asks for no line", "[COMMITTED]" in out, out)
change("CHANGELOG.md")
git("add", "CHANGELOG.md")
git("commit", "-q", "-m", "docs: a changelog")
change("b.txt")
out = run("helper", "@GIT_COMMIT fix(b): one more line", "/b.txt", "@END_GIT_COMMIT")
check("a session without the git duty is told the exact line to add", "Release-Note: one more line" in out and "fix(b)" not in git("log", "-1", "--format=%s"), out)
out = run("helper", "@GIT_COMMIT fix(b): one more line", "Release-Note: b.txt has one more line", "/b.txt", "@END_GIT_COMMIT")
check("with that line its commit lands", "[COMMITTED]" in out and "Session: helper" in git("log", "-1", "--format=%B"), out)

FULL = {"LLM_HARNESS_DISK_FREE": "100000000", "CLAUDE_CODE_SESSION_ID": "commit-note-host"}
out = run("lead", "@RUN cargo build", **FULL)
check("an auto-shell build on a nearly full drive is refused, with why", "[REFUSED] no build starts now: the test drive has 95.4 MB left" in out, out)
out = run("lead", "@RUN cargo build", **dict(FULL, LLM_HARNESS_DISK_FREE="9000000000"))
check("with enough space it is not refused for the disk", "no build starts now" not in out, out)
print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
