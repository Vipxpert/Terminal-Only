# /llm_harness/tests/solo_mode_test.py
"""Solo mode test: the work mode (@WORK_MODE solo or collab in a script, --work-mode solo or collab at the terminal) is kept per project on this machine and a project with none chosen raises WORK MODE NOT SET; in solo mode SHARED PROJECT? shows when the upstream got commits made elsewhere while this machine held unpushed work, whoever committed them, then hides until the next ones; upstream commits with nothing unpushed here never count."""
import importlib.util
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
os.chdir(ws)
try:
    spec = importlib.util.spec_from_file_location("hh_solo", HARNESS)
    h = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(h)
except (ImportError, FileNotFoundError):
    h = None
    print("SKIP solo mode in-process checks (the Rust test suite_ports_sessions::solo_mode_suite has these checks)")
if h is not None:
    h.enter_workspace(ws)
    check("upstream commits with nothing unpushed here never count", h.solo_foreign_commits() == [])
    commit(ws, "local.txt", now - 3000)
    commit(other, "same-time.txt", now - 2000)
    git(other, "push", "-q", "origin", "HEAD")
    git(ws, "fetch", "-q")
    new = h.solo_foreign_commits()
    check("a commit made elsewhere while this machine held unpushed work counts, though the same identity made it", len(new) == 1 and new[0]["who"] == "Owner", new)
    line = h._foot_solo_others("why")
    check("the line says work happened in two places and offers '@WORK_MODE collab'", "two places" in line and "@WORK_MODE collab" in line, line)
    check("then it hides until the next such commit", h.solo_foreign_commits() == [] and h._foot_solo_others("why") == "")
    commit(other, "again.txt", now - 1000)
    git(other, "push", "-q", "origin", "HEAD")
    git(ws, "fetch", "-q")
    check("the next such commit shows it again", len(h.solo_foreign_commits()) == 1)
out = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--work-mode", "collab"], capture_output=True, text=True).stdout
check("--work-mode collab goes back to collaboration mode", "WORK MODE IS COLLABORATION" in out and (h is None or not h.solo_on()), out)
out = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--work-mode", "on"], capture_output=True, text=True).stdout
check("the settings menu's on still means solo", "WORK MODE IS SOLO" in out and (h is None or h.solo_on()), out)
subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--work-mode", "off"], capture_output=True, text=True)
out = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--solo", "on"], capture_output=True, text=True).stdout
check("the old --solo command is gone", (h is None or not h.solo_on()) and "WORK MODE IS SOLO" not in out, out[-400:])
fresh = os.path.join(base, "fresh")
git(base, "init", "-q", fresh)
os.chdir(fresh)
if h is not None:
    h.enter_workspace(fresh)
    check("a project with no choice made raises WORK MODE NOT SET", h._sig_work_mode_unset() and "@WORK_MODE solo" in h._foot_work_mode_unset("why"))
out = subprocess.run([sys.executable, HARNESS, "--workspace", fresh, "--work-mode"], capture_output=True, text=True).stdout
check("--work-mode alone says the mode is not set", "NOT SET" in out, out)
out = subprocess.run([sys.executable, HARNESS], input="@WORKSPACE %s\n@SESSION alpha | alpha\n@DESK --work-mode solo\n" % fresh, capture_output=True, text=True, env=dict(os.environ, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1")).stdout
check("a chat's '@DESK --work-mode' is refused in favour of @WORK_MODE", "[DESK REFUSED]" in out and "@WORK_MODE solo" in out and (h is None or not h.solo_on()), out[-800:])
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
check("@WORK_MODE solo in a script run by hand sets the mode, and its edit then applies", "[WORK MODE] solo" in out and os.path.exists(os.path.join(fresh, "n.txt")) and (h is None or h.solo_on()), out[-1500:])
out = subprocess.run([sys.executable, HARNESS], input="@WORKSPACE %s\n@SESSION alpha | alpha\n@WORK_MODE alone\n" % fresh, capture_output=True, text=True, env=manual).stdout
check("a word other than solo or collab is refused", "[WORK MODE REFUSED]" in out and (h is None or h.solo_on()), out[-800:])
print("solo mode: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
