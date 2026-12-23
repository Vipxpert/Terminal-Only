# /llm_harness/tests/proxy_and_commit_order_test.py
"""Desk-tab proxy single-PID ownership + transient trust.json retry, and physical line-order @GIT_COMMIT dispatch."""
import json
import os
import subprocess
import sys
import tempfile

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO_ROOT, "harness.py")
# Comment (decision): the commit-order checks run the program; the desk-proxy checks replace functions inside harness.py (pid_alive, load_json, desk_proxy_call, desk_proxy_ready, record_run), so they run only against harness.py and skip, said, on the Rust engine
if os.path.basename(HARNESS) == "harness.py":
    sys.path.insert(0, os.path.dirname(HARNESS))
    import harness as hh  # noqa: E402
else:
    hh = None
IN_PROCESS = [
    ("duplicate desk tab skips proxy requests owned by another live PID", "desk_proxy_serve_once with pid_alive replaced"),
    ("transient empty trust.json read retries and avoids spurious untrusted error", "desk_proxy_serve_once with load_json replaced"),
    ("desk-proxy run_command rc=0 returns int 0 so post-RUN @GIT_COMMIT passes (not COMMIT HELD)", "run_command with desk_proxy_call, desk_proxy_ready and record_run replaced"),
    ("desk-proxy run_command rc!=0 returns int rc and sets RUN_FAILED + FAIL_KINDS", "run_command with desk_proxy_call replaced, RUN_FAILED and FAIL_KINDS read"),
]

ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def git(ws, *args):
    p = subprocess.run(["git"] + list(args), cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=30)
    return p.returncode, p.stdout.decode("utf-8", "replace").strip()


def run(ws, session, *lines):
    text = "\n".join(["@WORKSPACE " + ws, "@SESSION %s | order test" % session] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def in_process_proxy():
    # 1. Desk-proxy single-PID ownership: a stale duplicate tab (different PID) does not steal _proxy_*.req.json while owner PID is alive.
    ws_p = tempfile.mkdtemp(prefix="harness-proxy-race-")
    old_cwd = os.getcwd()
    try:
        os.chdir(ws_p)
        hh.MODE = "nogit"
        hh.GIT_DIR = None
        ddir = hh.desk_dir()
        os.makedirs(ddir, exist_ok=True)
        # Register another live PID (os.getppid()) as the active owner of tab 's1'.
        other_pid = os.getppid() if os.getppid() != os.getpid() else os.getpid() + 1
        hh.save_json(hh.desk_tab_path("s1"), {"pid": other_pid, "beat": 9999999999.0})
        req_p = os.path.join(ddir, "_proxy_%s_1-abcd.req.json" % hh.desk_name("s1"))
        hh.save_json(req_p, {"kind": "sandbox_run", "session": "s1", "host_session_id": "h1", "cmd": "echo hi"})
        old_alive = hh.pid_alive
        hh.pid_alive = lambda pid: pid == other_pid
        try:
            served = hh.desk_proxy_serve_once("s1")
        finally:
            hh.pid_alive = old_alive
        check("duplicate desk tab skips proxy requests owned by another live PID", served == 0 and os.path.isfile(req_p), (served, os.path.isfile(req_p)))

        # Transient trust.json retry: first read returns {}, second read returns valid trust -> succeeds without spurious untrusted error.
        hh.save_json(hh.desk_tab_path("s1"), {"pid": os.getpid(), "beat": 9999999999.0})
        calls = [0]
        real_load = hh.load_json

        def flaky_load(path, default=None):
            if path == hh.trust_path():
                calls[0] += 1
                if calls[0] == 1:
                    return {}
                return {hh.trust_key(): {"session": "s1", "until": None, "host_session_id": "h1", "sandbox": ""}}
            return real_load(path, default)

        hh.load_json = flaky_load
        try:
            served2 = hh.desk_proxy_serve_once("s1")
        finally:
            hh.load_json = real_load
        res_p = req_p[:-len(".req.json")] + ".res.json"
        res = real_load(res_p, {}) or {}
        check("transient empty trust.json read retries and avoids spurious untrusted error",
              served2 == 1 and calls[0] >= 2 and "not currently trusted" not in str(res.get("err")), (served2, calls[0], res))
    finally:
        os.chdir(old_cwd)



def commit_order():
    # 2. Physical line-order @GIT_COMMIT dispatch in a real git repo.
    ws = tempfile.mkdtemp(prefix="harness-commit-order-")
    git(ws, "init", "-b", "main")
    git(ws, "config", "user.email", "t@example.com")
    git(ws, "config", "user.name", "Test")
    for p, body in (("README.md", "# Title\nline1\n"), ("app.py", "x = 1\n")):
        with open(os.path.join(ws, p), "w", encoding="utf-8") as f:
            f.write(body)
    git(ws, "add", "-A")
    git(ws, "commit", "-m", "init")
    subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--work-mode", "solo"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV)

    # 2a. Opening @GIT_COMMIT before @HUNK on the same file commits ONLY pre-script Slice 1 state, never sweeping Slice 2's edit!
    with open(os.path.join(ws, "README.md"), "w", encoding="utf-8") as f:
        f.write("# Title\nslice1\n")
    out = run(ws, "dev",
              "@SCOPE work | README.md, app.py",
              "@GIT_COMMIT docs: slice1", "/README.md", "@END_GIT_COMMIT",
              "@FILE /README.md", "@HUNK TOP | slice2", "=== OLD ===", "slice1", "=== NEW ===", "slice2", "=== END ===")
    committed_body = git(ws, "show", "HEAD:README.md")[1]
    disk_body = open(os.path.join(ws, "README.md"), encoding="utf-8").read()
    check("opening @GIT_COMMIT before @HUNK commits pre-script slice1 only and leaves slice2 uncommitted",
          "slice1" in committed_body and "slice2" not in committed_body and "slice2" in disk_body, (committed_body, disk_body, out[-1200:]))

    # 2b. Post-edit pure-doc @GIT_COMMIT (physically after @HUNK, no @RUN) runs AFTER the doc edit cleanly!
    out = run(ws, "dev",
              "@FILE /README.md", "@HUNK TOP | slice3", "=== OLD ===", "slice2", "=== NEW ===", "slice3", "=== END ===",
              "@GIT_COMMIT docs: slice3", "/README.md", "@END_GIT_COMMIT")
    committed_body2 = git(ws, "show", "HEAD:README.md")[1]
    check("post-edit pure-doc @GIT_COMMIT with no @RUN commits the new doc edit cleanly",
          "[COMMITTED]" in out and "slice3" in committed_body2, (committed_body2, out[:1500]))

    # 2c. Post-edit code @GIT_COMMIT (physically after @HUNK on app.py, no @RUN) is REFUSED with a clear -> recovery hint!
    out = run(ws, "dev",
              "@FILE /app.py", "@HUNK TOP | bump x", "=== OLD ===", "x = 1", "=== NEW ===", "x = 2", "=== END ===",
              "@GIT_COMMIT feat: bump x", "/app.py", "@END_GIT_COMMIT")
    committed_app = git(ws, "show", "HEAD:app.py")[1]
    check("post-edit code @GIT_COMMIT with no @RUN is refused with recovery hint",
          "[COMMIT REFUSED]" in out and "->" in out and "x = 1" in committed_app, (committed_app, out[:1500]))



def in_process_run_command():
    # 3. Desk-proxy run_command returns int rc (not bool, since True == 0 is False and False == 0 is True) and sets RUN_FAILED on rc != 0.
    old_agent = hh.agent_mode
    had_trusted = hasattr(hh, "TRUSTED")
    old_trusted = getattr(hh, "TRUSTED", None)
    old_cur = hh.CURRENT_SESSION
    old_ready = hh.desk_proxy_ready
    old_call = hh.desk_proxy_call
    old_rec = hh.record_run
    old_rf = hh.RUN_FAILED
    old_fk = set(hh.FAIL_KINDS)
    try:
        hh.agent_mode = lambda: True
        hh.TRUSTED = {"sandbox": "dummy-container"}
        hh.CURRENT_SESSION = "s1"
        hh.desk_proxy_ready = lambda s: True
        hh.record_run = lambda c, r: None
        hh.RUN_FAILED = False
        hh.FAIL_KINDS.clear()
        hh.desk_proxy_call = lambda s, req, wait_secs=60: {"ok": True, "rc": 0, "out": "ok\n"}
        rc0 = hh.run_command("echo ok", 30, "bash")
        check("desk-proxy run_command rc=0 returns int 0 so post-RUN @GIT_COMMIT passes (not COMMIT HELD)",
              type(rc0) is int and rc0 == 0 and not hh.RUN_FAILED, (type(rc0), rc0, hh.RUN_FAILED))
        hh.desk_proxy_call = lambda s, req, wait_secs=60: {"ok": True, "rc": 2, "out": "boom\n"}
        rc2 = hh.run_command("false", 30, "bash")
        check("desk-proxy run_command rc!=0 returns int rc and sets RUN_FAILED + FAIL_KINDS",
              type(rc2) is int and rc2 == 2 and hh.RUN_FAILED and "code" in hh.FAIL_KINDS, (type(rc2), rc2, hh.RUN_FAILED, hh.FAIL_KINDS))
    finally:
        hh.agent_mode = old_agent
        if had_trusted:
            hh.TRUSTED = old_trusted
        elif hasattr(hh, "TRUSTED"):
            delattr(hh, "TRUSTED")
        hh.CURRENT_SESSION = old_cur
        hh.desk_proxy_ready = old_ready
        hh.desk_proxy_call = old_call
        hh.record_run = old_rec
        hh.RUN_FAILED = old_rf
        hh.FAIL_KINDS.clear()
        hh.FAIL_KINDS.update(old_fk)


def main():
    commit_order()
    if hh is None:
        for name, inside in IN_PROCESS:
            print("SKIP %s (in-process: %s; needs harness.py)" % (name, inside))
    else:
        in_process_proxy()
        in_process_run_command()
    print("proxy and commit order: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
