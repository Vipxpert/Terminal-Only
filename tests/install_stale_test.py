# /llm_harness/tests/install_stale_test.py
"""Install-stale test: a workspace whose harness.py differs from the running one makes the footer print INSTALL STALE, and a workspace holding an identical copy prints none. Temp git folders, against the given harness."""
import os, shutil, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV["LLM_HARNESS_FETCH"] = "off"
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def footer(ws):
    text = "@SCRIPT [P: stale test]\n@WORKSPACE %s\n@SESSION a | a work\n@LIST_DIR /\n" % ws
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180, env=ENV).stdout.decode("utf-8", "replace")


def main():
    ws = tempfile.mkdtemp(prefix="harness-stale-")
    subprocess.run(["git", "init", "-q"], cwd=ws, check=True)
    open(os.path.join(ws, "harness.py"), "w").write("# some other harness\n")
    out = footer(ws)
    check("a workspace harness.py that differs from the running one prints INSTALL STALE", "=== INSTALL STALE" in out, out)
    ws2 = tempfile.mkdtemp(prefix="harness-stale-same-")
    subprocess.run(["git", "init", "-q"], cwd=ws2, check=True)
    shutil.copy(HARNESS, os.path.join(ws2, "harness.py"))
    out = footer(ws2)
    check("an identical copy prints no INSTALL STALE line", "=== INSTALL STALE" not in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
