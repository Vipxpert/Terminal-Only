# /llm_harness/tests/foreign_dirty_guard_test.py
"""Cross-session dirty-file edit refusal and multi-commit preflight guard."""
import os, subprocess, sys, tempfile

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(REPO_ROOT, "harness.py")
WS = tempfile.mkdtemp(prefix="harness-foreigndirty-")
RESULTS = []
STEP = [0]


def git(*args):
    p = subprocess.run(["git"] + list(args), cwd=WS, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    return p.stdout.decode("utf-8", "replace").strip()


def run(session, *lines):
    STEP[0] += 1
    head = ["@SCRIPT [C: step %d]" % STEP[0], "@SESSION " + session, "@WORKSPACE " + WS]
    p = subprocess.run([sys.executable, HARNESS], input="\n".join(head + list(lines) + [""]).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    return p.stdout.decode("utf-8", "replace").split("=== L1 CONTRACT")[0]


def write(rel, text):
    p = os.path.join(WS, rel)
    os.makedirs(os.path.dirname(p) or WS, exist_ok=True)
    with open(p, "w", encoding="utf-8", newline="\n") as fh:
        fh.write(text)


def read(rel):
    with open(os.path.join(WS, rel), encoding="utf-8") as fh:
        return fh.read()


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + out[-700:].replace("\n", "\n    "))


def main():
    write("a.py", "a = 1\n")
    write("docs/trees/tree_master.txt",
          "# /proj/docs/trees/tree_master.txt\n"
          "/proj (Project)\n"
          "\u2514\u2500\u2500 alpha.py (Alpha)\n"
          "    \u251c\u2500\u2500 foo() (Foo)\n"
          "    \u2514\u2500\u2500 bar() (Bar)\n")
    git("init", "-q", "-b", "main")
    git("config", "user.email", "t@t")
    git("config", "user.name", "t")
    git("add", "-A")
    git("commit", "-qm", "init")

    run("alpha | setup work mode", "@WORK_MODE solo")

    # 1) Disjoint sub-file tree scopes in one checkout: once alpha edits tree_master.txt, beta cannot mix edits into it.
    out = run("alpha | update foo node",
              "@SCOPE foo node | docs/trees/tree_master.txt#alpha.py > foo",
              "@FILE /docs/trees/tree_master.txt",
              "@HUNK TOP | update foo",
              "--- [OLD CODE] ---",
              "    \u251c\u2500\u2500 foo() (Foo)",
              "+++ [NEW CODE] +++",
              "    \u251c\u2500\u2500 foo() (Foo updated)",
              "=== [END HUNK] ===")
    check("alpha edits its sub-file tree node", "[OK] /docs/trees/tree_master.txt" in out and "Foo updated" in read("docs/trees/tree_master.txt"), out)

    out = run("beta | update bar node",
              "@SCOPE bar node | a.py, docs/trees/tree_master.txt#alpha.py > bar",
              "@FILE /docs/trees/tree_master.txt",
              "@HUNK TOP | update bar",
              "--- [OLD CODE] ---",
              "    \u2514\u2500\u2500 bar() (Bar)",
              "+++ [NEW CODE] +++",
              "    \u2514\u2500\u2500 bar() (Bar updated)",
              "=== [END HUNK] ===")
    check("beta edit to foreign-dirty file is refused and points to @GIT_WORKTREE",
          "[SHARED FILE] /docs/trees/tree_master.txt" in out and "@GIT_WORKTREE" in out and "Bar updated" not in read("docs/trees/tree_master.txt"), out)

    # 2) Multi-commit preflight: beta edits clean a.py, then tries to commit a.py AND foreign-dirty tree_master.txt in one script.
    out = run("beta | edit clean a.py",
              "@FILE /a.py",
              "@HUNK TOP | bump a",
              "--- [OLD CODE] ---",
              "a = 1",
              "+++ [NEW CODE] +++",
              "a = 2",
              "=== [END HUNK] ===")
    check("beta edits clean a.py", "[OK] /a.py" in out, out)

    head_before = git("rev-parse", "HEAD")
    out = run("beta | commit both",
              "@GIT_COMMIT feat(a): bump a",
              "/a.py",
              "@END_GIT_COMMIT",
              "@GIT_COMMIT docs(trees): update tree",
              "/docs/trees/tree_master.txt",
              "@END_GIT_COMMIT")
    head_after = git("rev-parse", "HEAD")
    check("multi-commit preflight refuses before commit 1 runs and never creates/rolls back commit 1",
          "[COMMIT REFUSED]" in out and "alpha" in out and "[COMMITTED]" not in out and "[RESTORED]" not in out and head_before == head_after, out)

    # 3) After alpha commits its tree edit, beta can edit its disjoint tree node and commit both cleanly.
    out = run("alpha | commit foo node",
              "@GIT_COMMIT docs(trees): update foo",
              "/docs/trees/tree_master.txt",
              "@END_GIT_COMMIT")
    check("alpha commits its tree edit", "[COMMITTED]" in out, out)

    out = run("beta | update bar node after alpha commit",
              "@FILE /docs/trees/tree_master.txt",
              "@HUNK TOP | update bar",
              "--- [OLD CODE] ---",
              "    \u2514\u2500\u2500 bar() (Bar)",
              "+++ [NEW CODE] +++",
              "    \u2514\u2500\u2500 bar() (Bar updated)",
              "=== [END HUNK] ===")
    check("beta can edit tree_master.txt once alpha has committed", "[OK] /docs/trees/tree_master.txt" in out and "Bar updated" in read("docs/trees/tree_master.txt"), out)

    out = run("beta | commit both after alpha",
              "@GIT_COMMIT feat(a): bump a",
              "/a.py",
              "@END_GIT_COMMIT",
              "@GIT_COMMIT docs(trees): update bar",
              "/docs/trees/tree_master.txt",
              "@END_GIT_COMMIT")
    check("beta commits both blocks cleanly", out.count("[COMMITTED]") == 2, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
