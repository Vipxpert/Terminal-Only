# /llm_harness/tests/elided_hunk_test.py
"""Elided-hunk test for llm_harness: a hunk whose OLD is its first lines, '=== ... ===' and its last lines replaces that whole span, and '@NEW_FILE /<new> from /<old> | <first> | <stop>' copies one stretch of lines, so a long section moves to another file without being retyped."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
WS = tempfile.mkdtemp(prefix="harness-elide-")
RESULTS = []
STEP = [0]
DOC = "# Title\n\nintro\n\n## Moved\n\nmoved one\nmoved two\n\n## Kept\n\nkept\n"


def run(*lines):
    STEP[0] += 1
    head = ["@SCRIPT [CP: step %d]" % STEP[0], "@SESSION alpha | try elided hunks", "@WORKSPACE " + WS, "@SCOPE elided hunks | doc.md, part.md, two.md, three.md"]
    p = subprocess.run([sys.executable, HARNESS], input="\n".join(head + list(lines) + [""]).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def read(name):
    path = os.path.join(WS, name)
    if not os.path.exists(path):
        return None
    with open(path, encoding="utf-8") as f:
        return f.read()


def write(name, text):
    with open(os.path.join(WS, name), "w", encoding="utf-8", newline="\n") as f:
        f.write(text)


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + out[-900:].replace("\n", "\n    "))


def main():
    subprocess.run([sys.executable, HARNESS, "--workspace", WS, "--compact", "off"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60)
    write("doc.md", DOC)
    out = run("@NEW_FILE /part.md from /doc.md | ## Moved | ## Kept", "@FILE /doc.md", "@HUNK TOP | move the section out", "=== OLD ===", "## Moved", "=== ... ===", "## Kept",
              "=== NEW ===", "See part.md.", "", "## Kept", "=== END ===")
    part, doc = read("part.md") or "", read("doc.md") or ""
    check("the range copy holds the section and stops before the next heading", part.startswith("## Moved") and "moved two" in part and "## Kept" not in part, out)
    check("the elided hunk replaced the whole span", "moved one" not in doc and "See part.md.\n\n## Kept\n\nkept" in doc and doc.startswith("# Title\n\nintro\n"), out)
    write("two.md", "## A\nx\n## A\ny\n")
    out = run("@FILE /two.md", "@HUNK TOP | ambiguous", "=== OLD ===", "## A", "=== ... ===", "y", "=== NEW ===", "z", "=== END ===")
    check("first lines that match twice are refused and change nothing", "AMBIGUOUS" in out and read("two.md") == "## A\nx\n## A\ny\n", out)
    out = run("@FILE /two.md", "@HUNK TOP | numbered", "=== OLD ===", "x", "=== ... ===", "y", "=== LINE EDITS ===", "1: w", "=== END ===")
    check("line edits on an elided OLD are refused", "cannot number the lines of an OLD" in out and read("two.md") == "## A\nx\n## A\ny\n", out)
    out = run("@NEW_FILE /three.md from /doc.md | ## Nowhere")
    check("a range copy whose first line is missing creates nothing", "0 lines start with '## Nowhere'" in out and read("three.md") is None, out)
    print("test workspace: " + WS)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
