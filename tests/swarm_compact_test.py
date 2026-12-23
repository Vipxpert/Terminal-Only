# /llm_harness/tests/swarm_compact_test.py
"""The swarm compactor: before a claude-code worker is woken, its old standing-rule prints are cut out of a copy of its session, when enough piled up or the cache is cold; the copy gets its own id, the original stays, the AI's turns stay whole, and the worker's trust follows it. Runs the given program: a leader's @MESSAGE wakes a worker whose loop has ended (the resume command is a stand-in that does nothing), the session files sit in a stand-in CLAUDE_CONFIG_DIR, and the results are read off the run, the files, the roster and --session-surgery report."""
import json
import os
import re
import subprocess
import sys
import tempfile
import time

from harness_source import project_dir

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
MEMORY_DIR = project_dir()
HOME = tempfile.mkdtemp(prefix="harness-compact-home-")
CLAUDE = tempfile.mkdtemp(prefix="harness-compact-claude-")
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE", "CODEX_", "OPENCODE")) or k in ("LLM_HARNESS_SELF", "LLM_HARNESS_BIN")}
ENV.update(LLM_HARNESS_HOME=HOME, CLAUDE_CONFIG_DIR=CLAUDE, LLM_SKIP_DOCKER="1", LLM_HARNESS_SWARM_WATCH="0", LLM_HARNESS_SWARM_RESUME_CMD="true {session} {prompt}")
COLD_S = 300  # COMPACT_COLD_S in both programs
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:])


RULES = "=== L1 CONTRACT (standing rules; apply, never echo) ===\n[L1-Core] rule one\n[L1-Debug] rule two\n"
OUT = "=== RUN: ls ===\n  a.py\n" + RULES + "=== UNFINISHED WORK ===\n  none\n"


def e(uid, parent, typ, content):
    return json.dumps({"uuid": uid, "parentUuid": parent, "type": typ, "sessionId": "old", "message": {"role": "user" if typ == "user" else "assistant", "content": content}})


proj = os.path.join(CLAUDE, "projects", "E--work")
os.makedirs(proj)


def history(sid, rules=RULES, age=0):
    """A claude-code session file with two harness outputs that each carry a rule print, aged by age seconds."""
    out = OUT.replace(RULES, rules)
    lines = [e("u1", None, "user", "Do the task."),
             e("a1", "u1", "assistant", [{"type": "text", "text": "I quote [L1-Core] rule one here"}, {"type": "tool_use", "id": "t1", "name": "PowerShell", "input": {}}]),
             e("r1", "a1", "user", [{"type": "tool_result", "tool_use_id": "t1", "content": out}]),
             e("a2", "r1", "assistant", [{"type": "tool_use", "id": "t2", "name": "PowerShell", "input": {}}]),
             e("r2", "a2", "user", [{"type": "tool_result", "tool_use_id": "t2", "content": [{"type": "text", "text": out}]}])]
    path = os.path.join(proj, sid + ".jsonl")
    with open(path, "w", encoding="utf-8") as f:
        f.write("\n".join(lines).replace('"sessionId": "old"', '"sessionId": "%s"' % sid) + "\n")
    t = time.time() - age
    os.utime(path, (t, t))
    return path


def run(ws, session, *lines, **extra):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [P: compact %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION %s | %s work" % (session, session)] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), cwd=ws, env=dict(ENV, **extra), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


ws = os.path.realpath(tempfile.mkdtemp(prefix="harness-compact-ws-"))
subprocess.run(["git", "init", "-q"], cwd=ws, check=True)
run(ws, "lead", "@LIST_DIR /")
shared = os.path.join(ws, ".git", "llm_harness")


def worker(name, sid, host="claude-code"):
    """A worker of lead's in a worktree of its own, whose loop has ended, trusted under host session sid."""
    wt = os.path.realpath(tempfile.mkdtemp(prefix="harness-compact-wt-"))
    run(wt, name, "@LIST_DIR /")
    reg_path = os.path.join(wt, MEMORY_DIR, "sessions.json")
    reg = json.load(open(reg_path, encoding="utf-8"))
    reg[name].update(host_session_id=sid, l1_anchor="x")
    json.dump(reg, open(reg_path, "w", encoding="utf-8"))
    trust_p = os.path.join(HOME, "trust.json")
    trust = json.load(open(trust_p)) if os.path.isfile(trust_p) else {}
    trust[os.path.normcase(wt)] = {"session": name, "host_session_id": sid}
    json.dump(trust, open(trust_p, "w"))
    roster_p = os.path.join(shared, "swarm.json")
    roster = json.load(open(roster_p)) if os.path.isfile(roster_p) else {}
    roster[name] = {"leader": "lead", "state": "running", "pid": 0, "host": host, "worktree": wt, "leader_ws": ws, "started": time.time() - 600, "log": os.path.join(wt, "host.log")}
    json.dump(roster, open(roster_p, "w"))
    return wt


def wake(name, mode, words):
    """lead messages the worker, which wakes it; -> the run's output before the footer."""
    extra = {"LLM_HARNESS_SESSION_SURGERY": mode} if mode else {}
    return run(ws, "lead", "@MESSAGE %s | %s | wait none" % (name, words), **extra).split("=== THIS SESSION")[0]


def copies():
    return sorted(f for f in os.listdir(proj) if f.endswith(".jsonl"))


src = history("old")
wt1 = worker("w1", "old")
out = wake("w1", "on", "small and fresh")
check("a small, fresh history is left alone (not worth a reprocess yet)", "[WORKER RESUMED] w1" in out and "COMPACTED" not in out and copies() == ["old.jsonl"], out)
history("old", age=COLD_S + 60)
out = wake("w1", "on", "cold now")
new = [f[:-6] for f in copies() if f != "old.jsonl"]
got = [json.loads(l) for l in open(os.path.join(proj, new[0] + ".jsonl"), encoding="utf-8").read().splitlines()] if new else []
text = json.dumps(got)
check("a cold cache compacts: a copy with its own id", "[WORKER COMPACTED] w1" in out and len(new) == 1 and got and all(g["sessionId"] == new[0] for g in got), out)
check("both rule prints are cut, the rest of each output kept", text.count("[L1-Debug]") == 0 and text.count("a.py") == 2 and text.count("UNFINISHED WORK") == 2 and text.count("compactor") == 2, text[:600])
check("the AI's own turn is left whole", got and got[1]["message"]["content"][0]["text"] == "I quote [L1-Core] rule one here", got[1] if got else None)
check("the original stays untouched", open(src, encoding="utf-8").read().count("[L1-Debug]") == 2)
roster = json.load(open(os.path.join(shared, "swarm.json")))
comp = (roster["w1"].get("compactions") or [{}])[-1]
check("the worker remembers the compaction", comp.get("from") == "old" and comp.get("blocks") == 2, roster["w1"])
trust = json.load(open(os.path.join(HOME, "trust.json")))
check("the worker's trust follows it to the copy", new and (trust.get(os.path.normcase(wt1)) or {}).get("host_session_id") == new[0], trust)
reg = json.load(open(os.path.join(wt1, MEMORY_DIR, "sessions.json"), encoding="utf-8"))["w1"]
check("the worker's session forgets its rules anchor, so the rules print in full", new and "l1_anchor" not in reg and reg.get("host_session_id") == new[0] and "COMPACTED" in (reg.get("compacted_reason") or ""), (reg.get("l1_anchor"), reg.get("host_session_id"), new, reg.get("compacted_reason")))
big = "=== L1 CONTRACT (standing rules; apply, never echo) ===\n" + "".join("[L1-R%d] %s\n" % (i, "x" * 400) for i in range(30))
history("warm", rules=big)
worker("w2", "warm")
before = copies()
out = wake("w2", "on", "warm and full")
check("enough cut compacts even while the cache is warm", "[WORKER COMPACTED] w2" in out and len(copies()) == len(before) + 1, out)
history("cx", age=COLD_S + 60)
worker("w3", "cx", host="codex")
before = copies()
out = wake("w3", "on", "codex worker")
check("another host is never compacted", "[WORKER RESUMED] w3" in out and "COMPACT" not in out and copies() == before, out)
history("offh", age=COLD_S + 60)
worker("w4", "offh")
before = copies()
out = wake("w4", "off", "surgery off")
check("with session surgery off, no worker is compacted", "[WORKER RESUMED] w4" in out and "COMPACT" not in out and copies() == before, out)
history("shad", age=COLD_S + 60)
worker("w-shadow", "shad")
before = copies()
out = wake("w-shadow", "shadow", "in shadow")
check("in shadow the original is resumed, with a note of what would be cut", "[WORKER COMPACTION MEASURED] w-shadow: shadow: a compaction would cut 2" in out, out)
check("in shadow no copy is written", copies() == before, sorted(set(copies()) - set(before)))
rep = subprocess.run([sys.executable, HARNESS, "--session-surgery", "report"], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=ENV, timeout=60).stdout.decode("utf-8", "replace")
check("every measured wake is logged and the report sums the log up", "worker wake(s)" in rep and "1 in shadow" in rep and "shadow worker w-shadow: 2 print(s)" in rep and "would have paid on" in rep, rep)
history("dflt", age=COLD_S + 60)
worker("w5", "dflt")
out = wake("w5", None, "no switch set")
check("shadow is the default", "[WORKER COMPACTION MEASURED] w5: shadow:" in out, out)
worker("w6", "missing")
out = wake("w6", "on", "no file")
check("a session with no file is left alone", "[WORKER RESUMED] w6" in out and "COMPACT" not in out, out)
# Comment (constraint): no output shows the context size alone, so this check reads the function and stays with harness.py
if os.path.basename(HARNESS) == "harness.py":
    sys.path.insert(0, os.path.dirname(HARNESS))
    import harness as hh  # noqa: E402
    usage = json.dumps({"type": "assistant", "message": {"role": "assistant", "usage": {"input_tokens": 5, "cache_read_input_tokens": 1000, "cache_creation_input_tokens": 200}}})
    check("the context size comes from the last assistant message's usage", hh.session_context_tokens(["{}", usage, json.dumps({"type": "user", "message": {"content": "x"}})]) == 1205 and hh.session_context_tokens(["{}"]) is None)
else:
    print("SKIP the context size comes from the last assistant message's usage (in-process: session_context_tokens; needs harness.py)")
print("swarm compact: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
