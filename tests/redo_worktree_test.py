# /llm_harness/tests/redo_worktree_test.py
"""@REDO of a script that another worktree of the project ran names the folder it ran in, and the script runs again when sent from that folder; @MORE S-<n> prints such a run's output from any worktree."""
import os, re, shutil, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else ""
if HARNESS.endswith(".py") or not HARNESS:
    # Comment: tools/rust_suite.sh hands each test a .py file that starts the engine; this test needs the program itself, named here
    HARNESS = os.environ.get("LLM_HARNESS_BIN", "")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    ..." + str(out)[-2500:].replace("\n", "\n    "))


def main():
    if not os.path.isfile(HARNESS) or not shutil.which("git"):
        print("SKIP redo across worktrees needs the Rust program (LLM_HARNESS_BIN) and git")
        return 0
    base = os.path.realpath(tempfile.mkdtemp(prefix="harness-redo-wt-"))
    main_ws, wa, wb = (os.path.join(base, n) for n in ("proj", "proj.a", "proj.b"))
    subprocess.run(["git", "init", "-q", "-b", "main", main_ws], check=True)
    for a in (["config", "user.name", "t"], ["config", "user.email", "t@example.com"], ["commit", "-q", "--allow-empty", "-m", "start"], ["worktree", "add", "-q", "-b", "a", wa], ["worktree", "add", "-q", "-b", "b", wb]):
        subprocess.run(["git", "-C", main_ws] + a, check=True)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "CODEX", "OPENCODE", "LLM_HARNESS_"))}
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    env.update(HOME=base, LLM_HARNESS_HOME=os.path.join(base, "home"), LLM_HARNESS_SELF=os.path.join(root, "harness.py"), LLM_HARNESS_PATH=os.path.join(root, "harness.py"))

    def run(ws, session, *lines):
        text = "@SCRIPT [R: step]\n@SESSION %s\n@WORKSPACE %s\n%s\n" % (session, ws, "\n".join(lines))
        return subprocess.run([HARNESS, "--engine"], input=text, env=env, cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=120).stdout

    try:
        for ws in (main_ws, wa, wb):
            run(ws, "hand | set up", "@WORK_MODE solo")
        out = run(wa, "a | work in a", "@RUN git --version")
        m = re.search(r"\[ASSIGNED\] R-(\d+)", out)
        check("a script runs in worktree a", m and "git version" in out, out)
        if not m:
            return 1
        n = m.group(1)
        out = run(wb, "b | work in b", "@REDO " + n)
        check("@REDO from worktree b names worktree a's folder and the line that reruns it there", ("@WORKSPACE " + wa) in out and "no saved text" not in out, out)
        check("it runs nothing in worktree b", "git version" not in out, out)
        out = run(wa, "a | work in a", "@REDO " + n)
        check("sent with worktree a's folder the script runs again", "git version" in out and "no saved text" not in out, out)
        out = run(wb, "b | work in b", "@MORE S-" + n)
        check("@MORE S-n from worktree b prints worktree a's run and says where it ran", "git version" in out and ("it ran in " + wa) in out, out)
    finally:
        shutil.rmtree(base, ignore_errors=True)
    print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
