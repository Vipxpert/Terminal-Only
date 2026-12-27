# /llm_harness/tests/swarm_model_test.py
"""A swarm worker's model, on the Rust engine: '| run <host>:<model>' starts the host with it, a resume keeps it, '@BRAKE <worker> | model <model>' moves a running, paused or limit-stopped worker to another one on the same host session, and a model the host cannot take is refused before anything is made. The hosts are stand-ins named claude, codex and opencode on the path, so the flags are the real ones, but no real host has run them."""
import glob
from harness_source import approve_team, project_dir
MEMORY_DIR = project_dir()
import json
import os
import signal
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SPOTS = [os.environ.get("LLM_HARNESS_ENGINE", "")] + [os.path.join(d, p, "llm_harness_engine") for d in (os.path.dirname(os.path.dirname(os.environ.get("LLM_RUST_BIN", ""))), "/tmp/cargo-target", os.path.join(ROOT, "rust", "target")) for p in ("debug", "release")]
ENGINE = next((p for p in SPOTS if p and os.path.isfile(p)), None)
if not ENGINE or os.name == "nt":
    print("SKIP needs a built rust engine on Linux or macOS")
    sys.exit(0)
SID = "11111111-2222-3333-4444-666666666666"
HOST = """#!%s
import json, os, sys, time
d = os.environ["FAKE_OUT"]
p = os.path.join(d, "%%s_%%d.json" %% (os.environ.get("LLM_HARNESS_SWARM_WORKER", "none").replace("/", "_"), time.time_ns()))
with open(p + ".tmp", "w") as f:
    json.dump(sys.argv, f)
os.rename(p + ".tmp", p)
time.sleep(120)
""" % sys.executable
RESULTS = []
base = os.path.realpath(tempfile.mkdtemp(prefix="swarm-model-"))
home, proj, outdir, bindir = (os.path.join(base, n) for n in ("home", "proj", "out", "bin"))
for d in (home, os.path.join(proj, MEMORY_DIR), outdir, bindir):
    os.makedirs(d)
for n in ("claude", "codex", "opencode", "agy"):
    with open(os.path.join(bindir, n), "w") as f:
        f.write(HOST)
    os.chmod(os.path.join(bindir, n), 0o755)
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
ENV.update(LLM_HARNESS_HOME=home, CLAUDE_CODE_SESSION_ID=SID, FAKE_OUT=outdir, LLM_SKIP_DOCKER="1", LLM_HARNESS_SWARM_WATCH="0", LLM_HARNESS_FETCH="0", LLM_HARNESS_SELF=os.path.join(ROOT, "harness.py"), PATH=bindir + os.pathsep + os.environ["PATH"])


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n    " + str(out)[-2000:].replace("\n", "\n    ")))


def save(p, v):
    with open(p, "w") as f:
        json.dump(v, f)


step = [0]


def lead(*lines):
    step[0] += 1
    text = "@SCRIPT [P: step %d]\n@SESSION lead | lead the swarm\n@WORKSPACE %s\n%s\n" % (step[0], proj, "\n".join(lines))
    r = subprocess.run([ENGINE], input=text, cwd=proj, env=ENV, capture_output=True, text=True, timeout=60)
    return r.stdout + r.stderr


ROSTER = os.path.join(proj, ".git", "terminal-only", "swarm.json")
roster = lambda: json.load(open(ROSTER))


def runs(name, n):
    """The command lines this worker was started with, once there are n of them."""
    for _ in range(50):
        got = sorted(glob.glob(os.path.join(outdir, "lead_%s_*.json" % name)))
        if len(got) >= n:
            return [json.load(open(p))[1:] for p in got]
        time.sleep(0.1)
    return [json.load(open(p))[1:] for p in got] + [["(no run %d)" % n]]


def alive(pid):
    try:
        with open("/proc/%d/stat" % pid) as f:
            return f.read().rsplit(")", 1)[-1].split()[0] != "Z"
    except OSError:
        return False


with open(os.path.join(proj, "a.txt"), "w") as f:
    f.write("one\n")
save(os.path.join(proj, MEMORY_DIR, "git.json"), {"version": 1, "work_mode": "solo"})
for c in (["init", "-q", "-b", "main"], ["config", "user.name", "t"], ["config", "user.email", "t@t"], ["add", "-A"], ["commit", "-q", "-m", "start"]):
    subprocess.run(["git"] + c, cwd=proj, check=True, capture_output=True)
trust_p = os.path.join(home, "trust.json")
lead("@ROLE leader\n@LIST_DIR /")
save(trust_p, {proj: {"session": "lead", "host_session_id": SID, "host": "claude-code", "since": time.time() + 3600, "until": None}})
save(os.path.join(home, "conformance.json"), {h: {"verdict": "PASS"} for h in ("claude-code", "codex", "opencode", "antigravity")})
r = subprocess.run([ENGINE, "--workspace", proj, "--session-role", "lead", "leader"], cwd=proj, env={k: v for k, v in ENV.items() if k != "CLAUDE_CODE_SESSION_ID"}, capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=60)
out = r.stdout + r.stderr
approve_team(proj, ["w0", "w1", "w2", "w3"])
check("the session takes the leader role", "leader" in json.dumps(json.load(open(os.path.join(proj, ".git", "terminal-only", "sessions.json")))["lead"]), out)
try:
    for spec, why in (("antigravity:some-model", "does not know how antigravity takes a model"), ("opencode:plain", "<provider>/<model>"), ("claude-code:--evil", "is not a model name"), ("claude-code:", "is not a model name")):
        out = lead("@SPLIT w0 | aim | | brief | run " + spec)
        check("run %s is refused before anything is made" % spec, "[WORKER REFUSED] w0" in out and why in out and not os.path.exists(base + "/proj.swarm/w0"), out)
    out = lead("@SPLIT w1 as developer | write | | write it | run claude-code:Opus-X")
    argv = runs("w1", 1)[0]
    check("claude starts with the model, its case kept", "[WORKER OPENED] w1 on claude-code, model Opus-X" in out and argv[:3] == ["--model", "Opus-X", "-p"], (argv, out))
    pid = roster()["w1"]["pid"]
    out = lead("@BRAKE w1 | model sonnet")
    check("a worker with no host session yet is left running", "[WORKER MODEL NOT CHANGED] w1" in out and alive(pid) and roster()["w1"]["model"] == "Opus-X", out)
    t = json.load(open(trust_p))
    t[os.path.join(base, "proj.swarm", "w1")]["host_session_id"] = "sess-1"
    save(trust_p, t)
    out = lead("@BRAKE w1 | model sonnet")
    argv = runs("w1", 2)[1]
    check("the switch stops the run and goes on with the same host session on the new model", "[WORKER MODEL] w1: now sonnet, was Opus-X" in out and not alive(pid) and argv[:2] == ["--model", "sonnet"] and argv[argv.index("--resume") + 1] == "sess-1" and alive(roster()["w1"]["pid"]), (argv, out))
    os.killpg(roster()["w1"]["pid"], signal.SIGKILL)
    time.sleep(0.3)
    lead("@MESSAGE w1 | one more thing | wait none")
    check("a worker woken by a message stays on its model", runs("w1", 3)[2][:2] == ["--model", "sonnet"], runs("w1", 3))
    lead("@BRAKE w1 | model names in the docs are wrong")
    check("a reason that starts with the word model still pauses", roster()["w1"]["state"] == "paused" and roster()["w1"]["model"] == "sonnet", roster()["w1"])
    out = lead("@BRAKE w1 | model default")
    check("default goes back to the host's own model, also from a pause", "--model" not in runs("w1", 4)[3] and roster()["w1"]["state"] == "running", (runs("w1", 4), out))
    os.killpg(roster()["w1"]["pid"], signal.SIGKILL)
    time.sleep(0.3)
    r = roster()
    r["w1"]["resume_at"] = time.time() + 9999
    save(ROSTER, r)
    out = lead("@BRAKE w1 | model haiku")
    check("a worker waiting for its usage limit goes on now", runs("w1", 5)[4][:2] == ["--model", "haiku"] and "resume_at" not in roster()["w1"], (runs("w1", 5), out))
    out = lead("@SPLIT w2 as developer | code | | code it | run codex:gpt-x")
    argv = runs("w2", 1)[0]
    check("codex gets it as a setting before exec", "model=gpt-x" in argv and argv[argv.index("model=gpt-x") - 1] == "-c" and argv.index("model=gpt-x") < argv.index("exec"), (argv, out))
    out = lead("@SPLIT w3 as developer | code | | code it | run opencode:acme/m1")
    check("opencode gets it after run", runs("w3", 1)[0][:3] == ["run", "--model", "acme/m1"], (runs("w3", 1), out))
finally:
    for w in (roster() if os.path.exists(ROSTER) else {}).values():
        try:
            os.killpg(w["pid"], signal.SIGKILL)
        except (OSError, TypeError, KeyError):
            pass
print("swarm model: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
