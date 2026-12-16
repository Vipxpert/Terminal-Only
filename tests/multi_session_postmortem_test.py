# /llm_harness/tests/multi_session_postmortem_test.py
"""Fast in-process tests for # tree-scope:, session branch pinning, scope-feed overlap filtering, path: note triggers, and [L1-Harness] plain-prose exception."""
import contextlib
import io
import os
import sys
import tempfile

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO_ROOT, "harness.py")
sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402

RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1000:].replace("\n", "\n    "))


def main():
    ws = tempfile.mkdtemp(prefix="harness-pm-")
    os.makedirs(os.path.join(ws, "docs", "trees"), exist_ok=True)
    os.makedirs(os.path.join(ws, "workers", "roas"), exist_ok=True)
    os.makedirs(os.path.join(ws, "apis"), exist_ok=True)
    with open(os.path.join(ws, "workers", "roas", "fit.py"), "w", encoding="utf-8") as f:
        f.write("def fit():\n    return 1\n")
    with open(os.path.join(ws, "workers", "roas", "extra.py"), "w", encoding="utf-8") as f:
        f.write("def extra():\n    return 2\n")
    with open(os.path.join(ws, "apis", "unrelated.py"), "w", encoding="utf-8") as f:
        f.write("def u():\n    return 0\n")

    proj = os.path.basename(ws)
    END = "\u2514\u2500\u2500 "
    tree_lines = [
        "# /%s/docs/trees/tree_roas.txt" % proj,
        "# tree-scope: /workers/roas/**",
        "/%s" % proj,
        END + "/workers/roas (ROAS)",
        "    " + END + "fit.py (Fit)",
        "        " + END + "fit() (Main)",
    ]
    old_cwd = os.getcwd()
    try:
        os.chdir(ws)
        hh.MODE = "nogit"
        hh.GIT_DIR = None

        # 1. # tree-scope: restricts [UNDOCUMENTED] to matching domain paths only.
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            hh.check_tree("docs/trees/tree_roas.txt", tree_lines, "Check")
        out_t = buf.getvalue()
        check("# tree-scope: includes in-domain extra.py and excludes unrelated apis/unrelated.py",
              "/workers/roas/extra.py" in out_t and "apis/unrelated.py" not in out_t, out_t)

        # 2. Session branch pinning: blocks another session's trust/* branch and diverged branch, allows own trust/* and expected branch.
        hh.MODE = "git"
        hh.CURRENT_SESSION = "roas"
        hh.save_json(hh.sessions_path(), {"roas": {"aim": "roas", "branch": "main", "scope": {"aim": "roas", "paths": ["workers/roas/fit.py"]}}})
        check("session_branch_mismatch blocks committing onto another session's trust/* branch",
              "another session's trusted checkpoint branch" in hh.session_branch_mismatch("trust/i18n-vi-20261209-141443"))
        check("session_branch_mismatch blocks committing onto diverged branch",
              "expects branch 'main', but HEAD is on 'feature-x'" in hh.session_branch_mismatch("feature-x"))
        check("session_branch_mismatch allows own pinned branch and own trust/* branch",
              hh.session_branch_mismatch("main") == "" and hh.session_branch_mismatch("trust/roas-20261216-120000") == "")

        # 3. SCOPE CHANGES FROM OTHER SESSIONS filters out unrelated firehose while showing overlapping/same-dir changes.
        hh.MODE = "nogit"
        hh.save_json(hh.events_path(), {"seq": 4, "events": [
            {"seq": 2, "session": "other-a", "kind": "scope set", "aim": "unrelated", "paths": ["apps/portal/HomeView.vue"]},
            {"seq": 3, "session": "other-b", "kind": "scope set", "aim": "unrelated 2", "paths": ["apis/unrelated.py"]},
            {"seq": 4, "session": "other-c", "kind": "scope set", "aim": "same dir", "paths": ["workers/roas/extra.py"]},
        ]})
        hh.save_json(hh.sessions_path(), {
            "roas": {"aim": "roas", "scope": {"aim": "roas", "paths": ["workers/roas/fit.py"]}, "seen_seq": 1, "cursor": 1},
        })
        buf2 = io.StringIO()
        with contextlib.redirect_stdout(buf2):
            hh.announce_scope_changes("roas")
        out_sc = buf2.getvalue()
        check("announce_scope_changes shows overlapping/same-dir event and hides unrelated firehose with compact count",
              "other-c scope set" in out_sc and "other-a" not in out_sc and "+2 unrelated scope change(s)" in out_sc, out_sc)

        # 4. path:<glob> trigger on notes / layered signals.
        check("layer_signal_known accepts path:<glob>",
              hh.layer_signal_known("path:workers/roas/*") and not hh.layer_signal_known("path:"))
        check("layer_signal_reason matches session scope for path:workers/roas/* and skips unrelated path:apis/*",
              bool(hh.layer_signal_reason("path:workers/roas/*")) and not hh.layer_signal_reason("path:apis/*"))
    finally:
        os.chdir(old_cwd)

    # 5. [L1-Harness] (chat) contains the third plain-prose discussion exception.
    wf = open(os.path.join(REPO_ROOT, "workflow_commands.txt"), encoding="utf-8").read()
    check("[L1-Harness] (chat) exempts pure discussion/answer turns from manifest and empty script",
          "third exception, a pure discussion/answer turn" in wf)

    print("multi-session postmortem: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
