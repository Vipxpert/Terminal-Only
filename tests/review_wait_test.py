# /llm_harness/tests/review_wait_test.py
"""While the user's keep with c or p runs (marked in review_busy.json), a chat's run waits for it and says so; a mark whose process is gone, or no mark, makes no wait; the keep clears its own mark even when it fails."""
import importlib.util, os, sys, tempfile, threading, time, io, contextlib

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    " + str(out)[-600:])


def main():
    home, ws = tempfile.mkdtemp(prefix="harness-rw-home-"), tempfile.mkdtemp(prefix="harness-rw-ws-")
    os.environ["LLM_HARNESS_HOME"] = home
    os.environ["LLM_HARNESS_AGENT"] = "claude-code"
    harness_path = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO, "harness.py")
    try:
        spec = importlib.util.spec_from_file_location("lh_review_wait", harness_path)
        m = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(m)
    except (ImportError, FileNotFoundError):
        print("SKIP review wait (in-process; the Rust test suite_ports_sessions::review_wait_suite has these checks)")
        sys.exit(0)
    os.chdir(ws)
    key = os.path.normcase(os.path.realpath("."))

    def wait():
        buf = io.StringIO()
        t0 = time.time()
        with contextlib.redirect_stdout(buf):
            m.review_wait()
        return buf.getvalue(), time.time() - t0

    out, took = wait()
    check("with no keep running, a run does not wait", took < 0.5 and not out, out)
    m.save_json(m.review_busy_path(), {key: {"since": time.time(), "pid": os.getpid()}})
    threading.Timer(1.2, lambda: m.save_json(m.review_busy_path(), {})).start()
    out, took = wait()
    check("while a keep runs, the run waits for it and says so", 1.0 <= took < 5 and "[WAITED" in out, (took, out))
    m.save_json(m.review_busy_path(), {key: {"since": time.time(), "pid": 999999}})
    out, took = wait()
    check("a mark left by a process that is gone makes no wait", took < 0.5 and not out, (took, out))

    def boom(*a):
        raise RuntimeError("keep failed")
    m.keep_and_trust_now = boom
    try:
        m.keep_and_trust({}, key)
    except RuntimeError:
        pass
    check("a keep that fails still clears its mark", key not in (m.load_json(m.review_busy_path(), {}) or {}))
    import inspect
    src = inspect.getsource(m.main)
    check("a run waits for the keep before it reads its trust, and only once", src.count("review_wait()") == 1 and src.index("review_wait()") < src.index('trusted = trust_for(P["session"])'))
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
