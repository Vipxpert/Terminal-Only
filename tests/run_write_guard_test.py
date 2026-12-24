# /llm_harness/tests/run_write_guard_test.py
"""2026-12-18: a chat wrote a Unity project's C# files through python -c in @RUN_BLOCK, outside every journal and scope, and another hand-checked its <<U+hex>> codes with its own @RUN. A @RUN that writes source files is now refused, temp output still runs, and undecoded codes are named. Runs the given program: each command is a manual chat's @RUN in a project of its own, and the codes and bytes go in a piped script."""
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE", "CODEX_", "OPENCODE")) or k in ("LLM_HARNESS_SELF", "LLM_HARNESS_BIN")}
# Comment: LLM_HARNESS_ROLE stands in for a recorded role, which the role gate asks of every session that changes something (PM-292); role_gate_test checks the gate itself
ENV.update(LLM_HARNESS_ROLE="developer", LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="run-write-home-"), LLM_SKIP_DOCKER="1")
RESULTS = []
REFUSAL = "[REFUSED] this @RUN writes source files itself"


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-900:])


def run(ws, body):
    """A manual chat's script with body (bytes) after its header, up to the footer."""
    head = ("@WORKSPACE %s\n@SESSION w | write guard\n" % ws).encode("utf-8")
    p = subprocess.run([sys.executable, HARNESS], input=head + body, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=ENV, timeout=120)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== THIS SESSION")[0]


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
    # Comment: each command runs in an empty project of its own, so an allowed one finds nothing to act on and a refused one leaves nothing behind
    # Comment (constraint): an allowed command really runs, so its temp output goes to a temp folder of its own, never straight into the shared one, where another suite looks for such files (cli-redesign, PM-254)
    ws = tempfile.mkdtemp(prefix="run-write-ws-")
    out = run(ws, ("@RUN %s\n" % cmd.replace("/tmp/", tempfile.mkdtemp(prefix="run-write-tmp-") + "/")).encode("utf-8"))
    if want:
        ok = ("%s (%s)" % (REFUSAL, ", ".join(want))) in out and not any(os.path.exists(os.path.join(ws, p)) for p in want)
    else:
        ok = REFUSAL not in out and "=== RUN:" in out
    check("%s -> %s" % (cmd, want or "allowed"), ok, out)

ws = tempfile.mkdtemp(prefix="run-write-ws-")
out = run(ws, b"@RUN_BLOCK\necho 'class A {}' > Assets/A.cs\n@END_RUN_BLOCK\n")
check("a @RUN that writes a source file is refused and nothing runs", REFUSAL + " (Assets/A.cs)" in out and not os.path.exists(os.path.join(ws, "Assets", "A.cs")), out)
ws = tempfile.mkdtemp(prefix="run-write-ws-")
out = run(ws, "@SCOPE codes | n.txt\n@NEW_FILE /n.txt\na \u1ea1 b <<U+12>> c\n@END_NEW_FILE\n".encode("utf-8"))
body = open(os.path.join(ws, "n.txt"), encoding="utf-8").read() if os.path.exists(os.path.join(ws, "n.txt")) else ""
check("a valid code is decoded", "a \u1ea1 b" in body, (body, out[-600:]))
check("an undecoded code is named", any("[WARNING]" in l and "<<U+12>>" in l for l in out.splitlines()), out)
ws = tempfile.mkdtemp(prefix="run-write-ws-")
out = run(ws, b"@NEW_FILE /m.txt\nbad \xff byte\n@END_NEW_FILE\n")
check("bytes that are not UTF-8 are named", "not UTF-8" in out, out)
print("run write guard: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
