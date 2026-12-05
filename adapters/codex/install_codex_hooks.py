# /llm_harness/adapters/codex/install_codex_hooks.py
"""Registers the Terminal-Only auto-shell hooks in Codex's user hooks file (%CODEX_HOME%\\hooks.json, else ~/.codex/hooks.json), once per computer, so every Terminal-Only project opens in auto-shell in Codex and every other project stays normal Codex. The hooks are the Claude Code adapter's own, started through auto_shell_hook.cmd with the agent name codex: the prompt briefing (UserPromptSubmit), the tool guard (PreToolUse, every tool) and the compaction note (SessionStart compact). Codex runs a new or changed hook only after the user trusts it in /hooks, so every run writes the same definitions. It keeps every other hook and key, writes a backup first, replaces its own older entries, leaves a file it cannot read untouched, never touches config.toml, and --uninstall removes only its own entries."""
import json, os, shutil, sys

MARK = "auto_shell_hook.cmd"
# Comment (decision): Codex matchers are regular expressions, so the tool guard uses .* (a bare * is no valid pattern there) and the compaction hook ^compact$ on SessionStart's source
EVENTS = (("UserPromptSubmit", None, "prompt"), ("PreToolUse", ".*", "pretool"), ("SessionStart", "^compact$", "compact"))


def command(launcher, mode):
    # Comment (decision): Codex runs the string through %COMSPEC% /C; the inner cmd gets its whole command inside one outer pair of quotes, which it strips, so a hooks folder with spaces keeps its own quotes; /d skips the inner cmd's AutoRun
    return 'cmd /d /q /c ""%s" %s codex"' % (launcher, mode)


def ours(hook):
    return isinstance(hook, dict) and MARK in str(hook.get("command", ""))


def strip(data):
    hooks = data.get("hooks")
    if not isinstance(hooks, dict):
        return
    for event in list(hooks):
        groups = hooks[event]
        if not isinstance(groups, list):
            continue
        kept = []
        for g in groups:
            if isinstance(g, dict) and isinstance(g.get("hooks"), list):
                g = dict(g, hooks=[h for h in g["hooks"] if not ours(h)])
                if not g["hooks"]:
                    continue
            kept.append(g)
        if kept:
            hooks[event] = kept
        else:
            del hooks[event]
    if not hooks:
        data.pop("hooks", None)


def main(argv):
    def opt(name, default):
        return argv[argv.index(name) + 1] if name in argv and argv.index(name) + 1 < len(argv) else default
    uninstall = "--uninstall" in argv
    home = os.environ.get("CODEX_HOME") or os.path.join(os.path.expanduser("~"), ".codex")
    target = opt("--hooks-file", os.path.join(home, "hooks.json"))
    hooks_dir = opt("--hooks-dir", os.path.dirname(os.path.abspath(__file__)))
    if os.name != "nt" and "--any-os" not in argv:
        print("Codex auto-shell: Windows only for now (its tool guard allows the PowerShell harness call); skipped.")
        return 0
    if not os.path.isdir(os.path.dirname(target)):
        print("Codex auto-shell: Codex's folder %s was not found, so nothing was installed; run setup again after installing Codex." % os.path.dirname(target))
        return 0
    data = {}
    if os.path.exists(target):
        try:
            with open(target, encoding="utf-8") as f:
                data = json.load(f)
            if not isinstance(data, dict):
                raise ValueError("not a JSON object")
        except (ValueError, OSError) as e:
            print("WARNING: Codex auto-shell: %s could not be read as JSON (%s); it was left untouched and the hooks were not installed." % (target, e))
            return 0
        shutil.copy2(target, target + ".llm_harness-backup")
    strip(data)
    if not uninstall:
        hooks = data.setdefault("hooks", {})
        launcher = os.path.join(hooks_dir, MARK)
        for event, matcher, mode in EVENTS:
            group = {"matcher": matcher} if matcher else {}
            group["hooks"] = [{"type": "command", "command": command(launcher, mode)}]
            hooks.setdefault(event, []).append(group)
    tmp = target + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(data, f, indent=2)
        f.write("\n")
    os.replace(tmp, target)
    if uninstall:
        print("Codex auto-shell: hooks removed from %s." % target)
    else:
        print("Codex auto-shell: hooks registered in %s. Codex runs them only once you trust them: open /hooks in Codex and trust the three llm_harness hooks (once, and again only if setup changes them)." % target)
        risk = python_risk()
        if risk:
            print("WARNING: Codex auto-shell: " + risk)
    return 0


def python_risk():
    # Comment (order): setup copies the Claude Code adapter's files (python_check.py among them) into the install folder before this runs there; from the repository it is found in ../claude-code
    here = os.path.dirname(os.path.abspath(__file__))
    for d in (here, os.path.join(os.path.dirname(here), "claude-code")):
        if d not in sys.path:
            sys.path.insert(0, d)
    try:
        from python_check import sandbox_python_risk
    except ImportError:
        return ""
    return sandbox_python_risk()


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
