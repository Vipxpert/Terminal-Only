# /llm_harness/tests/swarm_continue_test.py
"""An antigravity worker's loop (--swarm-run), run as the program against a fake agy: a run that ends with a harness script in the background, or before the worker reported, is continued with that script's output; it stops when the worker reported, is paused or was continued too often; and in stream-json mode one agy process gets the turns, resumed in a new one when it dies."""
import glob
import json
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-1200:])


def save(path, obj):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        json.dump(obj, f)


def write(path, text):
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)
    return path


def read_lines(path):
    if not os.path.exists(path):
        return []
    with open(path, encoding="utf-8") as f:
        return f.read().splitlines()


top = os.path.realpath(tempfile.mkdtemp(prefix="swarm-continue-"))
ws, wt, home, bin_dir = (os.path.join(top, n) for n in ("ws", "wt", "home", "bin"))
for d in (ws, wt, home, bin_dir):
    os.makedirs(d)
subprocess.run(["git", "init", "-q"], cwd=ws, check=True)
state = os.path.join(ws, ".git", "terminal-only")
swarm = os.path.join(state, "swarm")
os.makedirs(swarm)
calls = os.path.join(ws, "calls.txt")
agy_log = write(os.path.join(swarm, "w1.agy.log"), "I1213 session.go:221] Print mode: conversation=conv-123, sending message\n")
log = os.path.join(swarm, "w1.log")
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "LLM_HARNESS_SWARM", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
ENV["LLM_HARNESS_HOME"] = home


def fresh(*paths):
    for p in paths:
        if os.path.exists(p):
            os.remove(p)


def git_dir(name):
    """A stand-in for the worker's own git folder, where its harness runs are kept."""
    d = os.path.join(top, name)
    os.makedirs(os.path.join(d, "terminal-only", "runs"))
    return d


def roster(state_word="running", **more):
    save(os.path.join(state, "swarm.json"), {"w1": dict({"leader": "lead", "state": state_word, "host": "antigravity", "worktree": wt, "log": log, "host_log": agy_log}, **more)})


def spec(cmd, **more):
    save(os.path.join(swarm, "w1.run.json"), dict({"cmd": cmd, "cwd": wt, "log": log}, **more))


def loop(*args, **env):
    p = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--swarm-run", "w1"] + list(args), cwd=ws, env=dict(ENV, **env), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    return p.stdout.decode("utf-8", "replace")


fake = os.path.join(bin_dir, "fake_agy.py")
LOG_CALL = "import sys, json, os\nopen(sys.argv[1], 'a').write(repr(sys.argv[2:]) + '\\n')\nn = len(open(sys.argv[1]).read().splitlines())\n"
RUN_FILE = "json.dump({'id': 'P-%%d' %% (80 + n), 'output': %s, 'payload': pay}, open(os.path.join(%r, 'terminal-only', 'runs', '%%06d_P-%%d.json' %% (80 + n, 80 + n)), 'w'))\n"
FIRST = [sys.executable, fake, calls, "first"]
RESUME = {"LLM_HARNESS_SWARM_RESUME_CMD": '"%s" "%s" "%s" resume {session} {prompt}' % (sys.executable, fake, calls)}

write(fake, LOG_CALL + "print('root agent idle; waiting for 1 background task(s) to finish' if n < 3 else 'Done: reported to the leader.')\n")
roster()
spec(FIRST)
notes = loop(**RESUME)
lines = read_lines(calls)
check("a run that ends with a harness script in the background is resumed until a run ends normally", len(lines) == 3, (lines, notes))
check("the resume uses the conversation agy's log names", len(lines) > 1 and "'resume', 'conv-123'" in lines[1], lines)
check("and asks for the same script again, answered from its saved output", len(lines) > 1 and "word for word" in lines[1] and "@MESSAGE lead" in lines[1], lines)
check("each continue is noted", notes.count("[swarm-run] w1: its run ended with a harness script in the background") == 2, notes)

fresh(calls)
roster("paused")
notes = loop(**RESUME)
check("a worker that is no longer running is not continued, and the log says why", len(read_lines(calls)) == 1 and "not continued: the worker is paused" in notes, notes)

fresh(calls)
roster()
write(fake, "import sys\nopen(sys.argv[1], 'a').write('x\\n')\nprint('root agent idle; waiting for 2 background task(s) to finish')\n")
notes = loop(**RESUME)
check("it stops after 60 automatic continues", len(read_lines(calls)) == 61 and "stopped after 60 automatic continues" in notes, notes)

fresh(calls)
gd = git_dir("gd")
save(os.path.join(gd, "terminal-only", "runs", "000070_P-70.json"), {"id": "P-70", "output": "an older run"})
write(fake, LOG_CALL + "pay = ''\nif n == 1:\n    " + RUN_FILE % (repr("=== DIR LISTING ===\n  README.md"), gd) + "print('root agent idle; waiting for 1 background task(s) to finish' if n == 1 else 'Done.')\n")
roster(git_dir=gd)
notes = loop(**RESUME)
lines = read_lines(calls)
check("the continue prompt carries the output of the script that finished in the background", len(lines) == 2 and "P-81" in lines[1] and "README.md" in lines[1] and "word for word" not in lines[1], (lines, notes))

fresh(calls)
gd2 = git_dir("gd2")
write(fake, LOG_CALL + "pay = '@SESSION w1 | t\\n@HANDSHAKE' if n == 1 else '@MESSAGE lead | README title | wait none'\n" + RUN_FILE % (repr("=== CLAIMED: session w1"), gd2))
roster(git_dir=gd2)
notes = loop(**RESUME)
lines = read_lines(calls)
check("a run that ends silently before the worker reported is continued with its script's output", len(lines) == 2 and "P-81" in lines[1] and "before you reported back" in lines[1], (lines, notes))
check("and the loop stops once the worker has reported, saying so", "not continued: its run ended normally" in notes and "after it reported to lead" in notes, notes)

# the stream-json worker against a fake agy that speaks its protocol
gd3 = git_dir("gd3")
argv_log = os.path.join(ws, "stream_argv.txt")
stream_calls = os.path.join(ws, "stream_calls.txt")
fake_stream = write(os.path.join(bin_dir, "fake_agy_stream.py"), """import sys, json, os
calls, gd, argv_log = sys.argv[1:4]
open(argv_log, 'a').write(repr(sys.argv[4:]) + '\\n')
resumed = '--conversation' in sys.argv
for line in sys.stdin:
    msg = json.loads(line)['message']['content']
    open(calls, 'a').write(msg.replace('\\n', ' ') + '\\n')
    n = len(open(calls).read().splitlines())
    print(json.dumps({'event': 'init', 'conversation_id': 'conv-s'}), flush=True)
    if os.environ.get('FAKE_DIE_FIRST') == '1' and not resumed:
        sys.exit(3)
    pay = '@MESSAGE lead | done | wait none' if n >= 2 else '@HANDSHAKE'
    json.dump({'id': 'P-%d' % (90 + n), 'output': 'ok', 'payload': pay}, open(os.path.join(gd, 'terminal-only', 'runs', '%06d_P-%d.json' % (90 + n, 90 + n)), 'w'))
    print(json.dumps({'event': 'step_update', 'step_update': {'step_type': 'tool', 'state': 'DONE', 'tool_name': 'run_command', 'tool_info': {'parameters': {'CommandLine': 'harness %d' % n}, 'output': 'out %d' % n}}}), flush=True)
    print(json.dumps({'event': 'result', 'result': {'status': 'SUCCESS', 'response': 'turn %d' % n}}), flush=True)
""")


def stream(die):
    fresh(stream_calls, argv_log, *glob.glob(os.path.join(gd3, "terminal-only", "runs", "*.json")))
    roster(git_dir=gd3)
    spec([sys.executable, fake_stream, stream_calls, gd3, argv_log, "--log-file", agy_log, "-p", "the task prompt"], stream=True)
    return loop(FAKE_DIE_FIRST="1" if die else "0")


notes = stream(False)
msgs, argv = read_lines(stream_calls), read_lines(argv_log)
check("a stream worker gets the leader's prompt as its first turn, on one agy process in stream-json mode", len(msgs) == 2 and msgs[0] == "the task prompt" and len(argv) == 1 and "'--input-format', 'stream-json'" in argv[0] and "'-p'" not in argv[0], (msgs, argv, notes))
check("a turn that ends before the worker reported gets another, and the loop ends once it reported", len(msgs) > 1 and "not reported back to your leader lead" in msgs[1] and "done: it reported to lead" in notes, notes)
check("each command the worker ran and each turn's end go to its log", "[agy] run_command DONE: harness 1 -> out 1" in notes and "[agy] turn 2 ended (SUCCESS)" in notes, notes)
notes = stream(True)
argv = read_lines(argv_log)
check("when agy dies before the worker reported, its conversation is resumed in a new process", len(argv) == 2 and "'--conversation', 'conv-s'" in argv[1] and "is resumed in a new process (restart 1)" in notes and "done: it reported to lead" in notes, (argv, notes))

# a loop the desktop shell started (Windows) opens its own log and takes the worker's environment from the saved run
env_seen, shell_log = os.path.join(ws, "env_seen.txt"), os.path.join(ws, "shell_loop.log")
fake_env = write(os.path.join(bin_dir, "fake_env.py"), "import os\nopen(%r, 'w').write(os.environ.get('LLM_HARNESS_SWARM_WORKER', '') + '|' + os.environ.get('LEADER_ONLY_X', 'gone'))\nprint('Done.')\n" % env_seen)
roster()
spec([sys.executable, fake_env], log=shell_log, env={"LLM_HARNESS_SWARM_WORKER": "lead/w1"}, drop=["LEADER_ONLY_X"])
loop("--swarm-log", shell_log, LEADER_ONLY_X="1")
with open(os.path.join(swarm, "w1.run.json"), encoding="utf-8") as f:
    pid = json.load(f).get("pid")
check("a loop the desktop shell started writes its own log, records its pid, and takes the worker's environment", "started through the desktop shell" in "\n".join(read_lines(shell_log)) and isinstance(pid, int) and pid > 0 and read_lines(env_seen) == ["lead/w1|gone"], (read_lines(shell_log), pid, read_lines(env_seen)))

print("swarm continue: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
