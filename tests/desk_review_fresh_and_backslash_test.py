# /llm_harness/tests/desk_review_fresh_and_backslash_test.py
"""Tests that a waiting --trust review reloads when new commits land on HEAD, and that @DESK preserves Windows backslashes in arguments."""
import os
from harness_source import project_dir
MEMORY_DIR = project_dir()
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import harness as hh


def run():
    tmp = tempfile.mkdtemp(prefix="desk_rev_")
    home = os.path.join(tmp, "home")
    ws = os.path.join(tmp, "ws")
    os.makedirs(os.path.join(ws, MEMORY_DIR), exist_ok=True)
    os.makedirs(home, exist_ok=True)

    old_cwd = os.getcwd()
    old_env = dict(os.environ)
    old_rev_rows = hh.desk_review_rows
    old_desk_open = hh.desk_open
    old_desk_wait = hh.desk_wait
    checks = 0

    try:
        os.environ["LLM_HARNESS_HOME"] = home
        os.environ["LLM_HARNESS_NO_REAL_TABS"] = "1"
        os.environ["LLM_HARNESS_DESK_TEST_TAB"] = "1"

        subprocess.run(["git", "init"], cwd=ws, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        subprocess.run(["git", "config", "user.email", "t@t.local"], cwd=ws, check=True)
        subprocess.run(["git", "config", "user.name", "t"], cwd=ws, check=True)
        open(os.path.join(ws, "a.txt"), "w").write("1\n")
        subprocess.run(["git", "add", "a.txt"], cwd=ws, check=True)
        subprocess.run(["git", "commit", "-m", "c1"], cwd=ws, check=True, stdout=subprocess.DEVNULL)
        s1 = hh.git_head_stamp(ws)
        assert s1 and ":" in s1, "bad stamp 1: %r" % (s1,)

        os.chdir(ws)
        hh.enter_workspace(ws)

        # 1. Waiting --trust review cache refreshes when HEAD advances
        calls = []
        def fake_rev_rows(item):
            st = hh.git_head_stamp(item.get("ws") or ws)
            calls.append(st)
            return ["  HEAD=" + st]

        hh.desk_review_rows = fake_rev_rows
        item = hh.desk_cmd_item("s1", ws, ["--trust", "review"], "--trust review")
        cache = {}
        hh.desk_entries("s1", ws, cache)
        assert len(calls) == 1 and calls[0] == s1, calls
        # Second call with same HEAD uses cache
        hh.desk_entries("s1", ws, cache)
        assert len(calls) == 1, "reloaded without HEAD change: %r" % (calls,)
        # New commit lands -> HEAD changes -> review cache must reload
        open(os.path.join(ws, "a.txt"), "w").write("2\n")
        subprocess.run(["git", "add", "a.txt"], cwd=ws, check=True)
        subprocess.run(["git", "commit", "-m", "c2"], cwd=ws, check=True, stdout=subprocess.DEVNULL)
        s2 = hh.git_head_stamp(ws)
        assert s2 != s1
        hh.desk_entries("s1", ws, cache)
        assert len(calls) == 2 and calls[1] == s2, "did not reload after commit: %r" % (calls,)
        print("PASS waiting --trust review reloads automatically when new commits land")
        checks += 1

        # 2. @DESK preserves Windows backslashes in command arguments
        captured = []
        orig_cmd_item = hh.desk_cmd_item
        def cap_cmd_item(session, w, argv, args):
            captured.append(list(argv))
            return orig_cmd_item(session, w, argv, args)
        hh.desk_cmd_item = cap_cmd_item
        hh.desk_open = lambda s, w: "test"
        hh.desk_wait = lambda it, secs, w=None: None
        try:
            hh.desk_send_cmd({"session": "s2"}, r'--role contributor E:\Work\Me\llm_harness')
            hh.desk_send_cmd({"session": "s2"}, r'--role contributor "E:\Work\My Repo\llm_harness"')
        finally:
            hh.desk_cmd_item = orig_cmd_item
        if os.name == "nt":
            assert captured[0] == ["--role", "contributor", r"E:\Work\Me\llm_harness"], captured[0]
            assert captured[1] == ["--role", "contributor", r"E:\Work\My Repo\llm_harness"], captured[1]
        print("PASS @DESK preserves Windows backslashes and unquotes quoted paths")
        checks += 1

        print("desk review fresh and backslash: %d/%d checks passed" % (checks, checks))
    finally:
        hh.desk_review_rows = old_rev_rows
        hh.desk_open = old_desk_open
        hh.desk_wait = old_desk_wait
        os.environ.clear()
        os.environ.update(old_env)
        os.chdir(old_cwd)
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    run()
