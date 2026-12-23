# /llm_harness/tests/text_replace_test.py
"""@TEXT_REPLACE test for llm_harness: exact, count-locked replacement of one or more lines in a file, a scope or a whole folder."""
import os, subprocess, sys, tempfile
from harness_source import is_rust, project_dir
MEMORY_DIR = project_dir()

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
WS = tempfile.mkdtemp(prefix="harness-text-")
RESULTS = []
STEP = [0]


def run(*lines, session=None):
    STEP[0] += 1
    head = ["@SCRIPT [C: step %d]" % STEP[0]] + (["@SESSION " + session] if session else []) + ["@WORKSPACE " + WS]
    p = subprocess.run([sys.executable, HARNESS], input="\n".join(head + list(lines) + [""]).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    return p.stdout.decode("utf-8", "replace").split("=== L1 CONTRACT")[0]


def tr(target, old, new, expect=None):
    return ["@TEXT_REPLACE %s%s | edit" % (target, " | expect %d" % expect if expect is not None else ""), "--- [OLD TEXT] ---", old, "+++ [NEW TEXT] +++", new, "=== [END TEXT] ==="]


def read(rel):
    with open(os.path.join(WS, rel), encoding="utf-8") as f:
        return f.read()


def write(rel, text):
    os.makedirs(os.path.dirname(os.path.join(WS, rel)) or WS, exist_ok=True)
    with open(os.path.join(WS, rel), "w", encoding="utf-8") as f:
        f.write(text)


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + out[-700:].replace("\n", "\n    "))


def main():
    write("notes.txt", "Entry point (state, numbering, sessions, footer and main)\nan obsolete second line\n")
    write("pkg/a.py", "from old.module.path import x\nfrom old.module.path import y\n")
    write("pkg/b.py", "import old.module.path as p\n")
    write("pkg/c.py", "class K:\n    def f(self):\n        return 'same text here'\n\n    def g(self):\n        return 'same text here'\n")
    out = run(*tr("/notes.txt", "footer and main)", "footer, notes and main)"))
    check("a small edit inside a long line, default expect 1", "footer, notes and main)" in read("notes.txt") and "line 1 now:" in out, out)
    out = run(*tr("/notes.txt", "Entry point (state", "Entry point (machine state"), *tr("/notes.txt", "an obsolete second line", ""))
    check("insert and trim in one script", "Entry point (machine state" in read("notes.txt") and "obsolete second line" not in read("notes.txt"), out)
    out = run(*tr("pkg/**", "old.module.path", "new.module.path", 3))
    check("the same change across a folder with the right count", "old.module.path" not in read("pkg/a.py") + read("pkg/b.py") and out.count("| Scope: TEXT | edit") == 2 and "/pkg/a.py" in out and "/pkg/b.py" in out, out)
    write("pkg/b.py", "import other.module.path as p\nimport other.module.path as q\n")
    out = run(*tr("pkg/**", "other.module.path", "next.module.path", 1))
    check("a wrong count is refused and nothing changes", "found 2 occurrence(s), expected 1" in out and "next.module" not in read("pkg/b.py"), out)
    out = run(*tr("/pkg/c.py", "same text here", "changed text"))
    check("an ambiguous single edit is refused, listing both lines", "found 2 occurrence(s), expected 1" in out and "/pkg/c.py:3" in out and "/pkg/c.py:6" in out, out)
    out = run(*tr("/pkg/c.py#K.g", "same text here", "changed text"))
    check("a #Class.method scope narrows the match", read("pkg/c.py").count("same text here") == 1 and "changed text" in read("pkg/c.py"), out)
    out = run("@FILE /pkg/c.py", "@HUNK K.f | add a line", "=== OLD ===", "    def f(self):", "=== NEW ===", "    def f(self):", "        x = 1", "=== END ===", *tr("/pkg/c.py#K.g", "changed text", "changed again"))
    check("a scoped replace still applies after an earlier hunk moved its method", "x = 1" in read("pkg/c.py") and "changed again" in read("pkg/c.py"), out)
    out = run(*tr("/notes.txt", "Entry point (machine state", "Entry point (held state"), "@FILE /notes.txt", "@HUNK TOP | no match", "=== OLD ===", "a line that is not in the file", "=== NEW ===", "y", "=== END ===")
    check("a change that fails while applying holds back the rest of the script", "held state" not in read("notes.txt") and "held back" in out, out)
    out = run(*tr("/notes.txt", "short", "x"))
    check("short OLD TEXT that is not there is refused", "found 0 occurrence(s), expected 1" in out, out)
    write("pkg/d.py", "a = 'f.sql'\nb = 'g.sql'\n")
    out = run(*tr("/pkg/d.py", ".sql", ".csv", 2))
    check("short OLD TEXT applies when its count matches", read("pkg/d.py").count(".csv") == 2 and ".sql" not in read("pkg/d.py"), out)
    write("pkg/e.py", "v = 'aaa-bbb'\nw = 'aaa-bbb'\n")
    out = run(*tr("/pkg/e.py", "w = 'aaa-bbb'", "w = 'ccc'"), *tr("/pkg/e.py", "'aaa-bbb'", "'ddd'"))
    check("a later replace counts the file as the earlier one left it", read("pkg/e.py").endswith("v = 'ddd'\nw = 'ccc'\n"), out + "\nFILE: " + repr(read("pkg/e.py")))
    out = run("@TEXT_REPLACE /notes.txt | two lines", "--- [OLD TEXT] ---", "Entry point (machine", "state, numbering", "+++ [NEW TEXT] +++", "x", "=== [END TEXT] ===")
    if not is_rust(HARNESS):
        check("multi-line OLD TEXT is refused", "one line each" in out, out)
    else:
        check("OLD TEXT of several lines that is not there is refused", "found 0 occurrence(s), expected 1" in out, out)
        write("pkg/m.py", "def a():\n    x = 1\n    return x\n\n\ndef b():\n    x = 1\n    return x\n")
        out = run(*tr("/pkg/m.py", "x = 1\n    ret", "y = 2\n    z = 3\n    ret"))
        check("a text over several lines found twice is refused, with both places", "found 2 occurrence(s), expected 1" in out and "/pkg/m.py:2" in out and "/pkg/m.py:7" in out, out)
        out = run(*tr("/pkg/m.py#b", "x = 1\n    ret", "y = 2\n    z = 3\n    ret"), *tr("/pkg/m.py", "z = 3\n    return x", "z = 4\n    return z"))
        check("several lines, cut inside the first and last, are replaced in a scope, and a later replace sees them", read("pkg/m.py").split("m.py\n")[-1] == "def a():\n    x = 1\n    return x\n\n\ndef b():\n    y = 2\n    z = 4\n    return z\n", out + read("pkg/m.py"))
        out = run(*tr("/pkg/m.py", "    y = 2\n    z = 4", ""))
        check("removing whole lines leaves no blank line", read("pkg/m.py").endswith("def b():\n    return z\n"), out + read("pkg/m.py"))
        out = run(*tr("/pkg/m.py", "def b():", "# two\n# lines\ndef b():"))
        check("one line can become several", "\n# two\n# lines\ndef b():\n" in read("pkg/m.py"), out)
        with open(os.path.join(WS, "pkg/w.txt"), "wb") as f:
            f.write(b"one\r\ntwo\r\nthree\r\n")
        out = run(*tr("/pkg/w.txt", "one\ntwo", "1\n2"))
        with open(os.path.join(WS, "pkg/w.txt"), "rb") as f:
            check("a file with Windows line ends keeps them", f.read().endswith(b"1\r\n2\r\nthree\r\n"), out)
    before = read("notes.txt")
    run(*tr("/notes.txt", "Entry point (machine state", "Entry point (MACHINE state"))
    hist = sorted(os.listdir(os.path.join(WS, MEMORY_DIR, "history")))
    last = hist[-1].split("_")[0].lstrip("0")
    out = run("@UNDO " + last)
    check("undo restores a text replacement", read("notes.txt") == before, out)
    run("@SCOPE notes | notes.txt", session="owner")
    out = run(*tr("/notes.txt", "Entry point (machine state", "Entry point (taken"), session="intruder")
    check("another session's scope is respected", "inside session owner's scope" in out and "taken" not in read("notes.txt"), out)
    print("test workspace: " + WS)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
