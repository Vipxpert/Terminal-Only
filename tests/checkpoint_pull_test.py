# /llm_harness/tests/checkpoint_pull_test.py
"""Checkpoint-pull test for llm_harness (local bare repo, no network): on a trust checkpoint started from a non-main branch (tracking origin/main or with no upstream set), @GIT_PULL fetches and pulls from the base branch's remote branch of the same name (fast-forward or clean '@GIT_PULL merge'), names the compared branch in every answer, never moves the user's base branch or pushes, refuses conflicting merges, and falls back with a clear message when no such remote branch exists."""
import os
import shutil
import subprocess
import sys
import tempfile
from harness_source import is_rust

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
if not is_rust(HARNESS):
    print("SKIP checkpoint pull is Rust-only (N035; the Rust test trustgit::a_checkpoint_pull_uses_base_branch_remote)")
    sys.exit(0)

os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-cppull-home-"))
RESULTS = []
COUNT = [0]
AGENT = dict(os.environ, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1", LLM_SKIP_DOCKER="1")
USER = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
USER["LLM_SKIP_DOCKER"] = "1"


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def git(cwd, *a):
    p = subprocess.run(["git"] + list(a), cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    return p.stdout.decode("utf-8", "replace")


def put(path, text):
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)


def run(ws, *lines):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [C: cppull %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION alpha | alpha work"] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=AGENT)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def trust(ws, answers, *a):
    p = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--trust"] + list(a), input=answers.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=USER)
    return p.stdout.decode("utf-8", "replace")


def setup_repo(root, name):
    sub = os.path.join(root, name)
    os.makedirs(sub, exist_ok=True)
    remote, tw, other = (os.path.join(sub, n) for n in ("remote.git", "work", "other"))
    git(sub, "init", "-q", "--bare", "-b", "main", remote)
    git(sub, "clone", "-q", remote, tw)
    git(tw, "config", "user.email", "t@example.com")
    git(tw, "config", "user.name", "t")
    git(tw, "checkout", "-q", "-B", "main")
    put(os.path.join(tw, "a.txt"), "first line here\n")
    git(tw, "add", "-A")
    git(tw, "commit", "-qm", "init")
    git(tw, "push", "-q", "-u", "origin", "main")
    git(sub, "clone", "-q", remote, other)
    git(other, "config", "user.email", "o@example.com")
    git(other, "config", "user.name", "o")
    return remote, tw, other


def main():
    root = tempfile.mkdtemp(prefix="harness-cppull-")
    try:
        # 1. Exact reported symptom: cli-redesign tracks origin/main while origin/cli-redesign has commits from another computer.
        remote, tw, other = setup_repo(root, "tracks_main")
        git(tw, "checkout", "-q", "-b", "cli-redesign", "--track", "origin/main")
        base_sha = git(tw, "rev-parse", "HEAD").strip()
        run(tw, "@GREP first line")
        out = trust(tw, "", "alpha")
        check("trust starts checkpoint from cli-redesign", git(tw, "rev-parse", "--abbrev-ref", "HEAD").strip().startswith("trust/alpha-"), out)
        git(other, "checkout", "-q", "-b", "cli-redesign")
        put(os.path.join(other, "home1.txt"), "from other computer\n")
        git(other, "add", "-A")
        git(other, "commit", "-qm", "feat: commit 1 from home")
        put(os.path.join(other, "home2.txt"), "second from other computer\n")
        git(other, "add", "-A")
        git(other, "commit", "-qm", "feat: commit 2 from home")
        git(other, "push", "-q", "origin", "cli-redesign")
        remote_cli_sha = git(remote, "rev-parse", "refs/heads/cli-redesign").strip()
        remote_main_sha = git(remote, "rev-parse", "refs/heads/main").strip()
        out = run(tw, "@GIT_PULL")
        check(
            "checkpoint from cli-redesign (tracking origin/main) pulls origin/cli-redesign and names it",
            "[PULLED]" in out and "origin/cli-redesign" in out and os.path.exists(os.path.join(tw, "home1.txt")) and os.path.exists(os.path.join(tw, "home2.txt")),
            out,
        )
        check("user's cli-redesign base branch itself did not move", git(tw, "rev-parse", "refs/heads/cli-redesign").strip() == base_sha, out)
        check(
            "pull never pushes to the remote",
            git(remote, "rev-parse", "refs/heads/cli-redesign").strip() == remote_cli_sha and git(remote, "rev-parse", "refs/heads/main").strip() == remote_main_sha,
            out,
        )
        out2 = run(tw, "@GIT_PULL")
        check("up-to-date pull names origin/cli-redesign", "already up to date with origin/cli-redesign" in out2, out2)
        trust(tw, "", "off")

        # 2. Base branch cli-redesign has NO upstream set, while origin/cli-redesign exists.
        remote, tw, other = setup_repo(root, "no_upstream")
        git(tw, "checkout", "-q", "-b", "cli-redesign", "--no-track")
        base_sha = git(tw, "rev-parse", "HEAD").strip()
        run(tw, "@GREP first line")
        trust(tw, "", "alpha")
        git(other, "checkout", "-q", "-b", "cli-redesign")
        put(os.path.join(other, "remote.txt"), "pushed\n")
        git(other, "add", "-A")
        git(other, "commit", "-qm", "feat: pushed on cli-redesign")
        git(other, "push", "-q", "origin", "cli-redesign")
        out = run(tw, "@GIT_PULL")
        check(
            "checkpoint from base with no upstream pulls origin/cli-redesign and names it",
            "[PULLED]" in out and "origin/cli-redesign" in out and os.path.exists(os.path.join(tw, "remote.txt")),
            out,
        )
        check("no-upstream pull never moves the user's base branch", git(tw, "rev-parse", "refs/heads/cli-redesign").strip() == base_sha, out)
        trust(tw, "", "off")

        # 3. Diverged base branch with no upstream: plain pull refuses, '@GIT_PULL merge' merges cleanly without moving base.
        remote, tw, other = setup_repo(root, "clean_merge")
        git(tw, "checkout", "-q", "-b", "cli-redesign", "--no-track")
        put(os.path.join(tw, "local.txt"), "local only\n")
        git(tw, "add", "-A")
        git(tw, "commit", "-qm", "feat: local commit")
        base_sha = git(tw, "rev-parse", "HEAD").strip()
        run(tw, "@GREP first line")
        trust(tw, "", "alpha")
        git(other, "checkout", "-q", "-b", "cli-redesign")
        put(os.path.join(other, "other.txt"), "remote only\n")
        git(other, "add", "-A")
        git(other, "commit", "-qm", "feat: remote commit")
        git(other, "push", "-q", "origin", "cli-redesign")
        remote_cli_sha = git(remote, "rev-parse", "refs/heads/cli-redesign").strip()
        out = run(tw, "@GIT_PULL")
        check(
            "plain pull on diverged checkpoint refuses and names origin/cli-redesign and @GIT_PULL merge",
            "[PULL REFUSED]" in out and "origin/cli-redesign" in out and "@GIT_PULL merge" in out and not os.path.exists(os.path.join(tw, "other.txt")),
            out,
        )
        out = run(tw, "@GIT_PULL merge")
        check(
            "'@GIT_PULL merge' merges origin/cli-redesign cleanly and names it",
            "[PULLED] merged" in out and "origin/cli-redesign" in out and os.path.exists(os.path.join(tw, "other.txt")) and os.path.exists(os.path.join(tw, "local.txt")),
            out,
        )
        check("clean merge pull never moves base branch or pushes", git(tw, "rev-parse", "refs/heads/cli-redesign").strip() == base_sha and git(remote, "rev-parse", "refs/heads/cli-redesign").strip() == remote_cli_sha, out)
        trust(tw, "", "off")

        # 4. Conflicting merge on cli-redesign is refused cleanly.
        remote, tw, other = setup_repo(root, "conflict")
        git(tw, "checkout", "-q", "-b", "cli-redesign", "--no-track")
        put(os.path.join(tw, "a.txt"), "local side\n")
        git(tw, "commit", "-qam", "fix: local side")
        base_sha = git(tw, "rev-parse", "HEAD").strip()
        run(tw, "@GREP local side")
        trust(tw, "", "alpha")
        git(other, "checkout", "-q", "-b", "cli-redesign")
        put(os.path.join(other, "a.txt"), "remote side\n")
        git(other, "commit", "-qam", "fix: remote side")
        git(other, "push", "-q", "origin", "cli-redesign")
        out = run(tw, "@GIT_PULL merge")
        check(
            "conflicting merge is refused, names origin/cli-redesign and conflict file, and leaves tree and base intact",
            "[PULL REFUSED]" in out and "origin/cli-redesign" in out and "conflict in: a.txt" in out and open(os.path.join(tw, "a.txt"), encoding="utf-8").read().replace("\r", "") == "local side\n" and git(tw, "rev-parse", "refs/heads/cli-redesign").strip() == base_sha,
            out,
        )
        trust(tw, "", "off")

        # 5. No such remote branch: refuses clearly when no upstream, falls back with note when base tracks origin/main.
        remote, tw, other = setup_repo(root, "missing_remote")
        git(tw, "checkout", "-q", "-b", "local-only", "--no-track")
        run(tw, "@GREP first line")
        trust(tw, "", "alpha")
        out = run(tw, "@GIT_PULL")
        check(
            "missing remote branch without upstream refuses and names origin/local-only",
            "[PULL REFUSED]" in out and "origin/local-only" in out and "no remote branch" in out,
            out,
        )
        trust(tw, "", "off")

        remote, tw, other = setup_repo(root, "missing_remote_fallback")
        git(tw, "checkout", "-q", "-b", "local-tracked", "--track", "origin/main")
        run(tw, "@GREP first line")
        trust(tw, "", "alpha")
        put(os.path.join(other, "main_edit.txt"), "from main\n")
        git(other, "add", "-A")
        git(other, "commit", "-qm", "docs: main edit")
        git(other, "push", "-q", "origin", "main")
        out = run(tw, "@GIT_PULL")
        check(
            "missing remote branch with configured upstream says so and falls back to origin/main",
            "no remote branch origin/local-tracked" in out and "origin/main" in out and "[PULLED]" in out and os.path.exists(os.path.join(tw, "main_edit.txt")),
            out,
        )
        trust(tw, "", "off")
    finally:
        shutil.rmtree(root, ignore_errors=True)

    print("checkpoint pull: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
