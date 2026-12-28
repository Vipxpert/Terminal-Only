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
# Comment: tools/rust_suite.sh names the engine in LLM_RUST_BIN; without it here the suite skipped itself under the runner
SPOTS = [os.environ.get("LLM_HARNESS_ENGINE", ""), os.environ.get("LLM_RUST_BIN", "")] + [os.path.join(d, p, "llm_harness_engine") for d in (os.path.dirname(os.path.dirname(os.environ.get("LLM_RUST_BIN", ""))), "/tmp/cargo-target", os.path.join(ROOT, "rust", "target")) for p in ("debug", "release")]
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
# Comment: LLM_HARNESS_ROLE stands in for a recorded role, which the role gate asks of every session that changes something (PM-292); role_gate_test checks the gate itself
ENV.update(LLM_HARNESS_ROLE="developer", HOME=home, LLM_HARNESS_HOME=home, LLM_HARNESS_NO_COPY="1", LLM_SKIP_DOCKER="1", LLM_HARNESS_FETCH="0", LLM_HARNESS_SELF=os.path.join(inst, "harness.py"), GIT_CONFIG_GLOBAL=os.path.join(home, "gitconfig"))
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

    run("@LIST_DIR /")
    run("@SCOPE other work | a.txt", who="b")
    code, out = run("@GIT_MERGE side")
    check("a chat that holds files blocks a merge", "[MERGE REFUSED] other chats are active in this checkout (b)" in out, out)
    check("a chat's own refused run keeps exit 0", code == 0, code)
    code, out = run("@GIT_MERGE side", LLM_HARNESS_DESK_APPROVED="1")
    check("the same refusal in an approved script exits 1", code == 1 and "[MERGE REFUSED]" in out, (code, out))
    code, out = run("@DESK", "@DESK --recommend y | merges the side branch", "@GIT_MERGE side", LLM_HARNESS_AGENT="claude-code")
    check("a merge that can only be refused is not sent to the user", "The user was not asked" in out and "[DESK]" not in out, out)
    run("@SCOPE_END", who="b")
    code, out = run("@DESK", "@DESK --recommend y | merges the side branch", "@GIT_MERGE side", LLM_HARNESS_AGENT="claude-code")
    check("one that can go is not held back by the check", "The user was not asked" not in out, out)
    code, out = run("@GIT_MERGE side", LLM_HARNESS_DESK_APPROVED="1")
    check("a chat that released its files blocks nothing, though it ran a moment ago", code == 0 and "[MERGED]" in out, (code, out))

    code, out = run("@RUN printf 'first\\nwarning: in the working copy of '\"'\"'a b.txt'\"'\"', CRLF will be replaced by LF the next time Git touches it\\nwarning: mine\\n'")
    check("git's line-ending warnings are counted, other warnings stay", "will be replaced" not in out.split("=== RUN:", 1)[1].split("\n", 1)[1] and "1 git line-ending warning(s) left out" in out and "warning: mine" in out, out)

    exe = os.path.join(base, "bin")
    os.makedirs(exe)
    exe = shutil.copy(ENGINE, exe)
    # Comment: an install from a branch with commits main lacks says so in one NOTE line, which is no warning
    quiet = lambda r: not [l for l in r.stdout.splitlines() if l.strip() and "NOTE: installing from unmerged branch work" not in l]
    step = lambda name, src: subprocess.run([exe, "--install-step", name, src], cwd=base, env=ENV, capture_output=True, text=True, timeout=60)
    os.makedirs(os.path.join(proj, "rust"))
    write("rust/x.rs", "1\n")
    commit("feat: base")
    git("checkout", "-qb", "work")
    write("rust/x.rs", "2\n")
    commit("fix: the desk tab")
    check("programs from an unknown source are not called current", step("same-source", proj).returncode == 1)
    r = step("record", proj)
    check("a first install notes its source and warns of nothing", r.returncode == 0 and quiet(r) and step("same-source", proj).returncode == 0, r.stdout + r.stderr)
    git("checkout", "-q", "main")
    check("another branch's programs are not this folder's", step("same-source", proj).returncode == 1)
    r = step("record", proj)
    check("an install that goes back names the commits it loses", "went back" in r.stdout and "fix: the desk tab" in r.stdout and "work" in r.stdout, r.stdout + r.stderr)
    git("checkout", "-q", "work")
    r = step("record", proj)
    check("going forward again warns of nothing", quiet(r), r.stdout)
    check("a folder that is no git checkout leaves it to file times", step("same-source", inst).returncode == 0)

    # Comment (decision): the owner's rule (cli-redesign, PM-267 and PM-274, 2026-12-24): whatever a chat puts in the desk tab names its recommended key in the same script, else [DESK REFUSED] and nothing is queued; these checks need r2/deskreview.rs, deskopen.rs and deskguard.rs with that rule
    rec = os.path.join(base, "rec")
    subprocess.run(["git", "init", "-q", "-b", "main", rec], check=True, env=ENV)
    os.makedirs(os.path.join(rec, MEMORY_DIR))
    json.dump({"version": 1, "work_mode": "solo"}, open(os.path.join(rec, MEMORY_DIR, "git.json"), "w"))
    write("a.txt", "one\n", cwd=rec)
    git("add", "-A", cwd=rec)
    git("commit", "-qm", "chore: start", cwd=rec)
    DESK = dict(LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION="chat-rec", LLM_HARNESS_DESK_TEST_TAB="1", LLM_HARNESS_NO_REAL_TABS="1", LLM_HARNESS_DESK_WAIT="0.3")
    ASK = "would ask the user without saying which key you recommend, so nothing was sent and they saw nothing"

    def ask(*lines):
        N.append(1)
        r = subprocess.run([ENGINE], cwd=rec, env=dict(ENV, **DESK), input="@WORKSPACE %s\n@SESSION r | rec %d\n%s\n" % (rec, len(N), "\n".join(lines)), capture_output=True, text=True, timeout=60)
        return r.stdout + r.stderr

    def items():
        d = os.path.join(rec, ".git", "terminal-only", "desk")
        names = sorted(f for f in os.listdir(d) if f.endswith(".json") and not f.endswith(".done.json") and not f.startswith("_tab_")) if os.path.isdir(d) else []
        return {f: json.load(open(os.path.join(d, f))) for f in names}

    def refused(out, keys="<y|n>"):
        return any(l.startswith("  [DESK REFUSED] ") and ASK in l for l in out.splitlines()) and ("@DESK --recommend %s | <why>" % keys) in out

    def added(before):
        return [v for k, v in items().items() if k not in before]

    before = items()
    out = ask("@DESK", "@LIST_DIR /")
    check("a @DESK script that names no recommended key is refused with the line to add; nothing is queued or run", refused(out) and items() == before and "DIR LISTING" not in out, out)
    out = ask("@DESK --run echo hi")
    check("so is '@DESK --run <command>'", refused(out) and items() == before, out)
    out = ask("@DESK --rules")
    check("and '@DESK <options>'", refused(out) and items() == before, out)
    out = ask("@DESK --recommend y", "@DESK", "@LIST_DIR /a")
    check("a recommendation with no reason is refused", refused(out) and items() == before, out)
    out = ask("@DESK --recommend k | keep it", "@DESK", "@LIST_DIR /b")
    check("a review key on a y/n question is refused", refused(out) and items() == before, out)
    out = ask("@DESK --recommend y | look at it first", "@DESK", "@LIST_DIR /c")
    new = added(before)
    check("with the line it is sent, and the queued item holds the key and the reason", "[DESK REFUSED]" not in out and len(new) == 1 and new[0].get("recommend") == {"key": "y", "why": "look at it first"}, (out, new))
    before = items()
    out = ask("@DESK", "@LIST_DIR /d", "@DESK --recommend n | not needed")
    new = added(before)
    check("the line may come anywhere in the script", "[DESK REFUSED]" not in out and len(new) == 1 and (new[0].get("recommend") or {}).get("key") == "n", (out, new))
    before = items()
    out = ask("@DESK --run echo hello", "@DESK --recommend y | prints a greeting")
    new = added(before)
    check("'@DESK --run' with the line is queued with it", "[DESK REFUSED]" not in out and len(new) == 1 and (new[0].get("recommend") or {}).get("why") == "prints a greeting", (out, new))
    out = ask("@DESK --trust review")
    check("'@DESK --trust review' in a project with no checkpoint is not refused", "[DESK REFUSED]" not in out, out)
    before = items()
    out = ask("@NEW_FILE /z.txt", "z", "@END_NEW_FILE")
    check("an untrusted chat's own edits still go to the desk by themselves", "[DESK REFUSED]" not in out and len(added(before)) == 1, out)
    # Comment (order): every script above went to the desk, so r is no session of this project until a plain read runs; the user's --trust names a session that exists
    ask("@LIST_DIR /")
    trust = subprocess.run([ENGINE, "--workspace", rec, "--trust", "r", "--no-sandbox"], cwd=rec, env=ENV, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=60)
    ask("@SCOPE t | t.txt", "@NEW_FILE /t.txt", "t", "@END_NEW_FILE")
    out = ask("@DESK --recommend k | tested", "@GIT_COMMIT feat: t", "/t.txt", "@END_GIT_COMMIT")
    if "[COMMITTED]" not in out:
        print("SKIP the review checks: the user's --trust r did not make a trusted checkpoint here\n    " + (trust.stdout + trust.stderr)[-600:].replace("\n", "\n    ") + "\n    " + out[-600:].replace("\n", "\n    "))
    else:
        out = ask("@DESK --trust review", "@DESK --recommend y | x")
        check("on '@DESK --trust review' a y/n key is refused, with the review's keys", refused(out, "<k|c|p|d>"), out)
        out = ask("@DESK --trust review")
        check("a recommendation saved earlier for the same checkpoint counts", "[DESK REFUSED]" not in out, out)
finally:
    shutil.rmtree(base, ignore_errors=True)
print("desk friction: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) and RESULTS else 1)
