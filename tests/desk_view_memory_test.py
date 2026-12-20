# /llm_harness.swarm-readme-intro-desk-suites/tests/desk_view_memory_test.py
"""The desk tab remembers its window and text size in desk_prefs.json: + and - add up to a Windows Terminal zoom count that 0 resets, a console window's font height is kept as it is, the guide preference survives, a window's place is saved only when it changed and never while minimised or only guessed at, and a dead tab's record does not count as a shared window."""
import importlib.util, json, os, sys, tempfile

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    " + str(out)[-600:])


def main():
    os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-dvm-home-")
    harness = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO, "harness.py")
    try:
        spec = importlib.util.spec_from_file_location("lh_desk_view_memory", harness)
        m = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(m)
    except (ImportError, FileNotFoundError):
        print("SKIP desk view memory (in-process; the Rust test suite_ports_desk::desk_view_memory has these checks)")
        sys.exit(0)
    prefs = lambda: m.load_json(m.desk_prefs_path(), {}) or {}
    m.desk_guide_toggle()
    m.desk_zoom_note("+", True)
    m.desk_zoom_note("+", True)
    m.desk_zoom_note("-", True)
    check("+ + - leaves a zoom of 1, and the guide preference stays", prefs().get("zoom") == 1 and prefs().get("guide") is False, prefs())
    m.desk_zoom_note("0", True)
    check("0 resets the zoom", prefs().get("zoom") == 0, prefs())
    m.desk_zoom_note("+", False, 18)
    check("a console window keeps its font height", prefs().get("font_y") == 18, prefs())
    geo = {"v": {"max": False, "rect": [10, 20, 900, 600]}, "found": (1234, True)}
    m.desk_find_window = lambda s: geo["found"]
    m.desk_window_rect = lambda h: geo["v"]
    check("a window's place and size are saved", m.desk_window_remember("a") and prefs().get("rect") == [10, 20, 900, 600] and prefs().get("max") is False, prefs())
    check("an unchanged window is not saved again", not m.desk_window_remember("a"))
    geo["v"] = {"max": True}
    check("a maximised window is remembered as maximised, keeping the last normal size", m.desk_window_remember("a") and prefs().get("max") is True and prefs().get("rect") == [10, 20, 900, 600], prefs())
    geo["v"] = None
    check("a minimised window is not saved", not m.desk_window_remember("a"))
    geo["v"], geo["found"] = {"max": False, "rect": [0, 0, 500, 400]}, (1234, False)
    check("a window only guessed at is not saved", not m.desk_window_remember("a") and prefs().get("rect") == [10, 20, 900, 600], prefs())
    d = tempfile.mkdtemp(prefix="harness-dvm-desk-")
    m.desk_dir = lambda: d
    check("with no other tab record, the window is this tab's own", not m.desk_other_tab_alive("a"))
    with open(os.path.join(d, "_tab_b.json"), "w") as f:
        json.dump({"pid": 999999, "at": 0, "beat": 0}, f)
    check("a dead tab's record does not share the window", not m.desk_other_tab_alive("a"))
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
