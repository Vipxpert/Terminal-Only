# /llm_harness/tests/hang_guard_test.py
"""2026-12-19: a terminal run in another project stood still after its footer's CAMPAIGN line with nothing saying where. run_capped stops a command and the children it started at its limit (git's network calls use it), a terminal run still going after a while names where it waits, and a campaign legend written after a description keeps its own words. The hang note and the legends are checked by running the given harness (the note at a pseudo-terminal); run_capped is checked in-process on harness.py only."""
import io
import json
import os
import subprocess
import sys
import tempfile
import time

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="hang-guard-home-")
for k in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "LLM_HARNESS_NO_PROMPT"):
    os.environ.pop(k, None)
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tty_answer as T  # noqa: E402

RESULTS = []
STEP = [0]


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-900:])


def script(ws, *lines):
    STEP[0] += 1
    return ("\n".join(["@SCRIPT [R: step %d]" % STEP[0], "@WORKSPACE " + ws, "@SESSION hang | hang guard"] + list(lines)) + "\n").encode("utf-8")


def memory(ws):
    return next((os.path.join(ws, d) for d in (".terminal-only", ".llm_harness") if os.path.isdir(os.path.join(ws, d))), os.path.join(ws, ".terminal-only"))


hws = tempfile.mkdtemp(prefix="hang-guard-note-")
slow = lambda: script(hws, "@WAIT_MSG inbox | 4")
# Comment: LLM_HARNESS_HANG_NOTE sets the seconds before the note (default 60); a 4-second wait outlasts a 1-second setting
env = dict(os.environ, LLM_HARNESS_HANG_NOTE="1")
piped = subprocess.run([sys.executable, HARNESS], input=slow(), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env, timeout=120).stdout.decode("utf-8", "replace")
check("no hang note when the output is not a terminal", "STILL RUNNING" not in piped and "no message for hang" in piped, piped[-600:])
note_checks = ["a terminal run still going says once where it waits", "and the place it names is a real one"]
if T.AVAILABLE:
    rc, note, given = T.run_answering([sys.executable, HARNESS], slow(), [], env, timeout=60)
    check(note_checks[0], note.count("[STILL RUNNING after 1s] the harness is waiting in") == 1, note[-800:])
    # Comment: harness.py names its own stack (it reads the main thread's frames); the Rust engine cannot read another thread's stack and says 'an unknown place' (its verdict logs this gap)
    check(note_checks[1], "waiting in an unknown place" not in note, [l for l in note.splitlines() if "STILL RUNNING" in l])
else:
    for name in note_checks:
        T.no_terminal(name, "the note shows only when the output is a terminal")

ws = tempfile.mkdtemp(prefix="hang-guard-ws-")
subprocess.run(["git", "init", "-q", ws], check=True)
out = subprocess.run([sys.executable, HARNESS], input=script(ws, "@CAMPAIGN demo | Port it | ported = done; partial = some"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120).stdout.decode("utf-8", "replace")
try:
    camp = json.load(open(os.path.join(memory(ws), "verdicts.json")))["campaigns"]["demo"]
except (OSError, ValueError, KeyError) as e:
    camp = {"error": repr(e), "out": out[-600:]}
check("@CAMPAIGN with a description stores the words apart from it", sorted(camp.get("legend") or []) == ["partial", "ported"] and camp.get("about") == "Port it", camp)
# Comment: an older verdicts.json kept the description inside the first legend word ('<about> | <word>'); the footer must still read the words without it
ows = tempfile.mkdtemp(prefix="hang-guard-old-")
subprocess.run([sys.executable, HARNESS], input=script(ows, "@LIST_DIR /"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
with open(os.path.join(memory(ows), "verdicts.json"), "w") as f:
    json.dump({"campaigns": {"demo": {"legend": {"Port harness.py to Rust | ported": "fully ported", "partial": "logged gaps"}}}, "verdicts": {}}, f)
with open(os.path.join(ows, "a.txt"), "w") as f:
    f.write("x\n")
# Comment (decision): the footer's CAMPAIGN line reads the same whether or not the description was split off, so the legend's words are read where a verdict is checked against them: a word outside them is noted with the legend's words, a word inside them is not
out = subprocess.run([sys.executable, HARNESS], input=script(ows, "@VERDICT /a.txt | bogus | n", "@VERDICT /a.txt | ported | n"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120).stdout.decode("utf-8", "replace")
notes = [l.strip() for l in out.splitlines() if "is not a word of any active campaign's legend" in l]
check("an older legend's words are read without its description", len(notes) == 1 and "'bogus'" in notes[0] and "(demo: ported, partial)" in notes[0], notes or out[-800:])

try:
    sys.path.insert(0, os.path.dirname(HARNESS))
    import harness as hh  # noqa: E402
except ImportError:
    print("SKIP run_capped's limit on a command and its children (run_capped): it calls harness.py's function")
    print("hang guard: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)
g = hh.run_git.__globals__


# a command whose child keeps the output open long after the limit
pidfile = os.path.join(tempfile.mkdtemp(prefix="hang-guard-"), "child.pid")
child = "import os,time; open(%r,'w').write(str(os.getpid())); time.sleep(60)" % pidfile
parent = "import subprocess,sys,time; subprocess.Popen([sys.executable,'-c',%r]); print('started', flush=True); time.sleep(60)" % child
t0 = time.time()
rc, out, err = g["run_capped"]([sys.executable, "-c", parent], 2)
took = time.time() - t0
check("run_capped stops at its limit although a child holds the output", rc is None and took < 15, "rc=%r took=%.1fs" % (rc, took))
check("what the command printed before the limit is kept", "started" in out, out)
time.sleep(0.5)
# a sandbox whose first process does not reap orphans keeps the killed child as a zombie, which is stopped
cpid = open(pidfile).read().strip()
try:
    gone = open("/proc/%s/stat" % cpid).read().split(")")[-1].split()[0] in ("Z", "X")
except OSError:
    gone = True
check("the child it started is stopped too", gone)
rc, out, err = g["run_capped"]([sys.executable, "-c", "import sys; print('ok'); sys.stderr.write('warn'); sys.exit(3)"], 10)
check("a command that ends in time gives its exit code, output and errors", (rc, out.strip(), err.strip()) == (3, "ok", "warn"), (rc, out, err))

print("hang guard: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
