# /llm_harness.swarm-readme-intro-integrate/tests/case_index_test.py
"""Situational rules as cases: the footer's [L1-Cases] line names each top-level case by its trigger, @HELP CASE <name> prints one case with the triggers of its sub-cases (expansion in stages), @HELP CASE lists them, and an unknown name says so; the rare session situations live in the coordination case, not in [L1-Sessions]."""
import importlib.util, os, subprocess, sys, tempfile

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO, "harness.py")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    " + repr(out)[-900:])


def run(ws, body):
    script = "@SESSION cases | test cases\n@WORKSPACE %s\n%s\n" % (ws, body)
    p = subprocess.run([sys.executable, HARNESS], input=script, text=True, capture_output=True, encoding="utf-8")
    return p.stdout + p.stderr


def main():
    spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
    h = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(h)
    except ImportError:
        print("SKIP the case parse checks (in-process; the Rust test suite_ports::case_index_parse has them)")
        h = None
    text = "- **L1 Case - `[a]` (top) when x happens:** `do A`\n- **L1 Case - `[a-more]` (a) when y follows:** `do B`\n- **L1 Case - `[c]` (top) when z:** `do C`\n"
    cases = h.l1_cases(text) if h is not None else []
    if h is not None: check("case lines parse into name, parent, trigger and body", cases == [("a", "top", "x happens", "do A"), ("a-more", "a", "y follows", "do B"), ("c", "top", "z", "do C")], cases)
    idx = h.case_index(cases) if h is not None else ""
    if h is not None: check("the index names top-level cases only", "a: x happens" in idx and "c: z" in idx and "a-more" not in idx, idx)
    with tempfile.TemporaryDirectory() as ws:
        out = run(ws, "@LIST_DIR /")
        check("the footer carries built-in cases in [L1-Layered] (no legacy [L1-Cases])", "[L1-Layered]" in out and "[L1-Cases]" not in out and "@RULE_GO" in out and "case/advisor: 1) the user says" in out and "task-stage:" in out and "about to call a task" in out, out[-3500:])
        out = run(ws, "@RULE_GO case/done 1 | wrapping up")
        check("@RULE_GO case/done 1 opens the done case with its body and fold-back exit", "[RULE MOVED] case/done: from layer trigger to layer open" in out and "[case/done] (layer open" in out and "@PLAYBOOK review" in out and "the situation is handled" in out, out[-3500:])
        out = run(ws, "@RULE_GO case/done 1 | review complete")
        check("@RULE_GO case/done 1 folds it back to trigger once handled", "[RULE MOVED] case/done: from layer open to layer trigger" in out and "[case/done] (layer open" not in out, out[-3000:])
        out = run(ws, "@RULE_GO case/advisor 1 | UI looks wrong")
        check("@RULE_GO case/advisor 1 opens advisor and exposes its advisor-start sub-case", "[case/advisor] (layer open" in out and "claimed a BA or advisor session" in out, out[-3500:])
        out = run(ws, "@RULE_GO case/advisor 1 | claimed BA session")
        check("@RULE_GO advances into the sub-case while retaining the parent layer", "[RULE MOVED] case/advisor: from layer open to layer advisor-start" in out and "@ROLE ba on" in out and "this part is handled" in out, out[-3500:])
        out = run(ws, "@HELP CASE advisor")
        check("@HELP CASE advisor prints the case and its sub-case triggers", "=== CASE advisor: when" in out and "@SPLIT ui-ba as ba" in out and "sub-cases" in out and "advisor-start:" in out, out[:2500])
        out = run(ws, "@HELP CASE advisor-start")
        check("a sub-case expands the same way", "=== CASE advisor-start: when" in out and "@ROLE advisor" in out, out[:2500])
        out = run(ws, "@HELP CASE coordination")
        check("the rare session situations moved out of [L1-Sessions] into the coordination case, with borrow and peer as sub-cases", "=== CASE coordination: when" in out and "UNSETTLED CLASH" in out and "@DELEGATE" in out and "coordination-borrow:" in out and "coordination-peer:" in out, out[:2500])
        out = run(ws, "@HELP CASE plan")
        check("the planning triggers moved out of [L1-Notes] into the plan case", "=== CASE plan: when" in out and "plan-project" in out and "plan-first" in out, out[:2500])
        out = run(ws, "@HELP L1-Notes")
        check("[L1-Notes] no longer carries the planning triggers", "@NOTE_ADD" in out and "plan-project" not in out, out[:3000])
        out = run(ws, "@HELP L1-Sessions")
        check("[L1-Sessions] keeps the everyday rules and no longer carries @BORROW or @PEER", "@SCOPE <aim>" in out and "@SCOPE_REQUEST" in out and "@BORROW <session>" not in out and "@PEER <alias>" not in out, out[:3000])
        out = run(ws, "@HELP CASE")
        check("@HELP CASE alone lists the top-level cases", "=== CASES ===" in out and "knowledge:" in out, out[:2500])
        out = run(ws, "@HELP CASE nope")
        check("an unknown case names the cases there are", "no such case" in out and "advisor" in out, out[:2500])
    print("case index: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
