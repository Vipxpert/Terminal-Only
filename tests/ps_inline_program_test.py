# /llm_harness/tests/ps_inline_program_test.py
"""2026-12-19: a chat's python -c build wrapper failed in PowerShell, which ends a double-quoted text at an escaped quote. Such an inline program is refused with the file route named; programs with only single quotes inside, and other commands, still run. Runs the given program: each command is a manual chat's @RUN."""
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE", "CODEX_", "OPENCODE")) or k in ("LLM_HARNESS_SELF", "LLM_HARNESS_BIN")}
ENV.update(LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="ps-inline-home-"), LLM_SKIP_DOCKER="1")
WS = tempfile.mkdtemp(prefix="ps-inline-ws-")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-600:])


def run(cmd):
    """What a manual chat's '@RUN <cmd>' prints, up to the footer."""
    text = "@WORKSPACE %s\n@SESSION s | ps inline\n@RUN %s\n" % (WS, cmd)
    p = subprocess.run([sys.executable, HARNESS, "--shell", "powershell"], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=ENV, timeout=120)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== THIS SESSION")[0]


def refused(out):
    return "REFUSED" in out and "=== RUN:" not in out


CHECKS = ["an inline python program with an escaped quote is refused", "node -e the same", "an inline program with single quotes inside runs", "a plain command with an escaped quote elsewhere runs", "the bash-style $ escape is still refused"]
# Comment (constraint): the check guards PowerShell's quoting, so both programs apply it only on Windows, to a manual chat's @RUN that goes through PowerShell (--shell powershell); elsewhere @RUN goes through bash, where these commands are fine
if os.name != "nt":
    for name in CHECKS:
        print("SKIP %s: the quote check applies only on Windows, where @RUN goes through PowerShell (the Rust tests suite_ports::ps_inline_program and deskguard check ps_quote_problem itself)" % name)
    sys.exit(0)
bad = run('python -c "import subprocess; print(\\"Unity.exe\\")"')
check("an inline python program with an escaped quote is refused", refused(bad) and "@NEW_FILE /tools/" in bad, bad)
out = run('node -e "console.log(\\"x\\")"')
check("node -e the same", refused(out), out)
out = run("python3 -c \"print('ok')\"")
check("an inline program with single quotes inside runs", not refused(out) and "=== RUN:" in out, out)
out = run('git log --format="%h \\"%s\\""')
check("a plain command with an escaped quote elsewhere runs", not refused(out) and "=== RUN:" in out, out)
out = run('ssh pi "echo \\$HOME"')
check("the bash-style $ escape is still refused", refused(out), out)
print("ps inline program: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
