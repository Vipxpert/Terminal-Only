# /llm_harness/tests/install_branch_test.py
"""run.sh --install-only on a work branch installs it as it is: no question, no pull, no 'NOT updated'; and an install the harness itself starts never opens the installed menu. run.cmd has the same two lines."""
import os
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
if os.name == "nt" or not shutil.which("sh"):
    print("SKIP run.sh is tested on Linux and macOS")
    sys.exit(0)
base = os.path.realpath(tempfile.mkdtemp(prefix="install-branch-"))
src, home, fake = (os.path.join(base, n) for n in ("src", "home", "fakebin"))
target = os.path.join(home, ".llm_harness")
for d in (src, home, fake, os.path.join(src, "knowledge")):
    os.makedirs(d)
for name in ("harness.py", "harness_launcher.py", "workflow_commands.txt", "run.sh"):
    p = os.path.join(ROOT, name) if os.path.isfile(os.path.join(ROOT, name)) else os.path.join(ROOT, "archive", name)
    with open(p, "rb") as f, open(os.path.join(src, name), "wb") as g:
        g.write(f.read().replace(b"\r\n", b"\n"))
open(os.path.join(src, "knowledge", "a.txt"), "w").write("v1\n")
for name in ("curl", "wget"):
    p = os.path.join(fake, name)
    open(p, "w").write("#!/bin/sh\nexit 1\n")
    os.chmod(p, 0o755)
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_", "CLAUDE", "CODEX"))}
ENV.update(HOME=home, LLM_HARNESS_HOME=target, NO_PAUSE="1", LLM_SKIP_DOCKER="1", PATH=fake + os.pathsep + os.environ["PATH"], GIT_CONFIG_GLOBAL=os.path.join(home, "gitconfig"), GIT_CONFIG_NOSYSTEM="1")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    ..." + str(out)[-2000:].replace("\n", "\n    "))


def git(*a):
    subprocess.run(["git", "-C", src] + list(a), env=ENV, check=True, capture_output=True)


def run(*args, **env):
    r = subprocess.run(["sh", os.path.join(src, "run.sh")] + list(args), cwd=src, env=dict(ENV, **env), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=120)
    return r.returncode, r.stdout


def change(text):
    with open(os.path.join(src, "knowledge", "a.txt"), "w") as f:
        f.write(text)
    git("commit", "-qam", "docs: " + text.strip())


def installed():
    p = os.path.join(target, "knowledge", "a.txt")
    return open(p).read() if os.path.isfile(p) else ""


try:
    subprocess.run(["git", "init", "-q", "-b", "main", src], env=ENV, check=True)
    git("config", "--global", "user.name", "t")
    git("config", "--global", "user.email", "t@example.com")
    git("add", "-A")
    git("commit", "-qm", "chore: start")
    code, out = run("--install-only")
    check("main installs", code == 0 and installed() == "v1\n" and "as it is" not in out, out)
    git("checkout", "-qb", "work")
    change("v2\n")
    code, out = run("--install-only")
    check("a work branch installs as it is, without a question or a warning", code == 0 and installed() == "v2\n" and "Installing branch work as it is" in out and "NOT updated" not in out and "Switch to" not in out, out)
    menu = os.path.join(target, "bin", "llm_harness")
    os.makedirs(os.path.dirname(menu), exist_ok=True)
    open(menu, "w").write("#!/bin/sh\necho MENU OPENED\n")
    os.chmod(menu, 0o755)
    change("v3\n")
    code, out = run(LLM_HARNESS_INSTALLING="1")
    check("an install the harness starts installs, and does not open the installed menu", installed() == "v3\n" and "MENU OPENED" not in out, out)
    code, out = run()
    check("a start by hand still opens the menu", "MENU OPENED" in out, out)
finally:
    shutil.rmtree(base, ignore_errors=True)
print("install from a branch: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
