# /llm_harness/tests/brief_size_test.py
"""Outputs under the host's limit: a run whose output would pass OUTPUT_BUDGET moves its once-per-chat sections (syntax card, workflow) to a spool, keeping its results and the rules footer; later runs carry the spool's next part before their footer while there is room, in whole lines, until it is empty."""
import os, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-brief-home-")
sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402

RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-800:])


B = 6000
head = "=== llm_harness v3 | EXECUTING ===\n=== RUN: ls ===\n  a.py\n"
card = "=== SYNTAX CARD (shown once) ===\n" + "".join("card line %d\n" % i for i in range(300))
work = "\n=== WORKFLOW AND RULES (once) ===\n" + "".join("workflow line %d\n" % i for i in range(400))
foot = "=== THIS SESSION: s ===\n=== L1 CONTRACT (standing rules; apply, never echo) ===\n[L1-Core] the rules\n"
small = head + foot
shown, spool = hh.page_output(small, "", B)
check("a small output is shown as it is, with nothing spooled", shown == small and spool == "")
big = head + card + work + foot
shown, spool = hh.page_output(big, "", B)
check("a big first output stays under the budget", len(shown) <= B, len(shown))
check("its results and its rules footer are kept", "a.py" in shown and shown.rstrip().endswith("[L1-Core] the rules"), shown[-300:])
check("the card and the workflow wait in the spool, with a note where they were", "card line 299" in spool and "workflow line 399" in spool and "BRIEF HELD BACK" in shown and "card line 299" not in shown, shown[:400])
parts, s = 0, spool
while s and parts < 50:
    shown, s2 = hh.page_output(small, s, B)
    ok = len(shown) <= B and shown.index("BRIEF, CONTINUED") < shown.index("=== THIS SESSION") and len(s2) < len(s)
    if not ok:
        break
    s, parts = s2, parts + 1
check("later runs carry the rest in parts before their footer, each under the budget, until it is empty", not s and parts > 1, (parts, len(s)))
_, s3 = hh.page_output(small, "line one\nline two\n", B)
check("the last part says so", "this is its last part" in hh.page_output(small, "x\n", B)[0] and s3 == "")
over = head + "".join("result %d\n" % i for i in range(2000)) + foot
shown, spool = hh.page_output(over, "", B)
check("an output big for its own results is left whole, nothing spooled", shown == over and spool == "")
check("a run with too little room leaves the spool for later", hh.page_output(over, "waiting\n", B) == (over, "waiting\n"))
import io, time
hh.host_session_id = lambda: "tee-test"
out = io.StringIO()
tee = hh.OutputTee(out)
tee.hold(limit=60)
tee.write(head + card + work)
tee.write(foot)
check("held output is not written before the run ends", out.getvalue() == "")
tee.release()
check("at the end it is written once, paged, under the budget", 0 < len(out.getvalue()) <= hh.OUTPUT_BUDGET and "BRIEF HELD BACK" not in out.getvalue() or len(head + card + work + foot) <= hh.OUTPUT_BUDGET, len(out.getvalue()))
out2 = io.StringIO()
tee2 = hh.OutputTee(out2)
tee2.hold(limit=0.2)
tee2.write(head + card)
time.sleep(0.6)
tee2.write("late line\n")
v = out2.getvalue()
check("a long run spills: its once-per-chat sections spooled, the rest written, later lines streamed", "a.py" in v and "card line 5" not in v and "BRIEF HELD BACK" in v and v.endswith("late line\n"), v[:300])
check("the spill left the card in the spool for the next runs", "card line 5" in (hh.load_json(hh.spool_path(), {}) or {}).get("text", ""))
print("brief size: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
