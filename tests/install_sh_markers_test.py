# /llm_harness/tests/install_sh_markers_test.py
"""Setup test: run.sh refuses a harness.py that has real merge conflict markers at the start of a line, says so, and installs nothing. Runs in a temp folder with a fake home; skips when no sh is available."""
import os, shutil, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def main():
    sh = shutil.which("sh")
    if not sh:
        print("SKIP install_sh_markers_test: no sh found")
        return
    src = tempfile.mkdtemp(prefix="harness-setupsh-src-")
    home = tempfile.mkdtemp(prefix="harness-setupsh-home-")
    open(os.path.join(src, "run.sh"), "wb").write(open(os.path.join(ROOT, "run.sh"), "rb").read().replace(b"\r\n", b"\n"))
    with open(os.path.join(src, "harness.py"), "w", encoding="utf-8", newline="\n") as f:
        f.write("# x\n<<<<<<< HEAD\nx = 1\n=======\nx = 2\n>>>>>>> origin/main\n")
    with open(os.path.join(src, "workflow_commands.txt"), "w", encoding="utf-8", newline="\n") as f:
        f.write("rules\n")
    env = dict(os.environ, HOME=home, USERPROFILE=home, NO_PAUSE="1", LLM_HARNESS_INSTALLING="1", LLM_SKIP_DOCKER="1")
    p = subprocess.run([sh, os.path.join(src, "run.sh")], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env, cwd=src)
    out = p.stdout.decode("utf-8", "replace")
    ok = "unresolved merge conflict markers" in out and not os.path.exists(os.path.join(home, ".llm_harness", "harness.py"))
    print("%s run.sh refuses a harness.py with real conflict markers and installs nothing" % ("PASS" if ok else "FAIL"))
    if not ok:
        print("    ..." + out[-1200:].replace("\n", "\n    "))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
