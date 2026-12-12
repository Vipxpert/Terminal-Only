# /llm_harness/tests/case_index_test.py
"""Situational rules as cases: the footer's [L1-Cases] line names each top-level case by its trigger, @HELP CASE <name> prints one case with the triggers of its sub-cases (expansion in stages), @HELP CASE lists them, and an unknown name says so; the rare session situations live in the coordination case, not in [L1-Sessions]."""
import importlib.util, os, subprocess, sys, tempfile

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.join(REPO, "harness.py")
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
    spec.loader.exec_module(h)
    text = "- **L1 Case - `[a]` (top) when x happens:** `do A`\n- **L1 Case - `[a-more]` (a) when y follows:** `do B`\n- **L1 Case - `[c]` (top) when z:** `do C`\n"
    cases = h.l1_cases(text)
    check("case lines parse into name, parent, trigger and body", cases == [("a", "top", "x happens", "do A"), ("a-more", "a", "y follows", "do B"), ("c", "top", "z", "do C")], cases)
    idx = h.case_index(cases)
    check("the index names top-level cases only", "a: x happens" in idx and "c: z" in idx and "a-more" not in idx, idx)
    with tempfile.TemporaryDirectory() as ws:
        out = run(ws, "@LIST_DIR /")
        check("the footer carries the [L1-Cases] index with the real cases", "[L1-Cases]" in out and "advisor: when the user says" not in out and "advisor: the user says" in out and "handover:" in out and "done:" in out, out[-3000:])
        out = run(ws, "@HELP CASE advisor")
        check("@HELP CASE advisor prints the case and its sub-case triggers", "=== CASE advisor: when" in out and "@SPLIT advisor" in out and "sub-cases" in out and "advisor-start:" in out, out[:2500])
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
