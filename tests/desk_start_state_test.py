# /llm_harness.swarm-readme-intro-desk-suites/tests/desk_start_state_test.py
"""A script the user just answered with y shows as RUNNING without going back to WAITS FOR YOU: not when its live file appears before its claim, and not on the look after; it is RUNNING once the claim is there, and the starting mark goes only once the run has a result."""
import importlib.util, os, sys, tempfile, time

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    " + str(out)[-600:])


def main():
    os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-dss-home-")
    harness = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO, "harness.py")
    try:
        spec = importlib.util.spec_from_file_location("lh_desk_start_state", harness)
        m = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(m)
    except (ImportError, FileNotFoundError):
        print("SKIP desk start state (in-process; the Rust test suite_ports_desk::desk_start_state has these checks)")
        sys.exit(0)
    d = tempfile.mkdtemp(prefix="harness-dss-desk-")
    m.desk_dir = lambda: d
    item = {"id": "1-x", "session": "a", "at": time.time(), "script": "@SESSION a\n", "ws": d}
    m.desk_items = lambda s: [item]
    cache = {"_starting": {item["id"]: time.time()}}

    def state():
        e = [x for x in m.desk_entries("a", d, cache) if x.get("kind") == "ask"][0]
        return "running" if e["running"] else ("waiting" if e["waiting"] else "other")

    check("just answered with y, it shows as running", state() == "running")
    open(m.desk_live_path(item), "w").close()
    s1, s2 = state(), state()
    check("its live file with no claim yet keeps it running, on this look and the next", s1 == "running" and s2 == "running", (s1, s2))
    with open(m.desk_result_path(item) + ".claim", "w") as f:
        f.write(str(os.getpid()))
    check("with its claim it is running", state() == "running")
    os.remove(m.desk_result_path(item) + ".claim")
    os.remove(m.desk_live_path(item))
    item["_result"] = {"state": "ran", "exit": 0}
    state()
    check("once it has a result the starting mark goes", item["id"] not in cache["_starting"], cache["_starting"])
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
