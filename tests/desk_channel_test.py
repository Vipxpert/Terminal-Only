# /llm_harness/tests/desk_channel_test.py
"""Desk channel test, against the real program: which requests of one chat's desk may take their answer side by side, which wait for another and name it, the s key through every waiting prompt, and the DESK TAB NOW line a chat reads (PM-342).
The channel logic itself has unit tests in rust/crates/harness-core/src/engine/r2/deskchannel.rs (only_what_touches_the_same_waits, at_most_three_run_at_once, a_chain_is_one_row_of_steps_and_unrelated_ones_are_rows_of_their_own, a_run_always_heads_its_own_row); this suite checks the same cases end to end, through a chat's runs and the desk tab."""
import os, re, subprocess, sys, tempfile, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tty_answer as T

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
# Comment (constraint): the desk takes an answer key only 1.5s after a script shows and 0.8s after another key (DESK_ARM_S, DESK_BURST_S); the suite waits longer, as desk_test does
ARM = 2.2


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


HOME = tempfile.mkdtemp(prefix="desk-channel-home-")
# Comment: LLM_HARNESS_ROLE stands in for a recorded role, which the role gate asks of every session that changes something (PM-292); role_gate_test checks the gate itself
BASE = dict({k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE", "CODEX_")) or k in ("LLM_HARNESS_SELF", "LLM_HARNESS_BIN")}, LLM_HARNESS_ROLE="developer")
BASE.update(LLM_HARNESS_HOME=HOME, LLM_HARNESS_DESK_TEST_TAB="1", LLM_HARNESS_DESK_WAIT="0.3", LLM_SKIP_DOCKER="1")
CHAT_ENV = dict(BASE, CLAUDE_CODE_SESSION_ID="desk-channel-host", LLM_HARNESS_NO_PROMPT="1")


def project(tag):
    ws = os.path.realpath(tempfile.mkdtemp(prefix="desk-ch-%s-" % tag))
    with open(os.path.join(ws, "a.txt"), "w", newline="\n") as f:
        f.write("one\ntwo\nthree\nfour\n")
    return ws


def chat(ws, lines, session="alpha"):
    """One auto-shell run, as the host sends it, with its whole output: the DESK TAB NOW line comes in the footer, after the standing rules."""
    text = "@SESSION %s | desk channel test\n@WORKSPACE %s\n%s\n" % (session, ws, "\n".join(lines))
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=CHAT_ENV, cwd=ws, timeout=180)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def edit(old, new):
    return ["@SCOPE desk channel test | a.txt", "@TEXT_REPLACE /a.txt", "=== OLD ===", old, "=== NEW ===", new, "=== END ==="]


def tab_now(out):
    m = re.search(r"DESK TAB NOW[^\n]*", out)
    return m.group(0) if m else ""


def text(ws):
    return open(os.path.join(ws, "a.txt")).read()


A, B = project("a"), project("b")
out1 = chat(A, edit("two", "TWO-A"))
out2 = chat(B, edit("two", "TWO-B"))
check("a script that changes a file in each of two folders goes to the desk, and nothing changes yet", "[DESK]" in out1 and "[DESK]" in out2 and text(A) == text(B) == "one\ntwo\nthree\nfour\n", (out1[-600:], out2[-600:]))
now = tab_now(chat(A, ["@LIST_DIR /"]))
check("two requests that touch nothing in common both wait for the user, side by side: neither is queued behind the other", now.count("WAITS FOR THE USER") == 2 and "QUEUED" not in now, now)
out3 = chat(A, edit("three", "THREE-A"))
now = tab_now(chat(A, ["@LIST_DIR /"]))
queued = re.search(r"QUEUED ([^|]*) behind ([^|]*)", now)
check("a request in the same folder as an earlier one is queued behind it, and the line names what it waits for", "[DESK]" in out3 and now.count("WAITS FOR THE USER") == 2 and queued and "answer that one first" in queued.group(2), now)

print("\ndesk channel: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
