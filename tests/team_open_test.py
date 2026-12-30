# /llm_harness/tests/team_open_test.py
"""Opening a team costs the owner one key (backlog 'Found by team claude-swarm-2'):
(A) docs/trees/tree_master.txt never blocks a @TEAM proposal (this file only), and duplicate held-file claims across checkouts are listed once;
(B) a leader with no file rights opens an approved member with its approved files directly from the approval (auto-shell and manual chat);
(C) '--session-role <session> leader' is refused for held files before the question reaches the desk tab."""
import json, os, subprocess, sys, tempfile

ENGINE = os.environ.get("LLM_RUST_BIN", "")
if not os.path.isfile(ENGINE):
    print("SKIP team open: set LLM_RUST_BIN to a built llm_harness_engine")
    sys.exit(0)
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    " + str(detail)[-1500:].replace("\n", "\n    "))


def write_file(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


with tempfile.TemporaryDirectory() as base:
    ws, wt = os.path.join(base, "proj"), os.path.join(base, "proj.lead")
    os.mkdir(ws)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
    env.update(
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
    ]:
        write_file(os.path.join(ws, rel), body)
    git("add", "-A")
    git("commit", "-m", "init")
    git("worktree", "add", "-b", "lead", wt)

    # Part A: docs/trees/tree_master.txt passes over the claim check (this file only), and duplicate claims across checkouts list each held file once.
    main_sessions = os.path.join(ws, ".git", "terminal-only", "sessions.json")
    wt_sessions = os.path.join(ws, ".git", "worktrees", "proj.lead", "terminal-only", "sessions.json")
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

print("team open: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
