# /llm_harness/tests/codex_adapter_test.py
"""Codex adapter test: the installer writes the three hooks once (regex matchers that Codex accepts, a cmd line that survives spaces, the same bytes on every run), keeps other hooks and uninstalls only its own; the shared hooks, given the agent codex, allow only the harness call as a Bash call and deny other commands, apply_patch and MCP tools, also when a call names a working folder outside the project; the prompt hook takes Codex's turn_id; the harness names a Codex session and says loudly when its hooks are not running."""
import json, os, re, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "harness.py"))
INSTALLER = os.path.join(ROOT, "adapters", "codex", "install_codex_hooks.py")
HOOKS = os.path.join(ROOT, "adapters", "claude-code")
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def clean_env(**extra):
    env = {k: v for k, v in os.environ.items() if not (k.startswith("CLAUDE_CODE") or k.startswith("CODEX_") or k in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION"))}
    env["LLM_HARNESS_PATH"] = HARNESS
    env.update(extra)
    return env


def hook(name, payload, cwd):
    p = subprocess.run([sys.executable, os.path.join(HOOKS, name), "codex"], input=json.dumps(payload).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=cwd, env=clean_env(), timeout=90)
    out = p.stdout.decode("utf-8", "replace")
    try:
        spec = json.loads(out)["hookSpecificOutput"]
    except (ValueError, KeyError, TypeError):
        spec = {}
    return out + p.stderr.decode("utf-8", "replace"), spec


def harness(ws, **env):
    COUNT[0] += 1
    text = "@SCRIPT [P: codex %d]\n@WORKSPACE %s\n@SESSION cx | codex adapter test\n@LIST_DIR /\n" % (COUNT[0], ws)
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=clean_env(**env), timeout=120)
    return p.stdout.decode("utf-8", "replace")


def installer(base):
    codex = os.path.join(base, ".codex")
    os.makedirs(codex)
    hf = os.path.join(codex, "hooks.json")
    other = {"matcher": "^Bash$", "hooks": [{"type": "command", "command": "other-tool"}]}
    with open(hf, "w", encoding="utf-8") as f:
        json.dump({"hooks": {"PreToolUse": [other]}, "keep": 1}, f)
    hd = os.path.join(base, "x y", "hooks")
    run = lambda *a: subprocess.run([sys.executable, INSTALLER, "--any-os", "--hooks-file", hf, "--hooks-dir", hd] + list(a), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60).stdout.decode("utf-8", "replace")
    out = run()
    s = json.load(open(hf, encoding="utf-8"))
    mine = {e: [g for g in s["hooks"].get(e, []) if any("auto_shell_hook.cmd" in h.get("command", "") for h in g.get("hooks", []))] for e in ("UserPromptSubmit", "PreToolUse", "SessionStart")}
    check("the installer adds one prompt, tool and compaction hook, keeping other hooks and keys", all(len(v) == 1 for v in mine.values()) and other in s["hooks"]["PreToolUse"] and s.get("keep") == 1 and "/hooks" in out, (out, s))
    cmds = [g["hooks"][0]["command"] for v in mine.values() for g in v]
    check("each hook is one cmd line that keeps a hooks folder with spaces quoted and names the agent codex", all(c.startswith('cmd /d /q /c ""') and '\\x y\\hooks' in c.replace("/", "\\") and c.endswith(' codex"') for c in cmds), cmds)
    tool_m, comp_m = mine["PreToolUse"][0].get("matcher"), mine["SessionStart"][0].get("matcher")
    check("the tool matcher is a regex matching every tool and the compaction matcher only compact", all(re.search(tool_m, t) for t in ("Bash", "apply_patch", "mcp__fs__read_file")) and re.search(comp_m, "compact") and not re.search(comp_m, "startup") and "matcher" not in mine["UserPromptSubmit"][0], (tool_m, comp_m))
    first = open(hf, "rb").read()
    run()
    check("a second run writes the same bytes, so Codex asks for no new trust", open(hf, "rb").read() == first)
    run("--uninstall")
    s = json.load(open(hf, encoding="utf-8"))
    check("--uninstall removes only its own hooks", s["hooks"].get("PreToolUse") == [other] and "UserPromptSubmit" not in s["hooks"] and "SessionStart" not in s["hooks"] and s.get("keep") == 1, s)
    gone = os.path.join(base, "nowhere", ".codex", "hooks.json")
    out = subprocess.run([sys.executable, INSTALLER, "--any-os", "--hooks-file", gone], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60).stdout.decode("utf-8", "replace")
    check("without Codex's folder nothing is written", not os.path.exists(gone) and "nothing was installed" in out, out)


def main():
    base = tempfile.mkdtemp(prefix="harness-codex-")
    installer(base)
    proj = os.path.join(base, "proj")
    plain = os.path.join(base, "plain")
    os.makedirs(os.path.join(proj, MEMORY_DIR))
    os.makedirs(plain)
    call = "@'\n@SCRIPT [P: x]\n@LIST_DIR /\n'@ | python '%s'" % HARNESS.replace("\\", "/")
    ask = lambda tool, tin, cwd=proj, where=proj: hook("pretooluse_hook.py", {"session_id": "cx1", "turn_id": "t1", "cwd": cwd, "tool_name": tool, "tool_input": tin, "hook_event_name": "PreToolUse"}, where)[1].get("permissionDecision")
    check("Codex's Bash call carrying the harness call is allowed", ask("Bash", {"command": call}) == "allow")
    check("another Bash command is denied", ask("Bash", {"command": "Get-ChildItem"}) == "deny")
    check("apply_patch is denied", ask("apply_patch", {"command": "*** Begin Patch"}) == "deny")
    check("an MCP tool is denied", ask("mcp__fs__read_file", {"path": "x"}) == "deny")
    check("a call that names a working folder outside the project is still denied, from the hook's own folder", ask("Bash", {"command": "Remove-Item x"}, cwd=plain) == "deny")
    out, spec = hook("new_turn_hook.py", {"session_id": "cx1", "turn_id": "t1", "cwd": proj, "prompt": "hi", "hook_event_name": "UserPromptSubmit"}, proj)
    check("the prompt hook starts a turn for the Codex session from its turn_id", "AGENT TURN 1 starts for host session cx1" in spec.get("additionalContext", ""), out)
    out = harness(proj, CODEX_SESSION_ID="cx1")
    check("a harness run with CODEX_SESSION_ID is that Codex session, and its hooks count as running", "host: codex session cx1" in out and "CODEX HOOKS NOT RUNNING" not in out, out)
    out = harness(proj, CODEX_THREAD_ID="cx2")
    check("a Codex session no prompt hook has seen is told its hooks are not running", "CODEX HOOKS NOT RUNNING" in out and "/hooks" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
