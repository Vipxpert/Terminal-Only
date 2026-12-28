# /llm_harness/adapters/claude-code/new_turn_hook.py
"""Claude Code UserPromptSubmit hook for llm_harness: on EVERY prompt it starts a new harness prompt turn, so the next harness run briefs the full standing rules once.

Claude Code passes the hook a JSON object on stdin; this script uses only session_id (the host session), prompt_id (the idempotency key, so a retried hook never starts two turns) and cwd (the project folder). It does not try to tell typed prompts from scheduled, subagent or other-session messages: the prompt source is not reliably sent, and an extra briefing only costs tokens. On success it prints only Claude Code's hook JSON (hookSpecificOutput.additionalContext, injected as a system reminder); when the turn cannot start it exits 2 with the reason on stderr, which holds the prompt back, because work without the harness rules is worse than a held prompt.
"""
import json, os, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from harness_project import harness_root
from host_payload import call_form, fields, prompt_block, prompt_context, run_harness

AGENT = (sys.argv[1] if len(sys.argv) > 1 else "") or "claude-code"


def main():
    try:
        data = json.load(sys.stdin)
        if not isinstance(data, dict):
            data = {}
    except (ValueError, OSError):
        data = {}
    harness = os.environ.get("LLM_HARNESS_PATH") or os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
    env = dict(os.environ)
    env.setdefault("LLM_HARNESS_AGENT", AGENT)
    f = fields(AGENT, data)
    sid = str(f["session_id"] or env.get("CLAUDE_CODE_SESSION_ID") or "")
    if sid:
        env["LLM_HARNESS_HOST_SESSION"] = sid
    tp = data.get("transcript_path")
    # Comment (decision): leader PM-359: the harness notes this chat's transcript path (never its text) for @SAID; Claude Code sends transcript_path, and a host whose path is not named after its session is refused there and stays quiet
    if isinstance(tp, str) and tp.strip():
        env["LLM_HARNESS_TRANSCRIPT"] = tp
    else:
        env.pop("LLM_HARNESS_TRANSCRIPT", None)
    root = harness_root(str(f["cwd"] or os.getcwd())) or harness_root(os.getcwd())
    if not root:
        # Comment (decision): not a Terminal-Only project, so stay silent and leave Claude Code as it is there
        return 0
    args = ["--workspace", root, "--new-turn"]
    pid = f["prompt_id"]
    if pid:
        args.append(str(pid))
        if f.get("last_only"):
            args.append("--last-only")
    try:
        p = run_harness(harness, args, env, 25)
        out = p.stdout.decode("utf-8", "replace").strip()
        ok = p.returncode == 0 and "AGENT TURN" in out
    except (OSError, subprocess.SubprocessError) as e:
        out, ok = str(e), False
    if not ok:
        # Comment (decision): fail closed: exit 2 holds this prompt back (the settings add onFailure block for crashes and timeouts), so the agent never works a prompt without the harness rules
        why = "llm_harness: the prompt turn could not start, so this prompt is held back rather than run without the harness rules: %s" % out[-500:]
        blocked = prompt_block(AGENT, why)
        if blocked:
            json.dump(blocked, sys.stdout)
            return 0
        sys.stderr.write(why + "\n")
        return 2
    first_line = out.splitlines()[0] if out else ""
    if " continues" in first_line:
        # Comment (decision): Antigravity PreInvocation runs before every model step in a prompt, not once per prompt; --new-turn already ran (keeping desk-tab launch alive), so skip re-injecting the system message on continuations (2026-12-17)
        return 0
    if AGENT == "antigravity":
        fresh = ("AGENT TURN 1 " in first_line) or ("harness session: none yet" in out)
        compacted = "HOST TRIM" in out
        if not fresh and not compacted:
            idx = out.find("=== THE USER RAN AT THEIR TERMINAL")
            if idx < 0:
                # Comment (decision): once a session is bound, normal Turn 2+ starts stay silent in Antigravity (the model already has the opening and rules; pretooluse_hook guards mistakes); only fresh sessions, compaction (HOST TRIM) or new desk-tab runs inject a system message (2026-12-17)
                return 0
            json.dump(prompt_context(AGENT, out[idx:].strip()), sys.stdout)
            return 0
    context = "MODE: auto-shell (this folder is a Terminal-Only project: %s)\n" % root + out + "\nWork only through the harness: every terminal action is ONE script piped into it, exactly as  %s  (the only command allowed: no other command and no $OutputEncoding prefix; keep one under about 30,000 characters, since Windows caps a command line, and send a longer change as several scripts, whose edits apply in order). Every other tool of this host (reading, searching or editing files, task lists, plan and wrap-up tools, subagents) is refused in this folder, so never call one: the harness script does that work, and @WORKSPACE may be left out, since the harness takes the project this chat runs in. Its first output in this prompt brings the standing rules this chat needs (unchanged ones stay as one compact line until a compaction); follow them, and answer the user in plain prose." % call_form(AGENT, sid, harness)
    if AGENT == "antigravity":
        # Comment (decision): a fresh Gemini chat on Antigravity deadlocked on turn 1: its sandbox refused harness.py (Errno 13) and the guard refused everything else, and it could not say why (2026-12-12); the briefing names the one fix and the two things allowed besides the harness call
        rule = "write_file(%s)" % os.path.join(os.path.expanduser("~"), ".llm_harness").replace("\\", "/")
        # Comment (decision): owner 2026-12-16: in a git project the harness keeps its state in .git/llm_harness, which Antigravity's sandbox refused to write, so the first call failed; this hook runs outside the sandbox, so it puts that folder's rule in the app's shared permissions before the chat's call
        try:
            from install_antigravity_hooks import shared_allow, state_rules
            added = []
            for srule in state_rules(root):
                if "was added to" in shared_allow(os.path.join(os.path.expanduser("~"), ".gemini", "config", "config.json"), srule):
                    added.append(srule)
                rule += " and %s" % srule
            if added:
                # Comment (decision): owner 2026-12-27: a chat told the owner to add a rule this hook had just added; the sandbox of the chat it was added for may have started without it, so only a new chat is needed
                context += "\nANTIGRAVITY: the Allow rule %s was added just now, as this chat started, so this chat's sandbox may not have it yet: if the first harness call is refused for that folder, there is no rule for the user to add: ask them only to start a new chat." % " and ".join(added)
        except Exception:
            pass
        context += "\nANTIGRAVITY: if the harness call fails with PermissionError [Errno 13] or says it may not write its state folder, Antigravity's terminal sandbox cannot reach the harness folder: stop and tell the user to add the Allow rule %s in Settings > Projects > <this project> permissions (or Settings > General > Global Permissions), keeping the sandbox on, and to start a new chat if the rule was only just added; never retry it, bypass the sandbox or work around it. When a run's output is clipped in the middle, read it whole with view_file on the .system_generated/steps/<N>/output.txt Antigravity names. Do not use update_steps; keep to-do lists in Terminal-Only with '@NOTE_ADD own | Todo: ...' so work transfers across chats." % rule
    if AGENT == "codex":
        from python_check import sandbox_python_risk
        risk = sandbox_python_risk()
        if risk:
            context += "\nPYTHON CHECK: " + risk + " If a harness call fails to start Python, tell the user this fix in plain words; do not suggest other commands, a different per-user Python or turning the sandbox off."
    json.dump(prompt_context(AGENT, context), sys.stdout)
    return 0


if __name__ == "__main__":
    sys.exit(main())
