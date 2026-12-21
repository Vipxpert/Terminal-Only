# /llm_harness.swarm-readme-intro-integrate/tests/wait_default_test.py
"""Wait-default test: the default message-wait limit is unlimited in the chat flow and 600 seconds in auto-shell. Imports the given harness."""
import importlib.util, os, sys

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []


def check(name, ok):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))


def main():
    for k in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID"):
        os.environ.pop(k, None)
    spec = importlib.util.spec_from_file_location("lh", HARNESS)
    mod = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(mod)
    except ImportError:
        print("SKIP wait_default (in-process; the Rust test suite_ports::wait_default has these checks)")
        sys.exit(0)
    check("the chat flow default wait has no time limit", mod.default_wait_secs() == float("inf"))
    os.environ["LLM_HARNESS_AGENT"] = "1"
    check("the auto-shell default wait is 600 seconds", mod.default_wait_secs() == 600.0)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
