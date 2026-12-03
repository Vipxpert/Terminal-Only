# /llm_harness/tests/new_file_copy_test.py
"""New-file copy test for llm_harness: '@NEW_FILE /<new> from /<old>' copies a file and later hunks in the same script change the copy, a missing source is refused, a new file that mostly repeats one in its folder is told to send only the change, and a short new file is not."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
WS = tempfile.mkdtemp(prefix="harness-newcopy-")
RESULTS = []
PAGE = ["<!doctype html>", "<html>"] + ["<p>row %d</p>" % i for i in range(30)] + ["</html>"]


def run(*lines):
    head = ["@SESSION alpha | copies", "@WORKSPACE " + WS]
    p = subprocess.run([sys.executable, HARNESS], input="\n".join(head + list(lines) + [""]).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + out[-1200:].replace("\n", "\n    "))


def read(rel):
    p = os.path.join(WS, *rel.split("/"))
    return open(p, encoding="utf-8").read() if os.path.isfile(p) else None


def main():
    os.makedirs(os.path.join(WS, "docs"))
    with open(os.path.join(WS, "docs", "a.html"), "w", newline="\n") as f:
        f.write("\n".join(PAGE) + "\n")
    out = run("@SCOPE copies | docs/a.html, docs/b.html, docs/c.html, docs/d.html, docs/e.html",
              "@NEW_FILE /docs/b.html from /docs/a.html",
              "@FILE /docs/b.html", "@HUNK row 3 | change row 3", "=== OLD ===", "<p>row 3</p>", "=== NEW ===", "<p>row three</p>", "=== END ===")
    b, a = read("docs/b.html") or "", read("docs/a.html") or ""
    check("a one-line copy makes the file and a later hunk changes the copy", b.startswith("<!doctype html>") and "<p>row three</p>" in b and "<p>row 4</p>" in b and "<p>row 3</p>" in a and "row three" not in a, out)
    out = run("@NEW_FILE /docs/c.html from /docs/none.html")
    check("a copy from a missing file is refused", "copy source /docs/none.html does not exist" in out and read("docs/c.html") is None, out)
    out = run("@NEW_FILE /docs/d.html", *(PAGE[:-1] + ["<p>one more</p>", "</html>"]), "@END_NEW_FILE")
    check("a new file that mostly repeats one in its folder is told to send only the change", "lines repeat /docs/" in out and "@NEW_FILE /<new> from /docs/" in out and read("docs/d.html") is not None, out)
    out = run("@NEW_FILE /docs/e.html", "<!doctype html>", "<p>row 1</p>", "<p>row 2</p>", "@END_NEW_FILE")
    check("a short new file gets no such note", "lines repeat" not in out and read("docs/e.html") is not None, out)
    print("test workspace: " + WS)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
