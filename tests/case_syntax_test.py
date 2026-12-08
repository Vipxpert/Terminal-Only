# /llm_harness/tests/case_syntax_test.py
"""Case syntax test for llm_harness: @HELP CASE and @HELP L1-<rule> print the syntax of the commands they name, once per rules window per session (later openings name them instead), again after a full rules print, and every time without a session."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
WS = tempfile.mkdtemp(prefix="harness-casesyntax-")
RESULTS = []
STEP = [0]
SYN = "syntax of the commands named above"
AGAIN = "syntax already printed in this rules window:"


def run(session, *lines):
    STEP[0] += 1
    head = ["@SCRIPT [P: step %d]" % STEP[0]] + (["@SESSION " + session] if session else []) + ["@WORKSPACE " + WS]
    p = subprocess.run([sys.executable, HARNESS], input="\n".join(head + list(lines) + [""]).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + out[-1500:].replace("\n", "\n    "))


def body(out, head):
    return out.split(head)[1].split("\n===")[0] if head in out else ""


def main():
    with open(os.path.join(WS, "a.txt"), "w") as f:
        f.write("text\n")
    run("alpha | cases", "@LIST_DIR /")
    out = run("alpha | cases", "@HELP CASE knowledge")
    b = body(out, "=== CASE knowledge")
    check("a case prints the syntax of the commands it names", SYN in b and "\n  @NOTE_ADD" in b, out)
    check("commands of the [L1-Syntax] line are left out", "\n  @GREP <text>" not in b, b)
    out = run("alpha | cases", "@HELP CASE knowledge")
    b = body(out, "=== CASE knowledge")
    check("a second opening in the same rules window names them instead", SYN not in b and AGAIN in b and "@NOTE_ADD" in b.split(AGAIN)[1], b)
    out = run("alpha | cases", "@HELP CASE handover")
    b = body(out, "=== CASE handover")
    check("another case prints only the commands not printed yet", SYN in b and "\n  @UNCLAIM" in b and "\n  @SPLIT" in b and "\n  @NOTE_ADD" not in b, b)
    out = run("alpha | cases", "@HELP L1-Script")
    b = body(out, "=== HELP: L1-SCRIPT (full rule)")
    check("a rule printed in full prints its commands' syntax too", SYN in b and "\n  @REDO" in b, out)
    run("alpha | cases", "@L1_REFRESH test of a full print | High")
    out = run("alpha | cases", "@HELP CASE knowledge")
    b = body(out, "=== CASE knowledge")
    check("after a full rules print the syntax comes back", SYN in b and "\n  @NOTE_ADD" in b, b)
    out = run(None, "@HELP CASE knowledge")
    out2 = run(None, "@HELP CASE knowledge")
    check("without a session every opening prints the syntax", SYN in body(out, "=== CASE knowledge") and SYN in body(out2, "=== CASE knowledge"), out2)
    run("beta | done", "@LIST_DIR /")
    first = body(run("beta | done", "@HELP CASE done"), "=== CASE done")
    again = body(run("beta | done", "@HELP CASE done"), "=== CASE done")
    tail = again.split(AGAIN)[1].split("\n")[0] if AGAIN in again else ""
    check("a command with no card line (@PLAYBOOK) is never named as already printed", "\n  @STEWARD" in first and "@STEWARD" in tail and "@PLAYBOOK" not in tail, first + "\n---\n" + again)
    print("test workspace: " + WS)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
