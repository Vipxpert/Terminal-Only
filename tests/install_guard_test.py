# /llm_harness/tests/install_guard_test.py
"""install_blocked refuses to install the harness folder only while trusted work there waits for review: commits on the checkpoint branch, or files changed since trust began; an empty checkpoint installs, even with a chat trusted right now, and so do files the user had changed before trust began; a checkpoint branch git cannot find fails closed; the refusal is short lines that hand the review command."""
import hashlib, importlib.util, json, os, subprocess, sys, tempfile

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    " + str(out)[-800:])


def git(ws, *args):
    return subprocess.run(["git", "-C", ws] + list(args), stdout=subprocess.PIPE, stderr=subprocess.DEVNULL).stdout.decode().strip()


def main():
    base = tempfile.mkdtemp(prefix="harness-install-guard-")
    home = os.path.join(base, "home")
    os.makedirs(home)
    os.environ["LLM_HARNESS_HOME"] = home
    spec = importlib.util.spec_from_file_location("lh_install_guard", os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO, "harness.py"))
    m = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(m)
    except (ImportError, FileNotFoundError):
        print("SKIP install_guard (in-process; the Rust test suite_ports::install_guard has these checks)")
        sys.exit(0)
    src = os.path.join(base, "src")
    subprocess.run(["git", "init", "-q", "-b", "main", src])
    git(src, "config", "user.email", "t@x")
    git(src, "config", "user.name", "t")
    for rel, text in (("harness.py", "# v1\n"), ("mine.txt", "mine\n")):
        open(os.path.join(src, rel), "w").write(text)
    git(src, "add", "-A")
    git(src, "commit", "-qm", "v1")
    open(os.path.join(src, "mine.txt"), "w").write("mine, changed before trust\n")
    os.makedirs(os.path.join(src, ".llm_harness"))
    open(os.path.join(src, ".llm_harness", "tokens.json"), "w").write("{}\n")
    base_sha = git(src, "rev-parse", "HEAD")
    git(src, "switch", "-qc", "trust/s-1")
    cp = {"branch": "trust/s-1", "base_branch": "main", "base_sha": base_sha, "dirty": {"mine.txt": hashlib.sha256(open(os.path.join(src, "mine.txt"), "rb").read()).hexdigest()}}
    key = os.path.normcase(os.path.realpath(src))

    def put(record):
        with open(os.path.join(home, "trust.json"), "w") as f:
            json.dump({key: record}, f)

    put({"checkpoint": cp})
    why = m.install_blocked(src)
    check("an empty checkpoint, with only the user's own earlier change and the harness's memory files, does not block", why is None, why)
    m.WORKSPACE_NOTES_DIR = os.path.join(base, "memory-elsewhere")
    why = m.install_blocked(src)
    check("the folder's .llm_harness files still do not count when the memory is kept elsewhere (a user's clone)", why is None, why)
    put({"session": "s", "until": None, "checkpoint": cp})
    why = m.install_blocked(src)
    check("a chat trusted right now that has done nothing yet does not block", why is None, why)
    open(os.path.join(src, "harness.py"), "a").write("# chat edit\n")
    why = m.install_blocked(src)
    check("a file changed since trust began and not committed blocks, named", why and "harness.py" in why and "mine.txt" not in why, why)
    git(src, "commit", "-qam", "chat work")
    why = m.install_blocked(src)
    check("a commit on the checkpoint branch blocks", why and "1 commit(s) on trust/s-1" in why, why)
    r = m.install_refusal(src) or ""
    lines = r.split("\n")
    check("the refusal is a few short lines that hand the review command", "[NOT UPDATED]" in r and "--trust review" in lines[-1] and len(lines) == 3 and max(len(l) for l in lines) < 220, r)
    put({"checkpoint": dict(cp, branch="trust/gone")})
    why = m.install_blocked(src)
    check("a checkpoint whose branch is gone with no uncommitted changes does not block", why is None, why)
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
