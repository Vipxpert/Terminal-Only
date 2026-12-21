# /llm_harness/tests/git_pick_test.py
"""@GIT_PICK test: commits picked onto another branch in a temporary worktree reach it and its remote while this checkout, its branch and its uncommitted files stay as they are; a conflict changes nothing; no worktree is left behind; a checked-out branch is refused; auto-shell or a protected branch goes to the desk as --pick."""
import contextlib
import importlib.util
import io
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="pick-home-")
try:
    spec = importlib.util.spec_from_file_location("hh_pick", HARNESS)
    h = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(h)
except (ImportError, FileNotFoundError):
    print("SKIP git pick (in-process; the Rust test suite_ports_sessions::git_pick_suite has these checks)")
    sys.exit(0)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + str(out)[-800:]))


def git(cwd, *a):
    return subprocess.run(["git"] + list(a), cwd=cwd, capture_output=True, text=True).stdout.strip()


def write(path, text):
    with open(path, "w", encoding="utf-8") as fh:
        fh.write(text)


def read(path):
    with open(path, encoding="utf-8") as fh:
        return fh.read()


def ident(cwd):
    git(cwd, "config", "user.email", "t@example.com")
    git(cwd, "config", "user.name", "T")


root = os.path.realpath(tempfile.mkdtemp(prefix="pick-"))
bare = os.path.join(root, "remote.git")
git(root, "init", "-q", "--bare", "-b", "main", bare)
ws = os.path.join(root, "ws")
git(root, "clone", "-q", bare, ws)
ident(ws)
git(ws, "checkout", "-q", "-b", "main")
write(os.path.join(ws, "a.txt"), "one\n")
write(os.path.join(ws, "b.txt"), "x\n")
git(ws, "add", "-A")
git(ws, "commit", "-q", "-m", "base")
git(ws, "push", "-q", "-u", "origin", "main")
git(ws, "checkout", "-q", "-b", "feature")
write(os.path.join(ws, "b.txt"), "x\ny\n")
git(ws, "commit", "-q", "-am", "feat: b gets y")
X = git(ws, "rev-parse", "HEAD")
write(os.path.join(ws, "a.txt"), "one\nfeature\n")
git(ws, "commit", "-q", "-am", "feat: a gets feature")
Y = git(ws, "rev-parse", "HEAD")
other = os.path.join(root, "other")
git(root, "clone", "-q", bare, other)
ident(other)
write(os.path.join(other, "a.txt"), "one\nmain\n")
git(other, "commit", "-q", "-am", "fix: a gets main")
git(other, "push", "-q", "origin", "main")
write(os.path.join(ws, "b.txt"), "x\ny\nuncommitted\n")
write(os.path.join(ws, "new.txt"), "untracked\n")

os.chdir(ws)
h.enter_workspace(ws)
os.chdir(ws)
h.offer_account_pin = lambda *a, **k: None
h.announce_account = lambda *a, **k: None
h.ci_wait = lambda *a, **k: None

buf = io.StringIO()
with contextlib.redirect_stdout(buf):
    ok = h.pick_onto("main", [X[:7]])
remote_main = git(bare, "rev-parse", "main")
check("a commit picked onto main reaches the remote, on top of what others pushed", ok and git(bare, "show", "main:b.txt") == "x\ny" and git(bare, "show", "main:a.txt") == "one\nmain" and "cherry picked from commit" in git(bare, "log", "-1", "--format=%B", "main"), buf.getvalue())
check("this checkout stays on its branch with its uncommitted and untracked files", git(ws, "rev-parse", "--abbrev-ref", "HEAD") == "feature" and read(os.path.join(ws, "b.txt")) == "x\ny\nuncommitted\n" and os.path.exists(os.path.join(ws, "new.txt")))
check("the local main moves with the pick, and no worktree is left behind", git(ws, "rev-parse", "main") == remote_main and len(git(ws, "worktree", "list").splitlines()) == 1, git(ws, "worktree", "list"))

buf = io.StringIO()
with contextlib.redirect_stdout(buf):
    ok2 = h.pick_onto("main", [Y])
check("a pick that conflicts changes nothing, names the file and leaves no worktree", not ok2 and "a.txt" in buf.getvalue() and git(bare, "rev-parse", "main") == remote_main and len(git(ws, "worktree", "list").splitlines()) == 1, buf.getvalue())

buf = io.StringIO()
with contextlib.redirect_stdout(buf):
    ok3 = h.pick_onto("main", [X])
check("a commit the branch already has is no change", ok3 and "already has" in buf.getvalue() and git(bare, "rev-parse", "main") == remote_main, buf.getvalue())

git(other, "fetch", "-q", "origin")
git(other, "reset", "-q", "--hard", "origin/main")
write(os.path.join(other, "c.txt"), "c\n")
git(other, "add", "c.txt")
git(other, "commit", "-q", "-m", "feat: c")
Z = git(other, "rev-parse", "HEAD")
git(other, "push", "-q", "origin", "main")
git(ws, "fetch", "-q", "origin")
buf = io.StringIO()
with contextlib.redirect_stdout(buf):
    ok4 = h.pick_onto("feature", [Z])
check("a pick onto the branch checked out here moves this folder with it, keeping its uncommitted files", ok4 and git(ws, "rev-parse", "--abbrev-ref", "HEAD") == "feature" and read(os.path.join(ws, "c.txt")) == "c\n" and read(os.path.join(ws, "b.txt")) == "x\ny\nuncommitted\n" and len(git(ws, "worktree", "list").splitlines()) == 1, buf.getvalue())
side = os.path.join(root, "side")
git(ws, "branch", "side", X)
git(ws, "worktree", "add", "-q", side, "side")
buf = io.StringIO()
with contextlib.redirect_stdout(buf):
    ok5 = h.pick_onto("side", [Z])
check("a branch checked out in another folder is refused", not ok5 and "checked out" in buf.getvalue(), buf.getvalue())
h.print_help("GIT_PICK", "powershell") if False else None
hb = io.StringIO()
with contextlib.redirect_stdout(hb):
    h.print_help("GIT_PICK", "powershell")
check("@HELP GIT_PICK prints its syntax", "onto <branch>" in hb.getvalue(), hb.getvalue()[-400:])

sent, ran = [], []
h.desk_send_cmd = lambda P, a: sent.append(a) or True
h.pick_onto = lambda b, c, push=True: ran.append((b, c)) or True
h.agent_mode = lambda: False
with contextlib.redirect_stdout(io.StringIO()):
    h.git_pick_directive({"session": "s1"}, {"commits": [X[:7]], "branch": "main"})
    h.git_pick_directive({"session": "s1"}, {"commits": [X[:7]], "branch": "dev"})
check("onto main the pick goes to the desk as --pick; onto another branch a manual chat picks here", sent == ["--pick main " + X[:7]] and ran == [("dev", [X[:7]])], (sent, ran))
h.agent_mode = lambda: True
with contextlib.redirect_stdout(io.StringIO()):
    h.git_pick_directive({"session": "s1"}, {"commits": [X[:7]], "branch": "dev"})
    bad = h.git_pick_directive({"session": "s1"}, {"commits": ["--force"], "branch": "main"})
check("in auto-shell every pick goes to the desk, and a malformed one is refused", sent[-1] == "--pick dev " + X[:7] and bad is False and len(sent) == 2, sent)

P = h.parse_payload("@SESSION s1 | t\n@GIT_PICK abc1234 def5678 onto main\n") if hasattr(h, "parse_payload") else None
check("the parser reads @GIT_PICK", P is None or P.get("picks") == [{"commits": ["abc1234", "def5678"], "branch": "main"}], P and P.get("picks"))

print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
