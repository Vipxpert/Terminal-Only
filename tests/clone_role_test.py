# /llm_harness/tests/clone_role_test.py
"""Clone roles (docs/plan-isolation.md): in a user's clone of the harness's repository the harness keeps its memory in the harness home, commits nothing there and shows none of the owner's tracked goal and notes; a contributor's clone (origin under the pinned account, or memory of theirs on the upstream) keeps and commits it as any project does; --role overrides detection."""
import glob, os, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def git(ws, *args):
    return subprocess.run(["git", "-C", ws] + list(args), env=env(""), stdout=subprocess.PIPE, stderr=subprocess.DEVNULL).stdout.decode().strip()


def env(home):
    # Comment (constraint): the trust sandbox sets GIT_AUTHOR_* and GIT_COMMITTER_*, which would give every clone here the same identity
    e = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE_SESSION", "CODEX_", "OPENCODE_", "GIT_AUTHOR_", "GIT_COMMITTER_"))}
    e.update(LLM_HARNESS_HOME=home, LLM_HARNESS_FETCH="off", LLM_HARNESS_PUSH_WAIT="0")
    return e


def run(ws, home, n, *lines):
    text = "\n".join(["@SCRIPT [N: role %d]" % n, "@WORKSPACE " + ws, "@SESSION s | try the harness"] + list(lines) + [""])
    p = subprocess.run([sys.executable, HARNESS], input=text.encode(), env=env(home), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    return p.stdout.decode("utf-8", "replace")


def clone(base, bare, name, email):
    ws = os.path.join(base, name)
    subprocess.run(["git", "clone", "-q", bare, ws], env=env(""))
    git(ws, "remote", "set-url", "origin", "https://github.com/owner/Terminal-Only.git")
    git(ws, "config", "user.email", email)
    git(ws, "config", "user.name", name)
    return ws


def main():
    base = tempfile.mkdtemp(prefix="harness-role-")
    home = os.path.join(base, "home")
    os.makedirs(home)
    seed, bare = os.path.join(base, "seed"), os.path.join(base, "bare.git")
    subprocess.run(["git", "init", "-q", "--bare", "-b", "main", bare])
    subprocess.run(["git", "init", "-q", "-b", "main", seed])
    git(seed, "config", "user.email", "owner@x")
    git(seed, "config", "user.name", "owner")
    open(os.path.join(seed, ".gitignore"), "w").write("{0}/*\n!{0}/goal.md\n!{0}/notes.md\n".format(MEMORY_DIR))
    git(seed, "add", "-A")
    git(seed, "commit", "-qm", "start")
    run(seed, os.path.join(base, "ownerhome"), 0, "@NOTE_ADD Owner-only note text")
    open(os.path.join(seed, MEMORY_DIR, "goal.md"), "w").write("Owner goal text\n")
    for rel, text in (("harness.py", "# stand-in\n"), ("workflow_commands.txt", "rules\n"), ("run.cmd", "rem\n"), ("run.sh", "#!/bin/sh\n"), ("knowledge/a.txt", "# tech: a\n")):
        os.makedirs(os.path.dirname(os.path.join(seed, rel)) or seed, exist_ok=True)
        open(os.path.join(seed, rel), "w").write(text)
    git(seed, "add", "-A")
    git(seed, "commit", "-qm", "seed")
    git(seed, "push", "-q", bare, "main")

    ws = clone(base, bare, "userclone", "user@y")
    head = git(ws, "rev-parse", "HEAD")
    out = run(ws, home, 1, "@NOTE_ADD A note of the user's own")
    kept = glob.glob(os.path.join(home, "clones", "userclone-*", "notes.md"))
    check("a user's clone keeps its memory in the harness home and commits nothing", git(ws, "rev-parse", "HEAD") == head and not git(ws, "status", "--porcelain") and kept and "A note of the user's own" in open(kept[0]).read() and "[MEMORY COMMITTED]" not in out, out)
    check("the run says it is the user's own copy, and the owner's goal and notes stay out of it", "your own copy of the harness's repository" in out and "Owner-only note text" not in out and "Owner goal text" not in out, out)

    git(ws, "config", "credential.https://github.com.username", "owner")
    out = run(ws, home, 2, "@NOTE_ADD A contributor note")
    check("origin under the pinned account makes a contributor, whose memory is committed as usual", "[MEMORY COMMITTED]" in out and "your own copy" not in out and "A contributor note" in open(os.path.join(ws, MEMORY_DIR, "notes.md")).read(), out)

    p = subprocess.run([sys.executable, HARNESS, "--role", "user", ws], env=env(home), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    out = run(ws, home, 3, "@GIT_STATUS")
    check("--role user overrides the detection", p.returncode == 0 and "your own copy of the harness's repository" in out, out)
    subprocess.run([sys.executable, HARNESS, "--role", "auto", ws], env=env(home), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    out = run(ws, home, 4, "@GIT_STATUS")
    check("--role auto goes back to detection", "your own copy" not in out, out)

    ws2 = clone(base, bare, "ownerclone", "owner@x")
    out = run(ws2, home, 5, "@GIT_STATUS")
    check("memory this identity committed on the upstream makes a contributor without a pinned account", "your own copy" not in out, out)
    git(ws2, "checkout", "-q", "-b", "trust/local-checkpoint")
    out = run(ws2, home, 7, "@GIT_STATUS")
    check("and it stays a contributor on a local branch with no upstream (a trust checkpoint)", "your own copy" not in out, out)

    plain = os.path.join(base, "plain")
    subprocess.run(["git", "init", "-q", plain])
    out = run(plain, home, 6, "@NOTE_ADD An ordinary project note")
    check("any other project keeps its memory in .llm_harness as before", os.path.isfile(os.path.join(plain, MEMORY_DIR, "notes.md")) and "your own copy" not in out, out)
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
