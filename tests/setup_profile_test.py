# /llm_harness/tests/setup_profile_test.py
"""Setup profile test: a fresh install asks once between installing the optional tools now (full) and on first need (minimal) and remembers it; an existing install is never asked and keeps the old steps; setup_extras acts on the answer."""
import builtins
import contextlib
import importlib.util
import io
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
HOME = tempfile.mkdtemp(prefix="setup-profile-")
os.environ["LLM_HARNESS_HOME"] = HOME
try:
    spec = importlib.util.spec_from_file_location("hh_setup", HARNESS)
    h = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(h)
except (ImportError, FileNotFoundError):
    print("SKIP setup profile (in-process; the Rust test suite_ports_sessions::setup_profile_suite has these checks)")
    sys.exit(0)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + str(out)[-600:]))


calls = []
h.ensure_docker = lambda *a, **k: calls.append("docker") or None
h.offer_claude_cli = lambda assume_yes=False: calls.append("claude-yes" if assume_yes else "claude-ask")
h.pygments_ready = lambda: False
h.pygments_install = lambda: calls.append("pygments") or None
h.setup_interactive = lambda: True
asked = []


def answer(text):
    def fake(*a):
        asked.append(1)
        return text
    return fake


def run(text):
    del calls[:], asked[:]
    builtins.input = answer(text)
    with contextlib.redirect_stdout(io.StringIO()) as buf:
        prof = h.setup_extras()
    return prof, buf.getvalue()


mark = os.path.join(h.home_dir(), "setup_profile.json")
prof, out = run("f")
check("a fresh install asks once, and full installs Docker, Claude Code (without a second question) and Pygments", prof == "full" and asked and calls == ["docker", "claude-yes", "pygments"] and os.path.exists(mark), (prof, calls, out))
os.remove(mark)
prof, out = run("")
check("a fresh install that answers Enter is minimal and installs nothing now, saying when each tool is offered", prof == "minimal" and calls == [] and "first" in out, (prof, calls, out))
open(os.path.join(h.home_dir(), "harness.py"), "w").close()
prof, out = run("f")
check("the remembered answer holds on later runs, with no question", prof == "minimal" and not asked and calls == [], (prof, calls, asked))
os.remove(mark)
prof, out = run("f")
check("an existing install from before the choice is never asked and keeps the old steps (Docker, the Claude Code offer)", prof == "existing" and not asked and calls == ["docker", "claude-ask"], (prof, calls, asked))
h.setup_interactive = lambda: False
os.remove(os.path.join(h.home_dir(), "harness.py"))
prof, out = run("f")
check("with no one at the terminal a fresh install asks nothing and remembers nothing", prof == "existing" and not asked and not os.path.exists(mark), (prof, asked))
print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
