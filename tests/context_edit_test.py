# /llm_harness/tests/context_edit_test.py
"""Transcript surgery for the context edit experiment (experiments/context_edit_probe.py), offline: cutting an exchange takes its prompt, the AI's turns and tool results up to the next typed prompt, joins the parent chain over the gap, rewrites the session id, and leaves other exchanges and entries without a uuid alone."""
import importlib.util, json, os, sys

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
spec = importlib.util.spec_from_file_location("probe", os.path.join(os.path.dirname(HARNESS), "experiments", "context_edit_probe.py"))
probe = importlib.util.module_from_spec(spec)
spec.loader.exec_module(probe)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-800:])


def e(uuid, parent, typ, content):
    return json.dumps({"uuid": uuid, "parentUuid": parent, "type": typ, "sessionId": "old", "message": {"role": typ, "content": content}})


lines = [
    json.dumps({"type": "summary", "summary": "x"}),
    e("u1", None, "user", "Remember this secret word: apple."),
    e("a1", "u1", "assistant", [{"type": "tool_use", "id": "t1", "name": "Bash", "input": {}}]),
    e("r1", "a1", "user", [{"type": "tool_result", "tool_use_id": "t1", "content": "ok"}]),
    e("a2", "r1", "assistant", [{"type": "text", "text": "OK, apple."}]),
    e("u2", "a2", "user", [{"type": "text", "text": "Also remember: blue."}]),
    e("a3", "u2", "assistant", [{"type": "text", "text": "OK"}]),
]
kept, cut = probe.drop_exchanges(lines, "APPLE", "new")
got = [json.loads(l) for l in kept]
ids = [g.get("uuid") for g in got]
check("the whole apple exchange is cut, tool call and result included", cut == 4 and ids == [None, "u2", "a3"], (cut, ids))
check("the parent chain is joined over the gap", got[1]["parentUuid"] is None and got[2]["parentUuid"] == "u2", got)
check("every session id is rewritten and no apple is left", all(g.get("sessionId", "new") == "new" for g in got) and "apple" not in "\n".join(kept).lower(), kept)
check("a match in no prompt cuts nothing", probe.drop_exchanges(lines, "pear")[1] == 0)
kept, n = probe.rewrite_prompt(lines, "apple", "Remember: pear.", "new")
got = [json.loads(l) for l in kept]
check("a rewrite replaces only the matching prompt's text, keeping every entry and the chain", n == 1 and [g.get("uuid") for g in got] == [None, "u1", "a1", "r1", "a2", "u2", "a3"] and got[1]["message"]["content"] == "Remember: pear." and got[5]["parentUuid"] == "a2", got[:2])
check("a rewritten copy has no apple and its own session id", "apple" not in "\n".join(kept).lower().replace("ok, apple", "") and got[1]["sessionId"] == "new", kept)
rules = "=== RULES v1 ===\n- caps\n=== END RULES ===\n"
slines = [
    e("u1", None, "user", rules + "Remember apple."),
    e("a1", "u1", "assistant", [{"type": "text", "text": "OK"}]),
    e("r1", "a1", "user", [{"type": "tool_result", "tool_use_id": "t1", "content": "output\n" + rules}]),
    e("u2", "r1", "user", [{"type": "text", "text": rules + "Remember blue."}]),
]
kept, n = probe.strip_blocks(slines, probe.RULES_RE, "new")
got = [json.loads(l) for l in kept]
check("rule blocks are stripped from prompts and tool results, the rest kept", n == 3 and "RULES" not in "\n".join(kept) and got[0]["message"]["content"] == "Remember apple." and got[2]["message"]["content"][0]["content"] == "output\n" and got[3]["message"]["content"][0]["text"] == "Remember blue.", kept)
check("a strip keeps every entry, the chain and gives the copy its id", [g["uuid"] for g in got] == ["u1", "a1", "r1", "u2"] and got[3]["parentUuid"] == "r1" and all(g["sessionId"] == "new" for g in got), got)
print("context edit: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
