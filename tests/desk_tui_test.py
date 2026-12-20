# /llm_harness.swarm-readme-intro-desk-suites/tests/desk_tui_test.py
"""Desk tab views test: rows cut by visible width; keys decoded; the view keeps its entry and line across output toggles, view switches and new entries, follows at the bottom, scrolls through wrapped lines; the chat's own runs are kept for the tab; a chat's run opens its tab once; a tab on older code is not reused; the full screen draws its pinned guide and acts on y."""
import contextlib
import importlib.util
import io
import os
import re
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="desk-tui-")
os.environ.pop("LLM_HARNESS_DESK_TEST_TAB", None)
os.environ["LLM_HARNESS_DESK_ARM"] = "0"  # scripted keys come at once; the arm delay itself is checked in desk_arm_test
try:
    spec = importlib.util.spec_from_file_location("hh_tui", HARNESS)
    h = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(h)
except (ImportError, FileNotFoundError):
    print("SKIP desk tui (in-process; the Rust test suite_ports_desk::desk_tui_suite has these checks)")
    sys.exit(0)
WS = os.path.realpath(tempfile.mkdtemp(prefix="desk-tui-ws-"))
os.chdir(WS)
h.enter_workspace(WS)
os.chdir(WS)
ANSI = re.compile(r"\x1b\[[0-9;?]*[A-Za-z]")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + str(out)[-800:]))


def plain(s):
    return ANSI.sub("", s)


line = "\x1b[42m" + "".join("\x1b[3%dm%s\x1b[39m" % (i % 7 + 1, "ab") for i in range(20))
wr = h.ansi_wrap(line, 10)
check("a long line with many coloured tokens keeps its background on every row it wraps to", len(wr) >= 4 and all("42" in r.split("m")[0] or r.startswith("\x1b[42") or "\x1b[42" in r[:12] for r in wr[1:]), [r[:20] for r in wr])
rows = h.ansi_wrap("\x1b[31m" + "x" * 25, 10)
check("a coloured line is cut by visible width, never inside an escape sequence, and each row carries its colour on", len(rows) == 3 and "".join(plain(r) for r in rows) == "x" * 25 and all(len(plain(r)) <= 10 for r in rows) and rows[1].startswith("\x1b[31m"), rows)
check("keys decode from Windows pairs, escape sequences and letters", [h.desk_key_decode(s) for s in ("\xe0H", "\x00Q", "\x1b[5~", "\x1b[F", "o", "Z", "3")] == ["up", "pgdn", "pgup", "end", "o", None, "3"])


def entry(key, kind, at, body, out, long=False):
    b = ["  %s body %d" % (key, i) for i in range(body)]
    if long:
        b = ["  " + "w" * 200] + b
    return {"key": key, "kind": kind, "at": at, "title": "T " + key, "body": b, "out": ["  %s out %d" % (key, i) for i in range(out)], "waiting": False, "item": None}


E = [entry("r1", "run", 1, 3, 5), entry("a1", "ask", 2, 2, 0), entry("r2", "run", 3, 2, 4), entry("r4", "run", 4, 2, 0, True), entry("r3", "run", 5, 30, 0)]


def frame(st, entries=E):
    f = h.desk_frame(st, "s", entries, 80, 12)
    return f, f["rows"][f["top"]]


st = {"view": "both", "outputs": True, "follow": False, "anchor": ("r2", 0, 0, 3), "pyg": True}
f, r = frame(st)
check("the anchor puts its entry's line at the top", r[:2] == ("r2", 0), r)
h.desk_step(st, "o", f)
f, r = frame(st)
check("hiding outputs keeps the same line at the top", r[:2] == ("r2", 0) and not st["outputs"], r)
st["outputs"], st["anchor"] = True, ("r1", 6, 0, 1)
f, r = frame(st)
check("a line inside an output can be the top", r[:2] == ("r1", 6), r)
h.desk_step(st, "o", f)
f, r = frame(st)
check("when that output is hidden, the top is its entry's hidden-output line", r[0] == "r1" and "output hidden" in plain(r[2]), r)
st["outputs"], st["anchor"] = True, ("a1", 0, 0, 2)
h.desk_step(st, "2", f)
f, r = frame(st)
check("a view without the anchored entry shows the next entry after it in time", r[0] == "r2" and all(e["kind"] == "run" for e in f["shown"]), r)
h.desk_step(st, "3", f)
f, r = frame(st)
check("switching back returns to the anchored entry", r[:2] == ("a1", 0), r)
chg = dict(entry("c1", "run", 2.5, 2, 0), cat="change")
wait = dict(entry("w1", "ask", 2.7, 2, 0), cat="change", waiting=True, item={"id": "w1"})
E3 = E + [chg, wait]
views = {}
for k in "1234":
    s3 = {"view": "both", "outputs": True, "follow": True, "anchor": None, "pyg": True}
    h.desk_step(s3, k, {})
    views[k] = [e["key"] for e in h.desk_frame(s3, "s", E3, 80, 12)["shown"]]
check("views go by what a script does, trusted or not: a change a trusted chat made alone shows with the changes, not the thinking", "c1" in views["1"] and "a1" in views["1"] and "c1" not in views["2"] and "r1" in views["2"] and "a1" not in views["2"], views)
check("view 4 shows only what waits for the user's answer now, and 3 shows everything", views["4"] == ["w1"] and len(views["3"]) == len(E3), views)
check("a script is a change by its directives: edits, git (not @GIT_STATUS) and session operations", h.desk_script_cat("@SESSION a | b\n@FILE /x.py") == "change" and h.desk_script_cat("@GIT_COMMIT m") == "change" and h.desk_script_cat("@GIT_STATUS\n@PROBE /x | Lines | 1-2\n@RUN pytest") == "read" and h.desk_script_cat("@TAKEOVER beta") == "change")
st["anchor"] = ("r4", 1, 0, 4)
f, r = frame(st)
tops = [f["top"]]
for _ in range(3):
    h.desk_step(st, "down", f)
    f, r = frame(st)
    tops.append(f["top"])
check("Down moves one row at a time, also through a line cut into several rows", tops == [tops[0] + i for i in range(4)], tops)
st = {"view": "both", "outputs": True, "follow": True, "anchor": None, "pyg": True}
f1, _ = frame(st)
E2 = E + [entry("r9", "run", 9, 2, 0)]
f2, _ = frame(st, E2)
check("at the bottom the view follows new entries", f2["top"] == f2["maxtop"] and f2["rows"][-2][0] == "r9" and f2["top"] > f1["top"], (f1["top"], f2["top"]))
h.desk_step(st, "home", f2)
f3, r = frame(st, E2 + [entry("r10", "run", 10, 2, 0)])
check("scrolled up, new entries leave the view where it is", f3["top"] == 0 and not st["follow"], f3["top"])
h.desk_step(st, "end", f3)
check("End follows again", st["follow"])

calls = []
h.agent_mode = lambda: True
h.desk_available = lambda: True
h.host_session_id = lambda: "h1"
P = {"session": "s1", "id": "S-7"}
for n in range(65):
    h.desk_feed_add(P, "@SESSION s1 | look at things\n@FILE /x.py\n@HUNK f | g\n=== OLD ===\na = 1\n=== NEW ===\na = 2\n=== END ===", "line\n" * 400)
feed = h.load_json(h.desk_feed_path("s1"), [])
check("the chat's own runs are kept for the tab, the newest 60, output cut to 300 lines", len(feed) == 60 and len(feed[-1]["output"].split("\n")) <= 301, (len(feed), len(feed[-1]["output"].split("\n"))))
ents = h.desk_entries("s1", os.getcwd(), {})
runs = [e for e in ents if e["kind"] == "run"]
check("a run shows its aim in its title, its directives, and its OLD and NEW as removed and added", runs and "look at things" in plain(runs[-1]["title"]) and any(plain(b).strip().startswith("@FILE") for b in runs[-1]["body"]) and any(plain(b).strip().endswith("- a = 1") for b in runs[-1]["body"]) and any(plain(b).strip().endswith("+ a = 2") for b in runs[-1]["body"]), runs[-1]["body"] if runs else ents)

h.desk_open = lambda s, w: calls.append(s) or "wt"
with contextlib.redirect_stdout(io.StringIO()):
    h.desk_track(P)
    h.desk_track(P)
check("with no tab open, each run of the chat opens it again", calls == ["s1", "s1"], calls)
h.save_json(h.desk_tab_path("s1"), {"pid": os.getpid()})
with contextlib.redirect_stdout(io.StringIO()):
    h.desk_track(P)
check("a live tab is never opened a second time", calls == ["s1", "s1"], calls)
h.save_json(h.desk_tab_path("s1"), {})
fo = io.StringIO()
with contextlib.redirect_stdout(fo):
    h.desk_follow_cli("off")
    h.desk_track(P)
check("with following switched off for the project, a run opens no tab", calls == ["s1", "s1"] and "OFF" in fo.getvalue(), (calls, fo.getvalue()))
with contextlib.redirect_stdout(io.StringIO()):
    h.desk_follow_cli("on")
    h.desk_track(P)
check("switched on again, the next run opens it", calls == ["s1", "s1", "s1"], calls)

spec2 = importlib.util.spec_from_file_location("hh_tui2", HARNESS)
g = importlib.util.module_from_spec(spec2)
spec2.loader.exec_module(g)
g.enter_workspace(WS)
os.chdir(WS)
os.environ["LLM_HARNESS_DESK_RESTART_WAIT"] = "0.5"
os.makedirs(g.desk_dir(), exist_ok=True)
g.save_json(g.desk_tab_path("s2"), {"pid": os.getpid(), "code": "old"})
buf = io.StringIO()
with contextlib.redirect_stdout(buf):
    got = g.desk_open("s2", os.getcwd())
check("a live tab on older code is never handed a script, and the chat is told to have it closed", got is None and "older harness" in buf.getvalue(), (got, buf.getvalue()))
g.save_json(g.desk_tab_path("s2"), {"pid": os.getpid(), "code": g.desk_code_stamp()})
check("a live tab on this code is reused", g.desk_open("s2", os.getcwd()) == os.getpid())

os.environ["COLUMNS"], os.environ["LINES"] = "90", "20"
keys = iter(["2", "o", "3", "q"])
buf = io.StringIO()
why = h.desk_tui("s1", os.getcwd(), read_key=lambda t: next(keys, "q"), out=buf)
check("the full screen draws its pinned guide in the other screen buffer and closes on q", why == "quit" and "\x1b[?1049h" in buf.getvalue() and "DESK  chat s1" in plain(buf.getvalue()) and "2 thinking" in plain(buf.getvalue()) and "4 waits for you" in plain(buf.getvalue()), why)
item = h.desk_queue("s1", "@SESSION s1 | edit\n@PROBE /harness.py | Lines | 1-1", os.getcwd())
acts = []
h.desk_act = lambda it, key, stdout=None, choice=None, progress=None: acts.append((it["id"], key)) or "ran"
h.desk_spawn_run = lambda it, choice=None: h.desk_act(it, "y", choice=choice) or True
keys = iter(["1", "y", "x", "q"])
buf = io.StringIO()
with contextlib.redirect_stdout(io.StringIO()):
    why = h.desk_tui("s1", os.getcwd(), read_key=lambda t: next(keys, "q"), out=buf)
check("a script that waits is brought into view and y runs it", acts == [(item["id"], "y")] and "WAITS FOR YOU" in plain(buf.getvalue()) and "waits for you: y runs it" in plain(buf.getvalue()), (acts, plain(buf.getvalue())[-600:]))
for k in list(h.desk_pending("s1")):
    h.save_json(h.desk_result_path(k), {"state": "cancelled", "exit": None})
long_a = h.desk_queue("s1", "@SESSION s1 | long\n" + "\n".join("@PROBE /x%d | Lines | 1-1" % i for i in range(60)), os.getcwd())
acts = []
state = {"n": 0, "b": None}


def keys_b(t):
    state["n"] += 1
    if state["n"] == 2:
        state["b"] = h.desk_queue("s1", "@SESSION s1 | short\n@PROBE /y | Lines | 1-1", os.getcwd())
        return None
    return {3: "y"}.get(state["n"]) if state["n"] < 6 else "q"


with contextlib.redirect_stdout(io.StringIO()):
    h.desk_tui("s1", os.getcwd(), read_key=keys_b, out=io.StringIO())
check("when a second script arrives and the view goes to it, y runs the one on screen, not the older one", acts == [(state["b"]["id"], "y")], (acts, long_a["id"], state["b"] and state["b"]["id"]))
h.save_json(h.desk_result_path(state["b"]), {"state": "ran", "exit": 0})
acts = []
keys = iter(["y", "q"])
with contextlib.redirect_stdout(io.StringIO()):
    h.desk_tui("s1", os.getcwd(), read_key=lambda t: next(keys, "q"), out=io.StringIO())
check("y confirms a long waiting script on the first press without requiring a second press to scroll", acts == [(long_a["id"], "y")], acts)
acts = []
keys = iter(["2", "y", "g", "q"])
buf = io.StringIO()
with contextlib.redirect_stdout(io.StringIO()):
    h.desk_tui("s1", os.getcwd(), read_key=lambda t: next(keys, "q"), out=buf)
check("in the view of the chat's own runs, y does not jump or run and g is the separate key that brings the waiting script up", acts == [] and "waits for you: y runs it" in plain(buf.getvalue()), (acts, plain(buf.getvalue())[-400:]))
narrow = h.desk_frame({"view": "both", "outputs": True, "follow": False, "anchor": ("a:" + long_a["id"], 0, 0, long_a["at"]), "pyg": True}, "s1", h.desk_entries("s1", os.getcwd(), {}), 45, 20)
narrow_plain = plain(narrow["text"])
check("the bottom status bar wraps across lines on narrow terminals instead of truncating", "n cancels it" in narrow_plain and len(narrow["header"]) + len(narrow["body"]) + len(h.ansi_wrap(narrow["bar"], 44)) == 20, narrow_plain[-200:])
os.environ.pop("LLM_HARNESS_DESK_RESTART_WAIT", None)
lw = os.path.join(WS, "inst")
os.makedirs(lw)
open(os.path.join(lw, "harness.py"), "w").write("x")
open(os.path.join(lw, "harness_core.py"), "w").write("y")
g.__file__ = os.path.join(lw, "harness.py")
s1 = g.desk_code_stamp()
open(os.path.join(lw, "harness_core.py"), "w").write("yy-longer")
check("under the installed launcher, a new harness_core.py changes the stamp", s1 != g.desk_code_stamp() and "/" in s1, (s1, g.desk_code_stamp()))
for k in list(h.desk_pending("s1")):
    h.save_json(h.desk_result_path(k), {"state": "cancelled", "exit": None})
check("k and j stay scroll keys, the review's letters reach the tab, and Enter alone is no desk key", h.desk_key_decode("k") == "k" and h.desk_key_decode("p") == "p" and h.desk_key_decode("\r") is None)
ch = h.desk_review_choices("  -> run --trust review at your terminal to choose: k keep it (merge into main); c keep it and go on trusting s1 (a new checkpoint from main); p keep it and push main, then go on trusting s1; d discard it (back to main; the work stays on trust/x); r <n> roll back to commit n (later ones go to a backup branch); m b<n> merge that work into main (after k or d); x b<n> delete that branch")
check("the review's choices are read from its listing line, a choice's own semicolon included", [c[0] for c in ch] == ["k", "c", "p", "d", "r <n>", "m b<n>", "x b<n>"] and ch[3][1].endswith("trust/x)"), ch)
rv = h.desk_queue("s1", "--trust review", os.getcwd())
rv["argv"] = ["--trust", "review"]
h.save_json(h.desk_item_path(rv), rv)
h.desk_review_rows = lambda it: [h.paint("  CHECKPOINT listed here", "0")]
acts = []
h.desk_act = lambda it, key, stdout=None, choice=None, progress=None: acts.append((it["id"], key, choice)) or "ran"
h.desk_spawn_run = lambda it, choice=None: h.desk_act(it, "y", choice=choice) or True
keys = iter(["p", "o", "q"])
buf = io.StringIO()
with contextlib.redirect_stdout(io.StringIO()):
    h.desk_tui("s1", os.getcwd(), read_key=lambda t: next(keys, "q"), out=buf)
check("a --trust review in the tab lists the work and takes p as its answer, with no y first", acts == [(rv["id"], "y", "p")] and "CHECKPOINT listed here" in plain(buf.getvalue()), (acts, plain(buf.getvalue())[-600:]))
keys = iter(["down"] * 60 + ["o", "q"])
buf = io.StringIO()
with contextlib.redirect_stdout(io.StringIO()):
    h.desk_tui("s1", os.getcwd(), read_key=lambda t: next(keys, "q"), out=buf)
check("sixty queued scroll keys are drawn once, and the key after them still counts", buf.getvalue().count("\x1b[H") <= 4 and next(keys, None) is None, buf.getvalue().count("\x1b[H"))
fr = {"height": 20, "top": 50, "maxtop": 500, "rows": [("e", i, "x") for i in range(520)], "shown": [{"key": "e", "at": 0}]}
sa = {"follow": False, "anchor": None, "_mul": 6}
h.desk_step(sa, "down", fr)
sb = {"follow": False, "anchor": None, "_mul": 99}
h.desk_step(sb, "down", fr)
check("a repeated arrow moves as many lines as its repeat count, never more than half a screen", sa["anchor"][1] == 56 and sb["anchor"][1] == 60, (sa["anchor"], sb["anchor"]))
sm = h.desk_item_summary({"script": "@SESSION s1 | fix the parser\n@FILE /a.py\n@HUNK f | x\n@TEXT_REPLACE /b.py\n@RUN_BLOCK\npytest\n@END_RUN_BLOCK\n@GIT_COMMIT fix: x\n/a.py\n@END_GIT_COMMIT\n@GIT_PUSH"})
check("a waiting script is named by its aim and what it edits, runs, commits and pushes", sm.startswith("'fix the parser': edits /a.py, /b.py; runs a block of commands; 1 commit(s); a push"), sm)
check("a harness command is named by its options", h.desk_item_summary({"argv": ["--trust", "review"]}) == "the harness command --trust review")
hk = "@SESSION s1 | edit\n@FILE /x.py\n@HUNK f | g\n=== OLD ===\na = 1\n=== NEW ===\na = 2\n=== END ==="
gb, _ = h.desk_feed_rows({"script": hk, "output": "  [MISMATCH] /x.py | Scope: f | g | Check: -\n  [REFUSED (held back)] /y.py | Scope: TOP | h"})
check("a run whose changes did not apply shows its hunks in gray under a NOT APPLIED line", "NOT APPLIED (mismatch)" in plain(gb[0]) and all("\x1b[90m" in r for r in gb[1:]) and not any("\x1b[41" in r or "\x1b[42" in r for r in gb), [r[:30] for r in gb[:4]])
ok_b, _ = h.desk_feed_rows({"script": hk, "output": "  [OK] /x.py | Scope: f | g | Check: PASS\n  [RELEASE REFUSED] this session's changes are not committed yet"})
check("a run whose changes applied keeps its colours (a refused scope release is no failed change)", "NOT APPLIED" not in plain(ok_b[0]), plain(ok_b[0]))
h.ask_line = lambda prompt: "please also check the README"
keys = iter(["t", "q"])
buf = io.StringIO()
with contextlib.redirect_stdout(io.StringIO()):
    h.desk_tui("s1", os.getcwd(), read_key=lambda t: next(keys, "q"), out=buf)
check("t in the tab sends a line to the chat through the same store as --tell", "please also check the README" in str(h.load_json(h.user_messages_path(), {})) and h.desk_key_decode("t") == "t", h.load_json(h.user_messages_path(), {}))
keys = iter(["q"])
buf = io.StringIO()
with contextlib.redirect_stdout(io.StringIO()):
    h.desk_tui("s1", os.getcwd(), read_key=lambda t: next(keys, "q"), out=buf)
check("the first frame does not clear the screen (a restarted tab would flash), and each frame clears below its last row", "\x1b[2J" not in buf.getvalue() and "\x1b[K\x1b[J" in buf.getvalue())
size = [os.terminal_size((100, 30))]
real_size = h.shutil.get_terminal_size
h.shutil.get_terminal_size = lambda fallback=(100, 30): size[0]


def keys_r(t):
    if size[0].columns == 100:
        size[0] = os.terminal_size((80, 24))
        return "o"
    return "q"


buf = io.StringIO()
with contextlib.redirect_stdout(io.StringIO()):
    h.desk_tui("s1", os.getcwd(), read_key=keys_r, out=buf)
h.shutil.get_terminal_size = real_size
check("a window that changes size while the tab runs is cleared before the next frame", "\x1b[2J" in buf.getvalue())
os.environ["LLM_HARNESS_DESK_PARENT"] = "1"
keys = iter(["q"])
buf = io.StringIO()
with contextlib.redirect_stdout(io.StringIO()):
    h.desk_tui("s1", os.getcwd(), read_key=lambda t: next(keys, "q"), out=buf)
os.environ.pop("LLM_HARNESS_DESK_PARENT")
check("a restarted tab does not enter the full screen again (Windows Terminal wipes it) and clears the old screen in the same write as its first frame", "\x1b[?1049h" not in buf.getvalue() and "\x1b[H\x1b[2J\x1b[H" in buf.getvalue(), repr(buf.getvalue()[:60]))
os.environ["LLM_HARNESS_DESK_PARENT"] = "1234"
it_rev = h.desk_queue("s_alt", "@DESK --trust review", os.getcwd())
it_rev["argv"] = ["--trust", "review"]
h.save_json(h.desk_item_path(it_rev), it_rev)
orig_act = h.desk_act
h.desk_act = lambda item, k, **kw: "ran"
keys = iter(["y", "any", "q"])
buf = io.StringIO()
try:
    with contextlib.redirect_stdout(io.StringIO()):
        h.desk_tui("s_alt", os.getcwd(), read_key=lambda t: next(keys, "q"), out=buf)
finally:
    h.desk_act = orig_act
    os.environ.pop("LLM_HARNESS_DESK_PARENT", None)
check("a restarted tab re-enters the full screen (?1049h) after a review console run leaves it", "\x1b[?1049l" in buf.getvalue() and "\x1b[?1049h" in buf.getvalue(), repr(buf.getvalue()[:120]))
it_ssh = h.desk_queue("s_ssh", "@SESSION s_ssh | board check\n@RUN_BLOCK\nssh pi@10.0.0.5 uptime\n@END_RUN_BLOCK\n", os.getcwd())
it_ssh["console"] = True
h.save_json(h.desk_item_path(it_ssh), it_ssh)
orig_act = h.desk_act
h.desk_act = lambda item, k, **kw: (kw.get("progress") and kw["progress"]("  up 3 days"), "ran")[1]
keys = iter(["y", "q"])
buf = io.StringIO()
try:
    with contextlib.redirect_stdout(io.StringIO()):
        h.desk_tui("s_ssh", os.getcwd(), read_key=lambda t: next(keys, "q"), out=buf)
finally:
    h.desk_act = orig_act
ssh_out = buf.getvalue()
check("a console/SSH run stays in the tracking view with the pinned top guide, VT scroll region, and ?1007l/?1007h alt-scroll guard", "DESK  chat s_ssh" in ssh_out and "\x1b[r" in ssh_out and "\x1b[?1007l" in ssh_out and "\x1b[?1007h" in ssh_out and "\x1b[?1049l\x1b[?1049h" in ssh_out and ssh_out.count("\x1b[?1049l") == 2, repr(ssh_out[:200]))
it_int = h.desk_queue("s_int", "@SESSION s_int | ctrl-c test\n@RUN_BLOCK\nssh pi@10.0.0.5 sleep 10\n@END_RUN_BLOCK\n", os.getcwd())
it_int["console"] = True
h.save_json(h.desk_item_path(it_int), it_int)
orig_act = h.desk_act
def _raise_ki(item, k, **kw):
    raise KeyboardInterrupt()
h.desk_act = _raise_ki
keys = iter(["y", "q"])
buf = io.StringIO()
try:
    with contextlib.redirect_stdout(io.StringIO()):
        res_int = h.desk_tui("s_int", os.getcwd(), read_key=lambda t: next(keys, "q"), out=buf)
finally:
    h.desk_act = orig_act
check("Ctrl+C during a console/SSH run returns to the tracking view instead of crashing the desk tab", res_int == "quit" and "\x1b[r" in buf.getvalue(), (res_int, repr(buf.getvalue()[:120])))
# Verify a short waiting script arriving at the bottom keeps existing scrolling history visible above it (top clamped to maxtop)
h.save_json(h.desk_feed_path("s_hist"), [{"id": "S-%d" % i, "at": float(i), "script": "@SESSION s_hist | hist %d\n@PROBE /a.py | Lines | 1-1" % i, "output": "ok"} for i in range(1, 8)])
w_hist = h.desk_queue("s_hist", "@SESSION s_hist | ssh check\n@RUN_BLOCK\nssh pi@10.0.0.5 uptime\n@END_RUN_BLOCK\n", os.getcwd())
w_hist["console"] = True
h.save_json(h.desk_item_path(w_hist), w_hist)
ents_h = h.desk_entries("s_hist", os.getcwd(), {})
st_h = {"view": "both", "outputs": False, "follow": False, "anchor": ("a:" + w_hist["id"], 0, 0, float(w_hist["at"])), "pyg": True, "guide": True}
fr_h = h.desk_frame(st_h, "s_hist", ents_h, cols=100, lines=30)
body_txt = "\n".join(plain(l) for l in fr_h["body"])
check("a waiting script at the bottom keeps prior scrolling history visible above it and remains the y/n target", fr_h["top"] <= fr_h["maxtop"] and "hist 7" in body_txt and fr_h["target"] and fr_h["target"]["key"] == "a:" + w_hist["id"], (fr_h["top"], fr_h["maxtop"], fr_h["target"] and fr_h["target"]["key"]))
g80 = [plain(l) for l in h.desk_header("s1", {"view": "both", "outputs": True, "pyg": True, "follow": True}, 80)]
g80_txt = "\n".join(g80)
check("the pinned guide names t, v/s scroll-select, +/-/0 text resize, and wraps at 80 columns", "t tell the chat" in g80_txt and "v select+scroll" in g80_txt and "s mouse-scrollback" in g80_txt and "+/-/0 text" in g80_txt and "q close" in g80_txt, g80)
g_collapsed = [plain(l) for l in h.desk_header("s1", {"view": "both", "outputs": True, "pyg": True, "follow": True, "guide": False}, 80)]
check("when collapsed, the top bar hides the guide line and shows h guide off", not any("t tell the chat" in l for l in g_collapsed) and any("h guide off" in l for l in g_collapsed), g_collapsed)
check("shared guide defaults to open and h toggles it across tabs via desk_prefs.json", h.desk_guide_open({}) is True and h.desk_guide_toggle() is False and h.desk_guide_open({}) is False and h.desk_guide_toggle() is True and h.desk_key_decode("h") == "h")
bell_buf = io.StringIO()
h.desk_raise_window("s1", bell_buf)
check("auto-surface defaults to on, f toggles it across tabs via desk_prefs.json, and desk_raise_window rings bell", h.desk_focus_on({}) is True and h.desk_focus_toggle() is False and h.desk_focus_on({}) is False and h.desk_focus_toggle() is True and h.desk_key_decode("f") == "f" and "\a" in bell_buf.getvalue() and any("f pop on" in l for l in g80), g80)
# Verify c copies the full ANSI-stripped on-screen entry to the clipboard when no review is waiting
h.save_json(h.desk_feed_path("s_copy"), [{"id": "S-99", "at": 100.0, "script": "@SESSION s_copy | copy check\n@PROBE /a.py | Lines | 1-1", "output": "LINE_ONE\nLINE_TWO\nLINE_THREE"}])
copied_box = []
orig_clip = h.copy_to_clipboard
h.copy_to_clipboard = lambda txt, **kw: (copied_box.append(txt), (True, "test clipboard"))[1]
keys = iter(["c", "q"])
buf = io.StringIO()
try:
    with contextlib.redirect_stdout(io.StringIO()):
        h.desk_tui("s_copy", os.getcwd(), read_key=lambda t: next(keys, "q"), out=buf)
finally:
    h.copy_to_clipboard = orig_clip
check("c copies the full ANSI-stripped entry (including multi-line output) to the clipboard", copied_box and "LINE_ONE" in copied_box[0] and "LINE_THREE" in copied_box[0] and "\x1b[" not in copied_box[0] and "copied entry" in plain(buf.getvalue()), (copied_box, plain(buf.getvalue())[-200:]))
# Verify v visual scroll-select extends across Up/Down and c copies only the selected lines
sel_box = []
orig_clip = h.copy_to_clipboard
h.copy_to_clipboard = lambda txt, **kw: (sel_box.append(txt), (True, "test clipboard"))[1]
keys = iter(["v", "up", "up", "c", "q"])
buf = io.StringIO()
try:
    with contextlib.redirect_stdout(io.StringIO()):
        h.desk_tui("s_copy", os.getcwd(), read_key=lambda t: next(keys, "q"), out=buf)
finally:
    h.copy_to_clipboard = orig_clip
check("v starts visual line selection, Up extends across rows, and c copies only the selected range", sel_box and "LINE_TWO" in sel_box[0] and "LINE_THREE" in sel_box[0] and "SELECTING" in plain(buf.getvalue()) and "selected line(s)" in plain(buf.getvalue()), (sel_box, plain(buf.getvalue())[-200:]))
# Verify s dumps the view to native scrollback (leaving alt screen) and returns cleanly on Enter
keys = iter(["s", "any", "q"])
buf = io.StringIO()
with contextlib.redirect_stdout(io.StringIO()):
    h.desk_tui("s_copy", os.getcwd(), read_key=lambda t: next(keys, "q"), out=buf)
s_out = buf.getvalue()
check("s enters native scrollback (?1049l) with full rendered rows for mouse drag-select and returns (?1049h)", "\x1b[?1049l" in s_out and s_out.count("\x1b[?1049h") >= 2 and "LINE_THREE" in s_out, repr(s_out[:200]))
# Verify r on a failed console/SSH run immediately retries desk_act without waiting for the chat to resend
it_ret = h.desk_queue("s_retry", "@SESSION s_retry | ssh retry\n@RUN_BLOCK\nssh -t pi@10.0.0.5 uptime\n@END_RUN_BLOCK\n", os.getcwd())
it_ret["console"] = True
h.save_json(h.desk_item_path(it_ret), it_ret)
attempts = []
orig_act = h.desk_act
def _flaky_act(item, k, **kw):
    attempts.append(k)
    prog = kw.get("progress")
    if prog:
        prog("  -> exited with code 255: Connection closed" if len(attempts) == 1 else "  [exit 0 | 1.0s]")
    return "ran"
h.desk_act = _flaky_act
keys = iter(["y", "r", "q"])
buf = io.StringIO()
try:
    with contextlib.redirect_stdout(io.StringIO()):
        h.desk_tui("s_retry", os.getcwd(), read_key=lambda t: next(keys, "q"), out=buf)
finally:
    h.desk_act = orig_act
check("r on a failed console/SSH run immediately retries desk_act", len(attempts) == 2, attempts)
probe_colored = h.desk_color_output(["=== FILE: /demo.py (Total: 2L | Line-1 Header: Valid) ===", "--- [On-Disk Lines 1-2 of 2] ---", "def hi():", "    return 'ok'", "  (0.1s)"])
check("printed @PROBE code blocks are syntax-highlighted in desk output", any("\x1b[" in l and "def" in l for l in probe_colored) and any("\x1b[" in l and "'ok'" in __import__("re").sub(r"\x1b\[[0-9;]*m", "", l) for l in probe_colored), probe_colored)
toc_colored = h.desk_color_output(["=== FILE: /demo.py (Total: 50L | Line-1 Header: Valid) ===", "--- [SCOPE NOT RESOLVED: 'foo' not found | Signature TOC shown instead] ---", "  L4104: def wsl_launcher(path):", "  (0.1s)"])
check("Signature TOC lines (L4104: def ...) are syntax-highlighted in desk output", any("L4104:" in l and "\x1b[" in l and "def" in l and "wsl_launcher" in l for l in toc_colored), toc_colored)
h.save_json(h.desk_feed_path("s_sort"), [{"id": "S-1", "at": 100.0, "script": "@SESSION s_sort | run\n@PROBE /a.py | Lines | 1-1", "output": "ok"}])
w_sort = h.desk_queue("s_sort", "@SESSION s_sort | ask\n@FILE /a.py", os.getcwd())
w_sort["at"] = 1.0
h.save_json(h.desk_item_path(w_sort), w_sort)
ents_sort = h.desk_entries("s_sort", os.getcwd(), {})
check("waiting items stay at the bottom after completed runs even with an earlier timestamp", ents_sort and ents_sort[-1]["waiting"] and ents_sort[-1]["key"] == "a:" + w_sort["id"], [(e["key"], e["waiting"]) for e in ents_sort])
ents_starting = h.desk_entries("s_sort", os.getcwd(), {"_starting": {w_sort["id"]: __import__("time").time()}})
check("an item marked starting shows as running immediately before its .live file appears", ents_starting and ents_starting[-1].get("running") and not ents_starting[-1]["waiting"], [(e["key"], e.get("running"), e["waiting"]) for e in ents_starting])
check("+/-/0 and = decode as text resize keys", h.desk_key_decode("+") == "+" and h.desk_key_decode("=") == "+" and h.desk_key_decode("-") == "-" and h.desk_key_decode("0") == "0")
keys = iter(["q"])
buf = io.StringIO()
with contextlib.redirect_stdout(io.StringIO()):
    h.desk_tui("s1", os.getcwd(), read_key=lambda t: next(keys, "q"), out=buf)
check("the tab takes the session's name as its title and wraps frames in synchronized output (?2026h/?2026l)", "\x1b]0;s1\x07" in buf.getvalue() and "\x1b[?2026h" in buf.getvalue() and "\x1b[?2026l" in buf.getvalue())
check("a harness command such as --trust runs in the view; only a whole review opened with y takes the console", h.desk_runs_in_view({"argv": ["--trust", "s1", "--no-sandbox"]}) and h.desk_runs_in_view({"script": "@SESSION s1 | x"}) and not h.desk_runs_in_view({"argv": ["--trust", "review"]}))
check("a refused harness command's own [REFUSED] line is no failed change", h.desk_not_applied(["  [REFUSED] the sandbox did not start: docker: Error"]) is None and h.desk_not_applied(["  [REFUSED (held back)] /y.py | Scope: TOP | h"]) == "refused")
import time as _t
check("a Windows Terminal with no visible window is found from its id and handle", h.wt_hidden_pids("23560 0\n4410 132498\nnoise\n") == [23560] and h.wt_hidden_pids("4410 132498\n") == [] and h.wt_hidden_pids("ANY 1\n23560 0\n4410 132498\n") == [23560])
check("a UI-isolated caller that sees no visible windows anywhere does not flag Windows Terminal as hidden", h.wt_hidden_pids("ANY 0\n8256 0\n") == [])
check("wt is started with its window shown (nothing to add off Windows)", h.desk_show_window() == {} if os.name != "nt" else h.desk_show_window()["startupinfo"].wShowWindow == 1)
_spec = importlib.util.spec_from_file_location("hh_live", HARNESS)
h = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(h)
check("a tab counts as open only while its process lives and its beat is fresh", h.desk_tab_alive({"pid": os.getpid(), "beat": _t.time()}) and not h.desk_tab_alive({"pid": os.getpid(), "beat": _t.time() - 60}) and h.desk_tab_alive({"pid": os.getpid()}) and not h.desk_tab_alive({"pid": 999999, "beat": _t.time()}))
# Comment (decision): owner 2026-12-15: a dead runner whose live file has output is recorded as exit interrupted so a second y cannot run a half-done script twice; a dead claim with no live file waits for y again
itx = h.desk_queue("s7", "@SESSION s7 | x\n@PROBE /a.txt | Lines | 1-1", os.getcwd())
with open(h.desk_result_path(itx) + ".claim", "w") as fh:
    fh.write("999999")
with open(h.desk_live_path(itx), "w") as fh:
    fh.write("half a run\n")
ents = h.desk_entries("s7", os.getcwd(), {})
check("an item whose run died mid-output is recorded as interrupted instead of showing RUNNING for ever", ents and not ents[-1]["waiting"] and not ents[-1].get("running") and "interrupted" in plain(ents[-1].get("title", "")), [(e.get("title"), e.get("waiting")) for e in ents])
itx2 = h.desk_queue("s7", "@SESSION s7 | x2\n@PROBE /a.txt | Lines | 1-1", os.getcwd())
with open(h.desk_result_path(itx2) + ".claim", "w") as fh:
    fh.write("999999")
with contextlib.redirect_stdout(io.StringIO()):
    r = h.desk_act(itx2, "n")
check("y or n takes over a stale claim instead of saying nothing", r != "taken" and (h.load_json(h.desk_result_path(itx2), {}) or {}).get("state") == "cancelled", r)
ity = h.desk_queue("s7", "@SESSION s7 | y\n@PROBE /a.txt | Lines | 1-1", os.getcwd())
with open(h.desk_result_path(ity) + ".claim", "w") as fh:
    fh.write(str(os.getpid()))
check("a claim whose run still goes keeps the item", h.desk_act(ity, "n") == "taken")
st5 = {"view": "both", "outputs": True, "follow": False, "anchor": None}
ents5 = h.desk_entries("s1", os.getcwd(), {})
f5a = h.desk_frame(st5, "s1", ents5, 80, 24)
f5b = h.desk_frame(st5, "s1", ents5, 80, 24)
check("the layout is kept between frames while nothing changes", f5a["rows"] is f5b["rows"])
import subprocess
spec3 = importlib.util.spec_from_file_location("hh_tui3", HARNESS)
f = importlib.util.module_from_spec(spec3)
spec3.loader.exec_module(f)
f.enter_workspace(WS)
os.chdir(WS)
open(os.path.join(WS, "a.txt"), "w").write("hello\n")
it = f.desk_queue("s9", "@SESSION s9 | look\n@PROBE /a.txt | Lines | 1-1", WS)
seen9 = []
with contextlib.redirect_stdout(io.StringIO()):
    st9 = f.desk_act(it, "y", stdout=subprocess.PIPE, progress=seen9.append)
o9 = f.desk_run_output(it)
check("a script run from the tab runs captured: its output is kept for the tab and the chat, none of it on the tab's screen", st9 == "ran" and any("hello" in l for l in o9), (st9, o9[-10:]))
check("each line of a captured run reaches the tab as it comes", any("hello" in l for l in seen9), seen9[-10:])
with contextlib.redirect_stdout(io.StringIO()):
    again = f.desk_act(it, "y", stdout=subprocess.PIPE)
check("an item that already ran is not run a second time (two tabs of one chat)", again == "taken", again)
import time as _t
it2 = f.desk_queue("s9", "@SESSION s9 | look again\n@PROBE /a.txt | Lines | 1-1", WS)
ok2 = f.desk_spawn_run(it2)
end2 = _t.time() + 90
while _t.time() < end2 and not os.path.exists(f.desk_result_path(it2)):
    _t.sleep(0.3)
live2 = open(f.desk_live_path(it2), encoding="utf-8").read() if os.path.exists(f.desk_live_path(it2)) else ""
check("a run from the tab is a process of its own (it outlives the tab): its output goes to a live file as it comes, and its result is recorded for the chat", ok2 and (f.load_json(f.desk_result_path(it2), {}) or {}).get("state") == "ran" and "hello" in live2, (ok2, live2[-300:]))
it3 = f.desk_queue("s9", "@SESSION s9 | slow one\n@PROBE /a.txt | Lines | 1-1", WS)
open(f.desk_live_path(it3), "w", encoding="utf-8").write("first line\n")
open(f.desk_result_path(it3) + ".claim", "w", encoding="utf-8").write(str(os.getpid()))
e3 = [e for e in f.desk_entries("s9", WS, {}) if e["key"] == "a:" + it3["id"]]
check("a run going shows as RUNNING with its output so far under it, and waits for no key", e3 and e3[0]["running"] and not e3[0]["waiting"] and "RUNNING" in plain(e3[0]["title"]) and any("first line" in plain(l) for l in e3[0]["out"]), e3 and (e3[0]["title"], e3[0]["out"]))
fr3 = f.desk_frame({"view": "both", "outputs": True, "follow": True, "anchor": None}, "s9", f.desk_entries("s9", WS, {}), 100, 30)
check("the bar says a run is going and that y and n wait for it", "y and n wait until it ends" in plain(fr3["bar"]), plain(fr3["bar"]))
os.environ["LLM_HARNESS_NO_REAL_TABS"] = "1"
check("under the suite runner no real desk tab opens", f.desk_open("s10", WS) is None)
print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
