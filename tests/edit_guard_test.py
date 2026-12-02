# /llm_harness/tests/edit_guard_test.py
"""Edit guard test: a refused @SCOPE or one refused file change leaves the whole script unapplied, the refusal names the comma form, and an edit that rewords a Comment line is reported as reworded (with the words that are gone) while a deleted one is reported as removed. Runs the given harness against a temp workspace."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV["LLM_HARNESS_FETCH"] = "off"
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[:1500].replace("\n", "\n    "))


def run(ws, *lines):
    text = "\n".join(["@SCRIPT [P: guard]", "@WORKSPACE " + ws] + list(lines)) + "\n"
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV).stdout.decode("utf-8", "replace").replace("\r", "")


def put(ws, name, text):
    with open(os.path.join(ws, name), "w", encoding="utf-8", newline="\n") as f:
        f.write(text)


def get(ws, name):
    with open(os.path.join(ws, name), "r", encoding="utf-8") as f:
        return f.read()


def edit(name, old, new):
    return ["@TEXT_REPLACE /" + name, "=== OLD ===", old, "=== NEW ==="] + ([new] if new else []) + ["=== END ==="]


def main():
    ws = tempfile.mkdtemp(prefix="harness-guard-")
    put(ws, "a1.txt", "alpha one line here\n")
    put(ws, "a2.txt", "beta two line here\n")
    out = run(ws, "@SESSION s | guard test", "@SCOPE aim | a1.txt a2.txt", *(edit("a1.txt", "alpha one line here", "ALPHA CHANGED HERE") + edit("a2.txt", "beta two line here", "BETA CHANGED HERE")))
    check("a @SCOPE with spaces halts the whole script and names the comma form", "separate scope paths with commas" in out and "a1.txt, a2.txt" in out and get(ws, "a1.txt") == "alpha one line here\n" and get(ws, "a2.txt") == "beta two line here\n", out)
    out = run(ws, "@SESSION s | guard test", "@SCOPE aim | a1.txt", *(edit("a1.txt", "alpha one line here", "ALPHA CHANGED HERE") + edit("a2.txt", "beta two line here", "BETA CHANGED HERE")))
    check("one change outside the write scope leaves the whole script unapplied", "not applied" in out and get(ws, "a1.txt") == "alpha one line here\n" and get(ws, "a2.txt") == "beta two line here\n", out)
    put(ws, "c.py", "# Comment (invariant): the free-running timer can miss phase 2 (DHP-513), so hold the frame\nx = 1\n")
    put(ws, "d.py", "# Comment (invariant): the sensor needs 40 ms to settle before a read\ny = 1\n")
    out = run(ws, "@SESSION s | guard test", "@SCOPE aim | c.py, d.py", *(edit("c.py", "the free-running timer can miss phase 2 (DHP-513), so hold the frame", "the timer can miss phase 2, so hold the frame") + edit("d.py", "# Comment (invariant): the sensor needs 40 ms to settle before a read", "")))
    check("a comment edited in place is reported as reworded, with the id that is gone", "COMMENT REWORDED" in out and "dhp-513" in out, out)
    check("a deleted comment is still reported as removed", "COMMENT REMOVED" in out and "/d.py" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
