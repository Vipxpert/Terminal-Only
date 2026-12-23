# /llm_harness/tests/install_gone_checkpoint_test.py
"""A trust checkpoint whose branch is gone does not block the install unless files changed since; one whose branch holds commits does; a Windows path in a command run by Git Bash keeps its backslashes."""
import json, os, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import harness as hh  # noqa: E402

RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[:800])


tmp = tempfile.mkdtemp(prefix="instgone-")
hh.trust_path = lambda: os.path.join(tmp, "trust.json")
src = os.path.join(tmp, "src")
os.makedirs(src)


def git(*a):
    return subprocess.run(["git", "-C", src] + list(a), capture_output=True, text=True).stdout.strip()


def record(branch):
    with open(hh.trust_path(), "w") as f:
        json.dump({os.path.normcase(os.path.realpath(src)): {"checkpoint": {"branch": branch, "base_sha": base}}}, f)


git("init", "-q")
git("config", "user.email", "t@t")
git("config", "user.name", "t")
with open(os.path.join(src, "a.txt"), "w") as f:
    f.write("a\n")
git("add", "a.txt")
git("commit", "-qm", "a")
base = git("rev-parse", "HEAD")

record("trust/gone-1")
why = hh.install_blocked(src)
check("a checkpoint whose branch is gone does not block the install", not why, why)
with open(os.path.join(src, "a.txt"), "w") as f:
    f.write("changed\n")
why = hh.install_blocked(src)
check("a gone branch with a file changed since still blocks it", why and "1 file(s) changed" in why, why)
git("checkout", "-q", "--", "a.txt")

git("checkout", "-qb", "trust/live-1")
with open(os.path.join(src, "b.txt"), "w") as f:
    f.write("b\n")
git("add", "b.txt")
git("commit", "-qm", "b")
git("checkout", "-q", "-")
record("trust/live-1")
why = hh.install_blocked(src)
check("a checkpoint whose branch holds commits still blocks it", why and "1 commit(s) on trust/live-1" in why, why)

conv = hh.bash_keep_win_paths(r"cmd.exe /c .\run.cmd --install-only")
check("a .\\ path gets its backslash doubled for bash", conv == r"cmd.exe /c .\\run.cmd --install-only", conv)
check("quoted, doubled and plain words are left alone", hh.bash_keep_win_paths(r'echo "C:\x" .\\y tests/z.py') == r'echo "C:\x" .\\y tests/z.py')
# Comment (constraint): off Windows run_bash() is any bash on PATH, and bash_run_args passes the command untouched there on purpose (a backslash is bash's own escape on Linux), so '.\run.cmd' reached bash as '.run.cmd' and this Windows check failed in the Linux sandbox
if os.name == "nt" and hh.run_bash():
    args, extra = hh.bash_run_args(r"printf '%s|' .\run.cmd C:\Users\x\a.txt ..\up " + '"a\\$b" \\$HOME')
    out = subprocess.run(args, capture_output=True, text=True, env=dict(hh.run_env(), **extra)).stdout
    check("Git Bash gets the paths whole, and a \\$ stays a plain $", out == ".\\run.cmd|C:\\Users\\x\\a.txt|..\\up|a$b|$HOME|", out)
else:
    print("SKIP Git Bash runs only on Windows, and is not on this machine")
print("install gone checkpoint: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
