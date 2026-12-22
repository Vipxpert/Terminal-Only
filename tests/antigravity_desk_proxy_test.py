# /llm_harness/tests/antigravity_desk_proxy_test.py
"""Tests for the trusted Antigravity desk-tab proxy (Docker sandbox_run and checkpoint-branch git_commit)."""
import os
import shutil
from harness_source import project_dir
MEMORY_DIR = project_dir()
import subprocess
import sys
import tempfile
import threading
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import harness as hh


def run():
    tmp = tempfile.mkdtemp(prefix="ag_proxy_")
    home = os.path.join(tmp, "home")
    ws = os.path.join(tmp, "ws")
    os.makedirs(os.path.join(ws, MEMORY_DIR), exist_ok=True)
    os.makedirs(home, exist_ok=True)

    old_cwd = os.getcwd()
    old_env = dict(os.environ)
    old_sb_args = hh.sandbox_args
    checks = 0

    try:
        os.environ["LLM_HARNESS_HOME"] = home
        os.environ["LLM_HARNESS_AGENT"] = "antigravity"
        os.environ["LLM_HARNESS_HOST_SESSION"] = "ag-p1"
        os.environ["LLM_HARNESS_NO_REAL_TABS"] = "1"

        subprocess.run(["git", "init"], cwd=ws, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        subprocess.run(["git", "config", "user.email", "t@t.local"], cwd=ws, check=True)
        subprocess.run(["git", "config", "user.name", "t"], cwd=ws, check=True)
        open(os.path.join(ws, "a.txt"), "w").write("v1\n")
        subprocess.run(["git", "add", "a.txt"], cwd=ws, check=True)
        subprocess.run(["git", "commit", "-m", "init"], cwd=ws, check=True, stdout=subprocess.DEVNULL)
        base_br = subprocess.check_output(["git", "rev-parse", "--abbrev-ref", "HEAD"], cwd=ws).decode().strip()

        os.chdir(ws)
        hh.enter_workspace(ws)

        def _serve_bg(stop_ev):
            while not stop_ev.is_set():
                hh.desk_proxy_serve_once("s1")
                time.sleep(0.05)

        stop_ev = threading.Event()
        th = threading.Thread(target=_serve_bg, args=(stop_ev,), daemon=True)
        th.start()

        try:
            # 1. Refused when session is not trusted
            res = hh.desk_proxy_call("s1", {"kind": "sandbox_run", "cmd": "echo hi", "timeout": 10}, wait_secs=5)
            assert res and res.get("ok") is False and "not currently trusted" in (res.get("err") or ""), res
            print("PASS proxy refuses requests when session is not trusted")
            checks += 1

            # 2. Trusted sandbox_run executes strictly via sandbox_args and returns output
            hh.save_trust(hh.trust_key(), {
                "session": "s1",
                "host": "antigravity",
                "host_session_id": "ag-p1",
                "since": time.time(),
                "until": None,
                "sandbox": {"image": "python:3.12", "container": "fake"},
                "checkpoint": {"branch": "trust/s1-cp", "base_branch": base_br},
            })
            hh.sandbox_args = lambda sb, cmd, timeout: ([sys.executable, "-c", "print('in-sandbox:' + %r)" % cmd], None)
            res = hh.desk_proxy_call("s1", {"kind": "sandbox_run", "cmd": "pytest", "timeout": 10}, wait_secs=5)
            assert res and res.get("ok") is True and res.get("rc") == 0 and "in-sandbox:pytest" in (res.get("out") or ""), res
            print("PASS proxy executes trusted sandbox_run via sandbox_args and returns output")
            checks += 1

            # 3. git_commit refused when HEAD is NOT on checkpoint branch
            open(os.path.join(ws, "a.txt"), "w").write("v2\n")
            res = hh.desk_proxy_call("s1", {"kind": "git_commit", "msg": "feat: x", "paths": ["a.txt"], "add_all": True}, wait_secs=5)
            assert res and res.get("ok") is False and "not on checkpoint branch" in (res.get("err") or ""), res
            print("PASS proxy refuses git_commit when HEAD is not on the checkpoint branch")
            checks += 1

            # 4. git_commit succeeds when HEAD is on checkpoint branch
            subprocess.run(["git", "checkout", "-b", "trust/s1-cp"], cwd=ws, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            res = hh.desk_proxy_call("s1", {"kind": "git_commit", "msg": "feat: proxied commit", "paths": ["a.txt"], "add_all": True}, wait_secs=5)
            assert res and res.get("ok") is True and res.get("rc") == 0 and res.get("sha"), res
            log = subprocess.check_output(["git", "log", "-n", "1", "--oneline"], cwd=ws).decode()
            assert "feat: proxied commit" in log, log
            print("PASS proxy commits on the checkpoint branch and returns short SHA")
            checks += 1
        finally:
            stop_ev.set()
            th.join(timeout=2)

        print("antigravity desk proxy: %d/%d checks passed" % (checks, checks))
    finally:
        hh.sandbox_args = old_sb_args
        os.environ.clear()
        os.environ.update(old_env)
        os.chdir(old_cwd)
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    run()
