# /llm_harness.swarm-readme-intro-integrate/tests/ps_inline_program_test.py
"""2026-12-19: a chat's python -c build wrapper failed in PowerShell, which ends a double-quoted text at an escaped quote. Such an inline program is refused with the file route named; programs with only single quotes inside, and other commands, still run. Imports the given harness."""
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="ps-inline-home-")
sys.path.insert(0, os.path.dirname(HARNESS))
try:
    import harness as hh  # noqa: E402
except ImportError:
    print("SKIP ps inline program (in-process; the Rust test suite_ports::ps_inline_program has these checks)")
    sys.exit(0)

q = hh.run_git.__globals__["ps_quote_problem"]
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-600:])


bad = q('python -c "import subprocess; print(\\"Unity.exe\\")"')
check("an inline python program with an escaped quote is refused", bad and "@NEW_FILE /tools/" in bad, bad)
check("node -e the same", q('node -e "console.log(\\"x\\")"'))
check("an inline program with single quotes inside runs", q("python -c \"print('ok')\"") is None)
check("a plain command with an escaped quote elsewhere runs", q('git log --format="%h \\"%s\\""') is None)
check("the bash-style $ escape is still refused", q('ssh pi "echo \\$HOME"'))
print("ps inline program: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
