# /llm_harness/tests/empty_script_test.py
"""An empty script (a PowerShell here-string pasted into Git Bash) stops at once and shows the form that works in that shell."""
import os
from harness_source import project_dir
MEMORY_DIR = project_dir()
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "harness.py")


def run(env_extra):
    env = {k: v for k, v in os.environ.items() if k not in ("MSYSTEM", "SHELL")}
    env.update(env_extra)
    d = tempfile.mkdtemp(prefix="harness-empty-")
    env["HOME"] = env["USERPROFILE"] = d
    p = subprocess.run([sys.executable, os.path.abspath(HARNESS)], input=b"\n  \n", stdout=subprocess.PIPE, stderr=subprocess.STDOUT, cwd=d, env=env, timeout=60)
    return p.stdout.decode("utf-8", "replace"), os.listdir(d)


def check(ok, what):
    print("%s %s" % ("PASS" if ok else "FAIL", what))


def main():
    out, left = run({"MSYSTEM": "MINGW64"})
    check("EMPTY SCRIPT" in out and "<<'EOF'" in out and "Git Bash (MINGW64)" in out, "Git Bash gets the heredoc form")
    check("EXECUTING" not in out and "REFUSED" not in out, "an empty script runs nothing")
    check(not [x for x in left if x != MEMORY_DIR], "an empty script leaves nothing in the folder it ran in")
    out, _ = run({"SHELL": "/bin/bash"})
    check("<<'EOF'" in out and "a POSIX shell" in out, "a POSIX shell gets the heredoc form")
    out, _ = run({})
    check("EMPTY SCRIPT" in out and "'@ | python" in out and "<<'EOF'" not in out, "PowerShell gets the here-string form")


if __name__ == "__main__":
    main()
