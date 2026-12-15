# /llm_harness/tests/desk_arm_test.py
"""Desk answer keys: a key typed in the first moment a script shows is not an answer to it, and the instant retry after a failed console run is offered only for programs that ask at the console, never after a harness refusal."""
import os, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-arm-home-")
sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402

RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-800:])


st = {"_armed_for": "1-abc", "_armed_at": 100.0}
check("a key half a second after the script shows is too soon", hh.desk_key_too_soon(st, 100.5))
check("a key after the arm delay counts", not hh.desk_key_too_soon(st, 100.0 + hh.DESK_ARM_S + 0.1))
check("with no script waiting nothing is held back", not hh.desk_key_too_soon({"_armed_for": None, "_armed_at": 100.0}, 100.1))
typing = dict(st, _prev_typed=109.8)
check("a y long after the script showed but right after another typed key is no answer (text typed for another window)", hh.desk_key_too_soon(typing, 110.0))
check("a y pressed on its own, after a pause, is an answer", not hh.desk_key_too_soon(dict(st, _prev_typed=100.0 + hh.DESK_ARM_S), 110.0))
check("a key while the tab's window is not in front is no answer", hh.desk_key_too_soon(dict(st, _front_at=None), 110.0))
check("a key just after the window came to the front is no answer", hh.desk_key_too_soon(dict(st, _front_at=109.5), 110.0))
check("a key once the window has been in front a while is an answer", not hh.desk_key_too_soon(dict(st, _front_at=105.0), 110.0))
it = {"id": "x-1"}
hh.desk_mark_answer(it, {"_armed_at": 100.0, "_prev_typed": 104.0}, 106.5)
check("an approval says how its key came", hh.desk_answer_label(it) == "the chat's script x-1, approved with y in its desk tab (the key came 6.5s after the script showed, 2.5s after the key before it)", hh.desk_answer_label(it))
check("an item with no record keeps the plain line", hh.desk_answer_label({"id": "x-2"}) == "the chat's script x-2, approved with y in its desk tab")
ssh = {"script": "@SESSION s | x\n@RUN_BLOCK\nssh pi@board sudo systemctl restart app\n@END_RUN_BLOCK\n"}
git = {"script": "@SESSION s | x\n@RUN_BLOCK\ngit switch -c feature/x\n@END_RUN_BLOCK\n"}
check("a failed ssh run gets the retry", hh.desk_retry_fits(ssh, ["-> exited with code 255"]))
check("a plain command gets no retry", not hh.desk_retry_fits(git, ["-> exited with code 1"]))
check("a harness refusal gets no retry, even for ssh", not hh.desk_retry_fits(ssh, ["  [REFUSED] git commands that change history"]))
print("desk arm: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
