# /llm_harness/tests/compact_hook_test.py
"""Claude Code compaction hook test: SessionStart compact marks only the sessions of that host chat (another chat in the project keeps its anchor), returns the auto-shell context, and stays silent outside a Terminal-Only project."""
import json, os, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
HOOK = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "adapters", "claude-code", "compact_hook.py")
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def run(ws, session, host):
    COUNT[0] += 1
    text = "@SCRIPT [P: compact hook %d]\n@WORKSPACE %s\n@SESSION %s | compact hook test\n@LIST_DIR /\n" % (COUNT[0], ws, session)
    env = dict(os.environ, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION=host)
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env)
    return p.stdout.decode("utf-8", "replace")


def hook(cwd, sid):
    env = dict(os.environ, LLM_HARNESS_PATH=HARNESS)
    p = subprocess.run([sys.executable, HOOK], input=json.dumps({"session_id": sid, "cwd": cwd, "source": "compact", "hook_event_name": "SessionStart"}).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60, env=env, cwd=cwd)
    return p.returncode, p.stdout.decode("utf-8", "replace"), p.stderr.decode("utf-8", "replace")


def main():
    ws = tempfile.mkdtemp(prefix="harness-cphook-")
    os.makedirs(os.path.join(ws, MEMORY_DIR), exist_ok=True)
    for s, h in (("alpha", "h-one"), ("beta", "h-two")):
        run(ws, s, h)
        run(ws, s, h)
    code, out, err = hook(ws, "h-one")
    ctx = ""
    try:
        ctx = json.loads(out)["hookSpecificOutput"]["additionalContext"]
    except (ValueError, KeyError, TypeError):
        pass
    check("the hook returns the auto-shell mode and the harness call as context", code == 0 and "MODE: auto-shell" in ctx and "just compacted" in ctx and "| python '" in ctx, out + err)
    a = run(ws, "alpha", "h-one")
    check("the compacted chat's session reprints the rules with the host-hook reason", "[COMPACTION DETECTED" in a and "Claude Code compacted this chat" in a and "[L1-Harness]" in a and "unchanged since this prompt's first run" not in a, a)
    a2 = run(ws, "alpha", "h-one")
    check("the run after that is quiet again", "[COMPACTION DETECTED" not in a2 and "[L1-Harness]" not in a2, a2)
    b = run(ws, "beta", "h-two")
    check("another chat's session in the project is not marked", "[COMPACTION DETECTED" not in b, b)
    plain = tempfile.mkdtemp(prefix="harness-cphook-plain-")
    code, out, err = hook(plain, "h-one")
    check("outside a Terminal-Only project the hook says nothing", code == 0 and not out.strip(), out + err)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
