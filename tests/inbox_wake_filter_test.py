# /llm_harness/tests/inbox_wake_filter_test.py
"""@WAIT_MSG inbox wake filtering: ignore other sessions' terminal scripts and clean k/c/p --trust review keeps; still wake on --trust <me>, messages, and discard/rollback; LISTEN only fires for active sibling sessions or open waits. The first part runs the given harness (a host chat's background wait, the user's runs and --trust at the same time); the made-up run records and the stale sibling are checked in-process on harness.py only."""
import contextlib
import io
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

    def waiting(secs, during):
        """worker-a's background inbox wait, as its host runs it, while during() happens; the wait's output."""
        p = subprocess.Popen([sys.executable, HARNESS], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=chat("worker-a"), cwd=ws)
        p.stdin.write(text("worker-a", "@WAIT_MSG inbox | %d" % secs))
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
    # Comment: worker-a has just waited on its inbox and counts as listening, so LISTEN is read from a chat that never waited, beside active siblings
    run("active-peer", "@LIST_DIR /", chat("active-peer"))
    out = run("worker-b", "@LIST_DIR /", chat("worker-b"))
    check("LISTEN fires when an active sibling session exists", "=== LISTEN" in out and "active sibling session(s)" in out, [l for l in out.splitlines() if "LISTEN" in l] or out[-600:])


def main():
    program()
    try:
        sys.path.insert(0, os.path.dirname(HARNESS))
        import harness as hh  # noqa: F401
    except ImportError:
        print("SKIP the made-up run records (a clean --trust review keep, a script with no session) and the stale sibling (wait_inbox, user_runs_path, desk_dir, _sig_not_listening): they call harness.py's functions with records it writes itself")
        print("inbox wake filter: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
        sys.exit(0 if all(RESULTS) else 1)
    in_process(hh)


def in_process(hh):
    ws = tempfile.mkdtemp(prefix="harness-inbox-filter-")
    old_cwd = os.getcwd()
    try:
        os.chdir(ws)
        hh.MODE = "nogit"
        hh.GIT_DIR = None
        hh.CURRENT_SESSION = "worker-a"
        os.makedirs(hh.HARNESS_DIR, exist_ok=True)
        hh.save_json(hh.sessions_path(), {
            "worker-a": {"aim": "work", "last_active": time.time()},
            "stale-old": {"aim": "old", "last_active": time.time() - 7200},
        })

        # 1. Unrelated session's terminal script (session="other" or session=None generic "a script") and clean k/c/p --trust review keep must NOT wake worker-a.
        now = time.time() + 10.0
        hh.save_json(hh.user_runs_path(), {
            hh.trust_key(): [
                {"at": now, "what": "a script", "lines": ["ok"], "seen": []},
                {"at": now, "what": "a script", "session": "proj-advisor", "lines": ["ok"], "seen": []},
                {"at": now, "what": "the chat's script 123 (--trust review), answered with p in its desk tab", "session": "worker-a", "lines": ["KEPT: merged"], "seen": []},
            ]
        })
        os.makedirs(hh.desk_dir(), exist_ok=True)
        done_p = os.path.join(hh.desk_dir(), "%s.rev1.done.json" % hh.desk_name("worker-a"))
        hh.save_json(done_p, {"state": "ran", "exit": 0, "at": now, "output": ["CHECKPOINT ...", "KEPT: trust/worker-a merged into main"]})
        os.utime(done_p, (now, now))

        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            hh.wait_inbox("worker-a", 2.4)
        out = buf.getvalue()
        check("unrelated scripts and clean k/c/p trust-review keeps do NOT wake wait_inbox",
              "no message for worker-a within" in out, out)

        # 2. Direct --trust worker-a (session=None) DOES wake worker-a immediately.
        hh.save_json(hh.user_runs_path(), {
            hh.trust_key(): [
                {"at": time.time() + 10.0, "what": "--trust worker-a", "lines": ["TRUST ON"], "seen": []},
            ]
        })
        buf2 = io.StringIO()
        with contextlib.redirect_stdout(buf2):
            hh.wait_inbox("worker-a", 4.0)
        out2 = buf2.getvalue()
        check("--trust worker-a still wakes wait_inbox immediately",
              "--trust worker-a" in out2 and "no message for" not in out2, out2)

        # 3. _sig_not_listening stays quiet when only stale sessions exist, and fires when an active sibling exists.
        old_agent, old_freg, old_fsess = hh.agent_mode, hh.foot_reg, hh.foot_session
        hh.agent_mode = lambda: True
        hh.foot_reg = lambda: hh.load_json(hh.sessions_path(), {})
        hh.foot_session = lambda: "worker-a"
        try:
            quiet = hh._sig_not_listening()
            check("LISTEN stays quiet when only stale/inactive sessions exist", quiet == "", quiet)
            hh.save_json(hh.sessions_path(), {
                "worker-a": {"aim": "work", "last_active": time.time()},
                "active-peer": {"aim": "active", "last_active": time.time()},
            })
            loud = hh._sig_not_listening()
            check("LISTEN fires when an active sibling session exists", "1 active sibling" in loud, loud)
        finally:
            hh.agent_mode, hh.foot_reg, hh.foot_session = old_agent, old_freg, old_fsess
    finally:
        os.chdir(old_cwd)

    print("inbox wake filter: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
