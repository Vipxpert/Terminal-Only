# /llm_harness/tests/solo_mode_test.py
"""Solo mode test: --solo on/off is kept per project on this machine; in solo mode an upstream commit by someone other than this machine's git identity is named once by the SHARED PROJECT? line and then falls quiet, the owner's own commits never are, and off solo nothing is checked."""
import importlib.util
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="solo-home-")
for _k in ("GIT_AUTHOR_NAME", "GIT_AUTHOR_EMAIL", "GIT_COMMITTER_NAME", "GIT_COMMITTER_EMAIL"):
    os.environ.pop(_k, None)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-600:]))


def git(cwd, *a, env=None):
    return subprocess.run(["git"] + list(a), cwd=cwd, capture_output=True, text=True, env=env).stdout.strip()


base = tempfile.mkdtemp(prefix="solo-")
bare, ws, other = (os.path.join(base, n) for n in ("bare.git", "ws", "other"))
git(base, "init", "-q", "--bare", bare)
for d, who in ((ws, "Owner"), (other, "Someone")):
    git(base, "clone", "-q", bare, d)
    git(d, "config", "user.name", who)
    git(d, "config", "user.email", who.lower() + "@example.com")
open(os.path.join(ws, "a.txt"), "w").write("1\n")
git(ws, "add", "a.txt")
git(ws, "commit", "-qm", "start")
git(ws, "push", "-q", "origin", "HEAD")
git(other, "pull", "-q", "origin", git(ws, "rev-parse", "--abbrev-ref", "HEAD"))
open(os.path.join(other, "b.txt"), "w").write("2\n")
git(other, "add", "b.txt")
git(other, "commit", "-qm", "theirs")
git(other, "push", "-q", "origin", "HEAD")
git(ws, "branch", "-q", "--set-upstream-to", "origin/" + git(ws, "rev-parse", "--abbrev-ref", "HEAD"))
git(ws, "fetch", "-q")
out = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--solo", "on"], capture_output=True, text=True).stdout
check("--solo on switches it on", "SOLO MODE IS ON" in out, out)
os.chdir(ws); spec = importlib.util.spec_from_file_location("hh_solo", HARNESS)
h = importlib.util.module_from_spec(spec)
spec.loader.exec_module(h)
os.chdir(ws); h.enter_workspace(ws)
check("solo mode reads as on in the project", h.solo_on())
new = h.solo_foreign_commits()
check("someone else's upstream commit is found, the owner's is not", [c["who"] for c in new] == ["Someone <someone@example.com>"], new)
line = h._foot_solo_others("why")
check("the line names them and offers both answers", "Someone" in line and "@DESK --solo off" in line and "@DESK --solo mine" in line, line)
check("then it hides until the next such commit", h.solo_foreign_commits() == [] and h._foot_solo_others("why") == "")
open(os.path.join(other, "c.txt"), "w").write("3\n")
git(other, "add", "c.txt")
git(other, "commit", "-qm", "theirs again")
git(other, "push", "-q", "origin", "HEAD")
git(ws, "fetch", "-q")
check("a new commit by them shows it again", len(h.solo_foreign_commits()) == 1)
out = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--solo", "mine", "someone@example.com"], capture_output=True, text=True).stdout
check("--solo mine makes that identity the user's, so it never counts", "ADDED" in out and h.solo_foreign_commits() == [], out)
out = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--solo", "off"], capture_output=True, text=True).stdout
check("--solo off goes back to collaboration mode", "SOLO MODE IS OFF" in out and not h.solo_on(), out)
fresh = os.path.join(base, "fresh")
git(base, "init", "-q", fresh)
os.chdir(fresh)
h.enter_workspace(fresh)
check("a project with no choice made raises WORK MODE NOT SET", h._sig_work_mode_unset() and "@DESK --solo on" in h._foot_work_mode_unset("why"))
out = subprocess.run([sys.executable, HARNESS, "--workspace", fresh, "--solo"], capture_output=True, text=True).stdout
check("--solo alone says the mode is not set", "NOT SET" in out, out)
print("solo mode: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
