# /llm_harness.swarm-readme-intro-integrate/tests/menu_fallbacks_test.py
"""The fallbacks for a paste that a terminal cannot run and for a bare @HELP: the menu's s takes the harness script out of a copied PowerShell or bash command (or a bare script), refuses text with no @WORKSPACE line, and a bare @HELP lists what help covers."""
import importlib.util, os, subprocess, sys, tempfile

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO, "harness.py")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    " + repr(out)[-700:])


def main():
    spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
    h = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(h)
    except ImportError:
        h = None
        print("SKIP menu_fallbacks in-process checks (the Rust test suite_ports::menu_fallbacks has the paste parsing)")
    if h is not None:
        body = "@SESSION a | b\n@WORKSPACE D:\\x\n@PROBE /a.py | Lines | 1-2\n"
        ps = "@'\r\n" + body.replace("\n", "\r\n") + "'@ | python 'C:\\h\\harness.py'\r\n"
        got = h.clipboard_script(ps)
        check("a copied PowerShell command gives the script between the here-string marks", got.replace("\r", "") == body, got)
        sh = "python3 ~/.llm_harness/harness.py <<'EOF'\n" + body + "EOF\n"
        check("a copied bash heredoc gives the script inside it", h.clipboard_script(sh) == body, h.clipboard_script(sh))
        check("a bare script is taken as it is", h.clipboard_script(body) == body)
        check("text with no @WORKSPACE line is refused", h.clipboard_script("hello\nworld") == "" and h.clipboard_script(None) == "")
        import contextlib, io
        answers, runs, real_run = iter(["", "", "r", "q"]), [], h.subprocess.run
        h.ask_line, h.clipboard_text = (lambda prompt: next(answers)), (lambda: ps)
        h.subprocess.run = lambda args, **kw: runs.append(kw.get("input"))
        buf = io.StringIO()
        try:
            with contextlib.redirect_stdout(buf):
                h.run_clipboard_script()
        finally:
            h.subprocess.run = real_run
        out = buf.getvalue()
        check("paste mode runs the copied script on Enter, skips a second Enter on the same script, runs it again on r and ends on q", len(runs) == 2 and runs[0].decode("utf-8").replace("\r", "") == body and "still holds the script that just ran" in out, out + repr(runs))
    with tempfile.TemporaryDirectory() as ws:
        script = "@SESSION fb | test help\n@WORKSPACE %s\n@HELP\n" % ws
        p = subprocess.run([sys.executable, HARNESS], input=script, text=True, capture_output=True, encoding="utf-8")
        out = p.stdout + p.stderr
    check("a bare @HELP lists what help covers instead of 'no directive named @'", "=== HELP: what it covers ===" in out and "@HELP COMMANDS" in out and "no directive named @ " not in out, out[-1500:])
    print("menu fallbacks: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
