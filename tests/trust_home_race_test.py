# /llm_harness.swarm-readme-intro-integrate/tests/trust_home_race_test.py
"""Trust-home test for llm_harness: trust.json in the harness home is shared by every project on the machine, so a save from one project keeps the entries other projects write at the same moment; and a chat that comes back under a new host session id (a rewind, /clear or new chat) is told its trust stayed with the earlier chat, and is not trusted."""
import importlib.util, json, os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
# Comment (constraint): its own harness home, so the parallel writers below cannot touch another suite's trust entries
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-trust-home-")
RESULTS = []
USER = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_NO_PROMPT")}
WRITER = """
import importlib.util, sys
spec = importlib.util.spec_from_file_location("harness_under_test", sys.argv[1])
h = importlib.util.module_from_spec(spec)
spec.loader.exec_module(h)
if sys.argv[2] == "state":
    print(h.trust_state({"session": "alpha", "host": "test-host", "host_session_id": "h1", "until": None}))
else:
    for i in range(int(sys.argv[3])):
        h.save_trust(sys.argv[2], {"n": i})
"""


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def main():
    scratch = tempfile.mkdtemp(prefix="harness-trust-race-")
    try:
        spec = importlib.util.spec_from_file_location("harness_probe", HARNESS)
        spec.loader.exec_module(importlib.util.module_from_spec(spec))
        inproc = True
    except ImportError:
        inproc = False
        print("SKIP trust_home_race in-process checks (the Rust test suite_ports::trust_home_race has them)")
    if inproc:
        procs = [subprocess.Popen([sys.executable, "-c", WRITER, HARNESS, "project%d" % k, "25"], cwd=scratch, env=USER, stdout=subprocess.PIPE, stderr=subprocess.STDOUT) for k in range(6)]
        outs = [p.communicate(timeout=120)[0].decode("utf-8", "replace") for p in procs]
        with open(os.path.join(os.environ["LLM_HARNESS_HOME"], "trust.json"), encoding="utf-8") as f:
            data = json.load(f)
        check("six projects saving trust at once each keep their own entry", all((data.get("project%d" % k) or {}).get("n") == 24 for k in range(6)), json.dumps(data) + "\n" + "\n".join(outs))

    tw = tempfile.mkdtemp(prefix="harness-trust-moved-")
    git = lambda *a: subprocess.run(["git"] + list(a), cwd=tw, stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout.decode("utf-8", "replace")
    git("init", "-q")
    git("config", "user.email", "t@example.com")
    git("config", "user.name", "t")
    with open(os.path.join(tw, "a.txt"), "w") as f:
        f.write("line 0\n")
    git("add", "-A")
    git("commit", "-qm", "init")

    def run(hid, n):
        env = dict(USER, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION=hid)
        p = subprocess.run([sys.executable, HARNESS], input=("@SCRIPT [G: moved %s %d]\n@WORKSPACE %s\n@SESSION alpha | alpha\n@GREP line\n" % (hid, n, tw)).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env)
        return p.stdout.decode("utf-8", "replace").replace("\r", "")

    run("h1", 1)
    subprocess.run([sys.executable, HARNESS, "--workspace", tw, "--trust", "alpha"], input=b"", stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=USER)
    out = run("h1", 2)
    check("the trusted chat is trusted and hears nothing about lost trust", "TRUSTED BY THE USER" in out and "TRUST NOT CARRIED OVER" not in out, out)
    out = run("h2", 3)
    check("the same session from a new host chat is not trusted and is told why", "TRUSTED BY THE USER" not in out and "TRUST NOT CARRIED OVER" in out and "--trust alpha" in out, out)
    env = dict(USER, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h2")
    state = subprocess.run([sys.executable, "-c", WRITER, HARNESS, "state"], cwd=scratch, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout.decode("utf-8", "replace")
    if inproc:
        check("the review notice says trust is on for an earlier chat only", "earlier test-host chat only" in state, state)
    print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
