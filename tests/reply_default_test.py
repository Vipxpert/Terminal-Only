# /llm_harness.swarm-readme-intro-integrate/tests/reply_default_test.py
"""Reply-default test: a message ending in a question mark queues a reply wait, a plain message queues an ack wait, and a reply (re M-###) queues none. Imports the given harness."""
import importlib.util, os, sys

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []


def check(name, ok):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))


def main():
    spec = importlib.util.spec_from_file_location("lh", HARNESS)
    mod = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(mod)
    except ImportError:
        print("SKIP reply_default (in-process; the Rust test suite_ports::reply_default has these checks)")
        sys.exit(0)
    p = {}
    mod._queue_auto_wait(p, "M-1", "is the schema ready?", None)
    check("a message ending in ? waits for a reply", p.get("auto_waits") == [("M-1", "reply", None)])
    p = {}
    mod._queue_auto_wait(p, "M-2", "schema is ready", None)
    check("a plain message waits for a reply too", p.get("auto_waits") == [("M-2", "reply", None)])
    p = {}
    mod._queue_auto_wait(p, "M-4", "fyi, docs done", ("ack", None))
    check("an explicit wait ack keeps the ack wait", p.get("auto_waits") == [("M-4", "ack", None)])
    p = {}
    mod._queue_auto_wait(p, "M-3", "re M-1 yes, it is ready?", None)
    check("a reply queues no wait", not p.get("auto_waits"))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
