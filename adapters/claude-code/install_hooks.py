# /llm_harness/adapters/claude-code/install_hooks.py
"""Registers the Terminal-Only auto-shell hooks in Claude Code's user settings (~/.claude/settings.json), once per computer, so every Terminal-Only project opens in auto-shell and every other project stays normal Claude Code. It keeps every other setting, writes a backup first, replaces its own older entries instead of adding duplicates, leaves a file it cannot read untouched, and --uninstall removes only its own entries. Windows only for now: the tool guard allows the PowerShell tool."""
import json, os, shutil, sys

# Comment (decision): leader PM-370 and N093: strip() recognises every legacy script and native --hook-* form so upgrading, falling back, or uninstalling never leaves duplicate hooks behind
MARKS = ("auto_shell_hook.cmd", "auto_shell_hook.ps1", "new_turn_hook.py", "pretooluse_hook.py", "compact_hook.py", "turn_end_hook.py", "--hook-turn", "--hook-pretool", "--hook-compact", "--hook-stop")


def ours(hook):
    text = " ".join([str(hook.get("command", ""))] + [str(a) for a in (hook.get("args") or [])])
    return any(m in text for m in MARKS)


def strip(settings):
    hooks = settings.get("hooks")
    if not isinstance(hooks, dict):
        return
    for event in list(hooks):
        groups = hooks[event]
        if not isinstance(groups, list):
            continue
        kept = []
        for g in groups:
            if isinstance(g, dict) and isinstance(g.get("hooks"), list):
                g = dict(g, hooks=[h for h in g["hooks"] if not (isinstance(h, dict) and ours(h))])
                if not g["hooks"]:
                    continue
            kept.append(g)
        if kept:
            hooks[event] = kept
        else:
            del hooks[event]
    if not hooks:
        settings.pop("hooks", None)


def native_bin(hooks_dir):
    # Comment (decision): N093: run bin\llm_harness.exe directly when installed so busy machines skip cmd+PowerShell+Python startup; fall back to auto_shell_hook.cmd only when the binary is absent
    exe = os.path.join(hooks_dir, "bin", "llm_harness.exe")
    if os.path.isfile(exe):
        return exe
    if os.name != "nt":
        alt = os.path.join(hooks_dir, "bin", "llm_harness")
        if os.path.isfile(alt):
            return alt
    return None


def entry(launcher, mode, timeout, block=True, flag=None, exe=None):
    if exe and flag:
        hook = {"type": "command", "command": exe, "args": [flag, "claude-code"], "timeout": timeout}
    else:
        # Comment (decision): the hooks start with a cmd front that recognises the project from the working folder without PowerShell or Python (/q keeps its output clean, /d skips AutoRun), so ordinary projects pay almost nothing and a broken Python blocks only Terminal-Only projects
        hook = {"type": "command", "command": "cmd", "args": ["/d", "/q", "/c", launcher, mode], "timeout": timeout}
    if block:
        hook["onFailure"] = "block"
    return hook


def strip_file(path):
    """Remove only this harness's hooks from an auxiliary Claude settings file, leaving it untouched if missing, unreadable, or free of harness hooks."""
    if not os.path.isfile(path):
        return False
    try:
        with open(path, encoding="utf-8") as f:
            data = json.load(f)
        if not isinstance(data, dict):
            return False
    except (ValueError, OSError):
        return False
    before = json.dumps(data, sort_keys=True)
    strip(data)
    if json.dumps(data, sort_keys=True) == before:
        return False
    shutil.copy2(path, path + ".llm_harness-backup")
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(data, f, indent=2)
        f.write("\n")
    os.replace(tmp, path)
    return True


def strip_duplicate_settings(target, hooks_dir):
    """Strip duplicate harness hooks from settings.local.json beside target and from known projects' .claude/settings.local.json (never shared .claude/settings.json, which is often tracked in git)."""
    seen = {os.path.normcase(os.path.abspath(target))}
    candidates = [os.path.join(os.path.dirname(target), "settings.local.json")]
    proj_file = os.path.join(hooks_dir, "projects.json")
    if os.path.isfile(proj_file):
        try:
            with open(proj_file, encoding="utf-8") as f:
                listed = (json.load(f) or {}).get("projects") or {}
            if isinstance(listed, dict):
                for proj in listed:
                    if isinstance(proj, str) and os.path.isdir(proj):
                        candidates.append(os.path.join(proj, ".claude", "settings.local.json"))
        except (ValueError, OSError, AttributeError):
            pass
    cleaned = []
    for path in candidates:
        key = os.path.normcase(os.path.abspath(path))
        if key in seen:
            continue
        seen.add(key)
        if strip_file(path):
            cleaned.append(path)
    return cleaned


def main(argv):
    def opt(name, default):
        return argv[argv.index(name) + 1] if name in argv and argv.index(name) + 1 < len(argv) else default
    uninstall = "--uninstall" in argv
    target = opt("--settings", os.path.join(os.path.expanduser("~"), ".claude", "settings.json"))
    hooks_dir = opt("--hooks-dir", os.path.dirname(os.path.abspath(__file__)))
    if os.name != "nt" and "--any-os" not in argv:
        print("Claude Code auto-shell: Windows only for now (its tool guard allows the PowerShell tool); skipped.")
        return 0
    if not os.path.isdir(os.path.dirname(target)):
        print("Claude Code auto-shell: Claude Code's settings folder %s was not found, so nothing was installed; run setup again after installing Claude Code." % os.path.dirname(target))
        return 0
    settings = {}
    if os.path.exists(target):
        try:
            with open(target, encoding="utf-8") as f:
                settings = json.load(f)
            if not isinstance(settings, dict):
                raise ValueError("not a JSON object")
        except (ValueError, OSError) as e:
            print("WARNING: Claude Code auto-shell: %s could not be read as JSON (%s); it was left untouched and the hooks were not installed." % (target, e))
            return 0
        shutil.copy2(target, target + ".llm_harness-backup")
    strip(settings)
    if not uninstall:
        exe = native_bin(hooks_dir)
        launcher = os.path.join(hooks_dir, "auto_shell_hook.cmd")
        hooks = settings.setdefault("hooks", {})
        hooks.setdefault("UserPromptSubmit", []).append({"hooks": [entry(launcher, "prompt", 30, flag="--hook-turn", exe=exe)]})
        hooks.setdefault("PreToolUse", []).append({"matcher": "*", "hooks": [entry(launcher, "pretool", 15, flag="--hook-pretool", exe=exe)]})
        # Comment (decision): SessionStart with source compact runs after Claude Code summarises a chat and before its next model call, so the harness learns of the compaction and the auto-shell rules go back into the context; it never blocks
        hooks.setdefault("SessionStart", []).append({"matcher": "compact", "hooks": [entry(launcher, "compact", 30, block=False, flag="--hook-compact", exe=exe)]})
        # Comment (decision): Stop runs when the chat finishes its reply, so the desk tab can show the chat done instead of working; it only records, so it never blocks
        hooks.setdefault("Stop", []).append({"hooks": [entry(launcher, "stop", 15, block=False, flag="--hook-stop", exe=exe)]})
        env = settings.setdefault("env", {})
        if isinstance(env, dict):
            env.setdefault("CLAUDE_CODE_USE_POWERSHELL_TOOL", "1")
    tmp = target + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(settings, f, indent=2)
        f.write("\n")
    os.replace(tmp, target)
    cleaned = strip_duplicate_settings(target, hooks_dir) if not uninstall else []
    extra = (" (deduplicated %d local/project settings file(s))" % len(cleaned)) if cleaned else ""
    print("Claude Code auto-shell: %s %s (backup next to it when it existed).%s" % ("hooks removed from" if uninstall else "hooks registered in", target, extra))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
