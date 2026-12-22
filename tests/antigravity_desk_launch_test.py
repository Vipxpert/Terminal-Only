# /llm_harness/tests/antigravity_desk_launch_test.py
"""Tests that Antigravity opens its desk tab from the outside-sandbox --new-turn hook, not from inside the sandboxed script run."""
import io
import os
import shutil
from harness_source import project_dir
MEMORY_DIR = project_dir()
import sys
import tempfile
from contextlib import redirect_stdout

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import harness as hh


def run():
    tmp = tempfile.mkdtemp(prefix="ag_desk_")
    home = os.path.join(tmp, "home")
    ws = os.path.join(tmp, "ws")
    os.makedirs(os.path.join(ws, MEMORY_DIR), exist_ok=True)
    os.makedirs(home, exist_ok=True)

    old_cwd = os.getcwd()
    old_argv = list(sys.argv)
    old_env = dict(os.environ)
    old_launch = hh.win_launch_tab
    old_alive = hh.desk_tab_alive
    old_avail = hh.desk_available

    launches = []
    alive_flag = [False]
    checks = 0

    def fake_launch(group, title, cmd, cwd, **kw):
        launches.append((title, cwd))
        return "wt"

    try:
        os.environ["LLM_HARNESS_HOME"] = home
        os.environ["LLM_HARNESS_AGENT"] = "antigravity"
        os.environ["LLM_HARNESS_HOST_SESSION"] = "ag-test-1"
        os.environ.pop("LLM_HARNESS_NO_REAL_TABS", None)
        os.environ.pop("LLM_SUITE_RUN", None)
        os.environ.pop("LLM_HARNESS_DESK", None)
        os.environ.pop("LLM_HARNESS_DESK_TEST_TAB", None)
        os.environ.pop("LLM_HARNESS_SWARM_WORKER", None)

        hh.win_launch_tab = fake_launch
        hh.desk_tab_alive = lambda rec: alive_flag[0]
        hh.desk_available = lambda: True

        # 1. Sandboxed script run (no --new-turn) must not launch a doomed tab
        sys.argv = ["harness.py"]
        os.chdir(ws)
        res = hh.desk_open("s1", ws)
        assert res is None and not launches, "sandboxed desk_open launched: %r %r" % (res, launches)
        print("PASS sandboxed Antigravity run skips spawning a doomed desk console")
        checks += 1

        # Seed host -> session mapping in agent_turn.json
        hh.enter_workspace(ws)
        hh.save_json(hh.agent_turn_path(), {"hosts": {"ag-test-1": {"turn": 0, "events": [], "session": "s1"}}})

        # 2. --new-turn on turn start opens desk tab outside the sandbox
        sys.argv = ["harness.py", "--workspace", ws, "--new-turn", "ev-1", "--last-only"]
        buf = io.StringIO()
        with redirect_stdout(buf):
            hh.new_turn_cli()
        assert len(launches) == 1 and launches[0][0] == "s1", "new turn did not launch desk: %r" % (launches,)
        print("PASS --new-turn on turn start opens the desk tab outside the sandbox")
        checks += 1

        # 3. --new-turn on continues (same event) also opens desk tab if still closed
        launches.clear()
        buf = io.StringIO()
        with redirect_stdout(buf):
            hh.new_turn_cli()
        assert "continues" in buf.getvalue() and len(launches) == 1, "continues did not launch desk: %r %r" % (buf.getvalue(), launches)
        print("PASS --new-turn on continues opens the desk tab when still closed")
        checks += 1

        # 4. When desk tab is already alive, neither call launches a second tab
        launches.clear()
        alive_flag[0] = True
        sys.argv = ["harness.py", "--workspace", ws, "--new-turn", "ev-2", "--last-only"]
        buf = io.StringIO()
        with redirect_stdout(buf):
            hh.new_turn_cli()
        assert not launches, "launched when tab was already alive: %r" % (launches,)
        print("PASS --new-turn does not relaunch an already live desk tab")
        checks += 1

        print("antigravity desk launch: %d/%d checks passed" % (checks, checks))
    finally:
        hh.win_launch_tab = old_launch
        hh.desk_tab_alive = old_alive
        hh.desk_available = old_avail
        sys.argv[:] = old_argv
        os.environ.clear()
        os.environ.update(old_env)
        os.chdir(old_cwd)
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    run()
