# /llm_harness/tests/install_after_keep_test.py
"""2026-12-19: a keep in --trust review printed INSTALLED five times while the installed harness stayed old. install_after_keep now judges the install by the installed files: an install that exits 0 but leaves them different says NOT INSTALLED and names the console command; one that brings them up to date says INSTALLED. Imports the given harness."""
import contextlib
import io
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="keep-install-home-")
sys.path.insert(0, os.path.dirname(HARNESS))
try:
    import harness as hh  # noqa: E402
except ImportError:
    # Comment: every check here replaces the installer's own steps (install_source, install_run, install_changes, install_blocked) to judge install_after_keep, which only an in-process harness.py allows
    print("SKIP install after keep (in-process: install_after_keep with its install steps replaced)")
    sys.exit(0)

RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-900:])


src = tempfile.mkdtemp(prefix="keep-install-src-")
for f in ("run.cmd", "run.sh", "harness.py"):
    open(os.path.join(src, f), "w").close()
os.chdir(src)
g = hh.install_after_keep.__globals__
g["install_source"] = lambda: src
g["install_blocked"] = lambda s: None
g["install_run"] = lambda s: 0


def keep(after):
    calls = []

    def changes(s, t):
        calls.append(1)
        return ["harness_core.py"] if len(calls) == 1 else after
    g["install_changes"] = changes
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        g["install_after_keep"]()
    return buf.getvalue()


out = keep(["harness_core.py", "workflow_commands.txt"])
check("an install that exits 0 but leaves the files old says NOT INSTALLED", "[NOT INSTALLED]" in out and "INSTALLED: the next" not in out and "harness_core.py" in out, out)
check("and names the console command a chat sends with @DESK --run", "@DESK --run " + g["INSTALL_CMD"] in out, out)
out = keep([])
check("an install that brings the files up to date says INSTALLED", "INSTALLED: the next harness command runs the kept code" in out and "[NOT INSTALLED]" not in out, out)
g["install_run"] = lambda s: 2
out = keep([])
check("a failing install still names its exit code", "the install exited 2" in out, out)
print("install after keep: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
