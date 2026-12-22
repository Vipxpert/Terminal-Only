# /llm_harness/tests/inspect_test.py
"""Inspect-mode test: in a folder put in inspect mode a read leaves the project untouched and the state appears outside it; an edit and @RUN are refused; after --inspect off the harness writes its usual state in the project again. Runs on a fake home so the real inspect settings are untouched."""
import os, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def main():
    home = tempfile.mkdtemp(prefix="harness-inspect-home-")
    ws = tempfile.mkdtemp(prefix="harness-inspect-ws-")
    open(os.path.join(ws, "keep.txt"), "w").write("x")
    env = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
    env.update(USERPROFILE=home, HOME=home)

    def cli(*args):
        return subprocess.run([sys.executable, HARNESS] + list(args), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env).stdout.decode("utf-8", "replace")

    def run(body):
        COUNT[0] += 1
        text = "@SCRIPT [P: inspect test %d]\n@WORKSPACE %s\n@SESSION a | a work\n%s\n" % (COUNT[0], ws, body)
        return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180, env=env).stdout.decode("utf-8", "replace")

    cli("--inspect", "on", ws)
    out = run("@LIST_DIR /")
    state = os.path.join(home, ".llm_harness", "inspect")
    check("a read in an inspected folder leaves the project untouched and the state appears outside it", "INSPECT MODE" in out and os.listdir(ws) == ["keep.txt"] and os.path.isdir(state) and bool(os.listdir(state)), (out, os.listdir(ws)))
    out = run("@NEW_FILE /new.txt\nx\n@END_NEW_FILE")
    check("an edit is refused and its file is not created", "[REFUSED] inspect mode" in out and not os.path.exists(os.path.join(ws, "new.txt")), out)
    out = run("@RUN echo hi")
    check("@RUN is refused", "[REFUSED] inspect mode" in out, out)
    cli("--inspect", "off", ws)
    out = run("@LIST_DIR /")
    check("after --inspect off the harness writes its usual state in the project again", "INSPECT MODE" not in out and MEMORY_DIR in os.listdir(ws), (out, os.listdir(ws)))
    out = run("@RUN python harness.py --inspect on .")
    check("@RUN cannot run --inspect, so an AI cannot switch inspect mode on or off", "[REFUSED]" in out and "--inspect" in out and "user's own commands" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
