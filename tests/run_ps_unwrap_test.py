# /llm_harness.swarm-readme-intro-integrate/tests/run_ps_unwrap_test.py
"""PowerShell unwrap test for llm_harness: a 'powershell -Command "<text>"' @RUN, which already runs in PowerShell, runs <text> directly so its $ words reach PowerShell; other shapes are left alone. Calls the real unwrap_powershell."""
import importlib.util, os, sys

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
h = importlib.util.module_from_spec(spec)
try:
    spec.loader.exec_module(h)
except ImportError:
    print("SKIP run_ps_unwrap (in-process; the Rust test suite_ports::run_ps_unwrap has these checks)")
    sys.exit(0)
RESULTS = []


def check(name, ok, got=None):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    got: %r" % (got,))


cases = [
    ('powershell -Command "1..3 | % { $_ * 2 }"', "1..3 | % { $_ * 2 }", "a plain wrapper gives its text with $_ intact"),
    ('powershell -NoProfile -NonInteractive -Command "for ($i=0; $i -lt 2; $i++) { $i }"', "for ($i=0; $i -lt 2; $i++) { $i }", "flags before -Command are allowed"),
    ('pwsh.exe -ExecutionPolicy Bypass -c "Write-Output `"hi $env:USERNAME`""', 'Write-Output "hi $env:USERNAME"', "pwsh, -c and escaped quotes"),
    ("powershell -Command 'Get-Date'", None, "single quotes are left alone (PowerShell keeps their $ words)"),
    ('powershell -File run.ps1', None, "-File is left alone"),
    ('powershell -Command "a" "b"', None, "two quoted parts are left alone"),
    ('python -c "print(1)"', None, "another program is left alone"),
]
for cmd, want, name in cases:
    got = h.unwrap_powershell(cmd)
    check(name, got == want, got)
print("\n%d passed, %d failed" % (RESULTS.count(True), RESULTS.count(False)))
sys.exit(0 if all(RESULTS) else 1)
