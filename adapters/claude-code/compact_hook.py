# /llm_harness/adapters/claude-code/compact_hook.py
"""Claude Code SessionStart hook (matcher compact) for llm_harness: after Claude Code compacts a chat's context, it marks that chat's harness sessions compacted (only the sessions this host session ran), so the next harness run prints the full standing rules again, and it puts the auto-shell mode and the harness call back into the context, which the summary may have dropped. It never stops the session: any failure is a warning and exit 0."""
import json, os, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from harness_project import harness_root
from host_payload import call_form

AGENT = (sys.argv[1] if len(sys.argv) > 1 else "") or "claude-code"


def main():
    try:
        data = json.load(sys.stdin)
        if not isinstance(data, dict):
            data = {}
    except (ValueError, OSError):
        data = {}
    root = harness_root(str(data.get("cwd") or os.getcwd())) or harness_root(os.getcwd())
    if not root:
        return 0
    harness = os.environ.get("LLM_HARNESS_PATH") or os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
    env = dict(os.environ)
    env.setdefault("LLM_HARNESS_AGENT", AGENT)
    sid = str(data.get("session_id") or env.get("CLAUDE_CODE_SESSION_ID") or "")
    if sid:
        env["LLM_HARNESS_HOST_SESSION"] = sid
    args = [sys.executable, harness, "--workspace", root, "--compacted"] + (["--host", sid] if sid else [])
    args.append("%s compacted this chat (SessionStart %s) | High" % ("Codex" if AGENT == "codex" else "Claude Code", data.get("source") or "compact"))
    try:
        p = subprocess.run(args, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=25)
        out = p.stdout.decode("utf-8", "replace").strip()
    except (OSError, subprocess.SubprocessError) as e:
        out = str(e)
    if "COMPACTED:" not in out:
        sys.stderr.write("llm_harness: the compaction could not be recorded, so ask the chat to send @L1_REFRESH: %s\n" % out[-300:])
    context = ("MODE: auto-shell (this folder is a Terminal-Only project: %s)\n"
               "This chat's context was just compacted, so the standing rules from earlier may be gone: the next harness run prints them in full again; read them before acting.\n"
               "Work only through the harness: every terminal action is ONE script piped into it, exactly as  %s  (the only command allowed); every other tool of this host (reading, searching or editing files, task lists, plan and wrap-up tools, subagents) is refused in this folder, so never call one; and answer the user in plain prose." % (root, call_form(AGENT, sid, harness)))
    json.dump({"hookSpecificOutput": {"hookEventName": "SessionStart", "additionalContext": context}}, sys.stdout)
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as e:
        sys.stderr.write("llm_harness: the compaction hook failed: %s\n" % e)
        sys.exit(0)
