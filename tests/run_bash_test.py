# /llm_harness.swarm-readme-intro-integrate/tests/run_bash_test.py
"""Run bash test: on Windows a bash-shell @RUN never lands in WSL's bash launcher (System32 or WindowsApps), where the machine's Windows programs answer only to their .exe names; it uses Git Bash, or PowerShell when there is none. The launcher check runs everywhere, the pick itself only on Windows. Imports the given harness."""
import importlib.util, os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[:1500])


def main():
    spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
    h = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(h)
    except ImportError:
        print("SKIP run_bash (in-process; the Rust test suite_ports::run_bash has the launcher checks)")
        sys.exit(0)
    check("WSL's System32 launcher is recognized", h.wsl_launcher(r"C:\Windows\System32\bash.exe"))
    check("WSL's WindowsApps alias is recognized", h.wsl_launcher("C:/Users/a/AppData/Local/Microsoft/WindowsApps/bash.exe"))
    check("Git Bash is not taken for WSL", not h.wsl_launcher(r"C:\Program Files\Git\bin\bash.exe"))
    if os.name != "nt":
        print("SKIP the bash pick itself is checked only on Windows")
    else:
        b = h.run_bash()
        check("on Windows a bash @RUN uses Git Bash or PowerShell, never WSL's launcher", b is None or not h.wsl_launcher(b), b)
        if b:
            ws = tempfile.mkdtemp(prefix="harness-bash-")
            env = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
            env["LLM_HARNESS_FETCH"] = "off"
            subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--shell", "bash"], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=env)
            script = "@SCRIPT [R: pathconv]\n@WORKSPACE %s\n@SESSION a | pathconv\n@RUN cmd.exe /c echo pathconv-ok\n" % ws
            out = subprocess.run([sys.executable, HARNESS], input=script.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=env).stdout.decode("utf-8", "replace")
            check("Git Bash passes 'cmd.exe /c' through as written", "pathconv-ok" in out, out[-1500:])
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
