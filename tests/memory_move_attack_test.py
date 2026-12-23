# /llm_harness/tests/memory_move_attack_test.py
"""Memory-folder move attacks: the engine itself, run on real git projects, moves .llm_harness to .terminal-only. A tracked folder is moved and committed alone, leaving the user's other changes; a move whose commit git refuses is finished by a later run; a worktree moves on its own branch and leaves its main checkout alone; a folder an older install makes again after the move is left beside the new one and stays ignored; runs at the same moment move it once, with one new line per old ignore line; a folder that cannot be renamed changes nothing."""
import os, shutil, stat, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
COUNT = [0]
OLD, NEW = ".llm_harness", ".terminal-only"
GIT_JSON = '{"version": 1, "work_mode": "solo"}\n'
NOTES = "<!-- llm_harness_notes_next_id: 2 -->\n- [N001] a note from before the move\n"


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def env_for(home):
    e = {k: v for k, v in os.environ.items() if not k.startswith("LLM_HARNESS_") or k == "LLM_HARNESS_BIN"}
    e.update(LLM_HARNESS_HOME=home, GIT_TERMINAL_PROMPT="0")
    return e


def script(ws, session, lines):
    COUNT[0] += 1
    return ("\n".join(["@SCRIPT [P: move %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION %s | move attack" % session] + list(lines)) + "\n").encode("utf-8")


def cut(raw):
    return raw.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def run(ws, home, session="a", lines=("@LIST_DIR /",), pre=()):
    p = subprocess.run(list(pre) + [sys.executable, HARNESS], input=script(ws, session, lines), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180, env=env_for(home))
    return p.returncode, cut(p.stdout)


def git(ws, *args):
    p = subprocess.run(["git", "-C", ws] + list(args), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    # Comment (constraint): only the end is trimmed, since a porcelain line starts with a status column that may be a space (' M app.txt')
    return p.returncode, p.stdout.decode("utf-8", "replace").rstrip()


def put(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", newline="\n") as f:
        f.write(text)


def read(path):
    try:
        with open(path, newline="") as f:
            return f.read()
    except OSError:
        return None


def repo(base, tag, tracked=True, ignore=""):
    """A git project whose memory folder still has the old name; tracked: committed with the project, otherwise ignored by .gitignore."""
    ws = os.path.join(base, tag)
    os.makedirs(ws)
    git(ws, "-c", "init.defaultBranch=main", "init", "-q")
    git(ws, "config", "user.email", "qa@example.com")
    git(ws, "config", "user.name", "qa")
    put(os.path.join(ws, "app.txt"), "app\n")
    put(os.path.join(ws, OLD, "git.json"), GIT_JSON)
    put(os.path.join(ws, OLD, "notes.md"), NOTES)
    put(os.path.join(ws, ".gitignore"), ignore if ignore or tracked else OLD + "/*\n")
    git(ws, "add", "-A")
    git(ws, "commit", "-q", "-m", "start")
    return ws


def deleted_old(ws):
    """Tracked files under the old name that are gone from disk but whose deletion no commit holds."""
    return [l for l in git(ws, "status", "--porcelain", "--", OLD)[1].splitlines() if l.strip()]


def tracked_and_committed(base, home):
    ws = repo(base, "tracked")
    put(os.path.join(ws, "app.txt"), "the user's own change\n")
    rc, out = run(ws, home)
    check("a tracked memory folder is renamed and the move committed", "[MEMORY FOLDER] committed the move" in out and os.path.isfile(os.path.join(ws, NEW, "notes.md")) and not os.path.exists(os.path.join(ws, OLD)), out)
    check("git holds the files under the new name only, with no deletion left uncommitted", not git(ws, "ls-files", "--", OLD)[1] and "notes.md" in git(ws, "ls-files", "--", NEW)[1] and not deleted_old(ws), git(ws, "status", "--porcelain")[1])
    check("the move's commit leaves the user's own change uncommitted", " M app.txt" in git(ws, "status", "--porcelain", "--", "app.txt")[1] and "app.txt" not in git(ws, "show", "--name-only", "--format=", ":/move the project memory folder")[1], git(ws, "log", "--stat", "-3")[1])
    rc, out2 = run(ws, home)
    check("a second run changes nothing", "[MEMORY FOLDER]" not in out2 and os.path.isfile(os.path.join(ws, NEW, "notes.md")), out2)


def cut_off_commit(base, home):
    ws = repo(base, "cutoff")
    hook = os.path.join(ws, ".git", "hooks", "pre-commit")
    put(hook, "#!/bin/sh\necho refused by the hook >&2\nexit 1\n")
    os.chmod(hook, 0o755)
    rc, out = run(ws, home)
    check("a move whose commit git refuses says so and names what to commit", "the move is not committed" in out, out)
    os.remove(hook)
    run(ws, home)
    rc, out = run(ws, home)
    # Comment (decision): the old name is gone after the cut-off run, so a check that only looks for the old folder never runs again; the deletions must still reach a commit, or the project carries them as the user's own changes for good
    check("once git takes commits again, a later run finishes the move: no deleted old-name file is left uncommitted", not deleted_old(ws), "\n".join(deleted_old(ws)) + "\n" + out)


def worktree(base, home):
    main = repo(base, "wtmain")
    wt = os.path.join(base, "wtside")
    git(main, "worktree", "add", "-q", "-b", "side", wt)
    rc, out = run(wt, home)
    check("a worktree moves its own folder and commits it on its own branch", os.path.isfile(os.path.join(wt, NEW, "git.json")) and "move the project memory folder" in git(main, "log", "-1", "--format=%s", "side")[1], out)
    check("its main checkout keeps the old name and a clean tree until it runs itself", os.path.isfile(os.path.join(main, OLD, "git.json")) and not os.path.exists(os.path.join(main, NEW)) and not git(main, "status", "--porcelain")[1] and "move" not in git(main, "log", "-1", "--format=%s", "main")[1], git(main, "status", "--porcelain")[1])
    rc, out = run(main, home)
    check("then the main checkout moves too, and the worktree still works", os.path.isfile(os.path.join(main, NEW, "git.json")) and "wtside" in git(main, "worktree", "list")[1] and not deleted_old(main), out)


def older_install(base, home):
    ws = repo(base, "older", tracked=False)
    run(ws, home)
    put(os.path.join(ws, OLD, "notes.md"), NOTES)
    check("a folder an older install makes again stays ignored, since the old ignore line is kept", git(ws, "check-ignore", "-q", OLD + "/notes.md")[0] == 0 and git(ws, "check-ignore", "-q", NEW + "/notes.md")[0] == 0, read(os.path.join(ws, ".gitignore")))
    rc, out = run(ws, home)
    check("with both folders the engine moves neither and says to merge them", "both %s and %s hold this project's memory" % (NEW, OLD) in out and os.path.isfile(os.path.join(ws, NEW, "git.json")) and os.path.isfile(os.path.join(ws, OLD, "notes.md")), out)


def together(base, homes, tag, rounds=4):
    bad = []
    for i in range(rounds):
        ws = repo(base, "%s%d" % (tag, i), tracked=False)
        procs = [subprocess.Popen([sys.executable, HARNESS], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env_for(h)) for h in homes]
        for n, p in enumerate(procs):
            p.stdin.write(script(ws, "s%d" % n, ["@LIST_DIR /"]))
            p.stdin.close()
        outs = [cut(p.stdout.read()) for p in procs]
        for p in procs:
            p.wait(timeout=180)
        gi = read(os.path.join(ws, ".gitignore"))
        if gi != OLD + "/*\n" + NEW + "/*\n" or not os.path.isfile(os.path.join(ws, NEW, "git.json")) or os.path.exists(os.path.join(ws, OLD)):
            bad.append("round %d: .gitignore %r, new %s, old %s | %s" % (i, gi, os.path.isdir(os.path.join(ws, NEW)), os.path.isdir(os.path.join(ws, OLD)), " || ".join(l for o in outs for l in o.splitlines() if "MEMORY FOLDER" in l)))
    return bad


def cannot_rename(base, home):
    if os.name == "nt":
        ws = repo(base, "heldopen", tracked=False)
        held = open(os.path.join(ws, OLD, "git.json"))
        try:
            rc, out = run(ws, home)
        finally:
            held.close()
        check("a folder with a file held open (Windows) is not renamed and .gitignore stays as it was", os.path.isfile(os.path.join(ws, OLD, "git.json")) and not os.path.exists(os.path.join(ws, NEW)) and read(os.path.join(ws, ".gitignore")) == OLD + "/*\n", out)
        return
    print("SKIP a folder held open by another program: only Windows refuses that rename, so it is untested here")
    pre = []
    if getattr(os, "geteuid", lambda: 1)() == 0:
        if not shutil.which("setpriv"):
            print("SKIP a folder whose parent cannot be written: root writes anyway and setpriv is missing")
            return
        pre = ["setpriv", "--reuid=65534", "--regid=65534", "--clear-groups"]
    ws = repo(base, "readonly", tracked=False)
    for top, dirs, files in os.walk(ws):
        for n in dirs + files:
            p = os.path.join(top, n)
            os.chmod(p, os.stat(p).st_mode | stat.S_IRWXU | stat.S_IRWXG | stat.S_IRWXO)
    nobody_home = tempfile.mkdtemp(prefix="move-home-")
    os.chmod(nobody_home, 0o777)
    os.chmod(base, 0o755)
    # Comment (workaround): Linux has no open-file lock on a rename; a parent folder that cannot be written is the nearest failure of the rename itself, after .gitignore was already written
    os.chmod(ws, 0o555)
    try:
        rc, out = run(ws, nobody_home if pre else home, pre=pre)
    finally:
        os.chmod(ws, 0o755)
    check("a folder that cannot be renamed stays as it was, and .gitignore is put back", os.path.isfile(os.path.join(ws, OLD, "git.json")) and not os.path.exists(os.path.join(ws, NEW)) and read(os.path.join(ws, ".gitignore")) == OLD + "/*\n", "%s\n.gitignore now %r" % (out, read(os.path.join(ws, ".gitignore"))))
    check("and the run says the folder was not moved", "[MEMORY FOLDER]" in out and "could not be renamed" in out, out)


def main():
    if not shutil.which("git"):
        print("SKIP memory move attacks: git is missing")
        return 0
    base = tempfile.mkdtemp(prefix="move-attack-")
    home = tempfile.mkdtemp(prefix="move-home-")
    tracked_and_committed(base, home)
    cut_off_commit(base, home)
    worktree(base, home)
    older_install(base, home)
    bad = together(base, [home, home, home], "same")
    check("three runs at the same moment with one harness home move the folder once and add one line", not bad, "\n".join(bad))
    bad = together(base, [tempfile.mkdtemp(prefix="move-home-") for _ in range(3)], "apart")
    check("three runs at the same moment from three harness homes (three installs) move the folder once and add one line", not bad, "\n".join(bad))
    cannot_rename(base, home)
    shutil.rmtree(base, ignore_errors=True)
    print("memory move attacks: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
