# /llm_harness/adapters/claude-code/host_payload.py
"""The one place that knows each host's hook schema: fields() reads a hook's input into the names the shared hooks use, tool_decision() and prompt_context() write their answer in the host's shape, and call_form() gives the exact harness call the host's shell tool must send. Claude Code and Codex share one schema; Antigravity's (PreInvocation with conversationId, lastUserInput, cwd and workspacePaths; PreToolUse with toolCall.name and toolCall.args; answers as injectSteps and decision/reason) follows its hook docs as relayed and worked in a live Antigravity chat on Windows (2026-12-07)."""
import hashlib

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


def call_form(agent, sid, harness):
    call = "@'<script>'@ | python '%s'" % harness
    if agent == "antigravity":
        # Comment (decision): no Antigravity variable is known that names the chat inside a shell command, and without one the harness would take the call for the user's own terminal; so the call sets the agent and the chat itself, and the tool guard allows it only with the hook's own conversation id
        return "$env:LLM_HARNESS_AGENT='antigravity'; $env:LLM_HARNESS_HOST_SESSION='%s'; " % sid + call
    return call
