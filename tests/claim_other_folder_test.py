# /llm_harness/tests/claim_other_folder_test.py
"""Cross-worktree unclaimed session refusal, plain-words unreadable folder handling, and @SPLIT first script calling installed llm_harness."""
import json, os, shutil, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV["LLM_HARNESS_FETCH"] = "off"
ENV.setdefault("LLM_HARNESS_ROLE", "developer")
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1400:].replace("\n", "\n    "))


def git(cwd, *args):
    subprocess.run(["git"] + list(args), cwd=cwd, check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)


def run(ws, session_line, *lines):
    COUNT[0] += 1
    head = ["@SCRIPT [C: other-folder %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION " + session_line]
    text = "\n".join(head + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def sessions_file(ws):
    dot = os.path.join(ws, ".git")
    if os.path.isfile(dot):
        with open(dot, encoding="utf-8") as f:
            raw = f.read().strip()
        git_dir = os.path.normpath(os.path.join(ws, raw.split("gitdir:", 1)[1].strip()))
    else:
        git_dir = dot
    for name in ("terminal-only", "llm_harness"):
        p = os.path.join(git_dir, name, "sessions.json")
        if os.path.isfile(p):
            return p
    return os.path.join(git_dir, "terminal-only", "sessions.json")


def load_reg(ws):
    p = sessions_file(ws)
    if not os.path.isfile(p):
        return {}
    with open(p, encoding="utf-8") as f:
        return json.load(f)


def main():
    base = tempfile.mkdtemp(prefix="harness-claim-other-")
    main_ws = os.path.join(base, "main")
    wt_ws = os.path.join(base, "wt-qa")
    bad_ws = os.path.join(base, "wt-bad")
    os.makedirs(main_ws)
    chmod_restore = []
    try:
        git(main_ws, "init", "-q")
        git(main_ws, "config", "user.email", "test@example.com")
        git(main_ws, "config", "user.name", "Test User")
        with open(os.path.join(main_ws, "app.txt"), "w", encoding="utf-8") as f:
            f.write("hello\n")
        git(main_ws, "add", "app.txt")
        git(main_ws, "commit", "-qm", "init")
        git(main_ws, "worktree", "add", "-q", "-b", "qa-branch", wt_ws)
        git(main_ws, "worktree", "add", "-q", "-b", "bad-branch", bad_ws)

        # In wt_ws, split an UNCLAIMED session with a distinct aim.
        split_out = run(wt_ws, "lead | lead work", "@ROLE developer", "@SPLIT pla-safety-qa as qa | check pla server safety |  | Brief for pla-safety-qa: Decisions: keep safe. Left: check pla server.")
        check("split in other worktree creates UNCLAIMED session", "[SESSION CREATED] pla-safety-qa (UNCLAIMED)" in split_out, split_out)

        # (3) The first script @SPLIT prints calls the installed llm_harness program, not python with harness.py.
        start = split_out.find("--- FIRST SCRIPT FOR THE NEW CHAT (session pla-safety-qa) ---")
        end = split_out.find("--- END OF FIRST SCRIPT ---", start if start >= 0 else 0)
        card = split_out[start:end] if start >= 0 and end > start else ""
        check(
            "split first script calls installed llm_harness program and not python/harness.py",
            bool(card) and "llm_harness" in card and "--engine" in card and "harness.py" not in card and "python" not in card.lower(),
            card or split_out,
        )

        # (1) Claiming pla-safety-qa from main_ws (wrong folder) is refused, opens no session, names wt_ws, its aim, and both actions.
        wrong_out = run(main_ws, "pla-safety-qa | wrong folder attempt", "@HANDSHAKE")
        main_reg = load_reg(main_ws)
        wt_reg = load_reg(wt_ws)
        norm_out = wrong_out.replace("\\", "/")
        norm_wt = os.path.realpath(wt_ws).replace("\\", "/")
        wt_name = os.path.basename(wt_ws)
        check(
            "claim from wrong folder is refused and opens no session there",
            "[SESSION REFUSED]" in wrong_out and "pla-safety-qa" not in main_reg and wt_reg.get("pla-safety-qa", {}).get("unclaimed") is True,
            wrong_out + "\nMAIN_REG=" + str(main_reg),
        )
        check(
            "refusal names the holding folder, its aim, and both actions (open folder or @WORKSPACE)",
            (norm_wt in norm_out or wt_name in norm_out)
            and "check pla server safety" in wrong_out
            and "open " in wrong_out.lower()
            and "@WORKSPACE" in wrong_out,
            wrong_out,
        )

        # (1) A name no folder knows still opens a new session as today.
        fresh_out = run(main_ws, "fresh-local | brand new task", "@LIST_DIR /")
        main_reg_after = load_reg(main_ws)
        check(
            "a name no folder knows opens a new session as today",
            "[SESSION REFUSED]" not in fresh_out and "fresh-local" in main_reg_after,
            fresh_out,
        )

        # (1) Claiming pla-safety-qa in the right folder (wt_ws) claims it as today.
        right_out = run(wt_ws, "pla-safety-qa | check pla server safety", "@LIST_DIR /")
        wt_reg_after = load_reg(wt_ws)
        check(
            "a session of this folder is claimed as today",
            "=== CLAIMED: this chat now holds session pla-safety-qa" in right_out
            and "Brief for pla-safety-qa" in right_out
            and not wt_reg_after.get("pla-safety-qa", {}).get("unclaimed"),
            right_out,
        )

        # (2) When another worktree folder cannot be read, say so in plain words, never a bare OSError.
        can_chmod_block = hasattr(os, "geteuid") and os.geteuid() != 0
        if can_chmod_block:
            os.chmod(bad_ws, 0)
            chmod_restore.append((bad_ws, 0o755))
        else:
            # Root in a Linux container bypasses chmod 000; make bad_ws's sessions.json a directory so reading it fails with an OS error.
            bad_sp = sessions_file(bad_ws)
            os.makedirs(bad_sp, exist_ok=True)
        unread_out = run(main_ws, "unseen-while-unreadable | check unreadable other folder", "@LIST_DIR /")
        norm_unread = unread_out.replace("\\", "/")
        bad_name = os.path.basename(bad_ws)
        check(
            "unreadable other worktree is reported in plain words without OSError",
            bad_name in norm_unread
            and ("could not read" in unread_out.lower() or "cannot read" in unread_out.lower() or "permission denied" in unread_out.lower())
            and "OSError" not in unread_out
            and "Traceback" not in unread_out
            and "panicked" not in unread_out,
            unread_out,
        )
    finally:
        for path, mode in chmod_restore:
            try:
                os.chmod(path, mode)
            except OSError:
                pass
        shutil.rmtree(base, ignore_errors=True)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
