# /llm_harness/tests/tree_help_and_format_test.py
"""Verify @HELP TREE prints @TREE syntax and check_tree flags non-canonical tree formats."""
import contextlib
import io
import os
import subprocess
import sys
import tempfile

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO_ROOT, "harness.py")
sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402

ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def run(ws, *lines):
    text = "\n".join(["@WORKSPACE " + ws, "@SESSION tree-test | verify @HELP TREE and format checks"] + list(lines)) + "\n"
    old_stdin, old_cwd, old_argv = sys.stdin, os.getcwd(), sys.argv
    old_env = dict(os.environ)
    buf = io.StringIO()
    try:
        for k in list(os.environ.keys()):
            if k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE")):
                os.environ.pop(k, None)
        sys.argv = [HARNESS]
        sys.stdin = io.TextIOWrapper(io.BytesIO(text.encode("utf-8")), encoding="utf-8")
        with contextlib.redirect_stdout(buf):
            hh.main()
    finally:
        sys.stdin, sys.argv = old_stdin, old_argv
        os.chdir(old_cwd)
        os.environ.clear()
        os.environ.update(old_env)
    return buf.getvalue().replace("\r", "")


def main():
    ws = tempfile.mkdtemp(prefix="harness-tree-fmt-")
    os.makedirs(os.path.join(ws, "docs", "trees"), exist_ok=True)
    os.makedirs(os.path.join(ws, "workers", "sub"), exist_ok=True)
    with open(os.path.join(ws, "workers", "engine.py"), "w", encoding="utf-8") as f:
        f.write("def run_engine():\n    return 1\n")
    with open(os.path.join(ws, "workers", "sub", "solver.py"), "w", encoding="utf-8") as f:
        f.write("\n".join([
            "class CurveSolver:",
            "    def fit(self):",
            "        # Stage 1: Validate inputs",
            "        return 42",
            "",
            "def top_helper():",
            "    return 1",
        ]) + "\n")

    proj = os.path.basename(ws)
    MID = "\u251c\u2500\u2500 "
    END = "\u2514\u2500\u2500 "
    bad_tree = os.path.join(ws, "docs", "trees", "tree_bad.txt")
    bad_lines = [
        "# /%s/docs/trees/tree_bad.txt" % proj,
        "/%s/docs/trees/tree_bad.txt (Wrong root)" % proj,
        MID + "/workers/engine.py (Leading-slash file node)",
        END + "/workers/a.py & b.py (Ampersand-combined file node)",
    ]
    with open(bad_tree, "w", encoding="utf-8") as f:
        f.write("\n".join(bad_lines) + "\n")

    master_tree = os.path.join(ws, "docs", "trees", "tree_master.txt")
    good_lines = [
        "# /%s/docs/trees/tree_master.txt" % proj,
        "/%s" % proj,
        END + "/workers (Workers)",
        "    " + END + "engine.py (Engine)",
        "        " + END + "run_engine() (Entrypoint)",
    ]
    with open(master_tree, "w", encoding="utf-8") as f:
        f.write("\n".join(good_lines) + "\n")

    # In-process fast unit checks for format issues, tree_sync_branch, and persistent session tree_pending.
    old_cwd = os.getcwd()
    try:
        os.chdir(ws)
        hh.MODE = "nogit"
        hh.GIT_DIR = None
        hh.CURRENT_SESSION = "tree-test"
        hh.save_json(hh.sessions_path(), {"tree-test": {"aim": "test", "roles": ["worker", "advisor"]}})

        # 1-3: _tree_format_issues flags wrong root, leading-slash file, '&'-combined files.
        iss = hh._tree_format_issues(bad_lines)
        whys = "\n".join(w for _, _, w in iss)
        check("check_tree flags wrong root node", "root node should be /%s" % proj in whys, whys)
        check("check_tree flags leading-slash file node", "bare filename under its /folder node" in whys, whys)
        check("check_tree flags '&'-combined file node", "split '&'-combined files" in whys, whys)
        check("canonical tree has 0 format issues", hh._tree_format_issues(good_lines) == [], hh._tree_format_issues(good_lines))

        # 4: tree_sync_branch refuses broken-format tree cleanly.
        _, _, _, _, err_broken = hh.tree_sync_branch(bad_lines, "workers/sub/solver.py", open("workers/sub/solver.py").read().splitlines())
        check("@TREE sync refuses broken-format tree cleanly", err_broken and "format issue(s)" in err_broken, err_broken)

        # 5: Post-edit TREE FORMAT WARNING + persistent TREE SYNC PENDING.
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            hh.tree_sync_reminder(["docs/trees/tree_bad.txt"], {"docs/trees/tree_bad.txt": {"raw": b""}})
        out_fmt = buf.getvalue()
        pend_line = hh.session_tree_pending_line("tree-test")
        check("editing a broken tree file triggers immediate TREE FORMAT WARNING and TREE SYNC PENDING",
              "=== TREE FORMAT WARNING ===" in out_fmt and "=== TREE SYNC PENDING (this session):" in pend_line, (out_fmt, pend_line))

        # 6: Adding a symbol points TREE SYNC REMINDER to @TREE sync and persists TREE SYNC PENDING.
        old_raw = open("workers/engine.py", "rb").read()
        with open("workers/engine.py", "w", encoding="utf-8") as f:
            f.write("def run_engine():\n    return 1\n\ndef helper_fn():\n    return 2\n")
        buf2 = io.StringIO()
        with contextlib.redirect_stdout(buf2):
            hh.tree_sync_reminder(["workers/engine.py"], {"workers/engine.py": {"raw": old_raw}})
        out_rem = buf2.getvalue()
        pend_line2 = hh.session_tree_pending_line("tree-test")
        check("adding a symbol points TREE SYNC REMINDER to @TREE sync /workers/engine.py",
              "@TREE sync /workers/engine.py" in out_rem, out_rem)
        check("TREE SYNC PENDING persists automatically on the next turn without user prompting",
              "=== TREE SYNC PENDING (this session):" in pend_line2 and "/workers/engine.py" in pend_line2 and "@TREE sync /workers/engine.py" in pend_line2, pend_line2)

        # 7: Fixing bad tree and syncing engine.py clears TREE SYNC PENDING completely.
        with open(bad_tree, "w", encoding="utf-8") as f:
            f.write("\n".join(good_lines) + "\n")
        merged_e, _, _, _, err_e = hh.tree_sync_branch(good_lines, "workers/engine.py", open("workers/engine.py").read().splitlines(), descs={"helper_fn": "Helper"})
        check("in-process tree_sync_branch merges new symbol with inline description",
              err_e is None and any("helper_fn() (Helper)" in ln for ln in merged_e), (err_e, merged_e))
        with open(master_tree, "w", encoding="utf-8") as f:
            f.write("\n".join(merged_e) + "\n")
        pend_after = hh.session_tree_pending_line("tree-test")
        check("syncing code + fixing tree format clears TREE SYNC PENDING completely (zero footer noise)",
              pend_after == "", pend_after)
    finally:
        os.chdir(old_cwd)

    # Subprocess E2E checks (only 3 fast invocations):
    # 8. @HELP TREE prints @TREE sync / check / inline description syntax (never 'no directive named @TREE').
    out_help = run(ws, "@HELP TREE")
    check("@HELP TREE lists @TREE sync and @TREE check without 'no directive named'",
          "no directive named" not in out_help and "@TREE sync" in out_help and "@TREE check" in out_help, out_help)

    # 9. Native @TREE sync on brand-new file in new subfolder with inline descriptions (class ->, method (), layered # Stage).
    out_sync = run(ws,
                   "@SCOPE sync new solver | docs/trees/tree_master.txt",
                   "@TREE sync /workers/sub/solver.py | /docs/trees/tree_master.txt",
                   "file: Curve solver module",
                   "CurveSolver: Main Weibull solver class",
                   "fit: Fits curve to cohort series",
                   "# Stage 1: Validate inputs | Checks positive days and bounds",
                   "top_helper: Convenience wrapper",
                   "@END_TREE")
    master_after = open(master_tree, encoding="utf-8").read()
    sync_checks = {
        "ok": "[OK (" in out_sync or "[OK]" in out_sync,
        "sub": "/sub" in master_after,
        "file": "solver.py (Curve solver module)" in master_after,
        "cls": "-> CurveSolver (Main Weibull solver class)" in master_after,
        "meth": "fit() (Fits curve to cohort series)" in master_after,
        "stage": "# Stage 1: Validate inputs (Checks positive days and bounds)" in master_after,
        "fn": "top_helper() (Convenience wrapper)" in master_after,
    }
    check("native @TREE sync auto-inserts new subfolder, file, class (->), method (()), and layered # Stage with inline descriptions",
          all(sync_checks.values()), (sync_checks, out_sync[:500]))

    # 10. Auto-inserted branch passes @TREE check with 0 stale!
    out_chk = run(ws, "@TREE check /docs/trees/tree_master.txt")
    check("auto-inserted @TREE sync branch passes @TREE check with 0 stale",
          "2 file(s)" in out_chk and "0 stale" in out_chk, out_chk)

    # 11. @TREE fix deterministically repairs consistent format errors (wrong root, [Section], flattened /file paths, '&' files) preserving descriptions.
    old_cwd2 = os.getcwd()
    try:
        os.chdir(ws)
        hh.MODE = "nogit"
        hh.GIT_DIR = None
        roas_like = [
            "# /%s/docs/trees/tree_fixme.txt" % proj,
            "/%s/docs/trees/tree_fixme.txt (Wrong root)" % proj,
            MID + "[1. Workers Section]",
            "    " + MID + "/workers/engine.py (Engine desc preserved)",
            "    " + END + "/workers/sub/solver.py & workers/engine.py (Combined desc)",
        ]
        fixed, summary, ferr = hh.tree_fix_file(roas_like)
        fixed_text = "\n".join(fixed or [])
        check("@TREE fix repairs wrong root, [Section], flattened /paths, and '&' files while preserving descriptions",
              ferr is None
              and fixed[1] == "/" + proj
              and "/workers" in fixed_text
              and "engine.py (Engine desc preserved)" in fixed_text
              and "solver.py (Combined desc)" in fixed_text
              and hh._tree_format_issues(fixed) == [], (ferr, summary, fixed_text))

        # 12. @TREE fix refuses cleanly when a flattened path does not exist on disk (no guessing).
        missing_tree = [
            "# /%s/docs/trees/tree_missing.txt" % proj,
            "/%s/docs/trees/tree_missing.txt (Wrong root)" % proj,
            END + "/workers/does_not_exist.py (Ghost file)",
        ]
        _, _, ferr2 = hh.tree_fix_file(missing_tree)
        check("@TREE fix refuses cleanly when flattened path is missing on disk",
              bool(ferr2) and "missing/ambiguous" in ferr2, ferr2)
    finally:
        os.chdir(old_cwd2)

    print("tree help and format: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
