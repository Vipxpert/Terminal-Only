# /llm_harness/tests/antigravity_adapter_test.py
"""Antigravity adapter test: the installer writes one llm-harness entry (a prompt hook and a tool hook on every tool, a cmd line that survives spaces, the same bytes on every run), keeps other entries and uninstalls only its own; the shared hooks, given the agent antigravity, read Antigravity's input, allow only run_command carrying the harness call that names this conversation, deny other commands and tools and calls into a project from outside it, answer as decision/reason and injectSteps, and brief once per user prompt; the harness names an Antigravity session from the call's own variables."""
import json, os, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "harness.py"))
INSTALLER = os.path.join(ROOT, "adapters", "antigravity", "install_antigravity_hooks.py")
HOOKS = os.path.join(ROOT, "adapters", "claude-code")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def clean_env(**extra):
    env = {k: v for k, v in os.environ.items() if not (k.startswith("CLAUDE_CODE") or k.startswith("CODEX_") or k.startswith("LLM_HARNESS_"))}
    env["LLM_HARNESS_PATH"] = HARNESS
    # Comment (decision): owner 2026-12-16: each run of this test opened a 'chat ag' tab in the owner's own desk window for the throwaway project; the desk stays off for test runs
    env["LLM_HARNESS_DESK"] = "0"
    env.update(extra)
    return env


LAST_CODE = [0]


def hook(name, payload, cwd, **env):
    p = subprocess.run([sys.executable, os.path.join(HOOKS, name), "antigravity"], input=json.dumps(payload).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=cwd, env=clean_env(**env), timeout=90)
    LAST_CODE[0] = p.returncode
    out = p.stdout.decode("utf-8", "replace")
    try:
        answer = json.loads(out)
    except ValueError:
        answer = {}
    return out + p.stderr.decode("utf-8", "replace"), answer if isinstance(answer, dict) else {}


def installer(base):
    gemini = os.path.join(base, ".gemini")
    os.makedirs(os.path.join(gemini, "antigravity"))
    hf = os.path.join(gemini, "config", "hooks.json")
    hd = os.path.join(base, "x y", "hooks")
    run = lambda *a: subprocess.run([sys.executable, INSTALLER, "--any-os", "--hooks-file", hf, "--hooks-dir", hd] + list(a), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60).stdout.decode("utf-8", "replace")
    out = run()
    s = json.load(open(hf, encoding="utf-8"))
    mine = s.get("llm-harness") or {}
    check("the installer creates the config folder and one llm-harness entry with a prompt hook and a tool hook on every tool", len(mine.get("PreInvocation", [])) == 1 and len(mine.get("PreToolUse", [])) == 1 and mine["PreToolUse"][0].get("matcher") == "*", (out, s))
    check("the installer names the sandbox Allow rule for the harness folder, with forward slashes", "write_file(" in out and "/.llm_harness)" in out and "\\.llm_harness" not in out, out)
    with open(hf, "w", encoding="utf-8") as f:
        json.dump(dict(s, other={"PreToolUse": [{"matcher": "*", "hooks": [{"type": "command", "command": "other-tool"}]}]}), f)
    run()
    s = json.load(open(hf, encoding="utf-8"))
    check("PreInvocation is a flat list of handlers", "command" in s["llm-harness"]["PreInvocation"][0], s)
    cmds = [h["command"] for h in s["llm-harness"]["PreInvocation"]] + [g["hooks"][0]["command"] for g in s["llm-harness"]["PreToolUse"]]
    check("each hook is one cmd line that keeps a hooks folder with spaces quoted and names the agent antigravity", len(cmds) == 2 and all(c.startswith('cmd /d /q /c ""') and '\\x y\\hooks' in c.replace("/", "\\") and c.endswith(' antigravity"') for c in cmds), cmds)
    check("another entry is kept", "other" in s, s)
    first = open(hf, "rb").read()
    run()
    check("a second run writes the same bytes", open(hf, "rb").read() == first)
    run("--uninstall")
    s = json.load(open(hf, encoding="utf-8"))
    check("--uninstall removes only its own entry", "llm-harness" not in s and "other" in s, s)
    gone = os.path.join(base, "nowhere", ".gemini", "config", "hooks.json")
    out = subprocess.run([sys.executable, INSTALLER, "--any-os", "--hooks-file", gone], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60).stdout.decode("utf-8", "replace")
    check("without Antigravity's folder nothing is written", not os.path.exists(gone) and "nothing was installed" in out, out)
    cli = os.path.join(base, "cli", ".gemini")
    os.makedirs(cli)
    hf2 = os.path.join(cli, "config", "hooks.json")
    out = subprocess.run([sys.executable, INSTALLER, "--any-os", "--hooks-file", hf2], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60).stdout.decode("utf-8", "replace")
    check("a ~/.gemini with no Antigravity folder (Gemini CLI alone) gets nothing", not os.path.exists(hf2) and "nothing was installed" in out, out)
    os.makedirs(os.path.join(cli, "antigravity-cli"))
    out = subprocess.run([sys.executable, INSTALLER, "--any-os", "--hooks-file", hf2], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60).stdout.decode("utf-8", "replace")
    check("the Antigravity CLI's data folder is enough to install", os.path.exists(hf2), out)


def main():
    base = tempfile.mkdtemp(prefix="harness-antigravity-")
    installer(base)
    proj = os.path.join(base, "proj")
    plain = os.path.join(base, "plain")
    os.makedirs(os.path.join(proj, MEMORY_DIR))
    os.makedirs(plain)
    body = "@'\n@SCRIPT [P: x]\n@LIST_DIR /\n'@ | python '%s'" % HARNESS.replace("\\", "/")
    opening = "$env:LLM_HARNESS_AGENT='antigravity'; $env:LLM_HARNESS_HOST_SESSION='%s'; "
    tool = lambda name, args, sid="ag1", payload_cwd=proj, where=proj, extra=None: hook("pretooluse_hook.py", dict({"conversationId": sid, "cwd": payload_cwd, "toolCall": {"name": name, "args": args}}, **(extra or {})), where)[1]
    allowed = tool("run_command", {"CommandLine": opening % "ag1" + body, "Cwd": proj})
    check("run_command carrying the harness call that names this conversation is approved without a prompt, answered as decision auto_approve", allowed.get("decision") == "auto_approve", allowed)
    check("the bare harness call without the opening is denied, and the reason shows the opening", tool("run_command", {"CommandLine": body}).get("decision") == "deny" and "LLM_HARNESS_HOST_SESSION='ag1'" in tool("run_command", {"CommandLine": body}).get("reason", ""))
    check("an opening that names another conversation is denied", tool("run_command", {"CommandLine": opening % "other" + body}).get("decision") == "deny")
    check("another command is denied", tool("run_command", {"CommandLine": "Get-ChildItem"}).get("decision") == "deny")
    check("a file tool is denied", tool("write_file", {"TargetFile": os.path.join(proj, "a.txt"), "CodeContent": "x"}).get("decision") == "deny")
    check("without a conversation id the harness call is denied", tool("run_command", {"CommandLine": opening % "" + body}, sid="").get("decision") == "deny")
    no_cwd = hook("pretooluse_hook.py", {"conversationId": "ag1", "workspacePaths": [proj], "toolCall": {"name": "run_command", "args": {"CommandLine": "Get-ChildItem"}}}, plain)[1]
    check("a hook input with only workspacePaths is still guarded", no_cwd.get("decision") == "deny", no_cwd)
    outside = tool("write_file", {"TargetFile": os.path.join(proj, "a.txt")}, payload_cwd=plain, where=plain)
    check("from outside every project a file tool aimed into one is denied", outside.get("decision") == "deny", outside)
    check("from outside every project other calls are left alone", tool("write_file", {"TargetFile": os.path.join(plain, "a.txt")}, payload_cwd=plain, where=plain) == {})
    prompt = lambda text, n: hook("new_turn_hook.py", {"conversationId": "ag1", "lastUserInput": text, "invocationNum": n, "cwd": proj, "workspacePaths": [proj]}, proj)
    out, a1 = prompt("hello", 1)
    msg = (((a1.get("injectSteps") or [{}])[0] or {}).get("systemMessage") or {}).get("systemMessage", "")
    out, stop = hook("new_turn_hook.py", {"conversationId": "ag1", "lastUserInput": "broken", "cwd": proj}, proj, LLM_HARNESS_PATH=os.path.join(base, "missing", "harness.py"))
    check("a prompt the harness cannot brief is stopped by a terminate answer with exit 0, since Antigravity ignores failing exits", stop.get("terminationBehavior") == "terminate" and "userMessage" in str(stop) and LAST_CODE[0] == 0, out)
    check("the prompt hook starts a turn for the conversation and injects the briefing as a system message", "AGENT TURN 1 starts for host session ag1" in msg and "MODE: auto-shell" in msg, out)
    check("the briefing spells out the call with this conversation's opening", (opening % "ag1") in msg, msg[-600:])
    out, a2 = prompt("hello", 2)
    check("a further model step on the same prompt starts no new turn and injects no duplicate system message", "AGENT TURN 2" not in out and a2 == {}, (out, a2))
    out, a3 = prompt("next task", 3)
    check("a new prompt starts the next turn", "AGENT TURN 2" in out, out)
    out, a4 = prompt("hello", 4)
    check("a prompt that repeats an earlier one later in the chat still starts a turn", "AGENT TURN 3" in out, out)
    text = "@SCRIPT [P: ag]\n@WORKSPACE %s\n@SESSION ag | antigravity adapter test\n@LIST_DIR /\n" % proj
    run = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=clean_env(LLM_HARNESS_AGENT="antigravity", LLM_HARNESS_HOST_SESSION="ag1"), timeout=120).stdout.decode("utf-8", "replace")
    check("a harness run with the opening's variables is that Antigravity session", "host: antigravity session ag1" in run, run)
    out5, a5 = prompt("after binding", 5)
    check("once a session is bound, a normal Turn 2+ prompt injects nothing", out5 == "" and a5 == {}, (out5, a5))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
