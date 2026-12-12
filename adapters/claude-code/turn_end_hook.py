# /llm_harness/adapters/claude-code/turn_end_hook.py
"""Claude Code Stop hook for llm_harness: when the chat finishes its reply, it marks that host session's prompt turn ended (harness.py --turn-end), so the chat's desk tab shows it done and waiting for the user instead of working. It prints nothing and always exits 0: a Stop hook's exit 2 or a 'block' answer would make Claude Code keep going."""
import json, os, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from harness_project import harness_root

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
    if not sid:
        return 0
    env["LLM_HARNESS_HOST_SESSION"] = sid
    try:
        subprocess.run([sys.executable, harness, "--workspace", root, "--turn-end"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=20)
    except (OSError, subprocess.SubprocessError):
        pass
    return 0


if __name__ == "__main__":
    try:
        main()
    except Exception:
        pass
    sys.exit(0)
