# /llm_harness/tests/context_inspector_test.py
"""Context inspector test for llm_harness: @CONTEXT lists, after the footer, each note, standing rule and verdict this run sent the chat or held back, with the reason (another chat's note, a brief, a verdict over code the run read), and prints nothing without it."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-2000:].replace("\n", "\n    "))


def run(ws, session, *lines):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [C: context %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION %s | %s work" % (session, session)] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def main():
    ws = tempfile.mkdtemp(prefix="harness-context-")
    with open(os.path.join(ws, "a.py"), "w", newline="\n") as f:
        f.write("def work():\n    return 1\n")
    run(ws, "alpha", "@NOTE_ADD SHORT-PART || LONG-DETAIL", "@NOTE_ADD pin beta | FOR-BETA-ONLY", "@NOTE_ADD own | Todo: ALPHA-TODO", "@VERDICT /a.py | clean | nothing to change")
    out = run(ws, "alpha", "@LIST_DIR /")
    check("without @CONTEXT nothing extra prints", "=== CONTEXT" not in out, out)
    out = run(ws, "alpha", "@PROBE /a.py | Scope | work", "@CONTEXT")
    tail = out.split("=== CONTEXT", 1)[-1]
    check("@CONTEXT prints its list after the footer", "=== CONTEXT (what this run sent this chat" in out and out.index("=== CONTEXT") > out.index("NEXT SCRIPT NUMBER"), out)
    check("a note pinned to another chat is listed as held back, with the chat it is for", "held back note" in tail and "pinned to other chats (beta)" in tail, tail)
    check("in a compact run the user's notes and unchanged rules are listed as held back, with why", "held back note N001: compact L1 keeps the user's notes out until @L1_REFRESH" in tail and "unchanged since its last full print" in tail, tail)
    check("the chat's own to-do is named as its own", "this chat's own to-do" in tail, tail)
    check("a verdict over code the run read is listed with why", "shown     verdict /a.py: covers code this run read" in tail, tail)
    check("the chat's own session line is listed", "shown     session alpha: this chat's own session line" in tail, tail)
    out = run(ws, "alpha", "@L1_REFRESH test | High", "@CONTEXT")
    tail = out.split("=== CONTEXT", 1)[-1]
    check("after a refresh a note with a brief says only the brief was sent", "shown     note N001: the user's, brief, the rest via @RULE_GO note/N001 1" in tail, tail)
    check("and the rules are listed as sent in full", "shown     rule [L1-Scope]: in full" in tail, tail)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
