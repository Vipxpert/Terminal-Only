# /llm_harness/tests/menu_surgery_test.py
"""Menu 7's item 6 steps session surgery off -> shadow -> on -> off, apart from item 5 (the experimental context mode), which it never touches. Uses the given harness's menu at a pseudo-terminal as a person does: a project folder pasted at the first menu, then 7 and the item numbers, each value read off the settings screen."""
import os
import re
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tty_answer as T  # noqa: E402

RESULTS = []
CHECKS = ["item 6 steps from the default shadow to on, off, then shadow", "item 6 leaves the experimental context mode alone", "item 5 switches the experimental context mode on", "and leaves session surgery where it was"]


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-600:])


def values(screen):
    """The settings the screen last drew: session surgery and the experimental context mode."""
    text = T.plain(screen)
    surgery = re.findall(r"6\) session surgery[^\n]*?: (OFF|SHADOW|ON)\b", text)
    context = re.findall(r"5\) experimental context mode[^\n]*?: (ON|OFF)\s*$", text, re.M)
    return (surgery[-1] if surgery else None), (context[-1] if context else None)


if not T.AVAILABLE:
    for name in CHECKS:
        T.no_screen(name)
    sys.exit(0)
env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE", "CODEX_")) or k in ("LLM_HARNESS_SELF", "LLM_HARNESS_BIN")}
env["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="menu-surgery-")
ws = tempfile.mkdtemp(prefix="menu-surgery-ws-")
# Comment (constraint): harness.py is its own numbered menu; the Rust engine's menu is harness-cli's llm_harness, a different arrow-key screen (Projects > Add a project, under the CLI redesign), which these numbered steps cannot drive
if os.path.basename(HARNESS) != "harness.py":
    for name in CHECKS:
        print("SKIP %s: the Rust menu (harness-cli) is an arrow-key screen, not menu 7's numbered items; its settings need checks of their own" % name)
    sys.exit(0)
s = T.Screen([sys.executable, HARNESS], env)
try:
    s.wait_for("choose:", 20)
    # Comment: the menu reads whole lines; a folder path typed at the first menu opens that project
    s.press(ws + "\r")
    s.wait_for("7) settings", 20)
    s.press("7\r")
    s.wait_for("6) session surgery", 20)
    s.pump(0.5)
    seen = []
    for _ in range(3):
        s.press("6\r")
        s.wait_for("6) session surgery", 20)
        s.pump(0.5)
        seen.append(values(s.since())[0])
    surgery, context = values(s.since())
    check(CHECKS[0], seen == ["ON", "OFF", "SHADOW"], seen)
    check(CHECKS[1], context == "OFF", T.plain(s.since())[-800:])
    s.press("5\r")
    s.wait_for("6) session surgery", 20)
    s.pump(0.5)
    surgery, context = values(s.since())
    check(CHECKS[2], context == "ON", T.plain(s.since())[-800:])
    check(CHECKS[3], surgery == "SHADOW", surgery)
finally:
    s.close()
print("menu surgery: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
