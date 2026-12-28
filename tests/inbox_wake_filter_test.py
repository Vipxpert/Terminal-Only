# /llm_harness/tests/inbox_wake_filter_test.py
"""@WAIT_MSG inbox wake filtering: ignore other sessions' terminal scripts and clean k/c/p --trust review keeps; still wake on --trust <me>, messages, and discard/rollback; LISTEN only fires for active sibling sessions or open waits. The first part runs the given harness (a host chat's background wait, the user's runs and --trust at the same time); the made-up run records and the stale sibling are checked in Rust (engine::suite_ports_left::inbox_wake_filter)."""
import json
import os
import subprocess
import sys
import tempfile
import time

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO_ROOT, "harness.py")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def program():
    base = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE", "CODEX_")) or k in ("LLM_HARNESS_SELF", "LLM_HARNESS_BIN")}
    base.update(LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="inbox-filter-home-"), LLM_SKIP_DOCKER="1")
    ws = tempfile.mkdtemp(prefix="inbox-filter-prog-")
    # Comment (constraint): --trust keeps its work on a git checkpoint, so the project is a git repository from its first run (else --trust sets git up and the session record moves)
    for args in (["init", "-q"], ["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "init"]):
        subprocess.run(["git"] + args, cwd=ws, check=True)
    chat = lambda s: dict(base, CLAUDE_CODE_SESSION_ID="host-" + s, LLM_HARNESS_NO_PROMPT="1")
    text = lambda s, line: ("@WORKSPACE %s\n@SESSION %s | inbox\n%s\n" % (ws, s, line)).encode("utf-8")

    def run(s, line, env):
        return subprocess.run([sys.executable, HARNESS], input=text(s, line), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env, cwd=ws, timeout=120).stdout.decode("utf-8", "replace")

    def waiting(secs, during, extra=""):
        """worker-a's background inbox wait, as its host runs it, while during() happens; the wait's output."""
        p = subprocess.Popen([sys.executable, HARNESS], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=chat("worker-a"), cwd=ws)
        p.stdin.write(text("worker-a", "@WAIT_MSG inbox %s| %d" % (extra, secs)))
        p.stdin.close()
        time.sleep(1.5)
        during()
        out = p.stdout.read().decode("utf-8", "replace")
        p.wait(timeout=60)
        return out

    run("worker-a", "@LIST_DIR /", chat("worker-a"))
    out = waiting(5, lambda: run("proj-advisor", "@LIST_DIR /", base))
    check("another session's script run at the terminal does not wake the wait", "no message for worker-a within" in out, out[-900:])
    t0 = time.time()
    out = waiting(20, lambda: subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--trust", "worker-a"], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=base, timeout=120))
    check("--trust worker-a, typed by the user, wakes the wait at once", time.time() - t0 < 15 and "--trust worker-a" in out and "no message for" not in out, out[-900:])
    # Comment (constraint): the keep is a made-up record in the user's run list, since a real review needs their key at a terminal
    where = [os.path.join(d, "user_runs.json") for d, _, names in os.walk(base["LLM_HARNESS_HOME"]) if "user_runs.json" in names]
    check("the user's run list is on disk", len(where) == 1, where)

    def keep():
        with open(where[0], encoding="utf-8") as f:
            data = json.load(f)
        data.setdefault(os.path.realpath(ws), []).append({"at": time.time(), "what": "the chat's script 1-ab (--trust review), answered with c in its desk tab", "lines": ["KEPT: merged"], "seen": [], "session": "worker-a"})
        with open(where[0], "w", encoding="utf-8") as f:
            json.dump(data, f)

    out = waiting(5, keep)
    check("a clean keep does not wake a chat that did not ask for the key", "no message for worker-a within" in out, out[-900:])
    run("worker-a", "@LIST_DIR /", chat("worker-a"))
    t0 = time.time()
    out = waiting(20, keep, "| desk ")
    check("with desk, a clean keep wakes the chat that asked for it", time.time() - t0 < 15 and "answered with c" in out and "no message for" not in out, out[-900:])
    out = run("worker-a", "@LIST_DIR /", chat("worker-a"))
    check("what the user ran comes with the chat's next run, not only in the background wait it cannot read", "THE USER RAN" in out and "KEPT: merged" in out, out[-900:])
    out = waiting(4, lambda: None, "| desk ")
    check("an answer the chat was already shown does not wake it again", "no message for worker-a within" in out, out[-900:])
    keep()
    t0 = time.time()
    out = waiting(20, lambda: None, "| desk ")
    check("a key pressed just before the listener began still wakes the chat", time.time() - t0 < 15 and "answered with c" in out, out[-900:])
    # Comment: worker-a has just waited on its inbox and counts as listening, so LISTEN is read from a chat that never waited, beside active siblings
    run("active-peer", "@LIST_DIR /", chat("active-peer"))
    out = run("worker-b", "@LIST_DIR /", chat("worker-b"))
    check("LISTEN fires when an active sibling session exists", "=== LISTEN" in out and "active sibling session(s)" in out, [l for l in out.splitlines() if "LISTEN" in l] or out[-600:])


def main():
    program()
    print("inbox wake filter: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
