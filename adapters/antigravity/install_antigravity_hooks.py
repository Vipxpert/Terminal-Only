# /llm_harness/adapters/antigravity/install_antigravity_hooks.py
"""Registers the Terminal-Only auto-shell hooks in Antigravity's user hooks file (~/.gemini/config/hooks.json) under one named entry, llm-harness, once per computer, so every Terminal-Only project opens in auto-shell in Antigravity and every other project stays as it was. The hooks are the Claude Code adapter's own, started through auto_shell_hook.cmd with the agent name antigravity: the prompt briefing (PreInvocation) and the tool guard (PreToolUse, every tool). Antigravity has no compaction event, so the harness's L1 anchor and @L1_REFRESH cover compaction there. It keeps every other entry, writes a backup first, writes the same bytes on every run, leaves a file it cannot read untouched, and --uninstall removes only its own entry. The file layout follows Antigravity's hook docs as relayed and worked in a live Antigravity chat on Windows (2026-12-07)."""
import json, os, shutil, sys

KEY = "llm-harness"
MARK = "auto_shell_hook.cmd"


def command(launcher, mode):
    # Comment (decision): a Windows hook command goes to cmd.exe as written; the inner cmd gets its whole command inside one outer pair of quotes, which it strips, so a hooks folder with spaces keeps its own quotes; /d skips the inner cmd's AutoRun
    return 'cmd /d /q /c ""%s" %s antigravity"' % (launcher, mode)


def cli_allow(path, rule, remove=False):
    """Add the sandbox Allow rule for the harness folder to the Antigravity CLI's settings.json permissions.allow (with remove, take it out), keeping everything else and a backup; a file that cannot be read as JSON is left untouched. -> a line to print."""
    data, existed = {}, os.path.exists(path)
    if existed:
        try:
            with open(path, encoding="utf-8") as f:
                data = json.load(f)
            if not isinstance(data, dict):
                raise ValueError("not a JSON object")
        except (ValueError, OSError) as e:
            return "WARNING: Antigravity CLI: %s could not be read as JSON (%s); it was left untouched: add %s to its permissions.allow yourself." % (path, e, rule)
    elif remove:
        return ""
    perms = data.get("permissions") if isinstance(data.get("permissions"), dict) else {}
    old = perms.get("allow") if isinstance(perms.get("allow"), list) else []
    new = [r for r in old if r != rule] + ([] if remove else [rule])
    if existed and new == old:
        return "" if remove else "Antigravity CLI: the sandbox Allow rule %s is already in %s." % (rule, path)
    if existed:
        shutil.copy2(path, path + ".llm_harness-backup")
    data["permissions"] = dict(perms, allow=new)
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(data, f, indent=2)
        f.write("\n")
    os.replace(tmp, path)
    if remove:
        return "Antigravity CLI: the sandbox Allow rule %s was removed from %s." % (rule, path)
    return "Antigravity CLI: the sandbox Allow rule %s was added to %s, so harness calls there reach the harness folder with the sandbox still on." % (rule, path)


def entry(hooks_dir):
    launcher = os.path.join(hooks_dir, MARK)
    hook = lambda mode: {"type": "command", "command": command(launcher, mode)}
    # Comment (decision): Antigravity's hook docs give PreInvocation a flat list of handlers and PreToolUse matcher groups that each hold a hooks list
    return {"PreInvocation": [hook("prompt")], "PreToolUse": [{"matcher": "*", "hooks": [hook("pretool")]}]}


def main(argv):
    def opt(name, default):
        return argv[argv.index(name) + 1] if name in argv and argv.index(name) + 1 < len(argv) else default
    uninstall = "--uninstall" in argv
    target = os.path.abspath(opt("--hooks-file", os.path.join(os.path.expanduser("~"), ".gemini", "config", "hooks.json")))
    hooks_dir = opt("--hooks-dir", os.path.dirname(os.path.abspath(__file__)))
    if os.name != "nt" and "--any-os" not in argv:
        print("Antigravity auto-shell: Windows only for now (its tool guard allows the PowerShell harness call); skipped.")
        return 0
    gemini = os.path.dirname(os.path.dirname(target))
    # Comment (decision): ~/.gemini alone is also Gemini CLI's folder, and Antigravity has no hook trust step that would hold a wrong guard back, so the hooks go in only where an Antigravity folder is: the shared config folder or the app, CLI or IDE data folder
    own = [os.path.dirname(target)] + [os.path.join(gemini, n) for n in ("antigravity", "antigravity-cli", "antigravity-ide")]
    if not any(os.path.isdir(p) for p in own):
        print("Antigravity auto-shell: none of Antigravity's folders (%s) was found, so nothing was installed; run setup again after installing Antigravity." % ", ".join(own))
        return 0
    data = {}
    if os.path.exists(target):
        try:
            with open(target, encoding="utf-8") as f:
                data = json.load(f)
            if not isinstance(data, dict):
                raise ValueError("not a JSON object")
        except (ValueError, OSError) as e:
            print("WARNING: Antigravity auto-shell: %s could not be read as JSON (%s); it was left untouched and the hooks were not installed." % (target, e))
            return 0
        shutil.copy2(target, target + ".llm_harness-backup")
    elif uninstall:
        print("Antigravity auto-shell: no hooks file at %s, nothing to remove." % target)
        return 0
    data.pop(KEY, None)
    if not uninstall:
        data[KEY] = entry(hooks_dir)
    os.makedirs(os.path.dirname(target), exist_ok=True)
    tmp = target + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(data, f, indent=2)
        f.write("\n")
    os.replace(tmp, target)
    # Comment (constraint): Antigravity's Windows terminal sandbox may refuse folders outside the workspace, so harness.py under the user profile failed with Errno 13 (seen 2026-12-07, and on a fresh chat's turn 1 on 2026-12-12); its docs (relayed) give a write_file(<folder>) Allow rule; the CLI's settings.json is a known file, so setup writes it there, while the app keeps its permissions in its own settings screen
    rule = "write_file(%s)" % os.path.join(os.path.expanduser("~"), ".llm_harness").replace("\\", "/")
    cli = os.path.join(gemini, "antigravity-cli", "settings.json")
    note = cli_allow(cli, rule, uninstall) if os.path.isdir(os.path.dirname(cli)) else ""
    if uninstall:
        print("Antigravity auto-shell: hooks removed from %s." % target)
    else:
        print("Antigravity auto-shell: hooks registered in %s. In a Terminal-Only project the first reply should mention MODE: auto-shell; if it does not, the hooks are not running." % target)
        print("  If harness calls fail in the Antigravity app with PermissionError [Errno 13], let its terminal sandbox reach the harness folder: add the Allow rule %s in Settings > Projects > <this project> permissions (or Settings > General > Global Permissions). Keep the sandbox on." % rule)
    if note:
        print("  " + note)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
