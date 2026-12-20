# /llm_harness.swarm-readme-intro-integrate/tests/review_recommend_test.py
"""The chat's recommended review answer: '@DESK --recommend <k|c|p|d> | <why>' is parsed, kept for one checkpoint branch only, and shown by --trust review."""
import os, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-recommend-home-")
sys.path.insert(0, os.path.dirname(HARNESS))
try:
    import harness as hh  # noqa: E402
except ImportError:
    print("SKIP review recommend (in-process; the Rust test suite_ports::review_recommend has these checks)")
    sys.exit(0)

RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-800:])


check("a key and its reason are parsed", hh.parse_recommend("--recommend c | feature work; do not push yet") == ("c", "feature work; do not push yet"))
check("a reason is optional", hh.parse_recommend("--recommend K") == ("k", ""))
check("a key the review does not take is refused", hh.parse_recommend("--recommend r 2 | x") is None and hh.parse_recommend("--recommend") is None)
hh.save_recommendation("proj", "trust/s-1", "c", "keep it on the feature branch", "s")
rec = hh.review_recommendation("proj", "trust/s-1")
check("the recommendation shows for its own checkpoint", rec and rec["key"] == "c" and rec["why"] == "keep it on the feature branch", rec)
check("a later checkpoint does not inherit it", hh.review_recommendation("proj", "trust/s-2") is None)
check("another project does not see it", hh.review_recommendation("other", "trust/s-1") is None)
item = {"id": "9-rev", "argv": ["--trust", "review"]}
check("with no recommendation the bar names only the keys", hh.desk_review_hint(item) == "k, c, p or d answers it here, y opens the whole review")
hh.DESK_REC["9-rev"] = ("c", "keep it on the branch")
check("the bar names the recommended key", hh.desk_review_hint(item).endswith("| THE CHAT RECOMMENDS c"), hh.desk_review_hint(item))
print("review recommend: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
