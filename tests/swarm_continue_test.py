# /llm_harness/tests/swarm_continue_test.py
"""Antigravity trial 2026-12-13: agy -p ends a run while the worker's harness script runs in the background, so an antigravity worker runs under the harness's --swarm-run loop, which resumes its conversation after each such run (the same script sent again is answered from its saved output) and stops when a run ends normally, the worker is no longer running, or after SWARM_CONTINUE_MAX continues; other hosts start directly."""
import json
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="swarm-continue-home-")
sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402

RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-600:])


ws = tempfile.mkdtemp(prefix="swarm-continue-ws-")
subprocess.run(["git", "init", "-q"], cwd=ws, check=True)
start = os.getcwd()
hh.enter_workspace(ws)
os.makedirs(os.path.join(hh.SHARED_DIR, "swarm"), exist_ok=True)
calls = os.path.join(ws, "calls.txt")
fake = os.path.join(tempfile.mkdtemp(prefix="swarm-continue-bin-"), "fake_agy.py")
with open(fake, "w", encoding="utf-8") as f:
    f.write("import sys\nopen(sys.argv[1], 'a').write(repr(sys.argv[2:]) + '\\n')\n"
            "n = len(open(sys.argv[1]).read().splitlines())\n"
            "print('root agent idle; waiting for 1 background task(s) to finish' if n < 3 else 'Done: reported to the leader.')\n")
agy_log = os.path.abspath(os.path.join(hh.SHARED_DIR, "swarm", "w1.agy.log"))
with open(agy_log, "w", encoding="utf-8") as f:
    f.write("I1213 session.go:221] Print mode: conversation=conv-123, sending message\n")
log = os.path.abspath(os.path.join(hh.SHARED_DIR, "swarm", "w1.log"))
wt = tempfile.mkdtemp(prefix="swarm-continue-wt-")


def roster(state="running"):
    hh.save_json(hh.swarm_path(), {"w1": {"leader": "lead", "state": state, "host": "antigravity", "worktree": wt, "log": log, "host_log": agy_log}})


def run_loop():
    import io
    from contextlib import redirect_stdout
    old, buf = sys.argv, io.StringIO()
    sys.argv = ["harness.py", "--workspace", ws, "--swarm-run", "w1"]
    try:
        with redirect_stdout(buf):
            hh.swarm_run_cli()
    finally:
        sys.argv = old
        os.chdir(ws)
    return buf.getvalue()


os.environ["LLM_HARNESS_SWARM_RESUME_CMD"] = '"%s" "%s" "%s" resume {session} {prompt}' % (sys.executable, fake, calls)
roster()
hh.save_json(hh.swarm_run_path("w1"), {"cmd": [sys.executable, fake, calls, "first"], "cwd": wt, "log": log})
notes = run_loop()
lines = open(calls).read().splitlines()
check("a run that ends with a harness script in the background is resumed until a run ends normally", len(lines) == 3, lines)
check("the resume uses the conversation agy's log names", "'resume', 'conv-123'" in lines[1] if len(lines) > 1 else False, lines)
check("and asks for the same script again, answered from its saved output", "word for word" in lines[1] and "@MESSAGE lead" in lines[1] if len(lines) > 1 else False, lines)
check("each continue is noted (in the worker's log, which is the loop's output)", notes.count("[swarm-run] w1: its run ended with a harness script in the background") == 2, notes)

os.remove(calls)
roster("paused")
notes = run_loop()
check("a worker that is no longer running is not continued, and the worker's log says why", len(open(calls).read().splitlines()) == 1 and "not continued: the worker is paused" in notes, notes)

os.remove(calls)
roster()
hh.SWARM_CONTINUE_MAX = 1
with open(fake, "w", encoding="utf-8") as f:
    f.write("import sys\nopen(sys.argv[1], 'a').write('x\\n')\nprint('root agent idle; waiting for 2 background task(s) to finish')\n")
notes = run_loop()
check("it stops after SWARM_CONTINUE_MAX continues", len(open(calls).read().splitlines()) == 2 and "stopped after 1 automatic continues" in notes, notes)

os.remove(calls)
hh.SWARM_CONTINUE_MAX = 60
gd = tempfile.mkdtemp(prefix="swarm-continue-gd-")
os.makedirs(os.path.join(gd, "llm_harness", "runs"))
with open(fake, "w", encoding="utf-8") as f:
    f.write("import sys, json, os\nopen(sys.argv[1], 'a').write(repr(sys.argv[2:]) + '\\n')\n"
            "n = len(open(sys.argv[1]).read().splitlines())\n"
            "if n == 1:\n"
            "    json.dump({'id': 'P-77', 'output': '=== DIR LISTING ===\\n  README.md'}, open(os.path.join(%r, 'llm_harness', 'runs', '000077_P-77.json'), 'w'))\n"
            "print('root agent idle; waiting for 1 background task(s) to finish' if n == 1 else 'Done.')\n" % gd)
with open(os.path.join(gd, "llm_harness", "runs", "000070_P-70.json"), "w") as f:
    json.dump({"id": "P-70", "output": "an older run"}, f)
hh.save_json(hh.swarm_path(), {"w1": {"leader": "lead", "state": "running", "host": "antigravity", "worktree": wt, "log": log, "host_log": agy_log, "git_dir": gd}})
run_loop()
lines = open(calls).read().splitlines()
check("the continue prompt carries the output of the script that finished in the background", len(lines) == 2 and "P-77" in lines[1] and "README.md" in lines[1] and "word for word" not in lines[1], lines)

os.remove(calls)
gd2 = tempfile.mkdtemp(prefix="swarm-continue-gd2-")
os.makedirs(os.path.join(gd2, "llm_harness", "runs"))
with open(fake, "w", encoding="utf-8") as f:
    f.write("import sys, json, os\nopen(sys.argv[1], 'a').write(repr(sys.argv[2:]) + '\\n')\n"
            "n = len(open(sys.argv[1]).read().splitlines())\n"
            "pay = '@SESSION w1 | t\\n@HANDSHAKE' if n == 1 else '@MESSAGE lead | README title | wait none'\n"
            "json.dump({'id': 'P-%%d' %% (80 + n), 'output': '=== CLAIMED: session w1', 'payload': pay}, open(os.path.join(%r, 'llm_harness', 'runs', '%%06d_P-%%d.json' %% (80 + n, 80 + n)), 'w'))\n" % gd2)
hh.save_json(hh.swarm_path(), {"w1": {"leader": "lead", "state": "running", "host": "antigravity", "worktree": wt, "log": log, "host_log": agy_log, "git_dir": gd2}})
notes = run_loop()
lines = open(calls).read().splitlines()
check("a run that ends silently after a harness script, before the worker reported, is continued with that script's output", len(lines) == 2 and "P-81" in lines[1] and "before you reported back" in lines[1], lines)
check("and the loop stops once the worker has reported to its leader, saying so", "not continued: its run ended normally" in notes and "after it reported to lead" in notes, notes)

import types  # noqa: E402
flags, refuse = [], [True]


class FakePopen:
    def __init__(self, cmd, **kw):
        flags.append(kw.get("creationflags"))
        if refuse[0] and kw.get("creationflags", 0) & 0x01000000:
            raise PermissionError(5, "Access is denied")
        self.pid = 4242


real_sub, real_os_name = hh.subprocess, hh.os.name
hh.subprocess = types.SimpleNamespace(Popen=FakePopen, DEVNULL=-3, STDOUT=-2)
hh.os.name = "nt"
try:
    blog = os.path.join(wt, "spawn.log")
    pid, err = hh.swarm_spawn(["agy"], wt, {}, blog)
    refuse[0] = False
    pid2, err2 = hh.swarm_spawn(["agy"], wt, {}, blog)
finally:
    hh.subprocess, hh.os.name = real_sub, real_os_name
text = open(blog, encoding="utf-8").read()
check("on Windows a worker is started outside the opening command's job, and inside it when the job refuses", pid == 4242 and flags[:2] == [0x08000000 | 0x00000200 | 0x01000000, 0x08000000 | 0x00000200] and "refused a start outside it (" in text, (flags, text))
check("and its log says which way it started", pid2 == 4242 and text.rstrip().endswith("started outside the job of the command that opened it"), text)

ran = []
roster("paused")
hh.save_json(hh.swarm_run_path("w1"), {"cmd": ["agy", "-p", "x"], "cwd": wt, "log": log})
stub = types.SimpleNamespace(**vars(real_sub))
stub.run = lambda cmd, **kw: (ran.append(kw) or types.SimpleNamespace(returncode=0)) if cmd[0] == "agy" else real_sub.run(cmd, **kw)
hh.subprocess = stub
hh.os.name = "nt"
try:
    run_loop()
finally:
    hh.subprocess, hh.os.name = real_sub, real_os_name
check("on Windows the loop starts agy on a console of its own, so agy ending its console's processes cannot end the loop", ran and ran[0].get("creationflags") == 0x08000000 | 0x00000200, ran)

# the stream-json worker (swarm_stream_cli) against a fake agy that speaks its protocol
gd3 = tempfile.mkdtemp(prefix="swarm-continue-gd3-")
os.makedirs(os.path.join(gd3, "llm_harness", "runs"))
argv_log = os.path.join(ws, "stream_argv.txt")
fake_stream = os.path.join(os.path.dirname(fake), "fake_agy_stream.py")
with open(fake_stream, "w", encoding="utf-8") as f:
    f.write("import sys, json, os\n"
            "calls, gd, die = sys.argv[1], sys.argv[2], os.environ.get('FAKE_DIE_FIRST') == '1'\n"
            "open(%r, 'a').write(repr(sys.argv[3:]) + '\\n')\n"
            "resumed = '--conversation' in sys.argv\n"
            "for line in sys.stdin:\n"
            "    msg = json.loads(line)['message']['content']\n"
            "    open(calls, 'a').write(msg.replace('\\n', ' ') + '\\n')\n"
            "    n = len(open(calls).read().splitlines())\n"
            "    print(json.dumps({'event': 'init', 'conversation_id': 'conv-s'}), flush=True)\n"
            "    if die and not resumed:\n"
            "        sys.exit(3)\n"
            "    pay = '@MESSAGE lead | done | wait none' if n >= 2 else '@HANDSHAKE'\n"
            "    json.dump({'id': 'P-%%d' %% (90 + n), 'output': 'ok', 'payload': pay}, open(os.path.join(gd, 'llm_harness', 'runs', '%%06d_P-%%d.json' %% (90 + n, 90 + n)), 'w'))\n"
            "    print(json.dumps({'event': 'step_update', 'step_update': {'step_type': 'tool', 'state': 'DONE', 'tool_name': 'run_command', 'tool_info': {'parameters': {'CommandLine': 'harness %%d' %% n}, 'output': 'out %%d' %% n}}}), flush=True)\n"
            "    print(json.dumps({'event': 'result', 'result': {'status': 'SUCCESS', 'response': 'turn %%d' %% n}}), flush=True)\n" % argv_log)
stream_calls = os.path.join(ws, "stream_calls.txt")


def stream_run(die):
    for pth in (stream_calls, argv_log):
        if os.path.exists(pth):
            os.remove(pth)
    for old in glob.glob(os.path.join(gd3, "llm_harness", "runs", "*.json")):
        os.remove(old)
    hh.save_json(hh.swarm_path(), {"w1": {"leader": "lead", "state": "running", "host": "antigravity", "worktree": wt, "log": log, "host_log": agy_log, "git_dir": gd3}})
    hh.save_json(hh.swarm_run_path("w1"), {"cmd": [sys.executable, fake_stream, stream_calls, gd3, "--log-file", agy_log, "-p", "the task prompt"], "cwd": wt, "log": log, "stream": True})
    os.environ["FAKE_DIE_FIRST"] = "1" if die else "0"
    return run_loop()


import glob  # noqa: E402
notes = stream_run(False)
msgs = open(stream_calls).read().splitlines()
argv = open(argv_log).read()
check("a stream worker gets the leader's prompt as its first turn, on one agy process in stream-json mode", len(msgs) == 2 and msgs[0] == "the task prompt" and argv.count("\n") == 1 and "'--input-format', 'stream-json'" in argv and "'-p'" not in argv, (msgs, argv))
check("a turn that ends before the worker reported gets another turn, and the loop ends once it reported", "not reported back to your leader lead" in msgs[1] and "done: it reported to lead" in notes, notes)
check("each command the worker ran and each turn's end go to its log", "[agy] run_command DONE: harness 1 -> out 1" in notes and "[agy] turn 2 ended (SUCCESS)" in notes, notes)
notes = stream_run(True)
argv = open(argv_log).read().splitlines()
check("when agy ends on its own before the worker reported, its conversation is resumed in a new process", len(argv) == 2 and "'--conversation', 'conv-s'" in argv[1] and "is resumed in a new process (restart 1)" in notes and "done: it reported to lead" in notes, (argv, notes))
check("agy_stream_args takes -p and --conversation out of a swarm command line", hh.agy_stream_args(["agy", "--log-file", "f", "-p", "hi", "--conversation", "c1"]) == (["agy", "--log-file", "f"], "hi", "c1"))

# the desktop-shell start: the leader hands the loop to the shell and waits for the pid the loop records
shell_calls = []


def fake_shell(exe, args, cwd, show=1, env=None):
    shell_calls.append((exe, list(args), show))
    spec = hh.load_json(hh.swarm_run_path("w4"), {})
    spec["pid"] = 777
    hh.save_json(hh.swarm_run_path("w4"), spec)
    return True


real_shell, real_os_name = hh.desktop_shell_launch, hh.os.name
hh.desktop_shell_launch = fake_shell
hh.os.name = "nt"
try:
    pid, err = hh.swarm_spawn_host("w4", "antigravity", ["agy", "-p", "hi"], wt, {"LLM_HARNESS_SWARM_WORKER": "lead/w4", "PATH": "x"}, log)
finally:
    hh.desktop_shell_launch, hh.os.name = real_shell, real_os_name
saved = hh.load_json(hh.swarm_run_path("w4"), {})
check("on Windows an antigravity worker's loop starts hidden through the desktop shell, and the pid it records comes back", pid == 777 and err is None and shell_calls and shell_calls[0][2] == 0 and "--swarm-log" in shell_calls[0][1] and saved.get("env") == {"LLM_HARNESS_SWARM_WORKER": "lead/w4"}, (pid, err, shell_calls, saved))
envlog = os.path.join(ws, "env_seen.txt")
fake_env = os.path.join(os.path.dirname(fake), "fake_env.py")
with open(fake_env, "w", encoding="utf-8") as f:
    f.write("import os\nopen(%r, 'w').write(os.environ.get('LLM_HARNESS_SWARM_WORKER', '') + '|' + os.environ.get('LEADER_ONLY_X', 'gone'))\nprint('Done.')\n" % envlog)
os.environ["LEADER_ONLY_X"] = "1"
roster()
shell_log = os.path.join(ws, "shell_loop.log")
hh.save_json(hh.swarm_run_path("w1"), {"cmd": [sys.executable, fake_env], "cwd": wt, "log": shell_log, "env": {"LLM_HARNESS_SWARM_WORKER": "lead/w1"}, "drop": ["LEADER_ONLY_X"]})
old_argv, old_out, old_err = sys.argv, sys.stdout, sys.stderr
sys.argv = ["harness.py", "--workspace", ws, "--swarm-run", "w1", "--swarm-log", shell_log]
try:
    hh.swarm_run_cli()
finally:
    sys.stdout.flush()
    sys.argv, sys.stdout, sys.stderr = old_argv, old_out, old_err
    os.chdir(ws)
text = open(shell_log, encoding="utf-8").read()
check("a loop the desktop shell started writes its own log, records its pid, and takes the worker's environment", "started through the desktop shell" in text and hh.load_json(hh.swarm_run_path("w1"), {}).get("pid") == os.getpid() and open(envlog).read() == "lead/w1|gone", (text, open(envlog).read() if os.path.exists(envlog) else None))

spawned = []
hh.swarm_spawn = lambda cmd, cwd, env, log: (spawned.append((cmd, cwd)) or (99, None))
hh.swarm_spawn_host("w2", "antigravity", ["agy", "-p", "hi"], wt, {}, log)
check("an antigravity worker starts under the --swarm-run loop, its host command saved for it, in stream-json mode", spawned[-1][0][-2:] == ["--swarm-run", "w2"] and hh.load_json(hh.swarm_run_path("w2"), {}).get("cmd") == ["agy", "-p", "hi"] and hh.load_json(hh.swarm_run_path("w2"), {}).get("stream") is True, spawned)
hh.swarm_spawn_host("w3", "codex", ["codex", "exec", "hi"], wt, {}, log)
check("another host starts directly", spawned[-1][0] == ["codex", "exec", "hi"], spawned)
os.chdir(start)
print("swarm continue: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
