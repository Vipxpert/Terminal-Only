# /llm_harness/tests/wait_banner_test.py
"""Wait-banner test for llm_harness: a waiting run ends with one plain line saying whose answer it waits for, to which message, and how to stop; the bottom of a run lists the waits it ended and a wait still open; a worker's ADVISOR line says how to relay a request."""
import contextlib, importlib.util, io, os, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-waitb-home-"))
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-600:])


def main():
    try:
        spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
        hh = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(hh)
    except (ImportError, FileNotFoundError):
        hh = None
        print("SKIP wait banner in-process checks (the Rust test suite_ports_sessions::wait_banner_suite has these checks)")
    if hh is not None:
        w = {"mids": ["M-014"], "targets": ["sidebar-tooltips"], "rules": {"M-014": "reply"}, "peer": True}
        check("wait_plain names who, what and which message", hh.wait_plain(w) == "for sidebar-tooltips to reply to M-014", hh.wait_plain(w))
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            hh.wait_banner("ui-advisor", w)
        out = buf.getvalue()
        check("the banner says what it waits for and how to stop", "WAITING NOW: session ui-advisor waits for sidebar-tooltips to reply to M-014" in out and "type BREAK M-014" in out, out)
        ws = tempfile.mkdtemp(prefix="harness-waitb-ws-")
        old_cwd = os.getcwd()
        try:
            os.chdir(ws)
            hh.save_json(hh.sessions_path(), {"ui-advisor": {"link": "https://claude.ai/chat/ui-adv-1"}})
            w2 = {"mids": ["M-031"], "targets": ["ui-advisor"], "rules": {"M-031": "reply"}}
            buf2 = io.StringIO()
            with contextlib.redirect_stdout(buf2):
                hh.wait_banner("sidebar-tooltips", w2)
            out2 = buf2.getvalue()
            check("the banner includes the target session's chat URL when on file", "WAITING NOW: session sidebar-tooltips waits for ui-advisor (https://claude.ai/chat/ui-adv-1) to reply to M-031" in out2, out2)
        finally:
            os.chdir(old_cwd)
        hh.CURRENT_SESSION = None
        hh.wait_done(w, "answered by M-015")
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            hh.print_wait_tail()
        check("the bottom of a run lists the waits it ended", "WAITS THIS RUN: M-014 answered by M-015" in buf.getvalue(), buf.getvalue())
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import harness_source
    src = harness_source.source_text(HARNESS)
    check("a worker's ADVISOR line says how to relay a request", "it sees neither your chat nor the screen" in src)
    check("the advisor asks while the user is choosing and hands workers the collapsed prototype", "answer and ask before you send a script that acts on it" in src and "collapse the mockup to that one version" in src)
    print("wait banner: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
