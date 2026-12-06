# /llm_harness/tests/install_markers_test.py
"""Setup test (Windows): run.cmd refuses a harness.py that has real merge conflict markers at the start of a line, says so, and installs nothing. Runs in a temp folder with a fake home, so the real install is never touched."""
import os, shutil, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def main():
    if os.name != "nt":
        print("SKIP install_markers_test: Windows only")
        return
    src = tempfile.mkdtemp(prefix="harness-setup-src-")
    home = tempfile.mkdtemp(prefix="harness-setup-home-")
    shutil.copy(os.path.join(ROOT, "run.cmd"), src)
    with open(os.path.join(src, "harness.py"), "w", encoding="utf-8") as f:
        f.write("# x\n<<<<<<< HEAD\nx = 1\n=======\nx = 2\n>>>>>>> origin/main\n")
    with open(os.path.join(src, "workflow_commands.txt"), "w", encoding="utf-8") as f:
        f.write("rules\n")
    env = dict(os.environ, USERPROFILE=home, LLM_HARNESS_INSTALLING="1", LLM_SKIP_DOCKER="1")
    p = subprocess.run(["cmd", "/d", "/c", os.path.join(src, "run.cmd")], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env, cwd=src)
    out = p.stdout.decode("utf-8", "replace")
    ok = "unresolved merge conflict markers" in out and not os.path.exists(os.path.join(home, ".llm_harness", "harness.py"))
    print("%s run.cmd refuses a harness.py with real conflict markers and installs nothing" % ("PASS" if ok else "FAIL"))
    if not ok:
        print("    ..." + out[-1200:].replace("\n", "\n    "))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
