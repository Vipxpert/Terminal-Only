# /llm_harness/tests/install_hooks_test.py
"""Installer test for the Claude Code auto-shell hooks: it keeps existing settings and other hooks while adding its own two hooks and the PowerShell-tool switch, adds no duplicates on a second run, leaves an unreadable settings file untouched, removes only its own entries with --uninstall, and writes nothing when Claude Code's folder is missing."""
import json, os, subprocess, sys, tempfile

INSTALLER = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "adapters", "claude-code", "install_hooks.py")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def inst(*args):
    p = subprocess.run([sys.executable, INSTALLER, "--any-os"] + list(args), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60)
    return p.returncode, p.stdout.decode("utf-8", "replace")


def load(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def count(s, event, name):
    return sum(1 for g in s.get("hooks", {}).get(event, []) for h in g.get("hooks", []) if name in " ".join(h.get("args", [])))


def main():
    base = tempfile.mkdtemp(prefix="harness-install-")
    claude = os.path.join(base, ".claude")
    os.makedirs(claude)
    settings = os.path.join(claude, "settings.json")
    other = {"matcher": "Write", "hooks": [{"type": "command", "command": "other-tool"}]}
    with open(settings, "w", encoding="utf-8") as f:
        json.dump({"model": "x", "permissions": {"allow": ["Bash(ls)"]}, "hooks": {"PreToolUse": [other]}}, f)
    hd = os.path.join(base, "hooks")
    code, out = inst("--settings", settings, "--hooks-dir", hd)
    s = load(settings)
    check("existing settings and another tool's hook are kept, and both hooks and the PowerShell switch are added", code == 0 and s.get("model") == "x" and s["permissions"]["allow"] == ["Bash(ls)"] and other in s["hooks"]["PreToolUse"]
          and count(s, "PreToolUse", "auto_shell_hook.cmd") == 1 and count(s, "UserPromptSubmit", "auto_shell_hook.cmd") == 1 and s["env"].get("CLAUDE_CODE_USE_POWERSHELL_TOOL") == "1", (out, s))
    comp = [h for g in s["hooks"].get("SessionStart", []) if g.get("matcher") == "compact" for h in g.get("hooks", [])]
    check("the compaction hook is registered for SessionStart compact and never blocks", len(comp) == 1 and "compact" in comp[0].get("args", []) and "onFailure" not in comp[0], s)
    stop = [h for g in s["hooks"].get("Stop", []) for h in g.get("hooks", [])]
    check("the end-of-turn hook is registered for Stop and never blocks", len(stop) == 1 and "stop" in stop[0].get("args", []) and "onFailure" not in stop[0], s)
    inst("--settings", settings, "--hooks-dir", hd)
    s = load(settings)
    check("a second run adds no duplicates", count(s, "PreToolUse", "auto_shell_hook.cmd") == 1 and count(s, "UserPromptSubmit", "auto_shell_hook.cmd") == 1, s)
    broken = os.path.join(base, ".claude", "broken.json")
    with open(broken, "w", encoding="utf-8") as f:
        f.write("{ not json")
    code, out = inst("--settings", broken, "--hooks-dir", hd)
    check("an unreadable settings file is left untouched", code == 0 and open(broken, encoding="utf-8").read() == "{ not json" and "left untouched" in out, out)
    code, out = inst("--settings", settings, "--hooks-dir", hd, "--uninstall")
    s = load(settings)
    check("--uninstall removes only its own entries", count(s, "PreToolUse", "auto_shell_hook.cmd") == 0 and "UserPromptSubmit" not in s.get("hooks", {}) and "SessionStart" not in s.get("hooks", {}) and "Stop" not in s.get("hooks", {}) and other in s["hooks"]["PreToolUse"] and s.get("model") == "x", (out, s))
    missing = os.path.join(base, "nowhere", ".claude", "settings.json")
    code, out = inst("--settings", missing, "--hooks-dir", hd)
    check("without Claude Code's folder nothing is written", code == 0 and not os.path.exists(missing) and "nothing was installed" in out, out)

    # Direct native program registration when bin\llm_harness.exe is present in hooks_dir
    os.makedirs(os.path.join(hd, "bin"), exist_ok=True)
    exe = os.path.join(hd, "bin", "llm_harness.exe")
    with open(exe, "wb") as f:
        f.write(b"MZ")
    # Seed settings with legacy cmd form first to confirm upgrade replaces all four events
    with open(settings, "w", encoding="utf-8") as f:
        json.dump({"model": "x", "hooks": {"PreToolUse": [other], "UserPromptSubmit": [{"hooks": [{"type": "command", "command": "cmd", "args": ["/d", "/q", "/c", os.path.join(hd, "auto_shell_hook.cmd"), "prompt"]}]}]}}, f)
    # Seed sibling settings.local.json and two known projects (one with duplicate hooks, one clean)
    local_s = os.path.join(claude, "settings.local.json")
    with open(local_s, "w", encoding="utf-8") as f:
        json.dump({"permissions": {"deny": ["Read"]}, "hooks": {"PreToolUse": [{"matcher": "*", "hooks": [{"type": "command", "command": exe, "args": ["--hook-pretool", "claude-code"]}]}, other]}}, f)
    proj_dup = os.path.join(base, "proj-dup")
    os.makedirs(os.path.join(proj_dup, ".claude"))
    with open(os.path.join(proj_dup, ".claude", "settings.local.json"), "w", encoding="utf-8") as f:
        json.dump({"enabledPlugins": {"p": False}, "hooks": {"Stop": [{"hooks": [{"type": "command", "command": exe, "args": ["--hook-stop", "claude-code"]}]}]}}, f)
    with open(os.path.join(proj_dup, ".claude", "settings.json"), "w", encoding="utf-8") as f:
        json.dump({"hooks": {"PreToolUse": [{"matcher": "*", "hooks": [{"type": "command", "command": "cmd", "args": ["/d", "/q", "/c", "auto_shell_hook.cmd", "pretool"]}]}, other]}}, f)
    proj_clean = os.path.join(base, "proj-clean")
    os.makedirs(os.path.join(proj_clean, ".claude"))
    with open(os.path.join(proj_clean, ".claude", "settings.local.json"), "w", encoding="utf-8") as f:
        json.dump({"permissions": {"deny": ["Edit"]}}, f)
    with open(os.path.join(hd, "projects.json"), "w", encoding="utf-8") as f:
        json.dump({"projects": {proj_dup: {"last_used": 1}, proj_clean: {"last_used": 2}}}, f)

    code, out = inst("--settings", settings, "--hooks-dir", hd)
    s = load(settings)
    def hooks_of(ev):
        return [h for g in s.get("hooks", {}).get(ev, []) for h in g.get("hooks", []) if h.get("command") == exe]
    pt, pr, cp, st = hooks_of("PreToolUse"), hooks_of("UserPromptSubmit"), hooks_of("SessionStart"), hooks_of("Stop")
    check("when bin/llm_harness.exe is present, all four events register it directly with expected args, timeouts and onFailure",
          code == 0 and other in s["hooks"]["PreToolUse"]
          and pt == [{"type": "command", "command": exe, "args": ["--hook-pretool", "claude-code"], "timeout": 15, "onFailure": "block"}]
          and pr == [{"type": "command", "command": exe, "args": ["--hook-turn", "claude-code"], "timeout": 30, "onFailure": "block"}]
          and cp == [{"type": "command", "command": exe, "args": ["--hook-compact", "claude-code"], "timeout": 30}]
          and st == [{"type": "command", "command": exe, "args": ["--hook-stop", "claude-code"], "timeout": 15}]
          and count(s, "UserPromptSubmit", "auto_shell_hook.cmd") == 0, (out, s))

    # Re-run adds no duplicates in direct mode
    inst("--settings", settings, "--hooks-dir", hd)
    s2 = load(settings)
    check("a second run in direct mode adds no duplicates",
          all(len([h for g in s2["hooks"][ev] for h in g.get("hooks", []) if h.get("command") == exe]) == 1 for ev in ("PreToolUse", "UserPromptSubmit", "SessionStart", "Stop")), s2)

    # Local settings had duplicate harness hooks stripped, while shared project .claude/settings.json was left untouched
    ls_after = load(local_s)
    pdup_local = load(os.path.join(proj_dup, ".claude", "settings.local.json"))
    pdup_proj = load(os.path.join(proj_dup, ".claude", "settings.json"))
    check("settings.local.json has duplicate harness hooks stripped while shared project .claude/settings.json is untouched",
          ls_after == {"permissions": {"deny": ["Read"]}, "hooks": {"PreToolUse": [other]}}
          and pdup_local == {"enabledPlugins": {"p": False}}
          and len(pdup_proj["hooks"]["PreToolUse"]) == 2
          and not os.path.exists(os.path.join(proj_dup, ".claude", "settings.json.llm_harness-backup"))
          and not os.path.exists(os.path.join(proj_clean, ".claude", "settings.local.json.llm_harness-backup")), (ls_after, pdup_local, pdup_proj))

    # --uninstall strips all four direct hooks and keeps other tools' hooks
    inst("--settings", settings, "--hooks-dir", hd, "--uninstall")
    s3 = load(settings)
    check("--uninstall removes all four direct native hooks and keeps other hooks",
          s3.get("hooks") == {"PreToolUse": [other]} and s3.get("model") == "x", s3)

    # Removing bin/llm_harness.exe falls back to cmd form and replaces direct hooks cleanly
    inst("--settings", settings, "--hooks-dir", hd)
    os.remove(exe)
    inst("--settings", settings, "--hooks-dir", hd)
    s4 = load(settings)
    check("removing bin/llm_harness.exe replaces direct hooks with the cmd fallback",
          count(s4, "PreToolUse", "auto_shell_hook.cmd") == 1 and count(s4, "UserPromptSubmit", "auto_shell_hook.cmd") == 1
          and all(h.get("command") != exe for ev in s4["hooks"] for g in s4["hooks"][ev] for h in g.get("hooks", [])), s4)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
