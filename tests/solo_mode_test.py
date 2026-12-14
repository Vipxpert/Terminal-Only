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
who = h.solo_other_authors()
check("someone else's upstream commit is found, the owner's is not", who == ["Someone <someone@example.com>"], who)
line = h._foot_solo_others("why")
check("the line names them and offers '@DESK --solo off'", "Someone" in line and "@DESK --solo off" in line, line)
check("then it falls quiet for that author", h.solo_other_authors() == [] and h._foot_solo_others("why") == "")
out = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--solo", "off"], capture_output=True, text=True).stdout
check("--solo off goes back to collaboration mode", "SOLO MODE IS OFF" in out and not h.solo_on(), out)
print("solo mode: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
