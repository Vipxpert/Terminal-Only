# /llm_harness/tests/desk_friction_test.py
"""What a chat meets around approvals, on the Rust engine: another chat's activity no longer blocks a merge once its files are released, a merge that can only be refused never reaches the user, an approved script reports its failed step, git's line-ending warnings and the repeated unread notice stay out of outputs, and an install says when it goes back."""
import json
from harness_source import project_dir
MEMORY_DIR = project_dir()
import os
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SPOTS = [os.environ.get("LLM_HARNESS_ENGINE", "")] + [os.path.join(d, p, "llm_harness_engine") for d in ("/tmp/cargo-target", os.path.join(ROOT, "rust", "target")) for p in ("debug", "release")]
ENGINE = next((p for p in SPOTS if p and os.path.isfile(p)), None)
if not ENGINE or os.name == "nt":
    print("SKIP needs a built rust engine on Linux or macOS")
    sys.exit(0)
base = os.path.realpath(tempfile.mkdtemp(prefix="desk-friction-"))
proj, home, inst = (os.path.join(base, n) for n in ("proj", "home", "install"))
os.makedirs(home)
os.makedirs(inst)
open(os.path.join(inst, "harness.py"), "w").write("# the engine only takes the folder of this name\n")
open(os.path.join(inst, "workflow_commands.txt"), "w").write("- **L1 Rule - `[L1-Alpha]`:** `one rule`\n")
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE", "CODEX"))}
ENV.update(HOME=home, LLM_HARNESS_HOME=home, LLM_HARNESS_NO_COPY="1", LLM_SKIP_DOCKER="1", LLM_HARNESS_FETCH="0", LLM_HARNESS_SELF=os.path.join(inst, "harness.py"), GIT_CONFIG_GLOBAL=os.path.join(home, "gitconfig"))
RESULTS, N = [], []


def git(*a, cwd=proj):
    return subprocess.run(["git"] + list(a), cwd=cwd, env=ENV, check=True, capture_output=True, text=True).stdout.strip()


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    " + str(out)[:1800].replace("\n", "\n    "))


def run(*lines, who="a", **env):
    N.append(1)  # the same text twice is taken for a repeated paste and only replayed
    r = subprocess.run([ENGINE], cwd=proj, env=dict(ENV, **env), input="@WORKSPACE %s\n@SESSION %s | test %d\n%s\n" % (proj, who, len(N), "\n".join(lines)), capture_output=True, text=True, timeout=60)
    return r.returncode, r.stdout + r.stderr


def write(name, text, cwd=proj):
    with open(os.path.join(cwd, name), "w", newline="") as f:
        f.write(text)


def commit(msg):
    git("add", "-A")
    git("commit", "-qm", msg)


try:
    subprocess.run(["git", "init", "-q", "-b", "main", proj], check=True, env=ENV)
    for k, v in (("user.name", "t"), ("user.email", "t@example.com")):
        git("config", "--global", k, v)
    os.makedirs(os.path.join(proj, MEMORY_DIR))
    json.dump({"version": 1, "work_mode": "solo"}, open(os.path.join(proj, MEMORY_DIR, "git.json"), "w"))
    write("a.txt", "one\n")
    write("b.txt", "one\n")
    commit("chore: start")
    git("checkout", "-qb", "side")
    write("b.txt", "side\n")
    commit("feat: side")
    git("checkout", "-q", "main")

    run("@SCOPE other work | a.txt", who="b")
    code, out = run("@GIT_MERGE side")
    check("a chat that holds files blocks a merge", "[MERGE REFUSED] other chats are active in this checkout (b)" in out, out)
    check("a chat's own refused run keeps exit 0", code == 0, code)
    code, out = run("@GIT_MERGE side", LLM_HARNESS_DESK_APPROVED="1")
    check("the same refusal in an approved script exits 1", code == 1 and "[MERGE REFUSED]" in out, (code, out))
    code, out = run("@DESK", "@GIT_MERGE side", LLM_HARNESS_AGENT="claude-code")
    check("a merge that can only be refused is not sent to the user", "The user was not asked" in out and "[DESK]" not in out, out)
    run("@SCOPE_END", who="b")
    code, out = run("@DESK", "@GIT_MERGE side", LLM_HARNESS_AGENT="claude-code")
    check("one that can go is not held back by the check", "The user was not asked" not in out, out)
    code, out = run("@GIT_MERGE side", LLM_HARNESS_DESK_APPROVED="1")
    check("a chat that released its files blocks nothing, though it ran a moment ago", code == 0 and "[MERGED]" in out, (code, out))

    code, out = run("@RUN printf 'first\\nwarning: in the working copy of '\"'\"'a b.txt'\"'\"', CRLF will be replaced by LF the next time Git touches it\\nwarning: mine\\n'")
    check("git's line-ending warnings are counted, other warnings stay", "will be replaced" not in out.split("=== RUN:", 1)[1].split("\n", 1)[1] and "1 git line-ending warning(s) left out" in out and "warning: mine" in out, out)

    exe = os.path.join(base, "bin")
    os.makedirs(exe)
    exe = shutil.copy(ENGINE, exe)
    step = lambda name, src: subprocess.run([exe, "--install-step", name, src], cwd=base, env=ENV, capture_output=True, text=True, timeout=60)
    os.makedirs(os.path.join(proj, "rust"))
    write("rust/x.rs", "1\n")
    commit("feat: base")
    git("checkout", "-qb", "work")
    write("rust/x.rs", "2\n")
    commit("fix: the desk tab")
    check("programs from an unknown source are not called current", step("same-source", proj).returncode == 1)
    r = step("record", proj)
    check("a first install notes its source and warns of nothing", r.returncode == 0 and not r.stdout.strip() and step("same-source", proj).returncode == 0, r.stdout + r.stderr)
    git("checkout", "-q", "main")
    check("another branch's programs are not this folder's", step("same-source", proj).returncode == 1)
    r = step("record", proj)
    check("an install that goes back names the commits it loses", "went back" in r.stdout and "fix: the desk tab" in r.stdout and "work" in r.stdout, r.stdout + r.stderr)
    git("checkout", "-q", "work")
    r = step("record", proj)
    check("going forward again warns of nothing", not r.stdout.strip(), r.stdout)
    check("a folder that is no git checkout leaves it to file times", step("same-source", inst).returncode == 0)
finally:
    shutil.rmtree(base, ignore_errors=True)
print("desk friction: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) and RESULTS else 1)
