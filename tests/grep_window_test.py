# /llm_harness/tests/grep_window_test.py
"""Grep window test: a long matching line is shown around the match with ... where it was cut, instead of only its first 160 characters; a short line is shown whole. Runs the given harness against a temp workspace."""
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


def main():
    ws = tempfile.mkdtemp(prefix="harness-grep-")
    with open(os.path.join(ws, "long.txt"), "w", encoding="utf-8", newline="\n") as f:
        f.write("x" * 500 + " needle " + "y" * 500 + "\n")
    with open(os.path.join(ws, "short.txt"), "w", encoding="utf-8", newline="\n") as f:
        f.write("a short needle line\n")
    lines = ["@SCRIPT [P: grep]", "@WORKSPACE " + ws, "@SESSION a | grep test", "@GREP needle"]
    out = subprocess.run([sys.executable, HARNESS], input=("\n".join(lines) + "\n").encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace").replace("\r", "")
    row = [r for r in out.split("\n") if "/long.txt:1:" in r]
    check("a match deep in a long line is shown with ... where the line was cut", bool(row) and "needle" in row[0] and row[0].count("...") == 2 and len(row[0]) < 260, out)
    check("a short matching line is shown whole", "/short.txt:1: a short needle line" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
