# /llm_harness/tests/scope_lapse_test.py
"""A write scope lapses when another session claims it and its holder has been idle two hours or more with none of its changes uncommitted (git mode): the claim is taken with a [SCOPE LAPSED] line; a holder active now, or idle but with an uncommitted change, still refuses."""
import glob, json, os, subprocess, sys, tempfile, time

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + out[-700:].replace("\n", "\n    "))


def main():
    ws = tempfile.mkdtemp(prefix="harness-lapse-")
    home = tempfile.mkdtemp(prefix="harness-lapse-home-")
    env = {"LLM_HARNESS_WORK_MODE": "collab", "LLM_HARNESS_ROLE": "developer"} | {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE_SESSION", "CODEX_", "OPENCODE_", "GIT_AUTHOR_", "GIT_COMMITTER_"))}
    env["LLM_HARNESS_HOME"] = home
    subprocess.run(["git", "init", "-q", ws])
    subprocess.run(["git", "-C", ws, "config", "user.email", "t@x"])
    subprocess.run(["git", "-C", ws, "config", "user.name", "t"])
    for f in ("a.txt", "b.txt"):
        open(os.path.join(ws, f), "w").write("x = 0\n")
    subprocess.run(["git", "-C", ws, "add", "-A"])
    subprocess.run(["git", "-C", ws, "commit", "-qm", "init"])

    def run(session, *lines):
        payload = "\n".join(["@SCRIPT [C: step]", "@SESSION " + session, "@WORKSPACE " + ws] + list(lines) + [""])
        p = subprocess.run([sys.executable, HARNESS], input=payload.encode("utf-8"), env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
        return p.stdout.decode("utf-8", "replace")

    def age(name, hours):
        path = (glob.glob(os.path.join(ws, ".git", "terminal-only", "sessions.json")) or glob.glob(os.path.join(ws, "**", "sessions.json"), recursive=True))[0]
        reg = json.load(open(path))
        reg[name]["last_active"] = time.time() - hours * 3600
        json.dump(reg, open(path, "w"))

    out = run("old", "@SCOPE hold a | /a.txt")
    check("the first session claims a.txt", "[SCOPE] old scope set" in out, out)
    out = run("new", "@SCOPE take a | /a.txt")
    check("a holder active now still refuses", "[SCOPE REFUSED]" in out and "[SCOPE LAPSED]" not in out, out)
    age("old", 3)
    # Comment (constraint): the same script text twice is taken for a repeated paste and not run again, so the second claim is worded apart
    out = run("new", "@SCOPE take a, old is idle | /a.txt")
    check("a holder idle 3 hours with nothing uncommitted lapses, and the claim is taken", "[SCOPE LAPSED] old held a.txt" in out and "[SCOPE] new scope set" in out, out)
    out = run("busy", "@SCOPE hold b | /b.txt", "@FILE /b.txt", "@HUNK TOP | edit", "=== OLD ===", "x = 0", "=== NEW ===", "x = 1", "=== END ===")
    check("a third session claims b.txt and leaves an edit uncommitted", "[SCOPE] busy scope set" in out and "x = 1" in open(os.path.join(ws, "b.txt")).read(), out)
    age("busy", 3)
    out = run("new", "@SCOPE take b | /b.txt")
    check("an idle holder with an uncommitted change still refuses", "[SCOPE REFUSED]" in out and "[SCOPE LAPSED]" not in out, out)
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
