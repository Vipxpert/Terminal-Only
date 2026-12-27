# /llm_harness/tests/desk_answer_engine_test.py
"""A chat's request answered in the menu or --desk-watch runs on the engine, as in the desk tab: engine-only steps work, a queued harness command is listed and runs, and the chat's agent variables are dropped. A desk tab closes itself when the harness asks that very process."""
import json
from harness_source import project_dir
MEMORY_DIR = project_dir()
import os
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = next((p for p in [os.path.join(d, k) for d in (os.path.dirname(os.path.dirname(os.environ.get("LLM_RUST_BIN", ""))), "/tmp/cargo-target", os.path.join(ROOT, "rust", "target")) for k in ("debug", "release")] if os.path.isfile(os.path.join(p, "llm_harness")) and os.path.isfile(os.path.join(p, "llm_harness_engine"))), None)
if not BIN or os.name == "nt":
    print("SKIP needs both rust programs built on Linux or macOS")
    sys.exit(0)
import fcntl
import pty
import struct
import termios

base = os.path.realpath(tempfile.mkdtemp(prefix="desk-answer-"))
proj, home, inst, alone = (os.path.join(base, n) for n in ("proj", "home", "install", "alone"))
for d in (proj, home, inst, alone):
    os.makedirs(d)
open(os.path.join(inst, "harness.py"), "w").write("# the engine only takes the folder of this name\n")
open(os.path.join(inst, "workflow_commands.txt"), "w").write("- **L1 Rule - `[L1-Alpha]`:** `one rule`\n")
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE", "CODEX"))}
ENV.update(LLM_HARNESS_ROLE="developer", HOME=home, LLM_HARNESS_HOME=home, LLM_SKIP_DOCKER="1", LLM_HARNESS_FETCH="0", LLM_HARNESS_SELF=os.path.join(inst, "harness.py"), TERM="xterm")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    " + str(out)[:2500].replace("\n", "\n    "))


subprocess.run(["git", "init", "-q", "-b", "main", proj], check=True, env=ENV)
os.makedirs(os.path.join(proj, MEMORY_DIR))
json.dump({"version": 1, "work_mode": "solo"}, open(os.path.join(proj, MEMORY_DIR, "git.json"), "w"))
desk = os.path.join(proj, ".git", "terminal-only", "desk")
os.makedirs(desk)


def queue(ident, **item):
    json.dump(dict({"id": ident, "session": "a", "ws": proj, "at": time.time()}, **item), open(os.path.join(desk, "a.%s.json" % ident), "w"))


def done(ident):
    p = os.path.join(desk, "a.%s.done.json" % ident)
    return json.load(open(p)) if os.path.isfile(p) else {}


def script(name):
    return "@WORKSPACE %s\n@SESSION a | test\n@SCOPE work | %s\n@NEW_FILE /%s\nhello\n@END_NEW_FILE\n@RUN echo forty-two is in\n@SCOPE_END handover | if ok" % (proj, name, name)


def answer(program, keys, **env):
    r = subprocess.run([program, "--workspace", proj, "--desk-watch"], cwd=proj, env=dict(ENV, **env), input=keys, capture_output=True, text=True, timeout=60)
    return r.stdout + r.stderr


try:
    queue("1-a", script=script("one.txt"))
    out = answer(os.path.join(BIN, "llm_harness"), "y\n", CLAUDE_CODE_SESSION_ID="22222222-2222-4222-8222-222222222222")
    check("a script answered with y runs on the engine, as the user", os.path.isfile(os.path.join(proj, "one.txt")) and "\n  forty-two is in" in out and "[SKIPPED]" not in out and "[NATIVE]" not in out and "(rust) |" not in out and done("1-a").get("exit") == 0, out)
    shutil.copy2(os.path.join(BIN, "llm_harness"), alone)
    queue("2-a", script=script("two.txt"))
    out = answer(os.path.join(alone, "llm_harness"), "y\n")
    check("without the engine beside it, the program runs it as the engine itself", os.path.isfile(os.path.join(proj, "two.txt")) and "\n  forty-two is in" in out and "[SKIPPED]" not in out and "(rust) |" not in out, out)
    queue("3-a", script="", argv=["--compact", "off"])
    out = answer(os.path.join(BIN, "llm_harness"), "y\n")
    check("a queued harness command is listed and runs", "--compact off" in out and "COMPACT" in out.upper().replace("--COMPACT OFF", "", 1) and done("3-a").get("exit") == 0, out)
    queue("4-a", script=script("four.txt"))
    out = answer(os.path.join(BIN, "llm_harness"), "n\n")
    check("n runs nothing", not os.path.exists(os.path.join(proj, "four.txt")) and done("4-a").get("state") == "denied", out)

    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 120, 0, 0))
    tab = subprocess.Popen([os.path.join(BIN, "llm_harness_engine"), "--workspace", proj, "--desk", "t"], cwd=proj, env=ENV, stdin=slave, stdout=slave, stderr=slave, start_new_session=True)
    os.close(slave)
    os.set_blocking(master, False)

    def until(ok, limit=15.0):
        end = time.time() + limit
        while time.time() < end:
            try:
                os.read(master, 65536)
            except OSError:
                pass
            if ok():
                return True
            time.sleep(0.05)
        return False

    def record():
        got = [json.load(open(os.path.join(desk, n))) for n in os.listdir(desk) if n.endswith(".json") and "tab" in n and "t" in n]
        return any(r.get("pid") == tab.pid for r in got if isinstance(r, dict))

    up = until(record)
    ask = os.path.join(desk, "_close_t")
    open(ask, "w").write("1")
    stays = not until(lambda: tab.poll() is not None, 2.0)
    open(ask, "w").write(str(tab.pid))
    gone = until(lambda: tab.poll() is not None, 10.0)
    check("a desk tab closes itself when asked, and only for its own process id", up and stays and gone and tab.returncode == 0 and not os.path.exists(ask), (up, stays, gone, tab.poll(), sorted(os.listdir(desk))))
    if tab.poll() is None:
        tab.kill()
finally:
    shutil.rmtree(base, ignore_errors=True)
print("desk answers: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
