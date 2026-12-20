# /llm_harness.swarm-readme-intro-integrate/tests/run_write_guard_test.py
"""2026-12-18: a chat wrote a Unity project's C# files through python -c in @RUN_BLOCK, outside every journal and scope, and another hand-checked its <<U+hex>> codes with its own @RUN. A @RUN that writes source files is now refused, temp output still runs, and undecoded codes are named. Imports the given harness."""
import contextlib
import io
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="run-write-home-")
sys.path.insert(0, os.path.dirname(HARNESS))
try:
    import harness as hh  # noqa: E402
except ImportError:
    print("SKIP run write guard (in-process; the Rust test suite_ports::run_write_guard has these checks)")
    sys.exit(0)

g = hh.run_git.__globals__
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-900:])


w = g["run_source_writes"]
cases = [
    ("python -c \"open('Assets/A.cs','w').write(x)\"", ["Assets/A.cs"]),
    ("python -c \"from pathlib import Path; Path('src/x.py').write_text('a')\"", ["src/x.py"]),
    ("Set-Content -Path Assets/B.cs -Value $x", ["Assets/B.cs"]),
    ("echo hi > src/c.ts", ["src/c.ts"]),
    ("sed -i 's/a/b/' src/d.go", ["src/d.go"]),
    ("cat a.py | tee b.py", ["b.py"]),
    ("python3 tests/run_all.py harness.py > /tmp/x.txt 2>&1", []),
    ("git show HEAD:harness.py > /tmp/h_old.py", []),
    ("python3 tests/x_test.py harness.py", []),
    ("cargo test 2>&1 | grep -E 'a|b' | head", []),
    ("python -c \"print(open('src/a.py').read())\"", []),
    ("dotnet build > $env:TEMP/build.cs", []),
]
for cmd, want in cases:
    got = w(cmd)
    check("%s -> %s" % (cmd, want or "allowed"), got == want, got)

buf = io.StringIO()
os.chdir(tempfile.mkdtemp(prefix="run-write-ws-"))
with contextlib.redirect_stdout(buf):
    g["run_command"]("echo 'class A {}' > Assets/A.cs", 10, "bash")
check("a @RUN that writes a source file is refused and nothing runs", "[REFUSED] this @RUN writes source files itself (Assets/A.cs)" in buf.getvalue() and not os.path.exists("Assets/A.cs"), buf.getvalue())

del g["PAYLOAD_WARNINGS"][:]
txt = g["decode_payload"]("a ạ b <<U+12>> c".encode("utf-8"))
check("a valid code is decoded", "a \u1ea1 b" in txt, txt)
check("an undecoded code is named", any("<<U+12>>" in x for x in g["PAYLOAD_WARNINGS"]), g["PAYLOAD_WARNINGS"])
del g["PAYLOAD_WARNINGS"][:]
g["decode_payload"](b"bad \xff byte")
check("bytes that are not UTF-8 are named", any("not UTF-8" in x for x in g["PAYLOAD_WARNINGS"]), g["PAYLOAD_WARNINGS"])
print("run write guard: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
