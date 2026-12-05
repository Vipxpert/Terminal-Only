# /llm_harness/tests/python_check_test.py
"""The Python check for Codex's Windows sandbox: a WindowsApps alias and a per-user install under the profile are named with the machine-wide fix; a machine-wide Python, no Python and other systems say nothing."""
import os, sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "adapters", "claude-code"))
from python_check import sandbox_python_risk

RESULTS = []
ENV = {"USERPROFILE": "C:\\Users\\Lenovo"}


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    " + repr(out))


def risk(path, os_name="nt"):
    return sandbox_python_risk(which=lambda name: path, env=ENV, os_name=os_name)


r = risk("C:\\Users\\Lenovo\\AppData\\Local\\Microsoft\\WindowsApps\\python.exe")
check("the WindowsApps alias is named as an App Execution Alias, with the all-users fix", "App Execution Alias" in r and "for all users" in r, r)
check("the fix names the standalone installer, warns off the install manager and gives the 3.16+ route", "standalone 'Windows installer (64-bit)' .exe" in r and "not the Python install manager .msix" in r and "py install --target=" in r, r)
check("it uninstalls the earlier copies first, names the py launcher option and asks for a full Codex quit", "first uninstall every Python 3.x entry" in r and "greys out" in r and "tick 'py launcher' and its 'for all users'" in r and "quit Codex completely, its tray icon too" in r, r)
check("it turns off only the python and python3 aliases and keeps py", "python.exe and python3.exe entries" in r and "keep py" in r and "py.exe" not in r, r)
r = risk("C:\\Users\\Lenovo\\AppData\\Local\\Programs\\Python\\Python312\\python.exe")
check("a per-user install under the profile is named, with the all-users fix", "per-user install" in r and "for all users" in r, r)
check("a machine-wide Python says nothing", risk("C:\\Program Files\\Python313\\python.exe") == "")
check("a folder that only starts like the profile's name says nothing", risk("C:\\Users\\Lenovo2\\python.exe") == "")
check("no Python on PATH says nothing (the hook's own refusal covers it)", risk(None) == "")
check("another system says nothing", risk("/home/a/.local/bin/python", os_name="posix") == "")
print("python check: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
