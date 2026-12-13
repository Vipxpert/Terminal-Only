# /llm_harness/tests/swarm_compact_test.py
"""The swarm compactor: before a claude-code worker is woken, its old standing-rule prints are cut out of a copy of its session, when enough piled up or the cache is cold; the copy gets its own id, the original stays, the AI's turns stay whole, and the worker's trust follows it."""
import json, os, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-compact-home-")
os.environ["CLAUDE_CONFIG_DIR"] = tempfile.mkdtemp(prefix="harness-compact-claude-")
os.environ["LLM_HARNESS_SESSION_SURGERY"] = "on"
sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402

RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-800:])


RULES = "=== L1 CONTRACT (standing rules; apply, never echo) ===\n[L1-Core] rule one\n[L1-Debug] rule two\n"
OUT = "=== RUN: ls ===\n  a.py\n" + RULES + "=== UNFINISHED WORK ===\n  none\n"


def e(uid, parent, typ, content):
    return json.dumps({"uuid": uid, "parentUuid": parent, "type": typ, "sessionId": "old", "message": {"role": "user" if typ == "user" else "assistant", "content": content}})


lines = [e("u1", None, "user", "Do the task."),
         e("a1", "u1", "assistant", [{"type": "text", "text": "I quote [L1-Core] rule one here"}, {"type": "tool_use", "id": "t1", "name": "PowerShell", "input": {}}]),
         e("r1", "a1", "user", [{"type": "tool_result", "tool_use_id": "t1", "content": OUT}]),
         e("a2", "r1", "assistant", [{"type": "tool_use", "id": "t2", "name": "PowerShell", "input": {}}]),
         e("r2", "a2", "user", [{"type": "tool_result", "tool_use_id": "t2", "content": [{"type": "text", "text": OUT}]}])]
proj = os.path.join(os.environ["CLAUDE_CONFIG_DIR"], "projects", "E--work")
os.makedirs(proj)
src = os.path.join(proj, "old.jsonl")
with open(src, "w", encoding="utf-8") as f:
    f.write("\n".join(lines) + "\n")

check("the session file is found by its id", hh.claude_session_file("old") == src, hh.claude_session_file("old"))
w = {"host": "claude-code"}
sid, note = hh.swarm_compact(w, "old")
check("a small, fresh history is left alone (not worth a reprocess yet)", sid == "old" and note is None, (sid, note))
sid, note = hh.swarm_compact(w, "old", now=os.path.getmtime(src) + hh.COMPACT_COLD_S + 1)
dst = os.path.join(proj, sid + ".jsonl")
got = [json.loads(l) for l in open(dst, encoding="utf-8").read().splitlines()] if os.path.isfile(dst) else []
text = json.dumps(got)
check("a cold cache compacts: a copy with its own id", sid != "old" and got and all(g["sessionId"] == sid for g in got), (sid, note))
check("both rule prints are cut, the rest of each output kept", text.count("[L1-Debug]") == 0 and text.count("a.py") == 2 and text.count("UNFINISHED WORK") == 2 and text.count("compactor") == 2, text[:600])
check("the AI's own turn is left whole", got and got[1]["message"]["content"][0]["text"] == "I quote [L1-Core] rule one here", got[1] if got else None)
check("the original stays untouched", open(src, encoding="utf-8").read().count("[L1-Debug]") == 2)
check("the worker remembers the compaction", w.get("compactions") and w["compactions"][-1]["from"] == "old" and w["compactions"][-1]["blocks"] == 2, w)
hh.COMPACT_MIN_CHARS = 10
sid2, _ = hh.swarm_compact({"host": "claude-code"}, "old")
check("enough cut compacts even while the cache is warm", sid2 != "old")
check("another host is never compacted", hh.swarm_compact({"host": "codex"}, "old") == ("old", None))
os.environ["LLM_HARNESS_SESSION_SURGERY"] = "off"
check("with session surgery off, no worker is compacted", hh.swarm_compact({"host": "claude-code"}, "old", now=__import__("time").time() + 10 ** 6) == ("old", None))
os.environ["LLM_HARNESS_SESSION_SURGERY"] = "shadow"
before = set(os.listdir(proj))
log_before = len(open(hh.session_surgery_log_path(), encoding="utf-8").read().splitlines())
sid_s, note_s = hh.swarm_compact({"host": "claude-code"}, "old", now=__import__("time").time() + 10 ** 6, name="w-shadow")
check("in shadow the original is resumed, with a note of what would be cut", sid_s == "old" and note_s and note_s.startswith("shadow: a compaction would cut 2"), note_s)
check("in shadow no copy is written", set(os.listdir(proj)) == before, sorted(set(os.listdir(proj)) - before))
recs = [json.loads(l) for l in open(hh.session_surgery_log_path(), encoding="utf-8").read().splitlines()]
check("every measured wake is logged: worker, mode, prints and characters cut, history size, whether it would pay", len(recs) == log_before + 1 and recs[-1]["worker"] == "w-shadow" and recs[-1]["mode"] == "shadow" and recs[-1]["blocks"] == 2 and recs[-1]["chars"] > 0 and recs[-1]["history_chars"] > recs[-1]["chars"] and recs[-1]["worth"] and not recs[-1]["done"], recs[-1])
rep = hh.session_surgery_report()
check("the report sums the log up", "worker wake(s)" in rep and "1 in shadow" in rep and "shadow worker w-shadow: 2 print(s)" in rep and "would have paid on" in rep, rep)
usage = json.dumps({"type": "assistant", "message": {"role": "assistant", "usage": {"input_tokens": 5, "cache_read_input_tokens": 1000, "cache_creation_input_tokens": 200}}})
check("the context size comes from the last assistant message's usage", hh.session_context_tokens(["{}", usage, json.dumps({"type": "user", "message": {"content": "x"}})]) == 1205 and hh.session_context_tokens(["{}"]) is None)
os.environ.pop("LLM_HARNESS_SESSION_SURGERY")
check("shadow is the default", hh.session_surgery() == "shadow")
os.environ["LLM_HARNESS_SESSION_SURGERY"] = "on"
check("a session with no file is left alone", hh.swarm_compact({"host": "claude-code"}, "missing") == ("missing", None))

wt = tempfile.mkdtemp(prefix="harness-compact-wt-")
key = os.path.normcase(os.path.realpath(wt))
hh.save_trust(key, {"session": "w1", "host_session_id": "old"})
os.chdir(wt)
hh.save_json(hh.sessions_path(), {"w1": {"host_session_id": "old", "l1_anchor": "x"}})
hh.swarm_compact_move("w1", {"worktree": wt}, "old", sid)
check("the worker's trust follows it to the copy", (hh.load_json(hh.trust_path(), {}).get(key) or {}).get("host_session_id") == sid)
reg = hh.load_json(hh.sessions_path(), {})
check("the worker's session forgets its rules anchor, so the rules print in full", "l1_anchor" not in reg["w1"] and reg["w1"]["host_session_id"] == sid and "COMPACTED" in reg["w1"]["compacted_reason"], reg)
print("swarm compact: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
