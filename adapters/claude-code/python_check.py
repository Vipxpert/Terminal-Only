# /llm_harness/adapters/claude-code/python_check.py
"""Says when the Python that a bare `python` finds is one Codex's Windows sandbox is known not to start: an App Execution Alias in WindowsApps, or a per-user install under the user's profile. Codex setup prints it as a warning and the Codex prompt briefing carries it, so the chat names the real fix when its first harness call fails, instead of guessing."""
import os, shutil

FIX = ("install Python with the python.org installer's 'Install for all users' option (it goes to C:\\Program Files\\PythonXY), "
       "turn off the python.exe and python3.exe entries in Settings > Apps > Advanced app settings > App execution aliases, "
       "make that machine-wide Python the first python on PATH, and restart Codex")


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
