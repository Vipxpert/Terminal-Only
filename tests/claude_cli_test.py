# /llm_harness/tests/claude_cli_test.py
"""Claude Code CLI test: host_cli_path finds a host program on PATH or else in ~/.local/bin (where Claude Code's installer leaves it off PATH), and setup's optional offer_claude_cli asks only a person at the terminal, asks each question once, installs on a yes and says to sign in. The installer and the answers are faked. Imports the given harness."""
import contextlib, importlib.util, io, os, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[:1500])


def main():
    try:
        spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
        h = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(h)
    except (ImportError, FileNotFoundError):
        print("SKIP claude cli (in-process; the Rust test suite_ports_sessions::claude_cli_suite has these checks)")
        return 0
    root = tempfile.mkdtemp(prefix="harness-claude-cli-")
    saved_env = {k: os.environ.get(k) for k in ("HOME", "USERPROFILE", "LLM_HARNESS_HOME", "LLM_SKIP_CLAUDE", "PATH")}
    real = (h.shutil.which, h.subprocess.run, h.setup_interactive, h.setup_ask)
    os.environ["HOME"] = os.environ["USERPROFILE"] = root
    os.environ["LLM_HARNESS_HOME"] = os.path.join(root, "hh")
    os.environ.pop("LLM_SKIP_CLAUDE", None)
    bindir = os.path.join(root, ".local", "bin")
    exe = os.path.join(bindir, "claude.exe" if os.name == "nt" else "claude")
    asks, installs = [], []
    try:
        h.shutil.which = lambda n, *a, **k: None
        check("no claude anywhere: None", h.host_cli_path("claude") is None)
        os.makedirs(bindir)
        open(exe, "w").close()
        check("claude off PATH in ~/.local/bin is found", h.host_cli_path("claude") == exe, h.host_cli_path("claude"))
        h.shutil.which = lambda n, *a, **k: "/usr/bin/" + n
        check("claude on PATH wins", h.host_cli_path("claude") == "/usr/bin/claude")
        h.shutil.which = lambda n, *a, **k: None
        os.remove(exe)
        h.subprocess.run = lambda cmd, *a, **k: (installs.append(cmd), os.makedirs(bindir, exist_ok=True), open(exe, "w").close(), type("R", (), {"returncode": 0})())[-1]
        h.setup_interactive = lambda: False
        h.setup_ask = lambda q: (asks.append(q), True)[1]
        h.offer_claude_cli()
        check("no person at the terminal: nothing asked or installed", not asks and not installs, asks)
        h.setup_interactive = lambda: True
        os.environ["LLM_SKIP_CLAUDE"] = "1"
        h.offer_claude_cli()
        check("LLM_SKIP_CLAUDE=1 skips it", not asks and not installs, asks)
        os.environ.pop("LLM_SKIP_CLAUDE")
        h.setup_ask = lambda q: (asks.append(q), False)[1]
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            h.offer_claude_cli()
        check("a no installs nothing and says how to install later", len(asks) == 1 and not installs and "install it later" in out.getvalue(), out.getvalue())
        h.offer_claude_cli()
        check("a no is not asked again", len(asks) == 1, asks)
        os.remove(os.path.join(os.environ["LLM_HARNESS_HOME"], "claude_cli_asked.json"))
        asks.clear()
        h.setup_ask = lambda q: (asks.append(q), True)[1]
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            h.offer_claude_cli()
        check("a yes runs the installer", len(installs) == 1 and installs[0] == h.CLAUDE_CLI_INSTALL, installs)
        check("and says to sign in once", "sign in to Claude Code once" in out.getvalue(), out.getvalue())
        if os.name != "nt":
            check("off PATH on Linux or macOS: it says how to add the folder", "export PATH=" in out.getvalue() and bindir in out.getvalue(), out.getvalue())
        installs.clear()
        asks.clear()
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            h.offer_claude_cli()
        check("installed already: no install asked", not installs and not any("install" in q for q in asks), asks)
    finally:
        h.shutil.which, h.subprocess.run, h.setup_interactive, h.setup_ask = real
        for k, v in saved_env.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
