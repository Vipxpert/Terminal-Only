# /llm_harness.swarm-readme-intro-desk-suites/tests/desk_notify_test.py
"""The desk's native notification: its texts reach PowerShell through the environment, never inside the script; it is on by default, off with "notify": false in desk_prefs.json and under the test runner; off Windows nothing is sent."""
import importlib.util, os, sys, tempfile

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    " + str(out)[-600:])


def main():
    os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-dn-home-")
    os.environ.pop("LLM_HARNESS_NO_REAL_TABS", None)
    suite = os.environ.pop("LLM_SUITE_RUN", None)
    harness = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO, "harness.py")
    try:
        spec = importlib.util.spec_from_file_location("lh_desk_notify", harness)
        m = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(m)
    except (ImportError, FileNotFoundError):
        print("SKIP desk notify (in-process; the Rust test suite_ports_desk::desk_notify_suite has these checks)")
        sys.exit(0)
    evil = "x'); Remove-Item C:\\ -Recurse; ('"
    args, env = m.desk_notify_cmd("chat a waits", evil)
    check("the texts go through the environment, never into the script", evil not in " ".join(args) and env["_LH_BODY"] == evil and env["_LH_TITLE"] == "chat a waits", args)
    check("it uses Windows PowerShell, hidden, with no profile", args[0] == "powershell" and "-NoProfile" in args and "Hidden" in args)
    check("notifications are on by default", m.desk_notify_on())
    m.desk_pref_set(notify=False)
    check("notify false in desk_prefs.json turns them off", not m.desk_notify_on())
    m.desk_pref_set(notify=True)
    os.environ["LLM_HARNESS_NO_REAL_TABS"] = "1"
    check("the test runner never sends one", not m.desk_notify_on())
    os.environ.pop("LLM_HARNESS_NO_REAL_TABS", None)
    os.environ["LLM_SUITE_RUN"] = "1"
    check("nor under the suite marker a test cannot drop with the LLM_HARNESS_ prefix", not m.desk_notify_on())
    if suite is None:
        os.environ.pop("LLM_SUITE_RUN", None)
    if os.name != "nt":
        check("off Windows nothing is sent", m.desk_notify("a", {"id": "1", "script": "@SESSION a\n"}) is False)
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
