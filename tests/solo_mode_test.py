# /llm_harness/tests/solo_mode_test.py
"""Solo mode test: the work mode (@WORK_MODE solo or collab in a script, --work-mode solo or collab at the terminal) is kept per project on this machine and a project with none chosen raises WORK MODE NOT SET; in solo mode SHARED PROJECT? shows when the upstream got commits made elsewhere while this machine held unpushed work, whoever committed them, then hides until the next ones; upstream commits with nothing unpushed here never count."""
import os
import subprocess
import sys
import tempfile
import time

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="solo-home-")
for _k in ("GIT_AUTHOR_NAME", "GIT_AUTHOR_EMAIL", "GIT_COMMITTER_NAME", "GIT_COMMITTER_EMAIL", "LLM_HARNESS_WORK_MODE"):
    os.environ.pop(_k, None)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-600:]))


def git(cwd, *a, when=None):
    env = dict(os.environ)
    if when:
        env["GIT_AUTHOR_DATE"] = env["GIT_COMMITTER_DATE"] = "%d +0000" % when
    return subprocess.run(["git"] + list(a), cwd=cwd, capture_output=True, text=True, env=env).stdout.strip()


def mode(d):
    """The work mode the program itself reports for project d: solo, collab, or None when it says none is set."""
    out = subprocess.run([sys.executable, HARNESS, "--workspace", d, "--work-mode"], capture_output=True, text=True).stdout
    return "solo" if "WORK MODE IS SOLO" in out else "collab" if "WORK MODE IS COLLABORATION" in out else None if "NOT SET" in out else out[-300:]


def read(d):
    """A chat's plain read in project d, run by hand: its footer carries the work-mode lines."""
    return subprocess.run([sys.executable, HARNESS], input="@WORKSPACE %s\n@SESSION alpha | alpha\n@LIST_DIR /\n" % d, capture_output=True, text=True).stdout


def commit(d, name, when):
    open(os.path.join(d, name), "w").write(name + "\n")
    git(d, "add", name)
    git(d, "commit", "-qm", name, when=when)


now = int(time.time())
base = tempfile.mkdtemp(prefix="solo-")
bare, ws, other = (os.path.join(base, n) for n in ("bare.git", "ws", "other"))
git(base, "init", "-q", "--bare", bare)
for d in (ws, other):
    git(base, "clone", "-q", bare, d)
    git(d, "config", "user.name", "Owner")
    git(d, "config", "user.email", "owner@example.com")
commit(ws, "a.txt", now - 5000)
git(ws, "push", "-q", "origin", "HEAD")
br = git(ws, "rev-parse", "--abbrev-ref", "HEAD")
git(ws, "branch", "-q", "--set-upstream-to", "origin/" + br)
git(other, "pull", "-q", "origin", br)
commit(other, "early.txt", now - 4000)
git(other, "push", "-q", "origin", "HEAD")
git(ws, "fetch", "-q")
out = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--work-mode", "solo"], capture_output=True, text=True).stdout
check("--work-mode solo switches it on", "WORK MODE IS SOLO" in out, out)
# Comment (decision): every check runs the program and judges its own words (cli-redesign, PM-130 and PM-281): the mode from '--work-mode' alone, the shared-project line from a chat's footer; loading harness.py's functions tested the frozen file, not the program under test
check("the program reports the mode it saved", mode(ws) == "solo", mode(ws))
out = read(ws)
check("upstream commits with nothing unpushed here never count", "two places" not in out, out[-800:])
commit(ws, "local.txt", now - 3000)
commit(other, "same-time.txt", now - 2000)
git(other, "push", "-q", "origin", "HEAD")
git(ws, "fetch", "-q")
out = read(ws)
check("a commit made elsewhere while this machine held unpushed work counts, though the same identity made it: the line says work happened in two places and offers '@WORK_MODE collab'", "two places" in out and "@WORK_MODE collab" in out, out[-1200:])
out = read(ws)
check("then it hides until the next such commit", "two places" not in out, out[-800:])
commit(other, "again.txt", now - 1000)
git(other, "push", "-q", "origin", "HEAD")
git(ws, "fetch", "-q")
out = read(ws)
check("the next such commit shows it again", "two places" in out, out[-1200:])
commit(other, "unseen.txt", now - 500)
git(other, "push", "-q", "origin", "HEAD")
had = git(ws, "rev-parse", "origin/" + br)
asking = dict(os.environ, LLM_HARNESS_FETCH="0")
for word, says, asks in (("one-machine", "WORK MODE IS ONE MACHINE", False), ("collab", "WORK MODE IS COLLABORATION", True)):
    out = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--work-mode", word], capture_output=True, text=True).stdout
    check("--work-mode %s is saved and reported" % word, says in out, out)
    out = subprocess.run([sys.executable, HARNESS], input="@WORKSPACE %s\n@SESSION alpha | alpha\n@LIST_DIR /\n" % ws, capture_output=True, text=True, env=asking).stdout
    check("%s: a run %s" % (word, "asks GitHub and names the new commit" if asks else "neither asks GitHub nor compares with its copy"), (git(ws, "rev-parse", "origin/" + br) != had) == asks and ("[NEW COMMITS]" in out) == asks and ("two places" not in out), out[-1500:])
out = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--work-mode", "collab"], capture_output=True, text=True).stdout
check("--work-mode collab goes back to collaboration mode", "WORK MODE IS COLLABORATION" in out and mode(ws) == "collab", (out, mode(ws)))
out = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--work-mode", "on"], capture_output=True, text=True).stdout
check("the settings menu's on still means solo", "WORK MODE IS SOLO" in out and mode(ws) == "solo", (out, mode(ws)))
subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--work-mode", "off"], capture_output=True, text=True)
out = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--solo", "on"], capture_output=True, text=True).stdout
check("the old --solo command is gone", mode(ws) != "solo" and "WORK MODE IS SOLO" not in out, (out[-400:], mode(ws)))
fresh = os.path.join(base, "fresh")
git(base, "init", "-q", fresh)
os.chdir(fresh)
out = read(fresh)
check("a project with no choice made raises WORK MODE NOT SET", "WORK MODE NOT SET" in out and "@WORK_MODE solo" in out and mode(fresh) is None, (out[-1200:], mode(fresh)))
out = subprocess.run([sys.executable, HARNESS, "--workspace", fresh, "--work-mode"], capture_output=True, text=True).stdout
check("--work-mode alone says the mode is not set", "NOT SET" in out, out)
out = subprocess.run([sys.executable, HARNESS], input="@WORKSPACE %s\n@SESSION alpha | alpha\n@DESK --work-mode solo\n" % fresh, capture_output=True, text=True, env=dict(os.environ, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1")).stdout
check("a chat's '@DESK --work-mode' is refused in favour of @WORK_MODE", "[DESK REFUSED]" in out and "@WORK_MODE solo" in out and mode(fresh) is None, out[-800:])
agent = dict(os.environ, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1")
script = "@WORKSPACE %s\n@SESSION alpha | alpha\n@SCOPE alpha | n.txt\n@NEW_FILE /n.txt\nx\n@END_NEW_FILE\n" % fresh
out = subprocess.run([sys.executable, HARNESS], input=script, capture_output=True, text=True, env=agent).stdout
check("with no mode chosen a chat's edit is refused and nothing is written", "WORK MODE NOT SET" in out and "[REFUSED]" in out and not os.path.exists(os.path.join(fresh, "n.txt")), out[-1500:])
out = subprocess.run([sys.executable, HARNESS], input="@WORKSPACE %s\n@SESSION alpha | alpha\n@GREP /x/ | in *.txt\n" % fresh, capture_output=True, text=True, env=agent).stdout
check("reads still work with no mode chosen", "[REFUSED] WORK MODE" not in out, out[-800:])
manual = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
out = subprocess.run([sys.executable, HARNESS], input=script, capture_output=True, text=True, env=manual).stdout
check("a script run by hand is refused too while no mode is chosen", "[REFUSED] WORK MODE NOT SET" in out and not os.path.exists(os.path.join(fresh, "n.txt")), out[-1500:])
out = subprocess.run([sys.executable, HARNESS], input=script.replace("@SCOPE", "@WORK_MODE solo\n@SCOPE"), capture_output=True, text=True, env=manual).stdout
check("@WORK_MODE solo in a script run by hand sets the mode, and its edit then applies", "[WORK MODE] solo" in out and os.path.exists(os.path.join(fresh, "n.txt")) and mode(fresh) == "solo", out[-1500:])
out = subprocess.run([sys.executable, HARNESS], input="@WORKSPACE %s\n@SESSION alpha | alpha\n@WORK_MODE alone\n" % fresh, capture_output=True, text=True, env=manual).stdout
check("a word other than solo or collab is refused", "[WORK MODE REFUSED]" in out and mode(fresh) == "solo", out[-800:])
print("solo mode: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
