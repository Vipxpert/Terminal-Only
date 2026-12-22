# /llm_harness/tests/unfinished_work_test.py
"""Unfinished-work footer test: in git mode the session footer names each session whose scope holds changed files not yet committed, with its aim and the count and names of those files, and one more line counts the changed files no session holds; the harness's own memory is left out, the block ends the footer after the rules, a clean project says none in one line, and outside git mode nothing is shown. Runs the given harness."""
import importlib.util, os, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def run(ws, session, *lines):
    text = "\n".join(["@SCRIPT [C: %s %d]" % (session, len(RESULTS)), "@WORKSPACE " + ws, "@SESSION %s | %s work" % (session, session)] + list(lines)) + "\n"
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION", "CODEX_", "OPENCODE_"))}
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120).stdout.decode("utf-8", "replace").replace("\r", "")


def git(ws, *args):
    subprocess.run(["git", "-C", ws, "-c", "user.name=t", "-c", "user.email=t@t"] + list(args), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def main():
    ws = tempfile.mkdtemp(prefix="harness-unfinished-")
    git(ws, "init", "-q")
    for f in ("a.txt", "c.txt"):
        open(os.path.join(ws, f), "w").write("one\n")
    git(ws, "add", "-A")
    git(ws, "commit", "-q", "-m", "start")
    out = run(ws, "alpha", "@LIST_DIR /")
    check("a clean project with no session in the middle of something says none in one line", "=== UNFINISHED WORK: none" in out and "=== UNFINISHED WORK (" not in out, out[-1500:])
    run(ws, "alpha", "@SCOPE alpha work | a.txt", "@TEXT_REPLACE /a.txt", "=== OLD ===", "one", "=== NEW ===", "two", "=== END ===")
    open(os.path.join(ws, "b.txt"), "w").write("new\n")
    out = run(ws, "beta", "@LIST_DIR /")
    block = out.split("=== UNFINISHED WORK", 1)[-1]
    check("the footer has an unfinished-work block in git mode", "=== UNFINISHED WORK (" in out, out[-1500:])
    at = out.rindex("=== UNFINISHED WORK")
    check("the block ends the footer, after the rules, so it is the last thing above the copy and PASTE IT INTO", at > out.rindex("=== NEXT SCRIPT NUMBER") and at > out.rindex("=== L1 CONTRACT") and "\n===" not in out[at + 3:] and "\n[" not in out[at + 3:], out[-1500:])
    check("it names the session that changed the file, with its aim, where to continue it and the file", "alpha | aim: alpha work | chat: " in block and "1 file(s) changed but not committed: /a.txt" in block, block)
    check("a changed file no session changed is counted apart", "changed by no session: 1 file(s) not committed: /b.txt" in block, block)
    check("the harness's own memory and untouched files are left out", MEMORY_DIR not in block and "c.txt" not in block, block)
    check("a session that only read is not listed", "\n  beta" not in block, block)
    spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
    hh = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(hh)
    except ImportError:
        print("SKIP the plain-mode check (in-process; the Rust test suite_ports::unfinished_work has it)")
        hh = None
    if hh is not None:
        hh.MODE = "plain"
        check("outside git mode nothing is shown", hh.unfinished_work_lines({"alpha": {"aim": "x"}}, "alpha") == [])
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
