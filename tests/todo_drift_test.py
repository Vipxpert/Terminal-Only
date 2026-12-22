# /llm_harness/tests/todo_drift_test.py
"""To-do drift test for llm_harness: a chat's own 'Todo:' note written under one session aim is named by [TODO BEHIND] on every run after the aim changes, until the chat edits it; a note from before the check, a note that is not a to-do and the user's notes never trigger it."""
import json, os, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
DROP = ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID", "OPENCODE_SESSION_ID")
ENV = {k: v for k, v in os.environ.items() if k not in DROP}
WS = tempfile.mkdtemp(prefix="harness-todo-drift-")
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def run(aim, *lines):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [P: drift %d]" % COUNT[0], "@WORKSPACE " + WS, "@SESSION alpha | " + aim] + list(lines) + ["@LIST_DIR /"]) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def behind(out):
    return [l for l in out.split("\n") if l.startswith("[TODO BEHIND]")]


def main():
    out = run("host on vercel", "@NOTE_ADD own | Todo: deploy to vercel", "@NOTE_ADD own | Decision: keep the bot", "@NOTE_ADD | Todo: the user's own list")
    ids = [l.split("[NOTE ADDED] ")[1].strip() for l in out.split("\n") if "[NOTE ADDED]" in l]
    todo, other, users = ids
    check("an own to-do under an unchanged aim says nothing", not behind(run("host on vercel")), out)
    b = behind(run("host on railway"))
    check("after the aim changes, the own to-do is named with both aims", len(b) == 1 and todo in b[0] and "host on vercel" in b[0] and "host on railway" in b[0] and "@NOTE_EDIT " + todo in b[0], b)
    check("it stays on the next run until the note is edited", len(behind(run("host on railway"))) == 1)
    check("a note that is not a to-do and the user's to-do never trigger it", other not in "".join(b) and users not in "".join(b), b)
    out = run("host on railway", "@NOTE_EDIT %s Todo: deploy to railway" % todo)
    check("editing the to-do brings it in step at once", not behind(out) and "[NOTE EDITED] " + todo in out, out)
    check("and it stays quiet afterwards", not behind(run("host on railway")))
    path = os.path.join(WS, MEMORY_DIR, "sessions.json")
    with open(path, encoding="utf-8") as f:
        reg = json.load(f)
    reg["alpha"].pop("todo_aim", None)
    with open(path, "w", encoding="utf-8") as f:
        json.dump(reg, f)
    check("a to-do written before the check takes the current aim silently", not behind(run("host on fly")))
    check("and is named after the next aim change", len(behind(run("host on oracle"))) == 1)
    print("test workspace: " + WS)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
