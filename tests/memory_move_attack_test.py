# /llm_harness/tests/memory_move_attack_test.py
"""Memory-folder move attacks: the engine itself, run on real git projects, moves .llm_harness to .terminal-only. A tracked folder is moved and committed alone, leaving the user's other changes; a move whose commit git refuses is finished by a later run; a worktree moves on its own branch and leaves its main checkout alone; a folder an older install makes again after the move is left beside the new one and stays ignored; runs at the same moment move it once, with one new line per old ignore line; a folder that cannot be renamed changes nothing."""
import json, os, re, shutil, signal, stat, subprocess, sys, tempfile, time

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
COUNT = [0]
OLD, NEW = ".llm_harness", ".terminal-only"
GIT_JSON = '{"version": 1, "work_mode": "solo"}\n'
NOTES = "<!-- llm_harness_notes_next_id: 2 -->\n- [N001] a note from before the move\n"
# Comment (decision): the race once failed in 2 of 4 rounds, so 4 rounds can pass by luck; MOVE_ATTACK_ROUNDS raises them for a retest
ROUNDS = int(os.environ.get("MOVE_ATTACK_ROUNDS") or 4)
LOCK_NOGIT = NEW + ".move.lock"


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


def run(ws, home, session="a", lines=("@LIST_DIR /",), pre=(), harness=None):
    p = subprocess.run(list(pre) + [sys.executable, harness or HARNESS], input=script(ws, session, lines), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180, env=env_for(home))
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


def together(base, homes, tag, rounds=ROUNDS, make=repo):
    bad = []
    for i in range(rounds):
        ws = make(base, "%s%d" % (tag, i), tracked=False)
        procs = [subprocess.Popen([sys.executable, HARNESS], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env_for(h)) for h in homes]
        for n, p in enumerate(procs):
            p.stdin.write(script(ws, "s%d" % n, ["@LIST_DIR /"]))
            p.stdin.close()
        outs = [cut(p.stdout.read()) for p in procs]
        for p in procs:
            p.wait(timeout=180)
        gi = read(os.path.join(ws, ".gitignore"))
        if gi != OLD + "/*\n" + NEW + "/*\n" or not os.path.isfile(os.path.join(ws, NEW, "git.json")) or os.path.exists(os.path.join(ws, OLD)) or os.path.exists(os.path.join(ws, LOCK_NOGIT)):
            bad.append("round %d: .gitignore %r, new %s, old %s, lock left %s | %s" % (i, gi, os.path.isdir(os.path.join(ws, NEW)), os.path.isdir(os.path.join(ws, OLD)), os.path.exists(os.path.join(ws, LOCK_NOGIT)), " || ".join(l for o in outs for l in o.splitlines() if "MEMORY FOLDER" in l)))
    return bad


def plain(base, tag, tracked=None):
    """A project without git whose memory folder still has the old name, with a .gitignore naming it (as one copied from a git checkout has); tracked is unused, so it takes the place of repo() in together()."""
    ws = os.path.join(base, tag)
    put(os.path.join(ws, OLD, "git.json"), GIT_JSON)
    put(os.path.join(ws, OLD, "notes.md"), NOTES)
    put(os.path.join(ws, "app.txt"), "app\n")
    put(os.path.join(ws, ".gitignore"), OLD + "/*\n")
    return ws


def killed_run(base, home):
    ws = repo(base, "killed")
    started = os.path.join(ws, ".git", "hook-started")
    hook = os.path.join(ws, ".git", "hooks", "pre-commit")
    put(hook, "#!/bin/sh\ntouch '%s'\nsleep 120\nexit 1\n" % started)
    os.chmod(hook, 0o755)
    p = subprocess.Popen([sys.executable, HARNESS], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=env_for(home), start_new_session=True)
    p.stdin.write(script(ws, "a", ["@LIST_DIR /"]))
    p.stdin.close()
    deadline = time.time() + 120
    while not os.path.exists(started) and p.poll() is None and time.time() < deadline:
        time.sleep(0.2)
    held = os.path.exists(started)
    os.killpg(p.pid, signal.SIGKILL)
    p.wait()
    os.remove(hook)
    # Comment (constraint): git took its own index.lock before the hook ran, and a killed commit leaves it; git names it and the user removes it, which is not what this case tests: the harness's move lock must not be what blocks
    index_lock = os.path.join(ws, ".git", "index.lock")
    if os.path.exists(index_lock):
        os.remove(index_lock)
    t0 = time.time()
    rc, out = run(ws, home)
    took = time.time() - t0
    check("a run killed while it held the move lock (inside its commit) does not block the next run, which finishes the move", held and not deleted_old(ws) and os.path.isfile(os.path.join(ws, NEW, "git.json")) and "was not moved" not in out, "hook reached: %s, next run %.1fs\n%s\n%s" % (held, took, "\n".join(deleted_old(ws)), out))


def lock_files(base, home):
    ws = plain(base, "nogitlock")
    rc, out = run(ws, home)
    check("without git the move happens and leaves no %s in the project" % LOCK_NOGIT, os.path.isfile(os.path.join(ws, NEW, "git.json")) and not os.path.exists(os.path.join(ws, OLD)) and not os.path.exists(os.path.join(ws, LOCK_NOGIT)), "%s\nproject now holds: %s" % (out, sorted(os.listdir(ws))))
    ws = repo(base, "gitlock")
    run(ws, home)
    named = git(ws, "ls-files")[1] + "\n" + git(ws, "show", "--name-only", "--format=", ":/move the project memory folder")[1] + "\n" + git(ws, "status", "--porcelain", "--untracked-files=all")[1]
    check("in git the move lock is neither committed nor left as an untracked file", "move.lock" not in named and not os.path.exists(os.path.join(ws, LOCK_NOGIT)), named)


def old_run_outlives_move(base, home, in_git):
    """A run of a program from before the rename (it knows only .llm_harness) is still going, a background @WAIT_MSG, while the new program moves the folder; it then ends and writes its state."""
    old_bin = os.environ.get("MOVE_OLD_BIN")
    name = "an old program's run that outlives the move (%s): the next new run works, keeps every session and the unread message, and leaves one folder" % ("git" if in_git else "no git")
    if not old_bin or not os.path.isfile(old_bin):
        print("SKIP %s: set MOVE_OLD_BIN to an engine built before the rename (main)" % name)
        return
    ws = repo(base, "oldrun", tracked=False) if in_git else plain(base, "oldrunplain")
    msg = "a note for alpha from before the move"

    def old(session, lines):
        return cut(subprocess.run([old_bin], input=script(ws, session, lines), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180, env=env_for(home)).stdout)

    old("alpha", ["@LIST_DIR /"])
    old("beta", ["@MESSAGE alpha | %s | wait none" % msg])
    long_run = subprocess.Popen([old_bin], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env_for(home))
    long_run.stdin.write(script(ws, "gamma", ["@WAIT_MSG inbox | 8"]))
    long_run.stdin.close()
    # Comment (order): the new run must start only once the old run has entered the project and registered its session, or it is not an old run outliving the move
    end = time.time() + 6
    while time.time() < end and "gamma" not in (read(os.path.join(ws, OLD, "sessions.json")) or ""):
        time.sleep(0.1)
    rc, out = run(ws, home, "delta")
    moved = os.path.isdir(os.path.join(ws, NEW)) and not os.path.exists(os.path.join(ws, OLD))
    long_out = cut(long_run.stdout.read())
    long_run.wait(timeout=120)
    rc2, out2 = run(ws, home, "alpha")
    # Comment (constraint): in git the session registry lives outside the memory folder, so the sessions are read as the run lists them: this session in its own line, the rest in OTHER SESSIONS
    others = next((l for l in out2.splitlines() if l.startswith("=== OTHER SESSIONS")), "")
    kept = ["alpha"] + [s for s in ("beta", "gamma", "delta") if re.search(r"\b%s\b" % s, others)]
    check(name, moved and rc2 == 0 and msg in out2 and len(kept) == 4 and os.path.isdir(os.path.join(ws, NEW)) and not os.path.exists(os.path.join(ws, OLD)), "old run: %s\nnext new run: %s\nmoved during the old run: %s | next run exit %s, message shown %s | sessions kept: %s | folders now: %s" % (long_out[-300:], out2[-700:], moved, rc2, msg in out2, kept, [d for d in (OLD, NEW) if os.path.isdir(os.path.join(ws, d))]))


def snapshot(folder):
    """Every file under folder with its bytes, by path inside it."""
    out = {}
    for d, _, files in os.walk(folder):
        for f in files:
            p = os.path.join(d, f)
            with open(p, "rb") as h:
                out[os.path.relpath(p, folder)] = h.read()
    return out


def bring_in(base, home, unknown):
    """A project without git already moved, whose old folder a program from before the rename made again for its own run state: the new program brings that state in, keeping the new folder's record of a session both hold, and only when the old folder holds nothing but run state."""
    old_bin = os.environ.get("MOVE_OLD_BIN")
    name = ("an old folder made again with run state plus an unknown file is refused, and nothing in either folder changes" if unknown else
            "an old folder made again with only run state is brought in: one folder, every session, and a session both hold keeps the new folder's record")
    if not old_bin or not os.path.isfile(old_bin):
        print("SKIP %s: set MOVE_OLD_BIN to an engine built before the rename (main)" % name)
        return
    ws = plain(base, "bringin-unknown" if unknown else "bringin")

    def send(cmd, session, aim, line):
        text = "@SCRIPT [P: bring in]\n@WORKSPACE %s\n@SESSION %s | %s\n%s\n" % (ws, session, aim, line)
        p = subprocess.run(cmd, input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180, env=env_for(home))
        return cut(p.stdout)

    # Comment (order): a fresh run of the old program does not make the old folder again; one that started before the move does, when it ends and writes its state, so the old folder is made the way it happens: keep is registered with its old aim, an old run of oldonly waits, the new program moves the folder and gives keep its new aim, then the old run ends
    send([old_bin], "keep", "the old aim", "@LIST_DIR /")
    long_run = subprocess.Popen([old_bin], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env_for(home))
    long_run.stdin.write(("@SCRIPT [P: bring in]\n@WORKSPACE %s\n@SESSION oldonly | only in the old folder\n@WAIT_MSG inbox | 6\n" % ws).encode("utf-8"))
    long_run.stdin.close()
    end = time.time() + 6
    while time.time() < end and "oldonly" not in (read(os.path.join(ws, OLD, "sessions.json")) or ""):
        time.sleep(0.1)
    send([sys.executable, HARNESS], "keep", "the new aim", "@LIST_DIR /")
    long_run.stdout.read()
    long_run.wait(timeout=120)
    # Comment (constraint): the old program writes the session registry only when a session first registers, never at a run's end, so the outlived run leaves runs/ and state.json only; a registry in the remade folder comes from a new run that chose the old name in a race (seen in the three-homes race), so it is written here as such a run leaves it: the registry of that moment, keep with its old aim, and ghost, a session only it knows
    reg = json.loads(read(os.path.join(ws, NEW, "sessions.json")) or "{}")
    reg["keep"] = dict(reg.get("keep") or {}, aim="the old aim")
    reg["ghost"] = dict(reg.get("oldonly") or {}, aim="only in the old folder")
    put(os.path.join(ws, OLD, "sessions.json"), json.dumps(reg, indent=2))
    made_again = os.path.isfile(os.path.join(ws, OLD, "state.json")) and not os.path.isfile(os.path.join(ws, OLD, "git.json"))
    if unknown:
        put(os.path.join(ws, OLD, "mystery.txt"), "not run state\n")
    before = snapshot(os.path.join(ws, OLD))
    out = send([sys.executable, HARNESS], "probe", "a look", "@SESSIONS")
    listed = out[out.find("SESSIONS"):]
    if unknown:
        same = os.path.isdir(os.path.join(ws, OLD)) and snapshot(os.path.join(ws, OLD)) == before
        said = any(OLD in l and ("[MEMORY FOLDER]" in l or "hold this project's memory" in l) for l in out.splitlines())
        check(name, made_again and same and said and not os.path.exists(os.path.join(ws, NEW, "mystery.txt")) and "ghost" not in listed, "old folder made again: %s | old folder unchanged: %s\n%s" % (made_again, same, out[-1500:]))
    else:
        check(name, made_again and not os.path.exists(os.path.join(ws, OLD)) and os.path.isfile(os.path.join(ws, NEW, "git.json")) and "oldonly" in listed and "ghost" in listed and "the new aim" in listed and "the old aim" not in listed, "old folder made again: %s | folders now: %s\n%s" % (made_again, [d for d in (OLD, NEW) if os.path.isdir(os.path.join(ws, d))], out[-1500:]))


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
    harness = None
    if pre:
        # Comment (constraint): tools/rust_suite.sh keeps the harness in a private temp folder (0700), which nobody cannot open; a readable copy runs the same program
        shim_dir = tempfile.mkdtemp(prefix="move-harness-")
        os.chmod(shim_dir, 0o755)
        harness = os.path.join(shim_dir, os.path.basename(HARNESS))
        shutil.copy(HARNESS, harness)
        os.chmod(harness, 0o644)
    try:
        rc, out = run(ws, nobody_home if pre else home, pre=pre, harness=harness)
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
    # Comment (constraint): without git the move lock is kept per harness home, so runs from different homes are kept apart only by the move's re-check under the lock
    bad = together(base, [tempfile.mkdtemp(prefix="move-home-") for _ in range(3)], "plainapart", make=plain)
    check("without git, three runs at the same moment from three harness homes move the folder once, add one line and leave no lock file", not bad, "\n".join(bad))
    killed_run(base, home)
    lock_files(base, home)
    old_run_outlives_move(base, home, True)
    old_run_outlives_move(base, home, False)
    bring_in(base, home, unknown=False)
    bring_in(base, home, unknown=True)
    cannot_rename(base, home)
    shutil.rmtree(base, ignore_errors=True)
    print("memory move attacks: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
