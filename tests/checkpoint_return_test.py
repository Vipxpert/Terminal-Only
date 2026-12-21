# /llm_harness/tests/checkpoint_return_test.py
"""Checkpoint return test: a keep, discard or rollback answered while the project is on another branch switches it to the checkpoint branch when nothing would come along, refuses with uncommitted changes, and on a network drive whose only changes are file modes stops tracking modes and switches."""
import importlib.util
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="cpr-home-")
for k, v in (("GIT_AUTHOR_NAME", "t"), ("GIT_AUTHOR_EMAIL", "t@t"), ("GIT_COMMITTER_NAME", "t"), ("GIT_COMMITTER_EMAIL", "t@t")):
    os.environ[k] = v
spec = importlib.util.spec_from_file_location("hh_cpr", HARNESS)
h = importlib.util.module_from_spec(spec)
try:
    spec.loader.exec_module(h)
except ImportError:
    print("SKIP checkpoint_return (in-process; the Rust test suite_ports::checkpoint_return_switch has these checks)")
    sys.exit(0)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-600:]))


def git(*a):
    return subprocess.run(["git"] + list(a), capture_output=True, text=True).stdout.strip()


def repo():
    d = tempfile.mkdtemp(prefix="cpr-")
    os.chdir(d)
    git("init", "-q", "-b", "main")
    git("config", "core.fileMode", "true")
    with open("run.sh", "w") as f:
        f.write("echo hi\n")
    os.chmod("run.sh", 0o755)
    git("add", "-A")
    git("commit", "-q", "-m", "start")
    git("branch", "trust/a")
    git("checkout", "-q", "-b", "trust/b")
    return d


def here():
    return git("rev-parse", "--abbrev-ref", "HEAD")


repo()
os.environ["LLM_HARNESS_DESK_NETWORK"] = "0"
check("a clean project on another branch switches to the checkpoint branch", h.checkpoint_return("trust/b", "trust/a") and here() == "trust/a", here())
check("and the other branch stays", git("rev-parse", "--verify", "--quiet", "trust/b") != "")

repo()
with open("run.sh", "a") as f:
    f.write("echo more\n")
ok = h.checkpoint_return("trust/b", "trust/a")
check("an uncommitted change refuses the switch", not ok and here() == "trust/b", here())

repo()
if os.name == "nt":
    # Comment (constraint): Windows files have no executable bit for os.chmod to clear, so the branch records run.sh as executable instead; the file on disk then differs from it in mode only
    git("update-index", "--chmod=+x", "run.sh")
    git("commit", "-q", "-m", "exec")
else:
    os.chmod("run.sh", 0o644)
check("a mode-only change on a local drive still refuses", not h.checkpoint_return("trust/b", "trust/a") and here() == "trust/b", here())
os.environ["LLM_HARNESS_DESK_NETWORK"] = "1"
ok = h.checkpoint_return("trust/b", "trust/a")
check("on a network drive a mode-only change stops mode tracking and switches", ok and here() == "trust/a" and git("config", "core.fileMode") == "false", (here(), git("config", "core.fileMode")))
print("checkpoint return: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
