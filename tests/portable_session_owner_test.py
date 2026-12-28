# /llm_harness/tests/portable_session_owner_test.py
"""User-owned portable session manifests: @UNCLAIM/@SPLIT write .llm_harness/sessions/<name>.json keyed by user (owner) without machine-local locks; another machine for the same user sees and claims the session with a MOVED MACHINE notice; another user does not get it auto-offered as UNCLAIMED; @SESSION_END removes it."""
import contextlib, importlib.util, io, json, os, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO, "harness.py")
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[:800])


def run_inproc(hh, ws, script="", env_extra=None, argv=None):
    if hh is None:
        env = dict((k, v) for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE")))
        env["LLM_HARNESS_FETCH"] = "off"
        env.update(env_extra or {})
        p = subprocess.run([sys.executable, HARNESS] + list(argv or []), input=script.encode("utf-8"), cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env, timeout=120)
        return p.stdout.decode("utf-8", "replace").replace("\r", "")
    old_cwd = os.getcwd()
    old_env = dict(os.environ)
    old_stdin = sys.stdin
    buf = io.StringIO()
    try:
        for k in list(os.environ):
            if k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE")):
                os.environ.pop(k, None)
        os.environ["LLM_HARNESS_FETCH"] = "off"
        if env_extra:
            os.environ.update(env_extra)
        os.chdir(ws)
        sys.argv = [HARNESS] + (list(argv) if argv else [])
        sys.stdin = io.TextIOWrapper(io.BytesIO(script.encode("utf-8")), encoding="utf-8")
        with contextlib.redirect_stdout(buf), contextlib.redirect_stderr(buf):
            try:
                hh.main()
            except SystemExit:
                pass
    finally:
        sys.stdin = old_stdin
        os.chdir(old_cwd)
        os.environ.clear()
        os.environ.update(old_env)
    return buf.getvalue()


def main():
    spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
    hh = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(hh)
    except ImportError:
        hh = None
        print("SKIP portable_session_owner in-process checks (the Rust test suite_ports::portable_session_owner has them); the rest runs the engine as a process")

    with tempfile.TemporaryDirectory() as ws:
        subprocess.run(["git", "init", "-b", "main"], cwd=ws, check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        subprocess.run(["git", "config", "user.name", "Alice"], cwd=ws, check=True)
        subprocess.run(["git", "config", "user.email", "alice@example.com"], cwd=ws, check=True)
        with open(os.path.join(ws, "app.py"), "w", encoding="utf-8") as f:
            f.write("print('hi')\n")
        with open(os.path.join(ws, ".gitignore"), "w", encoding="utf-8") as f:
            f.write(hh.GITIGNORE_DEFAULT if hh is not None else "")
        if hh is None:
            os.remove(os.path.join(ws, ".gitignore"))
            run_inproc(None, ws, "@WORKSPACE %s\n@LIST_DIR /\n" % ws)
        subprocess.run(["git", "add", "."], cwd=ws, check=True)
        subprocess.run(["git", "commit", "-m", "init"], cwd=ws, check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)

        # 1) Machine A (work-pc, user alice) claims scope, dirties app.py, and @UNCLAIMs
        env_a = {"LLM_HARNESS_USER": "alice", "LLM_HARNESS_MACHINE": "work-pc"}
        run_inproc(hh, ws, "@SESSION feat-ui | build home view\n@WORKSPACE %s\n@SCOPE work on app | app.py\n" % ws, env_a)
        with open(os.path.join(ws, "app.py"), "w", encoding="utf-8") as f:
            f.write("print('dirty')\n")
        out = run_inproc(hh, ws, "@SESSION feat-ui | build home view\n@WORKSPACE %s\n@UNCLAIM Goal: build home view. Decisions: use cards. Done: scaffold. Code: app.py. Left: finish layout.\n" % ws, env_a)
        mp = os.path.join(ws, MEMORY_DIR, "sessions", "feat-ui.json")
        check("@UNCLAIM writes portable manifest under .llm_harness/sessions/", os.path.isfile(mp), out[-800:])
        m = json.load(open(mp, encoding="utf-8"))
        check("portable manifest carries owner, machine, status=unclaimed, dirty_files=1, and no local scope/host keys",
              m.get("owner") == "alice" and m.get("machine") == "work-pc" and m.get("status") == "unclaimed"
              and m.get("dirty_files") == 1 and "scope" not in m and "host_session_id" not in m and "layer_pos" not in m, m)

        # Simulate Machine B: wipe local .git/llm_harness/sessions.json (fresh checkout after git pull)
        local_sess = os.path.join(ws, ".git", "terminal-only", "sessions.json")
        if os.path.isfile(local_sess):
            os.remove(local_sess)

        # 2) Machine B (same user alice, home-pc) sees feat-ui in --workspace handshake & --new-turn UNCLAIMED
        env_b = {"LLM_HARNESS_USER": "alice", "LLM_HARNESS_MACHINE": "home-pc"}
        out_hs = run_inproc(hh, ws, "", env_b, argv=["--workspace", ws])
        check("same user on another machine sees UNCLAIMED portable session in --workspace handshake",
              "UNCLAIMED SESSIONS" in out_hs and "feat-ui:" in out_hs, out_hs[:1500])
        out_nt = run_inproc(hh, ws, "", dict(env_b, LLM_HARNESS_AGENT="antigravity", LLM_HARNESS_HOST_SESSION="conv-b"), argv=["--workspace", ws, "--new-turn"])
        check("same user on another machine sees UNCLAIMED portable session in --new-turn",
              "UNCLAIMED: feat-ui" in out_nt, out_nt[:1500])

        # 3) Different user (bob on bob-pc) does NOT get alice's session offered in UNCLAIMED, but sees owner in @SESSIONS
        env_bob = {"LLM_HARNESS_USER": "bob", "LLM_HARNESS_MACHINE": "bob-pc"}
        out_bob_hs = run_inproc(hh, ws, "", env_bob, argv=["--workspace", ws])
        check("another user does NOT get alice's session auto-offered in --workspace handshake UNCLAIMED",
              "feat-ui:" not in out_bob_hs, out_bob_hs[:1500])
        out_bob_nt = run_inproc(hh, ws, "", dict(env_bob, LLM_HARNESS_AGENT="antigravity", LLM_HARNESS_HOST_SESSION="conv-bob"), argv=["--workspace", ws, "--new-turn"])
        check("another user does NOT get alice's session auto-offered in --new-turn UNCLAIMED",
              "feat-ui" not in out_bob_nt, out_bob_nt[:1500])
        out_bob_s = run_inproc(hh, ws, "@SESSION bob-work | my task\n@WORKSPACE %s\n@SESSIONS\n" % ws, env_bob)
        check("another user sees alice's session as read-only context with owner and machine in @SESSIONS",
              "owner: alice" in out_bob_s and "on work-pc" in out_bob_s and "UNCLAIMED, waiting for a new chat: feat-ui" not in out_bob_s, out_bob_s[-2500:])

        # 4) Alice claims feat-ui on home-pc -> gets CLAIMED + MOVED MACHINE + dirty warning, and manifest updates to active/home-pc
        out_claim = run_inproc(hh, ws, "@SESSION feat-ui | continue home view\n@WORKSPACE %s\n@LIST_DIR /\n" % ws, env_b)
        check("claiming on another machine prints CLAIMED and MOVED MACHINE with uncommitted warning",
              "=== CLAIMED: this chat now holds session feat-ui" in out_claim
              and "=== MOVED MACHINE: session feat-ui last ran on work-pc (owner: alice)" in out_claim
              and "1 uncommitted file(s) on work-pc" in out_claim, out_claim[:2500])
        m2 = json.load(open(mp, encoding="utf-8"))
        check("claiming updates portable manifest to status=active on home-pc with dirty_files=0",
              m2.get("status") == "active" and m2.get("machine") == "home-pc" and m2.get("dirty_files") == 0, m2)

        # 5) @SPLIT writes a portable unclaimed manifest
        out_sp = run_inproc(hh, ws, "@SESSION feat-ui | continue\n@WORKSPACE %s\n@SPLIT sub-task | build api | | Decisions: REST. Left: endpoints.\n" % ws, env_b)
        sp_mp = os.path.join(ws, MEMORY_DIR, "sessions", "sub-task.json")
        check("@SPLIT writes portable unclaimed manifest for the new session",
              os.path.isfile(sp_mp) and json.load(open(sp_mp, encoding="utf-8")).get("status") == "unclaimed", out_sp[:1500])

        # 6) @SESSION_END removes the portable manifest
        out_end = run_inproc(hh, ws, "@SESSION feat-ui | done\n@WORKSPACE %s\n@SESSION_END\n" % ws, env_b)
        check("@SESSION_END removes the portable manifest", not os.path.isfile(mp), out_end[:1500])

        # 7) Legacy session without owner stays claimable by any user
        if hh is None:
            return 0 if all(RESULTS) else 1
        check("legacy session without owner matches any user",
              hh.session_owned_by_me({"aim": "old", "unclaimed": True}, me_owner="bob") is True)
        check("owned session matches same user case-insensitively and rejects others",
              hh.session_owned_by_me({"owner": "Vipxpert"}, me_owner="vipxpert") is True
              and hh.session_owned_by_me({"owner": "Vipxpert"}, me_owner="bob") is False)
        old_m = os.environ.pop("LLM_HARNESS_MACHINE", None)
        try:
            got_m = hh.session_machine_id()
            check("session_machine_id() works without LLM_HARNESS_MACHINE env var (imports socket)", bool(got_m), got_m)
        finally:
            if old_m is not None:
                os.environ["LLM_HARNESS_MACHINE"] = old_m

    print("portable session owner: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
