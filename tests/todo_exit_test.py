# /llm_harness/tests/todo_exit_test.py
"""A chat's own 'Todo:' note that does not say when it is done is named by [TODO NO EXIT] with the edit to send; one with 'Done when:' is not, nor a note that is not a to-do, nor the user's notes."""
import os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "harness.py")
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
WS = tempfile.mkdtemp(prefix="harness-todo-exit-")
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def run(*lines):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [P: exit %d]" % COUNT[0], "@WORKSPACE " + WS, "@SESSION alpha | ship the bot"] + list(lines) + ["@LIST_DIR /"]) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def no_exit(out):
    return [l for l in out.split("\n") if l.startswith("[TODO NO EXIT]")]


def main():
    out = run("@NOTE_ADD own | Todo: deploy the bot", "@NOTE_ADD own | Decision: keep the bot", "@NOTE_ADD | Todo: the user's own list")
    ids = [l.split("[NOTE ADDED] ")[1].strip() for l in out.split("\n") if "[NOTE ADDED]" in l]
    todo, other, users = ids
    found = no_exit(run("@NOTE_LIST"))
    check("an own to-do with no exit is named, with the edit and the removal to send", len(found) == 1 and todo in found[0] and "@NOTE_EDIT %s" % todo in found[0] and "@NOTE_REMOVE %s" % todo in found[0], found or out[-2500:])
    check("a note that is not a to-do and the user's to-do are not", other not in "".join(found) and users not in "".join(found), found)
    out = run("@NOTE_EDIT %s Todo: deploy the bot. Done when: the bot answers on the live server" % todo)
    check("saying when it is done ends the nudge", not no_exit(out) and "[NOTE EDITED] " + todo in out, no_exit(out) or out[-2000:])
    print("todo exit: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
