# /llm_harness/tests/record_index_test.py
"""A run opens the record of an earlier script only when that record changed: on a network drive reading them all again took over 25 s of every run."""
import os, shutil, subprocess, sys, tempfile, time

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RUN = [sys.executable, HARNESS] if HARNESS.endswith(".py") else [HARNESS, "--engine"]
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    ..." + str(out)[-1800:].replace("\n", "\n    "))


def main():
    base = os.path.realpath(tempfile.mkdtemp(prefix="harness-records-"))
    ws, home = os.path.join(base, "proj"), os.path.join(base, "home")
    env = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "CODEX", "OPENCODE", "LLM_HARNESS_"))}
    env.update(HOME=base, USERPROFILE=base, LLM_HARNESS_HOME=home)
    if not HARNESS.endswith(".py"):
        env["LLM_HARNESS_SELF"] = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "harness.py")
    subprocess.run(["git", "init", "-q", "-b", "main", ws], check=True)
    with open(os.path.join(ws, "a.py"), "w") as f:
        f.write("x = 1\n")
    past = dict(env, GIT_COMMITTER_DATE="2020-01-01T00:00:00Z", GIT_AUTHOR_DATE="2020-01-01T00:00:00Z")
    for a in (["config", "user.name", "t"], ["config", "user.email", "t@example.com"], ["add", "a.py"], ["commit", "-qm", "start"]):
        subprocess.run(["git", "-C", ws] + a, check=True, env=past)

    def run(*lines):
        text = "\n".join(["@SESSION dev | t", "@WORKSPACE " + ws] + list(lines)) + "\n"
        return subprocess.run(RUN, input=text.encode(), env=env, cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60).stdout.decode("utf-8", "replace")

    def held(out):
        return any("dev (this chat)" in l and "a.py" in l for l in out.splitlines())

    run("@WORK_MODE solo", "@ROLE developer")
    out = run("@SCOPE t | a.py", "@TEXT_REPLACE /a.py", "=== OLD ===", "x = 1", "=== NEW ===", "x = 2", "=== END ===")
    check("a changed file counts for its session in the same run", held(out), out[:1800])
    recs = [os.path.join(d, n) for d, _, names in os.walk(base) for n in names if os.path.basename(d) == "history" and n.endswith(".json")]
    check("the script left one record", len(recs) == 1, recs)
    if recs:
        size, then = os.path.getsize(recs[0]), time.time() - 1000
        os.utime(recs[0], (then, then))
        out = run("@LIST_DIR /")
        check("it still counts in the next run", held(out), out)
        with open(recs[0], "w") as f:
            f.write(" " * size)
        os.utime(recs[0], (then, then))
        out = run("@LIST_DIR / | 1")
        check("a record with the same size and time is not opened again", held(out), out)
        os.utime(recs[0], (then + 5, then + 5))
        out = run("@LIST_DIR / | 2")
        check("a record with another time is", not held(out), out)

    def git(*a, **more):
        subprocess.run(["git", "-C", ws] + list(a), check=True, env=dict(env, **more), stdout=subprocess.DEVNULL)

    def change(old, new):
        return run("@TEXT_REPLACE /a.py", "=== OLD ===", "x = %d" % old, "=== NEW ===", "x = %d" % new, "=== END ===")

    def age(seconds):
        for d, _, names in os.walk(base):
            for n in names:
                if os.path.basename(d) == "history" and n.endswith(".json"):
                    then = time.time() - seconds
                    os.utime(os.path.join(d, n), (then, then))

    out = change(2, 3)
    check("a new change counts", held(out), out)
    age(100)
    git("commit", "-qam", "the change")
    with open(os.path.join(ws, "a.py"), "a") as f:
        f.write("y = 1\n")
    out = run("@LIST_DIR / | 1")
    check("a change committed since does not, though the file was edited again by hand", not held(out), out)
    out = change(3, 4)
    check("a change after that commit counts", held(out), out)
    with open(os.path.join(ws, "b.py"), "w") as f:
        f.write("b = 1\n")
    git("add", "b.py")
    git("commit", "-qm", "another file")
    out = run("@LIST_DIR / | 2")
    check("a commit of another file changes nothing for it", held(out), out)
    age(100)
    git("commit", "-qa", "--amend", "-m", "both files")
    with open(os.path.join(ws, "a.py"), "a") as f:
        f.write("z = 1\n")
    out = run("@LIST_DIR / | 1")
    check("a commit that replaced the last one is seen", not held(out), out)
    shutil.rmtree(base, ignore_errors=True)
    print("record index: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
