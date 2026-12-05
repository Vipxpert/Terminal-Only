# /llm_harness/adapters/claude-code/python_check.py
"""Says when the Python that a bare `python` finds is one Codex's Windows sandbox is known not to start: an App Execution Alias in WindowsApps, or a per-user install under the user's profile. Codex setup prints it as a warning and the Codex prompt briefing carries it, so the chat names the real fix when its first harness call fails, instead of guessing."""
import os, shutil

# Comment (constraint): python.org's default download is now the Python install manager, which installs per user and starts python through App Execution Aliases (its helper even asks to turn them on), so the fix must name the classic full installer; that one ends with Python 3.16, after which the manager's administrator-run 'py install --target' is the documented machine-wide route (ChatGPT, 2026-12-05, from docs.python.org)
FIX = ("use python.org's classic 'Windows installer (64-bit)' (python.org/downloads/windows), not the Python install manager, whose helper asks to turn the aliases on (answer N): "
       "Customize installation, leave 'Python install manager' unchecked, tick 'Install for all users' (it goes to C:\\Program Files\\Python3XX) and 'Add Python to environment variables'; "
       "then turn off the python.exe and python3.exe entries in Settings > Apps > Advanced app settings > App execution aliases (keep py, the install manager's own command), check that 'where python' lists C:\\Program Files\\Python3XX first, and restart Codex. "
       "Python 3.16 and later have no classic installer: as administrator, py install --target=\"C:\\Program Files\\Python3XX\" <version>, then add that folder to the system PATH")


def sandbox_python_risk(which=shutil.which, env=os.environ, os_name=os.name):
    if os_name != "nt":
        return ""
    found = which("python")
    if not found:
        return ""
    p = os.path.normcase(os.path.abspath(found)).replace("/", "\\")
    # Comment (constraint): Codex's Windows sandbox (elevated and unelevated backends) cannot launch packaged apps from WindowsApps (openai/codex#35871) nor run a per-user Python under AppData (openai/codex#38222), while the user's own terminal runs both; so setup passing proves nothing for Codex, and a machine-wide install is the fix, not a different per-user one
    if "\\microsoft\\windowsapps\\" in p:
        why = "it is a Windows App Execution Alias, which Codex's Windows sandbox cannot start"
    else:
        home = env.get("USERPROFILE") or ""
        if not home or not p.startswith(os.path.normcase(home).replace("/", "\\").rstrip("\\") + "\\"):
            return ""
        why = "it is a per-user install inside your profile, which Codex's Windows sandbox may not be allowed to run"
    return "python resolves to %s, and %s; then every harness call fails before the harness starts. Fix: %s." % (found, why, FIX)
