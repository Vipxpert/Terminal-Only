# /llm_harness/tests/session_surgery_chat_test.py
"""Session surgery in shadow also measures ordinary Claude Code auto-shell chats: each new prompt (--new-turn) logs, read-only, what a cut of old rule prints would remove from the chat's session; off logs nothing, other hosts are skipped, a repeated hook event counts once, and the session file is never touched."""
import json
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-600:])


HID = "55555555-2222-3333-4444-555555555555"
home = tempfile.mkdtemp(prefix="ssc-home-")
claude = tempfile.mkdtemp(prefix="ssc-claude-")
proj = os.path.join(claude, "projects", "E--w")
os.makedirs(proj)
RULES = "=== L1 CONTRACT (standing rules; apply, never echo) ===\n[L1-Core] rule one\n[L1-Debug] rule two\n"
OUT = "=== RUN: ls ===\n  a.py\n" + RULES + "=== UNFINISHED WORK ===\n  none\n"
rows = [{"type": "user", "sessionId": HID, "message": {"role": "user", "content": "Do it."}},
        {"type": "assistant", "sessionId": HID, "message": {"role": "assistant", "content": [{"type": "tool_use", "id": "t1", "name": "PowerShell", "input": {}}], "usage": {"input_tokens": 3, "cache_read_input_tokens": 900, "cache_creation_input_tokens": 100}}},
        {"type": "user", "sessionId": HID, "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": OUT}]}}]
src = os.path.join(proj, HID + ".jsonl")
with open(src, "w", encoding="utf-8") as f:
    f.write("\n".join(json.dumps(r) for r in rows) + "\n")
original = open(src, encoding="utf-8").read()
ws = tempfile.mkdtemp(prefix="ssc-ws-")
base = {k: v for k, v in os.environ.items() if not k.startswith("LLM_HARNESS_") and k not in ("CLAUDE_CODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID", "OPENCODE_SESSION_ID")}
base.update(LLM_HARNESS_HOME=home, CLAUDE_CONFIG_DIR=claude, LLM_HARNESS_NO_REAL_TABS="1", CLAUDE_CODE_SESSION_ID=HID)
log = os.path.join(home, "session_surgery_log.jsonl")


def turn(event, agent="claude-code", mode=None):
    env = dict(base, LLM_HARNESS_AGENT=agent)
    if mode:
        env["LLM_HARNESS_SESSION_SURGERY"] = mode
    return subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--new-turn", event], env=env, capture_output=True, text=True, timeout=120).stdout


def recs():
    return [json.loads(l) for l in open(log, encoding="utf-8")] if os.path.isfile(log) else []


out = turn("ev1")
r = recs()
check("a new prompt in shadow (the default) logs the chat", len(r) == 1 and r[0]["kind"] == "chat" and r[0]["mode"] == "shadow" and r[0]["session"] == HID, r or out)
check("the record says what a cut would remove and the context size", r and r[0]["blocks"] == 1 and r[0]["chars"] > 0 and r[0]["history_chars"] > r[0]["chars"] and r[0]["context_tokens"] == 1003 and not r[0]["done"], r)
check("the hook's output says nothing about it", "SURGERY" not in out and "shadow" not in out, out)
check("the chat's session file is untouched and no copy is written", open(src, encoding="utf-8").read() == original and os.listdir(proj) == [HID + ".jsonl"], os.listdir(proj))
turn("ev1")
check("a repeated hook event counts once", len(recs()) == 1, recs())
turn("ev2", mode="on")
check("on still only measures a live chat", len(recs()) == 2 and recs()[-1]["mode"] == "on" and not recs()[-1]["done"] and os.listdir(proj) == [HID + ".jsonl"], recs()[-1:])
turn("ev3", mode="off")
check("off logs nothing", len(recs()) == 2, recs())
turn("ev4", agent="codex")
check("another host is skipped", len(recs()) == 2, recs())
rep = subprocess.run([sys.executable, HARNESS, "--session-surgery", "report"], env=dict(base, LLM_HARNESS_AGENT="claude-code"), capture_output=True, text=True, timeout=60).stdout
check("the report counts ordinary chats apart from swarm workers", "0 swarm worker wake(s)" in rep and "2 ordinary chat prompt(s) of 1 chat(s)" in rep and "ordinary chats: a compaction would have paid on" in rep and " chat " in rep, rep)
print("session surgery chat: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
