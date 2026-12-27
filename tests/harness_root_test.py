# /llm_harness/tests/harness_root_test.py
"""Project-root test for the host hooks: harness_root finds a Terminal-Only project by its .llm_harness/ folder or its .git/terminal-only state (.git/llm_harness from before the move), and in a git worktree (where .git is a file) by the worktree's own state or the main repository's, with an absolute or a relative gitdir line; a folder whose repository has no harness state is no project. Imports the adapter's harness_project next to the given harness."""
import importlib.util, os, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
HERE = os.path.dirname(HARNESS)
MOD = next((p for p in (os.path.join(HERE, "adapters", "claude-code", "harness_project.py"), os.path.join(HERE, "harness_project.py")) if os.path.isfile(p)), None)
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[:1500])


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


def main():
    if not MOD:
        print("SKIP harness_project.py is not next to this harness")
        return 0
    spec = importlib.util.spec_from_file_location("harness_project_under_test", MOD)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    root = os.path.realpath(tempfile.mkdtemp(prefix="harness-root-"))
    main_repo = os.path.join(root, "main")
    os.makedirs(os.path.join(main_repo, ".git", "terminal-only"))
    os.makedirs(os.path.join(main_repo, "src"))
    old_repo = os.path.join(root, "old")
    os.makedirs(os.path.join(old_repo, ".git", "llm_harness"))
    check("a repository whose state still has the old name, .git/llm_harness, is a project", m.harness_root(old_repo) == old_repo, m.harness_root(old_repo))
    check("a repository with .git/terminal-only is a project, from a subfolder too", m.harness_root(os.path.join(main_repo, "src")) == main_repo, m.harness_root(os.path.join(main_repo, "src")))
    wt_git = os.path.join(main_repo, ".git", "worktrees", "w1")
    write(os.path.join(wt_git, "commondir"), "../..\n")
    wt = os.path.join(root, "wt1")
    write(os.path.join(wt, ".git"), "gitdir: %s\n" % wt_git)
    check("a worktree is a project through the main repository's state, before its own exists", m.harness_root(wt) == wt, m.harness_root(wt))
    wt2 = os.path.join(root, "wt2")
    write(os.path.join(wt2, ".git"), "gitdir: %s\n" % os.path.relpath(wt_git, wt2))
    check("a relative gitdir line works too", m.harness_root(wt2) == wt2, m.harness_root(wt2))
    bare = os.path.join(root, "plain")
    os.makedirs(os.path.join(bare, ".git", "worktrees", "w9"))
    write(os.path.join(bare, ".git", "worktrees", "w9", "commondir"), "../..\n")
    wt3 = os.path.join(root, "wt3")
    write(os.path.join(wt3, ".git"), "gitdir: %s\n" % os.path.join(bare, ".git", "worktrees", "w9"))
    check("a worktree of a repository with no harness state is no project", m.harness_root(wt3) is None, m.harness_root(wt3))
    os.makedirs(os.path.join(bare, ".git", "worktrees", "w9", "terminal-only"))
    check("a worktree with its own state is a project", m.harness_root(wt3) == wt3, m.harness_root(wt3))
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
