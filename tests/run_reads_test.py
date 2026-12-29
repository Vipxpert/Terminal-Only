# /llm_harness/tests/run_reads_test.py
"""One run asks for the project's folder as rarely as it can, since on a network drive each request is a round trip, and the session page is still up to date when the run ends."""
import os, re, shutil, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else ""
if HARNESS.endswith(".py"):
    # Comment: tools/rust_suite.sh hands each test a .py file that starts the program, and names the program here
    HARNESS = os.environ.get("LLM_HARNESS_BIN", "")
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    ..." + str(out)[-1800:].replace("\n", "\n    "))


def main():
    if not os.path.isfile(HARNESS) or not sys.platform.startswith("linux") or not shutil.which("cc"):
        print("SKIP counting needs the Rust program, Linux and a C compiler")
        return 0
    out = subprocess.run([sys.executable, os.path.join(ROOT, "tools", "file_calls.py"), HARNESS], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=120).stdout
    total = re.search(r"asked (\d+) times", out)
    opens = re.search(r"(\d+) open +\.git/terminal-only/sessions\.json\n", out)
    # Comment: before 2026-12-29 a run asked 659 times and opened the registry 99 times; the limits leave room for a new feature, not for a loop
    check("a run asks fewer than 520 times", total and int(total.group(1)) < 520, out)
    check("a run opens the session registry fewer than 45 times", opens and int(opens.group(1)) < 45, out)

    base = os.path.realpath(tempfile.mkdtemp(prefix="harness-reads-"))
    ws = os.path.join(base, "proj")
    subprocess.run(["git", "init", "-q", "-b", "main", ws], check=True)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "CODEX", "OPENCODE", "LLM_HARNESS_"))}
    env.update(HOME=base, LLM_HARNESS_HOME=os.path.join(base, "home"), LLM_HARNESS_SELF=os.path.join(ROOT, "harness.py"))
    for n in range(3):
        text = "@SESSION s%d | aim number %d\n@WORKSPACE %s\n@LIST_DIR /\n" % (n, n, ws)
        out = subprocess.run([HARNESS, "--engine"], input=text, env=env, cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=60).stdout
        with open(os.path.join(ws, ".git", "terminal-only", "session_tree_data.js")) as f:
            check("the page names session s%d as soon as its run ends" % n, "aim number %d" % n in f.read(), out)
    shutil.rmtree(base, ignore_errors=True)
    print("run reads: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
