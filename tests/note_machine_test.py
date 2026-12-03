# /llm_harness/tests/note_machine_test.py
"""Machine-note test for llm_harness: a G### note in the per-user machine_notes.md shows in the footer of chats in every project; '@NOTE_PIN G### machine current' limits it to the chats that exist now and '@NOTE_PIN G### machine' opens it to new chats again, switched live; @NOTE_LIST lists it."""
import os, subprocess, sys, tempfile, time

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
HOME = tempfile.mkdtemp(prefix="harness-machine-home-")
ENV = dict(os.environ, LLM_HARNESS_HOME=HOME)
WS1 = tempfile.mkdtemp(prefix="harness-machine-a-")
WS2 = tempfile.mkdtemp(prefix="harness-machine-b-")
MARK = "NOTE G001 (the user's, pinned to every chat on this machine"
RESULTS = []


def run(ws, session, *lines):
    head = ["@SESSION %s | machine notes" % session, "@WORKSPACE " + ws]
    p = subprocess.run([sys.executable, HARNESS], input="\n".join(head + list(lines) + [""]).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + out[-900:].replace("\n", "\n    "))


def main():
    for ws in (WS1, WS2):
        subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--compact", "off"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV)
    with open(os.path.join(HOME, "machine_notes.md"), "w", encoding="utf-8", newline="\n") as f:
        f.write("<!-- llm_harness_notes_next_id: 2 -->\n- [G001] [pin: *] Run harness scripts only.\n")
    out = run(WS1, "alpha", "@GREP nothing")
    check("a machine note shows in a chat of one project", MARK in out, out)
    out = run(WS2, "beta", "@GREP nothing")
    check("and in a chat of another project", MARK in out, out)
    time.sleep(1.1)
    out = run(WS1, "alpha", "@NOTE_PIN G001 machine current")
    check("pinning it to the chats that exist now needs no question", "[NOTE PINNED] G001" in out, out)
    time.sleep(1.1)
    out = run(WS2, "gamma", "@GREP nothing")
    check("a chat that appears later does not see it", "NOTE G001" not in out, out)
    out = run(WS2, "beta", "@GREP nothing")
    check("a chat that existed still sees it", MARK in out, out)
    run(WS1, "alpha", "@NOTE_PIN G001 machine")
    out = run(WS2, "gamma", "@GREP nothing")
    check("switching back to new chats too reaches the later chat at once", MARK in out, out)
    out = run(WS1, "alpha", "@NOTE_LIST G001")
    check("@NOTE_LIST shows the machine note", "[G001] [machine]" in out and "Run harness scripts only" in out, out)
    print("test workspaces: %s %s" % (WS1, WS2))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
