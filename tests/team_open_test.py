# /llm_harness/tests/team_open_test.py
"""Opening a team costs the owner one key (backlog 'Found by team claude-swarm-2'):
(A) docs/trees/tree_master.txt never blocks a @TEAM proposal (this file only), and duplicate held-file claims across checkouts are listed once;
(B) a leader with no file rights opens an approved member with its approved files directly from the approval (auto-shell and manual chat);
(C) '--session-role <session> leader' is refused for held files before the question reaches the desk tab."""
import json, os, subprocess, sys, tempfile, time

ENGINE = os.environ.get("LLM_RUST_BIN", "")
if not os.path.isfile(ENGINE):
    print("SKIP team open: set LLM_RUST_BIN to a built llm_harness_engine")
    sys.exit(0)
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        text = str(detail)
        shown = text if len(text) <= 3000 else text[:1500] + "\n...\n" + text[-1500:]
        print("    " + shown.replace("\n", "\n    "))


def write_file(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


with tempfile.TemporaryDirectory() as base:
    ws, wt = os.path.join(base, "proj"), os.path.join(base, "proj.lead")
    os.mkdir(ws)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
    # Comment (constraint): the engine reads the roles (leader, developer and their privileges) from workflow_commands.txt beside LLM_HARNESS_SELF, else beside its own binary; a build in a target folder has none there, so without this every role was unknown and 'leader' became a role in the user's own words with worker rights
    env.update(
        LLM_HARNESS_SELF=os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "harness.py"),
        LLM_HARNESS_ROLE="developer",
        LLM_HARNESS_HOME=os.path.join(base, "home"),
        LLM_HARNESS_FETCH="0",
        LLM_HARNESS_DESK_TEST_TAB="1",
        LLM_HARNESS_NO_REAL_TABS="1",
        LLM_HARNESS_DESK_WAIT="1",
        GIT_AUTHOR_NAME="a",
        GIT_AUTHOR_EMAIL="a@example.com",
        GIT_COMMITTER_NAME="a",
        GIT_COMMITTER_EMAIL="a@example.com",
    )
    agent = dict(env, LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION="chat-1")
    manual = dict(env)
    user = dict(env, LLM_HARNESS_DESK_SESSION="lead")

    def send(text, e, cwd=wt):
        return subprocess.run([ENGINE], input=text, cwd=cwd, env=e, capture_output=True, text=True, timeout=60).stdout

    def chat(*lines, e=agent, cwd=wt, sess="lead"):
        return send("\n".join(("@SESSION %s | plan" % sess, "@WORKSPACE " + cwd) + lines) + "\n", e, cwd=cwd)

    git = lambda *a: subprocess.run(["git"] + list(a), cwd=ws, env=env, check=True, capture_output=True)
    git("init", "-b", "main")
    for rel, body in [
        ("docs/trees/tree_master.txt", "# /proj/docs/trees/tree_master.txt\n/proj\n"),
        ("docs/backlog.md", "# backlog\n"),
        ("r2/sessions.rs", "// sessions\n"),
        ("src/a.rs", "pub fn a() {}\n"),
        ("src/b.rs", "pub fn b() {}\n"),
        ("src/c.rs", "pub fn c() {}\n"),
    ]:
        write_file(os.path.join(ws, rel), body)
    git("add", "-A")
    git("commit", "-m", "init")
    git("worktree", "add", "-b", "lead", wt)

    # Part A: docs/trees/tree_master.txt passes over the claim check (this file only), and duplicate claims across checkouts list each held file once.
    wt_gitdir = subprocess.run(["git", "rev-parse", "--git-dir"], cwd=wt, env=env, check=True, capture_output=True, text=True).stdout.strip()
    if not os.path.isabs(wt_gitdir):
        wt_gitdir = os.path.normpath(os.path.join(wt, wt_gitdir))
    main_sessions = os.path.join(ws, ".git", "terminal-only", "sessions.json")
    wt_sessions = os.path.join(wt_gitdir, "terminal-only", "sessions.json")
    write_file(main_sessions, json.dumps({
        "other": {"aim": "busy", "scope": {"aim": "busy", "paths": ["docs/trees/tree_master.txt", "docs/backlog.md", "r2/sessions.rs"]}},
    }))
    write_file(wt_sessions, json.dumps({
        "other": {"aim": "busy", "scope": {"aim": "busy", "paths": ["r2/sessions.rs"]}},
    }))

    out = chat(
        "@TEAM propose tree-ok | update tree",
        "new w-tree | developer | claude-code | update tree | docs/trees/tree_master.txt | prefetch: none, shared tree",
        "@END_TEAM",
    )
    check("Part A (auto-shell): docs/trees/tree_master.txt held by another session does not block @TEAM propose", "[TEAM SAVED]" in out and "[TEAM REFUSED]" not in out, out)
    out_app = chat("@TEAM approve tree-ok", e=user)
    check("Part A (approval): @TEAM approve succeeds when only docs/trees/tree_master.txt is held elsewhere", "[TEAM APPROVED]" in out_app and "outdated" not in out_app.lower(), out_app)

    out_m = chat(
        "@TEAM propose tree-manual | update tree in manual chat",
        "new w-tree-m | developer | manual | update tree | docs/trees/tree_master.txt | prefetch: none, shared tree",
        "@END_TEAM",
        e=manual,
    )
    check("Part A (manual chat): docs/trees/tree_master.txt does not block @TEAM propose", "[TEAM SAVED]" in out_m and "[TEAM REFUSED]" not in out_m, out_m)

    out_bl = chat(
        "@TEAM propose bl-held | edit backlog",
        "new w-bl | developer | claude-code | edit backlog | docs/backlog.md | prefetch: none, backlog",
        "@END_TEAM",
    )
    check("Part A: other shared files (docs/backlog.md) still block @TEAM propose", "[TEAM REFUSED]" in out_bl and "docs/backlog.md of w-bl is held by other" in out_bl, out_bl)

    out_dup = chat(
        "@TEAM propose dup-held | edit sessions",
        "new w-dup | developer | claude-code | edit sessions | r2/sessions.rs | prefetch: none, sessions",
        "@END_TEAM",
    )
    check("Part A (dedup): a file held in two checkouts is listed once, not twice", "[TEAM REFUSED]" in out_dup and out_dup.count("r2/sessions.rs of w-dup is held by other") == 1, out_dup)

    # Part B: a pure leader (no file rights) opens an approved member with its approved files directly from the approval (manual chat and auto-shell).
    def cli(*args, cwd=wt):
        return subprocess.run([ENGINE, "--workspace", cwd] + list(args), cwd=cwd, env=manual, capture_output=True, text=True, timeout=60).stdout

    # Manual chat path (N031): pure leader splits approved member without holding files.
    chat("@LIST_DIR /", e=manual, sess="lead-m")
    cli("--session-role", "lead-m", "leader")
    out_pm = chat(
        "@TEAM propose team-b-m | manual split",
        "new w-m | developer | manual | edit a | src/a.rs | prefetch: none, small",
        "new w-m2 | developer | manual | edit a only | src/a.rs | prefetch: none, small",
        "new w-m3 | developer | manual | also a | src/a.rs | prefetch: none, small",
        "@END_TEAM",
        e=manual,
        sess="lead-m",
    )
    chat("@TEAM approve team-b-m", e=dict(env, LLM_HARNESS_DESK_SESSION="lead-m"), sess="lead-m")
    out_sm = chat("@SPLIT w-m | edit a | src/a.rs | brief: edit src/a.rs", e=manual, sess="lead-m")
    reg_after_m = json.load(open(wt_sessions, encoding="utf-8"))
    check(
        "Part B (manual chat): pure leader splits approved member with approved files directly from approval",
        "[APPROVED SCOPE]" in out_sm and "[SESSION CREATED] w-m" in out_sm and (reg_after_m.get("w-m") or {}).get("scope", {}).get("paths") == ["src/a.rs"],
        out_sm + "\n" + out_pm,
    )
    out_unapp_m = chat("@SPLIT w-m2 | edit b | src/b.rs | brief: unapproved file", e=manual, sess="lead-m")
    check(
        "Part B (manual chat): pure leader cannot give away unapproved files",
        "[SPLIT REFUSED]" in out_unapp_m and "without src/b.rs" in out_unapp_m,
        out_unapp_m,
    )
    out_wrong_m = chat("@SPLIT w-wrong as developer | edit a | src/a.rs | brief: wrong name", e=manual, sess="lead-m")
    # Comment (invariant): w-m already holds src/a.rs here, so a refusal for that alone would pass; src/c.rs is held by nobody yet, so its refusal shows the unapproved name itself is refused
    out_wrong_free = chat("@SPLIT w-wrong2 as developer | edit c | src/c.rs | brief: wrong name, free file", e=manual, sess="lead-m")
    reg_wrong = json.load(open(wt_sessions, encoding="utf-8"))
    check(
        "Part B (manual chat): pure leader cannot give files to an unapproved member name",
        "[SPLIT REFUSED]" in out_wrong_m and "[SPLIT REFUSED]" in out_wrong_free and "w-wrong" not in reg_wrong and "w-wrong2" not in reg_wrong,
        out_wrong_m + "\n" + out_wrong_free,
    )
    out_held_m = chat("@SPLIT w-m3 | also a | src/a.rs | brief: already held by w-m", e=manual, sess="lead-m")
    check(
        "Part B (manual chat): approved files are refused when another chat holds them",
        "[SPLIT REFUSED]" in out_held_m and "held by w-m" in out_held_m,
        out_held_m,
    )

    # Auto-shell path: trusted pure leader opens swarm worker with approved files directly from approval.
    fake = os.path.join(base, "fakehost.py")
    write_file(fake, "import sys\nsys.exit(0)\n")
    home = env["LLM_HARNESS_HOME"]
    write_file(os.path.join(home, "conformance.json"), json.dumps({"claude-code": {"verdict": "PASS"}}))
    # Comment (constraint): trust_for drops a trust given before its session was created (a session started again under the same name is a new chat), and lead-a is created just below, so 'since' lies ahead of it, as in swarm_worker_test
    write_file(os.path.join(home, "trust.json"), json.dumps({
        os.path.normcase(os.path.realpath(wt)): {"session": "lead-a", "host_session_id": "chat-a", "host": "claude-code", "since": time.time() + 3600, "until": None},
    }))
    agent_a = dict(env, LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION="chat-a", LLM_HARNESS_SWARM_HOST_CMD="%s %s {prompt}" % (sys.executable, fake), LLM_HARNESS_SWARM_WATCH="0")
    chat("@LIST_DIR /", e=agent_a, sess="lead-a")
    cli("--session-role", "lead-a", "leader")
    chat(
        "@TEAM propose team-b-a | swarm split",
        "new w-a | developer | claude-code | edit b | src/b.rs | prefetch: @PROBE /src/b.rs | TOC",
        "new w-a2 | developer | claude-code | also b | src/b.rs | prefetch: @PROBE /src/b.rs | TOC",
        "new w-a3 | developer | claude-code | edit c | src/c.rs | prefetch: @PROBE /src/c.rs | TOC",
        "@END_TEAM",
        e=agent_a,
        sess="lead-a",
    )
    chat("@TEAM approve team-b-a", e=dict(env, LLM_HARNESS_DESK_SESSION="lead-a"), sess="lead-a")
    out_sa = chat(
        "@PREFETCH w-a",
        "@PROBE /src/b.rs | TOC",
        "@END_PREFETCH",
        "@SPLIT w-a | edit b | src/b.rs | brief: edit src/b.rs | run claude-code",
        e=agent_a,
        sess="lead-a",
    )
    wa_reg_path = os.path.join(ws, ".git", "worktrees", "w-a", "terminal-only", "sessions.json")
    wa_reg = json.load(open(wa_reg_path, encoding="utf-8")) if os.path.exists(wa_reg_path) else {}
    check(
        "Part B (auto-shell): pure leader opens approved worker with its approved files directly from approval",
        "[APPROVED SCOPE]" in out_sa and "[WORKER OPENED] w-a" in out_sa and (wa_reg.get("w-a") or {}).get("scope", {}).get("paths") == ["src/b.rs"],
        out_sa,
    )
    out_held_a = chat(
        "@PREFETCH w-a2",
        "@PROBE /src/b.rs | TOC",
        "@END_PREFETCH",
        "@SPLIT w-a2 | also b | src/b.rs | brief: clash | run claude-code",
        e=agent_a,
        sess="lead-a",
    )
    check(
        "Part B (auto-shell): approved worker is refused when another chat holds its files",
        "[SPLIT REFUSED]" in out_held_a and "held by w-a" in out_held_a and not os.path.exists(os.path.join(base, "proj.lead.swarm", "w-a2")),
        out_held_a,
    )
    out_unapp_a = chat(
        "@PREFETCH w-a3",
        "@PROBE /src/c.rs | TOC",
        "@END_PREFETCH",
        "@SPLIT w-a3 | edit b | src/b.rs | brief: unapproved | run claude-code",
        e=agent_a,
        sess="lead-a",
    )
    check(
        "Part B (auto-shell): leader still cannot give a worker files nobody approved",
        "[WORKER REFUSED]" in out_unapp_a and "without src/b.rs" in out_unapp_a,
        out_unapp_a,
    )

    # Part C: '--session-role <session> leader' is refused for held files BEFORE the question reaches the desk tab (and before manual terminal confirmation).
    def desk_role_items(folder, needle):
        found = []
        for d, _, names in os.walk(folder):
            if "desk" not in d:
                continue
            for f in names:
                if not f.endswith(".json"):
                    continue
                try:
                    item = json.load(open(os.path.join(d, f), encoding="utf-8", errors="replace"))
                except ValueError:
                    continue
                if isinstance(item, dict) and needle in json.dumps(item):
                    found.append(item)
        return found

    chat("@ROLE developer", "@SCOPE hold c | /src/c.rs", e=agent, sess="held-lead")
    out_desk_ref = chat(
        "@DESK --recommend y | switch to leader",
        "@DESK --session-role held-lead leader",
        e=agent,
        sess="held-lead",
    )
    queued_bad = desk_role_items(base, "--session-role held-lead leader")
    check(
        "Part C (auto-shell): @DESK --session-role <session> leader is refused for held files before reaching the desk tab",
        "[REFUSED]" in out_desk_ref and "held-lead holds files (/src/c.rs)" in out_desk_ref and "take leader+worker" in out_desk_ref and not queued_bad,
        out_desk_ref + "\nqueued=" + str(queued_bad),
    )
    out_desk_ok = chat(
        "@DESK --recommend y | keep files as leader+worker",
        "@DESK --session-role held-lead leader+worker",
        e=agent,
        sess="held-lead",
    )
    check(
        "Part C (auto-shell): @DESK --session-role <session> leader+worker is allowed when holding files",
        "holds files (/src/c.rs)" not in out_desk_ok and "[DESK]" in out_desk_ok,
        out_desk_ok,
    )
    out_manual_role = chat("@ROLE leader", e=manual, sess="held-lead")
    check(
        "Part C (manual chat): @ROLE leader is refused for held files before asking at the terminal",
        "[ROLE REFUSED]" in out_manual_role and "held-lead holds files (/src/c.rs)" in out_manual_role and "take leader+worker" in out_manual_role,
        out_manual_role,
    )
    out_cli_role = cli("--session-role", "held-lead", "leader")
    check(
        "Part C (CLI): --session-role <session> leader prints the same held-file refusal",
        "SESSION ROLE NOT CHANGED:" in out_cli_role and "held-lead holds files (/src/c.rs)" in out_cli_role and "take leader+worker" in out_cli_role,
        out_cli_role,
    )

print("team open: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
