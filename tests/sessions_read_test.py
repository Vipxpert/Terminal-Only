# /llm_harness.swarm-readme-intro-integrate/tests/sessions_read_test.py
"""In auto-shell, @SESSIONS is a read: a script holding it runs at once and lists the sessions, never goes to the desk or is refused, and the desk counts it with the thinking, not the changes; a session operation such as @BORROW is still held back."""
import importlib.util, os, subprocess, sys, tempfile

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO, "harness.py")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def main():
    home, ws = tempfile.mkdtemp(prefix="harness-sr-home-"), tempfile.mkdtemp(prefix="harness-sr-ws-")
    subprocess.run(["git", "init", "-q", ws])
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE_SESSION", "CODEX_", "OPENCODE_"))}
    env.update(LLM_HARNESS_HOME=home, LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION="h-sr", LLM_HARNESS_NO_REAL_TABS="1")

    def run(*lines):
        payload = "\n".join(["@WORKSPACE " + ws] + list(lines) + [""])
        p = subprocess.run([sys.executable, HARNESS], input=payload.encode("utf-8"), env=env, cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
        return p.stdout.decode("utf-8", "replace")

    out = run("@SESSION reader | look around", "@SESSIONS")
    marks = {"listed": "=== SESSIONS ===" in out, "refused": "[REFUSED] session operation" in out, "sent to the desk": "went to the tab" in out or "went on its own" in out}
    check("a script with @SESSIONS runs and lists the sessions, with no refusal and no desk", marks["listed"] and not marks["refused"] and not marks["sent to the desk"], (marks, out[:1500]))
    out = run("@SESSION reader | look around", "@BORROW other")
    check("a real session operation is still held back", "=== SESSIONS ===" not in out and ("[REFUSED]" in out or "[DESK]" in out or "session operation" in out), out)
    os.environ["LLM_HARNESS_HOME"] = home
    spec = importlib.util.spec_from_file_location("lh_sessions_read", HARNESS)
    m = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(m)
    except ImportError:
        print("SKIP the desk category check (in-process; the Rust test suite_ports::sessions_read has it)")
        m = None
    if m is not None: check("the desk counts a script with @SESSIONS as a read, not a change", not m.DESK_CHANGE_RE.search("@SESSION a\n@SESSIONS\n") and m.DESK_CHANGE_RE.search("@SESSION a\n@BORROW b\n"))
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
