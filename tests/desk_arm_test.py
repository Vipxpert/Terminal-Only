# /llm_harness/tests/desk_arm_test.py
"""Desk answer keys: a key typed in the first moment a script shows is not an answer to it, and the instant retry after a failed console run is offered only for programs that ask at the console, never after a harness refusal. The first part answers the given harness's desk tab at a pseudo-terminal as a person does; the rest calls harness.py's key guard and decoder with made-up clocks and is skipped for a program that is not harness.py."""
import os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-arm-home-")
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tty_answer as T  # noqa: E402

RESULTS = []
# Comment (constraint): the tab ignores a key within DESK_ARM_S (1.5s) of a script showing and within DESK_BURST_S (0.8s) of another key; the test waits longer than both instead of shortening them
ARM = 2.2
TAB_CHECKS = ["a terminal's mode report that ends in $y, read after the arm delay, is no answer", "a y typed right after another key is no answer", "a y pressed on its own after a pause is an answer, and the record says how its key came", "a frame reaches the terminal whole, its last row too"]


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-800:])


def tab_keys():
    # Comment: LLM_HARNESS_ROLE stands in for a recorded role, which the role gate asks of every session that changes something (PM-292); role_gate_test checks the gate itself
    base = dict({k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE", "CODEX_")) or k in ("LLM_HARNESS_SELF", "LLM_HARNESS_BIN")}, LLM_HARNESS_ROLE="developer")
    base.update(LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="arm-home-"), LLM_HARNESS_DESK_TEST_TAB="1", LLM_HARNESS_DESK_WAIT="0.3")
    ws = os.path.realpath(tempfile.mkdtemp(prefix="arm-tab-"))
    a = os.path.join(ws, "a.txt")
    with open(a, "w", newline="\n") as f:
        f.write("one\ntwo\n")

    def chat(lines):
        text = "@SESSION alpha | desk arm\n@WORKSPACE %s\n%s\n" % (ws, "\n".join(lines))
        p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=dict(base, CLAUDE_CODE_SESSION_ID="arm-host", LLM_HARNESS_NO_PROMPT="1"), cwd=ws, timeout=180)
        return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]

    chat(["@SCOPE desk arm | a.txt", "@TEXT_REPLACE /a.txt", "=== OLD ===", "two", "=== NEW ===", "TWO", "=== END ==="])
    s = T.Screen([sys.executable, HARNESS, "--workspace", ws, "--desk", "alpha"], base)
    try:
        # Comment (constraint): without Pygments a home's first tab offers to install it; n declines
        if s.wait_for(("Install it now with pip", "waits for you"), 15) == "Install it now with pip":
            s.press("n")
        shown = s.wait_for("waits for you", 15)
        s.pump(ARM)
        # Comment (constraint): each frame ends with the bar's last row and this mark, with no newline after them; a copy of the output that waits for a line to end kept both back, so the tab showed the last row of the frame before
        check(TAB_CHECKS[3], s.since().endswith("\x1b[?2026l"), repr(s.since()[-300:]))
        s.press("\x1b[?2026;2$y")
        s.pump(ARM)
        check(TAB_CHECKS[0], shown and open(a).read() == "one\ntwo\n" and "nothing waits for your answer" not in T.plain(s.since()), T.plain(s.since())[-600:])
        s.press("xy")
        s.pump(ARM)
        check(TAB_CHECKS[1], open(a).read() == "one\ntwo\n" and "nothing waits for your answer" not in T.plain(s.since()), T.plain(s.since())[-600:])
        s.press("y")
        s.wait_for("nothing waits for your answer", 30)
        s.pump(0.5)
        f = chat(["@LIST_DIR /"])
        # Comment: an edit the harness applies also writes the file's line-1 path header, so the content is matched after it
        check(TAB_CHECKS[2], open(a).read().endswith("\none\nTWO\n") and "approved with y in its desk tab (the key came" in f and "after the key before it" in f, (repr(open(a).read()), [l[:200] for l in f.splitlines() if "approved with y" in l] or f[-900:]))
    finally:
        s.close()


if T.AVAILABLE:
    tab_keys()
else:
    for name in TAB_CHECKS:
        T.no_screen(name)
# Comment: the key guard's and decoder's own checks on made-up clocks are the Rust test suite_ports_desk::desk_arm
print("desk arm: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
