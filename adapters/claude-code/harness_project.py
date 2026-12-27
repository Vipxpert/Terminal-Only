# /llm_harness/adapters/claude-code/harness_project.py
"""Finds the Terminal-Only project a folder belongs to: the nearest folder at or above it that has the project's memory (under either name of MEMORY_DIRS) or the harness's machine state (.git/terminal-only/, or .git/llm_harness/ from before the move). The harness's own install folder (~/.llm_harness, which holds harness.py) and the home folder itself never count, so a project that merely sits under the home folder is not mistaken for one."""
import os

# Comment (invariant): the two names of a project's memory folder, new first, as harness_core::storage::MEMORY_DIRS has them; the hooks run without the Rust program, so they keep this copy, and tests/memory_dir_names_test.py keeps it in step
MEMORY_DIRS = (".terminal-only", ".llm_harness")


# Comment (invariant): the two names of the state folder inside a git folder, new first, as harness_core::storage::STATE_DIR and OLD_STATE_DIR have them; the engine renames the old one on its first run, so a hook that knows only one name leaves the project unguarded before or after it
STATE_DIRS = ("terminal-only", "llm_harness")


def has_state(git_dir):
    return any(os.path.isdir(os.path.join(git_dir, n)) for n in STATE_DIRS)


def git_state(cur):
    """Whether the folder's git repository holds the harness's state: a folder of STATE_DIRS in .git, or in a git worktree, where .git is a file naming the worktree's git folder, in that folder or the main repository's."""
    g = os.path.join(cur, ".git")
    if os.path.isdir(g):
        return has_state(g)
    # Comment (invariant): a swarm worker runs in a git worktree, where .git is a file; checking only for a .git folder left a worktree of a project that does not commit .llm_harness/ unguarded, and the worktree's own state folder appears only after its first harness run, so the main repository's (commondir) counts too
    try:
        with open(g, encoding="utf-8") as f:
            line = f.read().strip()
    except (OSError, UnicodeError):
        return False
    if not line.startswith("gitdir:"):
        return False
    gd = os.path.join(cur, line[7:].strip())
    if has_state(gd):
        return True
    try:
        with open(os.path.join(gd, "commondir"), encoding="utf-8") as f:
            common = os.path.join(gd, f.read().strip())
    except (OSError, UnicodeError):
        return False
    return has_state(common)


def harness_root(start):
    try:
        cur = os.path.abspath(start)
    except (TypeError, ValueError):
        return None
    home = os.path.normcase(os.path.abspath(os.path.expanduser("~")))
    def is_install_dir(d):
        return (
            os.path.isfile(os.path.join(d, "harness.py"))
            or os.path.isfile(os.path.join(d, "bin", "llm_harness_engine"))
            or os.path.isfile(os.path.join(d, "bin", "llm_harness_engine.exe"))
            or os.path.isfile(os.path.join(d, "bin", "llm_harness"))
            or os.path.isfile(os.path.join(d, "bin", "llm_harness.exe"))
        )

    while True:
        memory = any(os.path.isdir(os.path.join(cur, n)) and not is_install_dir(os.path.join(cur, n)) for n in MEMORY_DIRS)
        state = git_state(cur)
        if (memory or state) and os.path.normcase(cur) != home:
            return cur
        parent = os.path.dirname(cur)
        if parent == cur:
            return None
        cur = parent
