# /llm_harness/tests/chat_id_timing.py
"""Times one harness run of a manual chat and of an auto-shell chat in a project with 11 registered made-up peer projects, so the cost of the chat-ID checks shows; run it with LLM_HARNESS_ENGINE pointing at the engine to time."""
import json
from harness_source import project_dir
MEMORY_DIR = project_dir()
import os
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

ENGINE = os.environ.get("LLM_HARNESS_ENGINE") or "/tmp/cargo-target/debug/llm_harness_engine"
if not os.path.isfile(ENGINE) or os.name == "nt":
    print("SKIP needs a built rust engine on Linux or macOS")
    sys.exit(0)
base = os.path.realpath(tempfile.mkdtemp(prefix="chat-id-timing-"))
home, inst, peer = (os.path.join(base, n) for n in ("home", "install", "peer"))
for d in (home, inst, peer):
    os.makedirs(d)
open(os.path.join(inst, "harness.py"), "w").write("# the engine only takes the folder of this name\n")
open(os.path.join(inst, "workflow_commands.txt"), "w").write("- **L1 Rule - `[L1-Alpha]`:** `one rule`\n")
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE", "CODEX", "OPENCODE"))}
ENV.update(HOME=home, LLM_HARNESS_HOME=home, LLM_HARNESS_PEER_DIR=peer, LLM_HARNESS_NO_COPY="1", LLM_SKIP_DOCKER="1", LLM_HARNESS_FETCH="0", LLM_HARNESS_SELF=os.path.join(inst, "harness.py"), GIT_CONFIG_GLOBAL=os.path.join(home, "gitconfig"))
N = []


def run(where, who, *lines, host=None):
    N.append(1)
    env = dict(ENV, LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION=host) if host else ENV
    t = time.time()
    subprocess.run([ENGINE], cwd=where, env=env, input="@WORKSPACE %s\n@SESSION %s | t %d\n%s\n" % (where, who, len(N), "\n".join(lines)), capture_output=True, text=True, timeout=120)
    return time.time() - t


def make(proj):
    subprocess.run(["git", "init", "-q", "-b", "main", proj], check=True, env=ENV)
    os.makedirs(os.path.join(proj, MEMORY_DIR))
    json.dump({"version": 1, "work_mode": "solo"}, open(os.path.join(proj, MEMORY_DIR, "git.json"), "w"))
    open(os.path.join(proj, "a.txt"), "w").write("one\n")
    subprocess.run(["git", "add", "-A"], cwd=proj, check=True, env=ENV)
    subprocess.run(["git", "commit", "-qm", "chore: start"], cwd=proj, check=True, env=ENV)


try:
    for k, v in (("user.name", "t"), ("user.email", "ann@example.test")):
        subprocess.run(["git", "config", "--global", k, v], check=True, env=ENV)
    main = os.path.join(base, "main")
    make(main)
    peers = {}
    for i in range(11):
        p = os.path.join(base, "peer%02d" % i)
        make(p)
        run(p, "w%02d" % i)
        peers["p%02d" % i] = {"path": p}
    json.dump({"peers": peers}, open(os.path.join(peer, "peers.json"), "w"))
    run(main, "manual")
    run(main, "auto", host="host-auto")
    regp = os.path.join(main, ".git", "terminal-only", "sessions.json")
    reg = json.load(open(regp))
    reg["manual"].update(link="https://chat.example.test/app/m1", owner="ann@example.test")
    reg["auto"].update(owner="ann@example.test")
    json.dump(reg, open(regp, "w"))
    manual = [run(main, "manual") for _ in range(7)]
    auto = [run(main, "auto", host="host-auto") for _ in range(7)]
    print("engine %s: manual chat run median %.0f ms, auto-shell run median %.0f ms (7 runs each, 11 peers)" % (ENGINE, statistics.median(manual) * 1000, statistics.median(auto) * 1000))
finally:
    shutil.rmtree(base, ignore_errors=True)
