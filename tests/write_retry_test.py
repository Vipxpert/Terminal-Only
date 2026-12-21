# /llm_harness.swarm-readme-intro-integrate/tests/write_retry_test.py
"""Write-retry test for llm_harness: a file that is locked for a moment (open fails with EINVAL or EACCES, as on Windows when a scanner holds it) is written once it frees up, instead of crashing the run; another error still raises."""
import errno, importlib.util, os, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")


def main():
    spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
    h = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(h)
    except ImportError:
        print("SKIP write_retry (in-process; the Rust test suite_ports::write_retry has these checks)")
        sys.exit(0)
    h.time.sleep = lambda s: None
    real_open, fails = open, [2]

    def flaky(path, mode="r", *a, **k):
        if "w" in mode and fails[0] > 0:
            fails[0] -= 1
            raise OSError(errno.EINVAL, "Invalid argument", path)
        return real_open(path, mode, *a, **k)

    target = os.path.join(tempfile.mkdtemp(prefix="harness-retry-"), "f.txt")
    h.open = flaky
    h.write_bytes(target, b"done\n")
    ok1 = real_open(target, "rb").read() == b"done\n" and fails[0] == 0
    print("%s a briefly locked file is written once it frees up" % ("PASS" if ok1 else "FAIL"))

    def broken(path, mode="r", *a, **k):
        raise OSError(errno.ENOSPC, "No space left on device", path)

    h.open = broken
    try:
        h.write_bytes(target, b"x")
        ok2 = False
    except OSError as e:
        ok2 = e.errno == errno.ENOSPC
    print("%s any other write error still raises at once" % ("PASS" if ok2 else "FAIL"))
    sys.exit(0 if ok1 and ok2 else 1)


if __name__ == "__main__":
    main()
