# /llm_harness/tests/commands_test.py
"""Command-list test for llm_harness: the footer prints no list of commands, only a pointer to @HELP COMMANDS, which gives the full list; @HELP <name> prints the lines of that command only, not every line that mentions it."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
WS = tempfile.mkdtemp(prefix="harness-commands-")
RESULTS = []
STEP = [0]


def run(session, *lines):
    STEP[0] += 1
    head = ["@SCRIPT [P: step %d]" % STEP[0]] + (["@SESSION " + session] if session else []) + ["@WORKSPACE " + WS]
    p = subprocess.run([sys.executable, HARNESS], input="\n".join(head + list(lines) + [""]).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def commands_line(out):
    return ([l for l in out.splitlines() if l.startswith("[L1-Commands]")] or [""])[-1]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + out[-700:].replace("\n", "\n    "))


def main():
    with open(os.path.join(WS, "a.txt"), "w") as f:
        f.write("some text here\n")
    out = run(None, "@GREP some text")
    check("without a session the footer lists no commands", commands_line(out) == "" and "@SCRIPT @WORKSPACE" not in out, out[-1500:])
    out = run("alpha | look around", "@GREP some text")
    check("a chat's footer lists no commands either", commands_line(out) == "" and "every command: @HELP COMMANDS" in out, out[-1500:])
    out = run("alpha | look around", "@HELP COMMANDS")
    check("@HELP COMMANDS prints the full list", "=== HELP: all commands ===" in out and "@CAMPAIGN_END" in out.split("=== HELP: all commands ===")[1].split("===")[0], out)
    out = run("alpha | look around", "@HELP LIST_RECURSIVE")
    body = out.split("=== HELP: @LIST_RECURSIVE ===")[1].split("===")[0]
    check("@HELP prints the lines of that command, not every line that mentions it", "@LIST_RECURSIVE /<path>" in body and "@ATTACH" not in body and "| depth N" in body, body)
    out = run("alpha | look around", "@HELP GREP")
    body = out.split("=== HELP: @GREP ===")[1].split("===")[0]
    check("@HELP GREP keeps its notes and leaves out other commands' lines", "@GREP <text>" in body and "@ATTACH" not in body and "| depth N" in body, body)
    out = run("alpha | look around", "@HELP NO_SUCH_THING")
    check("an unknown name points to @HELP COMMANDS", "no directive named @NO_SUCH_THING" in out and "@HELP COMMANDS lists every directive" in out, out)
    print("test workspace: " + WS)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
