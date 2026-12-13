# /llm_harness/tests/brief_size_test.py
"""Outputs under the host's limit: a run whose output would pass OUTPUT_BUDGET moves its once-per-chat sections (syntax card, workflow) to a spool, keeping its results and the rules footer; later runs carry the spool's next part before their footer while there is room, in whole lines, until it is empty."""
import os, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-brief-home-")
os.environ["LLM_HARNESS_EXPERIMENTAL_CONTEXT"] = "1"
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
check("a long run spills: its once-per-chat sections spooled, the rest written, and later lines held again", "a.py" in v and "card line 5" not in v and "BRIEF HELD BACK" in v and "late line" not in v, v[:300])
tee2.release()
v = out2.getvalue()
check("the lines held after a spill are written at the end, once", v.endswith("late line\n") and v.count("late line") == 1 and v.count("a.py") == 1, v[-300:])
check("the spill left the card in the spool for the next runs", "card line 5" in (hh.load_json(hh.spool_path(), {}) or {}).get("text", ""))
_, sp1 = hh.page_output(big, "", B)
_, sp2 = hh.page_output(big, sp1, B)
check("a second handshake does not spool the brief twice", sp2 == sp1, (len(sp1), len(sp2)))
check("no part rides on an output without a run's footer (a hook command)", hh.page_output("AGENT TURN 2 starts\n", sp1, B) == ("AGENT TURN 2 starts\n", sp1))
import contextlib
hh.host_session_id = lambda: "more-test"
res = "=== RUN: big ===\n" + "".join("result line %05d %s\n" % (i, "x" * 60) for i in range(600))
whole = "hdr\n" + res
shown, more = hh.cut_results(whole + foot)
check("results past the budget are cut at a line, the footer kept whole", len(shown) <= hh.OUTPUT_BUDGET and shown.endswith(foot) and "=== OUTPUT CUT" in shown and more and more.startswith("result line"), len(shown))
check("nothing is lost: the part shown and the part saved make the whole results", shown.split("=== OUTPUT CUT")[0] + more == whole)
check("an output under the budget is not cut", hh.cut_results(head + foot) == (head + foot, None))
check("an output with no footer is not cut", hh.cut_results(res * 2)[1] is None)
hh.save_json(hh.spool_path(), {"text": "BRIEF-REST", "more": more})
got, rounds = "", 0
while rounds < 20:
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        hh.print_more()
    out = buf.getvalue()
    if "nothing waits" in out:
        break
    got += out.split(" ===\n", 1)[1]
    rounds += 1
    if "this is the last part" in out:
        break
check("@MORE gives the saved results back in parts, each under its size, until the last", rounds > 1 and got.replace("\n", "") == more.replace("\n", ""), (rounds, len(got), len(more)))
check("@MORE leaves the brief's spool as it was", (hh.load_json(hh.spool_path(), {}) or {}).get("text") == "BRIEF-REST")
out3 = io.StringIO()
tee3 = hh.OutputTee(out3)
tee3.hold(limit=60)
tee3.write(whole)
tee3.write(foot)
tee3.release()
v3 = out3.getvalue()
check("a held run with too much output arrives cut, under the budget, footer whole, the rest saved", len(v3) <= hh.OUTPUT_BUDGET and v3.endswith(foot) and (hh.load_json(hh.spool_path(), {}) or {}).get("more", "").startswith("result line"), len(v3))
print("brief size: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
