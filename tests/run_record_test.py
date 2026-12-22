# /llm_harness/tests/run_record_test.py
"""Run-record test for llm_harness: a script's @RUN commands and exit codes are kept in its journal record and shown by @HISTORY as its checks, a script with edits and no @RUN says none ran, and a session with no script for days is marked IDLE in the sessions list."""
import json, os, subprocess, sys, tempfile, time
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
WS = tempfile.mkdtemp(prefix="harness-runrec-")
RESULTS = []


def run(session, *lines):
    head = ["@SESSION %s | run records" % session, "@WORKSPACE " + WS]
    p = subprocess.run([sys.executable, HARNESS], input="\n".join(head + list(lines) + [""]).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + out[-900:].replace("\n", "\n    "))


def tr(old, new):
    return ["@TEXT_REPLACE /a.txt", "=== OLD ===", old, "=== NEW ===", new, "=== END ==="]


def main():
    with open(os.path.join(WS, "a.txt"), "w") as f:
        f.write("one\n")
    run("alpha", "@SCOPE a | a.txt", *tr("one", "two"), "@RUN echo checked")
    run("alpha", *tr("two", "three"))
    out = run("alpha", "@HISTORY alpha")
    hist = out.split("=== HISTORY")[-1]
    check("@HISTORY shows the checks a script ran after its edits", "echo checked -> exit 0" in hist and "OUTDATED: files changed since by" in hist, out)
    check("a script with edits and no @RUN says none ran", "none run in this script" in hist, out)
    run("beta", "@GREP three")
    path = os.path.join(WS, MEMORY_DIR, "sessions.json")
    with open(path) as f:
        reg = json.load(f)
    reg["beta"]["last_active"] = time.time() - 5 * 86400
    with open(path, "w") as f:
        json.dump(reg, f)
    out = run("alpha", "@SESSIONS")
    check("a session with no script for days is marked IDLE", "IDLE" in out, out)
    out = run("alpha", "@RUN python3 -c \"print('A' * 450 + 'END')\"")
    check("a @RUN line cut at 400 characters says how much it lost", "...[53 more characters on this line" in out, out)
    print("test workspace: " + WS)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
