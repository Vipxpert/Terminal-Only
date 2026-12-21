# /llm_harness/tests/unfinished_tail_test.py
"""Unfinished-work tail test: the output of a terminal command with no script footer (--trust review and the like) gets the unfinished-work report before it is copied and PASTE IT INTO is printed, naming a changed file no session made; an output that already has a script footer (which ends with the report) gets nothing more, nor does a project outside git mode or a folder that is no project; a project with nothing unfinished gets the one-line none report."""
import importlib.util, os, shutil, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[-1200:])


def main():
    tmp = tempfile.mkdtemp(prefix="harness-tail-")
    os.environ["LLM_HARNESS_HOME"] = os.path.join(tmp, "home")
    spec = importlib.util.spec_from_file_location("hh_tail", HARNESS)
    hh = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(hh)
    except ImportError:
        hh = None
    repo, bare = os.path.join(tmp, "repo"), os.path.join(tmp, "bare")
    os.makedirs(repo)
    os.makedirs(bare)
    subprocess.run(["git", "init", "-q", repo], check=True)
    old = os.getcwd()
    try:
        if hh is None:
            raise StopIteration
        os.chdir(bare)
        hh.MODE = "git"
        check("a folder that is no project gets nothing", hh.unfinished_tail("some output") == "")
        os.chdir(repo)
        os.makedirs(hh.WORKSPACE_NOTES_DIR)
        check("a project with nothing unfinished gets the one-line none report", hh.unfinished_tail("some output") == "\n" + hh.UNFINISHED_NONE, hh.unfinished_tail("some output"))
        with open("a.txt", "w") as f:
            f.write("x\n")
        t = hh.unfinished_tail("KEPT: something merged\n")
        check("an output with no script footer gets the report, naming a changed file no session made", t.startswith("\n" + hh.UNFINISHED_HEAD) and "changed by no session: 1 file(s) not committed: /a.txt" in t, t)
        check("an output that already ends with a script footer gets nothing more", hh.unfinished_tail("...\n=== NEXT SCRIPT NUMBER: 12 ===\n") == "")
        hh.MODE = "nogit"
        check("outside git mode it gets nothing", hh.unfinished_tail("some output") == "")
    except StopIteration:
        print("SKIP the in-process tail checks (the Rust test suite_ports::unfinished_tail has them)")
    finally:
        os.chdir(old)
    ws = os.path.join(tmp, "ws")
    os.makedirs(ws)
    git = lambda *a: subprocess.run(["git"] + list(a), cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    git("init", "-q")
    git("config", "user.email", "t@example.com")
    git("config", "user.name", "t")
    with open(os.path.join(ws, "a.txt"), "w") as f:
        f.write("line 0\n")
    git("add", "-A")
    git("commit", "-qm", "init")
    env = dict((k, v) for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID"))
    script = "@SCRIPT [C: run 1]\n@WORKSPACE %s\n@SESSION writer | writer work\n@SCOPE b work | b.txt\n@NEW_FILE /b.txt\nzzz\n@END_NEW_FILE\n" % ws
    p = subprocess.run([sys.executable, HARNESS], input=script.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env)
    block = p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== UNFINISHED WORK")[-1]
    check("in the run that changes a file, the footer already lists it under the session that changed it", "writer" in block and "1 file(s) changed but not committed: /b.txt" in block and "changed by no session" not in block, block)
    shutil.rmtree(tmp, ignore_errors=True)
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
