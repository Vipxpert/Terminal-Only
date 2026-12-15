# /llm_harness/tests/state_lock_test.py
"""The harness lock is the system's: a second process waits while it is held, takes it at once when its holder is killed, the lock file stays, slow waits and holds are logged, and a session tree asked for under the lock is written after it."""
import os, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import harness as hh  # noqa: E402

RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[:1500])


def holder(lock, ready, secs):
    code = "import sys,time; sys.path.insert(0, %r); import harness as hh\nwith hh.file_lock(%r):\n    open(%r, 'w').close(); time.sleep(%s)\n" % (ROOT, lock, ready, secs)
    return subprocess.Popen([sys.executable, "-c", code])


def wait_ready(ready):
    end = time.time() + 30
    while time.time() < end and not os.path.exists(ready):
        time.sleep(0.05)
    return os.path.exists(ready)


def main():
    tmp = tempfile.mkdtemp(prefix="harness-lock-")
    lock = os.path.join(tmp, "state.lock")
    log = os.path.join(tmp, "lock_times.log")
    hh.lock_times_path = lambda: log

    ready = os.path.join(tmp, "r1")
    p = holder(lock, ready, 1.5)
    up = wait_ready(ready)
    t = time.time()
    with hh.file_lock(lock):
        waited = time.time() - t
    p.wait()
    check("a second process waits while the lock is held", up and waited > 0.8, "ready=%s waited=%.2f" % (up, waited))
    check("the lock file stays after release (nothing to delete, so no delete-pending race)", os.path.exists(lock))
    check("a wait that long is logged with its lock, wait and hold", os.path.exists(log) and "state.lock wait=" in open(log, encoding="utf-8").read(), open(log, encoding="utf-8").read() if os.path.exists(log) else "no log")

    ready = os.path.join(tmp, "r2")
    p = holder(lock, ready, 60)
    up = wait_ready(ready)
    p.kill()
    p.wait()
    t = time.time()
    with hh.file_lock(lock):
        waited = time.time() - t
    check("a holder that is killed frees the lock at once, with no stale-file rule", up and waited < 2, "ready=%s waited=%.2f" % (up, waited))

    old = os.path.join(tmp, "old.lock")
    open(old, "w").write("12345")
    os.utime(old, (time.time() - 3600, time.time() - 3600))
    t = time.time()
    with hh.file_lock(old):
        waited = time.time() - t
    check("a lock file left by the old harness is no obstacle", waited < 1, "waited=%.2f" % waited)

    calls = []
    hh.flush_session_tree = lambda: calls.append(hh.LOCK_DEPTH[0])
    with hh.file_lock(lock):
        hh.request_session_tree()
        inside = list(calls)
    check("a session tree asked for under the lock is written once it is released, not while others wait", inside == [] and calls == [0], "inside=%s calls=%s" % (inside, calls))
    hh.request_session_tree()
    check("outside a lock it is written at once", calls == [0, 0], calls)

    print("state lock: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
