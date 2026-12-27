# /llm_harness/tests/step_condition_test.py
"""'| if ok|failed|committed|pushed' on @SCOPE_END, @SESSION_END and @MESSAGE, on the Rust engine: the step runs in the same script as the work it waits for, or says why it did not."""
import json
from harness_source import project_dir
MEMORY_DIR = project_dir()
import os
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SPOTS = [os.environ.get("LLM_HARNESS_ENGINE", "")] + [os.path.join(d, p, "llm_harness_engine") for d in (os.path.dirname(os.path.dirname(os.environ.get("LLM_RUST_BIN", ""))), "/tmp/cargo-target", os.path.join(ROOT, "rust", "target")) for p in ("debug", "release")]
ENGINE = next((p for p in SPOTS if p and os.path.isfile(p)), None)
if not ENGINE or os.name == "nt":
    print("SKIP needs a built rust engine on Linux or macOS")
    sys.exit(0)
base = os.path.realpath(tempfile.mkdtemp(prefix="step-if-"))
proj, bare, home = (os.path.join(base, n) for n in ("proj", "bare.git", "home"))
os.makedirs(home)
inst = os.path.join(base, "install")
os.makedirs(inst)
open(os.path.join(inst, "harness.py"), "w").write("# the engine only takes the folder of this name\n")
open(os.path.join(inst, "workflow_commands.txt"), "w").write("- **L1 Rule - `[L1-Alpha]`:** `one rule`\n")
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE", "CODEX"))}
ENV.update(HOME=home, LLM_HARNESS_HOME=home, LLM_HARNESS_NO_COPY="1", LLM_SKIP_DOCKER="1", LLM_HARNESS_FETCH="0", LLM_HARNESS_SELF=os.path.join(inst, "harness.py"), GIT_CONFIG_GLOBAL=os.path.join(home, "gitconfig"), GIT_CONFIG_NOSYSTEM="1")
RESULTS = []


def git(*a, cwd=proj):
    return subprocess.run(["git"] + list(a), cwd=cwd, env=ENV, check=True, capture_output=True, text=True).stdout


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    " + str(out)[:1800].replace("\n", "\n    "))


def run(*lines):
    r = subprocess.run([ENGINE], cwd=proj, env=ENV, input="@WORKSPACE %s\n@SESSION a | test\n%s\n" % (proj, "\n".join(lines)), capture_output=True, text=True, timeout=60)
    return r.stdout + r.stderr


def state(name):
    p = os.path.join(proj, ".git", "terminal-only", name)
    return json.load(open(p)) if os.path.isfile(p) else {}


def scoped():
    return bool((state("sessions.json").get("a") or {}).get("scope"))


def edit(old, new):
    return "@FILE /a.txt\n@HUNK TOP | x\n=== OLD ===\n%s\n=== NEW ===\n%s\n=== END ===" % (old, new)


def messages():
    return [m.get("text", "") for m in state("messages.json").get("msgs", [])]


subprocess.run(["git", "init", "-q", "--bare", bare], check=True, env=ENV)
subprocess.run(["git", "init", "-q", "-b", "main", proj], check=True, env=ENV)
for k, v in (("user.name", "t"), ("user.email", "t@example.com")):
    git("config", "--global", k, v)
os.makedirs(os.path.join(proj, MEMORY_DIR))
json.dump({"version": 1, "work_mode": "solo"}, open(os.path.join(proj, MEMORY_DIR, "git.json"), "w"))
open(os.path.join(proj, "a.txt"), "w").write("one\n")
git("add", "-A")
git("commit", "-qm", "chore: start")
git("remote", "add", "origin", bare)
git("push", "-qu", "origin", "main")
COMMIT = "@GIT_COMMIT feat: %s\n/a.txt\n@END_GIT_COMMIT"
try:
    # Comment (order): the first session holds the git duty, and only its holder pushes main, so a runs before b
    run("@ROLE maker | delivers the change | ends when it is in", "@LIST_DIR /")
    subprocess.run([ENGINE], cwd=proj, env=ENV, input="@WORKSPACE %s\n@SESSION b | the other chat\n@LIST_DIR /\n" % proj, capture_output=True, text=True, timeout=60)
    out = run("@SCOPE work | a.txt", edit("nothing like this", "x"), "@SCOPE_END | if ok")
    check("a refused edit keeps the scope, and says why", scoped() and "[SKIPPED] @SCOPE_END: requires ok" in out, out)
    out = run("@RUN python3 -c pass", "@SCOPE_END | if the tests pass")
    check("an unknown condition never ends the scope", scoped() and "is no condition" in out, out)
    out = run(edit("one", "two"), "@RUN python3 -c raise(SystemExit(3))", COMMIT % "two", "@MESSAGE b | two is in | wait none | if committed", "@MESSAGE b | two broke | wait none | if failed", "@SCOPE_END | if committed")
    check("a failed run holds the commit, the scope and the good news, and sends the bad", scoped() and "requires committed" in out and any("two broke" in m for m in messages()) and not any("two is in" in m for m in messages()), out)
    out = run("@RUN python3 -c pass", COMMIT % "two again", "@MESSAGE b | two is in | wait none | if committed", "@SCOPE_END | if pushed")
    check("a commit sends its message, and a scope that waits for a push stays", "feat: two again" in git("log", "--oneline") and any("two is in" in m for m in messages()) and scoped() and "requires pushed" in out, out)
    out = run(edit("two", "three"), "@RUN python3 -c pass", COMMIT % "three", "@GIT_PUSH", "@SCOPE_END | if pushed")
    check("edit, check, commit, push and end the scope in one script", not scoped() and "feat: three" in git("log", "--oneline") and git("rev-parse", "main").strip() == git("rev-parse", "main", cwd=bare).strip() and "[SKIPPED]" not in out, out)
    out = run("@SCOPE work | a.txt")
    git("remote", "set-url", "origin", os.path.join(base, "gone.git"))
    out = run(edit("three", "four"), "@RUN python3 -c pass", COMMIT % "four", "@GIT_PUSH", "@SESSION_END | if pushed")
    check("a push that fails keeps the session", "a" in state("sessions.json") and scoped() and "[SKIPPED] @SESSION_END: requires pushed" in out, out)
finally:
    shutil.rmtree(base, ignore_errors=True)
print("step conditions: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
