# /llm_harness/adapters/claude-code/python_check.py
"""Says when the Python that a bare `python` finds is one Codex's Windows sandbox is known not to start: an App Execution Alias in WindowsApps, or a per-user install under the user's profile. Codex setup prints it as a warning and the Codex prompt briefing carries it, so the chat names the real fix when its first harness call fails, instead of guessing."""
import ntpath, os, shutil

# Comment (constraint): python.org's default download is now the Python install manager (an .msix), which installs per user and starts python through App Execution Aliases, so the fix must name the standalone .exe installer; that one ends with Python 3.16, after which the manager's administrator-run 'py install --target' is the documented machine-wide route (ChatGPT, 2026-12-05, from docs.python.org)
# Comment (constraint): seen on the 3.15.2 standalone installer (2026-12-05): an earlier per-user install of the same version greys out 'Install for all users' and the install location even when run as administrator, so the uninstall comes first; its option is named 'py launcher', and Codex keeps the PATH it started with, so only a full quit (tray icon too) makes it see the new Python
# Comment (decision): the owner found the guide too easy to miss: python.org's big highlighted Download button fetches 'Installer (MSIX)', so the text says first not to click it and names the two files to take instead (2026-12-14)
FIX = ("on python.org's download page do not click the big highlighted Download button: it gets 'Installer (MSIX)', the Python install manager; take 'Windows installer (64-bit)' (the .exe) or the .msi instead. "
       "Before installing, first uninstall every Python 3.x entry and the Python install manager in Settings > Apps > Installed apps (a leftover per-user copy greys out 'Install for all users'); "
       "then run python.org's standalone 'Windows installer (64-bit)' .exe (python.org/downloads/windows), not the Python install manager .msix: choose Customize installation, tick 'py launcher' and its 'for all users', "
       "and on Advanced Options tick 'Install Python 3.XX for all users' (the location becomes C:\\Program Files\\Python3XX) and 'Add Python to environment variables'; "
       "turn off the python.exe and python3.exe entries in Settings > Apps > Advanced app settings > App execution aliases (keep py); then quit Codex completely, its tray icon too, and open it again so it reads the new PATH. "
       "Python 3.16 and later have no standalone installer: as administrator, py install --target=\"C:\\Program Files\\Python3XX\" <version>, then add that folder to the system PATH")


def sandbox_python_risk(which=shutil.which, env=os.environ, os_name=os.name):
    if os_name != "nt":
        return ""
    found = which("python")
    if not found:
        return ""
    # Comment (constraint): use ntpath, not os.path, so the os_name given drives the path rules; os.path is posixpath off Windows, where it leaves C:\ paths relative and keeps their case
    p = ntpath.normcase(ntpath.abspath(found))
    # Comment (constraint): Codex's Windows sandbox (elevated and unelevated backends) cannot launch packaged apps from WindowsApps (openai/codex#35871) nor run a per-user Python under AppData (openai/codex#38222), while the user's own terminal runs both; so setup passing proves nothing for Codex, and a machine-wide install is the fix, not a different per-user one
    if "\\microsoft\\windowsapps\\" in p:
        why = "it is a Windows App Execution Alias, which Codex's Windows sandbox cannot start"
    else:
        home = env.get("USERPROFILE") or ""
        if not home or not p.startswith(ntpath.normcase(home).rstrip("\\") + "\\"):
            return ""
        why = "it is a per-user install inside your profile, which Codex's Windows sandbox may not be allowed to run"
    return "python resolves to %s, and %s; then every harness call fails before the harness starts. Fix: %s." % (found, why, FIX)
