# /llm_harness/tests/rename_carry_test.py
"""End-to-end rename carry test for llm_harness:
- An approved rename happens at once even while the session has uncommitted files, carrying scope, journal/history ownership and git_holder (only when the renamed session held it).
- NAME CHECK accepts roles joined with '-' or '+', proposes names without '+', and keeps '+' names valid.
- @SESSION_NAME and @GIT_HOLDER always print what they did or why not in manual chat and auto-shell.
Note: leftover cleanup in r2/sessions.rs:444 (names::clean_alias_leftover) and r4b/mainrun.rs:581 (@DESK --recommend early return) are outside this branch's scope and are not claimed end-to-end here.
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO_ROOT, "archive", "harness.py")
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tty_answer as T  # noqa: E402

HOME_DIR = tempfile.mkdtemp(prefix="harness-rename-carry-home-")
BASE_ENV = {
    k: v for k, v in os.environ.items()
    if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE", "CODEX_", "OPENCODE"))
    or k in ("LLM_HARNESS_SELF", "LLM_HARNESS_BIN")
}
BASE_ENV.update(
    LLM_HARNESS_HOME=HOME_DIR,
    LLM_SKIP_DOCKER="1",
    LLM_HARNESS_FETCH="0",
    LLM_HARNESS_NO_REAL_TABS="1",
)
AGENT_ENV = dict(
    BASE_ENV,
    LLM_HARNESS_AGENT="test-host",
    LLM_HARNESS_HOST_SESSION="rename-carry-host-1",
    LLM_HARNESS_DESK_WAIT="0.5",
)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def run_script(ws, session, *lines, env=None):
    head = ["@WORKSPACE " + ws]
    if session:
        head.append("@SESSION %s | rename carry test" % session)
    text = "\n".join(head + list(lines)) + "\n"
    p = subprocess.run(
        [sys.executable, HARNESS],
        input=text.encode("utf-8"),
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        timeout=120,
        env=env or BASE_ENV,
    )
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def cli(ws, *args, env=None):
    p = subprocess.run(
        [sys.executable, HARNESS, "--workspace", ws] + list(args),
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        timeout=60,
        env=env or BASE_ENV,
    )
    return p.returncode, p.stdout.decode("utf-8", "replace").replace("\r", "")


def git(ws, *args):
    p = subprocess.run(["git", "-C", ws] + list(args), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def write(ws, rel, text):
    path = os.path.join(ws, rel)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


def make_repo():
    ws = tempfile.mkdtemp(prefix="harness-rename-carry-")
    write(ws, "work.py", "def value():\n    return 1\n")
    git(ws, "init", "-q", "-b", "main")
    git(ws, "config", "user.name", "test")
    git(ws, "config", "user.email", "test@example.com")
    git(ws, "config", "commit.gpgsign", "false")
    git(ws, "add", "-A")
    git(ws, "commit", "-q", "-m", "init")
    cli(ws, "--work-mode", "solo")
    return ws


def find_git_state(ws, filename):
    for d, _, files in os.walk(os.path.join(ws, ".git")):
        if filename in files:
            return os.path.join(d, filename)
    return None


def load_json(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def save_json(path, obj):
    with open(path, "w", encoding="utf-8") as f:
        json.dump(obj, f, indent=2)


def test_immediate_rename_and_git_holder():
    ws = make_repo()
    try:
        out = run_script(
            ws,
            "alpha-dev",
            "@ROLE developer",
            "@SCOPE alpha | /work.py",
            "@FILE /work.py",
            "@HUNK TOP | edit work",
            "=== OLD ===",
            "def value():",
            "    return 1",
            "=== NEW ===",
            "def value():",
            "    return 2",
            "=== END ===",
        )
        check("setup edit left work.py uncommitted", "work.py" in git(ws, "status", "--porcelain"), out)

        sp = find_git_state(ws, "sessions.json")
        st_path = find_git_state(ws, "state.json")
        check("alpha-dev starts as git holder", st_path is not None and load_json(st_path).get("git_holder", {}).get("session") == "alpha-dev", str(st_path))

        ask_out = run_script(ws, "alpha-dev", "@SESSION_NAME beta-developer | clearer role name")
        check("@SESSION_NAME records the rename question in manual chat", "[RENAME ASKED]" in ask_out, ask_out)

        _, yes_out = cli(ws, "--session-name", "alpha-dev", "yes")
        check(
            "approved rename runs at once even with uncommitted files",
            "[RENAMED] session alpha-dev is now beta-developer" in yes_out and "[RENAME APPROVED]" not in yes_out,
            yes_out,
        )

        reg = load_json(sp)
        check(
            "registry moved record, scope and alias to beta-developer",
            "alpha-dev" not in reg
            and "beta-developer" in reg
            and "alpha-dev" in reg["beta-developer"].get("aliases", [])
            and any("work.py" in p for p in reg["beta-developer"].get("scope", {}).get("paths", [])),
            json.dumps(reg),
        )

        hdir = os.path.join(os.path.dirname(sp), "history")
        hsessions = [
            load_json(os.path.join(hdir, f)).get("session")
            for f in sorted(os.listdir(hdir))
            if f.endswith(".json")
        ] if os.path.isdir(hdir) else []
        check(
            "journal ownership of uncommitted edit moved from alpha-dev to beta-developer",
            "beta-developer" in hsessions and "alpha-dev" not in hsessions,
            str(hsessions),
        )

        st = load_json(st_path)
        check(
            "shared git duty moved to beta-developer when holder was renamed",
            st.get("git_holder", {}).get("session") == "beta-developer" and "git holder" in yes_out,
            yes_out + "\n" + json.dumps(st),
        )

        gh_out = run_script(ws, "beta-developer", "@GIT_HOLDER")
        check("@GIT_HOLDER reports beta-developer as this session", "beta-developer holds the shared git duty (this session)" in gh_out, gh_out)

        hist_out = run_script(ws, "beta-developer", "@HISTORY beta-developer | files")
        check("@HISTORY under the new name shows the earlier edit", "no journaled scripts" not in hist_out and "work.py" in hist_out, hist_out)

        commit_out = run_script(
            ws,
            "beta-developer",
            "@GIT_COMMIT fix(work): commit carried edit after rename",
            "/work.py",
            "@END_GIT_COMMIT",
        )
        check(
            "renamed session commits the uncommitted file made under its old name",
            "[COMMITTED]" in commit_out and "[REFUSED]" not in commit_out and "[BRANCH MISMATCH]" not in commit_out,
            commit_out,
        )

        # Renaming a session that does NOT hold git_holder must leave git_holder alone.
        run_script(ws, "side-dev", "@ROLE developer", "@SESSION_NAME side-developer | fits role")
        _, side_yes = cli(ws, "--session-name", "side-dev", "yes")
        st_after = load_json(st_path)
        check(
            "renaming a non-holder leaves git_holder with beta-developer",
            "[RENAMED] session side-dev is now side-developer" in side_yes
            and st_after.get("git_holder", {}).get("session") == "beta-developer",
            side_yes + "\n" + json.dumps(st_after),
        )
    finally:
        shutil.rmtree(ws, ignore_errors=True)


def test_name_check_rules():
    ws = make_repo()
    try:
        out_mr = run_script(ws, "msg-redirect", "@ROLE developer")
        check(
            "NAME CHECK proposes dash-joined name without '+' for msg-redirect",
            "NAME CHECK" in out_mr and "'msg-redirect-developer'" in out_mr and "'msg+redirect-developer'" not in out_mr,
            out_mr,
        )

        sp = find_git_state(ws, "sessions.json")
        for sess in ("a-leader-developer", "a-leader+developer", "a-leader", "ui-developer"):
            run_script(ws, sess, "@ROLE developer")

        reg = load_json(sp)
        for sess in ("a-leader-developer", "a-leader+developer", "a-leader"):
            reg[sess]["jobs"] = [{"role": "leader"}, {"role": "developer"}]
        reg["ui-developer"]["jobs"] = [{"role": "developer"}, {"role": "qa"}]
        reg["ui-developer"]["area"] = ["ui", "backend"]
        save_json(sp, reg)

        out_dash = run_script(ws, "a-leader-developer", "@GIT_STATUS")
        check("NAME CHECK gives no line for a-leader-developer (roles joined with '-')", "NAME CHECK" not in out_dash, out_dash)

        out_plus = run_script(ws, "a-leader+developer", "@GIT_STATUS")
        check(
            "NAME CHECK accepts a-leader+developer (roles joined with '+') and keeps '+' valid",
            "THIS SESSION: a-leader+developer" in out_plus and "NAME CHECK" not in out_plus,
            out_plus,
        )

        out_miss = run_script(ws, "a-leader", "@GIT_STATUS")
        check(
            "NAME CHECK proposes a-leader-developer (not a-leader+developer)",
            "NAME CHECK" in out_miss and "'a-leader-developer'" in out_miss and "'a-leader+developer'" not in out_miss,
            out_miss,
        )

        out_multi = run_script(ws, "ui-developer", "@GIT_STATUS")
        check(
            "NAME CHECK proposes ui-backend-developer-qa with no '+'",
            "NAME CHECK" in out_multi and "'ui-backend-developer-qa'" in out_multi and "'ui+backend" not in out_multi,
            out_multi,
        )

        run_script(ws, "ui-developer", "@SESSION_NAME ui+backend-developer | owner chose plus")
        _, plus_yes = cli(ws, "--session-name", "ui-developer", "yes")
        check(
            "explicit rename to a '+' name still succeeds",
            "[RENAMED] session ui-developer is now ui+backend-developer" in plus_yes,
            plus_yes,
        )
    finally:
        shutil.rmtree(ws, ignore_errors=True)


def test_directive_output_manual_and_auto_shell():
    ws = make_repo()
    try:
        run_script(ws, "holder-dev", "@ROLE developer")

        bad_sn = run_script(ws, "holder-dev", "@SESSION_NAME bare-name")
        check("@SESSION_NAME without why prints refusal", "[REFUSED] @SESSION_NAME" in bad_sn, bad_sn)

        agent_sn = run_script(ws, "holder-dev", "@SESSION_NAME holder-developer | clearer", env=AGENT_ENV)
        check(
            "@SESSION_NAME in auto-shell always prints what it did or why not",
            "[RENAME ASKED]" in agent_sn or "[DESK] renaming holder-dev to holder-developer" in agent_sn,
            agent_sn,
        )

        already = run_script(ws, "holder-dev", "@GIT_HOLDER take")
        check("@GIT_HOLDER take by current holder prints already held", "[GIT HOLDER] holder-dev holds the shared git duty already" in already, already)

        bad_gh = run_script(ws, "holder-dev", "@GIT_HOLDER bogus")
        check("@GIT_HOLDER with bad argument prints refusal", "[GIT HOLDER REFUSED]" in bad_gh, bad_gh)

        agent_take = run_script(ws, "other-dev", "@ROLE developer", "@GIT_HOLDER take", env=AGENT_ENV)
        check(
            "@GIT_HOLDER take in auto-shell prints why it did not move and names @DESK --git-holder",
            "[GIT HOLDER NOT MOVED]" in agent_take and "@DESK --git-holder other-dev" in agent_take,
            agent_take,
        )
    finally:
        shutil.rmtree(ws, ignore_errors=True)


def test_manual_tty_immediate_rename():
    if not T.AVAILABLE:
        return
    ws = make_repo()
    try:
        run_script(
            ws,
            "tty-dev",
            "@ROLE developer",
            "@SCOPE tty | /work.py",
            "@FILE /work.py",
            "@HUNK TOP | edit before tty rename",
            "=== OLD ===",
            "def value():",
            "    return 1",
            "=== NEW ===",
            "def value():",
            "    return 3",
            "=== END ===",
        )
        payload = (
            "@WORKSPACE " + ws + "\n"
            "@SESSION tty-dev | tty rename test\n"
            "@SESSION_NAME tty-developer | clearer name\n"
        ).encode("utf-8")
        _, out, typed = T.run_answering(
            [sys.executable, HARNESS],
            payload,
            [("Press Enter or y to rename", "y")],
            BASE_ENV,
        )
        check(
            "manual-chat terminal y renames immediately with uncommitted files and updates session footer",
            typed == 1
            and "[RENAMED] session tty-dev is now tty-developer" in out
            and "tty-developer (this chat)" in out
            and "tty-dev (this chat)" not in out
            and "THIS SESSION: tty-dev" not in out,
            out,
        )
    finally:
        shutil.rmtree(ws, ignore_errors=True)


def registry(ws):
    p = os.path.join(ws, ".git", "terminal-only", "sessions.json")
    try:
        with open(p, encoding="utf-8") as h:
            return json.load(h)
    except (OSError, ValueError):
        return {}


def save_registry(ws, reg):
    p = os.path.join(ws, ".git", "terminal-only", "sessions.json")
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "w", encoding="utf-8") as h:
        json.dump(reg, h)


def test_alias_leftover_cleanup():
    """A renamed chat that sends its old name goes on under the new one; the empty record under the old name goes only when it is that chat's own and holds no scope or uncommitted files."""
    host = AGENT_ENV["LLM_HARNESS_HOST_SESSION"]
    renamed = {"aim": "renamed", "aliases": ["alpha"], "host_session_id": host}
    cases = (
        ("the same chat's empty leftover under the old name is removed", {"aim": "old", "host_session_id": host}, False, True),
        ("another chat's record under the old name stays", {"aim": "old", "host_session_id": "another-chat"}, False, False),
        ("a leftover with a scope stays", {"aim": "old", "host_session_id": host, "scope": {"aim": "a", "paths": ["work.py"]}}, True, False),
    )
    for name, left, redirected, gone in cases:
        ws = make_repo()
        try:
            run_script(ws, "seed", "@GIT_STATUS")
            save_registry(ws, {"beta": dict(renamed), "alpha": left})
            out = run_script(ws, "alpha", "@GIT_STATUS", env=AGENT_ENV)
            reg = registry(ws)
            ok = ("alpha" not in reg) == gone and "beta" in reg
            if gone or redirected:
                ok = ok and "this session is now beta" in out
            check(name, ok, out + "\nregistry: " + json.dumps(sorted(reg)))
        finally:
            shutil.rmtree(ws, ignore_errors=True)
    ws = make_repo()
    try:
        run_script(ws, "alpha", "@ROLE developer", "@SCOPE dirty | /work.py", "@FILE /work.py", "@HUNK TOP | edit as alpha",
                   "=== OLD ===", "def value():", "    return 1", "=== NEW ===", "def value():", "    return 5", "=== END ===")
        reg = registry(ws)
        left = dict(reg.get("alpha", {}), host_session_id=host)
        left.pop("scope", None)
        reg.update(alpha=left, beta=dict(renamed))
        save_registry(ws, reg)
        out = run_script(ws, "alpha", "@GIT_STATUS", env=AGENT_ENV)
        check("a leftover whose session owns uncommitted files stays", "alpha" in registry(ws) and "this session is now beta" in out and "work.py" in git(ws, "status", "--porcelain"), out)
    finally:
        shutil.rmtree(ws, ignore_errors=True)


def desk_items(*roots):
    found = []
    for root in roots:
        for d, _, names in os.walk(root):
            for f in names:
                if f.endswith(".json") and "desk" in d.replace("\\", "/"):
                    try:
                        with open(os.path.join(d, f), encoding="utf-8") as h:
                            item = json.load(h)
                    except (OSError, ValueError):
                        continue
                    if isinstance(item, dict):
                        found.append(item)
    return found


def test_desk_items_carry_recommendation():
    """The desk items for a rename and for moving the git duty show the chat's recommended key."""
    env = dict(AGENT_ENV, LLM_HARNESS_DESK_TEST_TAB="1")
    ws = make_repo()
    try:
        run_script(ws, "gamma-dev", "@ROLE developer", env=env)
        out = run_script(ws, "gamma-dev", "@SESSION_NAME gamma-developer | the work is development", "@DESK --recommend y | the new name says what the session does", env=env)
        items = [i for i in desk_items(ws, HOME_DIR) if "--session-name" in json.dumps(i)]
        check("the rename's desk item carries the chat's y and its reason", any((i.get("recommend") or {}).get("key") == "y" and "says what the session does" in (i.get("recommend") or {}).get("why", "") for i in items), out + "\nitems: " + json.dumps(items)[-800:])
        out = run_script(ws, "gamma-dev", "@DESK --git-holder gamma-dev", "@DESK --recommend n | another session should keep the duty", env=env)
        items = [i for i in desk_items(ws, HOME_DIR) if "--git-holder" in json.dumps(i)]
        check("moving the git duty in the desk carries the chat's n and its reason", any((i.get("recommend") or {}).get("key") == "n" and "keep the duty" in (i.get("recommend") or {}).get("why", "") for i in items), out + "\nitems: " + json.dumps(items)[-800:])
    finally:
        shutil.rmtree(ws, ignore_errors=True)


def main():
    try:
        test_immediate_rename_and_git_holder()
        test_name_check_rules()
        test_directive_output_manual_and_auto_shell()
        test_manual_tty_immediate_rename()
        test_alias_leftover_cleanup()
        test_desk_items_carry_recommendation()
    finally:
        shutil.rmtree(HOME_DIR, ignore_errors=True)
    print("rename_carry: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
