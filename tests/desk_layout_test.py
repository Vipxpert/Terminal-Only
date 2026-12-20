# /llm_harness.swarm-readme-intro-desk-suites/tests/desk_layout_test.py
"""Desk layout test: each desk window keeps its own place and size (with the last saved as the default for a new one), each chat's tab keeps its own Windows Terminal zoom, l's layout preference defaults to tabs, and with 'split' the launcher asks wt for split-pane instead of new-tab."""
import importlib.util
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="dl-home-")
try:
    spec = importlib.util.spec_from_file_location("hh_dl", HARNESS)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
except (ImportError, FileNotFoundError):
    print("SKIP desk layout (in-process; the Rust test suite_ports_desk::desk_layout has these checks)")
    sys.exit(0)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-600:]))


prefs = lambda: m.load_json(m.desk_prefs_path(), {}) or {}
geo = {"v": {"max": False, "rect": [10, 20, 900, 600]}}
m.desk_find_window = lambda s: (1234, True)
m.desk_window_rect = lambda h: geo["v"]
check("window A's place is saved under its name", m.desk_window_remember("a", "llm-desk-A") and prefs()["windows"]["llm-desk-A"]["rect"] == [10, 20, 900, 600], prefs())
geo["v"] = {"max": False, "rect": [1000, 0, 700, 500]}
check("window B's place is saved apart", m.desk_window_remember("b", "llm-desk-B") and prefs()["windows"]["llm-desk-B"]["rect"] == [1000, 0, 700, 500] and prefs()["windows"]["llm-desk-A"]["rect"] == [10, 20, 900, 600], prefs())
check("an unchanged window is not saved again", not m.desk_window_remember("b", "llm-desk-B"))
p = prefs()
check("each window restores its own place", m.desk_window_prefs(p, "llm-desk-A")["rect"] == [10, 20, 900, 600] and m.desk_window_prefs(p, "llm-desk-B")["rect"] == [1000, 0, 700, 500], p)
check("a window never seen takes the last one saved", m.desk_window_prefs(p, "llm-desk-C")["rect"] == [1000, 0, 700, 500], p)
m.desk_zoom_note("+", True, session="a")
m.desk_zoom_note("+", True, session="a")
m.desk_zoom_note("-", True, session="b")
p = prefs()
check("each tab keeps its own zoom", m.desk_tab_zoom(p, "a") == 2 and m.desk_tab_zoom(p, "b") == 1, p)
check("a new tab starts at the last zoom set", m.desk_tab_zoom(p, "c") == 1, p)
check("the layout defaults to tabs", m.desk_join_mode() == "tabs")
m.desk_pref_set(layout="split")
check("and can be split panes", m.desk_join_mode() == "split")
seen = []
m.shutil.which = lambda n: "wt.exe"
m.wt_hidden_pids = lambda: []
m.desktop_shell_launch = lambda exe, args, ws, show, env: seen.append(list(args)) or True
m.win_launch_tab("llm-desk-A", "a", ["py"], ".", env={}, wait_fn=lambda t, p: 1, split=True)
m.win_launch_tab("llm-desk-A", "b", ["py"], ".", env={}, wait_fn=lambda t, p: 1)
check("split asks wt for split-pane with the tab's title", seen and seen[0][:5] == ["-w", "llm-desk-A", "split-pane", "--title", "a"], seen)
check("otherwise a new tab", len(seen) > 1 and seen[1][2] == "new-tab", seen)
check("a title names the chat by its whole name", m.desk_title_names("msg-visibility", "msg-visibility") and m.desk_title_names("chat msg-visibility", "msg-visibility"))
check("a longer name does not count", not m.desk_title_names("msg-visibility-2", "msg-visibility") and not m.desk_title_names("old-msg-visibility", "msg-visibility"))
print("desk layout: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
