# /llm_harness/tests/repo_guard_notes_test.py
"""repo_guard and the harness's memory: a changed memory file never blocks a branch switch, also a checkout's own tracked .llm_harness when the memory folder is elsewhere (a user's clone of the harness, or a project whose memory moved to .terminal-only); any other change still does. Runs the given program: a manual chat's @GIT_BRANCH in a git project."""
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE", "CODEX_", "OPENCODE")) or k in ("LLM_HARNESS_SELF", "LLM_HARNESS_BIN")}
# Comment: LLM_HARNESS_ROLE stands in for a recorded role, which the role gate asks of every session that changes something (PM-292); role_gate_test checks the gate itself
ENV.update(LLM_HARNESS_ROLE="developer", LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="harness-guard-home-"), LLM_SKIP_DOCKER="1", LLM_HARNESS_FETCH="0")
GIT = ["git", "-c", "user.name=t", "-c", "user.email=t@t"]
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-800:])


def write(ws, rel, text):
    path = os.path.join(ws, rel)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


def project():
    """A git project with a tracked .llm_harness/tokens.json and harness.py, in solo work mode, after one script; returns (folder, its memory folder)."""
    ws = os.path.realpath(tempfile.mkdtemp(prefix="harness-guard-ws-"))
    write(ws, ".llm_harness/tokens.json", "{}\n")
    write(ws, "harness.py", "x = 1\n")
    subprocess.run(["git", "init", "-q", "-b", "main"], cwd=ws, check=True)
    subprocess.run(GIT + ["add", "-A"], cwd=ws, check=True)
    subprocess.run(GIT + ["commit", "-q", "-m", "init"], cwd=ws, check=True)
    subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--work-mode", "solo"], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=ENV, timeout=120)
    branch(ws, "@LIST_DIR /")
    memory = ".terminal-only" if os.path.isdir(os.path.join(ws, ".terminal-only")) else ".llm_harness"
    # Comment: the harness commits its own memory after a script; whatever it left is committed here too, so each check changes only what it names
    subprocess.run(GIT + ["add", "-A"], cwd=ws, check=True)
    subprocess.run(GIT + ["commit", "-q", "--allow-empty", "-m", "memory"], cwd=ws, check=True)
    status = subprocess.run(["git", "status", "--porcelain"], cwd=ws, capture_output=True, text=True).stdout
    if status.strip():
        print("FAIL the project is clean before each check\n    ..." + status)
        sys.exit(1)
    return ws, memory


def branch(ws, line):
    text = "@WORKSPACE %s\n@SESSION s | guard test\n%s\n" % (ws, line)
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=ENV, timeout=120)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== THIS SESSION")[0]


ws, memory = project()
write(ws, memory + "/tokens.json", '{"changed": 1}\n')
out = branch(ws, "@GIT_BRANCH feature-a")
check("a contributor's changed tokens.json does not block", "[BRANCH REFUSED]" not in out and "uncommitted" not in out, out)
ws, memory = project()
write(ws, ".llm_harness/tokens.json", '{"changed": 1}\n')
out = branch(ws, "@GIT_BRANCH feature-b")
check("a user's clone: the tracked tokens.json does not block either", "[BRANCH REFUSED]" not in out and "uncommitted" not in out, (memory, out))
write(ws, "harness.py", "x = 2\n")
out = branch(ws, "@GIT_BRANCH feature-c")
check("another changed file still blocks", "[BRANCH REFUSED]" in out and "harness.py" in out and ".llm_harness/tokens.json" not in out, out)
print("repo guard notes: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
