# /llm_harness/tests/layered_rules_test.py
"""Layered rule engine test (README "Layered rules"): the README's debugging rule passes the checks; a reported word exit moves it; a retained layer stays visible below a deeper one; an exit already taken drops out; back returns to the layer last visited; first is a full reset; a report naming no visible exit moves nothing; a brief opens while one of its signals holds and closes once none does, as today's footer does; an exit fires once each time its condition becomes true, so two exits on one signal never loop; the first listed of two exits wins and a rule moves once; discard takes a rule out for the session; the checks catch an unknown signal, a destination that is no layer, next from the last layer, an unreachable layer and a deep layer with no way out, and accept tag:<official tag>."""
import importlib.util, os, sys

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[-1500:])


def main():
    spec = importlib.util.spec_from_file_location("hh_layers", HARNESS)
    hh = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(hh)
    except (ImportError, FileNotFoundError):
        print("SKIP layered_rules (in-process; the Rust test suite_ports::layered_rules has these checks)")
        sys.exit(0)
    W = lambda w, go: {"when": {"words": w}, "go": go}
    S = lambda k, sigs, go: {"when": {k: sigs}, "go": go}
    debug = {"id": "debug", "layers": [
        {"id": "brief", "text": "fix directly", "exits": [W("same bug survives 2 fixes", "next")]},
        {"id": "ledger", "text": "keep a ledger", "retain": True, "exits": [W("test passes but the system fails", "next")]},
        {"id": "clash", "text": "bring features in", "exits": [W("the test was wrong", "back")]}],
        "exits": [W("the fix works", "first")]}
    check("the README's debugging rule passes the checks", hh.layer_rule_check(debug) == [], hh.layer_rule_check(debug))
    pos = hh.layer_pos_new(debug)
    t, w = hh.layer_view(debug, pos)
    check("at the start the AI sees the brief and two exits it can report", t == ["fix directly"] and [x["when"]["words"] for x in w] == ["same bug survives 2 fixes", "the fix works"], (t, w))
    pos, f = hh.layer_step(debug, pos, report=1)
    t, w = hh.layer_view(debug, pos)
    check("a reported exit moves it to the next layer, which replaces the brief", pos["at"] == "ledger" and t == ["keep a ledger"] and f["go"] == "next", (pos, t))
    pos, _ = hh.layer_step(debug, pos, report=1)
    t, w = hh.layer_view(debug, pos)
    check("a retained layer stays visible below the deeper one, and the exit already taken drops out", pos["at"] == "clash" and t == ["keep a ledger", "bring features in"] and [x["when"]["words"] for x in w] == ["the test was wrong", "the fix works"], (t, w))
    pos, _ = hh.layer_step(debug, pos, report=1)
    check("back returns to the layer last visited", pos["at"] == "ledger" and pos["path"] == ["brief", "ledger"], pos)
    pos, _ = hh.layer_step(debug, pos, report=2)
    check("first is a full reset", pos["at"] == "brief" and pos["path"] == ["brief"] and hh.layer_view(debug, pos)[0] == ["fix directly"], pos)
    p2, f = hh.layer_step(debug, pos, report=9)
    check("a report that names no visible exit moves nothing", p2["at"] == "brief" and f is None, p2)
    col = {"id": "c", "layers": [{"id": "brief", "text": "short", "exits": [S("any", ["failed-code", "ledger"], "next")]}, {"id": "full", "text": "long", "exits": [S("none", ["failed-code", "ledger"], "first")]}]}
    pos, seq = hh.layer_pos_new(col), []
    for now in ([], ["failed-code"], ["failed-code"], ["ledger"], [], []):
        pos, _ = hh.layer_step(col, pos, now)
        seq.append(pos["at"])
    check("a brief opens while one of its signals holds and closes once none does, as today's footer does", seq == ["brief", "full", "full", "full", "brief", "brief"], seq)
    stuck = dict(hh.layer_pos_new(col), at="full", path=["brief", "full"])
    check("a rule found open with no signal record closes when none of its signals holds", hh.layer_step(col, stuck, [])[0]["at"] == "brief")
    loop = {"id": "l", "layers": [{"id": "a", "text": "A", "exits": [S("any", ["dirty"], "next")]}, {"id": "b", "text": "B", "exits": [S("any", ["dirty"], "first")]}]}
    pos, seq = hh.layer_pos_new(loop), []
    for now in (["dirty"], ["dirty"], ["dirty"], [], ["dirty"]):
        pos, _ = hh.layer_step(loop, pos, now)
        seq.append(pos["at"])
    check("an exit fires once each time its condition becomes true, so two exits on one signal never loop", seq == ["b", "b", "b", "b", "a"], seq)
    two = {"id": "t", "layers": [{"id": "a", "text": "", "exits": [S("any", ["failed"], "x"), S("any", ["dirty"], "y")]}, {"id": "x", "text": "X", "exits": [S("none", ["failed"], "first")]}, {"id": "y", "text": "Y", "exits": [S("none", ["dirty"], "first")]}]}
    pos, f = hh.layer_step(two, None, ["failed", "dirty"])
    check("when two exits become true together, the first listed wins and the rule moves once", hh.layer_rule_check(two) == [] and pos["at"] == "x", (hh.layer_rule_check(two), pos))
    dis = {"id": "d", "layers": [{"id": "intro", "text": "hello", "exits": [W("the project is set up", "discard")]}]}
    pos, _ = hh.layer_step(dis, None, report=1)
    pos2, _ = hh.layer_step(dis, pos, ["failed"])
    check("discard takes the rule out for the session: it shows nothing and moves no more", pos["off"] and hh.layer_view(dis, pos2) == ([], []), pos2)
    p1 = hh.layer_rule_check({"id": "b1", "layers": [{"id": "a", "text": "", "exits": [S("any", ["level_is_hard"], "first"), W("x", "nowhere")]}]})
    check("checks: a signal the code never sends and a destination that is no layer", any("level_is_hard" in p for p in p1) and any("nowhere" in p for p in p1), p1)
    p2 = hh.layer_rule_check({"id": "b2", "layers": [{"id": "a", "text": "A", "exits": [W("go", "next")]}]})
    p3 = hh.layer_rule_check({"id": "b3", "layers": [{"id": "a", "text": "A"}, {"id": "b", "text": "B"}]})
    p4 = hh.layer_rule_check({"id": "b4", "layers": [{"id": "a", "text": "A", "exits": [W("go", "next")]}, {"id": "b", "text": "B"}]})
    check("checks: next from the last layer, a layer nothing reaches, a deep layer with no way out", any("goes nowhere" in p for p in p2) and any("cannot be reached" in p for p in p3) and any("no way back out" in p for p in p4), (p2, p3, p4))
    check("a tag of the official list is a signal a rule may wait for", hh.layer_rule_check({"id": "g", "layers": [{"id": "a", "text": "", "exits": [S("any", ["tag:python"], "next")]}, {"id": "b", "text": "B", "exits": [S("none", ["tag:python"], "first")]}]}) == [])
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
