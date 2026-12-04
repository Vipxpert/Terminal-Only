# /llm_harness/tests/session_frictions_test.py
"""Session frictions test: chat-only rules print only for a named chat; @GREP tries a regex-looking text as a regex when nothing matches it as written; an edit that drops a def is flagged; rereads print one [REVISIT] line per file and the verdict hint once per session. Runs the given harness against a temp workspace."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-frictions-home-"))
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV["LLM_HARNESS_FETCH"] = "off"
RESULTS = []
RUNS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def run(ws, *lines, session=True):
    RUNS.append(1)
    head = ["@SCRIPT [P: frictions run %d]" % len(RUNS), "@WORKSPACE " + ws] + (["@SESSION f | test frictions"] if session else [])
    p = subprocess.run([sys.executable, HARNESS], input=("\n".join(head + list(lines)) + "\n").encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def main():
    ws = tempfile.mkdtemp(prefix="harness-frictions-")
    with open(os.path.join(ws, "a.py"), "w") as f:
        f.write("def alpha():\n    return 1\n\n\ndef beta():\n    return 2\n")
    named = run(ws, "@LIST_DIR /")
    bare = run(ws, "@LIST_DIR /", session=False)
    rule = "(chat)" if False else "[L1-Harness]"
    check("a chat-only rule prints for a named chat", rule in named, named)
    check("a chat-only rule does not print for a script without a session", rule not in bare, bare)
    g = run(ws, "@GREP ^def beta | in a.py")
    check("@GREP with ^ and no slashes finds the line as a regex and says so", "/a.py:5:" in g and "read as a regular expression" in g, g)
    lit = run(ws, "@GREP return 1 | in a.py")
    check("@GREP of plain text still matches literally, without the regex note", "/a.py:2:" in lit and "regular expression" not in lit, lit)
    cut = run(ws, "@SCOPE frictions | a.py", "@FILE /a.py", "@HUNK beta | drop the def line by mistake", "=== OLD ===", "def beta():", "    return 2", "=== NEW ===", "    return 2", "=== END ===")
    check("a hunk that drops a def line is flagged as a removed definition", "[DEFINITION REMOVED] /a.py: beta" in cut, cut)
    keep = run(ws, "@FILE /a.py", "@HUNK alpha | change the body only", "=== OLD ===", "    return 1", "=== NEW ===", "    return 10", "=== END ===")
    check("an edit that keeps every def is not flagged", "[DEFINITION REMOVED]" not in keep, keep)
    with open(os.path.join(ws, "b.py"), "w") as f:
        f.write("def one():\n    return 1\n\n\ndef two():\n    return 2\n")
    run(ws, "@PROBE /b.py | Lines | 1-6")
    again = run(ws, "@PROBE /b.py | Lines | 1-6")
    rows = [l for l in again.split("\n") if l.strip().startswith("[REVISIT] /b.py")]
    check("a reread prints one [REVISIT] line naming every unchanged definition", len(rows) == 1 and "one()" in rows[0] and "two()" in rows[0], again[again.find("=== FILE"):again.find("=== FILE") + 900])
    check("the first reread in a session carries the verdict hint", "-> [REVISIT]" in again, again)
    third = run(ws, "@PROBE /b.py | Lines | 1-6")
    check("later rereads in the same session leave the verdict hint out", "[REVISIT] /b.py" in third and "-> [REVISIT]" not in third, third)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
