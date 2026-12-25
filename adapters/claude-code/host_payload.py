# /llm_harness/adapters/claude-code/host_payload.py
"""The one place that knows each host's hook schema: fields() reads a hook's input into the names the shared hooks use, tool_decision() and prompt_context() write their answer in the host's shape, and call_form() gives the exact harness call the host's shell tool must send. Claude Code and Codex share one schema; Antigravity's (PreInvocation with conversationId, lastUserInput, cwd and workspacePaths; PreToolUse with toolCall.name and toolCall.args; answers as injectSteps and decision/reason) follows its hook docs as relayed and worked in a live Antigravity chat on Windows (2026-12-07)."""
import hashlib, os, subprocess, sys

ANTIGRAVITY_SHELL = "run_command"


def fields(agent, data):
    data = data if isinstance(data, dict) else {}
    if agent != "antigravity":
        tin = data.get("tool_input")
        return {"session_id": data.get("session_id"), "prompt_id": data.get("prompt_id") or data.get("turn_id"), "cwd": data.get("cwd"), "tool_name": data.get("tool_name"), "tool_input": tin, "command": tin.get("command") if isinstance(tin, dict) else None}
    call = data.get("toolCall") if isinstance(data.get("toolCall"), dict) else {}
    args = call.get("args") if isinstance(call.get("args"), dict) else {}
    paths = [p for p in data.get("workspacePaths") if isinstance(p, str)] if isinstance(data.get("workspacePaths"), list) else []
    sid = str(data.get("conversationId") or "")
    text = data.get("lastUserInput")
    # Comment (decision): PreInvocation runs before every model invocation of a prompt, not once per prompt, so the turn key is the conversation plus the user's input: the model's further steps on one prompt reuse its turn; the same text sent again right after counts as the same prompt and is not briefed twice
    pid = "%s:%s" % (sid, hashlib.sha1(str(text).encode("utf-8", "replace")).hexdigest()[:16]) if sid and text is not None else None
    # Comment (invariant): run_command's own Cwd is where that command runs, not the chat's folder, so it never decides which project guards the call
    return {"session_id": sid, "prompt_id": pid, "cwd": data.get("cwd") or (paths[0] if paths else None), "tool_name": call.get("name"), "tool_input": args, "command": args.get("CommandLine"), "last_only": True}


def tool_decision(agent, kind, reason):
    if agent == "antigravity":
        return {"decision": kind, "reason": reason}
    return {"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": kind, "permissionDecisionReason": reason}}


def prompt_context(agent, context):
    if agent == "antigravity":
        return {"injectSteps": [{"systemMessage": {"systemMessage": context, "metadata": {"source": "llm-harness"}}}]}
    return {"hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "additionalContext": context}}


def prompt_block(agent, reason):
    """How a prompt hook stops the prompt, when the host stops it by an answer rather than by exit code; None for hosts that hold a prompt on exit 2."""
    # Comment (decision): Antigravity logs any failing hook exit and goes on (it fails open), so a prompt the harness cannot brief is stopped by its terminate answer with exit 0
    if agent == "antigravity":
        return {"injectSteps": [{"errorMessage": {"userMessage": reason}}], "terminationBehavior": "terminate"}
    return None


def program_path(harness):
    """Where the installed Rust program sits beside this harness.py (bin/llm_harness, .exe on Windows), whether or not it is there, written with the harness path's own slashes."""
    exe = os.path.join(os.path.dirname(harness), "bin", "llm_harness" + (".exe" if os.name == "nt" else ""))
    return exe.replace("\\", "/") if "\\" not in harness else exe


def rust_program(harness):
    """The installed Rust program when it is there and the engine switch does not say python, else None."""
    here = os.path.dirname(harness)
    # Comment (invariant): the switch the launcher reads (harness_launcher.py _engine_switch): LLM_HARNESS_ENGINE, then engine.txt beside it, so a user's '--engine python' sends chats and hooks back to the python call too
    # Comment (decision): leader PM-377, the owner's words: "You're still using the python version? Why not use rust?": with no switch written (nothing installs engine.txt) the installed Rust program answers, for the chat's call and the hooks alike
    want = os.environ.get("LLM_HARNESS_ENGINE", "").strip().lower()
    if not want:
        try:
            with open(os.path.join(here, "engine.txt"), encoding="utf-8") as f:
                want = f.read().strip().lower()
        except OSError:
            want = ""
    exe = program_path(harness)
    return exe if want != "python" and os.path.isfile(exe) else None


def harness_runner(harness):
    """What follows the pipe in the harness call: the installed Rust program with --engine, else a direct engine binary, else python and harness.py."""
    # Comment (decision): owner 2026-12-22: harness.py is only a launcher that starts the Rust engine, so once that engine is installed and switched on the call names the program itself; --engine is required, since a script piped into it without that word reaches its separate native runner, with its own messages, verdicts and history
    if not str(harness).lower().endswith(".py"):
        return "& '%s'" % harness
    exe = rust_program(harness)
    return "& '%s' --engine" % exe if exe else "python '%s'" % harness


def run_harness(harness, args, env, timeout):
    """Run a hook's harness command (args after the program) with the program the chat's own call names: the installed Rust program with --engine, a direct engine binary, else python and harness.py; python also when the program cannot start."""
    # Comment (decision): leader PM-370: harness.py is frozen, so a hook that always started python harness.py ran the frozen Python's --new-turn and --compacted, and the Rust engine's fixes (@SAID's note) never ran in a real chat
    if not str(harness).lower().endswith(".py"):
        calls = [[harness]]
    else:
        exe = rust_program(harness)
        calls = ([[exe, "--engine"]] if exe else []) + [[sys.executable, harness]]
    for i, call in enumerate(calls):
        try:
            return subprocess.run(call + list(args), env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=timeout)
        except OSError:
            if i == len(calls) - 1:
                raise


def call_form(agent, sid, harness):
    call = "@'<script>'@ | %s" % harness_runner(harness)
    if agent == "antigravity":
        # Comment (decision): no Antigravity variable is known that names the chat inside a shell command, and without one the harness would take the call for the user's own terminal; so the call sets the agent and the chat itself, and the tool guard allows it only with the hook's own conversation id
        return "$env:LLM_HARNESS_AGENT='antigravity'; $env:LLM_HARNESS_HOST_SESSION='%s'; " % sid + call
    return call
