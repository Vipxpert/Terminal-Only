# /llm_harness/tests/redo_markers_test.py
"""2026-12-19: two chats guessed @REDO's closing marker, since the refusals offering @REDO named only its first two. The documented markers still work, a guessed '=== [END REDO] ===' closes a correction too, the hunk's own '=== END ===' inside corrected text never does, and a broken correction shows the whole shape. Runs the given program: a manual chat's script fails on a wrong OLD line, then '@REDO <its number>' corrects it and the file is read back."""
import os
import re
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE", "CODEX_", "OPENCODE")) or k in ("LLM_HARNESS_SELF", "LLM_HARNESS_BIN")}
# Comment: LLM_HARNESS_ROLE stands in for a recorded role, which the role gate asks of every session that changes something (PM-292); role_gate_test checks the gate itself
ENV.update(LLM_HARNESS_ROLE="developer", LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="redo-markers-home-"), LLM_SKIP_DOCKER="1")
SAVED = ["@SCOPE redo | a.py", "@FILE /a.py", "@HUNK f | x", "=== OLD ===", "    a = 1", "=== NEW ===", "    a = 2", "=== END ==="]
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-900:])


def run(ws, lines):
    text = "@WORKSPACE %s\n@SESSION s | redo markers\n%s\n" % (ws, "\n".join(lines))
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=ENV, timeout=120)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== THIS SESSION")[0]


def redo(value, *corr):
    """A project whose a.py holds 'a = <value>', where the saved script (OLD 'a = 1') failed; returns (a.py after '@REDO <n>' with corr, its output)."""
    ws = tempfile.mkdtemp(prefix="redo-markers-ws-")
    path = os.path.join(ws, "a.py")
    with open(path, "w", encoding="utf-8") as f:
        f.write("def f():\n    a = %d\n" % value)
    first = run(ws, SAVED)
    num = re.search(r"\[ASSIGNED\] [A-Z]+-(\d+)", first)
    out = run(ws, ["@REDO %s" % (num.group(1) if num else "?")] + list(corr))
    return open(path, encoding="utf-8").read(), out


body, out = redo(0, "--- [OLD TEXT] ---", "    a = 1", "+++ [NEW TEXT] +++", "    a = 0", "=== [END TEXT] ===")
check("the documented markers correct the saved script", body.endswith("    a = 2\n"), (body, out[-900:]))
body, out = redo(0, "--- [OLD TEXT] ---", "    a = 1", "+++ [NEW TEXT] +++", "    a = 0", "=== [END REDO] ===")
check("a guessed '=== [END REDO] ===' closes a correction too", body.endswith("    a = 2\n"), (body, out[-900:]))
body, out = redo(5, "--- [OLD TEXT] ---", "    a = 1", "=== NEW ===", "    a = 2", "=== END ===", "+++ [NEW TEXT] +++", "    a = 5", "=== NEW ===", "    a = 6", "=== END ===", "=== [END TEXT] ===")
check("a hunk's own markers inside the corrected text stay text", body.endswith("    a = 6\n"), (body, out[-900:]))
body, out = redo(0, "--- [OLD TEXT] ---", "    a = 1", "=== NEW ===", "    a = 3", "=== END ===")
check("a correction with no NEW TEXT marker is refused with the whole shape", body.endswith("    a = 0\n") and "=== [END TEXT] ===" in out and "the new text" in out, (body, out[-900:]))
print("redo markers: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
