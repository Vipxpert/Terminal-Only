# /llm_harness/tests/whole_read_test.py
"""Whole-file reads: Lines | all prints a whole file and refuses a huge one; a small file read in parts across three scripts of one session gets one [FRAGMENTED] hint; a whole read or a large file stays silent; a cut-off scope read of a small file points to the whole read."""
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else "harness.py")


def run(ws, session, body):
    script = "@SCRIPT [G: whole read test]\n@SESSION %s | whole read test\n@WORKSPACE %s\n%s\n" % (session, ws, body)
    p = subprocess.run([sys.executable, HARNESS], input=script, text=True, capture_output=True, encoding="utf-8")
    return p.stdout + p.stderr


def check(name, ok, out=""):
    if ok:
        print("PASS %s" % name)
    else:
        print("FAIL %s\n%s" % (name, out[-1500:]))
        sys.exit(1)


def write(ws, name, text):
    with open(os.path.join(ws, name), "w", encoding="utf-8") as f:
        f.write(text)


def main():
    with tempfile.TemporaryDirectory() as ws:
        write(ws, "page.html", "<!-- /ws/page.html -->\n" + "".join('<div class="row-%d">%d</div>\n' % (i, i) for i in range(1, 300)))
        write(ws, "big.py", "# /ws/big.py\n" + "".join("x_%d = %d\n" % (i, i) for i in range(1, 1700)))
        write(ws, "long.py", "# /ws/long.py\ndef long_one():\n" + "".join("    y_%d = %d\n" % (i, i) for i in range(1, 700)))
        write(ws, "huge.txt", "".join("line %d\n" % i for i in range(1, 3101)))
        out = run(ws, "alpha", "@PROBE /page.html | Lines | all")
        check("Lines | all prints the whole file", "| whole file]" in out and 'row-1"' in out and "row-299" in out, out)
        parts = [run(ws, "beta", "@PROBE /page.html | Lines | %d-%d" % (s, s + 49)) for s in (1, 51, 101, 151)]
        check("two partial reads are silent", "[FRAGMENTED]" not in parts[0] + parts[1], parts[0] + parts[1])
        check("a third partial read in another script hints the whole read", "[FRAGMENTED] /page.html" in parts[2] and "Lines | all" in parts[2], parts[2])
        check("the hint comes once per file per session", "[FRAGMENTED]" not in parts[3], parts[3])
        # Comment (decision): the reread hint after [REVISIT] explains itself once per rules window (docs/repeat-less.md), so it shows on the session's first revisit, which is parts[0] when another session read the file before
        check("[REVISIT] on a small file names the whole read, once per rules window", "[REVISIT] /page.html" in parts[1] and "reread it whole in one probe" in parts[0] + parts[1] and "reread it whole in one probe" not in parts[3], parts[0] + parts[1])
        after_whole = [run(ws, "alpha", "@PROBE /page.html | Lines | %d-%d" % (s, s + 49)) for s in (1, 51, 101)]
        check("a session that read the file whole gets no hint", "[FRAGMENTED]" not in "".join(after_whole), after_whole[-1])
        large = [run(ws, "gamma", "@PROBE /big.py | Lines | %d-%d" % (s, s + 49)) for s in (1, 51, 101)]
        check("a file over 1500 lines read in parts gets no hint", "[FRAGMENTED]" not in "".join(large), large[-1])
        check("[REVISIT] on a large file leaves the whole read out", not any(l.strip().startswith("[REVISIT] /big.py") and "Lines | all" in l for l in "".join(large).split("\n")) and "[REVISIT] /big.py" in "".join(large), large[-1])
        out = run(ws, "delta", "@PROBE /long.py | Scope | long_one")
        check("a cut-off scope read of a small file points to the whole read", "read it whole with Lines | all" in out and "continue with Lines" not in out, out)
        out = run(ws, "delta", "@PROBE /huge.txt | Lines | all")
        check("a whole read over 3000 lines is refused", "WHOLE READ REFUSED" in out and "line 3100" not in out, out)


if __name__ == "__main__":
    main()
