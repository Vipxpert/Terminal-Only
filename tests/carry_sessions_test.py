# /llm_harness/tests/carry_sessions_test.py
"""The "Carry sessions" setting (on, redact, off) decides what chats write into the committed .llm_harness/sessions files: the project's git.json, over it this machine's own state.json, in the main folder and in a worktree."""
import json, os, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO, "harness.py")
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[:800])


def send(ws, *lines):
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
    env.update(LLM_HARNESS_FETCH="off", LLM_HARNESS_USER="alice", LLM_HARNESS_MACHINE="work-pc")
    script = "\n".join(("@SESSION lead | plan",  "@WORKSPACE " + ws) + lines) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=script.encode(), cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env, timeout=60)
    return p.stdout.decode("utf-8", "replace")


def put(path, key, value):
    data = json.load(open(path, encoding="utf-8")) if os.path.isfile(path) else {}
    data[key] = value
    with open(path, "w", encoding="utf-8") as f:
        json.dump(data, f)


def carried(ws, name):
    out = send(ws, "@SPLIT %s | build it | | Decisions: SECRET-%s. Left: all." % (name, name))
    path = os.path.join(ws, MEMORY_DIR, "sessions", name + ".json")
    return (json.load(open(path, encoding="utf-8")) if os.path.isfile(path) else None), out


def main():
    with tempfile.TemporaryDirectory() as base:
        ws, wt = os.path.join(base, "proj"), os.path.join(base, "wt")
        os.mkdir(ws)
        git = lambda *a: subprocess.run(["git", "-c", "user.name=a", "-c", "user.email=a@example.com"] + list(a), cwd=ws, check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        git("init", "-b", "main")
        open(os.path.join(ws, "a.txt"), "w").close()
        git("add", ".")
        git("commit", "-m", "init")
        git("worktree", "add", wt, "-b", "side")
        send(ws, "@LIST_DIR /")
        policy, local = os.path.join(ws, MEMORY_DIR, "git.json"), os.path.join(ws, ".git", "terminal-only", "state.json")
        m, out = carried(ws, "s-on")
        check("no setting: the session travels with its brief", m and "SECRET" in m["brief"] and m["machine"] == "work-pc", m or out)
        put(policy, "portable_sessions", "redact")
        m, out = carried(ws, "s-red")
        check("redact: the session travels without brief, link and computer name", m and m["name"] == "s-red" and not (m["brief"] or m["link"] or m["machine"]), m or out)
        check("redact: this computer keeps the brief", "SECRET-s-red" in open(os.path.join(ws, ".git", "terminal-only", "sessions.json"), encoding="utf-8").read())
        put(policy, "portable_sessions", "off")
        m, out = carried(ws, "s-off")
        check("off: no file is written", m is None and "s-off" in out, m or out)
        put(policy, "portable_sessions", "on")
        put(local, "portable_sessions", "off")
        m, out = carried(ws, "s-local")
        check("this machine's off wins over the project's on", m is None, m)
        m, out = carried(wt, "s-tree")
        check("this machine's off holds in a worktree too", m is None and "s-tree" in out, m or out)
    print("carry sessions: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
