# /llm_harness.swarm-readme-intro-integrate/tests/sandbox_mount_test.py
"""Sandbox mount test: a container that sees the project folder empty, or missing its files, is caught at the start."""
import importlib.util
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="mount-home-")
spec = importlib.util.spec_from_file_location("hh_mt", HARNESS)
h = importlib.util.module_from_spec(spec)
try:
    spec.loader.exec_module(h)
except ImportError:
    print("SKIP sandbox_mount (in-process; the Rust test suite_ports::sandbox_mount has these checks)")
    sys.exit(0)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-800:]))


root = tempfile.mkdtemp(prefix="mount-ws-")
for n in ("src", "Cargo.toml", ".git"):
    open(os.path.join(root, n), "w").close()
check("an empty /work is caught, naming the files it lacks", sorted(h.sandbox_mount_missing(root, "")) == ["Cargo.toml", "src"])
check("a /work that sees the project passes", h.sandbox_mount_missing(root, ".git\nCargo.toml\nsrc\n") == [])
check("a folder that cannot be read is not blamed on the mount", h.sandbox_mount_missing(os.path.join(root, "nope"), "") == [])
print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
