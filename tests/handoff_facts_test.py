# /llm_harness/tests/handoff_facts_test.py
"""Handoff facts test for llm_harness: @UNCLAIM, @SPLIT and --merge (the work of @TAKEOVER) store what the harness itself can see (branch and commit, uncommitted files in the handed-over paths, waits, the last check), the claiming chat gets them once with the commits made since, and a refused scope names what the holder is working on and when it was last active."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def run(ws, session, *lines):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [C: handoff %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION %s | %s work" % (session, session)] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def git(ws, *args):
    subprocess.run(["git"] + list(args), cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=True)


def write(ws, name, text):
    with open(os.path.join(ws, name), "w", newline="\n") as f:
        f.write(text)


def main():
    ws = tempfile.mkdtemp(prefix="harness-handoff-")
    for n in ("a.txt", "b.txt", "c.txt"):
        write(ws, n, "x\n")
    git(ws, "init", "-q")
    git(ws, "config", "user.email", "test@example.com")
    git(ws, "config", "user.name", "test")
    git(ws, "add", "-A")
    git(ws, "commit", "-q", "-m", "start")
    run(ws, "alpha", "@SCOPE alpha aim | a.txt")
    write(ws, "a.txt", "changed\n")
    out = run(ws, "alpha", "@UNCLAIM BRIEF-NEXT Decisions: none. Left: finish a.txt")
    check("@UNCLAIM still hands the session on", "[UNCLAIMED] session alpha" in out, out)
    write(ws, "c.txt", "y\n")
    git(ws, "add", "c.txt")
    git(ws, "commit", "-q", "-m", "later")
    out = run(ws, "alpha", "@LIST_DIR /")
    check("the claiming chat gets the facts: the commit at the handoff and the uncommitted file", "=== HANDOFF FACTS" in out and " start | uncommitted in its paths: a.txt" in out, out)
    check("the facts carry the last check the harness saw", "last check by alpha: " in out, out)
    check("commits made since the handoff are named", "=== SINCE THE HANDOFF: 1 new commit(s)" in out, out)
    out = run(ws, "alpha", "@LIST_DIR /")
    check("the facts print once", "=== HANDOFF FACTS" not in out, out)
    run(ws, "beta", "@SCOPE beta aim | b.txt")
    out = run(ws, "gamma", "@SCOPE gamma aim | b.txt")
    check("a refused scope names what the holder is working on and when it was last active", "[SCOPE REFUSED]" in out and "beta is working on: beta aim (last active 0m ago)" in out, out)
    check("it names the held file's last commit and that nothing is uncommitted in it", "b.txt: last commit " in out and ": start; nothing uncommitted in it" in out, out)
    write(ws, "b.txt", "z\n")
    out = run(ws, "beta", "@SPLIT delta | delta aim | b.txt | BRIEF-D")
    check("@SPLIT still creates the session", "[SESSION CREATED] delta" in out, out)
    out = run(ws, "delta", "@LIST_DIR /")
    check("the chat that takes a split gets its facts too", "=== HANDOFF FACTS (seen by the harness when beta's work came to this chat)" in out and "uncommitted in its paths: b.txt" in out, out)
    run(ws, "epsilon", "@SCOPE epsilon aim | c.txt")
    write(ws, "c.txt", "dirty\n")
    merged = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--merge", "epsilon", "alpha"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120).stdout.decode("utf-8", "replace")
    check("the user's --merge still merges", "SESSION MERGED BY THE USER: epsilon -> alpha" in merged, merged)
    out = run(ws, "alpha", "@LIST_DIR /")
    check("the chat that receives merged work (--merge, @TAKEOVER) gets the merged session's facts once", "=== HANDOFF FACTS (seen by the harness when epsilon's work came to this chat)" in out and "uncommitted in its paths: c.txt" in out, out)
    out = run(ws, "alpha", "@LIST_DIR /")
    check("and only once", "=== HANDOFF FACTS" not in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
