# /llm_harness/adapters/antigravity/install_antigravity_hooks.py
"""Registers the Terminal-Only auto-shell hooks in Antigravity's user hooks file (~/.gemini/config/hooks.json) under one named entry, llm-harness, once per computer, so every Terminal-Only project opens in auto-shell in Antigravity and every other project stays as it was. The hooks are the Claude Code adapter's own, started through auto_shell_hook.cmd with the agent name antigravity: the prompt briefing (PreInvocation) and the tool guard (PreToolUse, every tool). Antigravity has no compaction event, so the harness's L1 anchor and @L1_REFRESH cover compaction there. It keeps every other entry, writes a backup first, writes the same bytes on every run, leaves a file it cannot read untouched, and --uninstall removes only its own entry. The file layout follows Antigravity's hook docs as relayed and worked in a live Antigravity chat on Windows (2026-12-07)."""
import json, os, shutil, sys

KEY = "llm-harness"
MARK = "auto_shell_hook.cmd"


def command(launcher, mode):
    # Comment (decision): a Windows hook command goes to cmd.exe as written; the inner cmd gets its whole command inside one outer pair of quotes, which it strips, so a hooks folder with spaces keeps its own quotes; /d skips the inner cmd's AutoRun
    return 'cmd /d /q /c ""%s" %s antigravity"' % (launcher, mode)


def cli_allow(path, rule, remove=False):
    """Add the sandbox Allow rule for the harness folder to the Antigravity CLI's settings.json permissions.allow (with remove, take it out). -> a line to print."""
    return allow_in(path, ("permissions",), rule, remove, "Antigravity CLI")


def shared_allow(path, rule, remove=False):
    """The same rule in the Antigravity app's shared permissions, config.json userSettings.globalPermissionGrants.allow, only when that file exists (it is the app's own). -> a line to print."""
    # Comment (decision): owner 2026-12-16: a new Antigravity app chat failed its first harness call with Errno 13 although setup had run, since setup wrote the rule only to the CLI's settings.json; the app reads ~/.gemini/config/config.json (layout relayed from Antigravity's docs and forum)
    return allow_in(path, ("userSettings", "globalPermissionGrants"), rule, remove, "Antigravity app") if os.path.exists(path) else ""


def state_rule(root):
    """The Allow rule for a git project's harness state folder (<root>/.git/terminal-only), or '' when the project has no .git folder."""
    git = os.path.join(root, ".git")
    return "write_file(%s)" % os.path.join(git, "terminal-only").replace("\\", "/") if os.path.isdir(git) else ""


def state_rules(root):
    """state_rule for the project as its drive letter names it and, on a mapped drive, as its network path names it. -> a list."""
    # Comment (workaround): 2026-12-24: on a mapped SSHFS drive the rule for y:/proj/.git/llm_harness was there or just added, yet the sandbox refused the folder, and inside it the working folder showed as \\sshfs.k\...; the rules that let the CLI's workers run on the same drive all name the network path, so both names get a rule (not yet confirmed in the app)
    roots = [root]
    try:
        real = os.path.realpath(root)
    except OSError:
        real = root
    if real.replace("\\", "/").startswith("//") and real != root:
        roots.append(real)
    rules = [r for r in (state_rule(p) for p in roots) if r]
    # Comment (order): the engine renames the state folder from its old name, llm_harness, on its first run; inside the sandbox it may not, and goes on in the old folder, so that one keeps its rule for as long as it is there
    if os.path.isdir(os.path.join(root, ".git", "llm_harness")):
        rules += [r.replace("/.git/terminal-only)", "/.git/llm_harness)") for r in rules]
    return rules


def renamed_rules(path, keys, label):
    """Give each project whose state folder has a rule under its old name (.git/llm_harness) the rule for its new one (.git/terminal-only) as well. -> lines to print."""
    # Comment (decision): owner 2026-12-27: the first Antigravity chat in a project after the folder's rename was refused: the hook adds the new rule as that chat starts, which is too late for its sandbox; setup adds them all beforehand
    try:
        with open(path, encoding="utf-8") as f:
            node = json.load(f)
        for k in keys + ("allow",):
            node = node[k]
        old = [r for r in node if isinstance(r, str) and r.startswith("write_file(") and r.endswith("/.git/llm_harness)")]
    except (ValueError, OSError, KeyError, TypeError):
        return []
    new = [r[:-len("llm_harness)")] + "terminal-only)" for r in old]
    return [allow_in(path, keys, r, False, label) for r in new if r not in node]


def allow_in(path, keys, rule, remove, label):
    """Add rule to the allow list under keys in the JSON file path (with remove, take it out), keeping everything else and a backup; a file that cannot be read as JSON is left untouched. -> a line to print."""
    data, existed = {}, os.path.exists(path)
    if existed:
        try:
            with open(path, encoding="utf-8") as f:
                data = json.load(f)
            if not isinstance(data, dict):
                raise ValueError("not a JSON object")
        except (ValueError, OSError) as e:
            return "WARNING: %s: %s could not be read as JSON (%s); it was left untouched: add %s to its %s.allow yourself." % (label, path, e, rule, ".".join(keys))
    elif remove:
        return ""
    nodes = [data]
    for k in keys:
        nodes.append(nodes[-1].get(k) if isinstance(nodes[-1].get(k), dict) else {})
    perms = nodes[-1]
    old = perms.get("allow") if isinstance(perms.get("allow"), list) else []
    new = [r for r in old if r != rule] + ([] if remove else [rule])
    if existed and new == old:
        return "" if remove else "%s: the sandbox Allow rule %s is already in %s." % (label, rule, path)
    if existed:
        shutil.copy2(path, path + ".llm_harness-backup")
    node = dict(perms, allow=new)
    for i in range(len(keys) - 1, -1, -1):
        nodes[i][keys[i]] = node
        node = nodes[i]
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(data, f, indent=2)
        f.write("\n")
    os.replace(tmp, path)
    if remove:
        return "%s: the sandbox Allow rule %s was removed from %s." % (label, rule, path)
    return "%s: the sandbox Allow rule %s was added to %s, so harness calls there reach the harness folder with the sandbox still on." % (label, rule, path)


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
    shared = shared_allow(os.path.join(os.path.dirname(target), "config.json"), rule, uninstall)
    more = []
    if not uninstall:
        more = renamed_rules(cli, ("permissions",), "Antigravity CLI") + renamed_rules(os.path.join(os.path.dirname(target), "config.json"), ("userSettings", "globalPermissionGrants"), "Antigravity app")
    note = "\n  ".join(n for n in [note, shared] + more if n)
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
