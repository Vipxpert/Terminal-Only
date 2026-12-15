# /llm_harness/tests/desk_front_test.py
"""The desk takes a key while its tab's window is in front: the handle it found before, or a window in front whose title names its session (the handle had gone stale), which it then keeps; another chat's window is not its own."""
import os, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import harness as hh  # noqa: E402

RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[:500])


st = {"_hwnd": 100, "_hwnd_titled": True}
check("the handle found before is in front", hh.desk_front_is_mine(100, "", "msg-visibility", st))
check("a stale handle: the window in front named for this chat is taken as its own", hh.desk_front_is_mine(200, "chat msg-visibility", "msg-visibility", st) and st["_hwnd"] == 200)
check("another chat's window in front is not this tab's", not hh.desk_front_is_mine(300, "chat readme-roles", "msg-visibility", st) and st["_hwnd"] == 200)
check("no window in front is not this tab's", not hh.desk_front_is_mine(0, "", "msg-visibility", st))
print("desk front: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
