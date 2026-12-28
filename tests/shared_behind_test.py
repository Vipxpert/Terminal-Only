# /llm_harness/tests/shared_behind_test.py
"""2026-12-22: on a trust checkpoint that holds commits, upstream's new line in the shared tree file stopped the chat's own tree entries, and the review opened before the script had committed its shared files. Now such an edit goes ahead and is committed before the review is queued, one that would conflict is kept back, and other files stay refused. Runs the Rust engine (harness.py is frozen)."""
import os
from harness_source import project_dir
MEMORY_DIR = project_dir()
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
EXE = "llm_harness_engine" + (".exe" if os.name == "nt" else "")
SPOTS = [os.environ.get("LLM_HARNESS_ENGINE", "")] + [os.path.join(d, p, EXE) for d in (os.path.dirname(os.path.dirname(os.environ.get("LLM_RUST_BIN", ""))), "/tmp/cargo-target", os.path.join(ROOT, "rust", "target")) for p in ("debug", "release")]
ENGINE = next((p for p in SPOTS if p and os.path.isfile(p)), None)
if not ENGINE:
    print("SKIP needs a built rust engine")
    sys.exit(0)
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
ENV.update(LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="shb-home-"), LLM_HARNESS_FETCH="0", LLM_HARNESS_NO_REAL_TABS="1", LLM_HARNESS_DESK_TEST_TAB="1", LLM_HARNESS_ROLE="developer")  # a recorded role, which the role gate asks of every session that changes something (role_gate_test checks the gate itself)
for who in ("AUTHOR", "COMMITTER"):
    ENV.update({"GIT_%s_NAME" % who: "t", "GIT_%s_EMAIL" % who: "t@t"})
AGENT = dict(ENV, LLM_HARNESS_AGENT="claude-code", CLAUDE_CODE_SESSION_ID="0a0a0a0a-0000-4000-8000-000000000001")
RESULTS = []
TREE = "docs/trees/tree_master.txt"
base = tempfile.mkdtemp(prefix="shb-")
remote, ws, other = (os.path.join(base, n) for n in ("remote.git", "ws", "other"))


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n    " + str(out)[-2500:].replace("\n", "\n    ")))


def git(cwd, *a):
    return subprocess.run(["git"] + list(a), cwd=cwd, env=ENV, check=True, capture_output=True, text=True).stdout.strip()


def write(d, rel, text):
    os.makedirs(os.path.dirname(os.path.join(d, rel)), exist_ok=True)
    with open(os.path.join(d, rel), "w", newline="\n") as f:
        f.write(text)


def chat(body):
    text = "@SESSION worker | tree work\n@WORKSPACE %s\n@ROLE developer\n@SCOPE tree work | a.txt, b.txt, %s\n%s\n" % (ws, TREE, body)
    r = subprocess.run([ENGINE], input=text, cwd=ws, env=AGENT, capture_output=True, text=True, timeout=120)
    return r.stdout + r.stderr


def hunk(rel, old, new):
    return "@FILE /%s\n@HUNK TOP | edit\n=== OLD ===\n%s\n=== NEW ===\n%s\n=== END ===" % (rel, old, new)


def push_upstream(rel, text):
    write(other, rel, text)
    git(other, "commit", "-qam", "upstream")
    git(other, "push", "-q", "origin", "main")


lines = ["entry %02d" % i for i in range(20)]
subprocess.run(["git", "init", "-q", "--bare", "-b", "main", remote], check=True)
git(base, "clone", "-q", remote, ws)
write(ws, TREE, "\n".join(lines) + "\n")
write(ws, "a.txt", "a\n")
write(ws, "b.txt", "b\n")
write(ws, MEMORY_DIR + "/git.json", '{"version": 1, "work_mode": "collab"}\n')
git(ws, "checkout", "-q", "-B", "main")
git(ws, "add", ".")
git(ws, "commit", "-qm", "start")
git(ws, "push", "-q", "-u", "origin", "main")
git(base, "clone", "-q", remote, other)
chat("@GIT_STATUS")
on = subprocess.run([ENGINE, "--workspace", ws, "--trust", "worker", "--no-sandbox"], cwd=ws, env=ENV, capture_output=True, text=True, stdin=subprocess.DEVNULL)
check("the chat is trusted, on a checkpoint", git(ws, "rev-parse", "--abbrev-ref", "HEAD").startswith("trust/"), on.stdout + on.stderr)

# line 1 is left alone: the harness writes its own header there
push_upstream(TREE, "\n".join(lines).replace("entry 07", "entry 07 upstream") + "\n")
out = chat(hunk(TREE, "entry 19", "entry 19 chat"))
check("an empty checkpoint is told to pull first", "GitHub has newer changes to /" + TREE in out, out)

write(ws, "a.txt", "a changed\n")
git(ws, "commit", "-qm", "fix(a): change a", "--", "a.txt")
out = chat(hunk(TREE, "entry 19", "entry 19 chat"))
check("once the checkpoint holds a commit, a shared edit away from upstream's lines is applied and committed", "[SHARED COMMITTED]" in out and "entry 19 chat" in git(ws, "show", "HEAD:" + TREE), out)

head = git(ws, "rev-parse", "HEAD")
out = chat(hunk(TREE, "entry 07", "entry 07 chat"))
check("one on upstream's own lines is kept back, not committed", "[SHARED CLASH] /" + TREE in out and git(ws, "rev-parse", "HEAD") == head and git(ws, "stash", "list") == "", out)
git(ws, "checkout", "-q", "--", TREE)

write(ws, "a.txt", "a again\n")
out = chat("@GIT_COMMIT fix(a): change a again\n/a.txt\n@END_GIT_COMMIT\n@DESK --recommend c | tested\n" + hunk(TREE, "entry 15", "entry 15 chat"))
shared, review = out.find("[SHARED COMMITTED]"), out.find("'--trust review' of this checkpoint now waits")
check("with both in one script, the review is queued after the shared commit", 0 < out.find("[COMMITTED]") < shared < review, out)

push_upstream("b.txt", "b upstream\n")
out = chat(hunk("b.txt", "b", "b chat"))
check("a file that is not shared stays refused", "GitHub has newer changes to /b.txt" in out, out)
print("shared behind: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
