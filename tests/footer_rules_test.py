# /llm_harness/tests/footer_rules_test.py
"""One signal table decides every condition: each registered signal has a check, every footer rule names registered signals, brief_reason gives the first signal that holds in table order, a footer rule prints only while its signal holds and stays quiet when its wording returns nothing, and notes can name the new trust signals. Runs against the given harness, loaded as a module."""
import contextlib, importlib.util, io, os, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "harness.py")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def printed(m, *rids):
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        m.footer_rules_print(*rids)
    return buf.getvalue()


def main():
    os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-footrules-home-")
    try:
        spec = importlib.util.spec_from_file_location("lh_footer_rules", HARNESS)
        m = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(m)
    except (ImportError, FileNotFoundError):
        print("SKIP footer rules (in-process; the Rust test suite_ports_sessions::footer_rules_suite has these checks)")
        sys.exit(0)
    check("every signal has a check and a meaning", set(m.SIGNAL_CHECKS) == set(m.LAYER_SIGNALS) and all(m.LAYER_SIGNALS.values()), sorted(set(m.SIGNAL_CHECKS) ^ set(m.LAYER_SIGNALS)))
    bad = [(rid, s) for rid, (sigs, _) in m.FOOTER_RULES.items() for s in sigs if s not in m.LAYER_SIGNALS]
    check("every footer rule names registered signals", m.FOOTER_RULES and not bad, bad)
    check("the old split checks are gone", not hasattr(m, "rule_signal") and not hasattr(m, "trust_line") and not hasattr(m, "install_stale_line"))
    nogroup = [n for n in m.LAYER_SIGNALS if m.SIGNAL_GROUP.get(n) not in m.SIGNAL_SECTIONS or not m.SIGNAL_SECTIONS[m.SIGNAL_GROUP[n]]]
    check("every signal sits in a described group", not nogroup, nogroup)
    badname = [n for n, fn in m.SIGNAL_CHECKS.items() if fn.__name__ != "_sig_" + n.replace("-", "_")]
    check("every check is named _sig_<signal name>, so a name greps to its code", not badname, badname)
    badfoot = [t for t, (_, fn) in m.FOOTER_RULES.items() if not fn.__name__.startswith("_foot_")]
    check("every footer rule's wording is a _foot_ function", not badfoot, badfoot)
    import inspect
    # Comment (workaround): a wording that takes no reason raises TypeError, and the knowledge lines' caller swallows errors, so the lines vanished with no trace (2026-12-12); the signature is checked here instead
    noarg = [t for t, (_, fn) in m.FOOTER_RULES.items() if len(inspect.signature(fn).parameters) != 1]
    check("every footer rule's wording takes the reason, its one argument", not noarg, noarg)
    spec = importlib.util.spec_from_file_location("signal_map", os.path.join(os.path.dirname(os.path.abspath(__file__)), "signal_map.py"))
    sm = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(sm)
    mapped = [n for _, _, rows in sm.signal_map(m) for n, _, _, _ in rows]
    used = set(s for sigs, _ in m.FOOTER_RULES.values() for s in sigs)
    check("the signal map lists every signal once, and every footer rule under its signals", sorted(mapped) == sorted(m.LAYER_SIGNALS) and used <= set(mapped), sorted(set(m.LAYER_SIGNALS) ^ set(mapped)))
    state = {"a": "", "b": ""}
    m.signal("test-a", "test signal a")(lambda: state["a"])
    m.signal("test-b", "test signal b")(lambda: state["b"])
    check("no signal holding gives no reason", m.brief_reason(["test-b", "test-a"]) == "")
    state["b"] = "b holds"
    check("one holding gives its reason", m.brief_reason(["test-a", "test-b"]) == "b holds")
    state["a"] = "a holds"
    check("the first in table order wins, whatever order the rule lists them", m.brief_reason(["test-b", "test-a"]) == "a holds")
    state["a"], state["b"] = "", ""
    quiet = {"on": True}
    m.footer_rule("TEST LINE", "test-a", "test-b")(lambda why: ("TEST LINE: shown because " + why) if quiet["on"] else "")
    check("a footer rule prints nothing while none of its signals holds", printed(m, "TEST LINE") == "")
    state["b"] = "b holds"
    out = printed(m, "TEST LINE")
    check("it prints once one holds, with that reason", out.strip() == "=== TEST LINE: shown because b holds ===", out)
    quiet["on"] = False
    check("its wording may still keep it quiet", printed(m, "TEST LINE") == "")
    m.footer_rule("TEST LIST", "test-b")(lambda why: ["TEST LIST (newest first)", "  one: item", "TEST LIST second line"])
    out = printed(m, "TEST LIST")
    check("a rule may word several lines, a two-space line printed as a list item", out == "=== TEST LIST (newest first) ===\n  one: item\n=== TEST LIST second line ===\n", out)
    check("the session list's lines are footer rules", all(k in m.FOOTER_RULES for k in ("THIS SESSION", "WAITING ON", "WAITING ON YOU", "DEADLOCK", "INHERITED", "DELEGATED", "LENT", "BORROWING", "MILESTONES", "OTHER SESSIONS")))
    check("notes and rules can name the trust signals", all(m.layer_signal_known(s) for s in ("trusted", "untrusted", "checkpoint", "trust-elsewhere", "install-stale")))
    r = m.note_rule({"id": "N9", "text": "(when: untrusted) ASK for trust before editing"})
    check("a note on a trust signal takes it as known", r["signals"] == ["untrusted"] and not r["unknown"], r)
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
