# /llm_harness/tests/antigravity_trust_and_handoff_test.py
"""Tests for Antigravity desk heartbeat detection, @WAIT_MSG inbox waking on user runs/messages, Antigravity --trust skipping Docker, and fresh-start handoff frictions."""
import io
import os
import shutil
from harness_source import project_dir
MEMORY_DIR = project_dir()
import subprocess
import sys
import tempfile
import threading
import time
from contextlib import redirect_stdout

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import harness as hh


def run():
    tmp = tempfile.mkdtemp(prefix="ag_th_")
    home = os.path.join(tmp, "home")
    ws = os.path.join(tmp, "ws")
    os.makedirs(os.path.join(ws, MEMORY_DIR), exist_ok=True)
    os.makedirs(home, exist_ok=True)

    old_cwd = os.getcwd()
    old_argv = list(sys.argv)
    old_env = dict(os.environ)
    old_pid_alive = hh.pid_alive
    checks = 0

    try:
        os.environ["LLM_HARNESS_HOME"] = home
        os.environ["LLM_HARNESS_AGENT"] = "antigravity"
        os.environ["LLM_HARNESS_HOST_SESSION"] = "ag-new"
        os.environ["LLM_HARNESS_NO_REAL_TABS"] = "1"
        os.chdir(ws)
        hh.enter_workspace(ws)

        # 1. desk_tab_alive trusts fresh heartbeat inside Antigravity sandbox even when pid_alive is False
        sys.argv = ["harness.py"]
        hh.pid_alive = lambda pid: False
        assert hh.desk_tab_alive({"pid": 99999, "beat": time.time() - 3}) is True, "fresh beat in sandbox should be alive"
        assert hh.desk_tab_alive({"pid": 99999, "beat": time.time() - 30}) is False, "stale beat should be dead"
        sys.argv = ["harness.py", "--new-turn", "e1"]
        assert hh.desk_tab_alive({"pid": 99999, "beat": time.time() - 3}) is False, "outside sandbox (--new-turn) still requires pid_alive"
        print("PASS desk_tab_alive trusts fresh heartbeat inside Antigravity sandbox")
        checks += 1

        # 2. new_turn_cli lists unclaimed sessions when host has no session yet
        hh.save_json(hh.sessions_path(), {
            "worker-a": {"unclaimed": True, "aim": "fix desk"},
            "busy-b": {"aim": "active work"},
        })
        sys.argv = ["harness.py", "--workspace", ws, "--new-turn", "ev-t1", "--last-only"]
        buf = io.StringIO()
        with redirect_stdout(buf):
            hh.new_turn_cli()
        out = buf.getvalue()
        assert "UNCLAIMED: worker-a (fix desk)" in out and "busy-b" not in out, "turn 1 missing unclaimed: %r" % (out,)
        print("PASS turn-1 hook lists unclaimed sessions when none is bound yet")
        checks += 1

        # 3. user_runs_line skips pre-claim runs already seen by prior host, keeps unseen and post-claim runs
        now = time.time()
        hh.save_json(hh.sessions_path(), {"s1": {"aim": "x", "claimed_at": now - 10}})
        hh.save_json(hh.user_runs_path(), {
            hh.trust_key(): [
                {"session": "s1", "at": now - 60, "what": "old-seen", "lines": ["old"], "seen": ["claude-prev"]},
                {"session": "s1", "at": now - 40, "what": "while-unclaimed", "lines": ["unclaimed"], "seen": []},
                {"session": "s1", "at": now - 2, "what": "after-claim", "lines": ["fresh"], "seen": []},
            ]
        })
        hh.CURRENT_SESSION = "s1"
        buf = io.StringIO()
        with redirect_stdout(buf):
            hh.user_runs_line(mark_seen=False)
        out = buf.getvalue()
        assert "old-seen" not in out and "while-unclaimed" in out and "after-claim" in out, "unexpected replay: %r" % (out,)
        print("PASS user_runs_line skips pre-claim runs already seen by prior host")
        checks += 1

        # 4. wait_inbox wakes when a user terminal run (--trust) lands in user_runs.json
        hh.save_json(hh.sessions_path(), {"s1": {"aim": "x"}})
        hh.save_json(hh.user_runs_path(), {hh.trust_key(): []})
        woke_out = []
        def _run_wait():
            b = io.StringIO()
            with redirect_stdout(b):
                hh.wait_inbox("s1", 10)
            woke_out.append(b.getvalue())
        t = threading.Thread(target=_run_wait)
        t.start()
        time.sleep(0.4)
        hh.save_json(hh.user_runs_path(), {
            hh.trust_key(): [{"session": "s1", "at": time.time(), "what": "--trust s1", "lines": ["TRUST"], "seen": []}]
        })
        t.join(timeout=8)
        assert not t.is_alive(), "wait_inbox did not wake on --trust"
        assert "--trust s1" in (woke_out[0] if woke_out else ""), "wake reason missing --trust: %r" % (woke_out,)
        print("PASS @WAIT_MSG inbox wakes when user runs --trust at their terminal")
        checks += 1

        # 5. SINCE THE HANDOFF prints oneline commits inline
        git_ws = os.path.join(tmp, "gws")
        os.makedirs(os.path.join(git_ws, MEMORY_DIR), exist_ok=True)
        subprocess.run(["git", "init"], cwd=git_ws, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        subprocess.run(["git", "config", "user.email", "t@t.local"], cwd=git_ws, check=True)
        subprocess.run(["git", "config", "user.name", "t"], cwd=git_ws, check=True)
        open(os.path.join(git_ws, "a.txt"), "w").write("1\n")
        subprocess.run(["git", "add", "a.txt"], cwd=git_ws, check=True)
        subprocess.run(["git", "commit", "-m", "first"], cwd=git_ws, check=True, stdout=subprocess.DEVNULL)
        h1 = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=git_ws).decode().strip()
        br = subprocess.check_output(["git", "rev-parse", "--abbrev-ref", "HEAD"], cwd=git_ws).decode().strip()
        open(os.path.join(git_ws, "a.txt"), "w").write("2\n")
        subprocess.run(["git", "add", "a.txt"], cwd=git_ws, check=True)
        subprocess.run(["git", "commit", "-m", "second handoff commit"], cwd=git_ws, check=True, stdout=subprocess.DEVNULL)
        os.chdir(git_ws)
        hh.enter_workspace(git_ws)
        hh.save_json(hh.sessions_path(), {
            "s2": {"unclaimed": True, "aim": "a", "brief": "Decisions: none. Left: x", "created_by": "s2", "handoff": {"by": "s2", "text": "x", "head": h1, "branch": br}}
        })
        buf = io.StringIO()
        P = hh.parse_payload("@SESSION s2 | a")
        P["id"], P["num"] = "S-1", 1
        with redirect_stdout(buf):
            hh.touch_session(P)
        out = buf.getvalue()
        assert "SINCE THE HANDOFF" in out and "second handoff commit" in out, "inline commit missing: %r" % (out,)
        print("PASS SINCE THE HANDOFF prints oneline commit subjects inline")
        checks += 1

        # 6. Desk-approved yes/no confirmation works when stdout is piped (not a tty), while free-text and agent_mode still refuse
        old_isatty = os.isatty
        try:
            os.isatty = lambda fd: False
            os.environ.pop("LLM_HARNESS_AGENT", None)
            os.environ.pop("LLM_HARNESS_NO_PROMPT", None)
            os.environ["LLM_HARNESS_DESK_APPROVED"] = "1"
            assert hh.ask_console("Proceed? ") == "y", "desk-approved yes/no ask_console should return 'y'"
            assert hh.ask_console("Paste URL: ", yes_no=False) is None, "desk-approved free-text ask_console must stay None"
            assert "LLM_HARNESS_DESK_APPROVED" not in hh.run_env(), "run_env must strip LLM_HARNESS_DESK_APPROVED"
            os.environ["LLM_HARNESS_AGENT"] = "antigravity"
            assert hh.ask_console("Proceed? ") is None, "agent_mode must never pass ask_console even with DESK_APPROVED"
            os.environ.pop("LLM_HARNESS_AGENT", None)
            hh.save_json(hh.sessions_path(), {
                "old-s": {"aim": "old", "last_active": time.time() - 120},
                "new-s": {"aim": "new", "last_active": time.time()},
            })
            P_to = hh.parse_payload("@SESSION new-s | new\n@TAKEOVER old-s")
            P_to["id"], P_to["num"] = "S-2", 2
            buf_to = io.StringIO()
            with redirect_stdout(buf_to):
                hh.takeover_directive(P_to)
            out_to = buf_to.getvalue()
            assert "[TAKEOVER] session new-s now holds what old-s held" in out_to, "desk-approved @TAKEOVER failed: %r" % (out_to,)
            print("PASS desk-approved yes/no ask_console completes @TAKEOVER without tty while blocking free-text and agent_mode")
            checks += 1
        finally:
            os.isatty = old_isatty
            os.environ.pop("LLM_HARNESS_DESK_APPROVED", None)

        print("antigravity trust and handoff: %d/%d checks passed" % (checks, checks))
    finally:
        hh.pid_alive = old_pid_alive
        sys.argv[:] = old_argv
        os.environ.clear()
        os.environ.update(old_env)
        os.chdir(old_cwd)
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    run()
