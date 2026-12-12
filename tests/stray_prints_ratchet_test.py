# /llm_harness/tests/stray_prints_ratchet_test.py
"""Ratchet on hand-written conditional footer lines (tests/stray_prints_scan.py): no '=== ... ===' line may be printed under an if or after a guarded return; it belongs in the signal table as a footer_rule, or, when it is no footer line (a directive's output, a one-time event), in the scan's EXEMPT lists with its reason. Advice printed beside an event ('-> ...' after a refusal or result) stays beside it and is not limited."""
import importlib.util, os, sys

HERE = os.path.dirname(os.path.abspath(__file__))
HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(HERE), "harness.py")
# the counts after each batch moved onto footer rules: 2026-12-12 install and trust lines (state 28 -> 24); the git and loop lines (state 23, guidance 176); the session list (state 14, guidance 171); goal, git account, links and still waiting, with directive outputs, one-time events and the notes engine exempt (stray_prints_scan.EXEMPT_*) (state 0, guidance 166)
# 2026-12-12: a === line counts as a footer line whatever it says, and a line printed after a guarded return counts too; the last footer lines (UPSTREAM, PARKED, UNPUSHED, CAMPAIGN, CODEX HOOKS NOT RUNNING, UNSETTLED CLASH) moved, and guidance beside events is no longer limited (180 such lines, each printed with its event)
LIMITS = {"state": 0}


def main():
    spec = importlib.util.spec_from_file_location("stray_prints_scan", os.path.join(HERE, "stray_prints_scan.py"))
    scan = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(scan)
    rows = scan.scan(HARNESS)
    ok = True
    for kind, limit in LIMITS.items():
        mine = [r for r in rows if r["kind"] == kind]
        good = len(mine) <= limit
        ok = ok and good
        print("%s %s: %d conditional prints (limit %d)" % ("PASS" if good else "FAIL", kind, len(mine), limit))
        if not good:
            print("    a new hand-written conditional %s print: register a signal and a footer_rule for it instead (python3 tests/stray_prints_scan.py --list %s lists them)" % (kind, kind))
        elif len(mine) < limit:
            print("    below the limit: lower LIMITS[%r] to %d so it cannot creep back" % (kind, len(mine)))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
