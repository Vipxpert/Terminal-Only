# /llm_harness.swarm-readme-intro-desk-suites/tests/desk_arm_test.py
"""Desk answer keys: a key typed in the first moment a script shows is not an answer to it, and the instant retry after a failed console run is offered only for programs that ask at the console, never after a harness refusal."""
import os, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-arm-home-")
sys.path.insert(0, os.path.dirname(HARNESS))
try:
    import harness as hh  # noqa: E402
except ImportError:
    print("SKIP desk arm (in-process; the Rust test suite_ports_desk::desk_arm has these checks)")
    sys.exit(0)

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
def feed(stream, gaps=()):
    """Every key the desk reads from stream, its characters arriving together except at the indexes in gaps, where a pause outlasts the reader's wait."""
    chars, gaps, keys, seqs = list(stream), set(gaps), [], []

    def nxt(_wait):
        at = len(stream) - len(chars)
        if not chars or at in gaps:
            gaps.discard(at)
            return None
        return chars.pop(0)
    while chars:
        seq = hh.desk_key_assemble(chars.pop(0), nxt)
        seqs.append(seq)
        keys.append(hh.desk_key_decode(seq))
    return keys, seqs


keys, seqs = feed("\x1b[?2026;2$y")
check("a terminal mode report ending in $y is read whole and gives no y", "y" not in keys and seqs == ["\x1b[?2026;2$y"], (keys, seqs))
keys, seqs = feed("\x1b]11;rgb:1e1e/1e1e/1e1e\x1b\\")
check("a colour reply (OSC) is read whole and gives no key", keys == [None], (keys, seqs))
keys, seqs = feed("\x1b[A\x00H\x1bOHy\x1b[5~")
check("arrows, Windows pairs, SS3 keys, y and page keys still read", keys == ["up", "up", "home", "y", "pgup"], (keys, seqs))
check("a lone Escape is Escape", feed("\x1b")[0] == ["esc"])
keys, seqs = feed("\x1b[?2026;2$y", gaps={7})
check("a reply cut by a pause can still end in a y (the reader cannot know)", "y" in keys, (keys, seqs))
hh.desk_note_raw(";", None, 200.0)
hh.desk_note_raw("y", "y", 200.05)
check("so input the desk takes as no key still counts as the input before an answer", hh.DESK_RAW["prev"] == 200.0 and hh.desk_key_too_soon(dict(st, _prev_typed=hh.DESK_RAW["prev"]), 200.05))
it3 = {"id": "x-3"}
hh.desk_mark_answer(it3, {"_armed_at": 195.0}, 200.06)
check("the answer record lists the console input that came before the key", "the console's input before it: ';' 0.1s before" in it3["answered"], it3["answered"])
check("a script that starts with a commit block gets the workspace line first, so the block stays whole", hh.desk_script("@GIT_COMMIT fix: x\n/a.py\n@END_GIT_COMMIT", "W").split("\n")[:2] == ["@WORKSPACE W", "@GIT_COMMIT fix: x"])
check("after a @SESSION header it goes second", hh.desk_script("@SESSION s | x\n@GIT_STATUS", "W").split("\n")[1] == "@WORKSPACE W")
hh.desk_note_raw("x", "x", 300.0)
hh.desk_note_raw("y", "y", 305.0)
hh.desk_note_raw("y", "y", 305.4)
check("a y pressed again keeps the time of the input before the first y, so it is not taken for typing", hh.DESK_RAW["prev"] == 300.0, hh.DESK_RAW["prev"])
hh.desk_note_raw(";", None, 306.0)
hh.desk_note_raw("y", "y", 306.1)
check("a y right after other input is still input after input", hh.DESK_RAW["prev"] == 306.0, hh.DESK_RAW["prev"])
check("an ssh login the server closed (a missed password) gets the retry", hh.desk_retry_fits(ssh, ["Connection closed by 192.168.50.30 port 22", "-> exited with code 1"]))
now = 1000.0
check("an ignored key says why: the window came to the front just now", "came to the front 0.3s ago" in hh.desk_too_soon_reason({"_armed_for": "x", "_armed_at": 900, "_front_at": now - 0.3, "_prev_typed": 0}, now))
check("an ignored key says why: another key just before it", "another key came 0.2s before it" in hh.desk_too_soon_reason({"_armed_for": "x", "_armed_at": 900, "_front_at": 900, "_prev_typed": now - 0.2}, now))
check("an ignored key says why: the window is not in front", "not the one in front" in hh.desk_too_soon_reason({"_armed_for": "x", "_armed_at": 900, "_front_at": None, "_prev_typed": 0}, now))
check("a key the desk takes has no reason", hh.desk_too_soon_reason({"_armed_for": "x", "_armed_at": 900, "_front_at": 900, "_prev_typed": 0}, now) == "")
print("desk arm: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
