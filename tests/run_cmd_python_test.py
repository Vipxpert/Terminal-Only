# /llm_harness/tests/run_cmd_python_test.py
"""run.cmd without a working python: it stops at once with a message naming the fix and exit code 1, instead of a window that closes before anything can be read. Windows only."""
import os, subprocess, sys, tempfile

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def main():
    if os.name != "nt":
        print("SKIP run.cmd is Windows only")
        return 0
    system32 = os.path.join(os.environ.get("SystemRoot", r"C:\Windows"), "System32")
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith("LLM_")}
    env["PATH"] = system32
    p = subprocess.run(["cmd.exe", "/d", "/c", os.path.join(REPO, "run.cmd"), "--install-only"], input=b"\n", stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env, cwd=tempfile.gettempdir(), timeout=60)
    out = p.stdout.decode("utf-8", "replace")
    check("without python on PATH, run.cmd stops with a message that names the fix", "Python could not be started" in out and "Install for all users" in out, out)
    check("and exits with code 1 before any install step", p.returncode == 1 and "llm_harness setup" not in out, out)
    print("run.cmd python: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
