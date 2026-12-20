# /llm_harness.swarm-readme-intro-integrate/tests/trust_queued_host_test.py
"""Trust queued host test: a --trust run from the desk trusts the chat that queued it (LLM_HARNESS_DESK_HOST), not the chat the session record still names, and the desk passes the queuing chat only for a harness command."""
import importlib.util
import inspect
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="tqh-home-")
os.environ.pop("LLM_HARNESS_DESK_HOST", None)
spec = importlib.util.spec_from_file_location("hh_tqh", HARNESS)
h = importlib.util.module_from_spec(spec)
try:
    spec.loader.exec_module(h)
except ImportError:
    print("SKIP trust_queued_host (in-process; the Rust test suite_ports::trust_queued_host has these checks)")
    sys.exit(0)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-600:]))


rec = {"host": "claude-code", "host_session_id": "old-chat"}
check("typed at the terminal, the session's recorded chat is trusted", h.trust_host_id(rec) == "old-chat")
os.environ["LLM_HARNESS_DESK_HOST"] = "new-chat"
check("queued from the desk, the chat that queued it is trusted", h.trust_host_id(rec) == "new-chat")
check("even when the record names no chat yet", h.trust_host_id({}) == "new-chat")
os.environ.pop("LLM_HARNESS_DESK_HOST")
src = inspect.getsource(h.desk_act)
check("the desk passes the queuing chat for a harness command only", 'item.get("argv") and item.get("host")' in src and 'env.pop("LLM_HARNESS_DESK_HOST", None)' in src)
print("trust queued host: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
