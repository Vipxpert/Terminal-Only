# /llm_harness/tests/menu_reach_test.py
"""The menu's project list never waits long on a folder that does not answer (a network share or a drive no longer there, where os.path.isdir can hang for minutes on Windows): it is listed and marked, the other folders are listed, and choosing it says it does not answer instead of hanging."""
import contextlib, importlib.util, io, json, os, sys, tempfile, time

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def main():
    base = tempfile.mkdtemp(prefix="harness-menu-reach-")
    home, real = os.path.join(base, "home"), os.path.join(base, "real")
    os.makedirs(home)
    os.makedirs(real)
    slow, gone = os.path.join(base, "slow-share"), os.path.join(base, "gone")
    json.dump({"projects": {real: {"last_used": time.time()}, slow: {"last_used": time.time() - 60}, gone: {"last_used": time.time() - 120}}}, open(os.path.join(home, "projects.json"), "w"))
    os.environ["LLM_HARNESS_HOME"] = home
    try:
        spec = importlib.util.spec_from_file_location("hh_reach", HARNESS)
        hh = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(hh)
    except (ImportError, FileNotFoundError):
        print("SKIP menu reach (in-process; the Rust test suite_ports_skills::menu_reach_suite has these checks)")
        sys.exit(0)
    isdir = os.path.isdir

    def hanging(p):
        if "slow-share" in str(p):
            time.sleep(8)
            return True
        return isdir(p)
    answers = ["2", "q"]
    hh.ask_line = lambda prompt: answers.pop(0) if answers else None
    hh.os.path.isdir = hanging
    buf = io.StringIO()
    began = time.time()
    try:
        with contextlib.redirect_stdout(buf):
            got = hh.menu_projects()
    finally:
        hh.os.path.isdir = isdir
    took, out = time.time() - began, buf.getvalue()
    check("the list shows at once though one folder does not answer", took < 5 and real in out, (took, out))
    check("the folder that does not answer is listed and marked", slow in out and "not reachable right now" in out, out)
    check("a folder that is gone is left out", gone not in out, out)
    check("choosing the folder that does not answer says so and asks again instead of hanging", "does not answer right now" in out and got is None, (got, out))
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
